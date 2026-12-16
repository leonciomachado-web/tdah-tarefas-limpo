// Pure helpers for tarefas-terminal. No $, no network: safe to import from register.js and tests.

export const WORKSPACES = ['financas', 'atelier', 'musica', 'produtos', 'comercial', 'pessoal']
const DIAS_URGENTE = 3

export function civilDate(ms) {
  return new Intl.DateTimeFormat('en-CA', {
    timeZone: 'America/Sao_Paulo', year: 'numeric', month: '2-digit', day: '2-digit',
  }).format(new Date(ms))
}

export function addDays(iso, n) {
  const d = new Date(iso + 'T12:00:00Z')
  d.setUTCDate(d.getUTCDate() + n)
  return d.toISOString().slice(0, 10)
}

export function workspaceFromCwd(cwd) {
  if (!cwd) return null
  const parts = String(cwd).replace(/\\/g, '/').toLowerCase().split('/').filter(Boolean)
  const i = parts.indexOf('work')
  if (i !== 1) return null
  const ws = parts[i + 1]
  return WORKSPACES.includes(ws) ? ws : null
}

// Claude Code refuses a whole Text tree that holds a control character other than tab and newline,
// and task titles may come from email: every string that reaches a Text goes through here.
// Control characters become a space, whitespace runs collapse into one space.
export function limpar(s) {
  const base = s === null || s === undefined ? '' : String(s)
  return base.replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, ' ').replace(/\s+/g, ' ')
}

export function truncar(s, n) {
  const c = limpar(s)
  return c.length > n ? c.slice(0, n - 1) + '~' : c
}

// '[workspace] title' as the commands and the pane show a task
export function rotulo(t) {
  return '[' + limpar(t.workspace) + '] ' + limpar(t.title)
}

// Any suggestion value or rationale as one safe line: strings as is, null/undefined empty,
// anything else through JSON.stringify (String() when that fails), whitespace runs collapsed
export function texto(v) {
  let s
  if (v === null || v === undefined) s = ''
  else if (typeof v === 'string') s = v
  else {
    try { s = JSON.stringify(v) } catch { s = undefined }
    if (s === undefined) s = String(v)
  }
  return limpar(s)
}

// True only for real calendar dates (YYYY-MM-DD): round-trips through Date in UTC
export function dataValida(iso) {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(iso))
  if (!m) return false
  const [a, mes, dia] = [Number(m[1]), Number(m[2]), Number(m[3])]
  const d = new Date(Date.UTC(a, mes - 1, dia))
  return d.getUTCFullYear() === a && d.getUTCMonth() === mes - 1 && d.getUTCDate() === dia
}

// Subset of lib/quickAdd.ts: #workspace  ~30m|~2h  !DD/MM  @hoje|@amanha (no chrono-node here)
export function parseQuick(texto, hoje) {
  let resto = texto
  const out = { title: '' }
  const ws = resto.match(/#(\w+)/)
  if (ws) { out.workspace = ws[1].toLowerCase(); resto = resto.replace(ws[0], '') }
  const est = resto.match(/~(\d+)(m|min|h)\b/)
  if (est) {
    const v = Number(est[1])
    out.estimateMin = est[2] === 'h' ? v * 60 : v
    resto = resto.replace(est[0], '')
  }
  const prazo = resto.match(/!(\d{1,2})\/(\d{1,2})/)
  if (prazo) {
    const ano = Number(hoje.slice(0, 4))
    const dd = prazo[1].padStart(2, '0')
    const mm = prazo[2].padStart(2, '0')
    const cand = ano + '-' + mm + '-' + dd
    const final = cand < hoje ? (ano + 1) + '-' + mm + '-' + dd : cand
    if (dataValida(final)) out.deadline = final
    else out.dataInvalida = prazo[0]
    resto = resto.replace(prazo[0], '')
  }
  const quando = resto.match(/@(hoje|amanh[aã])(?!\w)/i)
  if (quando) {
    out.plannedFor = quando[1].toLowerCase() === 'hoje' ? hoje : addDays(hoje, 1)
    resto = resto.replace(quando[0], '')
  }
  out.title = resto.replace(/\s+/g, ' ').trim()
  return out
}

const ativa = (t) => t.status !== 'done' && !t.frequency

function porPrazo(a, b) {
  const ka = a.deadline + ' ' + (a.deadlineTime ?? '99:99')
  const kb = b.deadline + ' ' + (b.deadlineTime ?? '99:99')
  return ka < kb ? -1 : ka > kb ? 1 : 0
}

export function urgentes(tasks, today) {
  const limite = addDays(today, DIAS_URGENTE)
  return tasks.filter((t) => ativa(t) && t.deadline && t.deadline <= limite).sort(porPrazo)
}

// Mirrors belongsInHoje in lib/today.ts (plannedFor wins over status); additionally excludes
// done and recurring tasks (mod-specific, recurring tasks appear in the app through occurrences).
export function doDia(tasks, today) {
  return tasks.filter((t) => ativa(t) && (t.plannedFor ? t.plannedFor <= today : t.status === 'doing'))
}

// ws = workspace id to restrict to, or null for every workspace
export function listaNumerada(tasks, today, ws) {
  const so = (t) => !ws || t.workspace === ws
  const u = urgentes(tasks, today).filter(so)
  const ids = new Set(u.map((t) => t.id))
  return [...u, ...doDia(tasks, today).filter((t) => so(t) && !ids.has(t.id))].slice(0, 9)
}

function ddmm(iso) { return iso.slice(8, 10) + '/' + iso.slice(5, 7) }

export function linha(t, today) {
  const base = rotulo({ workspace: t.workspace, title: truncar(t.title, 40) })
  if (!t.deadline) return base
  const quando = t.deadline < today
    ? 'ATRASADA ' + ddmm(t.deadline)
    : t.deadline === today
      ? 'hoje' + (t.deadlineTime ? ' ' + t.deadlineTime : '')
      : ddmm(t.deadline)
  return base + ' (' + quando + ')'
}

export function resolverAlvo(arg, lista, tasks) {
  const a = String(arg ?? '').trim()
  if (!a) return null
  const n = Number(a)
  if (Number.isInteger(n) && String(n) === a) return n >= 1 && n <= lista.length ? lista[n - 1].id : null
  return tasks.some((t) => t.id === a) ? a : null
}

export function bandView({ online, tasks, suggestions, ws, today, focus }) {
  if (!online) return { text: 'tarefas: app offline (porta 3010)', urgent: false }
  const u = urgentes(tasks, today)
  const parts = ['tarefas', 'hoje ' + doDia(tasks, today).length]
  if (u.length) parts.push('prazos<=3d ' + u.length)
  if (suggestions.length) parts.push('sugestoes ' + suggestions.length)
  // Isolation rule: counts are global, titles only for the session's workspace
  const proximo = ws ? u.filter((t) => t.workspace === ws)[0] : undefined
  if (proximo) parts.push('proximo: ' + linha(proximo, today))
  if (focus) parts.push(ws && focus.workspace === ws ? 'foco: ' + truncar(focus.title, 40) : 'foco: outro workspace')
  return { text: parts.join(' | '), urgent: u.length > 0 }
}
