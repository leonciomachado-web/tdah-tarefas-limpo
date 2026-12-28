//! `mcp-remoto/oauth/armazem.ts`: armazém de OAuth em arquivo SQLite PRÓPRIO (nunca tarefas.db).
//! Guarda só HASHES (SHA-256) de segredo, código e token. O relógio é injetável (segundos).
//!
//! Diferença de estrutura em relação ao TS: o Node roda numa thread só, então "consumir" e "emitir"
//! eram duas chamadas seguidas sem intervalo. Aqui há várias threads: as duas coisas ficam na MESMA
//! transação (`trocar_codigo`, `renovar`), senão uma revogação por reuso podia passar entre elas.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow};
use sqlx::{Row, Sqlite, SqliteConnection, SqlitePool, Transaction};
use subtle::ConstantTimeEq;

pub const TTL_CODIGO_S: i64 = 5 * 60;
pub const TTL_ACESSO_S: i64 = 60 * 60;
pub const TTL_RENOVACAO_S: i64 = 30 * 24 * 60 * 60;
/// Validade absoluta da família, contada do login com Google. A rotação não estende. (O TS não tem.)
pub const TTL_FAMILIA_S: i64 = 90 * 24 * 60 * 60;
pub const TTL_ESTADO_GOOGLE_S: i64 = 10 * 60;
/// Idas ao Google pendentes ao mesmo tempo. `/authorize` é anônimo: sem teto o arquivo incha.
pub const TETO_ESTADOS_GOOGLE: i64 = 1000;

/// Relógio em segundos desde 1970.
pub type Relogio = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn relogio_do_sistema() -> Relogio {
    Arc::new(|| chrono::Utc::now().timestamp())
}

