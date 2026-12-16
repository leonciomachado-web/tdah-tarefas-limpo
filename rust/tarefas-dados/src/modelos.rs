//! Os 14 modelos de `prisma/schema.prisma`, campo a campo e NA MESMA ORDEM do
//! esquema: o JSON do Prisma sai nessa ordem, e o replay compara a ordem.
//! Só as colunas escalares: relações do Prisma (`parent`, `children`...) não
//! viram campo; quem precisa delas faz a consulta à parte, como o Prisma faz.

use serde::{Deserialize, Serialize};
use sqlx::sqlite::{Sqlite, SqliteArgumentValue, SqliteTypeInfo, SqliteValueRef};
use sqlx::{Decode, Encode, FromRow, Type};

use crate::tempo::Ms;

// --- Ms <-> INTEGER ---------------------------------------------------------

impl Type<Sqlite> for Ms {
    fn type_info() -> SqliteTypeInfo {
        <i64 as Type<Sqlite>>::type_info()
    }
    fn compatible(ty: &SqliteTypeInfo) -> bool {
        // A coluna é declarada DATETIME; o valor guardado é INTEGER.
        <i64 as Type<Sqlite>>::compatible(ty) || ty.to_string() == "DATETIME"
    }
}

impl<'r> Decode<'r, Sqlite> for Ms {
    fn decode(v: SqliteValueRef<'r>) -> Result<Self, sqlx::error::BoxDynError> {
        Ok(Ms(<i64 as Decode<Sqlite>>::decode(v)?))
    }
}

impl<'q> Encode<'q, Sqlite> for Ms {
    fn encode_by_ref(
        &self,
        buf: &mut Vec<SqliteArgumentValue<'q>>,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        <i64 as Encode<Sqlite>>::encode_by_ref(&self.0, buf)
    }
}

// --- Modelos ----------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub workspace: String,
    pub status: String,
    pub order: i64,
    pub created_at: Ms,
    pub updated_at: Ms,
    pub completed_at: Option<Ms>,
    pub planned_for: Option<String>,
    pub planned_time: Option<String>,
    pub deadline: Option<String>,
    pub deadline_time: Option<String>,
    pub estimate_min: Option<i64>,
    pub source_path: Option<String>,
    pub priority: Option<String>,
    pub parent_id: Option<String>,
    pub depends_on_id: Option<String>,
    pub source_session_id: Option<String>,
    pub google_event_id: Option<String>,
    pub goal_id: Option<String>,
    pub frequency: Option<String>,
    pub every_x: Option<i64>,
    pub start_date: Option<String>,
    pub repeat_days: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub parent_goal_id: Option<String>,
    pub created_at: Ms,
    pub updated_at: Ms,
    pub completed_at: Option<Ms>,
    pub concluidas_arquivadas: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct TaskEvento {
    pub id: String,
    pub task_id: String,
    pub campo: String,
    pub valor_antigo: Option<String>,
    pub valor_novo: Option<String>,
    pub origem: String,
    pub created_at: Ms,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct WorkLog {
    pub id: String,
    pub session_id: String,
    pub prompt_id: Option<String>,
    pub cwd: String,
    pub workspace: Option<String>,
    pub summary: Option<String>,
    pub source: String,
    pub created_at: Ms,
    pub promoted_task_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Suggestion {
    pub id: String,
    pub task_id: Option<String>,
    pub kind: String,
    pub value: String,
    pub rationale: String,
    pub batch_id: Option<String>,
    pub status: String,
    pub created_at: Ms,
    pub decided_at: Option<Ms>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Settings {
    pub id: i64,
    pub work_start: String,
    pub work_end: String,
    pub lunch_min: i64,
    pub day_start_offset_h: i64,
    pub paused_until: Option<String>,
    /// ATENÇÃO (F3): o JS imprime `5`, o serde imprime `5.0`. O replay
    /// compara bytes; a rota terá de imprimir número inteiro sem `.0`.
    pub meta_custo5h_usd: Option<f64>,
    pub meta_custo7d_usd: Option<f64>,
    pub meta_tokens5h: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct TaskOcorrencia {
    pub id: String,
    pub task_id: String,
    pub date: String,
    pub is_due: bool,
    pub completed: bool,
    pub pausado: bool,
    pub created_at: Ms,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct IcsCacheExterno {
    pub id: i64,
    pub url: String,
    pub fetched_at: Ms,
    pub eventos_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct SessaoClaude {
    pub id: String,
    pub claude_session_id: String,
    pub task_id: Option<String>,
    pub titulo_janela: String,
    pub cwd: String,
    pub spawned_at: Ms,
    pub spawn_pid: Option<i64>,
    pub boot_at: Option<Ms>,
    pub encerrada_em: Option<Ms>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct TimeEntry {
    pub id: String,
    pub task_id: String,
    pub started_at: Ms,
    pub ended_at: Option<Ms>,
    pub end_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct JobRun {
    pub id: String,
    pub job_name: String,
    pub scheduled_for: String,
    pub started_at: Ms,
    pub finished_at: Option<Ms>,
    pub status: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct PerfilTdah {
    pub id: i64,
    pub diagnosticos: Option<String>,
    pub gatilhos: Option<String>,
    pub regulacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct PerfilObservacao {
    pub id: String,
    pub texto: String,
    pub origem: String,
    pub created_at: Ms,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct EmailDigestItem {
    pub id: String,
    pub account: String,
    pub message_id: String,
    pub remetente: String,
    pub assunto: String,
    pub recebido_em: Ms,
    pub classificacao: String,
    pub resumo: String,
    pub rascunho_id: Option<String>,
    pub status: String,
    pub created_at: Ms,
}

/// Lê um campo "parcial" do TS: ausente = `None` (não mexe); `null` =
/// `Some(None)` (grava NULL); valor = `Some(Some(v))`.
pub fn dupla<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}
