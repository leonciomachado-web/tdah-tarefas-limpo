use std::fs;
use std::path::{Path, PathBuf};

use tarefas_icm::*;

const HOJE: &str = "2026-05-20";

fn ler(t: &str) -> Handoff {
    ler_handoff(t, HOJE)
}

fn passo(t: &str) -> Passo {
    ler(t).passo.expect("esperava um passo")
}

fn confere(t: &str, regra: &str, texto: &str) {
    let p = passo(t);
    assert_eq!((p.regra, p.texto.as_str()), (regra, texto), "em {t:?}");
}

#[test]
fn linha_proximo_vence_tudo() {
    let t = "**Status: ENCERRADO**\n## Próximo passo\n1. Outra coisa\n**PRÓXIMO:** Ligar para o fornecedor de papel | 2026-05-18\n";
    confere(t, "proximo", "Ligar para o fornecedor de papel");
    assert_eq!(passo(t).data.as_deref(), Some("2026-05-18"));
    assert!(!ler(t).encerrado);
    confere("PROXIMO: Regar as plantas | 2026-05-01", "proximo", "Regar as plantas");
}

#[test]
fn regra_0_encerrado() {
    let h = ler("# Caso\n**Status: ENCERRADO em 2026-05-01.**\n## Próximo passo\n- Nada a fazer\n");
    assert!(h.encerrado && h.passo.is_none());
    assert!(!ler("**Estado:** não encerrado").encerrado);
    assert!(!ler("**Estado:** fase 1 concluída").encerrado);
}

#[test]
fn regra_1_agora() {
    let com = "## Próximo passo\n- Velho\n## AGORA (só este bloco dá ordem)\n- Contexto solto\n- **Próximo passo:** medir a mesa\n";
    confere(com, "agora", "medir a mesa");
    assert!(!passo(com).ambiguo);
    let sem = "## AGORA\n- ⚠ Atenção: a chave fica na gaveta\n- Nunca usar a porta lateral\n- Pintar a cerca\n";
    confere(sem, "agora", "Pintar a cerca");
    assert!(passo(sem).ambiguo);
}

#[test]
fn regra_2_titulo() {
    confere("## Próximo passo concreto\n\n1. Conferir o estoque\n2. Depois outro\n", "titulo", "Conferir o estoque");
    confere("### 2. PRÓXIMAS AÇÕES (18/05)\nEm ordem:\n- Separar as caixas\n", "titulo", "Separar as caixas");
    confere("## Where we left off\n## Next step\nWrite the intro.\n", "titulo", "Write the intro.");
    confere("## Próximo passo: varrer o quintal\n", "titulo", "varrer o quintal");
}

#[test]
fn regra_2_prefere_o_bloco_mais_novo() {
    let t = "## Próximo passo (02/05)\n- Antigo\n## Próximo passo (15/05)\n- Novo\n";
    confere(t, "titulo", "Novo");
    assert_eq!(passo(t).data.as_deref(), Some("2026-05-15"));
}

#[test]
fn item_feito_sai_com_a_continuacao() {
    for marca in ["[x] Lavar", "~~Lavar~~", "FEITO: lavar", "**CONCLUÍDO** lavar", "Lavar o carro: FEITO em 10/05", "✅ Lavar"] {
        let t = format!("## Próximo passo\n1. {marca}\n   detalhe do que foi lavado\n\n   - sub item\n2. Secar o piso\n");
        confere(&t, "titulo", "Secar o piso");
    }
    confere("## Próximo passo\n- Conferir se o muro não foi FEITO.\n", "titulo", "Conferir se o muro não foi FEITO.");
}

#[test]
fn regra_3_estado() {
    let t = "**Estado:** pasta aberta em 10/05;\npróximo passo: confirmar o endereço.\n";
    confere(t, "estado", "confirmar o endereço.");
    assert_eq!(passo(t).data.as_deref(), Some("2026-05-10"));
}

#[test]
fn estado_com_o_rotulo_na_linha_de_baixo() {
    confere("**Estado:** aberto em 10/05.\nPróximo passo: pesar a carga\n- Próximo passo: antigo\n", "estado", "pesar a carga");
}

#[test]
fn estado_colado_na_linha_prazo() {
    confere("PRAZO: nenhum | lote 3\n**Estado (05/05):** lido. Próximos passos: pesar a carga\n\n- Próximo passo: antigo\n", "estado", "pesar a carga");
}

#[test]
fn rotulo_mais_novo_vence_titulo() {
    confere("## Próximo passo\n- Em 02/05: ligar\n## Revisão 16/05\n- Próximo: visitar a obra\n", "rotulo", "visitar a obra");
}

