//! JS bindings for `lib/`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

use napi_derive::napi;

pub mod js;
pub mod port;
pub mod wire;

#[allow(unused_imports)]
use serde_json::Value;
pub mod utf16;

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

#[allow(dead_code)]
fn run<T>(f: impl FnOnce() -> Result<T, String>) -> napi::Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!(
            "Rust panic: {}",
            panic_message(&*payload)
        ))),
    }
}

/// `bucketOf`.
#[napi(js_name = "bucketOf")]
pub fn bucket_of(task: String, today: String) -> napi::Result<String> {
    run(move || {
        let task = crate::js::from_json(&task)?;
        let out = port::bucket_of(task, today)?;
        Ok(out)
    })
}

/// `cargaMin`.
#[napi(js_name = "cargaMin")]
pub fn carga_min(tasks_do_dia: String) -> napi::Result<f64> {
    run(move || {
        let tasks_do_dia = crate::js::from_json(&tasks_do_dia)?;
        let out = port::carga_min(tasks_do_dia)?;
        Ok(out)
    })
}

/// `percentualCarga`.
#[napi(js_name = "percentualCarga")]
pub fn percentual_carga(carga: f64, capacidade: f64) -> napi::Result<f64> {
    run(move || {
        let out = port::percentual_carga(carga, capacidade)?;
        Ok(out)
    })
}

/// `corDaCarga`.
#[napi(js_name = "corDaCarga")]
pub fn cor_da_carga(percentual: f64) -> napi::Result<String> {
    run(move || {
        let out = port::cor_da_carga(percentual)?;
        Ok(out)
    })
}

/// `interpretarRespostaCheckinManha`.
#[napi(js_name = "interpretarRespostaCheckinManha")]
pub fn interpretar_resposta_checkin_manha(texto: String) -> napi::Result<Option<String>> {
    run(move || {
        let out = port::interpretar_resposta_checkin_manha(texto)?;
        Ok(out)
    })
}

/// `matizAureo`.
#[napi(js_name = "matizAureo")]
pub fn matiz_aureo(indice: f64, matiz_base: String) -> napi::Result<f64> {
    run(move || {
        let matiz_base = crate::js::from_json(&matiz_base)?;
        let out = port::matiz_aureo(indice, matiz_base)?;
        Ok(out)
    })
}

/// `rgbParaHex`.
#[napi(js_name = "rgbParaHex")]
pub fn rgb_para_hex(arg0: String) -> napi::Result<String> {
    run(move || {
        let arg0 = crate::js::from_json(&arg0)?;
        let out = port::rgb_para_hex(arg0)?;
        Ok(out)
    })
}

/// `hexParaRgb`.
#[napi(js_name = "hexParaRgb")]
pub fn hex_para_rgb(hex: String) -> napi::Result<String> {
    run(move || {
        let out = port::hex_para_rgb(hex)?;
        crate::js::to_json(&out)
    })
}

/// `luminancia`.
#[napi(js_name = "luminancia")]
pub fn luminancia(arg0: String) -> napi::Result<f64> {
    run(move || {
        let arg0 = crate::js::from_json(&arg0)?;
        let out = port::luminancia(arg0)?;
        Ok(out)
    })
}

/// `contraste`.
#[napi(js_name = "contraste")]
pub fn contraste(a: String, b: String) -> napi::Result<f64> {
    run(move || {
        let out = port::contraste(a, b)?;
        Ok(out)
    })
}

/// `melhorTexto`.
#[napi(js_name = "melhorTexto")]
pub fn melhor_texto(fundo_hex: String) -> napi::Result<String> {
    run(move || {
        let out = port::melhor_texto(fundo_hex)?;
        Ok(out)
    })
}

/// `menorSeparacaoDeMatiz`.
#[napi(js_name = "menorSeparacaoDeMatiz")]
pub fn menor_separacao_de_matiz(matizes: Vec<f64>) -> napi::Result<f64> {
    run(move || {
        let out = port::menor_separacao_de_matiz(matizes)?;
        Ok(out)
    })
}

/// `montarDigest`.
#[napi(js_name = "montarDigest")]
pub fn montar_digest(input: String) -> napi::Result<Option<String>> {
    run(move || {
        let input = crate::js::from_json(&input)?;
        let out = port::montar_digest(input)?;
        Ok(out)
    })
}

/// `gerarFeedIcs`.
#[napi(js_name = "gerarFeedIcs")]
pub fn gerar_feed_ics(tasks: String) -> napi::Result<String> {
    run(move || {
        let tasks = crate::js::from_json(&tasks)?;
        let out = port::gerar_feed_ics(tasks)?;
        Ok(out)
    })
}

/// `comparar`.
#[napi(js_name = "comparar")]
pub fn comparar(a: String, b: String) -> napi::Result<f64> {
    run(move || {
        let a = crate::js::from_json(&a)?;
        let b = crate::js::from_json(&b)?;
        let out = port::comparar(a, b)?;
        Ok(out)
    })
}

/// `ordenar`.
#[napi(js_name = "ordenar")]
pub fn ordenar(lista: String) -> napi::Result<String> {
    run(move || {
        let lista = crate::js::from_json(&lista)?;
        let out = port::ordenar(lista)?;
        crate::js::to_json(&out)
    })
}

/// `codificarCursor`.
#[napi(js_name = "codificarCursor")]
pub fn codificar_cursor(c: String) -> napi::Result<String> {
    run(move || {
        let c = crate::js::from_json(&c)?;
        let out = port::codificar_cursor(c)?;
        Ok(out)
    })
}

/// `decodificarCursor`.
#[napi(js_name = "decodificarCursor")]
pub fn decodificar_cursor(cursor: String) -> napi::Result<String> {
    run(move || {
        let out = port::decodificar_cursor(cursor)?;
        crate::js::to_json(&out)
    })
}

/// `limiteEfetivo`.
#[napi(js_name = "limiteEfetivo")]
pub fn limite_efetivo(limite: Option<f64>) -> napi::Result<f64> {
    run(move || {
        let out = port::limite_efetivo(limite)?;
        Ok(out)
    })
}

/// `ehFatal`.
#[napi(js_name = "ehFatal")]
pub fn eh_fatal(descricao: Option<String>) -> napi::Result<bool> {
    run(move || {
        let out = port::eh_fatal(descricao)?;
        Ok(out)
    })
}

/// `momentoPrazo`.
#[napi(js_name = "momentoPrazo")]
pub fn momento_prazo(t: String) -> napi::Result<String> {
    run(move || {
        let t = crate::js::from_json(&t)?;
        let out = port::momento_prazo(t)?;
        crate::js::to_json(&out)
    })
}

