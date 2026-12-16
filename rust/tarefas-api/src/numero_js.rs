//! `JSON.stringify` de um `number` do JS: inteiro sai sem `.0` (`5`, não `5.0`).
//! O serde imprime todo `f64` com fração; o replay compara bytes, então as
//! colunas `Float` (metas de custo) passam por aqui.

use serde::Serializer;

/// Maior inteiro que o `i64` guarda sem perda e que o JS ainda imprime por
/// extenso (o JS só passa a `1e+21` a partir de 10^21).
const LIMITE_INTEIRO: f64 = 9.0e18;

pub fn serializar<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < LIMITE_INTEIRO {
        // `-0.0` também cai aqui e sai `0`, como no `JSON.stringify(-0)`.
        s.serialize_i64(*v as i64)
    } else {
        s.serialize_f64(*v)
    }
}

pub fn serializar_opcao<S: Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(x) => serializar(x, s),
        None => s.serialize_none(),
    }
}

#[cfg(test)]
mod testes {
    #[derive(serde::Serialize)]
    struct T(#[serde(serialize_with = "super::serializar")] f64);

    fn js(v: f64) -> String {
        serde_json::to_string(&T(v)).unwrap()
    }

    #[test]
    fn imprime_como_o_js() {
        assert_eq!(js(5.0), "5");
        assert_eq!(js(12.5), "12.5");
        assert_eq!(js(0.1), "0.1");
        assert_eq!(js(-0.0), "0");
        assert_eq!(js(2_000_000.0), "2000000");
    }
}
