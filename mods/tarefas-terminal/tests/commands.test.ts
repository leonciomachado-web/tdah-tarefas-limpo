import { expect, test, mock } from 'claude-code/testing'
import { truncar } from '../hooks/lib.js'
import { installStubs, installHost, makeFake } from './stubs'
import type { Fake } from './stubs'

const T = (o: any) => ({
  id: 'a', title: 'Tarefa', workspace: 'financas', status: 'todo',
  plannedFor: null, deadline: null, deadlineTime: null, frequency: null, ...o,
})

const LISTA_WS = '#financas, #atelier, #musica, #produtos, #comercial, #pessoal'

// Same mounting style as band.test.ts: clock and store from the harness, stubs beneath the plugin,
// session.start then clock.settle() so the first refresh has landed before a command runs.
async function start($: any, on: any, fake: Fake) {
  const clock = mock.clock(on, { now: fake.nowMs })
  installHost(on, fake) // recording store + command.register stubs (replaces mock.store here)
  installStubs(on, fake)
  await $.session.start({ cwd: fake.cwd })
  await clock.settle()
  return { clock }
}

const run = ($: any, command: string, args = '') => $.command.run({ command, args })
const escritas = (fake: Fake) => fake.calls.filter((c) => c.method !== 'GET')
const getsTarefas = (fake: Fake) => fake.calls.filter((c) => c.method === 'GET' && c.path === '/api/tasks').length
const BAND_PROPS: any = { hasSurvey: false, isWorking: false, maxRows: 5, bodyColumns: 120 }
const montarBanda = async ($: any) => await $.ui.mount({
  plugin: 'tarefas-terminal', surface: 'terminal', component: 'AbovePrompt', props: BAND_PROPS,
})

test('/tarefas lists numbered tasks', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'u1', title: 'Entregar OS 90', deadline: '2026-10-07' })] })
  await start($, on, fake)
  const r = await run($, 'tarefas')
  expect(r.text).toBe('1. [financas] Entregar OS 90 (07/10)')
  expect(escritas(fake)).toEqual([])
})

test('/tarefas is limited to the session workspace; "todas" lists all; outside a workspace it asks for "todas"', async ($, on) => {
  const tasks = [
    T({ id: 'j', title: 'Do financas', workspace: 'financas', plannedFor: '2026-10-06' }),
    T({ id: 'p', title: 'Do produtos', workspace: 'produtos', plannedFor: '2026-10-06' }),
  ]
  const fake = makeFake({ tasks })
  const { clock } = await start($, on, fake)
  const so = await run($, 'tarefas')
  expect(so.text).toBe('1. [financas] Do financas')
  const todas = await run($, 'tarefas', 'todas')
  expect(todas.text).toBe('1. [financas] Do financas\n2. [produtos] Do produtos')
  fake.cwd = 'C:\\outra'
  await clock.advance(60_000) // timer tick forces a refresh, so the new cwd is read
  const fora = await run($, 'tarefas')
  expect(fora.text).toBe('Fora de um workspace. Use /tarefas todas para listar todos.')
  const aindaTodas = await run($, 'tarefas', 'todas')
  expect(aindaTodas.text).toBe('1. [financas] Do financas\n2. [produtos] Do produtos')
})

test('/tarefas with nothing due says so', async ($, on) => {
  const fake = makeFake({ tasks: [] })
  await start($, on, fake)
  const r = await run($, 'tarefas')
  expect(r.text).toBe('Nada para hoje nem com prazo em 3 dias.')
})

test('/tarefas offline says the app is offline', async ($, on) => {
  const fake = makeFake({ httpMode: '500' })
  await start($, on, fake)
  const r = await run($, 'tarefas')
  expect(r.text).toBe('App Tarefas offline (porta 3010).')
})

test('/tarefa creates a task in the workspace of the cwd', async ($, on) => {
  const fake = makeFake()
  await start($, on, fake)
  const r = await run($, 'tarefa', 'Ligar para o cliente !15/10')
  const post = fake.calls.find((c) => c.method === 'POST')
  expect(post?.path).toBe('/api/tasks')
  expect(post?.body.workspace).toBe('financas')
  expect(post?.body.title).toBe('Ligar para o cliente')
  expect(post?.body.deadline).toBe('2026-10-15')
  expect(r.text).toBe('Criada: [financas] Ligar para o cliente (novo1)')
})

test('/tarefa refuses when no workspace can be inferred', async ($, on) => {
  const fake = makeFake({ cwd: 'C:\\outra' })
  await start($, on, fake)
  const r = await run($, 'tarefa', 'Algo')
  expect(fake.calls.some((c) => c.method === 'POST')).toBe(false)
  expect(r.text).toBe('Workspace desconhecido. Use ' + LISTA_WS + '.')
  expect(r.text).toBe('Workspace desconhecido. Use #financas, #atelier, #musica, #produtos, #comercial, #pessoal.')
})

