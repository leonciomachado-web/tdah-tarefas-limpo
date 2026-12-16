//! The Rust port of `lib/`: thin entry points over the modules below.

#![forbid(unsafe_code)]

mod datas;
mod dynv;
pub use dynv::date_value;
mod lote2;
pub mod pagina;
mod pinned;
mod prazo;
mod texto;

use serde_json::Value;

/// A JS `Date` result: the JSON transport revives `{"$date": ...}`. A map type keeps the binary
/// wire out of the way, which cannot carry dates.
pub type JsDate = Value;

fn js_date(ms: f64) -> JsDate {
    dynv::date_value(ms)
}

/// Port of `bucketOf` (`lib/bucket.ts:21`).
pub fn bucket_of(task: Value, today: String) -> Result<String, String> {
    prazo::bucket_of(&task, &today).map(String::from)
}

/// Port of `capacidadeMin` (`lib/capacity.ts:20`).
pub fn capacidade_min(settings: Value, tasks_do_dia: Vec<Value>) -> Result<f64, String> {
    texto::capacidade_min(&settings, &tasks_do_dia)
}

/// Port of `cargaMin` (`lib/capacity.ts:31`).
pub fn carga_min(tasks_do_dia: Vec<Value>) -> Result<f64, String> {
    texto::carga_min(&tasks_do_dia)
}

/// Port of `percentualCarga` (`lib/capacity.ts:37`).
pub fn percentual_carga(carga: f64, capacidade: f64) -> Result<f64, String> {
    Ok(texto::percentual_carga(carga, capacidade))
}

/// Port of `corDaCarga` (`lib/capacity.ts:42`).
pub fn cor_da_carga(percentual: f64) -> Result<String, String> {
    Ok(texto::cor_da_carga(percentual).into())
}

/// Port of `interpretarRespostaCheckinManha` (`lib/checkinManha.ts:6`).
pub fn interpretar_resposta_checkin_manha(texto: String) -> Result<Option<String>, String> {
    Ok(texto::interpretar_resposta_checkin_manha(&texto))
}

/// Port of `matizAureo` (`lib/coresAureas.ts:16`).
pub fn matiz_aureo(indice: f64, matiz_base: Value) -> Result<f64, String> {
    let base = match dynv::kind(&matiz_base) {
        dynv::J::Undef => None,
        _ => Some(dynv::to_num(&matiz_base)),
    };
    Ok(texto::matiz_aureo(indice, base))
}

/// Port of `rgbParaHex` (`lib/coresAureas.ts:28`).
pub fn rgb_para_hex(arg0: Value) -> Result<String, String> {
    texto::rgb_para_hex(&arg0)
}

/// Port of `hexParaRgb` (`lib/coresAureas.ts:32`).
pub fn hex_para_rgb(hex: String) -> Result<Value, String> {
    Ok(texto::hex_para_rgb(&hex))
}

/// Port of `luminancia` (`lib/coresAureas.ts:38`).
pub fn luminancia(arg0: Value) -> Result<f64, String> {
    texto::luminancia(&arg0)
}

/// Port of `contraste` (`lib/coresAureas.ts:46`).
pub fn contraste(a: String, b: String) -> Result<f64, String> {
    Ok(texto::contraste(&a, &b))
}

/// Port of `melhorTexto` (`lib/coresAureas.ts:56`).
pub fn melhor_texto(fundo_hex: String) -> Result<String, String> {
    Ok(texto::melhor_texto(&fundo_hex).into())
}

/// Port of `menorSeparacaoDeMatiz` (`lib/coresAureas.ts:75`).
pub fn menor_separacao_de_matiz(matizes: Vec<f64>) -> Result<f64, String> {
    Ok(texto::menor_separacao_de_matiz(&matizes))
}

/// Port of `montarDigest` (`lib/digest.ts:14`).
pub fn montar_digest(input: Value) -> Result<Option<String>, String> {
    texto::montar_digest(&input)
}

/// Port of `gerarFeedIcs` (`lib/icsFeed.ts:27`).
pub fn gerar_feed_ics(tasks: Value) -> Result<String, String> {
    texto::gerar_feed_ics(&tasks)
}