/// `chaveEstado`.
#[napi(js_name = "chaveEstado")]
pub fn chave_estado(t: String) -> napi::Result<String> {
    run(move || {
        let t = crate::js::from_json(&t)?;
        let out = port::chave_estado(t)?;
        Ok(out)
    })
}

/// `horariosDegraus`.
#[napi(js_name = "horariosDegraus")]
pub fn horarios_degraus(t: String) -> napi::Result<String> {
    run(move || {
        let t = crate::js::from_json(&t)?;
        let out = port::horarios_degraus(t)?;
        crate::js::to_json(&out)
    })
}

/// `degrauDevido`.
#[napi(js_name = "degrauDevido")]
pub fn degrau_devido(
    t: String,
    agora: String,
    enviados: Vec<String>,
    ultimo_envio: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        let t = crate::js::from_json(&t)?;
        let agora = crate::js::from_json(&agora)?;
        let out = port::degrau_devido(t, agora, enviados, ultimo_envio)?;
        crate::js::to_json(&out)
    })
}

/// `ligaNoDegrau`.
#[napi(js_name = "ligaNoDegrau")]
pub fn liga_no_degrau(d: String) -> napi::Result<bool> {
    run(move || {
        let out = port::liga_no_degrau(d)?;
        Ok(out)
    })
}

/// `textoAlerta`.
#[napi(js_name = "textoAlerta")]
pub fn texto_alerta(d: String, hora: String, qtd: f64) -> napi::Result<String> {
    run(move || {
        let out = port::texto_alerta(d, hora, qtd)?;
        crate::js::to_json(&out)
    })
}

/// `shouldDo`.
#[napi(js_name = "shouldDo")]
pub fn should_do(data: String, regra: String) -> napi::Result<String> {
    run(move || {
        let regra = crate::js::from_json(&regra)?;
        let out = port::should_do(data, regra)?;
        crate::js::to_json(&out)
    })
}

/// `proximasOcorrencias`.
#[napi(js_name = "proximasOcorrencias")]
pub fn proximas_ocorrencias(
    regra: String,
    a_partir_de: String,
    n: Option<f64>,
) -> napi::Result<Vec<String>> {
    run(move || {
        let regra = crate::js::from_json(&regra)?;
        let out = port::proximas_ocorrencias(regra, a_partir_de, n)?;
        Ok(out)
    })
}

/// `regraDeTask`.
#[napi(js_name = "regraDeTask")]
pub fn regra_de_task(task: String) -> napi::Result<String> {
    run(move || {
        let task = crate::js::from_json(&task)?;
        let out = port::regra_de_task(task)?;
        crate::js::to_json(&out)
    })
}

/// `limparLinha`.
#[napi(js_name = "limparLinha")]
pub fn limpar_linha(s: String) -> napi::Result<String> {
    run(move || {
        let out = port::limpar_linha(s)?;
        Ok(out)
    })
}

/// `limparTexto`.
#[napi(js_name = "limparTexto")]
pub fn limpar_texto(s: String) -> napi::Result<String> {
    run(move || {
        let out = port::limpar_texto(s)?;
        Ok(out)
    })
}

/// `validarSourcePath`.
#[napi(js_name = "validarSourcePath")]
pub fn validar_source_path(p: String) -> napi::Result<String> {
    run(move || {
        let out = port::validar_source_path(p)?;
        Ok(out)
    })
}

/// `todayCivilDate`.
#[napi(js_name = "todayCivilDate")]
pub fn today_civil_date(now: String) -> napi::Result<String> {
    run(move || {
        let now = crate::js::from_json(&now)?;
        let out = port::today_civil_date(now)?;
        Ok(out)
    })
}

/// `isOverdue`.
#[napi(js_name = "isOverdue")]
pub fn is_overdue(due_date: String, today: Option<String>) -> napi::Result<bool> {
    run(move || {
        let out = port::is_overdue(due_date, today)?;
        Ok(out)
    })
}

/// `isDueToday`.
#[napi(js_name = "isDueToday")]
pub fn is_due_today(due_date: String, today: Option<String>) -> napi::Result<bool> {
    run(move || {
        let out = port::is_due_today(due_date, today)?;
        Ok(out)
    })
}

/// `validarJanelaAgenda`.
#[napi(js_name = "validarJanelaAgenda")]
pub fn validar_janela_agenda(from: String, to: String) -> napi::Result<String> {
    run(move || {
        let from = crate::js::from_json(&from)?;
        let to = crate::js::from_json(&to)?;
        let out = port::validar_janela_agenda(from, to)?;
        crate::js::to_json(&out)
    })
}

/// `proximoDiaCivil`.
#[napi(js_name = "proximoDiaCivil")]
pub fn proximo_dia_civil(d: String) -> napi::Result<String> {
    run(move || {
        let out = port::proximo_dia_civil(d)?;
        Ok(out)
    })
}

/// `belongsInHoje`.
#[napi(js_name = "belongsInHoje")]
pub fn belongs_in_hoje(task: String, today: Option<String>) -> napi::Result<bool> {
    run(move || {
        let task = crate::js::from_json(&task)?;
        let out = port::belongs_in_hoje(task, today)?;
        Ok(out)
    })
}

/// `tarefasAlteradas`.
#[napi(js_name = "tarefasAlteradas")]
pub fn tarefas_alteradas(tarefas: String, estado: String) -> napi::Result<String> {
    run(move || {
        let tarefas = crate::js::from_json(&tarefas)?;
        let estado = crate::js::from_json(&estado)?;
        let out = port::tarefas_alteradas(tarefas, estado)?;
        crate::js::to_json(&out)
    })
}

/// `ultimaDaCadeia`.
#[napi(js_name = "ultimaDaCadeia")]
pub fn ultima_da_cadeia(tarefas: String) -> napi::Result<String> {
    run(move || {
        let tarefas = crate::js::from_json(&tarefas)?;
        let out = port::ultima_da_cadeia(tarefas)?;
        crate::js::to_json(&out)
    })
}

/// `montarMensagemCheckinNoiteEnvio`.
#[napi(js_name = "montarMensagemCheckinNoiteEnvio")]
pub fn montar_mensagem_checkin_noite_envio(pendencias: String) -> napi::Result<Option<String>> {
    run(move || {
        let pendencias = crate::js::from_json(&pendencias)?;
        let out = port::montar_mensagem_checkin_noite_envio(pendencias)?;
        Ok(out)
    })
}

/// `horaLocalHHMM`.
#[napi(js_name = "horaLocalHHMM")]
pub fn hora_local_hhmm(now: String) -> napi::Result<String> {
    run(move || {
        let now = crate::js::from_json(&now)?;
        let out = port::hora_local_hhmm(now)?;
        Ok(out)
    })
}

