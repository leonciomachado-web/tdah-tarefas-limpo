import { civilDate, workspaceFromCwd, bandView, listaNumerada, urgentes, doDia, linha, resolverAlvo, parseQuick, truncar, texto, rotulo, limpar, WORKSPACES } from './lib.js'

const BASE = 'http://127.0.0.1:3010'
const PANE = 'tarefas-sugestoes'
const PANE_QUADRO = 'tarefas-quadro'
const REFRESH_MS = 60_000
const FRESCO_MS = 15_000
const HTTP_TIMEOUT_MS = 5_000

// online means the TASKS fetch succeeded (the snapshot writes are decided from is fresh).
// suggestionsOk tells whether the suggestions fetch of that same refresh also succeeded.
let cache = { online: false, suggestionsOk: false, tasks: [], suggestions: [], ws: null, today: null, at: 0 }
let focusId = null
let ultimaLista = []
const LISTA_WS = '#' + WORKSPACES.join(', #')

// ---- adapter: the only code that talks to $ (validate rejects $ passed to imported functions) ----

async function httpJson($, method, path, body) {
  const init = { method, headers: { Origin: BASE, 'Content-Type': 'application/json' } }
  if (body !== undefined) init.body = JSON.stringify(body)
  // A hung app must not freeze the mod (the single-flight refresh would wait on it forever):
  // race the fetch against a 5 s timer, and cancel the timer when the fetch wins.
  let timer = null
  const limite = new Promise((_, rejeitar) => {
    timer = $.clock.after(HTTP_TIMEOUT_MS, () => rejeitar(new Error('timeout')))
  })
  let r
  try {
    r = await Promise.race([$.http.fetch(BASE + path, init), limite])
  } finally {
    try { timer?.cancel() } catch { /* ignore */ }
    limite.catch(() => {}) // a rejection that lost the race must not become an unhandled rejection
  }
  let data = null
  let parsed = true
  try { data = JSON.parse(r.text) } catch { parsed = false }
  if (!r.ok) throw new Error((parsed && data && data.error) || 'HTTP ' + r.status)
  // An OK response that is not a JSON object (HTML error page, empty body, JSON null) is an error
  if (!parsed || data === null || typeof data !== 'object') {
    const err = new Error('resposta invalida de ' + path)
    err.okStatus = true
    throw err
  }
  return data
}

const AVISO_NAO_ENCONTRADA = 'Tarefa nao encontrada. Rode /tarefas de novo.'
const AVISO_OFFLINE = 'App Tarefas offline (porta 3010).'
const AVISO_SEM_SUGESTOES = 'Nenhuma sugestao pendente.'
const AVISO_CRIADA_INESPERADA = 'Criada, mas resposta inesperada. Confira no app.'

// Store and repaint failures must never turn a finished action into an error reply
async function persistirFoco($, valor) {
  try { await $.store.set('focusId', valor) } catch (err) {
    try { $.ui.log('tarefas-terminal: foco nao persistido: ' + String(err)) } catch { /* ignore */ }
  }
  try { $.ui.invalidate('ui.render') } catch { /* ignore */ }
}

async function agoraMs($) {
  return await $.clock.now()
}

async function cwdAtual($) {
  return await $.session.cwd()
}

// Single-flight: concurrent refresh requests (session.start, turn.complete, timer) coalesce into one
// run that all callers share. A slow older refresh therefore can never finish after, and overwrite,
// a newer one, because there is never a second one running at the same time.
let emVoo = null
function refresh($) {
  if (emVoo) return emVoo
  emVoo = executarRefresh($).finally(() => { emVoo = null })
  return emVoo
}

async function executarRefresh($) {
  try {
    let agora
    try { agora = await agoraMs($) } catch { agora = cache.at }
    const today = cache.today ?? (agora ? civilDate(agora) : null)
    const cwd = await cwdAtual($)
    const ws = workspaceFromCwd(cwd)
    // Tasks decide online; a failing /api/suggestions only empties the suggestions list
    const [t, s] = await Promise.allSettled([
      httpJson($, 'GET', '/api/tasks'),
      httpJson($, 'GET', '/api/suggestions'),
    ])
    const hoje = agora ? civilDate(agora) : today
    if (t.status === 'fulfilled') {
      const sOk = s.status === 'fulfilled'
      cache = {
        online: true, suggestionsOk: sOk, tasks: t.value.tasks ?? [], suggestions: sOk ? (s.value.suggestions ?? []) : [],
        ws, today: hoje, at: agora,
      }
    } else {
      cache = { ...cache, online: false, suggestionsOk: false, ws, today: hoje, at: agora }
    }
  } catch {
    cache = { ...cache, online: false }
  }
  try { $.ui.invalidate('ui.render') } catch { /* ignore */ }
}

