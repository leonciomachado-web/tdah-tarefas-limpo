import { expect, test } from 'claude-code/testing'
import {
  civilDate, addDays, workspaceFromCwd, parseQuick, urgentes, doDia,
  listaNumerada, linha, resolverAlvo, bandView, truncar, dataValida, texto, rotulo, limpar,
} from '../hooks/lib.js'

const T = (o: any) => ({
  id: 'a', title: 'Tarefa', workspace: 'financas', status: 'todo',
  plannedFor: null, deadline: null, deadlineTime: null, frequency: null, ...o,
})
const HOJE = '2026-10-06'

test('civilDate uses Sao Paulo time', async () => {
  // 2026-10-07T01:30Z is still 2026-10-06 in Sao Paulo (UTC-3)
  expect(civilDate(Date.parse('2026-10-07T01:30:00Z'))).toBe('2026-10-06')
})

test('addDays crosses month end', async () => {
  expect(addDays('2026-10-30', 3)).toBe('2026-11-02')
})

test('workspaceFromCwd', async () => {
  expect(workspaceFromCwd('E:\\work\\financas\\casos\\x')).toBe('financas')
  expect(workspaceFromCwd('E:\\work\\produtos\\tarefas')).toBe('produtos')
  expect(workspaceFromCwd('E:\\work\\_sistema\\rotinas')).toBe(null)
  expect(workspaceFromCwd('C:\\outra\\pasta')).toBe(null)
  expect(workspaceFromCwd(null)).toBe(null)
})

test('parseQuick reads workspace, estimate, deadline and when', async () => {
  const r = parseQuick('Revisar pedido #financas !15/10 ~2h @hoje', HOJE)
  expect(r.title).toBe('Revisar pedido')
  expect(r.workspace).toBe('financas')
  expect(r.estimateMin).toBe(120)
  expect(r.deadline).toBe('2026-10-15')
  expect(r.plannedFor).toBe(HOJE)
})

test('dataValida accepts only real calendar dates', async () => {
  expect(dataValida('2026-12-31')).toBe(true)
  expect(dataValida('2028-02-29')).toBe(true)
  expect(dataValida('2026-02-29')).toBe(false)
  expect(dataValida('2026-02-30')).toBe(false)
  expect(dataValida('2026-13-15')).toBe(false)
  expect(dataValida('2026-10-32')).toBe(false)
  expect(dataValida('lixo')).toBe(false)
})

test('parseQuick omits an impossible deadline and reports the raw token', async () => {
  const a = parseQuick('x !32/10', HOJE)
  expect(a.deadline).toBe(undefined)
  expect(a.dataInvalida).toBe('!32/10')
  expect(a.title).toBe('x')
  const b = parseQuick('x !15/13', HOJE)
  expect(b.deadline).toBe(undefined)
  expect(b.dataInvalida).toBe('!15/13')
  expect(parseQuick('x !29/02', '2027-12-01').deadline).toBe('2028-02-29')
  expect(parseQuick('x !15/10', HOJE).dataInvalida).toBe(undefined)
})

test('parseQuick rolls a past deadline to next year', async () => {
  expect(parseQuick('x !05/01', '2026-12-20').deadline).toBe('2027-01-05')
})

test('parseQuick keeps plain text as title', async () => {
  const r = parseQuick('Ligar para o cliente', HOJE)
  expect(r.title).toBe('Ligar para o cliente')
  expect(r.workspace).toBe(undefined)
})

test('urgentes: window is today+3 inclusive, excludes done and recurring', async () => {
  const tasks = [
    T({ id: '1', deadline: '2026-10-05' }),                 // overdue
    T({ id: '2', deadline: '2026-10-09' }),                 // today+3, in
    T({ id: '3', deadline: '2026-10-10' }),                 // today+4, out
    T({ id: '4', deadline: '2026-10-07', status: 'done' }), // done, out
    T({ id: '5', deadline: '2026-10-07', frequency: 'daily' }), // recurring, out
  ]
  expect(urgentes(tasks, HOJE).map((t: any) => t.id).join(',')).toBe('1,2')
})

test('doDia: planned today or overdue, or doing', async () => {
  const tasks = [
    T({ id: '1', plannedFor: HOJE }),
    T({ id: '2', plannedFor: '2026-10-01' }),
    T({ id: '3', plannedFor: '2026-10-08' }),
    T({ id: '4', status: 'doing' }),
    T({ id: '5', plannedFor: HOJE, status: 'done' }),
  ]
  expect(doDia(tasks, HOJE).map((t: any) => t.id).join(',')).toBe('1,2,4')
})