test('/tarefa refuses an invalid workspace', async ($, on) => {
  const fake = makeFake()
  await start($, on, fake)
  const r = await run($, 'tarefa', 'Algo #xyz')
  expect(fake.calls.some((c) => c.method === 'POST')).toBe(false)
  expect(r.text).toBe('Workspace invalido: xyz. Use ' + LISTA_WS + '.')
  expect(r.text).toBe('Workspace invalido: xyz. Use #financas, #atelier, #musica, #produtos, #comercial, #pessoal.')
})

test('/feito 1 completes the first listed task', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'u1', title: 'Entregar', deadline: '2026-10-07' })] })
  await start($, on, fake)
  await run($, 'tarefas')
  const r = await run($, 'feito', '1')
  const patch = fake.calls.find((c) => c.method === 'PATCH')
  expect(patch?.path).toBe('/api/tasks/u1')
  expect(patch?.body.complete).toBe(true)
  expect(r.text).toBe('Concluida: [financas] Entregar')
})

test('/feito without target and without focus explains itself', async ($, on) => {
  const fake = makeFake()
  await start($, on, fake)
  const r = await run($, 'feito', '')
  expect(r.text).toBe('Use /feito <n> (numero de /tarefas) ou defina um foco com /foco <n>.')
  expect(escritas(fake)).toEqual([])
})

test('/feito with an out-of-range number refuses without writing', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'u1', title: 'Entregar', deadline: '2026-10-07' })] })
  await start($, on, fake)
  await run($, 'tarefas')
  const r = await run($, 'feito', '9')
  expect(r.text).toBe('Alvo invalido. Rode /tarefas e use o numero da lista.')
  expect(escritas(fake)).toEqual([])
})

test('/foco sets focus by list number, /feito without args completes it, then focus is cleared', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'u1', title: 'Entregar', deadline: '2026-10-07' })] })
  await start($, on, fake)
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
  await run($, 'tarefas')
  const f = await run($, 'foco', '1')
  expect(f.text).toBe('Foco: [financas] Entregar (07/10)')
  expect((await run($, 'foco')).text).toBe('Foco: [financas] Entregar (07/10)')
  expect((await run($, 'tarefas')).text).toBe('1. [financas] Entregar (07/10)  <- foco')
  const r = await run($, 'feito')
  expect(r.text).toBe('Concluida: [financas] Entregar')
  const patch = fake.calls.find((c) => c.method === 'PATCH')
  expect(patch?.path).toBe('/api/tasks/u1')
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
})

test('/foco limpar removes focus and /foco with a bad target refuses', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'u1', title: 'Entregar', deadline: '2026-10-07' })] })
  await start($, on, fake)
  await run($, 'tarefas')
  await run($, 'foco', '1')
  expect((await run($, 'foco', 'limpar')).text).toBe('Foco removido.')
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
  expect((await run($, 'foco', '9')).text).toBe('Alvo invalido. Rode /tarefas e use o numero da lista, ou um id existente.')
  expect(escritas(fake)).toEqual([])
})

// ---- review fixes (task 4) ----

const AVISO_ALVO = 'Tarefa nao encontrada. Rode /tarefas de novo.'
const AVISO_RECORRENTE = 'Tarefa recorrente: conclua pelo app (concluir aqui encerraria a recorrencia).'
const UM = () => T({ id: 'u1', title: 'Entregar', deadline: '2026-10-07' })

test('/feito never rewrites a task that was completed elsewhere after /tarefas (stale list)', async ($, on) => {
  const fake = makeFake({ tasks: [UM()] })
  const { clock } = await start($, on, fake)
  await run($, 'tarefas')
  fake.tasks = [{ ...UM(), status: 'done' }]
  await clock.advance(60_000)
  const r = await run($, 'feito', '1')
  expect(r.text).toBe('Ja concluida: [financas] Entregar')
  expect(escritas(fake)).toEqual([])
})

test('/feito refuses a task that vanished from the cache and a recurring task, without writing', async ($, on) => {
  const fake = makeFake({ tasks: [UM(), T({ id: 'r1', title: 'Semanal', frequency: 'weekly', plannedFor: '2026-10-06' })] })
  const { clock } = await start($, on, fake)
  await run($, 'tarefas')
  expect((await run($, 'feito', 'r1')).text).toBe(AVISO_RECORRENTE)
  fake.tasks = [] // removed in the app after /tarefas
  await clock.advance(60_000)
  expect((await run($, 'feito', '1')).text).toBe(AVISO_ALVO)
  expect(escritas(fake)).toEqual([])
})

