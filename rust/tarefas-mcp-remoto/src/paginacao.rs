//! `lib/paginacaoTarefas.ts`: ordem estável, cursor opaco e montagem da resposta com teto.
//!
//! Diferença conhecida: o TS compara datas com `localeCompare`. As datas aqui são sempre
//! `YYYY-MM-DD` (ou o marcador `9999-99-99`), de mesmo formato, então a comparação por bytes
//! dá a mesma ordem. Um teste de equivalência com o TS cobre isso.

use std::cmp::Ordering;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value, json};

use crate::config::{LIMITE_MAXIMO, LIMITE_PADRAO};

const SEM_DATA: &str = "9999-99-99";

/// `ChaveOrdenacao`: o que a ordem e o cursor usam. Números em f64, como o JS.
#[derive(Debug, Clone, PartialEq)]
pub struct Chave {
    pub id: String,
    pub concluida: bool,
    pub planned_for: Option<String>,
    pub deadline: Option<String>,
    pub order: f64,
    pub criada_ms: f64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CursorInvalido;

/// Não concluídas primeiro; depois data planejada, prazo (sem data por último), `order`, criação e id.
pub fn comparar(a: &Chave, b: &Chave) -> Ordering {
    let data = |x: &Option<String>| x.as_deref().unwrap_or(SEM_DATA).to_string();
    a.concluida
        .cmp(&b.concluida)
        .then_with(|| data(&a.planned_for).cmp(&data(&b.planned_for)))
        .then_with(|| data(&a.deadline).cmp(&data(&b.deadline)))
        .then_with(|| a.order.total_cmp(&b.order))
        .then_with(|| a.criada_ms.total_cmp(&b.criada_ms))
        .then_with(|| a.id.cmp(&b.id))
}

fn numero(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 9e15 {
        json!(f as i64)
    } else {
        serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number)
    }
}

fn data_ou_nulo(d: &Option<String>) -> Value {
    d.as_ref().map_or(Value::Null, |s| Value::String(s.clone()))
}

pub fn codificar_cursor(c: &Chave) -> String {
    let dados = Value::Array(vec![
        json!(u8::from(c.concluida)),
        data_ou_nulo(&c.planned_for),
        data_ou_nulo(&c.deadline),
        numero(c.order),
        numero(c.criada_ms),
        Value::String(c.id.clone()),
    ]);
    URL_SAFE_NO_PAD.encode(dados.to_string().as_bytes())
}

/// `Buffer.from(texto, "base64url")` do Node: pula caractere estranho e para no `=`.
fn base64_leniente(texto: &str) -> Vec<u8> {
    let mut saida = vec![];
    let (mut acc, mut bits) = (0u32, 0);
    for c in texto.chars() {
        let v = match c {
            'A'..='Z' => c as u32 - 65,
            'a'..='z' => c as u32 - 97 + 26,
            '0'..='9' => c as u32 - 48 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            '=' => break,
            _ => continue,
        };
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            saida.push((acc >> bits & 0xff) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    saida
}

fn data_valida(v: &Value) -> Option<Option<String>> {
    match v {
        Value::Null => Some(None),
        Value::String(s) => {
            let b = s.as_bytes();
            let ok = b.len() == 10
                && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() });
            ok.then(|| Some(s.clone()))
        }
        _ => None,
    }
}

pub fn decodificar_cursor(cursor: &str) -> Result<Chave, CursorInvalido> {
    let bytes = base64_leniente(cursor);
    let texto = String::from_utf8_lossy(&bytes);
    let Ok(Value::Array(d)) = serde_json::from_str::<Value>(&texto) else {
        return Err(CursorInvalido);
    };
    let [feito, planejada, prazo, order, criada, id] = d.as_slice() else {
        return Err(CursorInvalido);
    };
    let finito = |v: &Value| v.as_f64().filter(|n| n.is_finite());
    let feito = finito(feito).filter(|n| *n == 0.0 || *n == 1.0).ok_or(CursorInvalido)?;
    let planned_for = data_valida(planejada).ok_or(CursorInvalido)?;
    let deadline = data_valida(prazo).ok_or(CursorInvalido)?;
    let order = finito(order).ok_or(CursorInvalido)?;
    let criada_ms = finito(criada).ok_or(CursorInvalido)?;
    let Value::String(id) = id else { return Err(CursorInvalido) };
    let tamanho = id.encode_utf16().count();
    if !(1..=64).contains(&tamanho) {
        return Err(CursorInvalido);
    }
    Ok(Chave { id: id.clone(), concluida: feito == 1.0, planned_for, deadline, order, criada_ms })
}

pub fn limite_efetivo(limite: Option<f64>) -> usize {
    match limite {
        Some(l) if l.is_finite() && l.fract() == 0.0 && l >= 1.0 => (l as usize).min(LIMITE_MAXIMO),
        _ => LIMITE_PADRAO,
    }
}

pub struct Pagina<T> {
    pub itens: Vec<T>,
    /// `cursores[i]` leva à página que COMEÇA DEPOIS de `itens[i]`.
    pub cursores: Vec<String>,
    /// Quantos ainda vêm depois do último item desta página.
    pub restantes: usize,
}

/// `paginar`: ordena, pula até depois do cursor e corta `limite` itens.
pub fn paginar<T>(
    mut lista: Vec<T>,
    chave: impl Fn(&T) -> Chave,
    limite: Option<f64>,
    cursor: Option<&str>,
) -> Result<Pagina<T>, CursorInvalido> {
    let limite = limite_efetivo(limite);
    let marca = cursor.filter(|c| !c.is_empty()).map(decodificar_cursor).transpose()?;
    lista.sort_by(|a, b| comparar(&chave(a), &chave(b)));
    let inicio = match &marca {
        // Primeira posição estritamente depois da marca (a marca pode já nem existir na lista).
        Some(m) => lista.iter().position(|t| comparar(&chave(t), m) == Ordering::Greater).unwrap_or(lista.len()),
        None => 0,
    };
    let total = lista.len();
    let itens: Vec<T> = lista.into_iter().skip(inicio).take(limite).collect();
    let cursores = itens.iter().map(|t| codificar_cursor(&chave(t))).collect();
    let restantes = total - (inicio + itens.len());
    Ok(Pagina { itens, cursores, restantes })
}