pub fn sha256_hex(valor: &str) -> String {
    Sha256::digest(valor.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// `bytes` aleatórios do sistema, em base64url. Sem fonte de aleatoriedade: aborta (falha fechada).
pub fn aleatorio(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("sem fonte de aleatoriedade do sistema");
    URL_SAFE_NO_PAD.encode(buf)
}

#[derive(Debug, Clone, PartialEq)]
pub struct PedidoClaude {
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub state_claude: Option<String>,
    pub resource: Option<String>,
    pub scopes: Vec<String>,
}

impl PedidoClaude {
    fn para_json(&self) -> String {
        let mut v = json!({
            "clientId": self.client_id,
            "redirectUri": self.redirect_uri,
            "codeChallenge": self.code_challenge,
            "scopes": self.scopes,
        });
        if let Some(s) = &self.state_claude {
            v["stateClaude"] = json!(s);
        }
        if let Some(r) = &self.resource {
            v["resource"] = json!(r);
        }
        v.to_string()
    }

    fn de_json(texto: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(texto).ok()?;
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Some(Self {
            client_id: s("clientId")?,
            redirect_uri: s("redirectUri")?,
            code_challenge: s("codeChallenge")?,
            state_claude: s("stateClaude"),
            resource: s("resource"),
            scopes: v.get("scopes")?.as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        })
    }
}

/// Par emitido. Sem `Debug`: os valores são segredos.
pub struct Tokens {
    pub acesso: String,
    pub renovacao: String,
    pub scopes: Vec<String>,
    /// Segundos de vida do token de acesso (menos de 1 h perto do fim da família).
    pub expira_em: i64,
}

/// O que `revogar_tudo` encontrou ainda válido.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Revogados {
    pub acessos: i64,
    pub renovacoes: i64,
    pub codigos: i64,
    pub logins: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Recusa {
    CodigoInvalido,
    RedirectNaoConfere,
    ResourceNaoConfere,
    RenovacaoInvalida,
    /// Token de renovação apresentado pela segunda vez: a família foi revogada.
    Reuso,
}

#[derive(Debug, Clone)]
pub struct Acesso {
    pub client_id: String,
    pub scopes: Vec<String>,
    pub expira: i64,
    pub resource: Option<String>,
}

const SQL: &str = "
CREATE TABLE IF NOT EXISTS cliente (
  id TEXT PRIMARY KEY,
  segredo_hash TEXT NOT NULL,
  criado_em INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS estado_google (
  estado_hash TEXT PRIMARY KEY,
  nonce TEXT NOT NULL,
  pedido TEXT NOT NULL,
  expira INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS codigo (
  hash TEXT PRIMARY KEY,
  pedido TEXT NOT NULL,
  familia TEXT NOT NULL,
  limite_familia INTEGER,
  expira INTEGER NOT NULL,
  usado INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS acesso (
  hash TEXT PRIMARY KEY,
  client_id TEXT NOT NULL,
  familia TEXT NOT NULL,
  limite_familia INTEGER,
  resource TEXT,
  scopes TEXT NOT NULL,
  expira INTEGER NOT NULL,
  revogado INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS renovacao (
  hash TEXT PRIMARY KEY,
  client_id TEXT NOT NULL,
  familia TEXT NOT NULL,
  limite_familia INTEGER,
  resource TEXT,
  scopes TEXT NOT NULL,
  expira INTEGER NOT NULL,
  usado INTEGER NOT NULL DEFAULT 0,
  revogado INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS revogacao (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  geracao INTEGER NOT NULL
);
INSERT OR IGNORE INTO revogacao (id, geracao) VALUES (1, 0);
";

type R<T> = Result<T, sqlx::Error>;

fn separar(escopos: &str) -> Vec<String> {
    escopos.split(' ').filter(|s| !s.is_empty()).map(str::to_string).collect()
}

async fn revogar_familia(c: &mut SqliteConnection, familia: &str) -> R<()> {
    sqlx::query("UPDATE acesso SET revogado = 1 WHERE familia = ?").bind(familia).execute(&mut *c).await?;
    sqlx::query("UPDATE renovacao SET revogado = 1 WHERE familia = ?").bind(familia).execute(&mut *c).await?;
    Ok(())
}

pub struct Armazem {
    pool: SqlitePool,
    agora: Relogio,
}

impl Armazem {
    pub async fn abrir(caminho: &Path, agora: Relogio) -> R<Self> {
        if let Some(pai) = caminho.parent() {
            std::fs::create_dir_all(pai).map_err(sqlx::Error::Io)?;
        }
        let opcoes = SqliteConnectOptions::new()
            .filename(caminho)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new().max_connections(1).connect_with(opcoes).await?;
        sqlx::raw_sql(SQL).execute(&pool).await?;
        let armazem = Self { pool, agora };
        armazem.limpar_expirados().await?;
        Ok(armazem)
    }

    /// Só abre um `oauth.db` que já existe: não cria arquivo nem tabela.
    pub async fn abrir_existente(caminho: &Path, agora: Relogio) -> R<Self> {
        let opcoes = SqliteConnectOptions::new()
            .filename(caminho)
            .create_if_missing(false)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new().max_connections(1).connect_with(opcoes).await?;
        Ok(Self { pool, agora })
    }

    /// Revoga todos os tokens e apaga códigos e logins pendentes, numa transação só. O cliente fica.
    /// O contador de geração impede que um retorno do Google já em curso emita código depois.
    pub async fn revogar_tudo(&self) -> R<Revogados> {
        let t = (self.agora)();
        let mut tx = self.transacao().await?;
        let mut n = [0i64; 4];
        for (i, sql) in [
            "SELECT COUNT(*) FROM acesso WHERE revogado = 0 AND expira >= ?",
            "SELECT COUNT(*) FROM renovacao WHERE revogado = 0 AND usado = 0 AND expira >= ?",
            "SELECT COUNT(*) FROM codigo WHERE usado = 0 AND expira >= ?",
            "SELECT COUNT(*) FROM estado_google WHERE expira >= ?",
        ]
        .into_iter()
        .enumerate()
        {
            n[i] = sqlx::query(sql).bind(t).fetch_one(&mut *tx).await?.get(0);
        }
        for sql in [
            "UPDATE acesso SET revogado = 1",
            "UPDATE renovacao SET revogado = 1",
            "DELETE FROM codigo",
            "DELETE FROM estado_google",
        ] {
            sqlx::query(sql).execute(&mut *tx).await?;
        }
        let r = sqlx::query("UPDATE revogacao SET geracao = geracao + 1 WHERE id = 1").execute(&mut *tx).await?;
        if r.rows_affected() != 1 {
            return Err(sqlx::Error::RowNotFound);
        }
        tx.commit().await?;
        Ok(Revogados { acessos: n[0], renovacoes: n[1], codigos: n[2], logins: n[3] })
    }

    /// Muda a cada `revogar_tudo`.
    pub async fn geracao(&self) -> R<i64> {
        Ok(sqlx::query("SELECT geracao FROM revogacao WHERE id = 1").fetch_one(&self.pool).await?.get(0))
    }

    pub async fn fechar(&self) {
        self.pool.close().await;
    }

    // BEGIN IMMEDIATE: a trava de escrita vem antes da leitura. Se o futuro for abandonado, há rollback.
    async fn transacao(&self) -> R<Transaction<'static, Sqlite>> {
        self.pool.begin_with("BEGIN IMMEDIATE").await
    }

    pub async fn limpar_expirados(&self) -> R<()> {
        let t = (self.agora)();
        sqlx::query("DELETE FROM estado_google WHERE expira < ?").bind(t).execute(&self.pool).await?;
        // Margem de 1 dia, para detectar reuso logo depois da troca.
        for sql in [
            "DELETE FROM codigo WHERE expira < ?",
            "DELETE FROM acesso WHERE expira < ?",
            "DELETE FROM renovacao WHERE expira < ?",
        ] {
            sqlx::query(sql).bind(t - 86_400).execute(&self.pool).await?;
        }
        Ok(())
    }

    // ---- cliente (um só, pré-cadastrado)
    pub async fn id_do_cliente(&self) -> R<Option<String>> {
        Ok(sqlx::query("SELECT id FROM cliente LIMIT 1").fetch_optional(&self.pool).await?.map(|r| r.get(0)))
    }

    pub async fn existe_cliente(&self) -> R<bool> {
        Ok(self.id_do_cliente().await?.is_some())
    }

    /// `false` se já existe um cliente (nada é gravado).
    pub async fn cadastrar_cliente(&self, id: &str, segredo: &str) -> R<bool> {
        let mut tx = self.transacao().await?;
        if sqlx::query("SELECT 1 FROM cliente LIMIT 1").fetch_optional(&mut *tx).await?.is_some() {
            return Ok(false);
        }
        sqlx::query("INSERT INTO cliente (id, segredo_hash, criado_em) VALUES (?, ?, ?)")
            .bind(id)
            .bind(sha256_hex(segredo))
            .bind((self.agora)())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Comparação em tempo constante. Cliente desconhecido também gasta o hash.
    pub async fn segredo_confere(&self, client_id: &str, segredo: &str) -> R<bool> {
        let linha = sqlx::query("SELECT segredo_hash FROM cliente WHERE id = ?")
            .bind(client_id)
            .fetch_optional(&self.pool)
            .await?;
        let existe = linha.is_some();
        let esperado: String = linha.map_or_else(|| sha256_hex("sem-cliente"), |r| r.get(0));
        let igual: bool = esperado.as_bytes().ct_eq(sha256_hex(segredo).as_bytes()).into();
        Ok(existe && igual)
    }

    // ---- estado da ida ao Google (uso único)
    /// Apaga os vencidos e grava. `false` = teto atingido: nada é gravado nem apagado dos pendentes.
    pub async fn guardar_estado_google(&self, estado: &str, nonce: &str, pedido: &PedidoClaude) -> R<bool> {
        self.limpar_expirados().await?;
        // Contagem e inserção numa instrução só, sem intervalo entre as duas.
        let r = sqlx::query(
            "INSERT INTO estado_google (estado_hash, nonce, pedido, expira)
             SELECT ?, ?, ?, ? WHERE (SELECT COUNT(*) FROM estado_google) < ?",
        )
            .bind(sha256_hex(estado))
            .bind(nonce)
            .bind(pedido.para_json())
            .bind((self.agora)() + TTL_ESTADO_GOOGLE_S)
            .bind(TETO_ESTADOS_GOOGLE)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() == 1)
    }

    /// `(nonce, pedido, geração)`. Apaga o estado mesmo vencido.
    pub async fn consumir_estado_google(&self, estado: &str) -> R<Option<(String, PedidoClaude, i64)>> {
        let h = sha256_hex(estado);
        let mut tx = self.transacao().await?;
        let Some(r) = sqlx::query("SELECT nonce, pedido, expira FROM estado_google WHERE estado_hash = ?")
            .bind(&h)
            .fetch_optional(&mut *tx)
            .await?
        else {
            return Ok(None);
        };
        sqlx::query("DELETE FROM estado_google WHERE estado_hash = ?").bind(&h).execute(&mut *tx).await?;
        let geracao: i64 =
            sqlx::query("SELECT geracao FROM revogacao WHERE id = 1").fetch_one(&mut *tx).await?.get(0);
        tx.commit().await?;
        if r.get::<i64, _>(2) < (self.agora)() {
            return Ok(None);
        }
        Ok(PedidoClaude::de_json(&r.get::<String, _>(1)).map(|p| (r.get(0), p, geracao)))
    }

    // ---- código de autorização (uso único, 5 min)
    /// Chamado logo após o login com Google: aqui nasce a família e o prazo dela. `None` = houve
    /// `revogar_tudo` desde que o login foi consumido.
    pub async fn emitir_codigo(&self, pedido: &PedidoClaude, geracao: i64) -> R<Option<String>> {
        let codigo = aleatorio(32);
        let t = (self.agora)();
        let r = sqlx::query(
            "INSERT INTO codigo (hash, pedido, familia, limite_familia, expira, usado)
             SELECT ?, ?, ?, ?, ?, 0 WHERE (SELECT geracao FROM revogacao WHERE id = 1) = ?",
        )
        .bind(sha256_hex(&codigo))
        .bind(pedido.para_json())
        .bind(aleatorio(16))
        .bind(t + TTL_FAMILIA_S)
        .bind(t + TTL_CODIGO_S)
        .bind(geracao)
        .execute(&self.pool)
        .await?;
        Ok((r.rows_affected() == 1).then_some(codigo))
    }

    async fn linha_do_codigo(c: &mut SqliteConnection, hash: &str) -> R<Option<SqliteRow>> {
        sqlx::query("SELECT pedido, familia, expira, usado, limite_familia FROM codigo WHERE hash = ?")
            .bind(hash)
            .fetch_optional(c)
            .await
    }

    /// Lido ANTES da troca, para o PKCE (não consome). Código já usado = reuso: revoga a família.
    pub async fn ler_codigo(&self, codigo: &str) -> R<Option<PedidoClaude>> {
        let mut tx = self.transacao().await?;
        let Some(r) = Self::linha_do_codigo(&mut tx, &sha256_hex(codigo)).await? else { return Ok(None) };
        if r.get::<i64, _>(3) == 1 {
            revogar_familia(&mut tx, &r.get::<String, _>(1)).await?;
            tx.commit().await?;
            return Ok(None);
        }
        if r.get::<i64, _>(2) < (self.agora)() {
            return Ok(None);
        }
        Ok(PedidoClaude::de_json(&r.get::<String, _>(0)))
    }

    /// Consome o código e emite o par na mesma transação. Divergência de redirect_uri ou resource
    /// também consome o código.
    pub async fn trocar_codigo(
        &self,
        codigo: &str,
        client_id: &str,
        redirect_uri: Option<&str>,
        resource: Option<&str>,
    ) -> R<Result<Tokens, Recusa>> {
        let h = sha256_hex(codigo);
        let mut tx = self.transacao().await?;
        let Some(r) = Self::linha_do_codigo(&mut tx, &h).await? else { return Ok(Err(Recusa::CodigoInvalido)) };
        let familia: String = r.get(1);
        if r.get::<i64, _>(3) == 1 {
            revogar_familia(&mut tx, &familia).await?;
            tx.commit().await?;
            return Ok(Err(Recusa::CodigoInvalido));
        }
        sqlx::query("UPDATE codigo SET usado = 1 WHERE hash = ?").bind(&h).execute(&mut *tx).await?;
        let vencido = r.get::<i64, _>(2) < (self.agora)();
        // Sem o prazo da família não se emite nada.
        let limite = r.get::<Option<i64>, _>(4).filter(|l| *l > (self.agora)());
        let resultado = match (PedidoClaude::de_json(&r.get::<String, _>(0)), limite) {
            (Some(p), Some(limite)) if !vencido && p.client_id == client_id => {
                if redirect_uri.is_some_and(|u| u != p.redirect_uri) {
                    Err(Recusa::RedirectNaoConfere)
                } else if matches!((resource, p.resource.as_deref()), (Some(a), Some(b)) if a != b) {
                    Err(Recusa::ResourceNaoConfere)
                } else {
                    let familia = (familia.as_str(), limite);
                    Ok(self.emitir_par(&mut tx, client_id, familia, p.scopes, p.resource.as_deref()).await?)
                }
            }
            _ => Err(Recusa::CodigoInvalido),
        };
        tx.commit().await?;
        Ok(resultado)
    }

    // ---- tokens
    async fn emitir_par(
        &self,
        c: &mut SqliteConnection,
        client_id: &str,
        (familia, limite): (&str, i64),
        scopes: Vec<String>,
        resource: Option<&str>,
    ) -> R<Tokens> {
        let acesso = aleatorio(32);
        let renovacao = aleatorio(32);
        let t = (self.agora)();
        let esc = scopes.join(" ");
        let expira_acesso = (t + TTL_ACESSO_S).min(limite);
        sqlx::query("INSERT INTO acesso (hash, client_id, familia, limite_familia, resource, scopes, expira, revogado) VALUES (?, ?, ?, ?, ?, ?, ?, 0)")
            .bind(sha256_hex(&acesso))
            .bind(client_id)
            .bind(familia)
            .bind(limite)
            .bind(resource)
            .bind(&esc)
            .bind(expira_acesso)
            .execute(&mut *c)
            .await?;
        sqlx::query("INSERT INTO renovacao (hash, client_id, familia, limite_familia, resource, scopes, expira, usado, revogado) VALUES (?, ?, ?, ?, ?, ?, ?, 0, 0)")
            .bind(sha256_hex(&renovacao))
            .bind(client_id)
            .bind(familia)
            .bind(limite)
            .bind(resource)
            .bind(&esc)
            .bind((t + TTL_RENOVACAO_S).min(limite))
            .execute(&mut *c)
            .await?;
        Ok(Tokens { acesso, renovacao, scopes, expira_em: expira_acesso - t })
    }

    /// `None` para token desconhecido, revogado ou vencido.
    pub async fn ler_acesso(&self, token: &str) -> R<Option<Acesso>> {
        let linha = sqlx::query("SELECT client_id, scopes, resource, expira, revogado, limite_familia FROM acesso WHERE hash = ?")
            .bind(sha256_hex(token))
            .fetch_optional(&self.pool)
            .await?;
        Ok(linha.and_then(|r| {
            let expira: i64 = r.get(3);
            let t = (self.agora)();
            let na_familia = r.get::<Option<i64>, _>(5).is_some_and(|l| l > t);
            (r.get::<i64, _>(4) != 1 && expira >= t && na_familia).then(|| Acesso {
                client_id: r.get(0),
                scopes: separar(&r.get::<String, _>(1)),
                expira,
                resource: r.get(2),
            })
        }))
    }

    /// Rotação: consome o token de renovação e emite o par novo. Token já usado = reuso: revoga a
    /// família inteira.
    pub async fn renovar(&self, token: &str, client_id: &str) -> R<Result<Tokens, Recusa>> {
        let h = sha256_hex(token);
        let mut tx = self.transacao().await?;
        let Some(r) = sqlx::query("SELECT client_id, familia, resource, scopes, expira, usado, revogado, limite_familia FROM renovacao WHERE hash = ?")
            .bind(&h)
            .fetch_optional(&mut *tx)
            .await?
        else {
            return Ok(Err(Recusa::RenovacaoInvalida));
        };
        if r.get::<String, _>(0) != client_id || r.get::<i64, _>(6) == 1 {
            return Ok(Err(Recusa::RenovacaoInvalida));
        }
        let familia: String = r.get(1);
        if r.get::<i64, _>(5) == 1 {
            revogar_familia(&mut tx, &familia).await?;
            tx.commit().await?;
            return Ok(Err(Recusa::Reuso));
        }
        // Fim do prazo da família (ou prazo ausente): revoga tudo dela. Antes da validade do token.
        let t = (self.agora)();
        let Some(limite) = r.get::<Option<i64>, _>(7).filter(|l| *l > t) else {
            revogar_familia(&mut tx, &familia).await?;
            tx.commit().await?;
            return Ok(Err(Recusa::RenovacaoInvalida));
        };
        if r.get::<i64, _>(4) < t {
            return Ok(Err(Recusa::RenovacaoInvalida));
        }
        sqlx::query("UPDATE renovacao SET usado = 1 WHERE hash = ?").bind(&h).execute(&mut *tx).await?;
        let resource: Option<String> = r.get(2);
        let par = self
            .emitir_par(&mut tx, client_id, (&familia, limite), separar(&r.get::<String, _>(3)), resource.as_deref())
            .await?;
        tx.commit().await?;
        Ok(Ok(par))
    }

    /// Revoga pelo valor do token (acesso ou renovação): derruba a família inteira. Sempre silencioso.
    pub async fn revogar_por_token(&self, token: &str, client_id: &str) -> R<()> {
        let h = sha256_hex(token);
        let mut tx = self.transacao().await?;
        for sql in [
            "SELECT client_id, familia FROM acesso WHERE hash = ?",
            "SELECT client_id, familia FROM renovacao WHERE hash = ?",
        ] {
            if let Some(r) = sqlx::query(sql).bind(&h).fetch_optional(&mut *tx).await?
                && r.get::<String, _>(0) == client_id
            {
                revogar_familia(&mut tx, &r.get::<String, _>(1)).await?;
            }
        }
        tx.commit().await
    }
}