#[test]
fn frase_datada_vence_lista_sem_data() {
    confere("## Pendências\n- [ ] Antiga\n\nVisto em 16/05.\n\n**16/05:** pronto. Próximo passo: entregar\n", "prosa", "entregar");
}

#[test]
fn data_de_nome_de_pasta_nao_conta() {
    assert_eq!(passo("# obra-2026-05-01-x\n## Próximo passo\n- Ir\n").data, None);
}

#[test]
fn caso_encerrado_declarado() {
    for t in ["**CASO ENCERRADO pelo dono.**\n", "## CASO ARQUIVADO\n", "PRAZO: nenhum | encerrado sem enviar\n"] {
        assert!(ler(&format!("{t}## Próximo passo\n- x\n")).encerrado, "em {t:?}");
    }
}

#[test]
fn rotulo_com_hora_no_parentese() {
    confere("**PRÓXIMO PASSO (13/05 09:00):** repetir a ligação\n", "rotulo", "repetir a ligação");
}

#[test]
fn chamada_longa_com_lista_e_o_passo() {
    let t = "## Próximo passo\nConfirmar com o vendedor, por telefone ou carta, se o pacote já foi enviado:\n- Se foi, guardar\n";
    assert!(passo(t).texto.starts_with("Confirmar com o vendedor"));
}

#[test]
fn regra_4_rotulo() {
    confere("Texto.\n\n- **Próxima ação (12/05):** testar a tela nova.\n", "rotulo", "testar a tela nova.");
    confere("**Próximo passo:**\n\n- Comprar tinta\n", "rotulo", "Comprar tinta");
}

#[test]
fn regra_5_caixa() {
    confere("## Lista\n- [x] um\n- [ ] Revisar a planta\n", "caixa", "Revisar a planta");
}

#[test]
fn regra_6_pendencias() {
    confere("## Pendências abertas\n- Trocar a lâmpada\n", "pendencias", "Trocar a lâmpada");
    confere("## Pendente\nAguardar a entrega\n", "pendencias", "Aguardar a entrega");
}

#[test]
fn regra_7_prosa() {
    confere("A reunião terminou bem. Próximo passo: ler o manual.\n", "prosa", "ler o manual.");
}

#[test]
fn entre_4_e_7_vale_a_data_mais_nova() {
    let t = "## Notas 02/05\n**Próximo passo:** antigo\n## Pendências 16/05\n- Recente\n";
    confere(t, "pendencias", "Recente");
}

#[test]
fn rotulo_sem_linha_em_branco_e_data_do_paragrafo() {
    let t = "## Notas\n**16/05 10h:** conferido.\nPróximo passo: medir o telhado\n## Pendências\n- [ ] Antiga\n";
    confere(t, "rotulo", "medir o telhado");
    assert_eq!(passo(t).data.as_deref(), Some("2026-05-16"));
}

#[test]
fn negrito_no_meio_da_frase_nao_corta() {
    confere("## Próximo passo\nEsperar a entrega até\n**27/05** sem falta.\n", "titulo", "Esperar a entrega até 27/05 sem falta.");
}

#[test]
fn marca_duvida_quando_ha_registro_mais_novo() {
    assert!(passo("## Notas 02/05\n**Próximo passo:** ligar\n## Revisão 16/05\ntexto\n").ambiguo);
    assert!(passo("## Próximo passo\n- Ligar\n## Revisão 16/05\ntexto\n").ambiguo);
    assert!(!passo("## Onde paramos (16/05)\n## Próximo passo\n- Ligar\n").ambiguo);
}

#[test]
fn prazo_de_caso_encerrado() {
    assert!(ler("## Próximo passo\n- x\nPRAZO: nenhum | caso encerrado em 01/05\n").encerrado);
}

#[test]
fn regra_8_nada() {
    for t in [
        "",
        "> Regra: o próximo passo: ficar no topo\n> ## Próximo passo\n> - x\n",
        "```\n## Próximo passo\n- x\n```\n<!--\n## Pendente\n- y\n-->\n| próximo passo: | z |\n",
        "# Só título\nTexto comum.\n",
    ] {
        assert_eq!(ler(t).passo, None, "em {t:?}");
    }
    assert_eq!(ler("").linhas, 0);
}

#[test]
fn texto_sai_puro() {
    let t = "\u{feff}## Próximo passo\r\n- **Ver** o `arquivo` em [a ata](http://x.y/z) e [[nota|a nota]]\u{202e}\u{200b}\0\u{9b}\r\n";
    confere(t, "titulo", "Ver o arquivo em a ata e a nota");
}

