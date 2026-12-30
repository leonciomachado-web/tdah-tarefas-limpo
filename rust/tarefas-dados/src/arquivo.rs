//! Arquivamento: `lib/arquivoTarefas.ts`. Tarefas concluídas antigas e WorkLog
//! antigo vão para um banco SQLite SEPARADO (o "arquivo").
//!
//! Ordem de segurança por tarefa, igual ao TS: (1) grava no arquivo
//! (`INSERT OR IGNORE`, repetir é seguro); (2) numa transação IMMEDIATE do
//! banco de execução, confere que a tarefa continua igual, soma o contador do
//! objetivo e apaga. Se a tarefa mudou entre (1) e (2), a cópia sai do arquivo.
//!
//! Armadilhas conferidas contra o SQL do Prisma (F2_LOG_SQL, 30/11/2026):
//! - o contador `Goal.concluidasArquivadas` é SQL cru e NÃO mexe em `updatedAt`;
//! - a restauração grava a tarefa com TODAS as colunas literais, inclusive
//!   `createdAt` e `updatedAt` do payload (o Prisma respeita o valor explícito);
//! - o banco de arquivo usa UMA conexão (BEGIN e COMMIT na mesma), aberta e
//!   fechada a cada operação, como o `DatabaseSync` do TS;
//! - o DDL é a mesma string do TS.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteJournalMode};
use sqlx::{Connection, QueryBuilder, Row, Sqlite, SqlitePool};

use crate::foco::Foco;
use crate::modelos::{Suggestion, Task, TaskEvento, TaskOcorrencia, TimeEntry};
use crate::tempo::Ms;
use crate::{Erro, Resultado, sessoes, suggestions, tasks, worklog};

pub const DIAS_PADRAO: i64 = 7;
const DIA_MS: i64 = 24 * 60 * 60 * 1000;
const LOTE_WORKLOG: i64 = 500;

const DDL: &str = r#"
    CREATE TABLE IF NOT EXISTS TaskArquivada (
      id TEXT PRIMARY KEY,
      arquivadaEm INTEGER NOT NULL,
      completedAt INTEGER NOT NULL,
      goalId TEXT,
      workspace TEXT NOT NULL,
      title TEXT NOT NULL,
      payload TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS TaskArquivada_completedAt_idx ON TaskArquivada(completedAt);
    CREATE INDEX IF NOT EXISTS TaskArquivada_goalId_idx ON TaskArquivada(goalId);
    CREATE TABLE IF NOT EXISTS WorkLogArquivado (
      id TEXT PRIMARY KEY,
      arquivadoEm INTEGER NOT NULL,
      sessionId TEXT NOT NULL,
      promptId TEXT,
      cwd TEXT NOT NULL,
      workspace TEXT,
      summary TEXT,
      source TEXT NOT NULL,
      createdAt INTEGER NOT NULL,
      promotedTaskId TEXT
    );
    CREATE INDEX IF NOT EXISTS WorkLogArquivado_sessionId_idx ON WorkLogArquivado(sessionId);
    CREATE INDEX IF NOT EXISTS WorkLogArquivado_createdAt_idx ON WorkLogArquivado(createdAt);
  "#;

pub fn corte_em_ms(agora: Ms, dias: i64) -> Ms {
    Ms(agora.0 - dias * DIA_MS)
}

/// `abrirArquivo`: cria o arquivo se faltar, WAL, `busy_timeout` 5 s e o DDL.
pub async fn abrir_arquivo(caminho: &str) -> Resultado<SqliteConnection> {
    let opcoes = SqliteConnectOptions::from_str(&format!("sqlite://{caminho}"))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(5));
    let mut conn = SqliteConnection::connect_with(&opcoes).await.map_err(Erro::de_sqlx)?;
    sqlx::raw_sql(DDL).execute(&mut conn).await.map_err(Erro::de_sqlx)?;
    Ok(conn)
}

/// `sessoesComWorkLogArquivado`: vazio se não há caminho ou arquivo (e NÃO cria o arquivo).
pub async fn sessoes_com_worklog_arquivado(caminho: Option<&str>) -> Resultado<BTreeSet<String>> {
    let Some(caminho) = caminho.filter(|c| std::path::Path::new(c).exists()) else {
        return Ok(BTreeSet::new());
    };
    let mut arq = abrir_arquivo(caminho).await?;
    let r = sqlx::query_scalar::<_, String>("SELECT DISTINCT sessionId FROM WorkLogArquivado")
        .fetch_all(&mut arq)
        .await
        .map_err(Erro::de_sqlx);
    let _ = arq.close().await;
    Ok(r?.into_iter().collect())
}