test('listaNumerada puts urgent first and does not repeat', async () => {
  const tasks = [
    T({ id: 'p', plannedFor: HOJE }),
    T({ id: 'u', deadline: '2026-10-07' }),
    T({ id: 'both', plannedFor: HOJE, deadline: '2026-10-06' }),
  ]
  expect(listaNumerada(tasks, HOJE, null).map((t: any) => t.id).join(',')).toBe('both,u,p')
})

test('linha labels overdue, today and future deadlines', async () => {
  expect(linha(T({ title: 'A', deadline: '2026-10-05' }), HOJE)).toBe('[financas] A (ATRASADA 05/10)')
  expect(linha(T({ title: 'A', deadline: HOJE, deadlineTime: '23:59' }), HOJE)).toBe('[financas] A (hoje 23:59)')
  expect(linha(T({ title: 'A', deadline: '2026-10-08' }), HOJE)).toBe('[financas] A (08/10)')
  expect(linha(T({ title: 'A' }), HOJE)).toBe('[financas] A')
})

test('resolverAlvo: number from list, task id, or null', async () => {
  const lista = [T({ id: 'x1' }), T({ id: 'x2' })]
  const tasks = [...lista, T({ id: 'zz9' })]
  expect(resolverAlvo('2', lista, tasks)).toBe('x2')
  expect(resolverAlvo('zz9', lista, tasks)).toBe('zz9')
  expect(resolverAlvo('7', lista, tasks)).toBe(null)
  expect(resolverAlvo('', lista, tasks)).toBe(null)
})

test('bandView: offline, empty and busy states', async () => {
  const base = { tasks: [], suggestions: [], ws: null, today: HOJE, focus: null }
  expect(bandView({ ...base, online: false }).text).toBe('tarefas: app offline (porta 3010)')
  expect(bandView({ ...base, online: true }).text).toBe('tarefas | hoje 0')
  const busy = bandView({
    ...base, online: true, ws: 'financas',
    tasks: [T({ id: 'u', title: 'Entregar OS 90', deadline: '2026-10-07', deadlineTime: '23:59' })],
    suggestions: [{ id: 's' }, { id: 't' }],
    focus: T({ title: 'Foco aqui' }),
  })
  expect(busy.urgent).toBe(true)
  expect(busy.text).toBe('tarefas | hoje 0 | prazos<=3d 1 | sugestoes 2 | proximo: [financas] Entregar OS 90 (07/10) | foco: Foco aqui')
})

test('bandView isolation: no title outside a workspace, other-workspace focus is masked', async () => {
  const tasks = [T({ id: 'u', title: 'Segredo do caso', workspace: 'financas', deadline: '2026-10-07' })]
  const base = { online: true, tasks, suggestions: [], today: HOJE }
  // outside any workspace: counts yes, title no
  const fora = bandView({ ...base, ws: null, focus: null })
  expect(fora.text).toBe('tarefas | hoje 0 | prazos<=3d 1')
  expect(fora.urgent).toBe(true)
  // session in another workspace: title of financas must not appear
  const outro = bandView({ ...base, ws: 'produtos', focus: tasks[0] })
  expect(outro.text).toBe('tarefas | hoje 0 | prazos<=3d 1 | foco: outro workspace')
})

test('listaNumerada filters by workspace unless ws is null', async () => {
  const tasks = [
    T({ id: 'j', workspace: 'financas', plannedFor: HOJE }),
    T({ id: 'p', workspace: 'produtos', plannedFor: HOJE }),
  ]
  expect(listaNumerada(tasks, HOJE, 'financas').map((t: any) => t.id).join(',')).toBe('j')
  expect(listaNumerada(tasks, HOJE, null).map((t: any) => t.id).join(',')).toBe('j,p')
})

test('truncar', async () => {
  expect(truncar('abcdef', 4)).toBe('abc~')
  expect(truncar('abc', 4)).toBe('abc')
})

test('doDia mirrors belongsInHoje: plannedFor wins over status', async () => {
  const tasks = [
    T({ id: 'f', status: 'doing', plannedFor: '2026-10-08' }),
    T({ id: 'n', status: 'doing', plannedFor: null }),
    T({ id: 't', status: 'todo', plannedFor: HOJE }),
  ]
  expect(doDia(tasks, HOJE).map((t: any) => t.id).join(',')).toBe('n,t')
})

test('workspaceFromCwd anchors work right after the drive', async () => {
  expect(workspaceFromCwd('C:\\Users\\work\\financas')).toBe(null)
  expect(workspaceFromCwd('E:\\work\\financas\\x')).toBe('financas')
  expect(workspaceFromCwd('/e/work/produtos/x')).toBe('produtos')
})