/// `resolverPastas`.
#[napi(js_name = "resolverPastas")]
pub fn resolver_pastas(base: String) -> napi::Result<String> {
    run(move || {
        let out = port::resolver_pastas(base)?;
        crate::js::to_json(&out)
    })
}

/// `logicalDateForJob`.
#[napi(js_name = "logicalDateForJob")]
pub fn logical_date_for_job(_job_name: String, now: String) -> napi::Result<String> {
    run(move || {
        let now = crate::js::from_json(&now)?;
        let out = port::logical_date_for_job(_job_name, now)?;
        Ok(out)
    })
}

/// `origemPermitida`.
#[napi(js_name = "origemPermitida")]
pub fn origem_permitida(headers: String, porta_esperada: String) -> napi::Result<bool> {
    run(move || {
        let headers = crate::js::from_json(&headers)?;
        let porta_esperada = crate::js::from_json(&porta_esperada)?;
        let out = port::origem_permitida(headers, porta_esperada)?;
        Ok(out)
    })
}

/// `origemAutorizadaNaRota`.
#[napi(js_name = "origemAutorizadaNaRota")]
pub fn origem_autorizada_na_rota(
    origin: Option<String>,
    referer: Option<String>,
) -> napi::Result<bool> {
    run(move || {
        let out = port::origem_autorizada_na_rota(origin, referer)?;
        Ok(out)
    })
}

/// `escaparAspaSimples`.
#[napi(js_name = "escaparAspaSimples")]
pub fn escapar_aspa_simples(valor: String) -> napi::Result<String> {
    run(move || {
        let out = port::escapar_aspa_simples(valor)?;
        Ok(out)
    })
}

/// `escaparParaArgumentoNativo`.
#[napi(js_name = "escaparParaArgumentoNativo")]
pub fn escapar_para_argumento_nativo(valor: String) -> napi::Result<String> {
    run(move || {
        let out = port::escapar_para_argumento_nativo(valor)?;
        Ok(out)
    })
}

/// `caminhoSidecarPid`.
#[napi(js_name = "caminhoSidecarPid")]
pub fn caminho_sidecar_pid(claude_session_id: String) -> napi::Result<String> {
    run(move || {
        let out = port::caminho_sidecar_pid(claude_session_id)?;
        Ok(out)
    })
}

/// `montarConteudoFocoPs1`.
#[napi(js_name = "montarConteudoFocoPs1")]
pub fn montar_conteudo_foco_ps1(params: String) -> napi::Result<String> {
    run(move || {
        let params = crate::js::from_json(&params)?;
        let out = port::montar_conteudo_foco_ps1(params)?;
        Ok(out)
    })
}

/// `focoTarefa`.
#[napi(js_name = "focoTarefa")]
pub fn foco_tarefa(titulo: String, descricao: Option<String>) -> napi::Result<String> {
    run(move || {
        let out = port::foco_tarefa(titulo, descricao)?;
        Ok(out)
    })
}

/// `parsearPidDoSidecar`.
#[napi(js_name = "parsearPidDoSidecar")]
pub fn parsear_pid_do_sidecar(conteudo: String) -> napi::Result<Option<f64>> {
    run(move || {
        let out = port::parsear_pid_do_sidecar(conteudo)?;
        Ok(out)
    })
}

/// `calcularBootAtArredondado`.
#[napi(js_name = "calcularBootAtArredondado")]
pub fn calcular_boot_at_arredondado(agora_ms: f64, uptime_segundos: f64) -> napi::Result<String> {
    run(move || {
        let out = port::calcular_boot_at_arredondado(agora_ms, uptime_segundos)?;
        crate::js::to_json(&out)
    })
}

/// `avaliarIdentidadeProcesso`.
#[napi(js_name = "avaliarIdentidadeProcesso")]
pub fn avaliar_identidade_processo(
    processo: String,
    spawned_at: String,
    tolerancia_ms: Option<f64>,
) -> napi::Result<String> {
    run(move || {
        let processo = crate::js::from_json(&processo)?;
        let spawned_at = crate::js::from_json(&spawned_at)?;
        let out = port::avaliar_identidade_processo(processo, spawned_at, tolerancia_ms)?;
        Ok(out)
    })
}

/// `isBlocked`.
#[napi(js_name = "isBlocked")]
pub fn is_blocked(task: String, all_tasks: String) -> napi::Result<bool> {
    run(move || {
        let task = crate::js::from_json(&task)?;
        let all_tasks = crate::js::from_json(&all_tasks)?;
        let out = port::is_blocked(task, all_tasks)?;
        Ok(out)
    })
}

/// `wouldCreateCycle`.
#[napi(js_name = "wouldCreateCycle")]
pub fn would_create_cycle(
    task_id: String,
    novo_valor_id: String,
    all_tasks: String,
    campo: String,
) -> napi::Result<bool> {
    run(move || {
        let all_tasks = crate::js::from_json(&all_tasks)?;
        let campo = crate::js::from_json(&campo)?;
        let out = port::would_create_cycle(task_id, novo_valor_id, all_tasks, campo)?;
        Ok(out)
    })
}

/// `bucketHoraUTC`.
#[napi(js_name = "bucketHoraUTC")]
pub fn bucket_hora_utc(timestamp_iso: String) -> napi::Result<Option<String>> {
    run(move || {
        let out = port::bucket_hora_utc(timestamp_iso)?;
        Ok(out)
    })
}

/// `sessionIdValido`.
#[napi(js_name = "sessionIdValido")]
pub fn session_id_valido(session_id: String) -> napi::Result<bool> {
    run(move || {
        let out = port::session_id_valido(session_id)?;
        Ok(out)
    })
}

/// `ehIpPrivadaOuReservadaV4`.
#[napi(js_name = "ehIpPrivadaOuReservadaV4")]
pub fn eh_ip_privada_ou_reservada_v4(ip: String) -> napi::Result<bool> {
    run(move || {
        let out = port::eh_ip_privada_ou_reservada_v4(ip)?;
        Ok(out)
    })
}

/// `ehIpPrivadaOuReservadaV6`.
#[napi(js_name = "ehIpPrivadaOuReservadaV6")]
pub fn eh_ip_privada_ou_reservada_v6(ip: String) -> napi::Result<bool> {
    run(move || {
        let out = port::eh_ip_privada_ou_reservada_v6(ip)?;
        Ok(out)
    })
}

/// `ehIpPrivadaOuReservada`.
#[napi(js_name = "ehIpPrivadaOuReservada")]
pub fn eh_ip_privada_ou_reservada(ip: String) -> napi::Result<bool> {
    run(move || {
        let out = port::eh_ip_privada_ou_reservada(ip)?;
        Ok(out)
    })
}

