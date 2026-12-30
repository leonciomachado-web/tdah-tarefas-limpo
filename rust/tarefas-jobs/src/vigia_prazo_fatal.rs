//! `scripts/job-vigia-prazo-fatal.ts` + `vigia-prazo-fatal-resposta.ts` + o sinal de
//! `lib/vigiaVivo.ts`. Roda a cada 10 min: alerta de prazo fatal (só ntfy desde 18/12/2026),
//! botão "Já enviei" (pausa, nunca conclui) e sinal "estou vivo" para o VPS.
//!
//! A escada (`ehFatal`, `degrauDevido`, textos) é a do `tarefas-nucleo`. Não há
//! JobRun: o que persiste é o JSON de estado. O banco é só lido.

use std::io::Write;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tarefas_dados::tempo::Ms;
use tarefas_dados::texto::js_trim;
use tarefas_dados::vigias::{self, TaskComPrazo};
use tarefas_dados::SqlitePool;
use tarefas_nucleo::js::number_to_string;
use tarefas_nucleo::port;

use crate::comum::hora_local;
use crate::ntfy;

/// `println!` e `eprintln!` derrubam o processo quando não dá para escrever (disco cheio no arquivo de
/// log), e o alarme não sairia. Aqui a falha do log é ignorada.
macro_rules! diz {
    ($($a:tt)*) => {{ let _ = writeln!(std::io::stdout(), $($a)*); }};
}
macro_rules! queixa {
    ($($a:tt)*) => {{ let _ = writeln!(std::io::stderr(), $($a)*); }};
}

pub const NOME: &str = "vigia-prazo-fatal";
const PAUSA_MS: i64 = 2 * 60 * 60_000;
const MAX_PAUSAS: i64 = 2;
const CORPO_RESPOSTA: &str = "ja-enviei";

/// Onde o job grava e o que ele chama fora do ntfy. A conferência é obrigada a
/// trocar os dois: os reais tocam o celular do dono. (Pushover saiu em 18/12/2026.)
pub struct Caminhos {
    pub estado: String,
    pub ligar: String,
    /// `--simular`: só imprime; não envia, não grava.
    pub simular: bool,
}

impl Caminhos {
    /// `None` sem arquivo de estado: o job se recusa a rodar. Sem script, não há ligação.
    pub fn reais() -> Option<Self> {
        Some(Caminhos {
            estado: tarefas_dados::local::vigia_estado()?,
            ligar: tarefas_dados::local::vigia_ligar().unwrap_or_default(),
            simular: false,
        })
    }
}

/// Variável presente e não vazia (o `if (x)` do JS).
fn var(nome: &str) -> Option<String> {
    std::env::var(nome).ok().filter(|v| !v.is_empty())
}

fn sem_barra_final(url: &str) -> &str {
    url.strip_suffix('/').unwrap_or(url)
}

/// `new Date(iso).getTime()` do que este job grava; `None` = data inválida.
fn instante(v: Option<&Value>) -> Option<i64> {
    v.and_then(Value::as_str).and_then(Ms::de_iso).map(|m| m.0)
}

// ---------- estado ----------

/// Mapas por chave `<id>|<prazo>`, na ordem em que o JSON os trouxe.
#[derive(Default)]
struct Estado {
    degraus: Map<String, Value>,
    ultimo: Map<String, Value>,
    inicio: Map<String, Value>,
    pausado_ate: Map<String, Value>,
    pausas: Map<String, Value>,
    resposta_desde: Option<Value>,
}

impl Estado {
    /// `Err` = JSON quebrado ou de outra forma. Quem trata é `carregar`.
    fn de_json(texto: &str) -> Result<Estado, String> {
        let bruto: Value = serde_json::from_str(texto).map_err(|e| format!("estado ilegível: {e}"))?;
        let mapa = |v: Option<&Value>| v.and_then(Value::as_object).cloned().unwrap_or_default();
        let errado = || "estado ilegível: formato inesperado".to_string();
        let o = bruto.as_object().ok_or_else(errado)?;
        // Formato antigo: o arquivo inteiro era o mapa chave -> degraus.
        if !o.contains_key("degraus") {
            if !o.values().all(Value::is_array) {
                return Err(errado());
            }
            return Ok(Estado { degraus: o.clone(), ..Estado::default() });
        }
        let mapas = ["degraus", "ultimo", "inicio", "pausadoAte", "pausas"];
        if mapas.iter().any(|k| o.get(*k).is_some_and(|v| !v.is_object() && !v.is_null())) {
            return Err(errado());
        }
        let nao_nulo = |k: &str| o.get(k).filter(|v| !v.is_null());
        Ok(Estado {
            degraus: mapa(o.get("degraus")),
            ultimo: mapa(o.get("ultimo")),
            inicio: mapa(nao_nulo("inicio").or(nao_nulo("ultimo"))),
            pausado_ate: mapa(o.get("pausadoAte")),
            pausas: mapa(o.get("pausas")),
            resposta_desde: o.get("respostaDesde").cloned(),
        })
    }

