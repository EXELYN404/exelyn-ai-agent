# EXELYN AGENT

**Autonomous terminal and Telegram agent, built in Rust.**

EXELYN AGENT is a single binary that thinks, runs tools, remembers what matters, and keeps working from your terminal or a Telegram chat. The terminal interface is a focused, dark-first TUI built with `ratatui`; the headless runtime is the same engine used by the Telegram gateway.

This is the Rust implementation in `exelyn-rs/`. It does not overwrite the existing web, desktop or TypeScript TUI sources in the repository.

```text
░█▀▀░█░█░█▀▀░█░░░█░█░█▀█░░░█▀█░█▀▀░█▀▀░█▀█░▀█▀
░█▀▀░▄▀▄░█▀▀░█░░░░█░░█░█░░░█▀█░█░█░█▀▀░█░█░░█░
░▀▀▀░▀░▀░▀▀▀░▀▀▀░░▀░░▀░▀░░░▀░▀░▀▀▀░▀▀▀░▀░▀░░▀░
```

## Features

- **Modern TUI** — centered startup banner, compact header with provider/model/workspace, sessions and live sub-agent roster, streamed replies, and bordered tool cards.
- **Real agent loop** — streams model output, parses tool calls, executes them, returns results to the model, and repeats until the task is finished.
- **Approval system** — `smart`, `manual` and `off` modes. Destructive shell commands and writes outside the workspace stop for an explicit decision in the TUI or Telegram.
- **Persistent sessions** — every turn is stored under `~/.exelyn/sessions`. Resume from the sidebar or `/sessions`.
- **Persistent memory** — the agent writes durable facts with `memory_add`; relevant notes are injected into future system prompts.
- **Session recall** — `session_search` scans past transcripts, so the agent can recover decisions and context from earlier work.
- **Self-improving skills** — Markdown skills in `~/.exelyn/skills` are indexed automatically, read with `skill_view`, and created or improved with `skill_create` after reusable procedures.
- **Cron** — schedule recurring agent prompts with `cron_add`; the runtime scheduler starts them while the TUI or gateway is running.
- **Parallel sub-agents with roles** — `delegate` or `/swarm <goal>` spawns independent workers. Each role has its own tool allowlist, approval override and iteration limit, configured under `subagents.roles`.
- **MCP tools** — connect stdio Model Context Protocol servers. Tools are discovered when an agent turn starts and exposed as `mcp__<server>__<tool>`; read-only annotations use the smart-approval fast path, other MCP calls ask first.
- **Checkpoints and rollback** — a turn snapshots the workspace before its first potentially mutating tool. Create, list and restore checkpoints with `/checkpoint`, `/rollback`, or the `exelyn checkpoint` command; restores require confirmation.
- **Operational diagnostics** — `exelyn doctor` reports config, provider, storage, MCP, memory, checkpoints and external binaries. `exelyn memory` profiles the persistent memory store.
- **Proactive living daemon** — a zero-token file/compile gatekeeper watches the workspace. It wakes the model only after meaningful changes or on a cron briefing, respects a daily call budget and sleep window, and experiments in an isolated `~/.exelyn/lab` worktree.
- **Auto-TTS voice notes** — streams replies as Indonesian sentences, synthesizes them with Edge TTS `id-ID-GadisNeural`, and plays them locally or sends OGG/Opus voice notes to Telegram.
- **Context files** — loads `.exelyn.md`, `AGENTS.md`, `CLAUDE.md`, `.cursorrules`, plus global `SOUL.md` and `USER.md` into the system prompt.
- **Web tools** — `web_search` and `web_fetch` for research without a separate API key.
- **Telegram gateway** — long polling, per-chat sessions, approval buttons, streaming replies, and document upload/download.
- **Four providers** — EXELYN Portal, OpenRouter, OpenCode Zen and Kilo Code. Switch provider or model without editing code.

## Build

Requirements: Rust 1.80+ (edition 2021), a C toolchain, and a POSIX shell.

```bash
cd exelyn-rs
./install.sh
```

The script builds the release binary, installs `exelyn` into `~/.local/bin` (or `$PREFIX/bin`), and creates the `exelyn-agent` symlink alias. Add `~/.local/bin` to `PATH` if it is not already there.