// Write guard: wait for any refresh already in flight (its snapshot may predate the user act),
// then start one more, so the data a write is decided from was fetched after the act.
async function refreshNovo($) {
  if (emVoo) { try { await emVoo } catch { /* ignore */ } }
  return refresh($)
}

// Commands call this before reading the cache: refresh only when the cache is older than FRESCO_MS.
async function ensureFresh($) {
  let agora
  try { agora = await agoraMs($) } catch { agora = cache.at }
  if (agora - cache.at > FRESCO_MS) await refresh($)
}

// Write safety for the suggestions pane: refresh first and decide only from the freshest cache,
// never PATCH an id the app no longer lists as pending, never write while offline, one press per id at a time.
const decidindo = new Set()

// A toast must never break the press path: neither a throw nor a rejection may escape
function toastar($, msg) {
  try {
    const p = $.ui.toast(msg)
    if (p && typeof p.catch === 'function') p.catch(() => {})
  } catch { /* ignore */ }
}

async function decidirSugestao($, id, accept) {
  if (decidindo.has(id)) return
  decidindo.add(id)
  try {
    await refreshNovo($)
    // No decision without a successful suggestions fetch: the pending check below would be blind
    if (!cache.online || !cache.suggestionsOk) { toastar($, AVISO_OFFLINE); return }
    if (!cache.suggestions.some((x) => x.id === id)) { toastar($, 'Sugestao ja decidida ou removida.'); return }
    let inesperada = false
    try {
      await httpJson($, 'PATCH', '/api/suggestions/' + encodeURIComponent(id), { accept })
    } catch (err) {
      // OK status but an unreadable body: the decision most likely landed, so refresh instead of failing
      if (err && err.okStatus) inesperada = true
      else { toastar($, 'Falha: ' + String(err.message ?? err)); return }
    }
    await refresh($)
    if (inesperada) toastar($, 'Aplicada, mas resposta inesperada. Confira no app.')
    else if (!cache.online) toastar($, 'Decisao aplicada, mas a lista nao atualizou.')
  } finally {
    decidindo.delete(id)
  }
}

const KINDS_ID = new Set(['dependsOn', 'parent', 'linkGoal'])
const feitoEmAndamento = new Set()
async function concluirTarefa($, arg) {
  await refreshNovo($) // never complete from a cache older than this command
  // Offline means the cache is an old snapshot: guards below would run on stale data
  if (!cache.online) return { text: AVISO_OFFLINE }
  const id = arg ? resolverAlvo(arg, ultimaLista, cache.tasks) : focusId
  if (!id) {
    return { text: arg ? 'Alvo invalido. Rode /tarefas e use o numero da lista.' : 'Use /feito <n> (numero de /tarefas) ou defina um foco com /foco <n>.' }
  }
  const t = cache.tasks.find((x) => x.id === id)
  // Write safety: decide from the freshest cache, never PATCH a vanished, done or recurring task
  if (!t) {
    if (!arg) {
      focusId = null
      await persistirFoco($, '')
      return { text: 'Foco nao encontrado. Foco removido.' }
    }
    return { text: AVISO_NAO_ENCONTRADA }
  }
  if (!arg && (!cache.ws || t.workspace !== cache.ws)) return { text: 'O foco e de outro workspace. Use /feito <n> ou /foco limpar.' }
  if (t.status === 'done') return { text: 'Ja concluida: ' + rotulo(t) }
  if (t.frequency) return { text: 'Tarefa recorrente: conclua pelo app (concluir aqui encerraria a recorrencia).' }
  let inesperada = false
  try {
    await httpJson($, 'PATCH', '/api/tasks/' + encodeURIComponent(id), { complete: true })
  } catch (err) {
    // OK status but an unreadable body: the task was most likely completed (same as /tarefa)
    if (err && err.okStatus) inesperada = true
    else return { text: 'Falha ao concluir: ' + String(err.message ?? err) }
  }
  if (id === focusId) { focusId = null; await persistirFoco($, '') }
  await refresh($)
  return { text: inesperada ? 'Concluida, mas resposta inesperada. Confira no app.' : 'Concluida: ' + rotulo(t) }
}