test('/foco refuses done and recurring tasks', async ($, on) => {
  const fake = makeFake({ tasks: [
    T({ id: 'd1', title: 'Feita', status: 'done' }),
    T({ id: 'r1', title: 'Semanal', frequency: 'weekly' }),
  ] })
  await start($, on, fake)
  expect((await run($, 'foco', 'd1')).text).toBe('Tarefa ja concluida: [financas] Feita')
  expect((await run($, 'foco', 'r1')).text).toBe('Tarefa recorrente: nao pode ser foco, conclua pelo app.')
  expect(fake.storeSets).toEqual([])
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
})

async function falhaPatch($: any, on: any, status: number) {
  const fake = makeFake({ tasks: [UM()] })
  await start($, on, fake)
  await run($, 'tarefas')
  await run($, 'foco', '1')
  fake.writeStatus = status
  const r = await run($, 'feito')
  expect(r.text).toBe('Falha ao concluir: erro do servidor')
  expect(fake.calls.filter((c) => c.method === 'PATCH').length).toBe(1)
  expect(fake.storeSets).toEqual([{ key: 'focusId', value: 'u1' }])
  expect((await run($, 'foco')).text).toBe('Foco: [financas] Entregar (07/10)')
}

test('/feito reports a failed PATCH (HTTP 400) and keeps the focus', async ($, on) => { await falhaPatch($, on, 400) })
test('/feito reports a failed PATCH (HTTP 500) and keeps the focus', async ($, on) => { await falhaPatch($, on, 500) })

test('/tarefa reports a failed POST and an OK response without task', async ($, on) => {
  const fake = makeFake()
  await start($, on, fake)
  fake.writeStatus = 400
  expect((await run($, 'tarefa', 'Algo')).text).toBe('Falha ao criar: erro do servidor')
  fake.writeStatus = 500
  expect((await run($, 'tarefa', 'Algo')).text).toBe('Falha ao criar: erro do servidor')
  fake.writeStatus = null
  fake.postSemTask = true
  expect((await run($, 'tarefa', 'Algo')).text).toBe('Criada, mas resposta inesperada. Confira no app.')
})

test('/foco persists the id in the store and /foco limpar persists an empty value', async ($, on) => {
  const fake = makeFake({ tasks: [UM()] })
  await start($, on, fake)
  await run($, 'tarefas')
  await run($, 'foco', '1')
  expect(fake.storeSets).toEqual([{ key: 'focusId', value: 'u1' }])
  await run($, 'foco', 'limpar')
  expect(fake.storeSets[fake.storeSets.length - 1]).toEqual({ key: 'focusId', value: '' })
})

test('a fresh session restores a stored focus: /foco and the band show it', async ($, on) => {
  const fake = makeFake({ tasks: [UM()], store: { focusId: 'u1' } })
  await start($, on, fake)
  expect((await run($, 'foco')).text).toBe('Foco: [financas] Entregar (07/10)')
  const ui = await montarBanda($)
  expect(await ui.find({ type: 'Text', text: 'tarefas | hoje 0 | prazos<=3d 1 | proximo: [financas] Entregar (07/10) | foco: Entregar' })).toBeDefined()
  await ui.unmount()
})

test('a fresh session ignores an empty stored focus', async ($, on) => {
  const fake = makeFake({ tasks: [UM()], store: { focusId: '' } })
  await start($, on, fake)
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
  const ui = await montarBanda($)
  expect(await ui.find({ type: 'Text', text: 'tarefas | hoje 0 | prazos<=3d 1 | proximo: [financas] Entregar (07/10)' })).toBeDefined()
  await ui.unmount()
})

test('a fresh session ignores a stored focus that is not a string', async ($, on) => {
  const fake = makeFake({ tasks: [UM()], store: { focusId: 42 as any } })
  await start($, on, fake)
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
  expect((await run($, 'feito')).text).toBe('Use /feito <n> (numero de /tarefas) ou defina um foco com /foco <n>.')
  expect(escritas(fake)).toEqual([])
})

test('/tarefa forwards estimate, @hoje and a #workspace that overrides the cwd', async ($, on) => {
  const fake = makeFake()
  await start($, on, fake)
  const r = await run($, 'tarefa', 'Reuniao ~2h @hoje #produtos')
  const post = fake.calls.find((c) => c.method === 'POST')
  expect(post?.body).toEqual({ title: 'Reuniao', workspace: 'produtos', plannedFor: '2026-10-06', estimateMin: 120 })
  expect(r.text).toBe('Criada: [produtos] Reuniao (novo1)')
})