test('parseQuick accepts @amanha with and without accent', async () => {
  const a = parseQuick('Ligar @amanhã', HOJE)
  expect(a.plannedFor).toBe('2026-10-07')
  expect(a.title).toBe('Ligar')
  const b = parseQuick('Ligar @amanha', HOJE)
  expect(b.plannedFor).toBe('2026-10-07')
  expect(b.title).toBe('Ligar')
})

test('parseQuick estimate units and same-day deadline', async () => {
  expect(parseQuick('x ~30m', HOJE).estimateMin).toBe(30)
  expect(parseQuick('x ~30min', HOJE).estimateMin).toBe(30)
  expect(parseQuick('x !06/10', HOJE).deadline).toBe('2026-10-06')
})

test('urgentes orders same-day deadlines by time, null time last', async () => {
  const tasks = [
    T({ id: 'n', deadline: '2026-10-07', deadlineTime: null }),
    T({ id: 'b', deadline: '2026-10-07', deadlineTime: '18:00' }),
    T({ id: 'a', deadline: '2026-10-07', deadlineTime: '09:00' }),
  ]
  expect(urgentes(tasks, HOJE).map((t: any) => t.id).join(',')).toBe('a,b,n')
})

test('listaNumerada caps at 9 items', async () => {
  const tasks = Array.from({ length: 12 }, (_, i) => T({ id: 'k' + i, plannedFor: HOJE }))
  expect(listaNumerada(tasks, HOJE, null).length).toBe(9)
})

test('resolverAlvo rejects non-positive and fractional, trims spaces', async () => {
  const lista = [T({ id: 'x1' }), T({ id: 'x2' })]
  const tasks = [...lista]
  expect(resolverAlvo('0', lista, tasks)).toBe(null)
  expect(resolverAlvo('-1', lista, tasks)).toBe(null)
  expect(resolverAlvo('1.5', lista, tasks)).toBe(null)
  expect(resolverAlvo(' 2 ', lista, tasks)).toBe('x2')
})

test('linha: deadline today without time, and title truncation', async () => {
  expect(linha(T({ title: 'A', deadline: HOJE }), HOJE)).toBe('[financas] A (hoje)')
  const longo = 'x'.repeat(50)
  expect(linha(T({ title: longo }), HOJE)).toBe('[financas] ' + 'x'.repeat(39) + '~')
})

test('texto turns any value into one line', async () => {
  expect(texto('abc')).toBe('abc')
  expect(texto(null)).toBe('')
  expect(texto(undefined)).toBe('')
  expect(texto({ a: 1, b: ['x'] })).toBe('{"a":1,"b":["x"]}')
  expect(texto(5)).toBe('5')
  expect(texto(false)).toBe('false')
  expect(texto('um\n  dois\r\n\ttres')).toBe('um dois tres')
  expect(texto({ s: 'a\nb' })).toBe('{"s":"a\\nb"}')
  const circ: any = {}
  circ.self = circ
  expect(texto(circ)).toBe('[object Object]')
})

test('rotulo formats [workspace] title', async () => {
  expect(rotulo({ workspace: 'financas', title: 'Entregar' })).toBe('[financas] Entregar')
})

const CONTROLE = /[\x00-\x08\x0b-\x1f\x7f-\x9f]/

test('limpar strips control characters and collapses whitespace', async () => {
  expect(limpar('\x1b[31mX')).toBe(' [31mX')
  expect(limpar('a\r\nb')).toBe('a b')
  expect(limpar('a\x00b')).toBe('a b')
  expect(limpar('a\x85b')).toBe('a b')
  expect(limpar('a\x7fb\x9fc')).toBe('a b c')
  expect(limpar('um\n  dois\ttres')).toBe('um dois tres')
  expect(limpar('limpo')).toBe('limpo')
  for (const s of ['\x1b[31mX', 'a\r\nb', 'a\x00b', 'a\x85b', '\x07\x08\x0b\x0c']) expect(CONTROLE.test(limpar(s))).toBe(false)
})

test('truncar, texto, rotulo and linha inherit the control character cleaning', async () => {
  expect(truncar('a\x1bb\r\nc', 40)).toBe('a b c')
  expect(CONTROLE.test(truncar('\x00\x1b[31m' + 'x'.repeat(100), 40))).toBe(false)
  expect(texto('a\x1b[0mb')).toBe('a [0mb')
  expect(texto({ s: 'a\x00b' })).toBe('{"s":"a\\u0000b"}')
  expect(rotulo({ workspace: 'financas', title: 'T\x1b[31mX\x00' })).toBe('[financas] T [31mX ')
  expect(CONTROLE.test(linha(T({ title: 'T\x1bX\x85' }), HOJE))).toBe(false)
})
