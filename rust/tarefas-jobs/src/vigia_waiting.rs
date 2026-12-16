//! `lib/jobVigiaWaiting.ts` + `scripts/job-vigia-waiting.ts`: toda tarefa em
//! `waiting` sem data (ou com data vencida) volta para a agenda pelo
//! `plannedFor`, e sai um ntfy só com a lista.
//!
//! No TS só o envio do ntfy tem `try`. Erro na consulta ou num `update` derruba o
//! processo: o JobRun fica "em andamento" e os `update` anteriores ficam
//! gravados (um por um, sem transação e sem `comRetry`). Aqui o `?` faz o mesmo.

use tarefas_dados::modelos::Task;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, Resultado, SqlitePool, jobrun};

use crate::comum::{com_retry, dia_logico, proximo_dia};
use crate::ntfy;

pub const NOME: &str = "vigia-waiting";

#[derive(Debug, PartialEq)]
pub enum Status {
    Ok,
    Reagendadas,
    AlertaFalhou,
}

pub struct Saida {
    pub status: Status,
    pub reagendadas: usize,
}

impl Saida {
    pub fn linha(&self) -> String {
        let s = match self.status {
            Status::Ok => "ok",
            Status::Reagendadas => "reagendadas",
            Status::AlertaFalhou => "alerta_falhou",
        };
        format!("job-vigia-waiting: {s} ({} reagendada(s))", self.reagendadas)
    }
}

struct Achado {
    id: String,
    novo: String,
    linha: String,
}

/// `classificarWaiting` + a linha de `montarMensagem`.
///
/// Texto vazio segue o JS: `!plannedFor && !deadline` conta `""` como sem data,
/// mas `??` só troca o ausente, então `plannedFor = ""` com `deadline` vale `""`,
/// que é menor que qualquer dia ("vencida").
fn classificar(t: &Task, hoje: &str) -> Option<Achado> {
    let vazio = |v: &Option<String>| v.as_deref().is_none_or(str::is_empty);
    let referencia = t.planned_for.as_deref().or(t.deadline.as_deref());
    let (novo, quando) = if vazio(&t.planned_for) && vazio(&t.deadline) {
        (proximo_dia(hoje), "sem data nenhuma".to_string())
    } else {
        let referencia = referencia?;
        if referencia >= hoje {
            return None;
        }
        (hoje.to_string(), format!("data vencida ({referencia})"))
    };
    let linha = format!("• [{}] {}: {quando}; reagendada para {novo}", t.workspace, t.title);
    Some(Achado { id: t.id.clone(), novo, linha })
}

fn montar_mensagem(achados: &[Achado]) -> String {
    let linhas: Vec<&str> = achados.iter().map(|a| a.linha.as_str()).collect();
    format!(
        "{} tarefa(s) em \"aguardando\" estavam no limbo e voltaram para a agenda. \
         Em cada uma: confira se o que se espera já aconteceu, conclua, ou ponha uma nova data de verificação.\n{}",
        achados.len(),
        linhas.join("\n")
    )
}

/// O `findMany` do TS não tem `orderBy`: a ordem das linhas da mensagem é a do
/// plano do SQLite. Por isso o mesmo `SELECT` de todas as colunas, sem ORDER BY.
async fn em_waiting(pool: &SqlitePool) -> Resultado<Vec<Task>> {
    sqlx::query_as::<_, Task>(r#"SELECT * FROM "Task" WHERE "status" = ? AND "frequency" IS NULL"#)
        .bind("waiting")
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `prisma.task.update` cru: só `plannedFor` (e o `@updatedAt`), sem os efeitos
/// do `updateTask`. Linha sumida é erro (P2025 no Prisma).
async fn reagendar(pool: &SqlitePool, id: &str, novo: &str) -> Resultado<()> {
    let r = sqlx::query(r#"UPDATE "Task" SET "plannedFor" = ?, "updatedAt" = ? WHERE "id" = ?"#)
        .bind(novo)
        .bind(Ms::agora())
        .bind(id)
        .execute(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    if r.rows_affected() == 0 {
        return Err(Erro::NaoEncontrado(format!("Task {id}")));
    }
    Ok(())
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Saida> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    let waiting = em_waiting(pool).await?;
    let achados: Vec<Achado> = waiting.iter().filter_map(|t| classificar(t, &hoje)).collect();

    if achados.is_empty() {
        let detalhe = format!("{} em waiting, todas com data em dia", waiting.len());
        com_retry(|| jobrun::finalizar(pool, &run.id, "ok", Some(&detalhe))).await?;
        return Ok(Saida { status: Status::Ok, reagendadas: 0 });
    }

    for a in &achados {
        reagendar(pool, &a.id, &a.novo).await?;
    }

    let mensagem = montar_mensagem(&achados);
    let envio = ntfy::enviar(&ntfy::Notificacao {
        titulo: "Tarefas: aguardando sem data",
        mensagem: &mensagem,
        prioridade: 4,
        topico: None,
    })
    .await;

    let reagendadas = achados.len();
    if let Err(e) = envio {
        let detalhe = format!("{mensagem}\nntfy falhou: {e}");
        com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&detalhe))).await?;
        return Ok(Saida { status: Status::AlertaFalhou, reagendadas });
    }
    com_retry(|| jobrun::finalizar(pool, &run.id, "ok", Some(&mensagem))).await?;
    Ok(Saida { status: Status::Reagendadas, reagendadas })
}