/// `resolveWorkspaceFromCwd`.
#[napi(js_name = "resolveWorkspaceFromCwd")]
pub fn resolve_workspace_from_cwd(cwd: String) -> napi::Result<Option<String>> {
    run(move || {
        let out = port::resolve_workspace_from_cwd(cwd)?;
        Ok(out)
    })
}

// ---- the binary wire ------------------------------------------------------------------------

type WireBuffers = (
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint32Array,
);

thread_local! {
    static WIRE: std::cell::RefCell<Option<WireBuffers>> = const { std::cell::RefCell::new(None) };
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Registers the argument, result and argument-length buffers `index.cjs` uses.
#[napi(js_name = "rustAnythingWireInit")]
pub fn rust_anything_wire_init(
    input: napi::bindgen_prelude::Uint8Array,
    output: napi::bindgen_prelude::Uint8Array,
    len: napi::bindgen_prelude::Uint32Array,
) {
    WIRE.with(|w| *w.borrow_mut() = Some((input, output, len)));
}

/// Copies a result that did not fit into the (now larger) result buffer.
#[napi(js_name = "rustAnythingWireFlush")]
pub fn rust_anything_wire_flush() -> f64 {
    let bytes = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        let Some((_, output, _)) = w.as_mut() else {
            return -1.0;
        };
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = bytes.len().min(out.len());
        out[..n].copy_from_slice(&bytes[..n]);
        n as f64
    })
}

/// Reads the argument bytes (`wLen[0]` of them), runs `f`, and writes its result; a negative
/// return is the size of a result that did not fit, kept for `rustAnythingWireFlush`.
fn wire_io(
    f: impl FnOnce(&mut wire::Reader, &mut wire::Writer) -> Result<(), String>,
) -> napi::Result<f64> {
    WIRE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some((input, output, len)) = guard.as_mut() else {
            return Err(napi::Error::from_reason(
                "rust-anything: the wire buffers are not registered",
            ));
        };
        let len = (len.first().copied().unwrap_or(0) as usize).min(input.len());
        let mut w = wire::Writer(SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut())));
        w.0.clear();
        let result = run(|| f(&mut wire::Reader::new(&input[..len]), &mut w));
        let keep = |w: wire::Writer| SCRATCH.with(|s| *s.borrow_mut() = w.0);
        match result {
            // A result of another shape than the TS type: JS runs the call through JSON.
            Err(e) if e.reason.starts_with(wire::MISMATCH) => {
                keep(w);
                return Ok(f64::NAN);
            }
            Err(e) => {
                keep(w);
                let mut m = wire::Writer::default();
                m.string16(&e.reason);
                // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
                let out = unsafe { output.as_mut() };
                if m.0.len() > out.len() {
                    return Err(e);
                }
                out[..m.0.len()].copy_from_slice(&m.0);
                return Ok(f64::INFINITY);
            }
            Ok(()) => {}
        }
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = w.0.len();
        if n > out.len() {
            PENDING.with(|p| *p.borrow_mut() = w.0);
            return Ok(-(n as f64));
        }
        out[..n].copy_from_slice(&w.0);
        keep(w);
        Ok(n as f64)
    })
}

static S_BUCKET_OF_0: wire::Schema = wire::Schema::Dyn;

/// `bucketOf` over the binary wire.
#[napi(js_name = "bucketOfWire")]
pub fn bucket_of_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let task: serde_json::Value = wire::read_value(r, &S_BUCKET_OF_0)?;
        let today: String = r.string16()?;
        let out = &port::bucket_of(task, today)?;
        w.string16(out);
        Ok(())
    })
}

static S_CARGA_MIN_0: wire::Schema = wire::Schema::List(&wire::Schema::Obj(&[
    ("estimateMin", wire::Schema::OptJs(&wire::Schema::Num)),
    ("plannedTime", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("status", wire::Schema::OptJs(&wire::Schema::Str16)),
]));

/// `cargaMin` over the binary wire.
#[napi(js_name = "cargaMinWire")]
pub fn carga_min_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let tasks_do_dia: Vec<serde_json::Value> =
            r.list(|r| wire::read_value(r, S_CARGA_MIN_0.inner()))?;
        let out = &port::carga_min(tasks_do_dia)?;
        w.f64(*out);
        Ok(())
    })
}

/// `percentualCarga` over the binary wire.
#[napi(js_name = "percentualCargaWire")]
pub fn percentual_carga_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let carga: f64 = r.f64()?;
        let capacidade: f64 = r.f64()?;
        let out = &port::percentual_carga(carga, capacidade)?;
        w.f64(*out);
        Ok(())
    })
}

/// `corDaCarga` over the binary wire.
#[napi(js_name = "corDaCargaWire")]
pub fn cor_da_carga_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let percentual: f64 = r.f64()?;
        let out = &port::cor_da_carga(percentual)?;
        w.string16(out);
        Ok(())
    })
}

/// `interpretarRespostaCheckinManha` over the binary wire.
#[napi(js_name = "interpretarRespostaCheckinManhaWire")]
pub fn interpretar_resposta_checkin_manha_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let texto: String = r.string16()?;
        let out = &port::interpretar_resposta_checkin_manha(texto)?;
        match out {
            Some(x0) => {
                w.tag(1);
                w.string16(x0);
            }
            None => w.tag(2),
        }
        Ok(())
    })
}

static S_MATIZ_AUREO_1: wire::Schema = wire::Schema::Dyn;

/// `matizAureo` over the binary wire.
#[napi(js_name = "matizAureoWire")]
pub fn matiz_aureo_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let indice: f64 = r.f64()?;
        let matiz_base: serde_json::Value = wire::read_value(r, &S_MATIZ_AUREO_1)?;
        let out = &port::matiz_aureo(indice, matiz_base)?;
        w.f64(*out);
        Ok(())
    })
}

static S_RGB_PARA_HEX_0: wire::Schema = wire::Schema::Dyn;

/// `rgbParaHex` over the binary wire.
#[napi(js_name = "rgbParaHexWire")]
pub fn rgb_para_hex_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let arg0: serde_json::Value = wire::read_value(r, &S_RGB_PARA_HEX_0)?;
        let out = &port::rgb_para_hex(arg0)?;
        w.string16(out);
        Ok(())
    })
}

static S_HEX_PARA_RGB_OUT: wire::Schema = wire::Schema::Dyn;

/// `hexParaRgb` over the binary wire.
#[napi(js_name = "hexParaRgbWire")]
pub fn hex_para_rgb_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let hex: String = r.string16()?;
        let out = &port::hex_para_rgb(hex)?;
        wire::write_value(w, out, &S_HEX_PARA_RGB_OUT)?;
        Ok(())
    })
}