// --- Planejamento ---------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Pulada {
    pub id: String,
    pub motivo: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plano {
    pub corte_ms: i64,
    pub task_ids: Vec<String>,
    pub puladas: Vec<Pulada>,
    pub work_logs: i64,
}

/// O `Set` do TS em ordem de inserção: `delete` mantém a ordem do resto.
struct Lote {
    ids: Vec<String>,
    puladas: Vec<Pulada>,
}

impl Lote {
    fn tem(&self, id: &str) -> bool {
        self.ids.iter().any(|i| i == id)
    }
    fn pular(&mut self, id: &str, motivo: String) {
        if let Some(pos) = self.ids.iter().position(|i| i == id) {
            self.ids.remove(pos);
            self.puladas.push(Pulada { id: id.to_string(), motivo });
        }
    }
}

fn em_lista<'a>(qb: &mut QueryBuilder<'a, Sqlite>, ids: &[String]) {
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(id.clone());
    }
}

#[derive(sqlx::FromRow)]
struct Ligada {
    id: String,
    #[sqlx(rename = "parentId")]
    parent_id: Option<String>,
    #[sqlx(rename = "dependsOnId")]
    depends_on_id: Option<String>,
}

pub async fn planejar(pool: &SqlitePool, agora: Ms, dias: i64) -> Resultado<Plano> {
    let corte = corte_em_ms(agora, dias);
    let candidatas = sqlx::query_scalar::<_, String>(
        r#"SELECT "id" FROM "Task" WHERE ("status" = ? AND "frequency" IS NULL AND "completedAt" < ?)"#,
    )
    .bind("done")
    .bind(corte)
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    let mut lote = Lote { ids: candidatas, puladas: Vec::new() };

    // Sugestão pendente ou timer aberto: deixa a tarefa onde está.
    for s in suggestions::pendentes_das_tasks(pool, &lote.ids).await? {
        if let Some(t) = s.task_id {
            lote.pular(&t, "tem sugestão pendente".into());
        }
    }
    if !lote.ids.is_empty() {
        let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT "id", "taskId" FROM "TimeEntry" WHERE ("taskId" IN ("#);
        em_lista(&mut qb, &lote.ids);
        qb.push(r#") AND "endedAt" IS NULL)"#);
        let abertos = qb.build().fetch_all(pool).await.map_err(Erro::de_sqlx)?;
        for linha in abertos {
            let t: String = linha.try_get("taskId").map_err(Erro::de_sqlx)?;
            lote.pular(&t, "tem timer aberto".into());
        }
    }

    // Filha ou dependente FORA do lote prende a tarefa; repete até estabilizar.
    loop {
        let ids = lote.ids.clone();
        if ids.is_empty() {
            break;
        }
        let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT "id", "parentId", "dependsOnId" FROM "Task" WHERE ("parentId" IN ("#);
        em_lista(&mut qb, &ids);
        qb.push(r#") OR "dependsOnId" IN ("#);
        em_lista(&mut qb, &ids);
        qb.push("))");
        let ligadas = qb.build_query_as::<Ligada>().fetch_all(pool).await.map_err(Erro::de_sqlx)?;
        let mut mudou = false;
        for l in ligadas {
            if lote.tem(&l.id) {
                continue;
            }
            if let Some(p) = l.parent_id.as_deref().filter(|p| lote.tem(p)) {
                lote.pular(p, format!("tem tarefa ligada fora do lote ({})", l.id));
                mudou = true;
            }
            if let Some(d) = l.depends_on_id.as_deref().filter(|d| lote.tem(d)) {
                lote.pular(d, format!("tem tarefa que depende dela fora do lote ({})", l.id));
                mudou = true;
            }
        }
        if !mudou {
            break;
        }
    }

    let work_logs = worklog::contar_antes_de(pool, corte).await?;
    let task_ids = ordenar_para_arquivar(pool, lote.ids).await?;
    Ok(Plano { corte_ms: corte.0, task_ids, puladas: lote.puladas, work_logs })
}

/// Quem APONTA (filha, dependente) sai antes do alvo (pai, tarefa de que
/// depende): apagar o pai antes zeraria o `parentId` da filha (SetNull).
async fn ordenar_para_arquivar(pool: &SqlitePool, ids: Vec<String>) -> Resultado<Vec<String>> {
    if ids.len() < 2 {
        return Ok(ids);
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT "id", "parentId", "dependsOnId" FROM "Task" WHERE "id" IN ("#);
    em_lista(&mut qb, &ids);
    qb.push(")");
    let linhas = qb.build_query_as::<Ligada>().fetch_all(pool).await.map_err(Erro::de_sqlx)?;
    let no_lote: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut alvos: HashMap<String, Vec<String>> = HashMap::new();
    let mut pendentes: HashMap<String, i64> = HashMap::new();
    for l in linhas {
        let lista: Vec<String> = [l.parent_id, l.depends_on_id]
            .into_iter()
            .flatten()
            .filter(|a| no_lote.contains(a.as_str()) && *a != l.id)
            .collect();
        for a in &lista {
            *pendentes.entry(a.clone()).or_insert(0) += 1;
        }
        alvos.insert(l.id, lista);
    }
    let mut pronta: VecDeque<String> =
        ids.iter().filter(|i| pendentes.get(*i).copied().unwrap_or(0) == 0).cloned().collect();
    let mut ordem: Vec<String> = Vec::new();
    while let Some(atual) = pronta.pop_front() {
        for a in alvos.get(&atual).cloned().unwrap_or_default() {
            let n = pendentes.get(&a).copied().unwrap_or(0) - 1;
            pendentes.insert(a.clone(), n);
            if n == 0 {
                pronta.push_back(a);
            }
        }
        ordem.push(atual);
    }
    // Ciclo (não esperado): o que sobrar entra no fim, na ordem original.
    for i in ids {
        if !ordem.contains(&i) {
            ordem.push(i);
        }
    }
    Ok(ordem)
}

/// `temColunaContador`: a migration de `Goal.concluidasArquivadas` foi aplicada?
pub async fn tem_coluna_contador(pool: &SqlitePool) -> Resultado<bool> {
    let colunas = sqlx::query(r#"PRAGMA table_info("Goal")"#).fetch_all(pool).await.map_err(Erro::de_sqlx)?;
    Ok(colunas.iter().any(|c| c.try_get::<String, _>("name").is_ok_and(|n| n == "concluidasArquivadas")))
}

// --- Arquivar uma tarefa ----------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PayloadRef<'a> {
    task: &'a Task,
    eventos: &'a [TaskEvento],
    ocorrencias: &'a [TaskOcorrencia],
    time_entries: &'a [TimeEntry],
    suggestions: &'a [Suggestion],
    sessao_ids: Vec<String>,
    /// Ausente no payload quando a tarefa não tinha linha (e nos payloads antigos).
    #[serde(skip_serializing_if = "Option::is_none")]
    foco: Option<Foco>,
}

/// Binário novo com banco velho: sem a tabela `TaskFoco`, vale como vazio.
async fn tem_tabela_foco(pool: &SqlitePool) -> Resultado<bool> {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'TaskFoco'")
        .fetch_one(pool)
        .await
        .map(|n| n > 0)
        .map_err(Erro::de_sqlx)
}

/// `arquivarTarefa`: "arquivada" | "ja-nao-existe" | "mudou-durante-a-rodada".
pub async fn arquivar_tarefa(
    pool: &SqlitePool,
    arq: &mut SqliteConnection,
    id: &str,
    agora: Ms,
) -> Resultado<&'static str> {
    let Some(tarefa) = tasks::buscar_task(pool, id).await? else {
        return Ok("ja-nao-existe");
    };
    let Some(completed_at) = tarefa.completed_at.filter(|_| tarefa.status == "done") else {
        return Ok("mudou-durante-a-rodada");
    };
    let eventos = sqlx::query_as::<_, TaskEvento>(r#"SELECT * FROM "TaskEvento" WHERE "taskId" = ?"#)
        .bind(id)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    let ocorrencias = sqlx::query_as::<_, TaskOcorrencia>(r#"SELECT * FROM "TaskOcorrencia" WHERE "taskId" = ?"#)
        .bind(id)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    let time_entries = sqlx::query_as::<_, TimeEntry>(r#"SELECT * FROM "TimeEntry" WHERE "taskId" = ?"#)
        .bind(id)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    let sugestoes = suggestions::listar_da_task(pool, id).await?;
    let sessao_ids = sessoes::ids_da_task(pool, id).await?.into_iter().map(|s| s.id).collect();
    let foco = if tem_tabela_foco(pool).await? {
        sqlx::query_as::<_, Foco>(r#"SELECT * FROM "TaskFoco" WHERE "taskId" = ?"#)
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(Erro::de_sqlx)?
    } else {
        None
    };
    let payload = PayloadRef {
        task: &tarefa,
        eventos: &eventos,
        ocorrencias: &ocorrencias,
        time_entries: &time_entries,
        suggestions: &sugestoes,
        sessao_ids,
        foco,
    };
    let json = serde_json::to_string(&payload).map_err(|e| Erro::Recusa(format!("payload: {e}")))?;

    // (1) arquivo primeiro; repetir é seguro.
    sqlx::query(
        "INSERT OR IGNORE INTO TaskArquivada (id, arquivadaEm, completedAt, goalId, workspace, title, payload) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(agora.0)
    .bind(completed_at.0)
    .bind(&tarefa.goal_id)
    .bind(&tarefa.workspace)
    .bind(&tarefa.title)
    .bind(&json)
    .execute(&mut *arq)
    .await
    .map_err(Erro::de_sqlx)?;

    // (2) banco de execução: confere, soma o contador e apaga, tudo ou nada.
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(Erro::de_sqlx)?;
    let atual = sqlx::query_as::<_, (String, Option<Ms>, Ms)>(
        r#"SELECT "status", "completedAt", "updatedAt" FROM "Task" WHERE "id" = ? LIMIT 1"#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(Erro::de_sqlx)?;
    let igual = matches!(&atual, Some((s, c, u)) if s == "done" && *c == Some(completed_at) && *u == tarefa.updated_at);
    if igual {
        if let Some(goal_id) = &tarefa.goal_id {
            sqlx::query(r#"UPDATE "Goal" SET "concluidasArquivadas" = "concluidasArquivadas" + 1 WHERE "id" = ?"#)
                .bind(goal_id)
                .execute(&mut *tx)
                .await
                .map_err(Erro::de_sqlx)?;
        }
        sqlx::query(r#"DELETE FROM "Task" WHERE "id" = ?"#)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(Erro::de_sqlx)?;
    }
    tx.commit().await.map_err(Erro::de_sqlx)?;
    if !igual {
        // A tarefa mudou depois da cópia: a cópia no arquivo não vale.
        sqlx::query("DELETE FROM TaskArquivada WHERE id = ?")
            .bind(id)
            .execute(&mut *arq)
            .await
            .map_err(Erro::de_sqlx)?;
        return Ok("mudou-durante-a-rodada");
    }
    Ok("arquivada")
}

// --- Arquivar WorkLog ---------------------------------------------------------

/// `arquivarWorkLogs`: lotes de 500 por `createdAt`; só apaga do banco de
/// execução o que o arquivo confirmou.
pub async fn arquivar_worklogs(pool: &SqlitePool, arq: &mut SqliteConnection, corte: Ms, agora: Ms) -> Resultado<i64> {
    let mut total = 0;
    loop {
        let lote = worklog::lote_antes_de(pool, corte, LOTE_WORKLOG).await?;
        if lote.is_empty() {
            break;
        }
        let mut tx = arq.begin().await.map_err(Erro::de_sqlx)?;
        for w in &lote {
            sqlx::query(
                "INSERT OR IGNORE INTO WorkLogArquivado (id, arquivadoEm, sessionId, promptId, cwd, workspace, summary, source, createdAt, promotedTaskId) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&w.id)
            .bind(agora.0)
            .bind(&w.session_id)
            .bind(&w.prompt_id)
            .bind(&w.cwd)
            .bind(&w.workspace)
            .bind(&w.summary)
            .bind(&w.source)
            .bind(w.created_at.0)
            .bind(&w.promoted_task_id)
            .execute(&mut *tx)
            .await
            .map_err(Erro::de_sqlx)?;
        }
        tx.commit().await.map_err(Erro::de_sqlx)?;

        let ids: Vec<String> = lote.into_iter().map(|w| w.id).collect();
        let mut qb = QueryBuilder::<Sqlite>::new("SELECT id FROM WorkLogArquivado WHERE id IN (");
        em_lista(&mut qb, &ids);
        qb.push(")");
        let confirmados: HashSet<String> = qb
            .build_query_scalar::<String>()
            .fetch_all(&mut *arq)
            .await
            .map_err(Erro::de_sqlx)?
            .into_iter()
            .collect();
        let apagar: Vec<String> = ids.iter().filter(|i| confirmados.contains(*i)).cloned().collect();
        if apagar.len() != ids.len() {
            return Err(Erro::Recusa("Arquivo não confirmou todos os WorkLog do lote; nada mais foi apagado.".into()));
        }
        worklog::apagar(pool, &apagar).await?;
        total += apagar.len() as i64;
    }
    Ok(total)
}

// --- Rodada completa --------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Relatorio {
    pub executou: bool,
    pub corte_ms: i64,
    pub candidatas: usize,
    pub puladas: Vec<Pulada>,
    pub arquivadas: i64,
    pub mudaram_durante_a_rodada: i64,
    pub work_logs_arquivados: i64,
    pub work_logs_candidatos: i64,
    pub contadores_somados: i64,
}

pub struct OpcoesRodada<'a> {
    pub caminho_arquivo: &'a str,
    pub agora: Ms,
    pub dias: i64,
    pub executar: bool,
    pub incluir_worklog: bool,
}

pub async fn rodar_arquivamento(pool: &SqlitePool, op: OpcoesRodada<'_>) -> Resultado<Relatorio> {
    let plano = planejar(pool, op.agora, op.dias).await?;
    let mut relatorio = Relatorio {
        executou: op.executar,
        corte_ms: plano.corte_ms,
        candidatas: plano.task_ids.len(),
        puladas: plano.puladas.clone(),
        arquivadas: 0,
        mudaram_durante_a_rodada: 0,
        work_logs_arquivados: 0,
        work_logs_candidatos: plano.work_logs,
        contadores_somados: 0,
    };
    if !op.executar {
        return Ok(relatorio);
    }
    if !tem_coluna_contador(pool).await? {
        return Err(Erro::Recusa(
            "A coluna Goal.concluidasArquivadas não existe neste banco. Aplique a migration do contador (passo 2) antes de arquivar."
                .into(),
        ));
    }
    let mut arq = abrir_arquivo(op.caminho_arquivo).await?;
    let r = rodar_com_arquivo(pool, &mut arq, &plano, &op, &mut relatorio).await;
    let _ = arq.close().await;
    r.map(|()| relatorio)
}

async fn rodar_com_arquivo(
    pool: &SqlitePool,
    arq: &mut SqliteConnection,
    plano: &Plano,
    op: &OpcoesRodada<'_>,
    relatorio: &mut Relatorio,
) -> Resultado<()> {
    let com_objetivo: HashSet<String> = if plano.task_ids.is_empty() {
        HashSet::new()
    } else {
        let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT "id" FROM "Task" WHERE ("id" IN ("#);
        em_lista(&mut qb, &plano.task_ids);
        qb.push(r#") AND "goalId" IS NOT NULL)"#);
        qb.build_query_scalar::<String>().fetch_all(pool).await.map_err(Erro::de_sqlx)?.into_iter().collect()
    };
    for id in &plano.task_ids {
        match arquivar_tarefa(pool, arq, id, op.agora).await? {
            "arquivada" => {
                relatorio.arquivadas += 1;
                if com_objetivo.contains(id) {
                    relatorio.contadores_somados += 1;
                }
            }
            "mudou-durante-a-rodada" => relatorio.mudaram_durante_a_rodada += 1,
            _ => {}
        }
    }
    if op.incluir_worklog {
        relatorio.work_logs_arquivados = arquivar_worklogs(pool, arq, Ms(plano.corte_ms), op.agora).await?;
    }
    Ok(())
}

// --- Consultar e restaurar ----------------------------------------------------

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ResumoArquivada {
    pub id: String,
    pub title: String,
    pub workspace: String,
    #[sqlx(rename = "goalId")]
    pub goal_id: Option<String>,
    #[sqlx(rename = "completedAt")]
    pub completed_at: i64,
}

pub async fn listar_arquivadas(
    arq: &mut SqliteConnection,
    busca: Option<&str>,
    limite: Option<i64>,
) -> Resultado<Vec<ResumoArquivada>> {
    let limite = limite.unwrap_or(50).clamp(1, 500);
    match busca.filter(|b| !b.is_empty()) {
        Some(b) => sqlx::query_as::<_, ResumoArquivada>(
            "SELECT id, title, workspace, goalId, completedAt FROM TaskArquivada WHERE title LIKE ? ORDER BY completedAt DESC LIMIT ?",
        )
        .bind(format!("%{b}%"))
        .bind(limite)
        .fetch_all(&mut *arq)
        .await
        .map_err(Erro::de_sqlx),
        None => sqlx::query_as::<_, ResumoArquivada>(
            "SELECT id, title, workspace, goalId, completedAt FROM TaskArquivada ORDER BY completedAt DESC LIMIT ?",
        )
        .bind(limite)
        .fetch_all(&mut *arq)
        .await
        .map_err(Erro::de_sqlx),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Payload {
    task: Task,
    eventos: Vec<TaskEvento>,
    ocorrencias: Vec<TaskOcorrencia>,
    time_entries: Vec<TimeEntry>,
    suggestions: Vec<Suggestion>,
    sessao_ids: Vec<String>,
    #[serde(default)]
    foco: Option<Foco>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restauracao {
    pub restaurada: bool,
    pub vinculos_limpos: Vec<String>,
}

/// `restaurarTarefa`: devolve a tarefa e o histórico ao banco de execução,
/// numa transação só. Vínculo cuja outra ponta sumiu vira nulo.
pub async fn restaurar_tarefa(pool: &SqlitePool, arq: &mut SqliteConnection, id: &str) -> Resultado<Restauracao> {
    let linha = sqlx::query_scalar::<_, String>("SELECT payload FROM TaskArquivada WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *arq)
        .await
        .map_err(Erro::de_sqlx)?;
    let Some(linha) = linha else {
        return Err(Erro::Recusa(format!("Tarefa {id} não está no arquivo.")));
    };
    if tasks::buscar_task(pool, id).await?.is_some() {
        return Err(Erro::Recusa(format!("Tarefa {id} já existe no banco de execução; não restaurei.")));
    }
    let p: Payload = serde_json::from_str(&linha).map_err(|e| Erro::Recusa(format!("payload: {e}")))?;
    let mut vinculos_limpos = Vec::new();
    let tem_foco = tem_tabela_foco(pool).await?;

    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(Erro::de_sqlx)?;
    let mut t = p.task.clone();
    for (campo, tabela) in [("parentId", "Task"), ("dependsOnId", "Task"), ("goalId", "Goal")] {
        let alvo = match campo {
            "parentId" => &mut t.parent_id,
            "dependsOnId" => &mut t.depends_on_id,
            _ => &mut t.goal_id,
        };
        let Some(id_alvo) = alvo.clone() else { continue };
        let existe = sqlx::query_scalar::<_, String>(&format!(r#"SELECT "id" FROM "{tabela}" WHERE "id" = ? LIMIT 1"#))
            .bind(&id_alvo)
            .fetch_optional(&mut *tx)
            .await
            .map_err(Erro::de_sqlx)?;
        if existe.is_none() {
            vinculos_limpos.push(format!("{campo}={id_alvo}"));
            *alvo = None;
        }
    }
    sqlx::query(
        r#"INSERT INTO "Task" ("id", "title", "description", "workspace", "status", "order", "createdAt", "updatedAt",
             "completedAt", "plannedFor", "plannedTime", "deadline", "deadlineTime", "estimateMin", "sourcePath",
             "priority", "parentId", "dependsOnId", "sourceSessionId", "googleEventId", "goalId", "frequency",
             "everyX", "startDate", "repeatDays")
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&t.id)
    .bind(&t.title)
    .bind(&t.description)
    .bind(&t.workspace)
    .bind(&t.status)
    .bind(t.order)
    .bind(t.created_at)
    .bind(t.updated_at)
    .bind(t.completed_at)
    .bind(&t.planned_for)
    .bind(&t.planned_time)
    .bind(&t.deadline)
    .bind(&t.deadline_time)
    .bind(t.estimate_min)
    .bind(&t.source_path)
    .bind(&t.priority)
    .bind(&t.parent_id)
    .bind(&t.depends_on_id)
    .bind(&t.source_session_id)
    .bind(&t.google_event_id)
    .bind(&t.goal_id)
    .bind(&t.frequency)
    .bind(t.every_x)
    .bind(&t.start_date)
    .bind(&t.repeat_days)
    .execute(&mut *tx)
    .await
    .map_err(Erro::de_sqlx)?;
    for e in &p.eventos {
        sqlx::query(
            r#"INSERT INTO "TaskEvento" ("id", "taskId", "campo", "valorAntigo", "valorNovo", "origem", "createdAt") VALUES (?, ?, ?, ?, ?, ?, ?)"#,
        )
        .bind(&e.id)
        .bind(&e.task_id)
        .bind(&e.campo)
        .bind(&e.valor_antigo)
        .bind(&e.valor_novo)
        .bind(&e.origem)
        .bind(e.created_at)
        .execute(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
    }
    for o in &p.ocorrencias {
        sqlx::query(
            r#"INSERT INTO "TaskOcorrencia" ("id", "taskId", "date", "isDue", "completed", "pausado", "createdAt") VALUES (?, ?, ?, ?, ?, ?, ?)"#,
        )
        .bind(&o.id)
        .bind(&o.task_id)
        .bind(&o.date)
        .bind(o.is_due)
        .bind(o.completed)
        .bind(o.pausado)
        .bind(o.created_at)
        .execute(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
    }
    for te in &p.time_entries {
        sqlx::query(r#"INSERT INTO "TimeEntry" ("id", "taskId", "startedAt", "endedAt", "endReason") VALUES (?, ?, ?, ?, ?)"#)
            .bind(&te.id)
            .bind(&te.task_id)
            .bind(te.started_at)
            .bind(te.ended_at)
            .bind(&te.end_reason)
            .execute(&mut *tx)
            .await
            .map_err(Erro::de_sqlx)?;
    }
    for s in &p.suggestions {
        sqlx::query(
            r#"INSERT INTO "Suggestion" ("id", "taskId", "kind", "value", "rationale", "batchId", "status", "createdAt", "decidedAt") VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
        )
        .bind(&s.id)
        .bind(&s.task_id)
        .bind(&s.kind)
        .bind(&s.value)
        .bind(&s.rationale)
        .bind(&s.batch_id)
        .bind(&s.status)
        .bind(s.created_at)
        .bind(s.decided_at)
        .execute(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
    }
    if let Some(foco) = p.foco.as_ref().filter(|_| tem_foco) {
        sqlx::query(
            r#"INSERT INTO "TaskFoco" ("taskId", "proximoPasso", "ondeParei", "ondePareiEm", "quemFaz", "prazoTipo", "atualizadoEm") VALUES (?, ?, ?, ?, ?, ?, ?)"#,
        )
        .bind(&foco.task_id)
        .bind(&foco.proximo_passo)
        .bind(&foco.onde_parei)
        .bind(foco.onde_parei_em)
        .bind(&foco.quem_faz)
        .bind(&foco.prazo_tipo)
        .bind(foco.atualizado_em)
        .execute(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
    }
    if !p.sessao_ids.is_empty() {
        let mut qb = QueryBuilder::<Sqlite>::new(r#"UPDATE "SessaoClaude" SET "taskId" = "#);
        qb.push_bind(id.to_string());
        qb.push(r#" WHERE ("id" IN ("#);
        em_lista(&mut qb, &p.sessao_ids);
        qb.push(r#") AND "taskId" IS NULL)"#);
        qb.build().execute(&mut *tx).await.map_err(Erro::de_sqlx)?;
    }
    // Contador: só desce se a tarefa estava contada (goalId original e o objetivo ainda existe).
    if let Some(goal_id) = &p.task.goal_id
        && t.goal_id.as_ref() == Some(goal_id)
    {
        sqlx::query(
            r#"UPDATE "Goal" SET "concluidasArquivadas" = CASE WHEN "concluidasArquivadas" > 0 THEN "concluidasArquivadas" - 1 ELSE 0 END WHERE "id" = ?"#,
        )
        .bind(goal_id)
        .execute(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
    }
    tx.commit().await.map_err(Erro::de_sqlx)?;
    sqlx::query("DELETE FROM TaskArquivada WHERE id = ?")
        .bind(id)
        .execute(&mut *arq)
        .await
        .map_err(Erro::de_sqlx)?;
    Ok(Restauracao { restaurada: true, vinculos_limpos })
}
