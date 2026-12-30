//! Uma vez por dia: compara as linhas `PRAZO:` dos handoffs com as tarefas e PROPÕE em Decidir. Nunca
//! muda prazo sozinha. Do handoff só entram na proposta a data, o nome da pasta e o caminho.

use std::path::{Path, PathBuf};

use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde_json::json;
use tarefas_dados::modelos::Task;
use tarefas_dados::suggestions::{self, SuggestionNova};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, Resultado, SqlitePool, jobrun, tasks};
use tarefas_icm::Pasta;
use tarefas_transcripts::sistema::WORKSPACES;

use crate::comum::{com_retry, dia_logico, inicio_do_dia};
use crate::pasta;

pub const NOME: &str = "icm-varredura";
/// Começo do motivo de toda proposta daqui: é por ele que se conta o dia e não se repete.
const MARCA: &str = "Varredura das pastas:";
const MAX_POR_DIA: i64 = 3;
const HORIZONTE_DIAS: u64 = 30;
/// Portais em que a casa só confia na data conferida no próprio site.
const SO_NO_SITE: [&str; 4] = ["pta", "ptb", "ptcnet", "portald"];

/// Uma tarefa aberta que tem pasta: as partes da pasta dela e as da pasta do handoff que vale para ela.
struct Ligada {
    tarefa: Task,
    dir: Vec<String>,
    handoff: Vec<String>,
}

struct Proposta {
    data: String,
    motivo: String,
    nova: SuggestionNova,
}

fn dia(texto: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(texto, "%Y-%m-%d").ok()
}

fn proximo_util(hoje: NaiveDate) -> NaiveDate {
    let mut d = hoje;
    loop {
        d = d + Days::new(1);
        if !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
            return d;
        }
    }
}

fn so_no_site(texto: &str) -> bool {
    texto.split(|c: char| !c.is_alphanumeric()).any(|p| SO_NO_SITE.iter().any(|s| p.eq_ignore_ascii_case(s)))
}

/// O que esta pasta pede, se pede algo.
fn propor(p: &Pasta, ligadas: &[Ligada], hoje: NaiveDate) -> Option<Proposta> {
    let h = &p.handoff.as_ref()?.conteudo;
    if h.encerrado {
        return None;
    }
    let mut futuras: Vec<(NaiveDate, &str)> = h
        .prazos
        .iter()
        .filter(|x| x.legivel)
        .filter_map(|x| Some((dia(x.data.as_deref()?)?, x.texto.as_str())))
        .filter(|(d, _)| *d >= hoje)
        .collect();
    futuras.sort();
    let &(data, linha) = futuras.first()?;
    let uma_data = futuras.iter().all(|(d, _)| *d == data);

    let caminho = p.caminho.to_string_lossy().into_owned();
    let partes = pasta::partes(&caminho);
    let daqui: Vec<&Ligada> = ligadas.iter().filter(|l| l.handoff == partes || l.dir.starts_with(&partes)).collect();
    let iso = data.format("%Y-%m-%d").to_string();
    if daqui.iter().any(|l| l.tarefa.deadline.as_deref() == Some(iso.as_str())) {
        return None;
    }
    // A tarefa da pasta: a única aberta, não repetida, cujo handoff é este.
    let unica = match daqui.as_slice() {
        [l] if l.handoff == partes && l.tarefa.frequency.is_none() => Some(&l.tarefa),
        _ => None,
    };
    // Prazo antes do da pasta é etapa: propor o da pasta seria adiar.
    let unica = unica.filter(|t| t.deadline.as_deref().is_none_or(|d| d > iso.as_str()));
    let sem_tarefa = daqui.is_empty() && data <= hoje + Days::new(HORIZONTE_DIAS);
    if !sem_tarefa && !(uma_data && unica.is_some()) {
        return None;
    }

    let nome = p.caminho.file_name()?.to_string_lossy().into_owned();
    let motivo = format!("{MARCA} PRAZO: de {iso} na pasta {caminho}.");
    let conferir = so_no_site(&caminho) || so_no_site(linha);
    let nova = match unica {
        Some(t) if !conferir => SuggestionNova {
            task_id: Some(t.id.clone()),
            kind: "deadline".into(),
            value: iso.clone(),
            rationale: motivo.clone(),
            batch_id: None,
        },
        _ => {
            let (titulo, prazo) = if conferir {
                (format!("Conferir no site o prazo de {nome}"), proximo_util(hoje).format("%Y-%m-%d").to_string())
            } else {
                (format!("Conferir o prazo de {nome}"), iso.clone())
            };
            let descricao = format!(
                "Proposta da varredura das pastas. O handoff de {nome} tem uma linha PRAZO: com a data {}.",
                data.format("%d/%m/%Y")
            );
            let valor = json!({
                "title": titulo, "workspace": p.area, "description": descricao,
                "deadline": prazo, "sourcePath": caminho,
            });
            SuggestionNova {
                task_id: None,
                kind: "newTask".into(),
                value: valor.to_string(),
                rationale: motivo.clone(),
                batch_id: None,
            }
        }
    };
    Some(Proposta { data: iso, motivo, nova })
}