    /// `JSON.stringify(estado, null, 2)`, sem quebra de linha no fim.
    fn para_json(&self) -> String {
        let mut o = Map::new();
        o.insert("degraus".into(), self.degraus.clone().into());
        o.insert("ultimo".into(), self.ultimo.clone().into());
        o.insert("inicio".into(), self.inicio.clone().into());
        o.insert("pausadoAte".into(), self.pausado_ate.clone().into());
        o.insert("pausas".into(), self.pausas.clone().into());
        if let Some(d) = &self.resposta_desde {
            o.insert("respostaDesde".into(), d.clone());
        }
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default()
    }

    /// Nunca derruba a rodada. O segundo valor diz se a rodada pode gravar por cima do arquivo.
    ///
    /// Arquivo ruim vale o estado padrão (vazio). Efeito: o degrau vencido mais alto sai de novo, mesmo
    /// já avisado, e as pausas do "Já enviei" somem. É de propósito: repetir um aviso é melhor que calar.
    /// O arquivo ruim é renomeado, nunca apagado; no ensaio (`simular`) fica onde está.
    fn carregar(caminho: &str, simular: bool, agora: Ms) -> (Estado, bool) {
        let bytes = match std::fs::read(caminho) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Estado::default(), true),
            Err(e) => {
                // Pode estar bom (preso por outro programa): não mexe nele.
                queixa!("AVISO estado não lido ({e}): a rodada segue com o estado padrão e não grava");
                return (Estado::default(), false);
            }
        };
        let motivo = match Estado::de_json(&String::from_utf8_lossy(&bytes)) {
            Ok(estado) => return (estado, true),
            Err(motivo) => motivo,
        };
        queixa!("AVISO {motivo}: a rodada segue com o estado padrão (avisos já dados podem repetir)");
        if simular {
            return (Estado::default(), false);
        }
        let destino = format!("{caminho}.ruim-{}", agora.0);
        // `rename` sobrescreve: nunca por cima de uma cópia guardada antes.
        let livre = !std::path::Path::new(&destino).exists();
        match livre.then(|| std::fs::rename(caminho, &destino)) {
            Some(Ok(())) => {
                queixa!("AVISO estado ruim guardado em {destino}");
                (Estado::default(), true)
            }
            falha => {
                let porque = falha.and_then(Result::err).map_or("o nome já existe".to_string(), |e| e.to_string());
                queixa!("AVISO estado ruim não foi guardado ({porque}): fica onde está e a rodada não grava");
                (Estado::default(), false)
            }
        }
    }

    /// Arquivo temporário na mesma pasta e troca de nome: disco cheio ou queda no meio deixam o
    /// estado anterior inteiro, nunca um arquivo de 0 byte.
    fn salvar(&self, caminho: &str) -> Result<(), String> {
        let erro = |e: std::io::Error| format!("não gravou o estado: {e}");
        if let Some(pasta) = std::path::Path::new(caminho).parent() {
            std::fs::create_dir_all(pasta).map_err(erro)?;
        }
        let temporario = format!("{caminho}.tmp");
        let gravar = || {
            let mut arquivo = std::fs::File::create(&temporario)?;
            arquivo.write_all(self.para_json().as_bytes())?;
            arquivo.sync_all()?;
            drop(arquivo);
            std::fs::rename(&temporario, caminho)
        };
        gravar().map_err(|e| {
            let _ = std::fs::remove_file(&temporario);
            erro(e)
        })
    }
}

// ---------- botão "Já enviei" ----------

/// O botão é público: o nome do tópico de resposta precisa ser longo.
fn topico_resposta_valido(t: &str) -> bool {
    t.len() >= 16 && ntfy::nome_de_topico(t)
}

