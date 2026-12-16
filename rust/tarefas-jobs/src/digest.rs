//! `lib/jobDigest.ts` + `lib/digest.ts`: o resumo da manhã. Antes dele, grava a
//! ocorrência de cada recorrente devida nos dias sem digest. No ntfy só vão
//! contagens, nunca título, assunto ou remetente.

use chrono::NaiveDate;
use serde_json::{Value, json};
use tarefas_dados::modelos::Task;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, Resultado, SqlitePool, email, jobrun, ocorrencias, suggestions, tasks};
use tarefas_nucleo::port;

use crate::comum::{com_retry, dia_logico, hora_local, proximo_dia};
use crate::ntfy;

pub const NOME: &str = "digest";

/// Depois do meio-dia o aviso da manhã já não serve.
const HORA_LIMITE: &str = "12";
const DIA_MS: i64 = 24 * 60 * 60 * 1000;
const DIAS_ESTAGNACAO: i64 = 30;

pub use crate::checkin_noite_envio::Status;

struct Contagens {
    atrasadas: usize,
    hoje: usize,
    recorrentes: usize,
    sugestoes: usize,
    estagnadas: usize,
    emails: usize,
}

/// `montarDigest`: `None` = nada digno de aviso hoje.
fn montar(c: &Contagens) -> Option<String> {
    let partes: Vec<String> = [
        ("Atrasadas", c.atrasadas),
        ("Hoje", c.hoje),
        ("Recorrentes hoje", c.recorrentes),
        ("Sugestões esperando", c.sugestoes),
        ("Estagnadas 30+ dias", c.estagnadas),
        ("E-mails novos no digest", c.emails),
    ]
    .iter()
    .filter(|(_, n)| *n > 0)
    .map(|(rotulo, n)| format!("{rotulo}: {n}"))
    .collect();
    (!partes.is_empty()).then(|| partes.join(". ") + ".")
}

/// `regraDeTask` pelo núcleo já portado.
fn regra(t: &Task) -> Result<Option<Value>, String> {
    port::regra_de_task(json!({
        "frequency": t.frequency, "everyX": t.every_x,
        "startDate": t.start_date, "repeatDays": t.repeat_days,
    }))
}

fn devida(dia: &str, regra: &Value) -> Result<bool, String> {
    Ok(port::should_do(dia.to_string(), regra.clone())? == Value::Bool(true))
}

fn dia_anterior(hoje: &str) -> String {
    NaiveDate::parse_from_str(hoje, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.pred_opt())
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| hoje.to_string())
}

fn texto_de(e: Erro) -> String {
    e.to_string()
}

async fn todas(pool: &SqlitePool) -> Result<Vec<Task>, String> {
    com_retry(|| tasks::listar_tasks(pool, None, None, None)).await.map_err(texto_de)
}