static S_LUMINANCIA_0: wire::Schema = wire::Schema::Dyn;

/// `luminancia` over the binary wire.
#[napi(js_name = "luminanciaWire")]
pub fn luminancia_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let arg0: serde_json::Value = wire::read_value(r, &S_LUMINANCIA_0)?;
        let out = &port::luminancia(arg0)?;
        w.f64(*out);
        Ok(())
    })
}

/// `contraste` over the binary wire.
#[napi(js_name = "contrasteWire")]
pub fn contraste_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let a: String = r.string16()?;
        let b: String = r.string16()?;
        let out = &port::contraste(a, b)?;
        w.f64(*out);
        Ok(())
    })
}

/// `melhorTexto` over the binary wire.
#[napi(js_name = "melhorTextoWire")]
pub fn melhor_texto_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let fundo_hex: String = r.string16()?;
        let out = &port::melhor_texto(fundo_hex)?;
        w.string16(out);
        Ok(())
    })
}

/// `menorSeparacaoDeMatiz` over the binary wire.
#[napi(js_name = "menorSeparacaoDeMatizWire")]
pub fn menor_separacao_de_matiz_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let matizes: Vec<f64> = r.list(|r| r.f64())?;
        let out = &port::menor_separacao_de_matiz(matizes)?;
        w.f64(*out);
        Ok(())
    })
}

static S_MONTAR_DIGEST_0: wire::Schema = wire::Schema::Dyn;

/// `montarDigest` over the binary wire.
#[napi(js_name = "montarDigestWire")]
pub fn montar_digest_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let input: serde_json::Value = wire::read_value(r, &S_MONTAR_DIGEST_0)?;
        let out = &port::montar_digest(input)?;
        match out {
            Some(x0) => {
                w.tag(1);
                w.string16(x0);
            }
            None => w.tag(2),
        }
        Ok(())
    })
}

static S_GERAR_FEED_ICS_0: wire::Schema = wire::Schema::Dyn;

/// `gerarFeedIcs` over the binary wire.
#[napi(js_name = "gerarFeedIcsWire")]
pub fn gerar_feed_ics_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let tasks: serde_json::Value = wire::read_value(r, &S_GERAR_FEED_ICS_0)?;
        let out = &port::gerar_feed_ics(tasks)?;
        w.string16(out);
        Ok(())
    })
}

static S_COMPARAR_0: wire::Schema = wire::Schema::Dyn;
static S_COMPARAR_1: wire::Schema = wire::Schema::Dyn;

/// `comparar` over the binary wire.
#[napi(js_name = "compararWire")]
pub fn comparar_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let a: serde_json::Value = wire::read_value(r, &S_COMPARAR_0)?;
        let b: serde_json::Value = wire::read_value(r, &S_COMPARAR_1)?;
        let out = &port::comparar(a, b)?;
        w.f64(*out);
        Ok(())
    })
}

static S_ORDENAR_0: wire::Schema = wire::Schema::Dyn;
static S_ORDENAR_OUT: wire::Schema = wire::Schema::List(&wire::Schema::Obj(&[
    ("id", wire::Schema::Str16),
    ("status", wire::Schema::Str16),
    ("plannedFor", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("deadline", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("order", wire::Schema::Num),
    ("createdAt", wire::Schema::Dyn),
]));

/// `ordenar` over the binary wire.
#[napi(js_name = "ordenarWire")]
pub fn ordenar_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let lista: serde_json::Value = wire::read_value(r, &S_ORDENAR_0)?;
        let out = &port::ordenar(lista)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            wire::write_value(w, x0, S_ORDENAR_OUT.inner())?;
        }
        Ok(())
    })
}

static S_CODIFICAR_CURSOR_0: wire::Schema = wire::Schema::Dyn;

/// `codificarCursor` over the binary wire.
#[napi(js_name = "codificarCursorWire")]
pub fn codificar_cursor_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let c: serde_json::Value = wire::read_value(r, &S_CODIFICAR_CURSOR_0)?;
        let out = &port::codificar_cursor(c)?;
        w.string16(out);
        Ok(())
    })
}

/// `limiteEfetivo` over the binary wire.
#[napi(js_name = "limiteEfetivoWire")]
pub fn limite_efetivo_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let limite: Option<f64> = r.opt_js(|r| r.f64())?;
        let out = &port::limite_efetivo(limite)?;
        w.f64(*out);
        Ok(())
    })
}

/// `ehFatal` over the binary wire.
#[napi(js_name = "ehFatalWire")]
pub fn eh_fatal_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let descricao: Option<String> = r.opt_js(|r| r.string16())?;
        let out = &port::eh_fatal(descricao)?;
        w.bool(*out);
        Ok(())
    })
}

static S_CHAVE_ESTADO_0: wire::Schema = wire::Schema::Dyn;

/// `chaveEstado` over the binary wire.
#[napi(js_name = "chaveEstadoWire")]
pub fn chave_estado_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let t: serde_json::Value = wire::read_value(r, &S_CHAVE_ESTADO_0)?;
        let out = &port::chave_estado(t)?;
        w.string16(out);
        Ok(())
    })
}

static S_DEGRAU_DEVIDO_0: wire::Schema = wire::Schema::Dyn;
static S_DEGRAU_DEVIDO_1: wire::Schema = wire::Schema::Dyn;
static S_DEGRAU_DEVIDO_OUT: wire::Schema = wire::Schema::Obj(&[
    ("disparar", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("marcar", wire::Schema::List(&wire::Schema::Str16)),
]);

/// `degrauDevido` over the binary wire.
#[napi(js_name = "degrauDevidoWire")]
pub fn degrau_devido_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let t: serde_json::Value = wire::read_value(r, &S_DEGRAU_DEVIDO_0)?;
        let agora: serde_json::Value = wire::read_value(r, &S_DEGRAU_DEVIDO_1)?;
        let enviados: Vec<String> = r.list(|r| r.string16())?;
        let ultimo_envio: Option<f64> = r.opt_js(|r| r.f64())?;
        let out = &port::degrau_devido(t, agora, enviados, ultimo_envio)?;
        wire::write_value(w, out, &S_DEGRAU_DEVIDO_OUT)?;
        Ok(())
    })
}

/// `ligaNoDegrau` over the binary wire.
#[napi(js_name = "ligaNoDegrauWire")]
pub fn liga_no_degrau_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let d: String = r.string16()?;
        let out = &port::liga_no_degrau(d)?;
        w.bool(*out);
        Ok(())
    })
}

