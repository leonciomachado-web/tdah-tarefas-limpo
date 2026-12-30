//! Peças que todo job usa: o dia lógico, o `comRetry` e o ping do monitor.

use std::future::Future;
use std::time::Duration;

use chrono::{NaiveDate, TimeZone, Utc};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, Resultado, SqlitePool, dia, jobrun, perfil};

/// `logicalDateForJob` / `todayCivilDate(new Date(agoraMs))`: o dia civil de
/// America/Sao_Paulo no instante dado (nunca no relógio da máquina). Hoje todos
/// os jobs viram o dia à meia-noite civil; o nome do job fica fora, como no TS.
pub fn dia_logico(agora: Ms) -> String {
    Utc.timestamp_millis_opt(agora.0)
        .single()
        .unwrap_or_default()
        .with_timezone(&chrono_tz::America::Sao_Paulo)
        .format("%Y-%m-%d")
        .to_string()
}

/// `horaLocalHHMM`: "HH:MM" em America/Sao_Paulo (meia-noite é "00:MM").
pub fn hora_local(agora: Ms) -> String {
    Utc.timestamp_millis_opt(agora.0)
        .single()
        .unwrap_or_default()
        .with_timezone(&chrono_tz::America::Sao_Paulo)
        .format("%H:%M")
        .to_string()
}

/// O instante em que o dia civil de São Paulo começou.
pub fn inicio_do_dia(hoje: &str) -> Ms {
    NaiveDate::parse_from_str(hoje, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|d| chrono_tz::America::Sao_Paulo.from_local_datetime(&d).earliest())
        .map_or(Ms(0), |d| Ms(d.timestamp_millis()))
}

/// `JobRun` das rotinas de poucos em poucos minutos: só quando há o que contar, ou erro novo. Erro
/// igual ao anterior do dia não repete; o primeiro sucesso depois de um erro fica registrado, para o
/// alerta sumir. Devolve se deu certo e a linha do log.
pub async fn registrar_quieto(
    pool: &SqlitePool,
    nome: &str,
    hoje: &str,
    r: Result<Option<String>, String>,
) -> Resultado<(bool, String)> {
    let ultimo = com_retry(|| jobrun::buscar(pool, nome, hoje)).await?;
    let falhava = ultimo.as_ref().is_some_and(|u| u.status == "error");
    let (ok, status, detalhe) = match &r {
        Ok(Some(d)) => (true, "ok", Some(d.as_str())),
        Ok(None) => (true, "ok", falhava.then_some("voltou ao normal")),
        Err(e) => {
            let repetido = falhava && ultimo.and_then(|u| u.detail).as_deref() == Some(e.as_str());
            (false, "error", (!repetido).then_some(e.as_str()))
        }
    };
    if let Some(d) = detalhe {
        let run = com_retry(|| jobrun::iniciar(pool, nome, hoje)).await?;
        com_retry(|| jobrun::finalizar(pool, &run.id, status, Some(d))).await?;
    }
    let texto = match &r {
        Ok(d) => d.as_deref().unwrap_or("nada a fazer"),
        Err(e) => e,
    };
    Ok((ok, format!("job-{nome}: {status} ({texto})")))
}

/// O dia já começou no app, ou já há observação de manhã de hoje. Banco sem a tabela `Dia` vale como não.
pub async fn manha_ja_feita(pool: &SqlitePool, hoje: &str) -> bool {
    if dia::buscar(pool, hoje).await.ok().flatten().is_some_and(|d| d.comecou_em.is_some()) {
        return true;
    }
    perfil::listar_observacoes(pool, None, Some(inicio_do_dia(hoje)))
        .await
        .is_ok_and(|v| v.iter().any(|o| o.texto.starts_with("check-in de manhã:")))
}

/// O dia já foi fechado no app.
pub async fn dia_fechado(pool: &SqlitePool, hoje: &str) -> bool {
    dia::buscar(pool, hoje).await.ok().flatten().is_some_and(|d| d.fechou_em.is_some())
}

/// `proximoDiaCivil`. A entrada é sempre o dia lógico, uma data válida.
pub fn proximo_dia(hoje: &str) -> String {
    NaiveDate::parse_from_str(hoje, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.succ_opt())
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| hoje.to_string())
}

/// SQLITE_BUSY (5) ou SQLITE_LOCKED (6), com ou sem código estendido.
fn eh_trava(e: &Erro) -> bool {
    match e {
        Erro::Banco(sqlx::Error::Database(db)) => {
            let codigo = db.code().and_then(|c| c.parse::<i64>().ok()).unwrap_or(-1);
            matches!(codigo & 0xff, 5 | 6) || db.message().contains("database is locked")
        }
        _ => false,
    }
}

/// `comRetry`: tenta de novo só em trava do SQLite, 2 vezes, com espera de
/// 200 ms e 400 ms. Qualquer outro erro sobe na hora (vira JobRun "error").
pub async fn com_retry<T, F, Fut>(mut f: F) -> Result<T, Erro>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, Erro>>,
{
    const TENTATIVAS: u64 = 2;
    let mut i = 0;
    loop {
        match f().await {
            Ok(v) => return Ok(v),
            Err(e) if eh_trava(&e) && i < TENTATIVAS => {
                tokio::time::sleep(Duration::from_millis(200 * (i + 1))).await;
                i += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Dead man's switch (healthchecks.io), o bloco que ficava na rotina `.cmd`:
/// se a variável existir, POST na URL (sucesso) ou na URL + `/fail` (saída
/// diferente de zero), com 10 s de limite. Falha do ping só vira um aviso no
/// log; nunca muda o código de saída do job.
pub async fn pingar_monitor(var: &str, sucesso: bool) {
    let Ok(base) = std::env::var(var) else { return };
    if base.is_empty() {
        return;
    }
    let (url, rotulo) = if sucesso {
        (base, "ping do monitor falhou")
    } else {
        (format!("{base}/fail"), "ping do monitor (fail) falhou")
    };
    let cliente = match reqwest::Client::builder().timeout(Duration::from_secs(10)).build() {
        Ok(c) => c,
        Err(e) => {
            println!("AVISO: {rotulo}: {e}");
            return;
        }
    };
    match cliente.post(&url).send().await.and_then(|r| r.error_for_status()) {
        Ok(_) => {}
        Err(e) => println!("AVISO: {rotulo}: {e}"),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn dia_vira_as_3h_utc() {
        // 02/12/2026 02:59:59.999Z = 01/12 23:59:59.999 em São Paulo (UTC-3, sem horário de verão).
        assert_eq!(dia_logico(Ms(1_796_180_399_999)), "2026-12-01");
        assert_eq!(dia_logico(Ms(1_796_180_400_000)), "2026-12-02");
    }

    #[test]
    fn meia_noite_e_zero_hora() {
        // 02/12/2026 03:30Z = 00:30 em São Paulo.
        assert_eq!(hora_local(Ms(1_796_182_200_000)), "00:30");
    }

    #[test]
    fn vira_mes_ano_e_bissexto() {
        assert_eq!(proximo_dia("2026-12-31"), "2027-01-01");
        assert_eq!(proximo_dia("2027-02-28"), "2027-03-01");
        assert_eq!(proximo_dia("2028-02-28"), "2028-02-29");
    }
}
