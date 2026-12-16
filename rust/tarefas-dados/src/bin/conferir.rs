//! Conferência diferencial da F2: `conferir <banco>` lê do stdin uma operação
//! por linha (`{"op": "...", "args": {...}}`) e escreve uma linha de resultado
//! (`{"ok": ...}` ou `{"erro": "<tipo>"}`). `rust/f2/conferir-dados.ts` roda as
//! mesmas operações pelo Prisma e compara resultado e banco.

use serde_json::{Value, json};
use sqlx::{Connection, SqlitePool};
use tarefas_dados::tempo::Ms;
use tarefas_dados::arquivo;
use tarefas_dados::{
    Erro, agenda, casos, conectar, email, goals, ics, jobrun, ocorrencias, perfil, remoto, sessoes, settings,
    suggestions,
    tasks, timeentries, vigias, worklog,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

fn texto<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}

fn txt<'a>(a: &'a Value, k: &str) -> &'a str {
    texto(a, k).unwrap_or("")
}

fn ms(a: &Value, k: &str) -> Result<Ms, String> {
    texto(a, k).and_then(Ms::de_iso).ok_or_else(|| format!("{k} inválido"))
}

/// Caminho do banco de arquivo do cenário (2º argumento), fatia 5b.
static ARQ: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn arq() -> &'static str {
    ARQ.get().map(String::as_str).unwrap_or("")
}

fn dias(a: &Value) -> i64 {
    a.get("dias").and_then(Value::as_i64).unwrap_or(arquivo::DIAS_PADRAO)
}

fn de<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("args: {e}"))
}

