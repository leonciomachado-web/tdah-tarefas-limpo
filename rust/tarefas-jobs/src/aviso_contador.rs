//! Contador ligado: avisa quando passa do previsto e fecha quando as conversas do Claude daquela
//! tarefa terminaram. Roda a cada 5 minutos. O aviso nunca leva nome de tarefa.

use std::collections::HashMap;

use tarefas_dados::modelos::{SessaoClaude, TimeEntry};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, Resultado, SqlitePool, avisos, sessoes, tasks, timeentries};
use tarefas_transcripts::classificacao::{Estado, Identidade, SessaoParaClassificar, classificar_estado};
use tarefas_transcripts::sistema::{self, CandidatoIdentidade};

use crate::comum::{com_retry, dia_fechado, dia_logico, hora_local, inicio_do_dia, registrar_quieto};
use crate::ntfy;

pub const NOME: &str = "aviso-contador";
const TITULO: &str = "Tarefas: timer";
const PREFIXO: &str = "contador:";
const TETO_DO_DIA: i64 = 6;
const SEM_DURACAO_MIN: i64 = 45;
const MINUTO: i64 = 60_000;
/// Folga para a conversa registrada um pouco antes de o contador abrir.
const FOLGA_DA_CONVERSA: i64 = 2 * MINUTO;
const ESPERA_DEPOIS_DA_CONVERSA: i64 = 10 * MINUTO;

/// Quem confere se os processos das conversas ainda existem (PowerShell; os testes trocam).
pub type Identificar = fn(&[CandidatoIdentidade]) -> HashMap<String, Identidade>;

pub async fn executar(pool: &SqlitePool, agora: Ms) -> Resultado<(bool, String)> {
    rodar(pool, agora, sistema::confirmar_identidade_processos, async |texto: String| {
        ntfy::enviar(&ntfy::Notificacao { titulo: TITULO, mensagem: &texto, prioridade: 3, topico: None }).await
    })
    .await
}

pub async fn rodar(
    pool: &SqlitePool,
    agora: Ms,
    identificar: Identificar,
    enviar: impl AsyncFn(String) -> Result<(), String>,
) -> Resultado<(bool, String)> {
    let hoje = dia_logico(agora);
    let fim = tentar(pool, agora, &hoje, identificar, enviar).await;
    registrar_quieto(pool, NOME, &hoje, fim).await
}

async fn tentar(
    pool: &SqlitePool,
    agora: Ms,
    hoje: &str,
    identificar: Identificar,
    enviar: impl AsyncFn(String) -> Result<(), String>,
) -> Result<Option<String>, String> {
    let erro = |e: Erro| e.to_string();
    // Mais de 6 h é esquecimento: corta como o resto do app, em vez de avisar "faz 14 h".
    com_retry(|| timeentries::cortar_vencidas(pool, agora)).await.map_err(erro)?;
    let Some(contador) = com_retry(|| timeentries::aberta(pool)).await.map_err(erro)? else { return Ok(None) };
    if let Some(fim) = fim_das_conversas(pool, &contador, agora, identificar).await.map_err(erro)? {
        fechar(pool, &contador, fim).await.map_err(erro)?;
        return Ok(Some("contador fechado: a conversa do Claude terminou".to_string()));
    }

    let hora = hora_local(agora);
    if !("08:00"..="22:00").contains(&hora.as_str()) || dia_fechado(pool, hoje).await {
        return Ok(None);
    }
    let Some(tarefa) = com_retry(|| tasks::buscar_task(pool, &contador.task_id)).await.map_err(erro)? else {
        return Ok(None);
    };
    let previsto = tarefa.estimate_min.filter(|m| *m > 0).unwrap_or(SEM_DURACAO_MIN);
    let passados = (agora.0 - contador.started_at.0) / MINUTO;
    if passados < previsto {
        return Ok(None);
    }
    let chave_fim = format!("{PREFIXO}{}:fim", contador.id);
    let chave = if passados >= previsto + 60 {
        // O primeiro aviso já não faz sentido: fica marcado sem sair e sem contar no teto (hora zero).
        com_retry(|| avisos::marcar(pool, &chave_fim, Ms(0))).await.map_err(erro)?;
        format!("{PREFIXO}{}:mais60", contador.id)
    } else {
        chave_fim
    };
    let desde = inicio_do_dia(hoje);
    if com_retry(|| avisos::contar(pool, PREFIXO, desde)).await.map_err(erro)? >= TETO_DO_DIA
        || !com_retry(|| avisos::marcar(pool, &chave, agora)).await.map_err(erro)?
    {
        return Ok(None);
    }
    // Quantos já saíram, contando este: escolhe a variação seguinte à do anterior.
    let n = com_retry(|| avisos::contar(pool, PREFIXO, Ms(1))).await.map_err(erro)?;
    if let Err(e) = enviar(mensagem(n, passados)).await {
        com_retry(|| avisos::desmarcar(pool, &chave)).await.map_err(erro)?;
        return Err(e);
    }
    Ok(Some("aviso enviado".to_string()))
}

