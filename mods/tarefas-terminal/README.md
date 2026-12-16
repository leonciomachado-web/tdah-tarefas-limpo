# tarefas-terminal

Claude Code mod for the Tarefas app. Needs Claude Code v2.1.287 or later and the app running on port 3010.

## What it does

- Side board "Tarefas" (a pane, same style as the usage-limits mod), opened at session start: counts (hoje, prazos<=3d, sugestoes), the focus, and the numbered tasks of the session's workspace (red = overdue, yellow = due within 3 days). Outside a workspace it shows counts only. A pane is drawn from 144 columns; below that the band below is shown instead.
- Band above the prompt (fallback while the board is not drawn): `tarefas | hoje N | prazos<=3d M | sugestoes K | proximo: [ws] titulo (dd/mm) | foco: titulo`. The `prazos`, `sugestoes`, `proximo` and `foco` parts only appear when they apply. Red when any deadline is within 3 days or overdue, dim otherwise. Offline it shows `tarefas: app offline (porta 3010)`. Refreshes every 60 s, after each turn and on session start.
- `/tarefas` lists today's and urgent tasks of the session's workspace, numbered (max 9, urgent first). `/tarefas todas` lists every workspace. Outside a workspace, `/tarefas` asks for `todas`.
- `/foco [n|id|limpar]` with no argument shows the focus; `n` is the number from the last `/tarefas`; `id` is a task id; `limpar` removes it. The focus is kept across sessions. Refuses done and recurring tasks.
- `/feito [n]` completes the focus task, or task number n from the last `/tarefas`.
- `/tarefa <texto> [#workspace] [!DD/MM] [~30m|~2h] [@hoje|@amanha]` creates a task. Without `#workspace` it uses the workspace of the session folder (`E:\work\<workspace>\...`); outside a workspace it refuses and lists the valid ones. `!DD/MM` picks the next such date (next year if already past).
- `/sugestoes` opens a pane to accept (Aceitar) or discard (Descartar) pending suggestions, all workspaces, up to 8 rows (then `+N no app`). Escape closes it.

All commands answer immediately, even while Claude is working (`immediate: true`).

Notes:

- The focus id lives in memory per session; it is restored from the store at session start. A `/foco` in one session therefore reaches another session only after that one restarts.
- Error text from the app (for example `Falha ao criar: ...`) is shown as the app sent it and can contain accents; the mod's own text is ASCII.
- The `/tarefa` parser is a subset of the app's quick-add: unknown `@words` stay in the title and there is no chrono-node (natural dates). Only `#workspace`, `~30m|~2h`, `!DD/MM` and `@hoje|@amanha` are understood.
- In the pane, a `newTask` suggestion shows `(nova tarefa)` and a longer value (title and workspace inside the JSON); `dependsOn`, `parent` and `linkGoal` values are ids and are marked `(id)`.

### Isolation rule

Counts in the band are global. Task titles are shown only for the workspace of the session folder. A focus from another workspace shows as `foco: outro workspace`. The `/sugestoes` pane is the one exception: acting on a suggestion is an explicit act, so it lists every workspace.

Exceptions, all explicit: `/tarefas todas`, `/foco <id>` and `/feito <id>` echo the `[ws] title` of a task the user chose. `/foco <n|id>` refuses a task of another workspace (`Alvo de outro workspace...`); `/feito <n>` stays allowed for any listed task. Command replies enter the conversation and Claude reads them, so `/tarefas todas` puts the titles of every workspace into that session's context and transcript. This is a display rule, not a context rule. Titles may come from email: treat them as untrusted text. Control characters in titles and rationales are replaced by spaces before anything is drawn (Claude Code refuses a whole tree that holds one).

### Write guards

- Before any write (`/feito`, pane buttons) the mod forces a fresh refresh, so it decides from data fetched after the keypress, not from a cache.
- `online` means the tasks fetch of the latest refresh succeeded. Writes (`/feito`, `/tarefa`, pane buttons) are refused with `App Tarefas offline (porta 3010).` when it did not, because the cache would be an old snapshot. A failing `/api/suggestions` alone only empties the suggestions list (band and tasks keep working); the pane buttons and `/sugestoes` then answer offline, because without that fetch the mod cannot tell what is still pending.
- Every http request has a 5 s timeout; a hung app counts as offline and frees the refresh.
- A second `/feito` on the same task while the first is running answers `Ja em andamento.` and sends no second PATCH.
- Never re-completes a task that is already done (`Ja concluida`), and refuses recurring tasks (`/feito` would end the recurrence; complete those in the app).
- `/tarefa` refuses invalid dates (`!31/02`), unknown workspaces and an empty title.
- The pane never PATCHes a suggestion the app no longer lists as pending, never writes while offline, and ignores a second press on the same row while one is in flight.
- If the app answers OK with an unreadable body, the mod says so (`resposta inesperada. Confira no app.`) instead of reporting a failure.

### App offline

The band shows the offline line. `/tarefas`, `/sugestoes`, `/feito` and `/tarefa` answer `App Tarefas offline (porta 3010).` and the pane buttons toast it; nothing is written. (`/tarefa` goes by the state of the last refresh, at most 15 s old.) When the app returns, the next refresh (60 s, or the next command if the cache is older than 15 s) brings everything back.

## Use

