export interface Fake {
  tasks: any[]
  suggestions: any[]
  calls: { method: string; path: string; body: any }[]
  cwd: string
  nowMs: number
  // 'ok' answers the routes; '500' answers every call with HTTP 500; 'throw' makes the fetch itself fail; 'badjson' answers 200 with a non-JSON body
  httpMode: 'ok' | '500' | 'throw' | 'badjson'
  // When set, every non-GET call answers this HTTP status with { error: 'erro do servidor' } (reads stay ok)
  writeStatus: number | null
  // GET /api/suggestions answers HTTP 500 (everything else stays ok)
  suggestionsFail: boolean
  // Every http.fetch never answers (a hung app)
  hang: boolean
  // POST answers 201 with a body that has no `task`
  postSemTask: boolean
  // Every non-GET call is applied but answers 200 with a non-JSON body (the write most likely happened)
  writeBadBody: boolean
  // Runs right after a non-GET call was applied (lets a test change the fake once a write landed)
  afterWrite: (() => void) | null
  // One-shot: the next GET /api/suggestions takes its snapshot, then waits for this promise before answering
  gate: Promise<void> | null
  // Host-side stubs used by installHost: store contents, recorded store.set calls, registered commands
  store: Record<string, string>
  storeSets: { key: string; value: string }[]
  failStoreSet: boolean
  registered: any[]
  failRegister: string[]
}

export function makeFake(over: Partial<Fake> = {}): Fake {
  return {
    tasks: [],
    suggestions: [],
    calls: [],
    cwd: 'E:\\work\\financas\\casos\\x',
    nowMs: Date.parse('2026-10-06T15:00:00Z'),
    httpMode: 'ok',
    writeStatus: null,
    suggestionsFail: false,
    hang: false,
    postSemTask: false,
    writeBadBody: false,
    afterWrite: null,
    gate: null,
    store: {},
    storeSets: [],
    failStoreSet: false,
    registered: [],
    failRegister: [],
    ...over,
  }
}

// Hooks sit beneath the plugin and answer with { value }.
// Clock comes from mock.clock (claude-code/testing); band.test.ts uses mock.store, commands tests use installHost.
export function installStubs(on: (event: any, fn: (...a: any[]) => any) => void, fake: Fake) {
  on('session.cwd', async () => ({ value: fake.cwd }))
  on('ui.render', async ($: any, e: any) => $.ui.resolve(e).Text({ children: ['core'] }))
  on('session.start', async ($: any, e: any) => ({ cwd: e.cwd }))
  on('http.fetch', async ($: any, e: any) => {
    const url = new URL(e.url)
    const method = (e.init?.method ?? 'GET').toUpperCase()
    const body = e.init?.body ? JSON.parse(e.init.body) : undefined
    fake.calls.push({ method, path: url.pathname, body })
    if (fake.hang) await new Promise(() => {})
    if (fake.httpMode === 'throw') throw new Error('ECONNREFUSED')
    if (fake.httpMode === '500') return { value: { status: 500, ok: false, headers: {}, text: JSON.stringify({ error: 'boom' }) } }
    if (fake.httpMode === 'badjson') return { value: { status: 200, ok: true, headers: {}, text: '<html>nope</html>' } }
    const reply = (status: number, data: unknown) => ({ value: {
      status, ok: status >= 200 && status < 300, headers: {}, text: JSON.stringify(data),
    } })
    if (method !== 'GET' && fake.writeStatus) return reply(fake.writeStatus, { error: 'erro do servidor' })
    // Applied writes answer through here: bad body or normal reply, then the afterWrite hook
    const escrita = (status: number, data: unknown) => {
      fake.afterWrite?.()
      return fake.writeBadBody ? { value: { status: 200, ok: true, headers: {}, text: '<html>nope</html>' } } : reply(status, data)
    }
    if (method === 'GET' && url.pathname === '/api/tasks') return reply(200, { tasks: fake.tasks })
    if (method === 'GET' && url.pathname === '/api/suggestions' && fake.suggestionsFail) return reply(500, { error: 'boom' })
    if (method === 'GET' && url.pathname === '/api/suggestions') {
      const snapshot = fake.suggestions.slice()
      const gate = fake.gate
      fake.gate = null
      if (gate) await gate
      return reply(200, { suggestions: snapshot })
    }
    if (method === 'POST' && url.pathname === '/api/tasks') return escrita(201, fake.postSemTask ? {} : { task: { id: 'novo1', ...body } })
    if (method === 'PATCH' && url.pathname.startsWith('/api/tasks/')) return escrita(200, { task: { id: url.pathname.split('/').pop(), ...body } })
    if (method === 'PATCH' && url.pathname.startsWith('/api/suggestions/')) {
      // A decided suggestion leaves the pending list, as in the app
      const id = decodeURIComponent(url.pathname.split('/').pop() ?? '')
      fake.suggestions = fake.suggestions.filter((s) => s.id !== id)
      return escrita(200, { resultado: 'ok' })
    }
    return reply(404, { error: 'rota nao stubada: ' + method + ' ' + url.pathname })
  })
}

// Store and command registration stubs that record what the plugin does (mock.store keeps no visible log).
// Do not combine with mock.store: a second on('store.set') would be rejected as registered twice.
export function installHost(on: (event: any, fn: (...a: any[]) => any) => void, fake: Fake) {
  on('store.get', async (_$: any, e: any) => ({ value: fake.store[e.key] }))
  on('store.set', async (_$: any, e: any) => {
    fake.storeSets.push({ key: e.key, value: e.value })
    // A thrown hook is merely skipped by the engine; { deny } is what makes the caller's promise reject
    if (fake.failStoreSet) return { deny: 'store indisponivel' }
    fake.store[e.key] = e.value
    return { value: undefined }
  })
  on('command.register', async (_$: any, e: any) => {
    if (fake.failRegister.includes(e.name)) throw new Error('nome em uso: ' + e.name)
    fake.registered.push(e)
    return { value: undefined }
  })
}
