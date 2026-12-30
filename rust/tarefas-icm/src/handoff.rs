//! Regras para achar o próximo passo, na ordem de prioridade.

use crate::texto::{Bloco, Tipo, blocos, data_em, data_iso, limpar, linhas_uteis, normalizar, re};
use crate::{Handoff, Passo, Prazo};

const MAX_PASSO: usize = 280;

/// "Próximo passo" e variações. O `(?i)` do regex-lite só dobra ASCII, por isso as classes.
const P: &str = r"(?:pr[óÓo]xim[oa]s?\s+(?:passos?(?:\s+concreto)?|a[çÇc][ãÃa]o|a[çÇc][õÕo]es)|next\s+(?:step|action))";

/// Marca de concluído: riscado, caixa marcada, visto ou a palavra usada como marca.
fn feito(s: &str) -> bool {
    let s = s.trim_start();
    if re!(r"^(?:\*\*)?\s*(?:\[[xX]\]|~~|✅|✔)").is_match(s) {
        return true;
    }
    let limpo = limpar(s, 100);
    let limpo = limpo.trim_start_matches(|c: char| !c.is_alphanumeric());
    if re!(r"^(?:FEIT[OA]S?|CONCLU[IÍ]D[OA]S?|RESOLVID[OA]S?|Feito|Feita|Conclu[ií]d[oa]|Resolvid[oa])(?:$|[^\wÀ-ÿ])")
        .is_match(limpo)
    {
        return true;
    }
    // No meio da frase só vale em maiúsculas e com cara de marca, e não negada.
    re!(r"(?:FEIT[OA]|CONCLU[IÍ]D[OA])(?:$|\s*[:(.!,;]|\s+em\s|\s+\d)")
        .find_iter(limpo)
        .take(1)
        .any(|m| {
            let antes = &limpo[..m.start()];
            m.start() < 80 && !re!(r"(?i)(?:n[ãÃa]o|sem|ser|for|foi|se|est[áÁa]|j[áÁa] foi|NÃO)\s+$").is_match(antes)
        })
}

fn titulo_p(s: &str) -> bool {
    re!(format!(r"(?i)^[^\wÀ-ÿ]*(?:\d+[.)]\s*)?{P}")).is_match(&limpar(s, 200))
}

/// Blocos descartados: item feito com o que está dentro dele, e seção de título feito.
fn mortos(b: &[Bloco]) -> Vec<bool> {
    let mut morto = vec![false; b.len()];
    for i in 0..b.len() {
        if morto[i] {
            continue;
        }
        let x = &b[i];
        match x.tipo {
            Tipo::Titulo(n) => {
                let t = limpar(&x.texto, 200);
                if feito(&x.texto) || (titulo_p(&x.texto) && re!(r"FEIT[OA]|CONCLU[IÍ]D[OA]").is_match(&t)) {
                    morto[i] = true;
                    for j in i + 1..b.len() {
                        if matches!(b[j].tipo, Tipo::Titulo(m) if m <= n) {
                            break;
                        }
                        morto[j] = true;
                    }
                }
            }
            _ => {
                if feito(&x.texto) {
                    morto[i] = true;
                    // "Feito nesta sessão:" leva junto a lista que abre.
                    let abre_lista = x.tipo == Tipo::Paragrafo && limpar(&x.texto, 200).ends_with(':');
                    for j in i + 1..b.len() {
                        let dentro = match b[j].tipo {
                            Tipo::Titulo(_) => false,
                            Tipo::Item => b[j].recuo > x.recuo || abre_lista,
                            Tipo::Paragrafo => b[j].recuo > x.recuo,
                        };
                        if !dentro {
                            break;
                        }
                        morto[j] = true;
                    }
                }
            }
        }
    }
    morto
}

struct Doc<'a> {
    b: Vec<Bloco>,
    morto: Vec<bool>,
    hoje: &'a str,
}

struct Achado {
    /// Índice do bloco de onde saiu.
    i: usize,
    texto: String,
    data: Option<String>,
}