/// Nunca leva token nem cabeçalho: quem lê o tópico do alerta vê o botão.
fn botao_ja_enviei(url: &str, topico: &str) -> Option<Value> {
    topico_resposta_valido(topico).then(|| {
        json!([{
            "action": "http",
            "label": "Já enviei",
            "url": format!("{}/{topico}", sem_barra_final(url)),
            "method": "POST",
            "body": CORPO_RESPOSTA,
            "clear": true,
        }])
    })
}

/// Os `time` das mensagens que são resposta do botão. Linha ruim é ignorada.
fn interpretar_respostas(texto: &str) -> Vec<f64> {
    texto
        .split('\n')
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|m| {
            m.get("event").and_then(Value::as_str) == Some("message")
                && m.get("message").and_then(Value::as_str).is_some_and(|t| js_trim(t) == CORPO_RESPOSTA)
        })
        .filter_map(|m| m.get("time").and_then(Value::as_f64))
        .collect()
}

async fn ler_respostas(url: &str, topico: &str, desde: Option<&Value>) -> Result<Vec<f64>, String> {
    let desde = match desde.and_then(Value::as_f64) {
        Some(d) => number_to_string(d + 1.0),
        None => "12h".to_string(),
    };
    let (status, bytes) = ntfy::obter(&format!("{}/{topico}/json?poll=1&since={desde}", sem_barra_final(url))).await?;
    if !(200..=299).contains(&status) {
        return Err(format!("leitura do tópico de resposta deu {status}"));
    }
    let sem_bom = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    Ok(interpretar_respostas(&String::from_utf8_lossy(sem_bom)))
}

/// Só escada que começou antes da resposta: resposta antiga não pausa escada nova.
fn chaves_pausadas(tempos: &[f64], inicio: &Map<String, Value>) -> Vec<String> {
    let Some(recente) = tempos.iter().copied().reduce(f64::max) else { return Vec::new() };
    inicio
        .iter()
        .filter(|(_, v)| instante(Some(v)).is_some_and(|i| i as f64 <= recente * 1000.0))
        .map(|(c, _)| c.clone())
        .collect()
}

fn pausas_de(pausas: &Map<String, Value>, chave: &str) -> i64 {
    pausas.get(chave).and_then(Value::as_i64).unwrap_or(0)
}

/// (a pausar, ignoradas por limite)
fn separar_pausas(alvo: Vec<String>, pausas: &Map<String, Value>) -> (Vec<String>, Vec<String>) {
    alvo.into_iter().partition(|c| pausas_de(pausas, c) < MAX_PAUSAS)
}

/// O ntfy de um grupo só é pulado com TODAS as tarefas pausadas.
fn ntfy_pulado(chaves: &[&str], pausado_ate: &Map<String, Value>, agora: Ms) -> bool {
    !chaves.is_empty() && chaves.iter().all(|c| instante(pausado_ate.get(*c)).is_some_and(|ate| ate > agora.0))
}

/// Sem o segundo canal (Pushover saiu em 18/12/2026), a pausa do botão nunca cobre o degrau
/// `ultima` (1h30 antes do prazo): é o único alerta que não pode ficar mudo.
fn pausa_vale(degrau: &str) -> bool {
    degrau != "ultima"
}

fn texto_confirmacao(ate: Ms, qtd: usize) -> (&'static str, String) {
    (
        "Escada de prazo pausada",
        format!(
            "Alertas pausados até {} ({qtd} tarefa(s)). A tarefa continua aberta até você concluí-la no app; depois dessa hora os alertas voltam sozinhos. O último aviso antes do prazo não é pausado.",
            hora_local(ate)
        ),
    )
}

// ---------- canais ----------

/// Push do alerta (prioridade 5, com o botão) ou da confirmação da pausa (3, sem).
async fn push_ntfy(titulo: &str, mensagem: &str, confirmacao: bool) -> Result<(), String> {
    let url = var("NTFY_URL").ok_or("NTFY_URL ausente")?;
    let mut corpo = json!({
        "topic": ntfy::topico_alerta(),
        "title": titulo,
        "message": mensagem,
        "priority": if confirmacao { 3 } else { 5 },
        "tags": [if confirmacao { "white_check_mark" } else { "rotating_light" }],
    });
    let resposta = var("NTFY_TOPICO_RESPOSTA").unwrap_or_default();
    if !confirmacao && let Some(botao) = botao_ja_enviei(&url, &resposta) {
        corpo["actions"] = botao;
    }
    let status = ntfy::publicar(sem_barra_final(&url), corpo.to_string()).await?;
    if !(200..=299).contains(&status) {
        return Err(format!("ntfy respondeu {status}"));
    }
    Ok(())
}