// One refresh timer per module life. A module reload resets this module (flag, cache, in-flight)
// together with the timers its previous life created, so a reload cannot leave two timers running.
let timerStarted = false
// ---- hooks ----

export function register(on) {
  // session.start must never block or fail: no network await, every failure swallowed, always next(e)
  on('session.start', async ($, e, next) => {
    try {
      const salvo = await $.store.get('focusId')
      focusId = typeof salvo === 'string' && salvo ? salvo : null
    } catch { /* ignore */ }
    if (!timerStarted) {
      try {
        $.clock.every(REFRESH_MS, () => { refresh($).catch(() => {}) })
        timerStarted = true
      } catch { /* ignore */ }
    }
    refresh($).catch(() => {})
    // Commands are registered LAST, each on its own, so one name clash cannot stop the others
    ultimaLista = []
    const comandos = [
      { name: 'tarefas', description: 'Lista as tarefas de hoje e com prazo em 3 dias', immediate: true },
      { name: 'foco', description: 'Define a tarefa em foco (numero de /tarefas ou id); "limpar" remove', argumentHint: '[n|id|limpar]', immediate: true },
      { name: 'feito', description: 'Conclui a tarefa em foco ou a de numero n', argumentHint: '[n]', immediate: true },
      { name: 'tarefa', description: 'Cria tarefa: texto #workspace !DD/MM ~30m @hoje', argumentHint: '<texto>', immediate: true },
      { name: 'sugestoes', description: 'Abre o painel de sugestoes pendentes (aceitar ou descartar)', immediate: true },
    ]
    for (const c of comandos) {
      try { await $.command.register(c) } catch (err) { try { $.ui.log('tarefas-terminal: /' + c.name + ' nao registrado: ' + String(err)) } catch { /* ignore */ } }
    }
    // Side board (same style as the usage-limits mod). Not awaited: a refused or unplaced pane must not delay the session.
    try { Promise.resolve($.ui.open({ id: PANE_QUADRO, title: 'Tarefas' })).catch(() => {}) } catch { /* ignore */ }
    return next(e)
  })

  // Refresh after each turn without delaying it
  on('turn.complete', async ($, e, next) => {
    refresh($).catch(() => {})
    return next(e)
  })

  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    if (!cache.today) return next(e)
    // The board replaces the band; the band stays as the fallback while the board is not drawn (narrow terminal)
    try {
      const abertos = await $.ui.panes()
      if (abertos.some((p) => p.id === PANE_QUADRO && p.isPlaced)) return next(e)
    } catch { /* no pane info: keep the band */ }
    const focus = focusId ? cache.tasks.find((t) => t.id === focusId) ?? null : null
    const view = bandView({ ...cache, focus })
    const { Box, Text } = $.ui.resolve(e)
    const theirs = await next(e)
    const line = view.urgent ? Text({ children: [view.text], color: 'red' }) : Text({ children: [view.text], dimColor: true })
    return Box({ flexDirection: 'column', children: theirs ? [line, theirs] : [line] })
  })

  // Isolation rule as in the band: counts are global, titles only for the session's workspace
  on('ui.render', { component: 'Pane' }, async ($, e, next) => {
    if (e.requestId !== PANE_QUADRO) return next(e)
    const { Box, Text } = $.ui.resolve(e)
    if (!cache.today) return Text({ children: ['Carregando tarefas...'], dimColor: true })
    if (!cache.online) return Text({ children: ['App offline (porta 3010)'], dimColor: true })
    const hoje = cache.today
    const u = urgentes(cache.tasks, hoje)
    const urgentIds = new Set(u.map((t) => t.id))
    const focus = focusId ? cache.tasks.find((t) => t.id === focusId) ?? null : null
    const filhos = []
    filhos.push(Box({
      key: 'resumo', flexDirection: 'column', marginBottom: 1,
      children: [
        Text({ children: ['Hoje ' + doDia(cache.tasks, hoje).length], bold: true }),
        Text({ children: ['Prazos ate 3 dias: ' + u.length], color: u.length ? 'red' : undefined, dimColor: !u.length }),
        Text({ children: ['Sugestoes: ' + cache.suggestions.length], dimColor: !cache.suggestions.length }),
      ],
    }))
    if (focus) {
      const meu = cache.ws && focus.workspace === cache.ws
      filhos.push(Box({
        key: 'foco', flexDirection: 'column', marginBottom: 1,
        children: [Text({ children: ['Foco'], bold: true }), Text({ children: [meu ? truncar(focus.title, 60) : 'outro workspace'] })],
      }))
    }
    const lista = cache.ws ? listaNumerada(cache.tasks, hoje, cache.ws) : []
    if (lista.length) {
      filhos.push(Text({ key: 'tit', children: ['Neste workspace'], bold: true }))
      lista.forEach((t, i) => {
        const atrasada = t.deadline && t.deadline < hoje
        filhos.push(Text({
          key: 't-' + t.id,
          children: [(i + 1) + '. ' + linha(t, hoje)],
          color: atrasada ? 'red' : urgentIds.has(t.id) ? 'yellow' : undefined,
        }))
      })
    } else if (!cache.ws) {
      filhos.push(Text({ key: 'sem-ws', children: ['Fora de um workspace: so contagens.'], dimColor: true }))
    }
    return Box({ flexDirection: 'column', children: filhos })
  })

  on('command.run', { command: 'tarefas' }, async ($, e) => {
    await ensureFresh($)
    if (!cache.online) {
      ultimaLista = [] // the user cannot refresh the list, so /feito <n> must not act on an old one
      return { text: AVISO_OFFLINE }
    }
    const todas = (e.args ?? '').trim().toLowerCase() === 'todas'
    if (!todas && !cache.ws) {
      ultimaLista = [] // no list was shown, so /feito <n> must not act on an older one
      return { text: 'Fora de um workspace. Use /tarefas todas para listar todos.' }
    }
    ultimaLista = listaNumerada(cache.tasks, cache.today, todas ? null : cache.ws)
    if (!ultimaLista.length) return { text: 'Nada para hoje nem com prazo em 3 dias.' }
    return { text: ultimaLista.map((t, i) => (i + 1) + '. ' + linha(t, cache.today) + (t.id === focusId ? '  <- foco' : '')).join('\n') }
  })

  on('command.run', { command: 'foco' }, async ($, e) => {
    await ensureFresh($)
    const arg = (e.args ?? '').trim()
    if (!arg) {
      const t = cache.tasks.find((x) => x.id === focusId)
      if (!t) return { text: 'Sem foco. Use /tarefas e depois /foco <n>.' }
      // Isolation: never reveal the title of a focus that belongs to another workspace
      if (!cache.ws || t.workspace !== cache.ws) return { text: 'Foco: outro workspace' }
      if (t.status === 'done') return { text: 'Foco concluido: ' + linha(t, cache.today) + '. Use /foco limpar.' }
      return { text: 'Foco: ' + linha(t, cache.today) }
    }
    if (arg === 'limpar') {
      focusId = null
      await persistirFoco($, '')
      return { text: 'Foco removido.' }
    }
    const id = resolverAlvo(arg, ultimaLista, cache.tasks)
    if (!id) return { text: 'Alvo invalido. Rode /tarefas e use o numero da lista, ou um id existente.' }
    const t = cache.tasks.find((x) => x.id === id)
    if (!t) return { text: AVISO_NAO_ENCONTRADA }
    // Isolation: a focus target of another workspace is refused before anything about it is said
    if (!cache.ws || t.workspace !== cache.ws) return { text: 'Alvo de outro workspace. Rode /foco dentro da pasta desse workspace.' }
    if (t.status === 'done') return { text: 'Tarefa ja concluida: ' + rotulo(t) }
    if (t.frequency) return { text: 'Tarefa recorrente: nao pode ser foco, conclua pelo app.' }
    focusId = id
    await persistirFoco($, id)
    return { text: 'Foco: ' + linha(t, cache.today) }
  })

  on('command.run', { command: 'feito' }, async ($, e) => {
    const arg = (e.args ?? '').trim()
    // One /feito per task at a time: the guard is taken synchronously, before any await, from the
    // current cache, so a double command cannot send two PATCHes (same pattern as the pane's decidindo)
    const previo = arg ? resolverAlvo(arg, ultimaLista, cache.tasks) : focusId
    if (previo && feitoEmAndamento.has(previo)) return { text: 'Ja em andamento.' }
    if (previo) feitoEmAndamento.add(previo)
    try {
      return await concluirTarefa($, arg)
    } finally {
      if (previo) feitoEmAndamento.delete(previo)
    }
  })

  on('command.run', { command: 'tarefa' }, async ($, e) => {
    await ensureFresh($)
    // Never POST from a failed refresh: the cache (workspace, today) is then an old snapshot
    if (!cache.online) return { text: AVISO_OFFLINE }
    const texto = (e.args ?? '').trim()
    if (!texto) return { text: 'Use /tarefa <texto> [#workspace] [!DD/MM] [~30m] [@hoje|@amanha].' }
    const p = parseQuick(texto, cache.today)
    if (p.dataInvalida) return { text: 'Data invalida: ' + p.dataInvalida + '. Use !DD/MM.' }
    const ws = p.workspace ?? cache.ws
    if (!ws) return { text: 'Workspace desconhecido. Use ' + LISTA_WS + '.' }
    if (!WORKSPACES.includes(ws)) return { text: 'Workspace invalido: ' + ws + '. Use ' + LISTA_WS + '.' }
    if (!p.title) return { text: 'Falta o titulo da tarefa.' }
    const body = { title: p.title, workspace: ws }
    if (p.deadline) body.deadline = p.deadline
    if (p.plannedFor) body.plannedFor = p.plannedFor
    if (p.estimateMin) body.estimateMin = p.estimateMin
    try {
      const r = await httpJson($, 'POST', '/api/tasks', body)
      await refresh($)
      const novoId = r.task?.id
      if (!novoId) return { text: AVISO_CRIADA_INESPERADA }
      return { text: 'Criada: ' + rotulo({ workspace: ws, title: p.title }) + ' (' + novoId + ')' }
    } catch (err) {
      // OK status but an unreadable body: the task was most likely created
      if (err && err.okStatus) return { text: AVISO_CRIADA_INESPERADA }
      return { text: 'Falha ao criar: ' + String(err.message ?? err) }
    }
  })

  on('command.run', { command: 'sugestoes' }, async ($) => {
    await ensureFresh($)
    if (!cache.online || !cache.suggestionsOk) return { text: AVISO_OFFLINE }
    if (!cache.suggestions.length) return { text: AVISO_SEM_SUGESTOES }
    await $.ui.open({ id: PANE, title: 'Sugestoes', focus: true, closeOnEscape: true })
    return {}
  })

  // Acting on a suggestion is an explicit user act, so the pane lists every workspace (spec)
  on('ui.render', { component: 'Pane' }, async ($, e, next) => {
    if (e.requestId !== PANE) return next(e)
    const { Box, Text, Button } = $.ui.resolve(e)
    if (!cache.suggestions.length) return Text({ children: [AVISO_SEM_SUGESTOES] })
    const linhas = cache.suggestions.slice(0, 8).map((s) => {
      const t = cache.tasks.find((x) => x.id === s.taskId)
      const alvo = s.taskId === null || s.taskId === undefined
        ? '(nova tarefa)'
        : t ? rotulo({ workspace: t.workspace, title: truncar(t.title, 40) }) : limpar(s.taskId)
      // newTask carries a JSON value (title and workspace): show more of it. The id kinds hold an opaque id.
      const valor = truncar(texto(s.value), s.kind === 'newTask' ? 140 : 60) + (KINDS_ID.has(s.kind) ? ' (id)' : '')
      return Box({
        key: 'sug-' + s.id,
        flexDirection: 'column',
        children: [
          Text({ children: [alvo], bold: true }),
          Text({ children: [limpar(s.kind) + ': ' + valor + ' - ' + truncar(texto(s.rationale), 80)] }),
          Box({
            flexDirection: 'row',
            columnGap: 2,
            children: [
              Button({ key: 'ok-' + s.id, label: 'Aceitar', onPress: () => decidirSugestao($, s.id, true) }),
              Button({ key: 'no-' + s.id, label: 'Descartar', onPress: () => decidirSugestao($, s.id, false) }),
            ],
          }),
          Text({ children: [' '] }),
        ],
      })
    })
    const extra = cache.suggestions.length > 8 ? [Text({ children: ['+' + (cache.suggestions.length - 8) + ' no app'], dimColor: true })] : []
    return Box({ flexDirection: 'column', children: [...linhas, ...extra] })
  })
}