One session: `claude --plugin-dir E:\work\produtos\tarefas\mods\tarefas-terminal`
Every session (edits user settings, ask first): set `CLAUDE_CODE_PLUGIN_DIRS` to that path in the `env` block of the user `settings.json`.

## Security

A mod is not sandboxed and runs with your permissions. This one only calls `http://127.0.0.1:3010`, never opens `tarefas.db`, and its calls are listed by `claude plugin validate ./mods/tarefas-terminal`. It sends `Origin: http://127.0.0.1:3010` on every request so the app's CSRF guard (`lib/originGuard.ts`) accepts it.
`--safe-mode` disables it; `"disableAllHooks": true` disables it together with every other hook.

## Develop

- `claude plugin test` (from this folder) runs `tests/`.
- `claude plugin validate .` checks the manifest and the `calls:` list.
- Every `$` call must stay in `hooks/register.js`; `hooks/lib.js` is pure.
- Edits to `register.js` hot-reload in a session started with `--plugin-dir`.
- Run `claude -p "/cmd"` from PowerShell, not Git Bash (Git Bash rewrites the leading slash into a path).

## Verified API shapes

All observed on Claude Code 2.1.292 (Windows), by a non-interactive spike plus the test harness. Nothing here comes from memory of the docs.

- `$.session.cwd()` is an async function returning an absolute path string (`E:\work\produtos\tarefas`).
- `$.clock.now()` is an async function returning epoch milliseconds (a number).
- `$.http.fetch(url, init?)` (event args `{ url, init? }`) resolves to `{ status, ok, headers, text }`; header names are lower-cased. `init` accepts `method`, `headers`, `body`.
- CSRF guard: PATCH with `Origin: http://127.0.0.1:3010` reached the app (400, Prisma error on a nonexistent id, nothing written); PATCH without `Origin` got 403.
- `$.store.get` takes `{ key }`; `$.store.set` takes `{ key, value }`.
- Hooks have the signature `($, e, next)` and answer `{ value }` (or `{ deny }`) for op events. A hook that throws is skipped by the engine, it does not reject the caller; only `{ deny }` makes `$.store.set` reject.
- Test harness: `mock.clock` and `mock.store` are in-memory; one `session.start` per test (a second start in the same test is not supported); a fresh module is loaded per test. Panes can be mounted and pressed with `$.ui.mount`, `ui.find` and `ui.press({ key })`; toasts and opens are captured with `on('ui.toast')` and `on('ui.open')`.
- In `-p` mode a command's reply is printed prefixed with `tarefas-terminal: `.

## Manual smoke checklist (owner)

No subagent could do these: they need an interactive session or write to the real app. The real app currently has zero suggestions. Start every session with `claude --plugin-dir E:\work\produtos\tarefas\mods\tarefas-terminal` and the app running on 3010.

1. Band. Open a session in `E:\work\financas`. After the first turn the band appears above the prompt as `tarefas | hoje N | ...`. If any task has a deadline within 3 days (or overdue) the band is red and shows `prazos<=3d M`.
2. Offline and back. Stop the app: within 60 s (or after the next turn) the band reads `tarefas: app offline (porta 3010)`. Start the app: the band returns to the full format within 60 s.
3. Isolation. Open a session in `E:\work\produtos`, then another in `E:\work\_sistema`. Counts show, but no `proximo:` title from a workspace other than the session's (in `_sistema`, which is not a workspace, no title at all). `/tarefas` there answers `Fora de um workspace. Use /tarefas todas para listar todos.`
4. Create and complete. In `E:\work\produtos` run `/tarefa teste mod terminal ~5m @hoje`. Expected: `Criada: [produtos] teste mod terminal (<id>)`, and the task is visible in the app. Run `/tarefas`: it is listed, numbered. Run `/foco 1` (use its number): `Foco: [produtos] teste mod terminal`, and the band shows `foco: teste mod terminal`. Run `/feito`: `Concluida: [produtos] teste mod terminal`, the focus clears and the app shows it done. Then delete the junk row in the app's History if you want.
5. Immediate commands. Send Claude a long request (for example "explain this repo in detail") and, while it is still answering, run `/tarefas`. The list must appear at once, without waiting for the answer to end.
6. Suggestions. First create a throwaway task and a suggestion for it through an MCP `propose_planned_for` call (the app has none today). Then run `/sugestoes`: the pane shows the row with Aceitar and Descartar. Press Descartar: the row disappears, and the app shows that suggestion as rejected. Escape closes the pane. With no pending suggestion, `/sugestoes` answers `Nenhuma sugestao pendente.` instead of opening the pane.
7. Accepting a suggestion. On a throwaway task, create a `propose_planned_for` suggestion through MCP, open `/sugestoes` and press Aceitar. In the app check that only that task's `plannedFor` changed (nothing else on it, no other task touched).
8. Two sessions. Run `/foco <n>` in session A, then `/feito` without argument in session B (already open). Expected: B does not know the focus and answers the usage text; it only applies after B restarts (the focus is read from the store at session start). Write the behavior actually observed here.
9. Outside a workspace. With a focus stored, run `claude -p "/feito"` from a folder that is not a workspace (for example `E:\work\_sistema`). It must refuse (`O foco e de outro workspace...`), not complete the task.
10. Before merging, run `next build` at a moment when overwriting `.next` under the live server on port 3010 is acceptable (the build replaces the files the running app serves).
