use serde::Deserialize;

/// A `Task` como o servidor a escreve. Datas civis são texto `AAAA-MM-DD`; instantes, ISO em UTC.
#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tarefa {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub workspace: String,
    pub status: String,
    pub order: i64,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub planned_for: Option<String>,
    pub planned_time: Option<String>,
    pub deadline: Option<String>,
    pub deadline_time: Option<String>,
    pub estimate_min: Option<i64>,
    pub source_path: Option<String>,
    pub priority: Option<String>,
    pub parent_id: Option<String>,
    pub depends_on_id: Option<String>,
    pub goal_id: Option<String>,
    pub frequency: Option<String>,
    /// Evento da agenda externa: só leitura, sem ficha.
    pub externo: bool,
}

impl Tarefa {
    /// Se repete? Decide-se por `frequency`: `complete` numa dessas encerraria a repetição.
    pub fn repete(&self) -> bool {
        self.frequency.is_some()
    }
}

/// Uma tarefa citada por outra.
#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Citada {
    pub id: String,
    pub title: String,
    pub status: String,
    pub deadline: Option<String>,
}

pub fn estado(status: &str) -> &'static str {
    match status {
        "todo" => "To do",
        "doing" => "Doing",
        "waiting" => "Waiting",
        "done" => "Done",
        _ => "No status",
    }
}