fn mensagem(n: i64, minutos: i64) -> String {
    let t = match (minutos / 60, minutos % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    };
    match n % 4 {
        0 => format!("{t} on this task. Go on, stop or switch?"),
        1 => format!("The timer says {t}. Still on this task?"),
        2 => format!("{t} on the same task. You can go on, stop or switch."),
        _ => format!("{t} have passed. Go on, or note where you stopped?"),
    }
}

/// Quando terminou a última conversa aberta para este contador, se já dá para fechá-lo. A conclusão
/// sobre cada conversa é a da tela Sessões: acabou quem tem `encerradaEm` ou cujo processo sumiu (e
/// aí grava `encerradaEm`, como a tela faria).
async fn fim_das_conversas(
    pool: &SqlitePool,
    contador: &TimeEntry,
    agora: Ms,
    identificar: Identificar,
) -> Resultado<Option<Ms>> {
    let mut da_tarefa: Vec<SessaoClaude> = com_retry(|| sessoes::listar(pool)).await?;
    da_tarefa.retain(|s| s.task_id.as_deref() == Some(contador.task_id.as_str()));
    let ligada = |s: &SessaoClaude| s.spawned_at.0 >= contador.started_at.0 - FOLGA_DA_CONVERSA;
    if !da_tarefa.iter().any(ligada) {
        return Ok(None);
    }

    let boot_atual = sistema::calcular_boot_at_arredondado(Ms::agora().0 as f64, sistema::uptime_s());
    let abertas: Vec<(&SessaoClaude, Option<f64>, Option<f64>)> = da_tarefa
        .iter()
        .filter(|s| s.encerrada_em.is_none())
        .map(|s| match s.spawn_pid {
            Some(pid) => (s, Some(pid as f64), s.boot_at.map(|b| b.0 as f64)),
            // Sem PID no banco: o sidecar, como a tela faz.
            None => {
                let pid = sistema::ler_pid_do_sidecar(&s.claude_session_id);
                (s, pid, pid.map(|_| boot_atual))
            }
        })
        .collect();
    let candidatos: Vec<CandidatoIdentidade> = abertas
        .iter()
        .filter_map(|(s, pid, boot)| {
            boot.filter(|b| *b >= boot_atual - 60_000.0)?;
            Some(CandidatoIdentidade {
                claude_session_id: s.claude_session_id.clone(),
                pid: (*pid)?,
                spawned_at_ms: s.spawned_at.0 as f64,
            })
        })
        .collect();
    let identidades = if candidatos.is_empty() {
        HashMap::new()
    } else {
        tokio::task::spawn_blocking(move || identificar(&candidatos))
            .await
            .map_err(|e| Erro::Recusa(e.to_string()))?
    };

    let mut terminou_agora = Vec::new();
    let mut prende = false;
    for (s, pid, boot) in &abertas {
        let para = SessaoParaClassificar {
            encerrada_em: None,
            spawn_pid: *pid,
            boot_at: *boot,
            boot_atual: Some(boot_atual),
            identidade: identidades.get(&s.claude_session_id).copied(),
        };
        match classificar_estado(&para, None, agora.0 as f64).0 {
            Estado::Encerrada => {
                com_retry(|| sessoes::encerrar(pool, &s.claude_session_id, agora)).await?;
                terminou_agora.push(s.id.clone());
            }
            // Uma conversa antiga sem como saber (PC reiniciado) não prende; a deste contador, sim.
            Estado::Indeterminada => prende |= ligada(s),
            _ => prende = true,
        }
    }
    if prende {
        return Ok(None);
    }
    let ultima = da_tarefa
        .iter()
        .filter(|s| ligada(s))
        .filter_map(|s| if terminou_agora.contains(&s.id) { Some(agora) } else { s.encerrada_em })
        .max_by_key(|m| m.0);
    let Some(ultima) = ultima.filter(|u| agora.0 - u.0 > ESPERA_DEPOIS_DA_CONVERSA) else { return Ok(None) };
    let mexeu = com_retry(|| tasks::listar_eventos(pool, &contador.task_id))
        .await?
        .iter()
        .any(|e| e.origem == "ui" && e.created_at.0 > ultima.0);
    Ok((!mexeu).then_some(Ms(ultima.0.max(contador.started_at.0))))
}

async fn fechar(pool: &SqlitePool, contador: &TimeEntry, fim: Ms) -> Resultado<()> {
    com_retry(|| async {
        sqlx::query(
            r#"UPDATE "TimeEntry" SET "endedAt" = ?, "endReason" = 'sessao_encerrada' WHERE "id" = ? AND "endedAt" IS NULL"#,
        )
        .bind(fim)
        .bind(&contador.id)
        .execute(pool)
        .await
        .map_err(Erro::de_sqlx)
    })
    .await?;
    Ok(())
}