/// Já houve proposta para esta pasta e este prazo (aceita, recusada ou à espera)?
async fn ja_proposta(pool: &SqlitePool, p: &Proposta) -> Resultado<bool> {
    sqlx::query_scalar::<_, i64>(
        r#"SELECT COUNT(*) FROM "Suggestion" WHERE "rationale" = ?1
           OR ("kind" = 'deadline' AND "taskId" = ?2 AND "value" = ?3)"#,
    )
    .bind(&p.motivo)
    .bind(&p.nova.task_id)
    .bind(&p.data)
    .fetch_one(pool)
    .await
    .map(|n| n > 0)
    .map_err(Erro::de_sqlx)
}

async fn feitas_hoje(pool: &SqlitePool, hoje: &str) -> Resultado<i64> {
    sqlx::query_scalar::<_, i64>(r#"SELECT COUNT(*) FROM "Suggestion" WHERE "rationale" LIKE ? AND "createdAt" >= ?"#)
        .bind(format!("{MARCA}%"))
        .bind(inicio_do_dia(hoje))
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
}

async fn tentar(pool: &SqlitePool, raiz: &Path, hoje: &str) -> Result<String, String> {
    let erro = |e: Erro| e.to_string();
    let data = dia(hoje).ok_or("dia inválido")?;
    let abertas: Vec<Task> = com_retry(|| tasks::listar_tasks(pool, None, None, None))
        .await
        .map_err(erro)?
        .into_iter()
        .filter(|t| t.status != "done")
        .collect();
    // O leitor de handoff devolve caminhos já resolvidos; a raiz entra resolvida para baterem.
    let resolvida = raiz.canonicalize().map_err(|e| format!("raiz das pastas: {e}"))?;
    let pasta_raiz = resolvida.to_string_lossy().strip_prefix(r"\\?\").map_or_else(|| resolvida.clone(), PathBuf::from);
    let dia_texto = hoje.to_string();
    let propostas = tokio::task::spawn_blocking(move || {
        let ligadas: Vec<Ligada> = abertas
            .into_iter()
            .filter_map(|tarefa| {
                let caminho = tarefa.source_path.as_deref()?;
                let dir = pasta::da_tarefa(&pasta_raiz, caminho)?;
                let handoff = tarefas_icm::abrir(&pasta_raiz, caminho, &dia_texto)
                    .map(|p| pasta::partes(&p.caminho.to_string_lossy()))
                    .unwrap_or_default();
                Some(Ligada { tarefa, dir, handoff })
            })
            .collect();
        let mut v: Vec<Proposta> = tarefas_icm::varrer(&pasta_raiz, &WORKSPACES, &dia_texto)
            .iter()
            .filter_map(|p| propor(p, &ligadas, data))
            .collect();
        v.sort_by(|a, b| a.data.cmp(&b.data).then_with(|| a.motivo.cmp(&b.motivo)));
        v
    })
    .await
    .map_err(|e| e.to_string())?;

    let mut restam = MAX_POR_DIA - com_retry(|| feitas_hoje(pool, hoje)).await.map_err(erro)?;
    let mut feitas = 0;
    for p in propostas {
        if restam <= 0 {
            break;
        }
        if com_retry(|| ja_proposta(pool, &p)).await.map_err(erro)? {
            continue;
        }
        suggestions::criar(pool, p.nova).await.map_err(erro)?;
        restam -= 1;
        feitas += 1;
    }
    Ok(format!("{feitas} proposta(s) nova(s)"))
}

pub async fn rodar(pool: &SqlitePool, raiz: &Path, agora: Ms) -> Resultado<(bool, String)> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;
    let (status, detalhe) = match tentar(pool, raiz, &hoje).await {
        Ok(d) => ("ok", d),
        Err(e) => ("error", e),
    };
    com_retry(|| jobrun::finalizar(pool, &run.id, status, Some(&detalhe))).await?;
    Ok((status == "ok", format!("job-{NOME}: {status} ({detalhe})")))
}