static S_TEXTO_ALERTA_OUT: wire::Schema = wire::Schema::Obj(&[
    ("titulo", wire::Schema::Str16),
    ("mensagem", wire::Schema::Str16),
    ("fala", wire::Schema::Str16),
]);

/// `textoAlerta` over the binary wire.
#[napi(js_name = "textoAlertaWire")]
pub fn texto_alerta_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let d: String = r.string16()?;
        let hora: String = r.string16()?;
        let qtd: f64 = r.f64()?;
        let out = &port::texto_alerta(d, hora, qtd)?;
        wire::write_value(w, out, &S_TEXTO_ALERTA_OUT)?;
        Ok(())
    })
}

static S_SHOULD_DO_1: wire::Schema = wire::Schema::Dyn;
static S_SHOULD_DO_OUT: wire::Schema = wire::Schema::Bool;

/// `shouldDo` over the binary wire.
#[napi(js_name = "shouldDoWire")]
pub fn should_do_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let data: String = r.string16()?;
        let regra: serde_json::Value = wire::read_value(r, &S_SHOULD_DO_1)?;
        let out = &port::should_do(data, regra)?;
        wire::write_value(w, out, &S_SHOULD_DO_OUT)?;
        Ok(())
    })
}

static S_PROXIMAS_OCORRENCIAS_0: wire::Schema = wire::Schema::Dyn;

/// `proximasOcorrencias` over the binary wire.
#[napi(js_name = "proximasOcorrenciasWire")]
pub fn proximas_ocorrencias_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let regra: serde_json::Value = wire::read_value(r, &S_PROXIMAS_OCORRENCIAS_0)?;
        let a_partir_de: String = r.string16()?;
        let n: Option<f64> = r.opt_js(|r| r.f64())?;
        let out = &port::proximas_ocorrencias(regra, a_partir_de, n)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            w.string16(x0);
        }
        Ok(())
    })
}

static S_REGRA_DE_TASK_0: wire::Schema = wire::Schema::Dyn;
static S_REGRA_DE_TASK_OUT: wire::Schema = wire::Schema::OptJs(&wire::Schema::Obj(&[
    ("frequency", wire::Schema::Str16),
    ("everyX", wire::Schema::Num),
    ("startDate", wire::Schema::Str16),
    (
        "repeatDays",
        wire::Schema::OptJs(&wire::Schema::List(&wire::Schema::Str16)),
    ),
]));

/// `regraDeTask` over the binary wire.
#[napi(js_name = "regraDeTaskWire")]
pub fn regra_de_task_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let task: serde_json::Value = wire::read_value(r, &S_REGRA_DE_TASK_0)?;
        let out = &port::regra_de_task(task)?;
        match out {
            Some(x0) => {
                w.tag(1);
                wire::write_value(w, x0, S_REGRA_DE_TASK_OUT.inner())?;
            }
            None => w.tag(2),
        }
        Ok(())
    })
}

/// `limparLinha` over the binary wire.
#[napi(js_name = "limparLinhaWire")]
pub fn limpar_linha_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let s: String = r.string16()?;
        let out = &port::limpar_linha(s)?;
        w.string16(out);
        Ok(())
    })
}

/// `limparTexto` over the binary wire.
#[napi(js_name = "limparTextoWire")]
pub fn limpar_texto_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let s: String = r.string16()?;
        let out = &port::limpar_texto(s)?;
        w.string16(out);
        Ok(())
    })
}

/// `validarSourcePath` over the binary wire.
#[napi(js_name = "validarSourcePathWire")]
pub fn validar_source_path_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let p: String = r.string16()?;
        let out = &port::validar_source_path(p)?;
        w.string16(out);
        Ok(())
    })
}

static S_TODAY_CIVIL_DATE_0: wire::Schema = wire::Schema::Dyn;

/// `todayCivilDate` over the binary wire.
#[napi(js_name = "todayCivilDateWire")]
pub fn today_civil_date_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let now: serde_json::Value = wire::read_value(r, &S_TODAY_CIVIL_DATE_0)?;
        let out = &port::today_civil_date(now)?;
        w.string16(out);
        Ok(())
    })
}

/// `isOverdue` over the binary wire.
#[napi(js_name = "isOverdueWire")]
pub fn is_overdue_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let due_date: String = r.string16()?;
        let today: Option<String> = r.opt_js(|r| r.string16())?;
        let out = &port::is_overdue(due_date, today)?;
        w.bool(*out);
        Ok(())
    })
}

/// `isDueToday` over the binary wire.
#[napi(js_name = "isDueTodayWire")]
pub fn is_due_today_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let due_date: String = r.string16()?;
        let today: Option<String> = r.opt_js(|r| r.string16())?;
        let out = &port::is_due_today(due_date, today)?;
        w.bool(*out);
        Ok(())
    })
}

static S_VALIDAR_JANELA_AGENDA_0: wire::Schema = wire::Schema::Dyn;
static S_VALIDAR_JANELA_AGENDA_1: wire::Schema = wire::Schema::Dyn;
static S_VALIDAR_JANELA_AGENDA_OUT: wire::Schema =
    wire::Schema::Obj(&[("from", wire::Schema::Str16), ("to", wire::Schema::Str16)]);

/// `validarJanelaAgenda` over the binary wire.
#[napi(js_name = "validarJanelaAgendaWire")]
pub fn validar_janela_agenda_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let from: serde_json::Value = wire::read_value(r, &S_VALIDAR_JANELA_AGENDA_0)?;
        let to: serde_json::Value = wire::read_value(r, &S_VALIDAR_JANELA_AGENDA_1)?;
        let out = &port::validar_janela_agenda(from, to)?;
        wire::write_value(w, out, &S_VALIDAR_JANELA_AGENDA_OUT)?;
        Ok(())
    })
}

/// `proximoDiaCivil` over the binary wire.
#[napi(js_name = "proximoDiaCivilWire")]
pub fn proximo_dia_civil_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let d: String = r.string16()?;
        let out = &port::proximo_dia_civil(d)?;
        w.string16(out);
        Ok(())
    })
}

static S_BELONGS_IN_HOJE_0: wire::Schema = wire::Schema::Dyn;

/// `belongsInHoje` over the binary wire.
#[napi(js_name = "belongsInHojeWire")]
pub fn belongs_in_hoje_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let task: serde_json::Value = wire::read_value(r, &S_BELONGS_IN_HOJE_0)?;
        let today: Option<String> = r.opt_js(|r| r.string16())?;
        let out = &port::belongs_in_hoje(task, today)?;
        w.bool(*out);
        Ok(())
    })
}