test('/tarefa refuses #90 as workspace and impossible dates, without POST', async ($, on) => {
  const fake = makeFake()
  await start($, on, fake)
  expect((await run($, 'tarefa', 'Algo #90')).text).toBe('Workspace invalido: 90. Use ' + LISTA_WS + '.')
  expect((await run($, 'tarefa', 'Algo !32/10')).text).toBe('Data invalida: !32/10. Use !DD/MM.')
  expect((await run($, 'tarefa', 'Algo !15/13')).text).toBe('Data invalida: !15/13. Use !DD/MM.')
  expect(escritas(fake)).toEqual([])
})

test('a focus from another workspace is not revealed by /foco or /feito (no write)', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'p1', title: 'Segredo do produtos', workspace: 'produtos' })], store: { focusId: 'p1' } })
  await start($, on, fake)
  expect((await run($, 'foco')).text).toBe('Foco: outro workspace')
  expect((await run($, 'feito')).text).toBe('O foco e de outro workspace. Use /feito <n> ou /foco limpar.')
  expect(escritas(fake)).toEqual([])
})

test('/foco without argument flags a done focus of the current workspace', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'd1', title: 'Feita', status: 'done' })], store: { focusId: 'd1' } })
  await start($, on, fake)
  expect((await run($, 'foco')).text).toBe('Foco concluido: [financas] Feita. Use /foco limpar.')
})

test('/tarefas accepts "todas" in any case', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'p', title: 'Do produtos', workspace: 'produtos', plannedFor: '2026-10-06' })] })
  await start($, on, fake)
  expect((await run($, 'tarefas', 'TODAS')).text).toBe('1. [produtos] Do produtos')
  expect((await run($, 'tarefas', 'Todas')).text).toBe('1. [produtos] Do produtos')
})

test('/tarefas while offline clears the numbered list, so a later /feito <n> finds no target', async ($, on) => {
  const fake = makeFake({ tasks: [UM()] })
  const { clock } = await start($, on, fake)
  await run($, 'tarefas')
  fake.httpMode = '500'
  await clock.advance(60_000)
  expect((await run($, 'tarefas')).text).toBe('App Tarefas offline (porta 3010).')
  fake.httpMode = 'ok' // back online: only the cleared list can make /feito 1 refuse
  expect((await run($, 'feito', '1')).text).toBe('Alvo invalido. Rode /tarefas e use o numero da lista.')
  expect(escritas(fake)).toEqual([])
})

test('/feito still confirms and refreshes when the store fails after a successful PATCH', async ($, on) => {
  const fake = makeFake({ tasks: [UM()], store: { focusId: 'u1' }, failStoreSet: true })
  await start($, on, fake)
  const antes = getsTarefas(fake)
  const r = await run($, 'feito')
  expect(r.text).toBe('Concluida: [financas] Entregar')
  expect(fake.calls.filter((c) => c.method === 'PATCH').length).toBe(1)
  expect(getsTarefas(fake)).toBeGreaterThan(antes + 1) // the forced pre-PATCH refresh plus the one after it
})

test('/foco still sets the focus when store.set fails, and logs the failure', async ($, on) => {
  const fake = makeFake({ tasks: [UM()], failStoreSet: true })
  const logs: string[] = []
  on('ui.log', async (_$: any, e: any) => { logs.push(e.text); return { value: undefined } })
  await start($, on, fake)
  await run($, 'tarefas')
  const r = await run($, 'foco', '1')
  expect(r.text).toBe('Foco: [financas] Entregar (07/10)')
  expect((await run($, 'foco')).text).toBe('Foco: [financas] Entregar (07/10)')
  expect(fake.storeSets).toEqual([{ key: 'focusId', value: 'u1' }])
  expect(logs.some((l) => l.startsWith('tarefas-terminal: foco nao persistido: ') && l.includes('store indisponivel'))).toBe(true)
})

test('one command failing to register does not stop the others; all are immediate', async ($, on) => {
  const fake = makeFake({ failRegister: ['foco'] })
  await start($, on, fake)
  expect(fake.registered.map((c) => c.name)).toEqual(['tarefas', 'feito', 'tarefa', 'sugestoes'])
  expect(fake.registered.every((c) => c.immediate === true)).toBe(true)
})

// ---- /sugestoes ----

const PANE_PROPS: any = { title: 'Sugestoes', isFocused: true, bodyColumns: 100, placement: 'inline' }
const S = (o: any) => ({ id: 's1', taskId: 'u1', kind: 'deadline', value: '2026-10-10', rationale: 'pedido', status: 'pending', ...o })

function observar(on: any) {
  const opens: any[] = []
  const toasts: string[] = []
  // The side board opens by itself at session start (see board tests in band.test.ts); these tests watch /sugestoes only
  on('ui.open', async (_$: any, e: any) => { if (e.id !== 'tarefas-quadro') opens.push(e); return { value: { isPlaced: true } } })
  on('ui.toast', async (_$: any, e: any) => { toasts.push(e.text); return { value: undefined } })
  return { opens, toasts }
}

