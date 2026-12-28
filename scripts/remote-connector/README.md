# Ask Claude about your tasks, from your phone

This folder connects the Tarefas app, which runs only on your computer, to Claude on the web,
desktop and phone. After the setup you can open Claude on your phone and ask:

> Use the Tarefas connector. What is planned for today and tomorrow?

It is **read-only**. Claude can list and read tasks and goals. It cannot create, change or
finish anything.

There is also an optional page, **off by default**, that starts a Claude Code session on your
computer from the phone. See [Start a task's session from the phone](#start-a-tasks-session-from-the-phone).

I am not a programmer. I built this with Claude Code and turned it on for my own tasks on
December 28, 2026. I would like people who know more than me to tell me what is wrong with it. See
[What I would like feedback on](#what-i-would-like-feedback-on).

## How it works

```mermaid
flowchart LR
  phone["Claude<br/>phone, web, desktop"] --> cloud["Anthropic's servers"]
  cloud -->|"https://tasks.example.com/mcp"| cf["Cloudflare"]
  cf -->|"tunnel, opened from inside"| srv["Connector on your computer<br/>127.0.0.1:3020"]
  srv -->|"read-only"| db[("tarefas.db")]
  srv -.->|"who is logging in?"| google["Google login"]
```

- Claude does not talk to your phone's network or to your computer directly. Anthropic's servers
  call a public address, so the connector needs one.
- [Cloudflare Tunnel](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/)
  gives it that address without opening any port on your router.
- The connector asks Google who you are and accepts **one** Google account, the one you choose.
- The app itself (port 3010), which has no login, is never exposed.

## Before you start

| You need | Notes |
|---|---|
| The app working on your computer | See the [main README](../../README.md). It creates `tarefas.db` |
| A Claude account | Custom connectors work on every plan. Free allows one. On Team and Enterprise, only an Owner can add it |
| A domain in Cloudflare | The free Cloudflare plan is enough, but the domain must be yours and use Cloudflare's name servers |
| A Google account | To create the login and to log in |
| Rust and `cloudflared` | Installed in the next step |
| Windows 10 or 11 | For the assistant. For Mac and Linux see [Doing it by hand](#doing-it-by-hand-mac-and-linux) |

Your computer must be **on, awake and logged in** when you ask. If it is off, Claude gets no answer.

## Setup on Windows

### 1. Install the tools

```powershell
winget install --id Rustlang.Rustup
winget install --id Cloudflare.cloudflared
```

Rust on Windows also needs Microsoft's C++ tools. If the build in the next step says
`link.exe not found`, follow
[this page of the Rust installer](https://rust-lang.github.io/rustup/installation/windows-msvc.html).

If you do not have the project yet, click **Code > Download ZIP** on its GitHub page and extract it,
or use `git clone`. Then open a new PowerShell window in that folder.

### 2. Check the workspace names, then build

The list of workspaces is compiled into the connector. If you changed `lib/config.ts`, repeat the
same names, in the same order, in `WORKSPACES` in `rust/tarefas-mcp-remoto/src/config.rs`. The
number in `[&str; 6]` is how many there are.

```powershell
cd rust\tarefas-mcp-remoto
cargo build --release
```

The first build takes a few minutes.

### 3. Create the Google login

1. Open the [Google Cloud console](https://console.cloud.google.com/auth/clients) and create a project.
2. Go to **Google Auth Platform**. If it asks for the audience, choose **External**. While the app
   is in **Testing**, add your own address as a test user.
3. **Clients > Create client > Web application**.
4. In **Authorized redirect URIs**, add this address, with your own name in place of `tasks.example.com`:

   ```
   https://tasks.example.com/oauth/google/callback
   ```

5. Copy the **client ID** and the **client secret** right away. Google shows the whole secret only
   once. Later you see just the last four characters.

Google also has a [Personal mode](https://console.cloud.google.com/auth/overview/personal), made for
apps that only you will use: only the account that created the app can log in. It looks like a
better fit than External, but I have not tried it here.

### 4. Run the assistant

Double-click `scripts\remote-connector\setup.cmd`. It asks a few questions and does the rest:

1. **This computer:** finds the program and the database, asks for the public address and which
   workspaces Claude may read. It shows the names you can use.
2. **Google:** asks for the one account that may log in, the client ID and the secret. It checks the
   secret with Google before saving it.
3. **Cloudflare:** opens the browser so you can authorize your domain, then creates the tunnel and
   the DNS record.
4. **Turning it on:** creates two scheduled tasks, one for the server and one for the tunnel, and runs five checks.
   They must all say `OK`.
5. **Claude:** opens the connectors page, and Notepad with the ID and secret that Claude needs.

You can run it again at any time: press Enter to keep each answer. It turns the connector off while
it works and on again at the end.

### 5. Add it to Claude

On the [connectors page](https://claude.ai/customize/connectors):

1. **Add > Add custom connector**.
2. URL: `https://tasks.example.com/mcp` (your address, with `/mcp` at the end).
3. Sign-in: **OAuth**. OAuth client: **Your own OAuth client**.
4. Paste the ID and secret **from Notepad**. They are not the Google ones.
5. Click **Add**, then **Connect**, and pick the Google account you chose in step 4.

Adding is not connecting. Until you click **Connect** and log in, it stays disconnected.

Then open Claude on your phone, with the same account, and ask about your tasks.

## When something goes wrong

The first six happened to me, or nearly, on the first day.

| What you see | Why | What to do |
|---|---|---|
| "Google REFUSED it" | The secret was cut, masked, or is from another client | In the Google client page, use **Add secret** and copy the new one. Keep the old one if something else uses it |
| "That is the client ID" | You pasted the ID twice. It is easy: it is still in the clipboard | Copy the secret and paste again |
| Your Google client is not in the list | Wrong project or wrong Google account | Check the project name at the top, and the account in the top right corner |
| You authorized Cloudflare and nothing happened | You used the tab of an earlier attempt | Close the old tabs and use the one that opened last |
| Claude says it could not connect and to ask the administrator for access | Most likely you picked a Google account that is not the allowed one | Click **Connect** again and choose the right account |
| It is in the list, but not connected | It was added, but nobody logged in | Click it, then **Connect** |
| It worked and then asked for login again | A login ends after 90 days, or after 30 days without use, on purpose | Click **Connect** again |
| `FAIL` in the first check, the local one | The server did not start | Read `server-errors.log` in the data folder |
| `FAIL` only in the public checks | The tunnel or the DNS record | Read `tunnel-errors.log`. In Cloudflare, check that the DNS record has exactly your address |
| You removed the connector from Claude and lost the ID and secret | They are shown only once | Run the setup again and answer `y` to "Create new ones?" |

The data folder is `%LOCALAPPDATA%\tarefas-connector`. It holds secrets: do not share it and do not
put it in git. The program's own messages are in Portuguese.

## Everyday commands

Run them from the root of the repository:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\remote-connector\connector.ps1 status
```

| Command | What it does |
|---|---|
| `status` | Five checks: it is up, it asks for login, and everything else is closed |
| `stop` / `start` | Turns the server and the tunnel off and on |
| `secret` | Replaces only the Google secret |
| `emergency` | Stops everything and revokes every login Claude holds. Also `emergency.cmd` |
| `uninstall` | Removes the scheduled tasks and lists what to delete by hand |

## Start a task's session from the phone

Optional and **off by default**. When it is on, `https://tasks.example.com/abrir?id=<task id>` asks
for the Google login, shows the task's title, description and folder, and has one button. The button
makes the app open Claude Code on your computer, in the task's folder, with Remote Control on. The
session then shows up in the Claude app on your phone. The page is in Portuguese.

**Think before you turn it on.** The connector only reads. This page starts a program on your
computer: whoever gets into that Google account can open sessions there. The task's description goes
into the session's first prompt, so read it before you confirm, above all if it holds text that
someone else wrote.

What limits it: the page accepts only a task id, never free text or a command; the same single Google
account, with a login of its own that lasts 12 hours; 10 sessions an hour; one a minute for the same
task; and it refuses if the task changed after you opened the page. `emergency` ends these logins too.

To turn it on (Windows):

1. The app must be running on port 3010, and its "open Claude on this task" button must already work.
   That needs `TAREFAS_WORKSPACE_ROOT`: see the [main README](../../README.md).
2. Run `connector.ps1 stop`. Do this first.
3. Run `setx TAREFAS_REMOTO_ABRIR 1`, then sign out of Windows and back in.
4. In `%LOCALAPPDATA%\tarefas-connector\tunnel.yml`, change `revoke|oauth` to `revoke|abrir|oauth`.
   Running the setup again rewrites this file, so you would repeat this step.
5. Run `connector.ps1 start`.

By hand, set the variable in step 5 of the manual route and make the same change in `tunnel.yml`. To
turn it off, undo both changes and restart. Any value other than `1` keeps the page off.

A link to a task's page can go anywhere you like. I use mine in a widget for the Claude app on Android.

## What leaves your computer

Read this before you turn it on.

- **What Claude can read:** id, title, status, workspace, dates, priority, description, folder path
  and Claude Code session id of each task, plus your goals. Descriptions are cut at 500 characters
  in lists and 4,000 when Claude opens one task.
- **Where it goes:** what Claude asks for goes through Cloudflare and Anthropic. If a task has
  something confidential, from a client for example, it goes too. In the assistant you can limit
  Claude to the tasks of some workspaces. **That limit does not cover goals:** a goal belongs to no
  workspace, so Claude can always read the titles of all of them.
- **What never leaves:** the work log, the AI suggestions and the rest of the database have no tool
  that reads them.

How it is protected:

- It listens only on `127.0.0.1`. The tunnel forwards only the login paths and `/mcp` (and
  `/abrir`, if you turn it on). Anything else gets a 404 from Cloudflare.
- Only one Google account gets in, and Google must say that the address is verified. The signature
  of Google's answer is checked.
- Only one client is accepted, Claude's, and only with Claude's return address. There is no open
  client registration.
- Access lasts one hour and renews itself for up to 90 days, or until 30 days without use. Only hashes of the tokens and of the
  client secret are stored.
- The database connection refuses writes (SQLite `query_only`).
- There are limits per IP address, per request size, per request time and on open connections.
- If any setting is missing, the server does not start. No option turns the login off.

## Doing it by hand (Mac and Linux)

I have not tested this. The server and `cloudflared` are not tied to Windows; only the assistant is.

```bash
# 1. Build. The repository pins a Windows toolchain, so override it.
cd rust/tarefas-mcp-remoto
RUSTUP_TOOLCHAIN=stable cargo build --release

# 2. A private folder for secrets, with the Google client in it
mkdir -m 700 -p ~/.tarefas-connector
cat > ~/.tarefas-connector/.env <<'EOF'
GOOGLE_CLIENT_ID=your-id.apps.googleusercontent.com
GOOGLE_CLIENT_SECRET=your-secret
EOF
chmod 600 ~/.tarefas-connector/.env

# 3. The ID and secret for Claude (shown once, also saved in cliente-claude.txt: delete it later)
export TAREFAS_REMOTO_DADOS=~/.tarefas-connector
./target/release/tarefas-mcp-remoto gerar-cliente

# 4. The tunnel
cloudflared tunnel login
cloudflared tunnel create --credentials-file ~/.tarefas-connector/tunnel-credentials.json tarefas
cloudflared tunnel route dns tarefas tasks.example.com
cp ../../scripts/remote-connector/tunnel.template.yml ~/.tarefas-connector/tunnel.yml
# Edit tunnel.yml: __UUID__ is the TunnelID inside tunnel-credentials.json, __CREDENTIALS__ is the
# full path of that file (no ~), __HOSTNAME__ is your address (twice) and __PORT__ is 3020 (twice).

# 5. The server, in one terminal, still in rust/tarefas-mcp-remoto
export TAREFAS_REMOTO_DADOS=~/.tarefas-connector
export TAREFAS_REMOTO_DB=/path/to/tarefas.db
export TAREFAS_REMOTO_URL_PUBLICA=https://tasks.example.com
export TAREFAS_REMOTO_EMAIL_PERMITIDO=the-one-account@example.com
./target/release/tarefas-mcp-remoto

# 6. The tunnel, in another terminal
cloudflared --config ~/.tarefas-connector/tunnel.yml tunnel run
```

To keep it running, use `launchd` or `systemd`. To revoke every login, from the same folder:

```bash
TAREFAS_REMOTO_DADOS=~/.tarefas-connector ./target/release/tarefas-mcp-remoto revogar-tudo
```

| Variable | Required | Meaning |
|---|---|---|
| `TAREFAS_REMOTO_DB` | yes | Path of `tarefas.db` |
| `TAREFAS_REMOTO_DADOS` | yes | Private folder with `.env` and `oauth.db` |
| `TAREFAS_REMOTO_EMAIL_PERMITIDO` | yes | The one Google account that may log in |
| `TAREFAS_REMOTO_URL_PUBLICA` | yes, outside a local test | Public address, `https`, no path |
| `TAREFAS_REMOTO_PORT` | no | Default 3020 |
| `TAREFAS_REMOTO_WORKSPACES` | no | Workspaces Claude may read, separated by commas. Default: all |
| `TAREFAS_REMOTO_ABRIR` | no | `1` turns on the page that starts a session. Default: off |

`mcp-remoto/` is the first version of this server, in TypeScript. It stays as a reference. Use the
Rust one: only it checks Google's signature, limits a login to 90 days and can revoke everything.

## What was tested, and what was not

Tested on December 28, 2026, on Windows 11:

- My own setup, end to end: Google login, Cloudflare tunnel, Claude on the phone reading the right tasks.
- The build from a fresh copy of this repository, and the server's 55 automated tests.
- The page that starts a session, on my own setup: from the phone to a session open on the computer.
- This assistant with made-up data and a pretend Cloudflare: a first setup, a repeated one and one that
  changes the answers, plus the tunnel rules, the server, the scheduled tasks and the emergency stop.

Not tested:

- The steps above for turning that page on, exactly as written: my own setup starts the server another way.
- That page with the Windows screen locked.
- This version of the assistant from start to finish with a real Google and Cloudflare account. It is a
  cleaned-up copy of the one I used, and nobody has run it on another computer yet.
- Mac, Linux, and Google's Personal mode.
- The emergency stop while Claude is connected, and the renewal of a login over several days.

## What I would like feedback on

1. **Security.** Is there a hole I did not see? If you find something serious, please use
   GitHub's private vulnerability report or a direct message instead of a public issue.
2. **The setup.** Where did you get stuck? Tell me the step and what was on the screen.
3. **A simpler way.** Is there one that does not need a domain, a Google project and a tunnel?
4. **Writing.** Should Claude be able to create or finish tasks from the phone, or only suggest, as
   the local version does?
5. **Mac and Linux.** Does the manual route work? I would gladly take a script for them.

Official pages used for this guide, read on December 28, 2026:
[Claude custom connectors](https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp),
[Claude connector authentication](https://claude.com/docs/connectors/building/authentication),
[Cloudflare locally-managed tunnels](https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/do-more-with-tunnels/local-management/create-local-tunnel/),
[Google OAuth clients](https://support.google.com/cloud/answer/15549257) and
[Google app audience](https://support.google.com/cloud/answer/15549945).