Manual build:

```bash
cargo build --release
install -m 755 target/release/exelyn ~/.local/bin/exelyn
ln -sf exelyn ~/.local/bin/exelyn-agent
```

## Connect a provider

```bash
exelyn setup
```

`setup` asks for a provider, connects it, lets you choose a model, and stores everything in `~/.exelyn/config.toml`.

| Provider | Connection | Default base URL |
| --- | --- | --- |
| **EXELYN Portal** | Browser device flow, or `sk-exelyn-` API key | `https://exelyn-ai-cloud.vercel.app/api/v1` |
| **OpenRouter** | API key | `https://openrouter.ai/api/v1` |
| **OpenCode Zen** | API key | `https://opencode.ai/zen/v1` |
| **Kilo Code** | API key | `https://ai-gateway.kilo.ai/api/v1` |

Direct commands:

```bash
exelyn portal --provider exelyn
exelyn portal --provider openrouter --api-key "$OPENROUTER_API_KEY"
exelyn model --list
exelyn model openai/gpt-5
```

Environment overrides are supported: `EXELYN_API_KEY`, `OPENROUTER_API_KEY`, `OPENCODE_API_KEY` / `OPENCODE_ZEN_API_KEY`, and `KILOCODE_API_KEY` / `KILO_API_KEY`. `EXELYN_BASE_URL` overrides the gateway URL for self-hosted or test endpoints.

## Run

```bash
exelyn                 # terminal UI
exelyn --tui           # explicit terminal UI
exelyn run "inspect the repo and run the tests"
exelyn gateway         # Telegram long polling
exelyn doctor          # configuration, storage, MCP and binary diagnostics
exelyn memory          # persistent-memory profile
exelyn roles           # sub-agent roles and tool allowlists
exelyn mcp             # MCP server status and discovered tools
exelyn checkpoint list
exelyn checkpoint create "before refactor"
exelyn checkpoint rollback <id> --purge
```

### TUI shortcuts

| Key | Action |
| --- | --- |
| `Enter` | send the prompt |
| `Tab` | complete a slash command |
| `Ctrl+N` | new session |
| `Ctrl+L` | clear the transcript |
| `Ctrl+C` / `Ctrl+Q` | quit |
| `Up` / `Down` | history, or scroll the transcript |
| `PageUp` / `PageDown` | scroll the transcript |
| `y` / `n` | approve or deny a pending tool action |
| `/voice on` / `/voice off` | toggle streaming text-to-speech |
| `/sleep` | pause or resume the proactive daemon |

Slash commands: `/help`, `/model`, `/approvals`, `/skills`, `/sessions`, `/status`, `/roles`, `/mcp`, `/checkpoint`, `/rollback`, `/swarm`, `/cron`, `/memory`, `/tools`, `/voice`, `/sleep`, `/new`, `/clear`, `/quit`.

`/rollback <id> confirm [purge]` is deliberately two-step; `purge` also deletes files created after the checkpoint. Checkpoints are capped by `checkpoints.max_files` and `checkpoints.max_bytes`, and a checkpoint that skipped files refuses to purge.

## Telegram gateway