/// Ligação pelo Twilio. Só com `VIGIA_LIGAR=1` (hoje desligada).
async fn ligar(script: &str, fala: &str) -> Result<(), String> {
    let saida = tokio::process::Command::new("pwsh")
        .args(["-NoProfile", "-File", script, "-Mensagem", fala])
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(60), saida).await {
        Ok(Ok(s)) if s.status.success() => Ok(()),
        Ok(Ok(s)) => Err(format!(
            "twilio-ligar saiu com {}: {}",
            s.status.code().map_or("null".to_string(), |c| c.to_string()),
            String::from_utf8_lossy(&s.stderr)
        )),
        Ok(Err(e)) => Err(format!("twilio-ligar saiu com null: {e}")),
        Err(_) => Err("twilio-ligar saiu com null: passou de 60 s".to_string()),
    }
}

// ---------- tarefas e sinal ----------

fn como_valor(t: &TaskComPrazo) -> Value {
    serde_json::to_value(t).unwrap_or(Value::Null)
}

fn momento_prazo_ms(t: &TaskComPrazo) -> Option<i64> {
    let data = port::momento_prazo(como_valor(t)).ok()?;
    instante(data.get("$date"))
}

fn eh_fatal(t: &TaskComPrazo) -> bool {
    port::eh_fatal(t.description.clone()).unwrap_or(false)
}

/// O JSON do sinal "estou vivo", que o verificador do VPS lê.
fn montar_sinal(abertas: &[TaskComPrazo], agora: Ms) -> String {
    let fatais: Vec<&TaskComPrazo> = abertas.iter().filter(|t| eh_fatal(t)).collect();
    let proximo = fatais.iter().filter_map(|t| momento_prazo_ms(t)).filter(|ms| *ms > agora.0).min();
    json!({ "v": 1, "ts": agora.iso(), "proximoFatal": proximo.map(|ms| Ms(ms).iso()), "fatais": fatais.len() }).to_string()
}

/// Nunca derruba o vigia: devolve o motivo para o log.
async fn enviar_sinal(sinal: &str) -> Result<(), String> {
    let valor = std::env::var("NTFY_TOPICO_VIVO").unwrap_or_default();
    let topico = js_trim(&valor);
    if !ntfy::nome_de_topico(topico) {
        return Err("NTFY_TOPICO_VIVO ausente ou inválido (sinal desligado)".to_string());
    }
    let url = var("NTFY_URL").ok_or("NTFY_URL ausente")?;
    // Prioridade 1 e sem tags: não toca em quem assinar o tópico por engano.
    let corpo = json!({ "topic": topico, "title": "vigia vivo", "message": sinal, "priority": 1 });
    let status = ntfy::publicar(sem_barra_final(&url), corpo.to_string()).await?;
    if !(200..=299).contains(&status) {
        return Err(format!("ntfy respondeu {status}"));
    }
    Ok(())
}

// ---------- a rodada ----------

struct Grupo {
    degrau: String,
    hora: String,
    /// (chave, degraus a marcar como enviados)
    itens: Vec<(String, Vec<String>)>,
    /// Títulos das tarefas do grupo: vão no texto do alerta.
    titulos: Vec<String>,
}

/// Põe o nome das tarefas antes da mensagem (até 3, com 90 caracteres cada).
/// Espelho de `comTitulos` em `lib/prazoFatal.ts`.
fn com_titulos(titulos: &[String], mensagem: &str) -> String {
    let validos: Vec<&str> = titulos.iter().map(|t| js_trim(t)).filter(|t| !t.is_empty()).collect();
    let mut linhas: Vec<String> = validos
        .iter()
        .take(3)
        .map(|t| {
            if t.chars().count() > 90 {
                format!("{}...", t.chars().take(90).collect::<String>())
            } else {
                t.to_string()
            }
        })
        .collect();
    if validos.len() > 3 {
        linhas.push(format!("e mais {}", validos.len() - 3));
    }
    linhas.push(mensagem.to_string());
    linhas.join("\n")
}

