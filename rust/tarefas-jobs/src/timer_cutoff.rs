//! `lib/jobTimerCutoff.ts` + `scripts/job-timer-cutoff.ts`: rede de segurança
//! diária do corte de 6h dos timers esquecidos. Nenhuma lógica de corte própria:
//! chama o mesmo `cortar_vencidas` que o início de timer usa.

use tarefas_dados::tempo::Ms;
use tarefas_dados::{Resultado, SqlitePool, jobrun, timeentries};

use crate::comum::{com_retry, dia_logico};

pub const NOME: &str = "timer-cutoff";
pub const VAR_PING: &str = "TAREFAS_TIMER_CUTOFF_PING";

pub struct Saida {
    pub ok: bool,
    pub cortadas: u64,
}

impl Saida {
    /// A linha que o script TS imprime no fim.
    pub fn linha(&self) -> String {
        let status = if self.ok { "ok" } else { "error" };
        format!("job-timer-cutoff: {status} ({} entrada(s) cortada(s))", self.cortadas)
    }
}

/// `runJobTimerCutoff(agoraMs)`. `Err` só quando nem o JobRun nasce (no TS, a
/// rejeição sem tratamento derruba o processo com código 1).
pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Saida> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    // O `try` do TS cobre o corte E o `finishJobRun("ok")`: se gravar o "ok"
    // falhar, cai no mesmo `catch` (JobRun "error", linha de erro, saída 1).
    let tentativa = async {
        let n = com_retry(|| timeentries::cortar_vencidas(pool, agora)).await?;
        let detalhe = format!("{n} entrada(s) cortada(s)");
        com_retry(|| jobrun::finalizar(pool, &run.id, "ok", Some(&detalhe))).await?;
        Ok::<u64, tarefas_dados::Erro>(n)
    };
    match tentativa.await {
        Ok(n) => Ok(Saida { ok: true, cortadas: n }),
        Err(e) => {
            // D5: o TS grava a mensagem do Prisma; aqui vai a do sqlx.
            let msg = e.to_string();
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&msg))).await?;
            Ok(Saida { ok: false, cortadas: 0 })
        }
    }
}