async function montarPane($: any) {
  return await $.ui.mount({
    plugin: 'tarefas-terminal', surface: 'terminal', component: 'Pane', requestId: 'tarefas-sugestoes', props: PANE_PROPS,
  })
}

const patchesSug = (fake: Fake) => escritas(fake).filter((c) => c.path.startsWith('/api/suggestions/'))

test('/sugestoes with pending suggestions opens the pane and replies with no text', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({})],
  })
  const obs = observar(on)
  await start($, on, fake)
  const r = await run($, 'sugestoes')
  expect(r.text).toBe(undefined)
  expect(obs.opens.length).toBe(1)
  expect(obs.opens[0].id).toBe('tarefas-sugestoes')
  expect(escritas(fake)).toEqual([])
})

test('/sugestoes with none answers and opens no pane', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'u1' })], suggestions: [] })
  const obs = observar(on)
  await start($, on, fake)
  const r = await run($, 'sugestoes')
  expect(r.text).toBe('Nenhuma sugestao pendente.')
  expect(obs.opens).toEqual([])
})

test('/sugestoes offline answers offline and opens no pane', async ($, on) => {
  const fake = makeFake({ httpMode: '500' })
  const obs = observar(on)
  await start($, on, fake)
  const r = await run($, 'sugestoes')
  expect(r.text).toBe('App Tarefas offline (porta 3010).')
  expect(obs.opens).toEqual([])
})

test('pane draws each suggestion with workspace, truncated title, kind, value and rationale', async ($, on) => {
  const longo = 'Titulo muito longo ' + 'x'.repeat(60)
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: longo, workspace: 'produtos' }), T({ id: 'u2', title: 'Entregar OS 90', workspace: 'financas' })],
    suggestions: [
      S({ id: 's1', taskId: 'u1', kind: 'deadline', value: '2026-10-10', rationale: 'pedido' }),
      S({ id: 's2', taskId: 'u2', kind: 'plannedFor', value: '2026-10-08', rationale: 'prazo curto' }),
    ],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  const alvo1 = await ui.find({ type: 'Text', text: '[produtos] ' + truncar(longo, 40) })
  expect(alvo1).toBeDefined()
  expect(alvo1?.text.length).toBeLessThan(longo.length)
  expect(await ui.find({ type: 'Text', text: '[financas] Entregar OS 90' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'deadline: 2026-10-10 - pedido' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'plannedFor: 2026-10-08 - prazo curto' })).toBeDefined()
  expect(await ui.findAll({ type: 'Button', text: 'Aceitar' })).toHaveLength(2)
  expect(await ui.findAll({ type: 'Button', text: 'Descartar' })).toHaveLength(2)
  expect(escritas(fake)).toEqual([])
  await ui.unmount()
})

test('Aceitar sends one PATCH accept:true and the pane re-renders without that suggestion', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' }), T({ id: 'u2', title: 'Outra tarefa' })],
    suggestions: [S({ id: 's1', taskId: 'u1' }), S({ id: 's2', taskId: 'u2', kind: 'plannedFor', value: '2026-10-08' })],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  await ui.press({ key: 'ok-s1' })
  const ps = patchesSug(fake)
  expect(ps.length).toBe(1)
  expect(ps[0].method).toBe('PATCH')
  expect(ps[0].path).toBe('/api/suggestions/s1')
  expect(ps[0].body).toEqual({ accept: true })
  expect(await ui.find({ type: 'Text', text: '[financas] Entregar OS 90' })).toBeUndefined()
  expect(await ui.find({ type: 'Text', text: '[financas] Outra tarefa' })).toBeDefined()
  expect(await ui.find({ key: 'ok-s1' })).toBeUndefined()
  await ui.unmount()
})

test('Descartar sends one PATCH accept:false for the other suggestion', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' }), T({ id: 'u2', title: 'Outra tarefa' })],
    suggestions: [S({ id: 's1', taskId: 'u1' }), S({ id: 's2', taskId: 'u2', kind: 'plannedFor', value: '2026-10-08' })],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  await ui.press({ key: 'no-s2' })
  const ps = patchesSug(fake)
  expect(ps.length).toBe(1)
  expect(ps[0].path).toBe('/api/suggestions/s2')
  expect(ps[0].body).toEqual({ accept: false })
  expect(await ui.find({ type: 'Text', text: '[financas] Outra tarefa' })).toBeUndefined()
  expect(await ui.find({ type: 'Text', text: '[financas] Entregar OS 90' })).toBeDefined()
  await ui.unmount()
})

test('pane with no suggestions shows the empty state', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'u1' })], suggestions: [] })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  expect(await ui.find({ type: 'Text', text: 'Nenhuma sugestao pendente.' })).toBeDefined()
  await ui.unmount()
})