/// Port of `comparar` (`lib/paginacaoTarefas.ts:22`).
pub fn comparar(a: Value, b: Value) -> Result<f64, String> {
    pagina::comparar(&a, &b)
}

/// Port of `ordenar` (`lib/paginacaoTarefas.ts:35`).
pub fn ordenar(lista: Value) -> Result<Vec<Value>, String> {
    pagina::ordenar(&lista)
}

/// Port of `codificarCursor` (`lib/paginacaoTarefas.ts:46`).
pub fn codificar_cursor(c: Value) -> Result<String, String> {
    pagina::codificar_cursor(&c)
}

/// Port of `decodificarCursor` (`lib/paginacaoTarefas.ts:51`).
pub fn decodificar_cursor(cursor: String) -> Result<Value, String> {
    pagina::decodificar_cursor(&cursor)
}

/// Port of `limiteEfetivo` (`lib/paginacaoTarefas.ts:82`).
pub fn limite_efetivo(limite: Option<f64>) -> Result<f64, String> {
    Ok(pagina::limite_efetivo(limite))
}

/// Port of `ehFatal` (`lib/prazoFatal.ts:17`).
pub fn eh_fatal(descricao: Option<String>) -> Result<bool, String> {
    Ok(prazo::eh_fatal(descricao.as_deref()))
}

/// Port of `momentoPrazo` (`lib/prazoFatal.ts:25`).
pub fn momento_prazo(t: Value) -> Result<JsDate, String> {
    prazo::momento_prazo(&t).map(js_date)
}

/// Port of `chaveEstado` (`lib/prazoFatal.ts:29`).
pub fn chave_estado(t: Value) -> Result<String, String> {
    prazo::chave_estado(&t)
}

/// Port of `horariosDegraus` (`lib/prazoFatal.ts:36`).
pub fn horarios_degraus(t: Value) -> Result<Value, String> {
    let nomes = ["comecar", "confirmar", "ultima"];
    let datas = prazo::horarios_degraus(&t)?;
    Ok(nomes
        .iter()
        .zip(datas)
        .map(|(n, d)| (n.to_string(), js_date(d)))
        .collect())
}

/// Port of `degrauDevido` (`lib/prazoFatal.ts:52`).
pub fn degrau_devido(
    t: Value,
    agora: Value,
    enviados: Vec<String>,
    ultimo_envio: Option<f64>,
) -> Result<Value, String> {
    prazo::degrau_devido(&t, &agora, &enviados, ultimo_envio)
}

/// Port of `ligaNoDegrau` (`lib/prazoFatal.ts:73`).
pub fn liga_no_degrau(d: String) -> Result<bool, String> {
    Ok(prazo::liga_no_degrau(&d))
}

/// Port of `textoAlerta` (`lib/prazoFatal.ts:78`).
pub fn texto_alerta(d: String, hora: String, qtd: f64) -> Result<Value, String> {
    Ok(prazo::texto_alerta(&d, &hora, qtd))
}

/// Port of `shouldDo` (`lib/recurrence.ts:45`).
pub fn should_do(data: String, regra: Value) -> Result<Value, String> {
    prazo::should_do(&data, &regra)
}

/// Port of `proximasOcorrencias` (`lib/recurrence.ts:86`).
pub fn proximas_ocorrencias(
    regra: Value,
    a_partir_de: String,
    n: Option<f64>,
) -> Result<Vec<String>, String> {
    prazo::proximas_ocorrencias(&regra, &a_partir_de, n)
}

/// Port of `regraDeTask` (`lib/recurrence.ts:98`).
pub fn regra_de_task(task: Value) -> Result<Option<Value>, String> {
    prazo::regra_de_task(&task)
}

/// Port of `limparLinha` (`lib/sanitizar.ts:12`).
pub fn limpar_linha(s: String) -> Result<String, String> {
    Ok(texto::limpar_linha(&s))
}

