# Tarefas

Personal, local, single-user agenda/tasks app, built because "normal"
productivity tools start from an assumption that doesn't hold for me: that
I'll remember to open the app, review the list, and plan the day on my own.
I'm ADHD; what works for me is the opposite: today's load visible right
away, task capture in 3 seconds without leaving the keyboard, and
(optionally) an AI that already suggests deadline/priority from what I
actually did, not from what I said I'd do.

If you're also ADHD and this way of organizing makes sense to you, the code
is yours, it's MIT, adapt it freely. Two things will need adjusting to run
it your way: the **workspace categories** (my life is organized into
work/clients/products/etc., yours isn't) and, if you want, the **root
folder the AI uses to auto-infer workspace**. Both live in a single file,
`lib/config.ts`; for the web app nothing else needs to change (the Rust port and the
terminal mod repeat the list).

## What it does

- **Column agenda** (day or week) with drag-and-drop between days, a fixed
  side lane for Overdue/No date/Waiting, and a per-day load gauge (planned
  minutes vs. your working-day capacity).
- **Quick capture** with a short grammar right in each column's input:
  `#workspace @when !deadline ~estimate` + title. No modal, no extra click.
- **Keyboard shortcut** `N` focuses today's capture field from anywhere on
  the screen; `Esc` blurs it.
- **Hard deadline** (`deadline`) is always visually distinct from "planned
  date" (`plannedFor`); these are different concepts by design: one is a
  rigid commitment, the other is just where you intend to work on it.

### AI layer (optional)

Everything above works 100% without any AI. If you use [Claude
Code](https://claude.com/claude-code) for work, you can turn on some extra
things, none required for the app to function:

- **Suggestions**: an MCP server (`mcp-server/`) exposes tools
  (`propose_deadline`, `propose_planned_for`, `propose_breakdown`, etc.)
  that an AI session can call to suggest a deadline/date/subtask breakdown;
  a proposal never changes the task, it only creates a suggestion you
  accept or discard (a `⟡ N` marker on the task plus a tray in the header).
  The same server also has tools that write directly (`create_task`,
  `update_task`, `complete_task`), meant for when you explicitly ask for it.
- **Auto-log**: a hook automatically records, at the end of every Claude
  Code response, a summary of what was done and in which workspace
  (inferred from the session's `cwd`), visible in the `/worklog` timeline.
  This is the raw material the AI uses to suggest genuinely relevant tasks,
  not generic ones.

- **Wrap-up skill**: at the end of a Claude Code session, `/wrap-up` records
  where you stopped, saves lasting decisions and turns loose ends into tasks
  with a deadline.
- **Claude on your phone**: a read-only connector lets Claude on the web,
  desktop and phone answer "what is planned for today?" from your own tasks.

Setup for the first three is in [Setting up the AI layer](#setting-up-the-ai-layer-optional) below.
The phone connector has its [own guide](scripts/remote-connector/README.md).

## Running it

Requirements: Node 20.9+.

First, create a file named `.env` in the repo root with this line
(`db:migrate` needs it; the path is relative to `prisma/`):

```
DATABASE_URL="file:../tarefas.db"
```

Then:

```bash
npm install
npm run db:generate
npm run db:migrate
npm run dev -- -p 3010
```

These steps run the Node version. `rust/` holds a Rust port that the
author uses; its build is not documented here yet, except for the
[phone connector](scripts/remote-connector/README.md). The workspace list is
also repeated in `rust/` and `mods/`.

(`TAREFAS_WORKSPACE_ROOT`, used by the optional AI layer, isn't read from a
`.env`; it's passed as an env var when registering the MCP server, see
[Setting up the AI layer](#setting-up-the-ai-layer-optional).)

The "open Claude on this task" button also needs `TAREFAS_WORKSPACE_ROOT`,
set for the web server (in `.env` or in the system environment). It only
opens sessions in folders under that root, and refuses when the variable is
not set.

For ongoing use (not just a first look at the repo), the recommended path
is running in production mode; it uses much less RAM and starts faster
than leaving `next dev` running all the time: `npm run build && npm run
start -- -p 3010`.

Open `http://localhost:3010`.

On Windows, after the steps above, `iniciar-so-node.bat` builds when needed,
starts the server and opens it in a real app window (Chrome/Edge `--app`,
no address bar). `iniciar.bat` is the launcher for the Rust port and does
not work on a fresh clone. There's no ready-made equivalent on Mac/Linux
yet; `npm run dev -- -p 3010` plus opening the browser works the same, just
without the dedicated window.

### Network: localhost only by default

This app **has no login system**; it's built to run alone on your own
machine (single-user, local). That's why `npm run dev`/`npm run start`
listen only on `127.0.0.1` by default: nothing on your local network
(Wi-Fi/LAN) can reach the server, even if the firewall allows the port.

If you want to subscribe to the `/api/feed.ics` feed (calendar, read-only)
from your phone over the local network, set `TAREFAS_LISTEN_LAN=1` before
starting the server. Even then, **only that route is open beyond the
machine**; everything else (creating/editing a task, opening a folder,
opening a Claude Code session) still requires the request to come from the
machine itself, checked by the real TCP connection address (not a header,
which can be spoofed). See `server.mjs` for the full code of that check.

## Configuring workspaces

Edit `lib/config.ts`:

```ts
export const WORKSPACES_CONFIG = [
  { id: "work", cor: "#7c3aed" },
  { id: "study", cor: "#059669" },
  { id: "home", cor: "#c9821f" },
] as const;
```

`id` is the value stored in `Task.workspace` (a free string, not a
database enum; changing it here doesn't need a migration) and it also
appears in the agenda's filters/tags; `cor` is the hex used to identify the
workspace visually. There's no limit on how many, and the order here is
the order they appear in the UI.

## Setting up the AI layer (optional)

### 1. Register the MCP server

```bash
claude mcp add tarefas --scope user -- npx tsx /absolute/path/to/repo/mcp-server/index.ts
```

(replace `/absolute/path/to/repo` with the actual path where you cloned
it. `--scope user` registers it for any Claude Code session, in any
project; that's what lets you create/query tasks while chatting with
Claude in any other project.)

If you want auto-log to credit a workspace automatically (instead of it
always being `null`), add the env var when registering:

```bash
claude mcp add tarefas --scope user --env TAREFAS_WORKSPACE_ROOT=/path/where/your/projects/live -- npx tsx /absolute/path/to/repo/mcp-server/index.ts
```

`TAREFAS_WORKSPACE_ROOT` is the parent folder that contains one
subfolder per workspace (e.g., if your projects live in
`~/projects/work/` and `~/projects/study/`, the root is `~/projects/`, and
the ids in `WORKSPACES_CONFIG` need to match the subfolder names).

### 2. Turn on auto-log (hook)

In your Claude Code `settings.json` (`~/.claude/settings.json`, user
scope; **not** a specific project's `.claude/settings.json`), add inside
`"hooks"`:

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Write|Edit|NotebookEdit",
        "hooks": [
          { "type": "mcp_tool", "server": "tarefas", "tool": "mark_session_dirty", "input": {}, "timeout": 5 }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "mcp_tool",
            "server": "tarefas",
            "tool": "log_work",
            "input": {
              "sessionId": "${session_id}",
              "promptId": "${prompt_id}",
              "cwd": "${cwd}",
              "summary": "${last_assistant_message}",
              "stopHookActive": "${stop_hook_active}"
            },
            "timeout": 10
          }
        ]
      }
    ]
  }
}
```

`mark_session_dirty` marks that the session did something relevant (only
fires on an actual file edit, not on every response); `log_work` records
the summary at the end of the response, only if the session was "dirty".
Without this, the rest of the app works normally; only `/worklog` stays
always empty.

### 3. Add the wrap-up skill

Copy the folder `scripts/skills/wrap-up` to `~/.claude/skills/wrap-up`. Then
type `/wrap-up` before you close a session, or just say that you are leaving.

It writes to three places: the handoff file of the folder you are in
(`_HANDOFF.md`), Claude Code's memory, and this app. It asks for one ok before
it touches your tasks; a setting at the top of the file turns that off.

## Asking Claude from your phone (optional)

The app never leaves your computer, but Claude can read your tasks through a
read-only connector: your own domain, a Cloudflare tunnel and a Google login
that accepts only you. The step-by-step guide, what leaves your computer and
what has not been tested yet are in
[scripts/remote-connector](scripts/remote-connector/README.md).

## Architecture, in 3 lines

Next.js 16 (App Router) + React 19 + Prisma/SQLite, all local; no external
server, no account, no hosting (only the optional phone connector needs them). `lib/` is the domain layer (tested, UI-independent);
`app/` is the UI (React, inline styling with a small token system in
`app/components/agendaUtils.ts`, no external CSS); `mcp-server/` exposes
the domain layer as MCP tools for AI, never skipping the validation the
HTTP API also uses.

## Tests

```bash
npm run test:unit
npx tsc --noEmit
```

`test:unit` needs Node 22.13 or newer (it uses `node:sqlite`).

## License

MIT, see [LICENSE](LICENSE).
