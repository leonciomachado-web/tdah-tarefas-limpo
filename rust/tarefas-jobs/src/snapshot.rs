//! `tarefas-jobs snapshot <origem> <destino>` (F7): substitui `backup-tarefas-db-snapshot.mjs`.
//! Mesma saida: uma linha JSON e codigo 0 (ok) ou 1 (falha).
//!
//! D5: usa `VACUUM INTO` em vez da Online Backup API. A copia sai compactada, entao
//! `totalPages` e o do destino e pode ser menor que o da origem.

use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection};
use std::path::Path;

async fn abrir(caminho: &Path) -> Result<SqliteConnection, sqlx::Error> {
    SqliteConnectOptions::new().filename(caminho).read_only(true).connect().await
}

/// Copia o banco e confere a copia. Devolve o numero de paginas dela.
pub async fn copiar(origem: &Path, destino: &Path) -> Result<i64, String> {
    // Nunca por cima: um destino que ja existe pode ser outro backup.
    if destino.exists() {
        return Err(format!("o destino ja existe: {}", destino.display()));
    }
    let alvo = destino.to_str().ok_or("destino com caminho invalido")?;
    let mut src = abrir(origem).await.map_err(|e| format!("nao abriu a origem ({}): {e}", origem.display()))?;
    sqlx::query("VACUUM INTO ?1").bind(alvo).execute(&mut src).await.map_err(|e| e.to_string())?;
    src.close().await.map_err(|e| e.to_string())?;

    let mut copia = abrir(destino).await.map_err(|e| e.to_string())?;
    let integridade: String =
        sqlx::query_scalar("PRAGMA integrity_check").fetch_one(&mut copia).await.map_err(|e| e.to_string())?;
    if integridade != "ok" {
        return Err(format!("integrity_check retornou \"{integridade}\", esperado \"ok\""));
    }
    let paginas = sqlx::query_scalar("PRAGMA page_count").fetch_one(&mut copia).await.map_err(|e| e.to_string())?;
    copia.close().await.map_err(|e| e.to_string())?;
    Ok(paginas)
}

pub async fn executar(origem: &str, destino: &str) -> i32 {
    let (linha, codigo) = match copiar(Path::new(origem), Path::new(destino)).await {
        Ok(n) => (serde_json::json!({ "ok": true, "totalPages": n, "integrity": "ok" }), 0),
        Err(e) => (serde_json::json!({ "ok": false, "error": e }), 1),
    };
    println!("{linha}");
    codigo
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn copia_com_escritor_aberto_e_nao_sobrescreve() {
        let dir = std::env::temp_dir().join(format!("tarefas-snapshot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (origem, destino) = (dir.join("origem.db"), dir.join("copia.db"));

        // Escritor em WAL que fica aberto, como o app: as linhas ainda estao no -wal.
        let mut escritor = SqliteConnectOptions::new()
            .filename(&origem)
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .connect()
            .await
            .unwrap();
        for sql in ["CREATE TABLE t(x)", "INSERT INTO t VALUES (1), (2), (3)"] {
            sqlx::query(sql).execute(&mut escritor).await.unwrap();
        }

        assert!(copiar(&origem, &destino).await.unwrap() > 0);
        let mut copia = abrir(&destino).await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM t").fetch_one(&mut copia).await.unwrap();
        assert_eq!(n, 3);
        copia.close().await.unwrap();

        assert!(copiar(&origem, &destino).await.unwrap_err().contains("ja existe"));
        assert!(copiar(&dir.join("nao-existe.db"), &dir.join("outra.db")).await.is_err());

        escritor.close().await.unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