test('pane shows at most 8 rows and a +N no app line', async ($, on) => {
  const suggestions = Array.from({ length: 11 }, (_, i) => S({ id: 's' + i, taskId: 'u1', value: 'v' + i }))
  const fake = makeFake({ tasks: [T({ id: 'u1', title: 'Entregar OS 90' })], suggestions })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  expect(await ui.findAll({ type: 'Button', text: 'Aceitar' })).toHaveLength(8)
  expect(await ui.find({ type: 'Text', text: '+3 no app' })).toBeDefined()
  await ui.unmount()
})

test('a failed PATCH shows a toast and keeps the row', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  const obs = observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  fake.writeStatus = 500 // writes fail from now on, reads stay ok
  await ui.press({ key: 'ok-s1' })
  expect(patchesSug(fake).length).toBe(1)
  expect(obs.toasts).toEqual(['Falha: erro do servidor'])
  expect(await ui.find({ key: 'ok-s1' })).toBeDefined()
  await ui.unmount()
})

test('write safety: a suggestion decided elsewhere is not PATCHed (the pane refreshes first)', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  const obs = observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  fake.suggestions = [] // decided in the app after the pane was drawn
  await ui.press({ key: 'ok-s1' })
  expect(patchesSug(fake)).toEqual([])
  expect(obs.toasts).toEqual(['Sugestao ja decidida ou removida.'])
  expect(await ui.find({ key: 'ok-s1' })).toBeUndefined()
  await ui.unmount()
})

test('write safety: a press while the app is offline sends no PATCH', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  const obs = observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  fake.httpMode = '500'
  await ui.press({ key: 'no-s1' })
  expect(patchesSug(fake)).toEqual([])
  expect(obs.toasts).toEqual(['App Tarefas offline (porta 3010).'])
  await ui.unmount()
})

// ---- fix wave: writes always follow a refresh started after the user act ----

test('/feito never completes a task finished elsewhere inside the 15 s cache window', async ($, on) => {
  const fake = makeFake({ tasks: [UM()] })
  const { clock } = await start($, on, fake)
  await run($, 'tarefas')
  fake.tasks = [{ ...UM(), status: 'done' }]
  await clock.advance(5_000) // far below FRESCO_MS and the 60 s timer: only a forced refresh sees it
  const r = await run($, 'feito', '1')
  expect(r.text).toBe('Ja concluida: [financas] Entregar')
  expect(escritas(fake)).toEqual([])
})

test('/feito with an unreadable PATCH body counts as done: reply, clear the focus, refresh', async ($, on) => {
  const fake = makeFake({ tasks: [UM()], store: { focusId: 'u1' } })
  await start($, on, fake)
  fake.writeBadBody = true
  const antes = getsTarefas(fake)
  const r = await run($, 'feito')
  expect(r.text).toBe('Concluida, mas resposta inesperada. Confira no app.')
  expect(fake.calls.filter((c) => c.method === 'PATCH').length).toBe(1)
  expect(fake.storeSets[fake.storeSets.length - 1]).toEqual({ key: 'focusId', value: '' })
  expect(getsTarefas(fake)).toBeGreaterThan(antes + 1)
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
})

test('/feito without args when the focused task no longer exists says so and clears the stored focus', async ($, on) => {
  const fake = makeFake({ tasks: [UM()], store: { focusId: 'sumiu' } })
  await start($, on, fake)
  expect((await run($, 'feito')).text).toBe('Foco nao encontrado. Foco removido.')
  expect(fake.storeSets[fake.storeSets.length - 1]).toEqual({ key: 'focusId', value: '' })
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
  expect(escritas(fake)).toEqual([])
})

test('write safety: a press never reuses a background refresh that started before it', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  const obs = observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  let soltar: () => void = () => {}
  fake.gate = new Promise<void>((r) => { soltar = r })
  await $.session.start({ cwd: fake.cwd }) // starts a background refresh, not awaited
  for (let i = 0; i < 100 && fake.gate; i++) await new Promise((r) => setTimeout(r, 1))
  expect(fake.gate).toBe(null) // the background refresh took its snapshot (s1 still pending) and waits
  fake.suggestions = [] // decided elsewhere after that snapshot
  const press = ui.press({ key: 'ok-s1' })
  await new Promise((r) => setTimeout(r, 30))
  soltar()
  await press
  expect(patchesSug(fake)).toEqual([])
  expect(obs.toasts).toEqual(['Sugestao ja decidida ou removida.'])
  await ui.unmount()
})

// ---- fix wave: pane rows and PATCH outcomes ----

