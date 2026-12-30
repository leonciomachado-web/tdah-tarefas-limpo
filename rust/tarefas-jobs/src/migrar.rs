//! `tarefas-jobs migrar [pasta]`: cria ou atualiza o banco de `DATABASE_URL` sem Node. Aplica em ordem os
//! `<nome>/migration.sql` e anota na `_prisma_migrations`, no formato do Prisma, para o
//! `prisma migrate deploy` reconhecer o que já foi feito. Rodar de novo não muda nada.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection, Row};
use tarefas_dados::tempo::Ms;

/// O mesmo `CREATE TABLE` do Prisma, letra por letra: o esquema final é comparado por texto.
const TABELA: &str = r#"CREATE TABLE IF NOT EXISTS "_prisma_migrations" (
    "id"                    TEXT PRIMARY KEY NOT NULL,
    "checksum"              TEXT NOT NULL,
    "finished_at"           DATETIME,
    "migration_name"        TEXT NOT NULL,
    "logs"                  TEXT,
    "rolled_back_at"        DATETIME,
    "started_at"            DATETIME NOT NULL DEFAULT current_timestamp,
    "applied_steps_count"   INTEGER UNSIGNED NOT NULL DEFAULT 0
)"#;

/// `<app>\migrations` (pacote) ou `<app>\prisma\migrations` (repositório).
pub fn pasta_padrao(raiz: &Path) -> PathBuf {
    let pacote = raiz.join("migrations");
    if pacote.is_dir() { pacote } else { raiz.join("prisma").join("migrations") }
}

/// Nome e conteúdo de cada migração, na ordem dos nomes.
fn ler(pasta: &Path) -> Result<Vec<(String, String)>, String> {
    let falha = |e: std::io::Error| format!("pasta das migrações {}: {e}", pasta.display());
    let mut v = Vec::new();
    for entrada in std::fs::read_dir(pasta).map_err(falha)? {
        let entrada = entrada.map_err(falha)?;
        let sql = entrada.path().join("migration.sql");
        if sql.is_file() {
            let texto = std::fs::read_to_string(&sql).map_err(falha)?;
            v.push((entrada.file_name().to_string_lossy().into_owned(), texto));
        }
    }
    if v.is_empty() {
        return Err(format!("nenhuma migração em {}", pasta.display()));
    }
    v.sort();
    Ok(v)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn banco(e: sqlx::Error) -> String {
    format!("banco: {e}")
}

/// Aplica uma migração e a sua anotação juntas. `Ok(false)` = já estava aplicada.
async fn aplicar(c: &mut SqliteConnection, nome: &str, sql: &str) -> Result<bool, String> {
    let anterior = sqlx::query(
        "SELECT checksum, finished_at IS NULL AS incompleta FROM _prisma_migrations \
         WHERE migration_name = ? AND rolled_back_at IS NULL",
    )
    .bind(nome)
    .fetch_optional(&mut *c)
    .await
    .map_err(banco)?;
    let checksum = hex(&Sha256::digest(sql.as_bytes()));
    if let Some(linha) = anterior {
        if linha.get::<bool, _>("incompleta") {
            return Err(format!("a migração {nome} ficou pela metade; restaure o banco da cópia"));
        }
        if linha.get::<String, _>("checksum") != checksum {
            eprintln!("aviso: {nome} já aplicada com outro conteúdo (pode ser só o fim de linha)");
        }
        return Ok(false);
    }
    let inicio = Ms::agora().0;
    sqlx::raw_sql(sql).execute(&mut *c).await.map_err(|e| format!("{nome}: {e}"))?;
    sqlx::query(
        "INSERT INTO _prisma_migrations (id, checksum, finished_at, migration_name, started_at, applied_steps_count) \
         VALUES (lower(hex(randomblob(16))), ?, ?, ?, ?, 1)",
    )
    .bind(checksum)
    .bind(Ms::agora().0)
    .bind(nome)
    .bind(inicio)
    .execute(&mut *c)
    .await
    .map_err(banco)?;
    Ok(true)
}

/// Devolve os nomes aplicados nesta rodada.
pub async fn migrar(url: &str, pasta: &Path) -> Result<Vec<String>, String> {
    let migracoes = ler(pasta)?;
    let caminho = url.strip_prefix("file:").unwrap_or(url);
    // Sem chaves estrangeiras: as migrações que refazem tabela contam com isso, como no Prisma.
    let mut c = SqliteConnectOptions::from_str(&format!("sqlite://{caminho}"))
        .map_err(banco)?
        .create_if_missing(true)
        .foreign_keys(false)
        .busy_timeout(Duration::from_secs(5))
        .connect()
        .await
        .map_err(banco)?;
    let (tabelas, anotadas): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(name = '_prisma_migrations'), 0) FROM sqlite_master \
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
    )
    .fetch_one(&mut c)
    .await
    .map_err(banco)?;
    if tabelas > 0 && anotadas == 0 {
        return Err("o banco já tem tabelas e não diz quais migrações recebeu: nada foi alterado".into());
    }
    sqlx::raw_sql(TABELA).execute(&mut c).await.map_err(banco)?;
    let mut aplicadas = Vec::new();
    for (nome, sql) in &migracoes {
        // IMMEDIATE: duas rodadas juntas não aplicam a mesma migração.
        sqlx::raw_sql("BEGIN IMMEDIATE").execute(&mut c).await.map_err(banco)?;
        let r = aplicar(&mut c, nome, sql).await;
        let fim = if r.is_ok() { "COMMIT" } else { "ROLLBACK" };
        sqlx::raw_sql(fim).execute(&mut c).await.map_err(banco)?;
        if r? {
            aplicadas.push(nome.clone());
        }
    }
    c.close().await.map_err(banco)?;
    Ok(aplicadas)
}