async fn executar(pool: &SqlitePool, op: &str, a: &Value) -> Result<Result<Value, Erro>, String> {
    let r = match op {
        "settings.get" => settings::get_settings(pool).await.map(|v| json!(v)),
        "settings.update" => settings::update_settings(pool, de(a)?).await.map(|v| json!(v)),
        "perfil.get" => perfil::get_perfil_tdah(pool).await.map(|v| json!(v)),
        "perfil.update" => perfil::update_perfil_tdah(pool, de(a)?).await.map(|v| json!(v)),
        "observacao.criar" => perfil::criar_observacao(pool, texto(a, "texto").unwrap_or(""), texto(a, "origem").unwrap_or(""))
            .await
            .map(|v| json!(v)),
        "observacao.listar" => {
            let desde = texto(a, "desde").map(|s| Ms::de_iso(s).ok_or("desde inválido")).transpose()?;
            perfil::listar_observacoes(pool, texto(a, "origem"), desde).await.map(|v| json!(v))
        }
        "task.criar" => tasks::criar_task(pool, de(a)?).await.map(|v| json!(v)),
        "task.buscar" => tasks::buscar_task(pool, texto(a, "id").unwrap_or("")).await.map(|v| json!(v)),
        "task.buscarOuErro" => tasks::buscar_task_ou_erro(pool, texto(a, "id").unwrap_or("")).await.map(|v| json!(v)),
        "task.listar" => tasks::listar_tasks(pool, texto(a, "workspace"), texto(a, "status"), texto(a, "dueBefore"))
            .await
            .map(|v| json!(v)),
        "evento.criar" => tasks::criar_evento(
            pool,
            texto(a, "taskId").unwrap_or(""),
            texto(a, "campo").unwrap_or(""),
            texto(a, "valorAntigo"),
            texto(a, "valorNovo"),
            texto(a, "origem").unwrap_or("ui"),
        )
        .await
        .map(|v| json!(v)),
        "task.atualizar" => tasks::atualizar_task(pool, texto(a, "id").unwrap_or(""), de(&a["data"])?)
            .await
            .map(|v| json!(v)),
        "ocorrencia.registrar" => ocorrencias::registrar(
            pool,
            texto(a, "taskId").unwrap_or(""),
            texto(a, "date").unwrap_or(""),
            a["isDue"].as_bool().unwrap_or(false),
            a.get("completed").and_then(Value::as_bool),
            a.get("pausado").and_then(Value::as_bool),
        )
        .await
        .map(|v| json!(v)),
        "ocorrencia.buscar" => ocorrencias::buscar(pool, texto(a, "taskId").unwrap_or(""), texto(a, "date").unwrap_or(""))
            .await
            .map(|v| json!(v)),
        "ocorrencia.listarIntervalo" => {
            let ids: Vec<String> = de(&a["taskIds"])?;
            ocorrencias::listar_intervalo(pool, &ids, texto(a, "de").unwrap_or(""), texto(a, "ate").unwrap_or(""))
                .await
                .map(|v| json!(v))
        }
        // --- fatia 3 ---
        "goal.listar" => goals::listar(pool).await.map(|v| json!(v)),
        "goal.buscar" => goals::buscar(pool, txt(a, "id")).await.map(|v| json!(v)),
        "goal.criar" => goals::criar(pool, txt(a, "title"), texto(a, "description"), texto(a, "parentGoalId"))
            .await
            .map(|v| json!(v)),
        "goal.atualizar" => goals::atualizar(pool, txt(a, "id"), de(&a["data"])?).await.map(|v| json!(v)),
        "task.listarComGoal" => goals::listar_tasks_com_meta(pool).await.map(|v| json!(v)),
        "evento.listarCriacao" => {
            let ids: Vec<String> = de(&a["taskIds"])?;
            goals::listar_origens_de_criacao(pool, &ids).await.map(|v| json!(v))
        }
        "worklog.buscarPorPrompt" => worklog::buscar_por_prompt(pool, txt(a, "promptId")).await.map(|v| json!(v)),
        "worklog.criar" => worklog::criar(pool, de(a)?).await.map(|v| json!(v)),
        "worklog.listar" => worklog::listar(pool).await.map(|v| json!(v)),
        "worklog.primeiroDaSessao" => worklog::primeiro_da_sessao(pool, txt(a, "sessionId")).await.map(|v| json!(v)),
        "worklog.contarAntesDe" => worklog::contar_antes_de(pool, ms(a, "corte")?).await.map(|v| json!(v)),
        "worklog.loteAntesDe" => worklog::lote_antes_de(pool, ms(a, "corte")?, a["take"].as_i64().unwrap_or(0))
            .await
            .map(|v| json!(v)),
        "worklog.apagar" => {
            let ids: Vec<String> = de(&a["ids"])?;
            worklog::apagar(pool, &ids).await.map(|n| json!({ "count": n }))
        }
        "job.iniciar" => jobrun::iniciar(pool, txt(a, "jobName"), txt(a, "scheduledFor")).await.map(|v| json!(v)),
        "job.finalizar" => jobrun::finalizar(pool, txt(a, "id"), txt(a, "status"), texto(a, "detail"))
            .await
            .map(|v| json!(v)),
        "job.buscar" => jobrun::buscar(pool, txt(a, "jobName"), txt(a, "scheduledFor")).await.map(|v| json!(v)),
        "job.algumOk" => jobrun::algum_ok(pool, txt(a, "jobName"), txt(a, "scheduledFor")).await.map(|v| json!(v)),
        "job.primeiroOk" => jobrun::primeiro_ok(pool, txt(a, "jobName"), txt(a, "scheduledFor")).await.map(|v| json!(v)),
        "job.alertas" => jobrun::alertas_nao_resolvidos(pool).await.map(|v| json!(v)),
        "job.okAnteriorDigest" => jobrun::ok_anterior_do_digest(pool, txt(a, "hoje")).await.map(|v| json!(v)),
        "job.okComDetalhe" => jobrun::ok_com_detalhe(pool, txt(a, "jobName"), txt(a, "trecho")).await.map(|v| json!(v)),
        "ics.buscar" => ics::buscar(pool).await.map(|v| json!(v)),
        "ics.gravarEventos" => ics::gravar_eventos(pool, txt(a, "eventosJson")).await.map(|_| Value::Null),
        "ics.definirUrl" => ics::definir_url(pool, txt(a, "url")).await.map(|_| Value::Null),
        // --- fatia 4 ---
        "sug.criar" => suggestions::criar(pool, de(a)?).await.map(|v| json!(v)),
        "sug.listar" => suggestions::listar(pool, texto(a, "taskId"), texto(a, "status")).await.map(|v| json!(v)),
        "sug.buscarComTask" => suggestions::buscar_com_task(pool, txt(a, "id")).await.map(|v| json!(v)),
        "sug.decidir" => {
            let task_id = a.get("taskId").map(Value::as_str);
            suggestions::decidir(pool, txt(a, "id"), txt(a, "status"), task_id).await.map(|v| json!(v))
        }
        "sug.pendentesDasTasks" => {
            let ids: Vec<String> = de(&a["taskIds"])?;
            suggestions::pendentes_das_tasks(pool, &ids).await.map(|v| json!(v))
        }
        "sug.listarDaTask" => suggestions::listar_da_task(pool, txt(a, "taskId")).await.map(|v| json!(v)),
        "sessao.criar" => sessoes::criar(pool, de(a)?).await.map(|v| json!(v)),
        "sessao.encerrar" => sessoes::encerrar(pool, txt(a, "claudeSessionId"), ms(a, "quando")?).await.map(|v| json!(v)),
        "sessao.gravarPid" => sessoes::gravar_pid(
            pool,
            txt(a, "claudeSessionId"),
            a["spawnPid"].as_i64().unwrap_or(0),
            ms(a, "bootAt")?,
        )
        .await
        .map(|v| json!(v)),
        "sessao.abertasDaTask" => sessoes::abertas_da_task(pool, txt(a, "taskId")).await.map(|v| json!(v)),
        "sessao.listar" => sessoes::listar(pool).await.map(|v| json!(v)),
        "sessao.buscarPorClaudeId" => sessoes::buscar_por_claude_id(pool, txt(a, "claudeSessionId")).await.map(|v| json!(v)),
        "sessao.idsDaTask" => sessoes::ids_da_task(pool, txt(a, "taskId")).await.map(|v| json!(v)),
        "email.propor" => email::propor(pool, de(a)?).await.map(|v| json!(v)),
        "email.listar" => {
            let desde = texto(a, "recebidoDesde").map(|_| ms(a, "recebidoDesde")).transpose()?;
            if a["somenteIds"].as_bool().unwrap_or(false) {
                email::listar_ids(pool, texto(a, "status"), desde).await.map(|v| json!(v))
            } else {
                email::listar(pool, texto(a, "status"), desde).await.map(|v| json!(v))
            }
        }
        "email.buscar" => email::buscar(pool, txt(a, "id")).await.map(|v| json!(v)),
        "email.marcarRevisado" => email::marcar_revisado(pool, txt(a, "id")).await.map(|v| json!(v)),
        // --- fatia 5a ---
        "timer.semear" => timeentries::criar(pool, de(a)?).await.map(|v| json!(v)),
        "timer.cortar" => timeentries::cortar_vencidas(pool, ms(a, "agora")?).await.map(|v| json!(v)),
        "timer.iniciar" => timeentries::iniciar(pool, txt(a, "taskId")).await.map(|v| json!(v)),
        "timer.fecharDaTask" => timeentries::fechar_aberta(pool, Some(txt(a, "taskId")), txt(a, "reason"))
            .await
            .map(|v| json!(v)),
        "timer.fecharQualquer" => timeentries::fechar_aberta(pool, None, txt(a, "reason")).await.map(|v| json!(v)),
        "timer.somar" => timeentries::somar_ms(pool, txt(a, "taskId")).await.map(|v| json!(v)),
        "caso.raiz" => casos::raiz_do_caso(pool, txt(a, "taskId")).await.map(|v| json!(v)),
        "caso.tarefas" => casos::tarefas_do_caso(pool, txt(a, "raizId")).await.map(|v| json!(v)),
        "caso.registrarMarco" => casos::registrar_marco(pool, txt(a, "taskId"), txt(a, "marco"), ms(a, "quando")?)
            .await
            .map(|_| Value::Null),
        "caso.candidatas" => casos::candidatas_a_raiz(pool).await.map(|v| json!(v)),
        "caso.contarFilhos" => casos::contar_filhos(pool, txt(a, "id")).await.map(|v| json!(v)),
        "caso.entradas" => {
            let ids: Vec<String> = de(&a["taskIds"])?;
            timeentries::listar_das_tasks(pool, &ids).await.map(|v| json!(v))
        }
        "evento.listar" => tasks::listar_eventos(pool, texto(a, "taskId").unwrap_or("")).await.map(|v| json!(v)),
        // --- fatia 5c ---
        "task.todasPorAtualizacao" => tasks::todas_por_atualizacao(pool).await.map(|v| json!(v)),
        "task.estagnadas" => tasks::estagnadas(pool).await.map(|v| json!(v)),
        "task.waitingSemData" => vigias::waiting_sem_recorrencia(pool).await.map(|v| json!(v)),
        "task.abertasComPrazo" => vigias::abertas_com_prazo(pool).await.map(|v| json!(v)),
        "remoto.leves" => {
            let permitidos: Vec<String> = de(&a["permitidos"])?;
            let f = remoto::Filtro {
                workspace: texto(a, "workspace"),
                status: texto(a, "status"),
                due_before: texto(a, "dueBefore"),
            };
            remoto::tarefas_leves(pool, &f, &permitidos).await.map(|v| json!(v))
        }
        "remoto.completas" => {
            let ids: Vec<String> = de(&a["ids"])?;
            remoto::tarefas_por_ids(pool, &ids).await.map(|v| json!(v))
        }
        "remoto.verTarefa" => {
            let permitidos: Vec<String> = de(&a["permitidos"])?;
            remoto::ver_tarefa(pool, txt(a, "id"), &permitidos).await.map(|v| json!(v))
        }
        "remoto.tasksDeObjetivos" => {
            let permitidos: Vec<String> = de(&a["permitidos"])?;
            remoto::tasks_de_objetivos(pool, &permitidos).await.map(|v| json!(v))
        }
        // --- fatia 5d: breakdown atômico e diff do calendário ---
        "sug.aceitarBreakdown" => {
            let titulos: Vec<String> = de(&a["titulos"])?;
            suggestions::aceitar_breakdown(pool, txt(a, "id"), &titulos).await.map(|v| json!(v))
        }
        "cal.paraCriar" => agenda::para_criar(pool).await.map(|v| json!(v)),
        "cal.comEvento" => agenda::com_evento(pool).await.map(|v| json!(v)),
        "cal.paraApagar" => agenda::para_apagar(pool).await.map(|v| json!(v)),
        // --- fatia 5b: arquivoTarefas ---
        "arq.sessoes" => arquivo::sessoes_com_worklog_arquivado(Some(arq())).await.map(|s| json!(s)),
        "arq.planejar" => arquivo::planejar(pool, ms(a, "agora")?, dias(a)).await.map(|v| json!(v)),
        "arq.temColuna" => arquivo::tem_coluna_contador(pool).await.map(|v| json!(v)),
        "arq.tarefa" => {
            let (id, agora) = (txt(a, "id"), ms(a, "agora")?);
            match arquivo::abrir_arquivo(arq()).await {
                Err(e) => Err(e),
                Ok(mut c) => {
                    let r = arquivo::arquivar_tarefa(pool, &mut c, id, agora).await;
                    let _ = c.close().await;
                    r.map(|v| json!(v))
                }
            }
        }
        "arq.worklogs" => {
            let (corte, agora) = (ms(a, "corte")?, ms(a, "agora")?);
            match arquivo::abrir_arquivo(arq()).await {
                Err(e) => Err(e),
                Ok(mut c) => {
                    let r = arquivo::arquivar_worklogs(pool, &mut c, corte, agora).await;
                    let _ = c.close().await;
                    r.map(|v| json!(v))
                }
            }
        }
        "arq.rodar" => {
            let op = arquivo::OpcoesRodada {
                caminho_arquivo: arq(),
                agora: ms(a, "agora")?,
                dias: dias(a),
                executar: a.get("executar").and_then(Value::as_bool).unwrap_or(false),
                incluir_worklog: a.get("incluirWorkLog").and_then(Value::as_bool) != Some(false),
            };
            arquivo::rodar_arquivamento(pool, op).await.map(|v| json!(v))
        }
        "arq.listar" => {
            let (busca, limite) = (texto(a, "busca"), a.get("limite").and_then(Value::as_i64));
            match arquivo::abrir_arquivo(arq()).await {
                Err(e) => Err(e),
                Ok(mut c) => {
                    let r = arquivo::listar_arquivadas(&mut c, busca, limite).await;
                    let _ = c.close().await;
                    r.map(|v| json!(v))
                }
            }
        }
        "arq.restaurar" => {
            let id = txt(a, "id");
            match arquivo::abrir_arquivo(arq()).await {
                Err(e) => Err(e),
                Ok(mut c) => {
                    let r = arquivo::restaurar_tarefa(pool, &mut c, id).await;
                    let _ = c.close().await;
                    r.map(|v| json!(v))
                }
            }
        }
        // Semeaduras cruas dos cenários (sem lib/ por trás).
        "evento.semearComId" => sqlx::query_as::<_, tarefas_dados::modelos::TaskEvento>(
            r#"INSERT INTO "TaskEvento" ("id", "taskId", "campo", "origem", "createdAt") VALUES (?, ?, ?, 'ui', ?) RETURNING *"#,
        )
        .bind(txt(a, "id"))
        .bind(txt(a, "taskId"))
        .bind(txt(a, "campo"))
        .bind(ms(a, "createdAt")?)
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
        .map(|v| json!(v)),
        "worklog.semear" => sqlx::query_as::<_, tarefas_dados::modelos::WorkLog>(
            r#"INSERT INTO "WorkLog" ("id", "sessionId", "cwd", "summary", "createdAt") VALUES (?, ?, ?, ?, ?) RETURNING *"#,
        )
        .bind(tarefas_dados::cuid::novo())
        .bind(txt(a, "sessionId"))
        .bind(txt(a, "cwd"))
        .bind(texto(a, "summary"))
        .bind(ms(a, "createdAt")?)
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
        .map(|v| json!(v)),
        "goal.semearContador" => sqlx::query(r#"UPDATE "Goal" SET "concluidasArquivadas" = ? WHERE "id" = ?"#)
            .bind(a.get("valor").and_then(Value::as_i64).unwrap_or(0))
            .bind(txt(a, "id"))
            .execute(pool)
            .await
            .map_err(Erro::de_sqlx)
            .map(|_| Value::Null),
        outro => return Err(format!("operação desconhecida: {outro}")),
    };
    Ok(r)
}

fn tipo_erro(e: &Erro) -> &'static str {
    match e {
        Erro::NaoEncontrado(_) => "NaoEncontrado",
        Erro::Unicidade(_) => "Unicidade",
        Erro::ChaveEstrangeira(_) => "ChaveEstrangeira",
        Erro::Recusa(_) => "Recusa",
        Erro::Banco(_) => "Banco",
    }
}

#[tokio::main]
async fn main() {
    let banco = std::env::args().nth(1).expect("uso: conferir <banco.db>");
    let pool = conectar(&banco).await.expect("abrir banco");
    ARQ.set(std::env::args().nth(2).unwrap_or_default()).expect("ARQ uma vez");
    let mut linhas = BufReader::new(tokio::io::stdin()).lines();
    let mut saida = tokio::io::stdout();
    while let Ok(Some(linha)) = linhas.next_line().await {
        if linha.trim().is_empty() {
            continue;
        }
        let pedido: Value = serde_json::from_str(&linha).expect("linha JSON");
        let op = pedido["op"].as_str().unwrap_or("");
        let args = pedido.get("args").cloned().unwrap_or(Value::Null);
        let resposta = match executar(&pool, op, &args).await {
            Ok(Ok(v)) => json!({ "ok": v }),
            Ok(Err(e)) => json!({ "erro": tipo_erro(&e), "msg": e.to_string() }),
            Err(msg) => json!({ "erro": "Pedido", "msg": msg }),
        };
        saida.write_all(format!("{resposta}\n").as_bytes()).await.unwrap();
    }
    saida.flush().await.unwrap();
    pool.close().await;
}
