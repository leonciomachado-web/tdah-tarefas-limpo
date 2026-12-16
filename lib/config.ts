// Workspace configuration — the ONE thing you need to change when adapting
// this project to another person or another set of life/work areas. `id` is
// the value stored in `Task.workspace`; `cor` is the hex used to identify
// the workspace on the agenda (tag, card side border, header filter). Edit
// the items below — nothing else in the code needs to change.
export const WORKSPACES_CONFIG = [
  { id: "financas", cor: "#7c3aed" },
  { id: "atelier", cor: "#db2777" },
  { id: "musica", cor: "#3a6ea8" },
  { id: "produtos", cor: "#059669" },
  { id: "comercial", cor: "#c9821f" },
  { id: "pessoal", cor: "#7a766c" },
] as const;

// Filesystem root where each workspace's folder lives — used only by
// auto-log (links a Claude Code session's `cwd` to the right workspace, see
// `resolveWorkspaceFromCwd` in worklog.ts). Without `TAREFAS_WORKSPACE_ROOT`
// in the environment, auto-inference is simply off: auto-log keeps
// recording normally, it just doesn't credit a workspace on its own (stays
// null, still visible in the `/worklog` timeline). Set the env var when
// registering the MCP server (`claude mcp add tarefas ... --env
// TAREFAS_WORKSPACE_ROOT=/path/to/your/workspaces`) to turn it on.
export const WORKSPACE_ROOT = process.env.TAREFAS_WORKSPACE_ROOT ?? null;

// Path to the Claude Code executable used by app/api/abrir-claude to open a
// new session. The default below is just a placeholder for a typical
// Windows install location; it won't exist on most machines and
// `abrir-claude` will return a clear error telling you to set it.
// `TAREFAS_CLAUDE_EXE` overrides it.
export const CLAUDE_EXE_PATH =
  process.env.TAREFAS_CLAUDE_EXE ?? "C:\\path\\to\\claude.exe";