test('pane rows are single-line text for object values, null rationale and multi-line rationale', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [
      S({ id: 's1', taskId: 'u1', kind: 'breakdown', value: { a: 1, b: ['x'] }, rationale: null }),
      S({ id: 's2', taskId: 'u1', kind: 'deadline', value: '2026-10-10', rationale: 'linha um\n  linha dois\r\nlinha tres' }),
    ],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  expect(await ui.find({ type: 'Text', text: 'breakdown: {"a":1,"b":["x"]} - ' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'deadline: 2026-10-10 - linha um linha dois linha tres' })).toBeDefined()
  await ui.unmount()
})

test('a PATCH OK with an unreadable body is treated as applied: toast and refresh', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  const obs = observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  fake.writeBadBody = true
  await ui.press({ key: 'ok-s1' })
  expect(patchesSug(fake).length).toBe(1)
  expect(obs.toasts).toEqual(['Aplicada, mas resposta inesperada. Confira no app.'])
  expect(await ui.find({ key: 'ok-s1' })).toBeUndefined() // the refresh after the write dropped the row
  await ui.unmount()
})

test('if the refresh after a successful PATCH fails, a toast says the list did not update', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  const obs = observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  fake.afterWrite = () => { fake.httpMode = '500' } // the app goes away right after accepting the write
  await ui.press({ key: 'ok-s1' })
  expect(patchesSug(fake).length).toBe(1)
  expect(obs.toasts).toEqual(['Decisao aplicada, mas a lista nao atualizou.'])
  await ui.unmount()
})

test('a double press on the same suggestion sends exactly one PATCH', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  await Promise.all([ui.press({ key: 'ok-s1' }), ui.press({ key: 'ok-s1' })])
  const ps = patchesSug(fake)
  expect(ps.length).toBe(1)
  expect(ps[0].path).toBe('/api/suggestions/s1')
  await ui.unmount()
})

test('presses on two different rows send one PATCH each with the right ids', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' }), T({ id: 'u2', title: 'Outra tarefa' })],
    suggestions: [S({ id: 's1', taskId: 'u1' }), S({ id: 's2', taskId: 'u2', kind: 'plannedFor', value: '2026-10-08' })],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  await Promise.all([ui.press({ key: 'ok-s1' }), ui.press({ key: 'no-s2' })])
  const ps = patchesSug(fake).map((c) => c.path + ' ' + JSON.stringify(c.body)).sort()
  expect(ps).toEqual(['/api/suggestions/s1 {"accept":true}', '/api/suggestions/s2 {"accept":false}'])
  await ui.unmount()
})

// ---- final fix wave: writes need the app online, 5 s http timeout, review adjustments ----

const OFFLINE = 'App Tarefas offline (porta 3010).'

test('tasks fine and suggestions failing: the band keeps the task counts and /feito works on the fresh data', async ($, on) => {
  const fake = makeFake({ tasks: [UM()], suggestionsFail: true })
  await start($, on, fake)
  const ui = await montarBanda($)
  expect(await ui.find({ type: 'Text', text: 'tarefas | hoje 0 | prazos<=3d 1 | proximo: [financas] Entregar (07/10)' })).toBeDefined()
  await run($, 'tarefas')
  expect((await run($, 'feito', '1')).text).toBe('Concluida: [financas] Entregar')
  expect(fake.calls.filter((c) => c.method === 'PATCH').length).toBe(1)
  expect((await run($, 'sugestoes')).text).toBe(OFFLINE) // no verdict on suggestions without a successful fetch
  await ui.unmount()
})

test('tasks failing after an earlier success: /feito sends no PATCH and replies offline (focus and number)', async ($, on) => {
  const fake = makeFake({ tasks: [UM()] })
  await start($, on, fake)
  await run($, 'tarefas')
  await run($, 'foco', '1')
  fake.httpMode = '500' // the old snapshot (task still todo) stays in the cache
  expect((await run($, 'feito')).text).toBe(OFFLINE)
  expect((await run($, 'feito', '1')).text).toBe(OFFLINE)
  expect(escritas(fake)).toEqual([])
  fake.httpMode = 'ok'
  expect((await run($, 'foco')).text).toBe('Foco: [financas] Entregar (07/10)') // the focus was kept
})

test('/tarefa while offline sends no POST and replies offline', async ($, on) => {
  const fake = makeFake({ httpMode: '500' })
  await start($, on, fake)
  expect((await run($, 'tarefa', 'Algo')).text).toBe(OFFLINE)
  expect(escritas(fake)).toEqual([])
})

test('a hung app: /feito sends no PATCH and replies offline after the 5 s timeout', async ($, on) => {
  const fake = makeFake({ tasks: [UM()] })
  const { clock } = await start($, on, fake)
  await run($, 'tarefas')
  fake.hang = true
  const p = run($, 'feito', '1')
  for (let i = 0; i < 20; i++) await new Promise((r) => setTimeout(r, 1))
  await clock.advance(5_000)
  expect((await p).text).toBe(OFFLINE)
  expect(escritas(fake)).toEqual([])
})