/// Port of `limparTexto` (`lib/sanitizar.ts:17`).
pub fn limpar_texto(s: String) -> Result<String, String> {
    Ok(texto::limpar_texto(&s))
}

/// Port of `validarSourcePath` (`lib/sanitizar.ts:30`).
pub fn validar_source_path(p: String) -> Result<String, String> {
    texto::validar_source_path(&p)
}

/// Port of `todayCivilDate` (`lib/today.ts:3`).
pub fn today_civil_date(now: Value) -> Result<String, String> {
    prazo::today_civil_date(&now)
}

/// Port of `isOverdue` (`lib/today.ts:13`).
pub fn is_overdue(due_date: String, today: Option<String>) -> Result<bool, String> {
    prazo::is_overdue(&due_date, today)
}

/// Port of `isDueToday` (`lib/today.ts:17`).
pub fn is_due_today(due_date: String, today: Option<String>) -> Result<bool, String> {
    prazo::is_due_today(&due_date, today)
}

/// Port of `validarJanelaAgenda` (`lib/today.ts:36`).
pub fn validar_janela_agenda(from: Value, to: Value) -> Result<Value, String> {
    prazo::validar_janela_agenda(&from, &to)
}

/// Port of `proximoDiaCivil` (`lib/today.ts:46`).
pub fn proximo_dia_civil(d: String) -> Result<String, String> {
    Ok(prazo::proximo_dia_civil(&d))
}

/// Port of `belongsInHoje` (`lib/today.ts:55`).
pub fn belongs_in_hoje(task: Value, today: Option<String>) -> Result<bool, String> {
    prazo::belongs_in_hoje(&task, today)
}

// ---- F1 lote 2 (30/11/2026) ----

/// Port of `tarefasAlteradas` (`lib/assinaturaCalendario.ts:54`).
pub fn tarefas_alteradas(tarefas: Vec<Value>, estado: Value) -> Result<Vec<Value>, String> {
    lote2::tarefas_alteradas(&tarefas, &estado)
}

/// Port of `ultimaDaCadeia` (`lib/casos.ts:166`).
pub fn ultima_da_cadeia(tarefas: Vec<Value>) -> Result<Option<Value>, String> {
    lote2::ultima_da_cadeia(&tarefas)
}

/// Port of `montarMensagemCheckinNoiteEnvio` (`lib/checkinNoite.ts:18`).
pub fn montar_mensagem_checkin_noite_envio(pendencias: Value) -> Result<Option<String>, String> {
    lote2::montar_mensagem_checkin_noite_envio(&pendencias)
}

/// Port of `horaLocalHHMM` (`lib/checkinNoite.ts:25`).
pub fn hora_local_hhmm(now: Value) -> Result<String, String> {
    lote2::hora_local_hhmm(&now)
}

/// Port of `resolverPastas` (`lib/despejoVoz.ts:14`).
pub fn resolver_pastas(base: String) -> Result<Value, String> {
    Ok(lote2::resolver_pastas(&base))
}

/// Port of `logicalDateForJob` (`lib/jobrun.ts:35`).
pub fn logical_date_for_job(_job_name: String, now: Value) -> Result<String, String> {
    prazo::today_civil_date(&now)
}

/// Port of `origemPermitida` (`lib/originGuard.ts:64`).
pub fn origem_permitida(headers: Value, porta_esperada: Value) -> Result<bool, String> {
    lote2::origem_permitida(&headers, &porta_esperada)
}

/// Port of `origemAutorizadaNaRota` (`lib/originGuard.ts:99`).
pub fn origem_autorizada_na_rota(
    origin: Option<String>,
    referer: Option<String>,
) -> Result<bool, String> {
    Ok(lote2::origem_autorizada_na_rota(origin, referer))
}

/// Port of `escaparAspaSimples` (`lib/ps1Sessao.ts:22`).
pub fn escapar_aspa_simples(valor: String) -> Result<String, String> {
    Ok(lote2::escapar_aspa_simples(&valor))
}

/// Port of `escaparParaArgumentoNativo` (`lib/ps1Sessao.ts:57`).
pub fn escapar_para_argumento_nativo(valor: String) -> Result<String, String> {
    Ok(lote2::escapar_para_argumento_nativo(&valor))
}