#[test]
fn corte_entre_palavras_com_acento() {
    let p = passo(&format!("## Próximo passo\n- {}\n", "ação ".repeat(100)));
    assert!(p.texto.chars().count() <= 280);
    assert!(p.texto.ends_with("ação..."));
    let sem_espaco = passo(&format!("## Próximo passo\n- {}\n", "é".repeat(400)));
    assert_eq!(sem_espaco.texto.chars().count(), 280);
}

#[test]
fn prazos() {
    let h = ler("PRAZO: 2026-05-25 14:00 | entregar a maquete\ntexto\nPRAZO: nenhum | sem data\nPRAZO: até sexta\nPRAZO: 2026-13-40 | ruim\n**PRAZO:** 2026-05-25 | negrito\n");
    let v: Vec<_> = h.prazos.iter().map(|p| (p.data.as_deref(), p.hora.as_deref(), p.legivel)).collect();
    assert_eq!(
        v,
        [(Some("2026-05-25"), Some("14:00"), true), (None, None, true), (None, None, false), (None, None, false), (None, None, false)]
    );
    assert_eq!(h.prazos[0].texto, "entregar a maquete");
    assert_eq!(h.prazos[2].texto, "até sexta");
}

#[test]
fn contexto() {
    let c = ler_contexto("# X\n## O que esta pasta é\nOficina de **bicicletas**.\n## O que o humano checa\n- [ ] Freios\n- Pneus\n## Outro\n- não\n");
    assert_eq!(c.o_que_e.as_deref(), Some("Oficina de bicicletas."));
    assert_eq!(c.humano_checa, ["Freios", "Pneus"]);
    assert_eq!(ler_contexto(""), Contrato { o_que_e: None, humano_checa: vec![] });
}

/// Pasta temporária própria de cada teste.
struct Temp(PathBuf);