1. Create a bot with [@BotFather](https://t.me/BotFather) and copy the token.
2. Put the token and your numeric Telegram user ID in `~/.exelyn/config.toml`:

```toml
[telegram]
bot_token = "123456:ABC..."
allowed_users = ["123456789"]
```

Or use environment variables:

```bash
export TELEGRAM_BOT_TOKEN="123456:ABC..."
export TELEGRAM_ALLOWED_USERS="123456789"
exelyn gateway
```

The gateway refuses to start with an empty allowlist. In chat:

- Send any text to run a turn in a per-chat session.
- `/new`, `/model`, `/status`, `/approvals`, `/skills`, `/sessions`, `/roles`, `/mcp`, `/memory`, `/checkpoint [label]`, `/rollback <id> confirm`, `/swarm <goal>`, `/send <path>`, `/voice [on|off]`, `/sleep [on|off]`.
- Dangerous tools arrive as an approval message with **Approve** / **Deny** buttons. Text replies `yes <id>` and `no <id>` also work.
- Documents sent to the bot are downloaded to `~/.exelyn/downloads` and handed to the agent.

## Proactive living daemon

The daemon is a lightweight `tokio` loop. While nothing happens it makes **no model calls**:

- `notify` watches source and config files, ignoring `target/`, `.git/` and `node_modules/`.
- Changes are debounced before a run. A local `cargo check` result is included in the prompt when available.
- A daily budget and a sleep window gate every call. Manual sleep is available from `/sleep`.
- Proactive work runs inside `~/.exelyn/lab/run-<timestamp>`, created as a Git worktree on branch `exelyn-auto/<timestamp>` when the workspace is a committed repository. It must not edit the main tree.
- Reports stream to the TUI and are sent to every Telegram allowlisted user, with a voice note when auto-TTS is enabled.

Configuration is read from `~/.exelyn/config.yaml` when present, otherwise `~/.exelyn/config.toml`:

```yaml
max_proactive_calls_per_day: 8
sleep_hours: "23:00-06:30"
auto_tts: true
tts_voice: id-ID-GadisNeural
proactive_interval_seconds: 30
proactive_debounce_seconds: 20
proactive_briefing: "0 9 * * 1-5"
```

Set `max_proactive_calls_per_day: 0` to disable proactive calls. `proactive_briefing` is optional.

## MCP servers

Add stdio MCP servers under `mcp.servers`. The client performs the standard `initialize`, `notifications/initialized` and `tools/list` handshake, then exposes each tool to the model.

```yaml
mcp:
  servers:
    - name: filesystem
      command: npx
      args: ["-y", "@modelcontextprotocol/server-filesystem", "/workspace"]
      env: {}
      timeout_secs: 30
      read_only: false
    - name: notes
      command: python3
      args: ["/opt/mcp/notes_server.py"]
      read_only: true
```

`read_only: true` marks every tool from that server as safe for smart mode. Otherwise, MCP calls require approval in `smart` and `manual` modes. Use `exelyn mcp` to verify discovery, or `/mcp` in the TUI.

## Sub-agent roles

Roles are loaded from `subagents.roles`. A role's `tools` is an allowlist; an omitted or empty list falls back to the safe read-only set. `approval` can be `smart`, `manual` or `off` and applies only to that sub-agent. `max_iterations` caps its loop. An optional `model` selects a different model for that role without changing the lead agent's model.

```yaml
subagents:
  roles:
    researcher:
      description: "Research the repository and the web without editing."
      tools: [read_file, list_dir, search_files, web_search, web_fetch, memory_search]
      approval: smart
      allow_delegate: false
      max_iterations: 8
    coder:
      description: "Implement changes and run focused tests."
      tools: [bash, read_file, write_file, edit_file, list_dir, search_files, todo_write]
      approval: smart
      allow_delegate: false
    auditor:
      description: "Read-only audit; no shell or writes."
      tools: [read_file, list_dir, search_files, memory_search]
      approval: manual
      max_iterations: 6
      model: openai/gpt-5-mini
```

`exelyn roles` prints the resolved roles and models. The lead agent sees the role catalogue in its system prompt and chooses a role in the `delegate` tool call; unknown roles fall back to `specialist`.

## Checkpoints and memory operations

```bash
exelyn checkpoint create "before migration"
exelyn checkpoint list
exelyn checkpoint rollback latest --purge
```

Checkpoints live under `~/.exelyn/checkpoints/<id>/` with a JSON manifest and file backups. They exclude `.git`, `target`, `node_modules` and `checkpoints`. Automatic snapshots happen once per turn before the first `bash`, `write_file`, `edit_file` or non-read-only MCP call.

`exelyn memory` prints file, entry, byte, index and context counts. `exelyn doctor` combines those stats with provider readiness, MCP status, checkpoint totals, Telegram configuration and availability of `bash`, `git`, `ffmpeg` and `mpv`.

## Voice notes

`/voice on` enables streaming speech. Replies are cleaned of code fences, inline code, URLs and Markdown, split into sentences, synthesized through the Edge WebSocket protocol with `Sec-MS-GEC` v2, and played with `mpv`, `ffplay`, `paplay` or `aplay` when available.

On Telegram, the same setting sends an OGG/Opus voice note via `sendVoice`; when `ffmpeg` is unavailable it falls back to `sendAudio` with the MP3. `id-ID-GadisNeural` is the default voice; `/voice <voice-id>` changes it.

## Approval modes

| Mode | Behavior |
| --- | --- |
| `smart` | Read-only tools run freely. Destructive shell patterns and writes outside the workspace ask first. |
| `manual` | Every shell, write and edit asks first. |
| `off` | No prompts. Use only in a disposable environment. |

Change it from the TUI with `/approvals [smart|manual|off]`, from Telegram with `/approvals`, or in `config.toml`.

## Tools

The model can call:

`bash` · `read_file` · `write_file` · `edit_file` · `list_dir` · `search_files` · `web_search` · `web_fetch` · `memory_add` · `memory_search` · `memory_stats` · `session_search` · `skill_list` · `skill_view` · `skill_create` · `cron_add` · `cron_list` · `cron_remove` · `checkpoint_create` · `checkpoint_list` · `checkpoint_restore` · `todo_write` · `delegate` · discovered `mcp__*` tools

Tool output is capped, long output is truncated with a marker, and the transcript shows a compact card for each call.

## Data layout

```text
~/.exelyn/
├── config.yaml          # preferred config (config.toml also supported)
├── auth.json            # EXELYN device-flow token (mode 0600)
├── sessions/            # one JSON file per session
├── memory/              # MEMORY.md and daily notes
├── skills/              # Markdown skills
├── cron.json            # scheduled jobs
├── downloads/           # Telegram documents
├── checkpoints/         # workspace snapshots and manifests
├── lab/                 # isolated proactive worktrees
├── voice/               # temporary TTS audio
├── proactive_budget.json
└── (target workspace)/.exelyn-todo.json
```

Set `EXELYN_HOME` to use a different root, which is useful for testing and isolated profiles.

## Architecture

```text
src/
├── main.rs        CLI, setup, portal, model, headless run, gateway
├── agent.rs       agent loop, sessions, context, delegation, cron scheduler
├── providers.rs   four OpenAI-compatible gateways, SSE streaming, device flow
├── tools.rs       terminal, file, search, web, memory, skills, cron tools
├── approvals.rs   risk classifier and pending-approval broker
├── sessions.rs    persistent JSON sessions
├── memory.rs      persistent memory index
├── skills.rs      Markdown skill store
├── cron.rs        cron parsing and due-job selection
├── telegram.rs    long polling, approvals, documents, voice notes
├── tui.rs         ratatui interface, streaming speech, /voice and /sleep
├── tts.rs         Edge TTS WebSocket, text filter, MP3/OGG playback
├── daemon/
│   └── living.rs  file/compile gatekeeper, budget, sleep, lab worktrees
├── mcp.rs         stdio MCP client, tool discovery and calls
├── checkpoints.rs workspace snapshots, restore and purge
├── config.rs      YAML/TOML config, roles, MCP, auth and provider catalogue
└── types.rs       messages, tool calls, runtime events
```

The runtime is transport-neutral. The TUI and the Telegram gateway both subscribe to the same `AgentEvent` stream, so streaming text, tool cards, approvals and sub-agent status behave the same everywhere.

## Tests

```bash
cargo test
cargo build --release
```

The suite covers configuration (YAML and TOML), dynamic role allowlists, provider URLs, model parsing, approval classification and per-agent overrides, memory profiling, skills, sessions, cron, tool execution, checkpoint restore/purge, a real stdio MCP handshake, TUI helpers, sleep windows, proactive budget accounting, Sec-MS-GEC v2 vectors and speech filtering. The live Edge TTS test is ignored by default; run it with `cargo test edge_network -- --ignored` when the network is available.

## Security

- Telegram requires an explicit user allowlist.
- Approval mode defaults to `smart`.
- Secrets are stored with `0600` permissions where the platform supports it.
- The agent executes real commands in the real workspace. Review tool cards and approvals before granting `off` mode.
- Never commit `~/.exelyn`, API keys or bot tokens.

## License

MIT. See [LICENSE](LICENSE). Copyright (c) 2026 EXELYN404.