test('pane press with the suggestions endpoint failing sends no PATCH and toasts offline', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  const obs = observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  fake.suggestionsFail = true
  await ui.press({ key: 'ok-s1' })
  expect(patchesSug(fake)).toEqual([])
  expect(obs.toasts).toEqual([OFFLINE])
  await ui.unmount()
})

test('a toast that rejects does not break the pane press', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [S({ id: 's1', taskId: 'u1' })],
  })
  on('ui.toast', async () => ({ deny: 'toast indisponivel' }))
  await start($, on, fake)
  const ui = await montarPane($)
  fake.httpMode = '500'
  await ui.press({ key: 'ok-s1' })
  expect(patchesSug(fake)).toEqual([])
  await ui.unmount()
})

test('/foco on a task of another workspace is refused without revealing it (number and id)', async ($, on) => {
  const fake = makeFake({ tasks: [T({ id: 'p1', title: 'Segredo do produtos', workspace: 'produtos', plannedFor: '2026-10-06' })] })
  await start($, on, fake)
  const recusa = 'Alvo de outro workspace. Rode /foco dentro da pasta desse workspace.'
  expect((await run($, 'foco', 'p1')).text).toBe(recusa)
  await run($, 'tarefas', 'todas')
  expect((await run($, 'foco', '1')).text).toBe(recusa)
  expect(fake.storeSets).toEqual([])
  expect((await run($, 'foco')).text).toBe('Sem foco. Use /tarefas e depois /foco <n>.')
})

test('a double /feito sends one PATCH and answers "Ja em andamento." to the second', async ($, on) => {
  const fake = makeFake({ tasks: [UM()] })
  await start($, on, fake)
  await run($, 'tarefas')
  const [a, b] = await Promise.all([run($, 'feito', '1'), run($, 'feito', '1')])
  expect(fake.calls.filter((c) => c.method === 'PATCH').length).toBe(1)
  expect([a.text, b.text]).toEqual(['Concluida: [financas] Entregar', 'Ja em andamento.'])
})

test('/tarefas outside a workspace clears the list, so /feito <n> does not act', async ($, on) => {
  const fake = makeFake({ tasks: [UM()] })
  const { clock } = await start($, on, fake)
  expect((await run($, 'tarefas')).text).toBe('1. [financas] Entregar (07/10)')
  fake.cwd = 'C:\\outra'
  await clock.advance(60_000)
  expect((await run($, 'tarefas')).text).toBe('Fora de um workspace. Use /tarefas todas para listar todos.')
  expect((await run($, 'feito', '1')).text).toBe('Alvo invalido. Rode /tarefas e use o numero da lista.')
  expect(escritas(fake)).toEqual([])
})

test('pane: newTask shows "(nova tarefa)" and a long value with the workspace visible', async ($, on) => {
  const valor = JSON.stringify({ title: 'T'.repeat(70), workspace: 'produtos' })
  expect(valor.length).toBeGreaterThan(60)
  expect(valor.length).toBeLessThan(140)
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Outra' })],
    suggestions: [S({ id: 's1', taskId: null, kind: 'newTask', value: valor, rationale: 'motivo' })],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  expect(await ui.find({ type: 'Text', text: '(nova tarefa)' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'newTask: ' + valor + ' - motivo' })).toBeDefined()
  await ui.unmount()
})

test('pane: kinds whose value is an opaque id are marked "(id)"', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar OS 90' })],
    suggestions: [
      S({ id: 's1', taskId: 'u1', kind: 'dependsOn', value: 'abc123', rationale: 'depende' }),
      S({ id: 's2', taskId: 'u1', kind: 'parent', value: 'p9', rationale: 'filha' }),
      S({ id: 's3', taskId: 'u1', kind: 'linkGoal', value: 'g7', rationale: 'meta' }),
    ],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  expect(await ui.find({ type: 'Text', text: 'dependsOn: abc123 (id) - depende' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'parent: p9 (id) - filha' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'linkGoal: g7 (id) - meta' })).toBeDefined()
  await ui.unmount()
})

test('a hostile title and rationale never put control characters in the pane tree', async ($, on) => {
  const fake = makeFake({
    tasks: [T({ id: 'u1', title: 'Entregar \x1b[31mX\x00Y' })],
    suggestions: [S({ id: 's1', taskId: 'u1', value: 'v\x07w', rationale: 'a\x1b[0m\x85b' })],
  })
  observar(on)
  await start($, on, fake)
  const ui = await montarPane($)
  expect(await ui.find({ type: 'Text', text: '[financas] Entregar [31mX Y' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'deadline: v w - a [0m b' })).toBeDefined()
  await ui.unmount()
})