impl Temp {
    fn novo(nome: &str) -> Temp {
        let p = std::env::temp_dir().join(format!("tarefas-icm-{}-{nome}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("raiz")).expect("cria raiz");
        Temp(p)
    }
    fn raiz(&self) -> PathBuf {
        self.0.join("raiz")
    }
    fn grava(&self, rel: &str, texto: &str) {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().expect("pai")).expect("cria pasta");
        fs::write(p, texto).expect("grava");
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn juncao(de: &Path, para: &Path) {
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([de, para])
            .output()
            .expect("mklink")
            .status
            .success()
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(para, de).expect("link");
}

#[test]
fn abrir_recusa() {
    let t = Temp::novo("recusa");
    t.grava("fora/_HANDOFF.md", "segredo");
    t.grava("raiz/area/a/_HANDOFF.md", "x");
    juncao(&t.raiz().join("area").join("atalho"), &t.0.join("fora"));
    let r = t.raiz();
    assert_eq!(abrir(&r, "../fora", HOJE), Err(Recusa::ForaDaRaiz));
    assert_eq!(abrir(&r, "area/../../fora", HOJE), Err(Recusa::ForaDaRaiz));
    assert_eq!(abrir(&r, t.0.join("fora").to_str().expect("utf8"), HOJE), Err(Recusa::ForaDaRaiz));
    assert_eq!(abrir(&r, "area/atalho", HOJE), Err(Recusa::ForaDaRaiz));
    assert_eq!(abrir(&r, "area/nada", HOJE), Err(Recusa::NaoExiste));
    for ruim in ["", r"\\servidor\x", "//servidor/x", r"\\?\C:\x", r"\\.\pipe\x", "\"area/a\"", "area/NUL", "area/a:fluxo", "C:area"] {
        assert_eq!(abrir(&r, ruim, HOJE), Err(Recusa::Invalido), "em {ruim:?}");
    }
    // A varredura não segue a junção.
    assert_eq!(varrer(&r, &["area", "..", "nao-ha"], HOJE).len(), 1);
}

#[test]
fn abrir_sobe_ate_dois_niveis() {
    let t = Temp::novo("subida");
    t.grava("raiz/_HANDOFF.md", "da raiz");
    t.grava("raiz/area/_HANDOFF.md", "da área");
    t.grava("raiz/area/proj/_HANDOFF.md", "## Próximo passo\n- Varrer\n");
    t.grava("raiz/area/proj/CONTEXT.md", "## O que é\nUm projeto.\n");
    t.grava("raiz/area/proj/a/b/c/nota.txt", "n");
    t.grava("raiz/area/solta/x/y/nota.txt", "n");
    let r = t.raiz();

    let p = abrir(&r, r"area\proj\a\b", HOJE).expect("abre");
    assert_eq!((p.subiu, p.area.as_str()), (2, "area"));
    assert!(p.caminho.ends_with("proj") && p.contexto.is_some());
    let maiusc = abrir(&r, &r.join("AREA/PROJ/a").to_string_lossy(), HOJE);
    if cfg!(windows) {
        assert_eq!(maiusc.expect("abre").subiu, 1);
    }
    // Três níveis é longe demais; a área e a raiz nunca são alcançadas.
    for longe in ["area/proj/a/b/c", "area/solta/x", "area/solta/x/y/nota.txt"] {
        let p = abrir(&r, longe, HOJE).expect("abre");
        assert!(p.handoff.is_none() && p.subiu == 0, "em {longe}");
    }
    let arquivo = abrir(&r, "area/proj/_HANDOFF.md", HOJE).expect("abre");
    assert_eq!(arquivo.handoff.expect("handoff").conteudo.passo.expect("passo").texto, "Varrer");
}

#[test]
fn varrer_pula_pastas_e_ordena() {
    let t = Temp::novo("varrer");
    for p in ["area/b", "area/a", "area/a/_historico", "area/Versões", "area/_quarentena-1", "area/node_modules/x", "area/1/2/3/4/5/6"] {
        t.grava(&format!("raiz/{p}/_HANDOFF.md"), "x");
    }
    let v = varrer(&t.raiz(), &["area"], HOJE);
    let nomes: Vec<_> = v.iter().map(|p| p.caminho.file_name().expect("nome").to_string_lossy().into_owned()).collect();
    assert_eq!(nomes, ["a", "b"]);
    // Mudou o tamanho, o cache não serve.
    t.grava("raiz/area/a/_HANDOFF.md", "## Próximo passo\n- Novo\n");
    assert!(varrer(&t.raiz(), &["area"], HOJE)[0].handoff.as_ref().is_some_and(|a| a.conteudo.passo.is_some()));
}

const DIA: i64 = 86_400_000;
/// 2026-05-20 12:00 UTC.
const AGORA: i64 = 1_779_278_400_000;

fn pasta(texto: &str, modificado_ms: i64) -> Pasta {
    Pasta {
        caminho: "x".into(),
        area: "x".into(),
        handoff: Some(Arquivo { caminho: "x".into(), modificado_ms, conteudo: ler(texto) }),
        contexto: None,
        subiu: 0,
    }
}

#[test]
fn cada_selo() {
    let ok = "## Próximo passo\n- Ir\nPRAZO: 2026-05-20 | hoje não venceu\n";
    assert_eq!(selos(&pasta(ok, AGORA), Some(AGORA), HOJE), []);
    let vencido = "## Próximo passo\n- Ir\nPRAZO: 2026-05-19 | ontem\n";
    assert_eq!(selos(&pasta(vencido, AGORA), None, HOJE), [Selo::PrazoVencido]);
    let cumprido = format!("{ok}PRAZO: 2026-05-19 | etapa de ontem\n");
    assert_eq!(selos(&pasta(&cumprido, AGORA), None, HOJE), [], "ainda há prazo por vir");
    assert_eq!(selos(&Pasta { handoff: None, ..pasta("", 0) }, None, HOJE), [Selo::SemHandoff]);
    assert_eq!(selos(&pasta(ok, AGORA - 2 * DIA), Some(AGORA), HOJE), [Selo::Velho]);
    let topo = "# Obra 01/05\n## Próximo passo\n- Ir\n";
    assert_eq!(selos(&pasta(topo, AGORA), Some(AGORA), HOJE), [Selo::Velho]);
    assert_eq!(selos(&pasta(topo, AGORA), Some(AGORA - 9 * DIA), HOJE), []);
    assert_eq!(selos(&pasta("texto", AGORA), None, HOJE), [Selo::SemPasso]);
    let grande = "linha\n".repeat(151);
    assert_eq!(selos(&pasta(&grande, AGORA), None, HOJE), [Selo::SemPasso, Selo::AcimaDoTeto]);
    let fechado = format!("**Status: ENCERRADO**\nPRAZO: 2026-01-01 | velho\n{}", "é".repeat(10_001));
    assert_eq!(selos(&pasta(&fechado, 0), Some(AGORA), HOJE), [Selo::AcimaDoTeto]);
    for s in [Selo::PrazoVencido, Selo::SemHandoff, Selo::Velho, Selo::SemPasso, Selo::AcimaDoTeto] {
        assert!(s.frase().ends_with('.') && !s.frase().contains('\u{2014}'));
    }
}