static S_TAREFAS_ALTERADAS_0: wire::Schema = wire::Schema::List(&wire::Schema::Obj(&[
    ("title", wire::Schema::Str16),
    ("workspace", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("deadline", wire::Schema::Dyn),
    ("deadlineTime", wire::Schema::OptJs(&wire::Schema::Str16)),
]));
static S_TAREFAS_ALTERADAS_1: wire::Schema = wire::Schema::Dyn;
static S_TAREFAS_ALTERADAS_OUT: wire::Schema = wire::Schema::List(&wire::Schema::Obj(&[
    ("title", wire::Schema::Str16),
    ("workspace", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("deadline", wire::Schema::Dyn),
    ("deadlineTime", wire::Schema::OptJs(&wire::Schema::Str16)),
]));

/// `tarefasAlteradas` over the binary wire.
#[napi(js_name = "tarefasAlteradasWire")]
pub fn tarefas_alteradas_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let tarefas: Vec<serde_json::Value> =
            r.list(|r| wire::read_value(r, S_TAREFAS_ALTERADAS_0.inner()))?;
        let estado: serde_json::Value = wire::read_value(r, &S_TAREFAS_ALTERADAS_1)?;
        let out = &port::tarefas_alteradas(tarefas, estado)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            wire::write_value(w, x0, S_TAREFAS_ALTERADAS_OUT.inner())?;
        }
        Ok(())
    })
}

static S_ULTIMA_DA_CADEIA_0: wire::Schema = wire::Schema::List(&wire::Schema::Obj(&[
    ("id", wire::Schema::Str16),
    ("title", wire::Schema::Str16),
    ("workspace", wire::Schema::Str16),
    ("status", wire::Schema::Str16),
    ("createdAt", wire::Schema::Dyn),
    ("completedAt", wire::Schema::Dyn),
    ("parentId", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("dependsOnId", wire::Schema::OptJs(&wire::Schema::Str16)),
]));
static S_ULTIMA_DA_CADEIA_OUT: wire::Schema = wire::Schema::OptJs(&wire::Schema::Obj(&[
    ("id", wire::Schema::Str16),
    ("title", wire::Schema::Str16),
    ("workspace", wire::Schema::Str16),
    ("status", wire::Schema::Str16),
    ("createdAt", wire::Schema::Dyn),
    ("completedAt", wire::Schema::Dyn),
    ("parentId", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("dependsOnId", wire::Schema::OptJs(&wire::Schema::Str16)),
]));

/// `ultimaDaCadeia` over the binary wire.
#[napi(js_name = "ultimaDaCadeiaWire")]
pub fn ultima_da_cadeia_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let tarefas: Vec<serde_json::Value> =
            r.list(|r| wire::read_value(r, S_ULTIMA_DA_CADEIA_0.inner()))?;
        let out = &port::ultima_da_cadeia(tarefas)?;
        match out {
            Some(x0) => {
                w.tag(1);
                wire::write_value(w, x0, S_ULTIMA_DA_CADEIA_OUT.inner())?;
            }
            None => w.tag(2),
        }
        Ok(())
    })
}

static S_MONTAR_MENSAGEM_CHECKIN_NOITE_ENVIO_0: wire::Schema = wire::Schema::Dyn;

/// `montarMensagemCheckinNoiteEnvio` over the binary wire.
#[napi(js_name = "montarMensagemCheckinNoiteEnvioWire")]
pub fn montar_mensagem_checkin_noite_envio_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let pendencias: serde_json::Value =
            wire::read_value(r, &S_MONTAR_MENSAGEM_CHECKIN_NOITE_ENVIO_0)?;
        let out = &port::montar_mensagem_checkin_noite_envio(pendencias)?;
        match out {
            Some(x0) => {
                w.tag(1);
                w.string16(x0);
            }
            None => w.tag(2),
        }
        Ok(())
    })
}

static S_HORA_LOCAL_HHMM_0: wire::Schema = wire::Schema::Dyn;

/// `horaLocalHHMM` over the binary wire.
#[napi(js_name = "horaLocalHHMMWire")]
pub fn hora_local_hhmm_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let now: serde_json::Value = wire::read_value(r, &S_HORA_LOCAL_HHMM_0)?;
        let out = &port::hora_local_hhmm(now)?;
        w.string16(out);
        Ok(())
    })
}

static S_RESOLVER_PASTAS_OUT: wire::Schema = wire::Schema::Obj(&[
    ("entrada", wire::Schema::Str16),
    ("pendentes", wire::Schema::Str16),
    ("processadosAudio", wire::Schema::Str16),
    ("processadosTexto", wire::Schema::Str16),
    ("falhou", wire::Schema::Str16),
]);

/// `resolverPastas` over the binary wire.
#[napi(js_name = "resolverPastasWire")]
pub fn resolver_pastas_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let base: String = r.string16()?;
        let out = &port::resolver_pastas(base)?;
        wire::write_value(w, out, &S_RESOLVER_PASTAS_OUT)?;
        Ok(())
    })
}

static S_LOGICAL_DATE_FOR_JOB_1: wire::Schema = wire::Schema::Dyn;

/// `logicalDateForJob` over the binary wire.
#[napi(js_name = "logicalDateForJobWire")]
pub fn logical_date_for_job_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let _job_name: String = r.string16()?;
        let now: serde_json::Value = wire::read_value(r, &S_LOGICAL_DATE_FOR_JOB_1)?;
        let out = &port::logical_date_for_job(_job_name, now)?;
        w.string16(out);
        Ok(())
    })
}

static S_ORIGEM_PERMITIDA_0: wire::Schema = wire::Schema::Dyn;
static S_ORIGEM_PERMITIDA_1: wire::Schema = wire::Schema::Dyn;

/// `origemPermitida` over the binary wire.
#[napi(js_name = "origemPermitidaWire")]
pub fn origem_permitida_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let headers: serde_json::Value = wire::read_value(r, &S_ORIGEM_PERMITIDA_0)?;
        let porta_esperada: serde_json::Value = wire::read_value(r, &S_ORIGEM_PERMITIDA_1)?;
        let out = &port::origem_permitida(headers, porta_esperada)?;
        w.bool(*out);
        Ok(())
    })
}

/// `origemAutorizadaNaRota` over the binary wire.
#[napi(js_name = "origemAutorizadaNaRotaWire")]
pub fn origem_autorizada_na_rota_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let origin: Option<String> = r.opt_js(|r| r.string16())?;
        let referer: Option<String> = r.opt_js(|r| r.string16())?;
        let out = &port::origem_autorizada_na_rota(origin, referer)?;
        w.bool(*out);
        Ok(())
    })
}

