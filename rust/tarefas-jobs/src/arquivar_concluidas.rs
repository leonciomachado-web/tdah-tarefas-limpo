//! `scripts/arquivar-concluidas.ts --executar`: backup `VACUUM INTO` conferido e
//! só então o arquivamento (`tarefas_dados::arquivo`). Não grava JobRun.
//!
//! Só o caminho da rotina foi portado. `--listar`, `--restaurar` e o plano sem
//! `--executar` são uso manual e continuam no script TS.
//!
//! Os argumentos do script viram variáveis que a rotina `.cmd` define:
//! `TAREFAS_ARQUIVO_DB` (`--arquivo`) e `BACKUP_DIR` (`--backup-dir`).

use std::path::Path;

use chrono::{Local, TimeZone, Utc};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{Connection, SqlitePool};
use tarefas_dados::arquivo::{self, DIAS_PADRAO, OpcoesRodada, Relatorio};
use tarefas_dados::tempo::Ms;

pub const NOME: &str = "arquivar-concluidas";
pub const VAR_PING: &str = "TAREFAS_ARQUIVAR_PING";
pub const VAR_ARQUIVO: &str = "TAREFAS_ARQUIVO_DB";
pub const VAR_BACKUP: &str = "BACKUP_DIR";

/// `carimbo`: hora local da máquina, como o `Date` do script.
fn carimbo(agora: Ms) -> String {
    Local
        .timestamp_millis_opt(agora.0)
        .single()
        .unwrap_or_default()
        .format("%Y%m%d-%H%M")
        .to_string()
}

fn texto(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// `fazerBackup`: `VACUUM INTO` num arquivo novo (nunca sobrescreve), depois
/// `integrity_check` e contagem de tarefas na cópia.
async fn fazer_backup(pool: &SqlitePool, pasta: &str, agora: Ms) -> Result<String, String> {
    std::fs::create_dir_all(pasta).map_err(texto)?;
    let destino = Path::new(pasta).join(format!("tarefas-{}.db", carimbo(agora)));
    let destino = destino.to_string_lossy().into_owned();
    if Path::new(&destino).exists() {
        return Err(format!("Backup {destino} já existe; não sobrescrevo."));
    }
    sqlx::query("VACUUM INTO ?").bind(&destino).execute(pool).await.map_err(texto)?;
    let total: i64 = sqlx::query_scalar(r#"SELECT COUNT(*) FROM "Task""#).fetch_one(pool).await.map_err(texto)?;

    // Conexão própria, sem o `conectar` da casa: ele ligaria WAL na cópia.
    let opcoes = SqliteConnectOptions::new().filename(&destino);
    let mut copia = SqliteConnection::connect_with(&opcoes).await.map_err(texto)?;
    let conferida: Result<(String, i64), sqlx::Error> = async {
        let integridade = sqlx::query_scalar("PRAGMA integrity_check").fetch_one(&mut copia).await?;
        let total_copia = sqlx::query_scalar(r#"SELECT COUNT(*) FROM "Task""#).fetch_one(&mut copia).await?;
        Ok((integridade, total_copia))
    }
    .await;
    let _ = copia.close().await;
    let (integridade, total_copia) = conferida.map_err(texto)?;
    if integridade != "ok" || total_copia != total {
        return Err(format!("Backup não confere (integridade {integridade}; tarefas {total_copia} de {total})."));
    }
    Ok(destino)
}

fn imprimir(r: &Relatorio) {
    let corte = Utc.timestamp_millis_opt(r.corte_ms).single().unwrap_or_default();
    println!("EXECUTADO | corte: {}", corte.format("%Y-%m-%dT%H:%M:%S%.3fZ"));
    println!(
        "Concluídas candidatas: {} | puladas por vínculo: {} | WorkLog candidatos: {}",
        r.candidatas,
        r.puladas.len(),
        r.work_logs_candidatos
    );
    for p in r.puladas.iter().take(20) {
        println!("  pulada {}: {}", p.id, p.motivo);
    }
    println!(
        "Arquivadas: {} (contador somado em {}) | mudaram durante a rodada: {} | WorkLog arquivados: {}",
        r.arquivadas, r.contadores_somados, r.mudaram_durante_a_rodada, r.work_logs_arquivados
    );
}

/// A rodada da rotina. A linha do backup sai antes de arquivar, para ficar no
/// log mesmo que o arquivamento falhe.
pub async fn rodar(pool: &SqlitePool, caminho_arquivo: &str, pasta_backup: &str, agora: Ms) -> Result<(), String> {
    let backup = fazer_backup(pool, pasta_backup, agora).await?;
    println!("Backup conferido: {backup}");
    let op = OpcoesRodada { caminho_arquivo, agora, dias: DIAS_PADRAO, executar: true, incluir_worklog: true };
    let relatorio = arquivo::rodar_arquivamento(pool, op).await.map_err(texto)?;
    imprimir(&relatorio);
    Ok(())
}