impl Doc<'_> {
    /// Fim (exclusivo) da seção do título `i`.
    fn fim(&self, i: usize) -> usize {
        let Tipo::Titulo(n) = self.b[i].tipo else { return self.b.len() };
        (i + 1..self.b.len())
            .find(|&j| matches!(self.b[j].tipo, Tipo::Titulo(m) if m <= n))
            .unwrap_or(self.b.len())
    }

    fn proximo_titulo(&self, i: usize) -> usize {
        (i..self.b.len()).find(|&j| matches!(self.b[j].tipo, Tipo::Titulo(_))).unwrap_or(self.b.len())
    }

    /// Data escrita no começo do bloco ("**23/12 10h:** ...").
    fn data_inicial(&self, x: &Bloco) -> Option<String> {
        let c = re!(r"(?i)^[^\wÀ-ÿ]*(?:(?:atualiza[çÇc][ãÃa]o|confer[êÊe]ncia|em|estado(?:\s+anterior)?)[\s(]+(?:de\s+|em\s+)?)?(\d{4}-\d{2}-\d{2}|\d{1,2}/\d{1,2}(?:/\d{2,4})?)")
            .captures(&x.texto)
            // Em negrito, o rótulo antes da data é livre: "**ONDE PARAMOS (15/12/2026".
            .or_else(|| re!(r"^\*\*[^*\d]{0,40}?(\d{4}-\d{2}-\d{2}|\d{1,2}/\d{1,2}(?:/\d{2,4})?)").captures(&x.texto))?;
        data_em(&c[1], self.hoje)
    }

    /// A data do próprio bloco; senão a do parágrafo datado acima, na mesma seção; senão a do título.
    fn data_de(&self, i: usize) -> Option<String> {
        let mut nivel = 7;
        for (j, x) in self.b[..=i].iter().enumerate().rev() {
            match x.tipo {
                Tipo::Titulo(n) if n < nivel => {
                    nivel = n;
                    if let Some(d) = data_em(&x.texto, self.hoje) {
                        return Some(d);
                    }
                }
                Tipo::Paragrafo | Tipo::Item if nivel == 7 && (j == i || x.tipo == Tipo::Paragrafo) => {
                    if let Some(d) = self.data_inicial(x) {
                        return Some(d);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Há sinal de que o trecho foi superado: registro mais novo, ou outro passo concorrendo.
    fn duvida(&self, a: &Achado, regra: &str) -> bool {
        let datado = |x: &Bloco| match x.tipo {
            Tipo::Titulo(_) => data_em(&x.texto, self.hoje),
            _ => self.data_inicial(x),
        };
        if let Some(d) = &a.data {
            return self.b.iter().any(|x| datado(x).is_some_and(|y| y > *d));
        }
        // Sem data: nota datada antes da primeira seção é atualização posta no topo.
        let no_topo = self
            .b
            .iter()
            .skip_while(|x| x.tipo == Tipo::Titulo(1))
            .take_while(|x| !matches!(x.tipo, Tipo::Titulo(_)))
            .any(|x| datado(x).is_some());
        if no_topo {
            return true;
        }
        // Ou acréscimo datado depois da seção, ou lista solta em arquivo com histórico.
        let depois = self.proximo_titulo(a.i + 1);
        self.b[depois..].iter().any(|x| datado(x).is_some())
            || (matches!(regra, "caixa" | "pendencias") && self.b.iter().any(|x| datado(x).is_some()))
            || (regra == "titulo"
                && (0..self.b.len()).any(|j| !self.morto[j] && self.rotulo(j).is_some_and(|o| o.data.is_some())))
    }

    fn achado(&self, i: usize, texto: String) -> Option<Achado> {
        let texto = limpar(&texto, MAX_PASSO);
        texto.chars().any(char::is_alphabetic).then(|| Achado { i, texto, data: self.data_de(i) })
    }

    /// Primeiro item aberto em `[de, ate)` que sirva de passo. `pular` descarta avisos.
    fn primeiro(&self, de: usize, ate: usize, pular: fn(&str) -> bool) -> Option<Achado> {
        let mut introducao = None;
        for i in de..ate {
            if self.morto[i] {
                continue;
            }
            let x = &self.b[i];
            let t = limpar(&x.texto, 2000);
            let t = match x.tipo {
                // Subtítulo numerado é item escrito como título.
                Tipo::Titulo(_) => match re!(r"^\d+[.)]\s+(.*)$").captures(&t) {
                    Some(c) => c[1].to_string(),
                    None => continue,
                },
                _ => t,
            };
            if t.starts_with("PRAZO:")
                || re!(r"(?i)^\(?(?:atualizad[oa]|[úÚu]ltima atualiza)").is_match(&t)
                || !t.chars().any(char::is_alphabetic)
                || pular(&t)
            {
                continue;
            }
            if t.ends_with(':') {
                // Chamada de lista ("Em ordem:") não é o passo; o passo é o que vem dentro.
                let filho = (i + 1..ate).find(|&j| !self.morto[j] && self.b[j].tipo == Tipo::Item);
                if let Some(j) = filho {
                    if x.tipo == Tipo::Item && self.b[j].recuo > x.recuo {
                        return self.achado(i, format!("{t} {}", self.b[j].texto));
                    }
                    // Frase longa com dois-pontos já é o passo; a lista só detalha.
                    if t.chars().count() < 60 {
                        introducao.get_or_insert((i, t));
                        continue;
                    }
                }
            }
            return self.achado(i, t);
        }
        introducao.and_then(|(i, t)| self.achado(i, t))
    }

    /// Texto depois do rótulo; rótulo sozinho na linha aponta para a lista de baixo.
    fn depois_do_rotulo(&self, i: usize, rotulo: &str, resto: &str) -> Option<Achado> {
        let resto = resto.trim();
        let mut a = if limpar(resto, 2000).chars().any(char::is_alphanumeric) {
            if feito(resto) {
                return None;
            }
            self.achado(i, resto.to_string())?
        } else {
            self.primeiro(i + 1, self.proximo_titulo(i + 1), |_| false)?
        };
        a.data = data_em(rotulo, self.hoje).or(a.data);
        Some(a)
    }

    fn rotulo(&self, i: usize) -> Option<Achado> {
        let re = re!(format!(r"(?i)^(?:\[ \]\s*)?[^\wÀ-ÿ\[]*(?:{P}(?:\s*\([^)]*\))?[^:]{{0,40}}|pr[óÓo]ximo\s*):(?:\*\*)?(.*)$"));
        let t = &self.b[i].texto;
        let c = re.captures(t)?;
        let resto = c.get(1)?;
        self.depois_do_rotulo(i, &t[..resto.start()], resto.as_str())
    }

    fn no_meio(&self, i: usize) -> Option<Achado> {
        let re = re!(format!(
            r"(?i)(?:{P}(?:\s*\([^)]*\))?[^:]{{0,30}}|(?:^|[.;]\s+)pr[óÓo]ximo\s*):(?:\*\*)?(.*)$"
        ));
        let t = &self.b[i].texto;
        let c = re.captures(t)?;
        let tudo = c.get(0)?;
        self.depois_do_rotulo(i, &t[tudo.start()..c.get(1)?.start()], c.get(1)?.as_str())
    }

    fn vivos(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.b.len()).filter(|&i| !self.morto[i])
    }

    fn agora(&self) -> Option<(Achado, bool)> {
        let i = self.vivos().find(|&i| {
            matches!(self.b[i].tipo, Tipo::Titulo(_))
                && re!(r"(?i)^[^\wÀ-ÿ]*agora\b").is_match(&limpar(&self.b[i].texto, 200))
        })?;
        let fim = self.fim(i);
        let com_rotulo = (i + 1..fim).filter(|&j| !self.morto[j]).find_map(|j| {
            if matches!(self.b[j].tipo, Tipo::Titulo(_)) {
                titulo_p(&self.b[j].texto).then(|| self.secao_p(j)).flatten()
            } else {
                self.rotulo(j).or_else(|| self.no_meio(j))
            }
        });
        match com_rotulo {
            Some(a) => Some((a, false)),
            None => self.primeiro(i + 1, fim, aviso).map(|a| (a, true)),
        }
    }

    /// Seção de um título "Próximo passo"; sem item, vale o que vem depois dos dois-pontos.
    fn secao_p(&self, i: usize) -> Option<Achado> {
        self.primeiro(i + 1, self.fim(i), |_| false).or_else(|| {
            let t = limpar(&self.b[i].texto, 2000);
            let (rotulo, resto) = t.split_once(':')?;
            self.depois_do_rotulo(i, rotulo, resto)
        })
    }

    fn passo(&self) -> Option<Passo> {
        let (a, regra, sem_rotulo) = self.escolher()?;
        let ambiguo = sem_rotulo || self.duvida(&a, regra);
        Some(Passo { texto: a.texto, regra, data: a.data, ambiguo })
    }

    /// O trecho, a regra, e se é item de bloco AGORA sem rótulo.
    fn escolher(&self) -> Option<(Achado, &'static str, bool)> {
        if let Some((a, sem_rotulo)) = self.agora() {
            return Some((a, "agora", sem_rotulo));
        }

        let nao_titulo = |i: &usize| !matches!(self.b[*i].tipo, Tipo::Titulo(_));
        let rotulos =
            || self.vivos().filter(nao_titulo).filter_map(|i| self.rotulo(i).map(|a| (a, "rotulo")));

        let titulos = self
            .vivos()
            .filter(|&i| matches!(self.b[i].tipo, Tipo::Titulo(_)) && titulo_p(&self.b[i].texto))
            .filter_map(|i| self.secao_p(i).map(|a| (a, "titulo")));
        if let Some(titulo) = mais_recente(titulos) {
            // Um rótulo com data mais nova que a da seção a supera.
            let (a, r) = mais_recente(std::iter::once(titulo).chain(rotulos()))?;
            return Some((a, r, false));
        }

        let estado = self
            .vivos()
            .filter(|&i| self.b[i].texto.starts_with("**Estado"))
            .find_map(|i| {
                // O rótulo pode estar na linha seguinte do mesmo parágrafo, separada em outro bloco.
                let mut a = self.no_meio(i).or_else(|| {
                    let j = i + 1;
                    (self.b.get(j).is_some_and(|x| x.tipo == Tipo::Paragrafo) && !self.morto[j])
                        .then(|| self.rotulo(j))
                        .flatten()
                })?;
                a.data = data_em(&self.b[i].texto.chars().take(60).collect::<String>(), self.hoje).or(a.data);
                Some(a)
            });
        if let Some(a) = estado {
            return Some((a, "estado", false));
        }

        let caixa = self
            .vivos()
            .filter(|&i| self.b[i].tipo == Tipo::Item && self.b[i].texto.starts_with("[ ]"))
            .find_map(|i| self.achado(i, self.b[i].texto.clone()))
            .map(|a| (a, "caixa"));
        let pendencias = self
            .vivos()
            .filter(|&i| {
                matches!(self.b[i].tipo, Tipo::Titulo(_))
                    && re!(r"(?i)pend[êÊe]n|pendente|open pending").is_match(&self.b[i].texto)
            })
            .filter_map(|i| self.primeiro(i + 1, self.fim(i), |_| false).map(|a| (a, "pendencias")));
        let prosa = self.vivos().filter(nao_titulo).filter_map(|i| self.no_meio(i).map(|a| (a, "prosa")));

        mais_recente(rotulos().chain(caixa).chain(pendencias).chain(prosa)).map(|(a, r)| (a, r, false))
    }
}

/// O primeiro da ordem das regras, salvo se outro tiver data de bloco mais nova.
fn mais_recente(candidatos: impl Iterator<Item = (Achado, &'static str)>) -> Option<(Achado, &'static str)> {
    candidatos.reduce(|melhor, outro| match (&melhor.0.data, &outro.0.data) {
        (Some(a), Some(b)) if b > a => outro,
        // Lista sem data costuma ser velha; frase datada ganha dela.
        (None, Some(_)) if matches!(melhor.1, "caixa" | "pendencias") && outro.1 != "caixa" => outro,
        _ => melhor,
    })
}

/// Linha do bloco AGORA que avisa ou proíbe, mas não manda fazer.
fn aviso(t: &str) -> bool {
    let t = t.trim_start_matches(|c: char| !c.is_alphanumeric());
    re!(r"(?i)^(?:aten[çÇc][ãÃa]o|aviso|alerta|regra|nunca|n[ãÃa]o\s|s[óÓo] este|este bloco|leia|antes de (?:tudo|qualquer)|importante|cuidado|obs|nota\b)").is_match(t)
        || re!(r"(?i)manda sobre|d[áÁa] ordem|prevalece sobre").is_match(t)
}

/// Linha `PRÓXIMO: <ação> | <AAAA-MM-DD>`; com várias, a de data mais nova.
fn linha_proximo(linhas: &[String]) -> Option<Passo> {
    let re = re!(r"^\s*(?:[-*]\s+)?(?:\*\*)?\s*(?:PR[ÓO]XIMO|Pr[óo]ximo|pr[óo]ximo)\s*(?:\*\*)?\s*:(?:\*\*)?\s*(.+?)\s*\|\s*(\d{4}-\d{2}-\d{2})\s*(?:\*\*)?\s*$");
    let mut melhor: Option<Passo> = None;
    for l in linhas {
        let Some(c) = re.captures(l) else { continue };
        let texto = limpar(&c[1], MAX_PASSO);
        let data = c[2].to_string();
        if data_iso(&data).is_none() || feito(&c[1]) || !texto.chars().any(char::is_alphabetic) {
            continue;
        }
        if melhor.as_ref().is_none_or(|m| m.data.as_ref() < Some(&data)) {
            melhor = Some(Passo { texto, regra: "proximo", data: Some(data), ambiguo: false });
        }
    }
    melhor
}

fn prazo(linha: &str) -> Option<Prazo> {
    let marca = re!(r"^(?:[-*]\s+)?(?:\*\*)?PRAZO(?:\*\*)?\s*:(?:\*\*)?\s*(.*)$").captures(linha)?;
    let estrito = re!(r"^PRAZO:\s*(?:(\d{4}-\d{2}-\d{2})(?:\s+(\d{2}:\d{2}))?|nenhum)\s*\|\s*(.*)$").captures(linha);
    let ilegivel = || Prazo { data: None, hora: None, texto: limpar(&marca[1], MAX_PASSO), legivel: false };
    let Some(c) = estrito else { return Some(ilegivel()) };
    let data = c.get(1).map(|m| m.as_str().to_string());
    let hora = c.get(2).map(|m| m.as_str().to_string());
    let data_ruim = data.as_deref().is_some_and(|d| data_iso(d).is_none());
    let hora_ruim = hora.as_deref().is_some_and(|h| chrono::NaiveTime::parse_from_str(h, "%H:%M").is_err());
    if data_ruim || hora_ruim {
        return Some(ilegivel());
    }
    Some(Prazo { data, hora, texto: limpar(&c[3], MAX_PASSO), legivel: true })
}

fn encerrado(linhas: &[String]) -> bool {
    // A linha PRAZO que dá o caso por encerrado vale em qualquer altura.
    let declarado = linhas.iter().any(|l| {
        re!(r"(?i)^PRAZO:\s*nenhum\s*\|\s*(?:caso )?(?:encerrado|arquivado|baixado)").is_match(l)
            || re!(r"^(?:#{1,6}\s+|\*\*)\s*CASO (?:ENCERRADO|ARQUIVADO)").is_match(l)
    });
    declarado || linhas.iter().take(12).any(|l| {
        re!(r"(?i)^\*\*(?:status|estado)\b.{0,20}?(?:encerrad|arquivad|baixad|conclu[iíÍ]d)")
            .find(l)
            // "não encerrado" e "fase concluída; próximo passo: x" seguem abertos.
            .is_some_and(|m| {
                !re!(r"(?i)n[ãÃa]o\s|fase|etapa|parte").is_match(m.as_str())
                    && !re!(format!(r"(?i){P}[^:]{{0,30}}:\s*\S")).is_match(l)
            })
    })
}

pub fn ler_handoff(texto: &str, hoje: &str) -> Handoff {
    let texto = normalizar(texto);
    let linhas = linhas_uteis(&texto);
    let prazos = linhas.iter().filter_map(|l| prazo(l)).collect();
    let data_topo = linhas
        .iter()
        .filter(|l| !l.trim().is_empty() && !l.contains("PRAZO"))
        .take(10)
        .filter(|l| re!(r"(?i)^(?:#|\*\*|atualizad|[úÚu]ltima|data\b)").is_match(l.trim()))
        .filter_map(|l| data_em(l, hoje))
        .max();

    let proximo = linha_proximo(&linhas);
    // A linha PRÓXIMO vence tudo, até a marca de encerrado.
    let encerrado = proximo.is_none() && encerrado(&linhas);
    let passo = proximo.or_else(|| {
        if encerrado {
            return None;
        }
        let b = blocos(&linhas);
        let morto = mortos(&b);
        Doc { b, morto, hoje }.passo()
    });

    Handoff {
        encerrado,
        passo,
        prazos,
        linhas: texto.lines().count(),
        caracteres: texto.chars().count(),
        data_topo,
    }
}