/// O comando: código 0 ok, 1 erro.
pub async fn executar(pasta: Option<&str>) -> i32 {
    let url = std::env::var("DATABASE_URL").ok().filter(|u| !u.is_empty());
    let Some(url) = url else {
        eprintln!("migrar: DATABASE_URL não definido");
        return 1;
    };
    let pasta = pasta.map_or_else(|| pasta_padrao(tarefas_api::raiz_do_app()), PathBuf::from);
    match migrar(&url, &pasta).await {
        Ok(v) => {
            println!("migrar: ok ({} aplicada(s))", v.len());
            0
        }
        Err(e) => {
            eprintln!("migrar: {e}");
            1
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("tarefas-migrar-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn do_repositorio() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations")
    }

    async fn tudo(url: &str) -> Vec<String> {
        let pool = tarefas_dados::conectar(url).await.unwrap();
        let v = sqlx::query_scalar(
            "SELECT COALESCE(sql, name) FROM sqlite_master UNION ALL \
             SELECT id || checksum || finished_at || started_at FROM _prisma_migrations ORDER BY 1",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        pool.close().await;
        v
    }

    #[tokio::test]
    async fn cria_o_banco_vazio_e_repetir_nao_altera() {
        let dir = pasta("novo");
        let url = format!("file:{}", dir.join("t.db").display());
        let primeira = migrar(&url, &do_repositorio()).await.unwrap();
        assert_eq!(primeira.len(), ler(&do_repositorio()).unwrap().len());
        let antes = tudo(&url).await;
        assert!(migrar(&url, &do_repositorio()).await.unwrap().is_empty());
        assert_eq!(tudo(&url).await, antes);
        let pool = tarefas_dados::conectar(&url).await.unwrap();
        let tarefas: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM Task").fetch_one(&pool).await.unwrap();
        assert_eq!(tarefas, 0);
        pool.close().await;
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn migracao_com_erro_nao_deixa_metade() {
        let dir = pasta("erro");
        for (nome, sql) in [("1_a", "CREATE TABLE a (x);"), ("2_b", "CREATE TABLE b (x); CREATE TABLE a (x);")] {
            std::fs::create_dir(dir.join(nome)).unwrap();
            std::fs::write(dir.join(nome).join("migration.sql"), sql).unwrap();
        }
        let url = format!("file:{}", dir.join("t.db").display());
        assert!(migrar(&url, &dir).await.unwrap_err().starts_with("2_b"));
        let v = tudo(&url).await.join("\n");
        assert!(v.contains("CREATE TABLE a") && !v.contains("CREATE TABLE b"), "{v}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn banco_com_tabelas_sem_anotacao_fica_como_esta() {
        let dir = pasta("alheio");
        let url = format!("file:{}", dir.join("t.db").display());
        let mut c = SqliteConnectOptions::from_str(&format!("sqlite://{}", dir.join("t.db").display()))
            .unwrap()
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        sqlx::raw_sql("CREATE TABLE outra (x)").execute(&mut c).await.unwrap();
        c.close().await.unwrap();
        assert!(migrar(&url, &do_repositorio()).await.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