/// Port of `caminhoSidecarPid` (`lib/ps1Sessao.ts:84`).
pub fn caminho_sidecar_pid(claude_session_id: String) -> Result<String, String> {
    Ok(lote2::caminho_sidecar_pid(&claude_session_id))
}

/// Port of `montarConteudoFocoPs1` (`lib/ps1Sessao.ts:272`).
pub fn montar_conteudo_foco_ps1(params: Value) -> Result<String, String> {
    lote2::montar_conteudo_foco_ps1(&params)
}

/// Port of `focoTarefa` (`lib/ps1Sessao.ts:346`).
pub fn foco_tarefa(titulo: String, descricao: Option<String>) -> Result<String, String> {
    Ok(lote2::foco_tarefa(&titulo, descricao.as_deref()))
}

/// Port of `parsearPidDoSidecar` (`lib/sessaoClaude.ts:96`).
pub fn parsear_pid_do_sidecar(conteudo: String) -> Result<Option<f64>, String> {
    Ok(lote2::parsear_pid_do_sidecar(&conteudo))
}

/// Port of `calcularBootAtArredondado` (`lib/sessaoClaude.ts:115`).
pub fn calcular_boot_at_arredondado(agora_ms: f64, uptime_segundos: f64) -> Result<Value, String> {
    Ok(lote2::calcular_boot_at_arredondado(
        agora_ms,
        uptime_segundos,
    ))
}

/// Port of `avaliarIdentidadeProcesso` (`lib/sessoes.ts:335`).
pub fn avaliar_identidade_processo(
    processo: Option<Value>,
    spawned_at: Value,
    tolerancia_ms: Option<f64>,
) -> Result<String, String> {
    lote2::avaliar_identidade_processo(processo.as_ref(), &spawned_at, tolerancia_ms)
}

/// Port of `isBlocked` (`lib/tasks.ts:184`).
pub fn is_blocked(task: Value, all_tasks: Value) -> Result<bool, String> {
    lote2::is_blocked(&task, &all_tasks)
}

/// Port of `wouldCreateCycle` (`lib/tasks.ts:196`).
pub fn would_create_cycle(
    task_id: String,
    novo_valor_id: String,
    all_tasks: Value,
    campo: Value,
) -> Result<bool, String> {
    lote2::would_create_cycle(&task_id, &novo_valor_id, &all_tasks, &campo)
}

/// Port of `bucketHoraUTC` (`lib/transcripts.ts:154`).
pub fn bucket_hora_utc(timestamp_iso: String) -> Result<Option<String>, String> {
    lote2::bucket_hora_utc(&timestamp_iso)
}

/// Port of `sessionIdValido` (`lib/transcripts.ts:349`).
pub fn session_id_valido(session_id: String) -> Result<bool, String> {
    Ok(lote2::session_id_valido(&session_id))
}

/// Port of `ehIpPrivadaOuReservadaV4` (`lib/urlSafety.ts:33`).
pub fn eh_ip_privada_ou_reservada_v4(ip: String) -> Result<bool, String> {
    Ok(lote2::eh_ip_privada_ou_reservada_v4(&ip))
}

/// Port of `ehIpPrivadaOuReservadaV6` (`lib/urlSafety.ts:40`).
pub fn eh_ip_privada_ou_reservada_v6(ip: String) -> Result<bool, String> {
    Ok(lote2::eh_ip_privada_ou_reservada_v6(&ip))
}

/// Port of `ehIpPrivadaOuReservada` (`lib/urlSafety.ts:50`).
pub fn eh_ip_privada_ou_reservada(ip: String) -> Result<bool, String> {
    Ok(lote2::eh_ip_privada_ou_reservada(&ip))
}

/// Port of `resolveWorkspaceFromCwd` (`lib/worklog.ts:6`).
pub fn resolve_workspace_from_cwd(cwd: String) -> Result<Option<String>, String> {
    Ok(lote2::resolve_workspace_from_cwd(&cwd))
}
