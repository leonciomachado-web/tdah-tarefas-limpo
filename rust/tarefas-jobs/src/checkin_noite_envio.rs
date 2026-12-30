//! `lib/jobCheckinNoiteEnvio.ts` + `lib/checkinNoite.ts`: depois do fim do
//! expediente, um ntfy por dia com a contagem do que ficou aberto. Só números,
//! nunca o título da tarefa (nome de caso ou de cliente).

use tarefas_dados::modelos::Task;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Resultado, SqlitePool, jobrun, settings, tasks};

use crate::comum::{com_retry, dia_fechado, dia_logico, hora_local};
use crate::ntfy;

pub const NOME: &str = "checkin-noite-envio";

#[derive(Debug, PartialEq)]
pub enum Status {
    Ok,
    Erro,
    Pulado,
}

impl Status {
    pub fn gravado(&self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Erro => "error",
            Status::Pulado => "skipped_stale",
        }
    }
}

/// `pendenciasDoDia`: as previstas para o dia (todas as tarefas lidas na ordem do `listTasks`).
pub(crate) async fn previstas_do_dia(pool: &SqlitePool, hoje: &str) -> Resultado<Vec<Task>> {
    let todas = tasks::listar_tasks(pool, None, None, None).await?;
    Ok(todas.into_iter().filter(|t| t.planned_for.as_deref() == Some(hoje)).collect())
}

/// `montarMensagemCheckinNoiteEnvio`: "waiting" fica fora da contagem e é citada à parte.
fn montar_mensagem(previstas: &[Task]) -> Option<String> {
    let aguardando = previstas.iter().filter(|t| t.status == "waiting").count();
    let abertas = previstas.iter().filter(|t| t.status != "done" && t.status != "waiting").count();
    if abertas == 0 {
        return None;
    }
    let do_dia = previstas.len() - aguardando;
    let (extra, alvo) = if aguardando > 0 {
        (format!(", mais {aguardando} aguardando"), " só as abertas")
    } else {
        (String::new(), "")
    };
    Some(format!(
        "{abertas} de {do_dia} tarefas de hoje em aberto{extra}. Às 23:30 o app sugere passar para amanhã{alvo}. Nada a fazer agora."
    ))
}

/// O miolo do `try`: devolve o desfecho e o `detail`.
async fn tentar(pool: &SqlitePool, agora: Ms, hoje: &str) -> Result<(Status, String), String> {
    let ja = com_retry(|| jobrun::algum_ok(pool, NOME, hoje)).await.map_err(|e| e.to_string())?;
    if ja.is_some() {
        return Ok((Status::Pulado, "já enviado hoje".to_string()));
    }
    if dia_fechado(pool, hoje).await {
        return Ok((Status::Pulado, "o dia já foi fechado no app".to_string()));
    }
    let ajustes = com_retry(|| settings::get_settings(pool)).await.map_err(|e| e.to_string())?;
    // Comparação de texto, como no TS.
    if hora_local(agora) < ajustes.work_end {
        return Ok((Status::Pulado, format!("antes do fim do expediente ({})", ajustes.work_end)));
    }
    let previstas = com_retry(|| previstas_do_dia(pool, hoje)).await.map_err(|e| e.to_string())?;
    let Some(texto) = montar_mensagem(&previstas) else {
        return Ok((Status::Ok, "nada pendente hoje".to_string()));
    };
    ntfy::enviar(&ntfy::Notificacao { titulo: "Tarefas: fechamento do dia", mensagem: &texto, prioridade: 3, topico: None }).await?;
    Ok((Status::Ok, texto))
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Status> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    let fim = match tentar(pool, agora, &hoje).await {
        Ok((status, detalhe)) => com_retry(|| jobrun::finalizar(pool, &run.id, status.gravado(), Some(&detalhe)))
            .await
            .map(|_| status)
            .map_err(|e| e.to_string()),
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