const AVISO_CORTE: &str = "Resultado cortado. Refine o filtro (workspace, status, dueBefore) para ver o resto.";
const AVISO_CORTE_PAGINA: &str = "Há mais resultados. Peça a próxima página com cursor=proximoCursor, ou refine o filtro.";

pub struct Paginacao<'a> {
    pub cursores: &'a [String],
    pub restantes: usize,
}

fn tamanho_js(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `listarComTeto`: no máximo `limite_linhas` itens E no máximo `teto` caracteres do JSON final.
/// Devolve o JSON já em texto (o que o TS passa por `JSON.stringify`).
pub fn listar_com_teto(
    itens: &[Value],
    total: usize,
    chave: &str,
    limite_linhas: usize,
    teto: usize,
    paginacao: Option<&Paginacao<'_>>,
) -> String {
    // Tudo antes da lista, em texto: `{"total":..,"retornadas":..,"truncado":..[,"aviso":..,"proximoCursor":..]`.
    let cabeca = |n: usize| -> String {
        let mut base = Map::new();
        base.insert("total".into(), json!(total));
        base.insert("retornadas".into(), json!(n));
        match paginacao {
            Some(p) => {
                let mais_depois = n < itens.len() || p.restantes > 0;
                base.insert("truncado".into(), json!(mais_depois));
                if mais_depois {
                    base.insert("aviso".into(), json!(AVISO_CORTE_PAGINA));
                    if n > 0 {
                        base.insert("proximoCursor".into(), json!(p.cursores[n - 1]));
                    }
                }
            }
            None => {
                base.insert("truncado".into(), json!(n < total));
                if n < total {
                    base.insert("aviso".into(), json!(AVISO_CORTE));
                }
            }
        }
        let mut s = Value::Object(base).to_string();
        s.pop(); // tira o `}` final; o resto é colado em `montar`
        s
    };
    let sufixo_chave = format!(",{}:[", Value::String(chave.to_string()));
    let textos: Vec<String> = itens.iter().take(limite_linhas).map(Value::to_string).collect();

    let montar = |n: usize| -> String {
        format!("{}{}{}]}}", cabeca(n), sufixo_chave, textos[..n].join(","))
    };
    let mut escolhidos = 0;
    let mut soma = 0usize; // caracteres dos itens já escolhidos, sem vírgulas
    for (i, t) in textos.iter().enumerate() {
        let n = i + 1;
        let virgulas = n - 1;
        let comprimento =
            tamanho_js(&cabeca(n)) + tamanho_js(&sufixo_chave) + soma + tamanho_js(t) + virgulas + 2;
        if comprimento > teto {
            break;
        }
        soma += tamanho_js(t);
        escolhidos = n;
    }
    montar(escolhidos)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn chave(id: &str, feita: bool, plan: Option<&str>) -> Chave {
        Chave {
            id: id.into(),
            concluida: feita,
            planned_for: plan.map(Into::into),
            deadline: None,
            order: 0.0,
            criada_ms: 1.0,
        }
    }

    #[test]
    fn ordem_abertas_primeiro_e_sem_data_por_ultimo() {
        let mut v = vec![
            chave("d", true, Some("2026-01-01")),
            chave("c", false, None),
            chave("b", false, Some("2026-12-02")),
            chave("a", false, Some("2026-12-01")),
        ];
        v.sort_by(comparar);
        let ids: Vec<&str> = v.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
    }

    #[test]
    fn cursor_vai_e_volta() {
        let c = Chave {
            id: "cmx1abc".into(),
            concluida: true,
            planned_for: Some("2026-12-01".into()),
            deadline: None,
            order: 3.0,
            criada_ms: 1_765_000_000_123.0,
        };
        assert_eq!(decodificar_cursor(&codificar_cursor(&c)), Ok(c));
    }

    #[test]
    fn cursor_invalido_e_recusado() {
        for ruim in ["", "###", "e30", "W10", &URL_SAFE_NO_PAD.encode(b"[2,null,null,0,1,\"x\"]"), &URL_SAFE_NO_PAD.encode(b"[0,\"2026-1-1\",null,0,1,\"x\"]")] {
            assert_eq!(decodificar_cursor(ruim), Err(CursorInvalido), "{ruim}");
        }
    }

    #[test]
    fn teto_corta_e_marca_o_cursor_do_ultimo_devolvido() {
        let itens: Vec<Value> = (0..10).map(|i| json!({"id": format!("t{i}"), "x": "y".repeat(100)})).collect();
        let cursores: Vec<String> = (0..10).map(|i| format!("c{i}")).collect();
        let p = Paginacao { cursores: &cursores, restantes: 0 };
        let saida = listar_com_teto(&itens, 10, "tarefas", 50, 450, Some(&p));
        assert!(tamanho_js(&saida) <= 450, "{}", tamanho_js(&saida));
        let v: Value = serde_json::from_str(&saida).unwrap();
        let n = v["retornadas"].as_u64().unwrap() as usize;
        assert!(n > 0 && n < 10);
        assert_eq!(v["truncado"], true);
        assert_eq!(v["proximoCursor"], format!("c{}", n - 1));
        assert_eq!(v["tarefas"].as_array().unwrap().len(), n);
    }
}
