import { expect, test, mock } from 'claude-code/testing'
import { bandView } from '../hooks/lib.js'
import { installStubs, makeFake } from './stubs'
import type { Fake } from './stubs'

const PROPS: any = { hasSurvey: false, isWorking: false, maxRows: 5, bodyColumns: 120 }

const urgente = {
  id: 'u1', title: 'Entregar relatório X', workspace: 'financas', status: 'todo',
  plannedFor: null, deadline: '2026-10-08', deadlineTime: null, frequency: null,
}

// Order independence: register.js keeps a module-level cache. Every test therefore runs through
// start(), which begins a session and lets the first refresh settle. A successful refresh overwrites
// the whole cache (tasks, suggestions, ws, today, at); a failed one forces online:false, and the band
// then renders only the offline line, whatever stale data is left. So no test reads state left by
// another one. Verified by running the file in reverse order and each test alone (see task-3-report.md).
async function start($: any, on: any, fake: Fake) {
  const clock = mock.clock(on, { now: fake.nowMs })
  mock.store(on)
  installStubs(on, fake)
  await $.session.start({ cwd: fake.cwd })
  await clock.settle()
  const ui = await $.ui.mount({
    plugin: 'tarefas-terminal', surface: 'terminal', component: 'AbovePrompt', props: PROPS,
  })
  return { ui, clock }
}

function soGet(fake: Fake) {
  expect(fake.calls.length).toBeGreaterThan(0)
  for (const c of fake.calls) expect(c.method).toBe('GET')
}

test('band shows the urgent financas task in red above the prompt', async ($, on) => {
  const fake = makeFake({ tasks: [urgente] })
  const { ui } = await start($, on, fake)
  const esperado = bandView({
    online: true, tasks: [urgente], suggestions: [], ws: 'financas', today: '2026-10-06', focus: null,
  })
  expect(esperado.urgent).toBe(true)
  const linha = await ui.find({ type: 'Text', text: esperado.text })
  expect(linha).toBeDefined()
  expect(linha?.props.color).toBe('red')
  soGet(fake)
  await ui.unmount()
})

test('band keeps the core output alongside (AbovePrompt sharing)', async ($, on) => {
  const fake = makeFake({ tasks: [urgente] })
  const { ui } = await start($, on, fake)
  expect(await ui.find({ type: 'Text', text: 'core' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'tarefas | hoje 0 | prazos<=3d 1' })).toBeDefined()
  soGet(fake)
  await ui.unmount()
})

test('offline: HTTP 500 shows the offline line, not red', async ($, on) => {
  const fake = makeFake({ tasks: [urgente], httpMode: '500' })
  const { ui } = await start($, on, fake)
  const linha = await ui.find({ type: 'Text', text: 'tarefas: app offline (porta 3010)' })
  expect(linha).toBeDefined()
  expect(linha?.text).toBe('tarefas: app offline (porta 3010)')
  expect(linha?.props.color).not.toBe('red')
  expect(await ui.find({ type: 'Text', text: 'Entregar' })).toBeUndefined()
  soGet(fake)
  await ui.unmount()
})

test('offline: failing fetch shows the offline line, not red', async ($, on) => {
  const fake = makeFake({ tasks: [urgente], httpMode: 'throw' })
  const { ui } = await start($, on, fake)
  const linha = await ui.find({ type: 'Text', text: 'tarefas: app offline (porta 3010)' })
  expect(linha?.text).toBe('tarefas: app offline (porta 3010)')
  expect(linha?.props.color).not.toBe('red')
  soGet(fake)
  await ui.unmount()
})

test('offline: 200 with a non-JSON body counts as offline', async ($, on) => {
  const fake = makeFake({ tasks: [urgente], httpMode: 'badjson' })
  const { ui } = await start($, on, fake)
  const linha = await ui.find({ type: 'Text', text: 'tarefas: app offline (porta 3010)' })
  expect(linha?.text).toBe('tarefas: app offline (porta 3010)')
  expect(linha?.props.color).not.toBe('red')
  soGet(fake)
  await ui.unmount()
})

test('isolation: cwd outside a workspace shows counts but no task title', async ($, on) => {
  const fake = makeFake({ tasks: [urgente], cwd: 'C:\\outra' })
  const { ui } = await start($, on, fake)
  const linha = await ui.find({ type: 'Text', text: 'tarefas | hoje 0 | prazos<=3d 1' })
  expect(linha).toBeDefined()
  expect(linha?.text).toBe('tarefas | hoje 0 | prazos<=3d 1')
  expect(await ui.find({ type: 'Text', text: 'Entregar' })).toBeUndefined()
  soGet(fake)
  await ui.unmount()
})