fn textos(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// Respostas do botão: pausa por 2 h o ntfy das escadas em curso (exceto o degrau ultima). Nunca conclui.
async fn tratar_respostas(estado: &mut Estado, abertas: &[String], c: &Caminhos, agora: Ms) -> Result<(), String> {
    let (Some(url), Some(topico)) = (var("NTFY_URL"), var("NTFY_TOPICO_RESPOSTA")) else { return Ok(()) };
    if !topico_resposta_valido(&topico) {
        return Ok(());
    }
    let tempos = ler_respostas(&url, &topico, estado.resposta_desde.as_ref()).await?;
    let candidatas = chaves_pausadas(&tempos, &estado.inicio).into_iter().filter(|k| abertas.contains(k)).collect();
    let (pausar, ignoradas) = separar_pausas(candidatas, &estado.pausas);
    for k in ignoradas {
        queixa!("IGNORADA: resposta \"Já enviei\" para {k}: limite de {MAX_PAUSAS} pausas já usado; escada segue normal");
    }
    if !pausar.is_empty() {
        let ate = Ms(agora.0 + PAUSA_MS);
        let (titulo, mensagem) = texto_confirmacao(ate, pausar.len());
        if c.simular {
            diz!("[simular] \"Já enviei\" pausaria o ntfy de {} escada(s) até {}: {mensagem}", pausar.len(), ate.iso());
        } else {
            // Pausa que não grava seria relida e renovada a cada rodada, calando o alarme: recusa.
            estado.salvar(&c.estado).map_err(|e| format!("pausa recusada: {e}"))?;
            // Só registra a pausa se a confirmação chegou; senão a resposta é relida.
            push_ntfy(titulo, &mensagem, true).await?;
            for k in &pausar {
                estado.pausado_ate.insert(k.clone(), ate.iso().into());
                let n = pausas_de(&estado.pausas, k) + 1;
                estado.pausas.insert(k.clone(), n.into());
            }
            diz!(
                "\"Já enviei\": ntfy de {} escada(s) pausado até {}; menos o degrau ultima; tarefas seguem abertas",
                pausar.len(),
                ate.iso()
            );
        }
    }
    if !c.simular && let Some(max) = tempos.iter().copied().reduce(f64::max) {
        // Inteiro sai sem ".0", como no JSON.stringify.
        estado.resposta_desde = Some(if max.fract() == 0.0 { json!(max as i64) } else { json!(max) });
    }
    Ok(())
}

/// Manda o alerta de um degrau. Devolve a linha do que saiu.
async fn alertar(g: &Grupo, estado: &Estado, c: &Caminhos, agora: Ms) -> Result<Option<String>, String> {
    let tx = port::texto_alerta(g.degrau.clone(), g.hora.clone(), g.itens.len() as f64)?;
    let texto = |k: &str| tx.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let (titulo, mensagem) = (texto("titulo"), com_titulos(&g.titulos, &texto("mensagem")));
    let com_ligacao = port::liga_no_degrau(g.degrau.clone())? && var("VIGIA_LIGAR").as_deref() == Some("1");
    let chaves: Vec<&str> = g.itens.iter().map(|(k, _)| k.as_str()).collect();
    let pula = pausa_vale(&g.degrau) && ntfy_pulado(&chaves, &estado.pausado_ate, agora);
    if c.simular {
        diz!(
            "[simular] push {}\"{titulo}: {mensagem}\"{}",
            if pula { "(ntfy PAUSADO) " } else { "ntfy 5 " },
            if com_ligacao { " + LIGAÇÃO" } else { "" }
        );
        return Ok(None);
    }
    // Único canal: ntfy. Se falhar, o degrau não conta como enviado e a próxima rodada (10 min) tenta de novo.
    let rn = if pula { Ok(()) } else { push_ntfy(&titulo, &mensagem, false).await };
    let degrau = &g.degrau;
    rn?;
    if com_ligacao && !c.ligar.is_empty() {
        ligar(&c.ligar, &texto("fala")).await?;
    }
    Ok(Some(format!("enviado: {degrau} ({} tarefa(s)) ntfy={}", g.itens.len(), if pula { "pausado" } else { "fulfilled" })))
}

/// A rodada inteira. `Ok(false)` = algum degrau falhou (tenta de novo na próxima) ou o estado não grava.
pub async fn rodar(pool: &SqlitePool, c: &Caminhos, agora: Ms) -> Result<bool, String> {
    let (mut estado, pode_gravar) = Estado::carregar(&c.estado, c.simular, agora);
    let abertas = vigias::abertas_com_prazo(pool).await.map_err(|e| format!("não leu as tarefas: {e}"))?;
    let mut fatais = Vec::new();
    for t in abertas.iter().filter(|t| eh_fatal(t)) {
        fatais.push((port::chave_estado(como_valor(t))?, t));
    }

    // Falha na leitura da resposta nunca derruba o alerta.
    let chaves_abertas: Vec<String> = fatais.iter().map(|(k, _)| k.clone()).collect();
    if let Err(e) = tratar_respostas(&mut estado, &chaves_abertas, c, agora).await {
        queixa!("ERRO lendo o tópico de resposta ou confirmando a pausa: {e}");
    }

    // Um alerta só por degrau, mesmo com vários prazos.
    let mut grupos: Vec<Grupo> = Vec::new();
    for (chave, t) in &fatais {
        let decisao = port::degrau_devido(
            como_valor(t),
            json!({ "$date": agora.iso() }),
            textos(estado.degraus.get(chave)),
            instante(estado.ultimo.get(chave)).map(|u| u as f64),
        )?;
        let Some(degrau) = decisao.get("disparar").and_then(Value::as_str) else { continue };
        let item = (chave.clone(), textos(decisao.get("marcar")));
        // Falha ao ler o título nunca derruba o alerta: sai só o texto genérico.
        let nome = vigias::titulo(pool, &t.id).await.ok().flatten().unwrap_or_default();
        match grupos.iter_mut().find(|g| g.degrau == degrau) {
            Some(g) => {
                g.itens.push(item);
                g.titulos.push(nome);
            }
            None => grupos.push(Grupo {
                degrau: degrau.to_string(),
                hora: t.deadline_time.clone().unwrap_or_else(|| "23:59".to_string()),
                itens: vec![item],
                titulos: vec![nome],
            }),
        }
    }

    let devidos: Vec<&str> = grupos.iter().map(|g| g.degrau.as_str()).collect();
    diz!(
        "{} fatais abertas: {}; degraus a disparar: {}; topico do alerta: {}",
        agora.iso(),
        fatais.len(),
        if devidos.is_empty() { "nenhum".to_string() } else { devidos.join(", ") },
        if ntfy::topico_alerta() == ntfy::TOPICO_ALERTA_PADRAO { "padrao (leitura exige login)" } else { "NTFY_TOPICO_PRAZO" },
    );

    let mut tudo_certo = c.simular || pode_gravar;
    for g in &grupos {
        match alertar(g, &estado, c, agora).await {
            Ok(None) => {}
            Ok(Some(linha)) => {
                for (chave, marcar) in &g.itens {
                    let mut enviados = textos(estado.degraus.get(chave));
                    for d in marcar {
                        if !enviados.contains(d) {
                            enviados.push(d.clone());
                        }
                    }
                    estado.degraus.insert(chave.clone(), json!(enviados));
                    estado.ultimo.insert(chave.clone(), agora.iso().into());
                    estado.inicio.entry(chave.clone()).or_insert_with(|| agora.iso().into());
                }
                diz!("{linha}");
            }
            // Não marca como enviado: tenta de novo na próxima rodada.
            Err(e) => {
                tudo_certo = false;
                queixa!("ERRO no degrau {}: {e}", g.degrau);
            }
        }
    }

    // Falha ao gravar não derruba a rodada: os alertas já saíram; o código de saída é 1.
    if !c.simular && pode_gravar && let Err(e) = estado.salvar(&c.estado) {
        queixa!("ERRO {e}; os avisos desta rodada vão repetir na próxima");
        tudo_certo = false;
    }

    // Sinal "estou vivo": no fim, depois dos alertas, e só se a rodada chegou aqui.
    let sinal = montar_sinal(&abertas, agora);
    if c.simular {
        diz!("[simular] sinal vivo: {sinal}");
    } else if let Err(motivo) = enviar_sinal(&sinal).await {
        queixa!("AVISO sinal vivo nao enviado: {motivo}");
    }
    Ok(tudo_certo)
}

#[cfg(test)]
mod testes {
    use super::*;

    const TOPICO: &str = "tarefas-resp-TESTE0000000000000000";

    fn ms(iso: &str) -> Ms {
        Ms::de_iso(iso).unwrap()
    }

    fn tarefa(descricao: &str, dia: &str, hora: Option<&str>) -> TaskComPrazo {
        TaskComPrazo {
            id: "x".into(),
            description: Some(descricao.into()),
            deadline: Some(dia.into()),
            deadline_time: hora.map(Into::into),
            planned_for: None,
            planned_time: None,
        }
    }

    fn mapa(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn alerta_diz_o_nome_da_tarefa() {
        assert_eq!(com_titulos(&[], "Base."), "Base.");
        assert_eq!(com_titulos(&[" Ofício 1 ".into(), String::new()], "Base."), "Ofício 1\nBase.");
        let longo = "é".repeat(95);
        assert_eq!(com_titulos(&[longo], "B"), format!("{}...\nB", "é".repeat(90)));
        let varios: Vec<String> = (1..=5).map(|n| format!("t{n}")).collect();
        assert_eq!(com_titulos(&varios, "B"), "t1\nt2\nt3\ne mais 2\nB");
    }

    #[test]
    fn prazo_e_hora_de_brasilia() {
        let t = tarefa("#fatal", "2026-11-24", None);
        assert_eq!(momento_prazo_ms(&t), Some(ms("2026-11-25T02:59:00Z").0));
        assert_eq!(momento_prazo_ms(&tarefa("#fatal", "lixo", None)), None);
    }

    #[test]
    fn sinal_leva_o_proximo_prazo_fatal_futuro() {
        let abertas = [
            tarefa("#fatal", "2026-11-20", None),
            tarefa("#fatal", "2026-11-30", Some("10:00")),
            tarefa("#fatal", "2026-11-26", Some("18:00")),
            tarefa("sem marca", "2026-11-25", None),
        ];
        let agora = ms("2026-11-24T12:00:00Z");
        assert_eq!(
            montar_sinal(&abertas, agora),
            r#"{"v":1,"ts":"2026-11-24T12:00:00.000Z","proximoFatal":"2026-11-26T21:00:00.000Z","fatais":3}"#
        );
        assert_eq!(
            montar_sinal(&[], agora),
            r#"{"v":1,"ts":"2026-11-24T12:00:00.000Z","proximoFatal":null,"fatais":0}"#
        );
    }

    #[test]
    fn botao_so_com_topico_valido_e_sem_token() {
        assert_eq!(
            botao_ja_enviei("https://ntfy.example.com/", TOPICO).unwrap().to_string(),
            format!(
                r#"[{{"action":"http","label":"Já enviei","url":"https://ntfy.example.com/{TOPICO}","method":"POST","body":"ja-enviei","clear":true}}]"#
            )
        );
        assert!(botao_ja_enviei("https://n/", "curto").is_none());
        assert!(!topico_resposta_valido(&format!("a/b/../../x{}", "x".repeat(20))));
        assert!(!topico_resposta_valido(&"a".repeat(65)));
        assert!(topico_resposta_valido(&"a".repeat(16)));
    }

    #[test]
    fn so_conta_mensagem_com_o_corpo_combinado() {
        let corpo = [
            r#"{"event":"open","time":1000}"#,
            r#"{"event":"message","time":2000,"message":"ja-enviei"}"#,
            r#"{"event":"message","time":2100,"message":"outra coisa"}"#,
            "lixo que não é json",
            "null",
            "",
            r#"{"event":"message","time":"2150","message":"ja-enviei"}"#,
            r#"{"event":"message","time":2200,"message":" ja-enviei\n"}"#,
        ]
        .join("\n");
        assert_eq!(interpretar_respostas(&corpo), vec![2000.0, 2200.0]);
    }

    #[test]
    fn resposta_antiga_nao_pausa_escada_nova() {
        let inicio = mapa(json!({"A": "1970-01-01T00:25:00.000Z", "B": "1970-01-01T01:23:20.000Z"}));
        assert_eq!(chaves_pausadas(&[2000.0, 2200.0], &inicio), vec!["A"]);
        assert!(chaves_pausadas(&[], &inicio).is_empty());
    }

    #[test]
    fn no_maximo_duas_pausas_por_escada() {
        let (pausar, ignoradas) = separar_pausas(vec!["A".into(), "B".into()], &mapa(json!({"A": 2, "B": 1})));
        assert_eq!(pausar, vec!["B"]);
        assert_eq!(ignoradas, vec!["A"]);
    }

    #[test]
    fn ntfy_so_e_pulado_com_o_grupo_todo_pausado() {
        let ate = mapa(json!({"A": "2026-11-28T02:00:00.000Z"}));
        let antes = ms("2026-11-28T01:00:00Z");
        assert!(ntfy_pulado(&["A"], &ate, antes));
        assert!(!ntfy_pulado(&["A", "B"], &ate, antes));
        assert!(!ntfy_pulado(&["A"], &ate, ms("2026-11-28T02:00:00Z")));
        assert!(!ntfy_pulado(&[], &ate, antes));
    }

    /// Modo seco (18/12/2026): prazo fatal fictício 20/12 23:59; imprime a escada inteira, sem enviar nada.
    /// Rodar com `cargo test escada_ficticia -- --nocapture`.
    #[tokio::test]
    async fn escada_ficticia_em_modo_seco() {
        let t = tarefa("#fatal", "2026-12-20", None);
        let c = Caminhos { estado: String::new(), ligar: String::new(), simular: true };
        let mut estado = Estado::default();
        let chave = port::chave_estado(como_valor(&t)).unwrap();
        // 13:00 UTC = 10:00 em Brasília; passo de 10 min, como a tarefa agendada.
        let mut enviados: Vec<String> = Vec::new();
        for min in (0..=(13 * 60)).step_by(10) {
            let agora = Ms(ms("2026-12-20T19:50:00Z").0 + min * 60_000);
            let ultimo = estado.ultimo.get(&chave).and_then(|v| instante(Some(v))).map(|u| u as f64);
            let d = port::degrau_devido(como_valor(&t), json!({ "$date": agora.iso() }), enviados.clone(), ultimo).unwrap();
            let Some(degrau) = d.get("disparar").and_then(Value::as_str) else { continue };
            let marcar = textos(d.get("marcar"));
            let g = Grupo { degrau: degrau.to_string(), hora: "23:59".into(), itens: vec![(chave.clone(), marcar.clone())], titulos: vec!["Tarefa fictícia".into()] };
            print!("{} ", hora_local(agora));
            alertar(&g, &estado, &c, agora).await.unwrap();
            for m in marcar { if !enviados.contains(&m) { enviados.push(m); } }
            estado.ultimo.insert(chave.clone(), agora.iso().into());
            // Pausa registrada às 21h10 (botão "Já enviei"): vale até 23h10, mas não cobre a ultima.
            if hora_local(agora) == "21:10" { estado.pausado_ate.insert(chave.clone(), Ms(agora.0 + PAUSA_MS).iso().into()); }
        }
        assert!(enviados.contains(&"comecar".to_string()) && enviados.contains(&"confirmar".to_string()) && enviados.contains(&"ultima".to_string()));
    }

    #[test]
    fn pausa_nunca_cobre_o_degrau_ultima() {
        assert!(pausa_vale("comecar"));
        assert!(pausa_vale("confirmar"));
        assert!(!pausa_vale("ultima"));
    }

    #[test]
    fn confirmacao_diz_a_hora_de_brasilia() {
        let (titulo, mensagem) = texto_confirmacao(ms("2026-11-28T02:00:00Z"), 1);
        assert_eq!(titulo, "Escada de prazo pausada");
        assert_eq!(
            mensagem,
            "Alertas pausados até 23:00 (1 tarefa(s)). A tarefa continua aberta até você concluí-la no app; depois dessa hora os alertas voltam sozinhos. O último aviso antes do prazo não é pausado."
        );
    }

    #[test]
    fn estado_sai_como_o_json_stringify() {
        assert_eq!(
            Estado::default().para_json(),
            "{\n  \"degraus\": {},\n  \"ultimo\": {},\n  \"inicio\": {},\n  \"pausadoAte\": {},\n  \"pausas\": {}\n}"
        );
        let texto = "{\n  \"degraus\": {\n    \"z\": [\n      \"comecar\"\n    ],\n    \"a\": []\n  },\n  \"ultimo\": {},\n  \"inicio\": {},\n  \"pausadoAte\": {},\n  \"pausas\": {\n    \"z\": 1\n  },\n  \"respostaDesde\": 2200\n}";
        assert_eq!(Estado::de_json(texto).unwrap().para_json(), texto);
    }

    #[test]
    fn estado_antigo_e_convertido() {
        let plano = Estado::de_json(r#"{"k":["comecar"]}"#).unwrap();
        assert_eq!(plano.degraus, mapa(json!({"k": ["comecar"]})));
        let sem_inicio = Estado::de_json(r#"{"degraus":{},"ultimo":{"k":"2026-01-01T00:00:00.000Z"}}"#).unwrap();
        assert_eq!(sem_inicio.inicio, sem_inicio.ultimo);
        assert!(Estado::de_json("{quebrado").is_err());
    }
}