/// `escaparAspaSimples` over the binary wire.
#[napi(js_name = "escaparAspaSimplesWire")]
pub fn escapar_aspa_simples_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let valor: String = r.string16()?;
        let out = &port::escapar_aspa_simples(valor)?;
        w.string16(out);
        Ok(())
    })
}

/// `escaparParaArgumentoNativo` over the binary wire.
#[napi(js_name = "escaparParaArgumentoNativoWire")]
pub fn escapar_para_argumento_nativo_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let valor: String = r.string16()?;
        let out = &port::escapar_para_argumento_nativo(valor)?;
        w.string16(out);
        Ok(())
    })
}

/// `caminhoSidecarPid` over the binary wire.
#[napi(js_name = "caminhoSidecarPidWire")]
pub fn caminho_sidecar_pid_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let claude_session_id: String = r.string16()?;
        let out = &port::caminho_sidecar_pid(claude_session_id)?;
        w.string16(out);
        Ok(())
    })
}

static S_MONTAR_CONTEUDO_FOCO_PS1_0: wire::Schema = wire::Schema::Dyn;

/// `montarConteudoFocoPs1` over the binary wire.
#[napi(js_name = "montarConteudoFocoPs1Wire")]
pub fn montar_conteudo_foco_ps1_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let params: serde_json::Value = wire::read_value(r, &S_MONTAR_CONTEUDO_FOCO_PS1_0)?;
        let out = &port::montar_conteudo_foco_ps1(params)?;
        w.string16(out);
        Ok(())
    })
}

/// `focoTarefa` over the binary wire.
#[napi(js_name = "focoTarefaWire")]
pub fn foco_tarefa_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let titulo: String = r.string16()?;
        let descricao: Option<String> = r.opt_js(|r| r.string16())?;
        let out = &port::foco_tarefa(titulo, descricao)?;
        w.string16(out);
        Ok(())
    })
}

/// `parsearPidDoSidecar` over the binary wire.
#[napi(js_name = "parsearPidDoSidecarWire")]
pub fn parsear_pid_do_sidecar_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let conteudo: String = r.string16()?;
        let out = &port::parsear_pid_do_sidecar(conteudo)?;
        match out {
            Some(x0) => {
                w.tag(1);
                w.f64(*x0);
            }
            None => w.tag(2),
        }
        Ok(())
    })
}

static S_AVALIAR_IDENTIDADE_PROCESSO_1: wire::Schema = wire::Schema::Dyn;

/// `avaliarIdentidadeProcesso` over the binary wire.
#[napi(js_name = "avaliarIdentidadeProcessoWire")]
pub fn avaliar_identidade_processo_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let processo: Option<serde_json::Value> = wire::read_dyn_opt(r)?;
        let spawned_at: serde_json::Value = wire::read_value(r, &S_AVALIAR_IDENTIDADE_PROCESSO_1)?;
        let tolerancia_ms: Option<f64> = r.opt_js(|r| r.f64())?;
        let out = &port::avaliar_identidade_processo(processo, spawned_at, tolerancia_ms)?;
        w.string16(out);
        Ok(())
    })
}

static S_IS_BLOCKED_0: wire::Schema = wire::Schema::Dyn;
static S_IS_BLOCKED_1: wire::Schema = wire::Schema::Dyn;

/// `isBlocked` over the binary wire.
#[napi(js_name = "isBlockedWire")]
pub fn is_blocked_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let task: serde_json::Value = wire::read_value(r, &S_IS_BLOCKED_0)?;
        let all_tasks: serde_json::Value = wire::read_value(r, &S_IS_BLOCKED_1)?;
        let out = &port::is_blocked(task, all_tasks)?;
        w.bool(*out);
        Ok(())
    })
}

static S_WOULD_CREATE_CYCLE_2: wire::Schema = wire::Schema::Dyn;
static S_WOULD_CREATE_CYCLE_3: wire::Schema = wire::Schema::Dyn;

/// `wouldCreateCycle` over the binary wire.
#[napi(js_name = "wouldCreateCycleWire")]
pub fn would_create_cycle_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let task_id: String = r.string16()?;
        let novo_valor_id: String = r.string16()?;
        let all_tasks: serde_json::Value = wire::read_value(r, &S_WOULD_CREATE_CYCLE_2)?;
        let campo: serde_json::Value = wire::read_value(r, &S_WOULD_CREATE_CYCLE_3)?;
        let out = &port::would_create_cycle(task_id, novo_valor_id, all_tasks, campo)?;
        w.bool(*out);
        Ok(())
    })
}

/// `bucketHoraUTC` over the binary wire.
#[napi(js_name = "bucketHoraUTCWire")]
pub fn bucket_hora_utc_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let timestamp_iso: String = r.string16()?;
        let out = &port::bucket_hora_utc(timestamp_iso)?;
        match out {
            Some(x0) => {
                w.tag(1);
                w.string16(x0);
            }
            None => w.tag(2),
        }
        Ok(())
    })
}

/// `sessionIdValido` over the binary wire.
#[napi(js_name = "sessionIdValidoWire")]
pub fn session_id_valido_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let session_id: String = r.string16()?;
        let out = &port::session_id_valido(session_id)?;
        w.bool(*out);
        Ok(())
    })
}

/// `ehIpPrivadaOuReservadaV4` over the binary wire.
#[napi(js_name = "ehIpPrivadaOuReservadaV4Wire")]
pub fn eh_ip_privada_ou_reservada_v4_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let ip: String = r.string16()?;
        let out = &port::eh_ip_privada_ou_reservada_v4(ip)?;
        w.bool(*out);
        Ok(())
    })
}

/// `ehIpPrivadaOuReservadaV6` over the binary wire.
#[napi(js_name = "ehIpPrivadaOuReservadaV6Wire")]
pub fn eh_ip_privada_ou_reservada_v6_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let ip: String = r.string16()?;
        let out = &port::eh_ip_privada_ou_reservada_v6(ip)?;
        w.bool(*out);
        Ok(())
    })
}

/// `ehIpPrivadaOuReservada` over the binary wire.
#[napi(js_name = "ehIpPrivadaOuReservadaWire")]
pub fn eh_ip_privada_ou_reservada_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let ip: String = r.string16()?;
        let out = &port::eh_ip_privada_ou_reservada(ip)?;
        w.bool(*out);
        Ok(())
    })
}

/// `resolveWorkspaceFromCwd` over the binary wire.
#[napi(js_name = "resolveWorkspaceFromCwdWire")]
pub fn resolve_workspace_from_cwd_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let cwd: String = r.string16()?;
        let out = &port::resolve_workspace_from_cwd(cwd)?;
        match out {
            Some(x0) => {
                w.tag(1);
                w.string16(x0);
            }
            None => w.tag(2),
        }
        Ok(())
    })
}