test('a second session.start does not create a second timer', async ($, on) => {
  const fake = makeFake({ tasks: [urgente] })
  const clock = mock.clock(on, { now: fake.nowMs })
  mock.store(on)
  installStubs(on, fake)
  await $.session.start({ cwd: fake.cwd })
  await $.session.start({ cwd: fake.cwd })
  await clock.settle()
  const antes = fake.calls.length
  await clock.advance(60_000)
  // one 60s tick = one refresh = 2 GETs (a second timer would double it)
  expect(fake.calls.length - antes).toBe(2)
  soGet(fake)
})

test('a hostile title never puts control characters in the band text', async ($, on) => {
  const hostil = { ...urgente, title: 'Entregar \x1b[31mX\x00Y\r\nZ' }
  const fake = makeFake({ tasks: [hostil] })
  const { ui } = await start($, on, fake)
  const linha = await ui.find({ type: 'Text', text: 'tarefas | hoje 0 | prazos<=3d 1 | proximo: [financas] Entregar [31mX Y Z (08/10)' })
  expect(linha).toBeDefined()
  expect(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/.test(linha?.text ?? '')).toBe(false)
  await ui.unmount()
})

test('a hung request times out after 5 s: band offline, next refresh possible', async ($, on) => {
  const fake = makeFake({ tasks: [urgente] })
  const { ui, clock } = await start($, on, fake)
  expect(await ui.find({ type: 'Text', text: 'tarefas | hoje 0 | prazos<=3d 1 | proximo: [financas] Entregar relatório X (08/10)' })).toBeDefined()
  fake.hang = true
  await clock.advance(60_000) // the timer tick starts a refresh whose fetches never answer
  await clock.advance(5_000)
  await clock.settle()
  expect(await ui.find({ type: 'Text', text: 'tarefas: app offline (porta 3010)' })).toBeDefined()
  fake.hang = false
  await clock.advance(60_000) // the in-flight slot was released: the next tick refreshes
  await clock.settle()
  expect(await ui.find({ type: 'Text', text: 'tarefas | hoje 0 | prazos<=3d 1 | proximo: [financas] Entregar relatório X (08/10)' })).toBeDefined()
  await ui.unmount()
})

// ---- side board (Pane 'tarefas-quadro'), same style as the usage-limits mod ----

const PANE_PROPS: any = { title: 'Tarefas', isFocused: false, bodyColumns: 40, placement: 'dock' }

async function startQuadro($: any, on: any, fake: Fake) {
  const clock = mock.clock(on, { now: fake.nowMs })
  mock.store(on)
  installStubs(on, fake)
  const opens: any[] = []
  on('ui.open', async (_$: any, e: any) => { opens.push(e); return { value: { isPlaced: true } } })
  await $.session.start({ cwd: fake.cwd })
  await clock.settle()
  const ui = await $.ui.mount({
    plugin: 'tarefas-terminal', surface: 'terminal', component: 'Pane', requestId: 'tarefas-quadro', props: PANE_PROPS,
  })
  return { ui, opens }
}

test('board opens at session start and lists the counts and the workspace task in red/yellow', async ($, on) => {
  const fake = makeFake({ tasks: [urgente] })
  const { ui, opens } = await startQuadro($, on, fake)
  expect(opens.map((o) => o.id)).toEqual(['tarefas-quadro'])
  expect(await ui.find({ type: 'Text', text: 'Hoje 0' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'Prazos ate 3 dias: 1' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'Sugestoes: 0' })).toBeDefined()
  const linha = await ui.find({ type: 'Text', text: '1. [financas] Entregar relatório X (08/10)' })
  expect(linha).toBeDefined()
  expect(linha?.props.color).toBe('yellow')
  soGet(fake)
  await ui.unmount()
})

test('board isolation: outside a workspace only counts, no task title', async ($, on) => {
  const fake = makeFake({ tasks: [urgente], cwd: 'C:\outra' })
  const { ui } = await startQuadro($, on, fake)
  expect(await ui.find({ type: 'Text', text: 'Prazos ate 3 dias: 1' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: 'Fora de um workspace: so contagens.' })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: '1. [financas] Entregar relatório X (08/10)' })).toBeUndefined()
  await ui.unmount()
})

test('board offline: shows the offline line', async ($, on) => {
  const fake = makeFake({ tasks: [urgente], httpMode: '500' })
  const { ui } = await startQuadro($, on, fake)
  expect(await ui.find({ type: 'Text', text: 'App offline (porta 3010)' })).toBeDefined()
  await ui.unmount()
})