/// `getJobRunOkAnterior`: dia e início do último digest "ok" antes de hoje.
async fn anterior_ok(pool: &SqlitePool, hoje: &str) -> Resultado<Option<(String, Ms)>> {
    sqlx::query_as::<_, (String, Ms)>(
        r#"SELECT "scheduledFor", "startedAt" FROM "JobRun" WHERE ("jobName" = 'digest' AND "status" = 'ok' AND "scheduledFor" < ?) ORDER BY "scheduledFor" DESC LIMIT 1"#,
    )
    .bind(hoje)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// Do dia do último digest "ok" (inclusive: o upsert é idempotente) até ontem.
async fn preencher_ocorrencias(pool: &SqlitePool, hoje: &str, ultimo: Option<&str>) -> Result<(), String> {
    let ontem = dia_anterior(hoje);
    let mut d = ultimo.map_or_else(|| ontem.clone(), str::to_string);
    if d > ontem {
        return Ok(());
    }
    let recorrentes: Vec<Task> =
        todas(pool).await?.into_iter().filter(|t| t.frequency.is_some() && t.status != "done").collect();
    while d <= ontem {
        for t in &recorrentes {
            let Some(r) = regra(t)? else { continue };
            if t.start_date.as_deref().is_some_and(|inicio| d.as_str() >= inicio) && devida(&d, &r)? {
                com_retry(|| ocorrencias::registrar(pool, &t.id, &d, true, None, None)).await.map_err(texto_de)?;
            }
        }
        let proximo = proximo_dia(&d);
        // Dia ilegível não avança: sai em vez de girar para sempre.
        if proximo == d {
            break;
        }
        d = proximo;
    }
    Ok(())
}

/// O miolo do `try`: devolve o `detail` do "ok".
async fn tentar(pool: &SqlitePool, agora: Ms, hoje: &str) -> Result<String, String> {
    let anterior = com_retry(|| anterior_ok(pool, hoje)).await.map_err(texto_de)?;
    preencher_ocorrencias(pool, hoje, anterior.as_ref().map(|a| a.0.as_str())).await?;

    let ativas: Vec<Task> = todas(pool).await?.into_iter().filter(|t| t.status != "done").collect();
    let (mut atrasadas, mut do_dia, mut recorrentes) = (0, 0, 0);
    for t in &ativas {
        let v = json!({ "plannedFor": t.planned_for, "deadline": t.deadline, "status": t.status });
        match port::bucket_of(v, hoje.to_string())?.as_str() {
            "atrasado" => atrasadas += 1,
            "hoje" => do_dia += 1,
            _ => {}
        }
        if t.frequency.is_some()
            && let Some(r) = regra(t)?
            && devida(hoje, &r)?
        {
            recorrentes += 1;
        }
    }

    let sugestoes = com_retry(|| suggestions::listar(pool, None, Some("pending"))).await.map_err(texto_de)?.len();
    let estagnadas = com_retry(|| tasks::estagnadas(pool))
        .await
        .map_err(texto_de)?
        .iter()
        .filter(|t| {
            let ultima = t.eventos.first().map_or(t.task.created_at, |e| e.created_at);
            (agora.0 - ultima.0).div_euclid(DIA_MS) >= DIAS_ESTAGNACAO
        })
        .count();
    // Só o que chegou desde o digest anterior; na primeira vez, 24 h.
    let corte = anterior.map_or(agora.0 - DIA_MS, |a| a.1.0);
    let emails = com_retry(|| email::listar(pool, Some("pendente"), None))
        .await
        .map_err(texto_de)?
        .iter()
        .filter(|e| e.created_at.0 > corte)
        .count();

    let texto = montar(&Contagens { atrasadas, hoje: do_dia, recorrentes, sugestoes, estagnadas, emails });
    if let Some(mensagem) = &texto {
        ntfy::enviar(&ntfy::Notificacao { titulo: "Tarefas — bom dia", mensagem, prioridade: 3, topico: None }).await?;
    }
    Ok(texto.unwrap_or_else(|| "nada digno de nota hoje".to_string()))
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Status> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    let hora = hora_local(agora);
    if &hora[..2] >= HORA_LIMITE {
        let detalhe = format!("corte de horário ({}h)", &hora[..2]);
        com_retry(|| jobrun::finalizar(pool, &run.id, Status::Pulado.gravado(), Some(&detalhe))).await?;
        return Ok(Status::Pulado);
    }

    let fim = match tentar(pool, agora, &hoje).await {
        Ok(detalhe) => com_retry(|| jobrun::finalizar(pool, &run.id, "ok", Some(&detalhe)))
            .await
            .map(|_| Status::Ok)
            .map_err(texto_de),
        Err(e) => Err(e),
    };
    match fim {
        Ok(status) => Ok(status),
        // O `catch` do TS também pega a falha do `finishJobRun` de cima.
        Err(mensagem) => {
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&mensagem))).await?;
            Ok(Status::Erro)
        }
    }
}
