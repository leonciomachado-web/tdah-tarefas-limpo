//! `app/api/metricas/route.ts`: `listarCasos` (lib/casos.ts) e a ordenação da
//! rota (`tempoDecorridoMs` desc, nulos no fim, sort estável). Não usa "agora":
//! tudo vem do banco.

use std::cmp::Ordering;
use std::collections::HashSet;

use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tarefas_dados::modelos::{Task, TimeEntry};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, casos, timeentries};

use crate::json;

/// `MetricaCaso`, na ordem do objeto que `metricasDeCaso` monta.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MetricaCaso {
    raiz_id: String,
    titulo: String,
    workspace: String,
    processo: Option<String>,
    aberto_at: Ms,
    iniciado_at: Option<Ms>,
    entregue_at: Option<Ms>,
    tempo_decorrido_ms: Option<i64>,
    tempo_trabalho_ativo_ms: i64,
    tem_timer: bool,
    qtd_tarefas: usize,
    etapas_concluidas: usize,
}

#[derive(Serialize)]
struct Corpo {
    casos: Vec<MetricaCaso>,
}

#[derive(Serialize)]
struct CorpoErro {
    error: String,
}

/// O `\s` do JS e o `String.prototype.trim` usam o mesmo conjunto: tem U+FEFF
/// e não tem U+0085, ao contrário de `char::is_whitespace`.
fn espaco_js(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
            | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// `extrairProcesso`: `titulo.match(/:\s*([^:()]+?)\s*\(/)`, grupo com `trim()`,
/// vazio vira `null`. Equivalência: para cada `:` (da esquerda), o trecho até o
/// próximo `:`, `(` ou `)` só casa se não for vazio e terminar em `(`; o grupo é
/// esse trecho sem os espaços das pontas (só espaços: o grupo pega um espaço e
/// o `trim` o zera). O 1º casamento decide, mesmo que dê vazio.
fn extrair_processo(titulo: &str) -> Option<String> {
    for (i, c) in titulo.char_indices() {
        if c != ':' {
            continue;
        }
        let resto = &titulo[i + 1..];
        let fim = resto.find([':', '(', ')']);
        let Some(fim) = fim.filter(|&f| f > 0 && resto[f..].starts_with('(')) else {
            continue;
        };
        let processo = resto[..fim].trim_matches(espaco_js);
        return (!processo.is_empty()).then(|| processo.to_string());
    }
    None
}

/// `ultimaDaCadeia`: da raiz (1ª com `parentId` nulo, senão a 1ª), segue quem
/// depende da atual (`find`: a 1ª na ordem do array). Raiz sem sucessor: `None`.
/// Ciclo: devolve onde parou.
pub(crate) fn ultima_da_cadeia(tarefas: &[Task]) -> Option<&Task> {
    let raiz = tarefas.iter().find(|t| t.parent_id.is_none()).or_else(|| tarefas.first())?;
    let mut visitados: Vec<&str> = Vec::new();
    let mut atual = raiz;
    while !visitados.contains(&atual.id.as_str()) {
        visitados.push(&atual.id);
        match tarefas.iter().find(|t| t.depends_on_id.as_deref() == Some(atual.id.as_str())) {
            Some(proximo) => atual = proximo,
            None => return (atual.id != raiz.id).then_some(atual),
        }
    }
    Some(atual)
}

/// `metricasDeCaso`: nunca inventa data ou número quando falta dado.
fn metricas_de_caso(raiz: &Task, tarefas: &[Task], entradas: &[TimeEntry], desistidas: &HashSet<String>) -> MetricaCaso {
    // "Não vou fazer" termina em `done`, mas não é etapa feita nem protocolo.
    let feita = |t: &Task| t.status == "done" && !desistidas.contains(&t.id);
    let tem_timer = !entradas.is_empty();
    let tempo_trabalho_ativo_ms = entradas
        .iter()
        .filter_map(|e| e.ended_at.map(|fim| fim.0 - e.started_at.0))
        .sum();
    let iniciado_at = entradas.iter().map(|e| e.started_at).min();
    let entregue_at = ultima_da_cadeia(tarefas)
        .filter(|f| feita(f))
        .and_then(|f| f.completed_at);
    MetricaCaso {
        raiz_id: raiz.id.clone(),
        titulo: raiz.title.clone(),
        workspace: raiz.workspace.clone(),
        processo: extrair_processo(&raiz.title),
        aberto_at: raiz.created_at,
        iniciado_at,
        entregue_at,
        tempo_decorrido_ms: entregue_at.map(|p| p.0 - raiz.created_at.0),
        tempo_trabalho_ativo_ms,
        tem_timer,
        qtd_tarefas: tarefas.len(),
        etapas_concluidas: tarefas.iter().filter(|t| feita(t)).count(),
    }
}

/// `listarCasos`: candidatas (`parentId` nulo, sem ORDER BY), só as com filho.
async fn listar_casos(pool: &SqlitePool) -> tarefas_dados::Resultado<Vec<MetricaCaso>> {
    let desistidas = tarefas_dados::tasks::desistidas(pool).await?;
    let mut resultado = Vec::new();
    for raiz in casos::candidatas_a_raiz(pool).await? {
        if casos::contar_filhos(pool, &raiz.id).await? == 0 {
            continue;
        }
        let tarefas = casos::tarefas_do_caso(pool, &raiz.id).await?;
        let ids: Vec<String> = tarefas.iter().map(|t| t.id.clone()).collect();
        let entradas = timeentries::listar_das_tasks(pool, &ids).await?;
        resultado.push(metricas_de_caso(&raiz, &tarefas, &entradas, &desistidas));
    }
    Ok(resultado)
}

/// `GET`: `tempoDecorridoMs` desc, nulos no fim; o `sort` do JS e o `sort_by`
/// são estáveis. Erro: 400 `{ error }` (texto difere do Prisma: lista D5).
pub async fn get(pool: &SqlitePool) -> Response {
    match listar_casos(pool).await {
        Ok(mut casos) => {
            casos.sort_by(|a, b| match (a.tempo_decorrido_ms, b.tempo_decorrido_ms) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(x), Some(y)) => y.cmp(&x),
            });
            json(StatusCode::OK, &Corpo { casos })
        }
        Err(e) => json(StatusCode::BAD_REQUEST, &CorpoErro { error: e.to_string() }),
    }
}

#[cfg(test)]
mod testes {
    use super::extrair_processo;

    #[test]
    fn processo_como_o_regex_do_js() {
        let casos = [
            ("Entrada — revisar pedido: OS 90001/2099 (Cliente)", Some("OS 90001/2099")),
            ("sem dois pontos (x)", None),
            ("a: (x)", None),
            ("a:(x)", None),
            ("a: b ) c (d)", None),
            ("a: b : c (d)", Some("c")),
            ("a:   \u{FEFF}(x)", None),
            ("a: \u{85}b (x)", Some("\u{85}b")),
            ("a: b", None),
            ("a::b(c)", Some("b")),
        ];
        for (titulo, esperado) in casos {
            assert_eq!(extrair_processo(titulo).as_deref(), esperado, "{titulo:?}");
        }
    }
}
