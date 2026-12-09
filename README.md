<div align="center">

```text
░█▀▀░█░█░█▀▀░█░░░█░█░█▀█░░░█▀█░█▀▀░█▀▀░█▀█░▀█▀
░█▀▀░▄▀▄░█▀▀░█░░░░█░░█░█░░░█▀█░█░█░█▀▀░█░█░░█░
░▀▀▀░▀░▀░▀▀▀░▀▀▀░░▀░░▀░▀░░░▀░▀░▀▀▀░▀▀▀░▀░▀░░▀░
```

# EXELYN AGENT

**Your terminal has a new operator.**

A fast, autonomous AI agent in a single Rust binary. It reads your workspace, runs real tools, remembers what matters, delegates to specialists, and keeps working from the terminal, a local web cockpit, or Telegram.

[![Rust](https://img.shields.io/badge/Rust-1.80%2B-000000?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-MIT-22c55e?style=flat-square)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-0ea5e9?style=flat-square)](#quick-start)
[![Telegram](https://img.shields.io/badge/gateway-Telegram-26a5e4?style=flat-square&logo=telegram)](https://t.me/BotFather)

[Quick start](#quick-start) · [Features](#features) · [MCP](#mcp-servers) · [Sub-agents](#sub-agent-roles) · [Checkpoints](#checkpoints) · [Architecture](#architecture)

</div>

---

> **One binary. Zero runtime. Full control.**
>
> EXELYN AGENT is built for people who live in the terminal: a modern TUI, a real agent loop, persistent memory, editable skills, MCP tools, workspace rollback, and a Telegram bridge — without a Python install, a browser tab, or a hosted control plane.

## Why EXELYN

Most agents are chat windows with shell access. EXELYN is designed as an operator:

- **It does the work.** A streaming agent loop calls tools, reads results, and keeps going until the task is finished.
- **It stays in your environment.** Your workspace, your model key, your `~/.exelyn` profile. A first run copies compatible state from the legacy profile into `~/.exelyn` without deleting the original. No account required to run the binary.
- **It is inspectable.** Every tool call is a compact card. Every mutation can be rolled back. Every role has an explicit tool allowlist.
- **It goes where you go.** Start in the TUI, continue from Telegram, or run one prompt headlessly from a script.

## Features

| | |
|---|---|
| **Modern TUI** | A dark-first `ratatui` cockpit with streamed replies, syntax-friendly output, tool cards, approvals, sessions, and a live sub-agent roster. Six animated **Byte** pixel-cat mascots are always visible in the sidebar, each with its own agent color and state expressions (idle, thinking, working, done, denied) — no command needed. |
| **Local Web GUI** | `exelyn web` serves a responsive OpenCode-style cockpit: streaming chat, tool cards, sessions, skills, cron, portal login, file/log/terminal inspectors, and the six-cat agent board. |
| **Real tools** | 81 native tools across shell, file read/write/edit/patch, search, web, browser, vision, speech, memory, skills, cron, checkpoints, Todo, code execution and delegation. Forty-one toolset groups can be inspected or toggled with `/toolsets`. |
| **Kanban board** | Durable task cards with comments, links, blockers, claims, attachments, heartbeats and review states, available from the TUI, the `/kanban` tools, and the model. |
| **MCP native** | Connect stdio Model Context Protocol servers; their tools are discovered and exposed to the model automatically. |
| **Scoped sub-agents** | Parallel workers with per-role tools, model, approval mode, and iteration limits. The lead agent sees the role catalogue. |
| **Checkpoints** | A snapshot is taken before the first mutating tool in a turn. Restore a workspace with a deliberate two-step rollback. |
| **Persistent memory** | Durable facts live in `MEMORY.md` and `USER.md`; the agent can write either and inject them into future turns. Profile the store with `exelyn memory`. |
| **Memory time capsules** | Important user statements, rules, preferences, targets and plans are captured automatically in SQLite with FTS5 search. A contradiction detector compares new statements with old capsules before the model acts. |
| **Schedule assistant** | Natural-language dates and times become local agenda items with conversation context. The living daemon delivers them in time without spending model tokens, and can attach a voice note. |
| **Self-improving skills** | The agent writes reusable procedures to `~/.exelyn/skills`, versions every edit, and can search, validate and roll back its own playbooks. An optional reflective curator captures durable lessons after substantive tool work. |
| **Cron + proactive mode** | Schedule recurring prompts or let the living daemon wake only after meaningful workspace changes. |
| **Telegram bridge** | Long polling, per-chat sessions, approval buttons, document transfer, and streamed voice notes. |
| **Model freedom** | EXELYN Portal, OpenRouter, OpenCode Zen, and Kilo Code through one OpenAI-compatible interface. |
| **Approval guardrails** | `smart`, `manual`, and `off` modes; destructive commands and out-of-workspace writes stop for a decision. |

## Quick start

### Install a prebuilt release — recommended

No Rust, compiler, or build step. The installer detects the platform, downloads the latest release, verifies `SHA256SUMS` when available, and places `exelyn` in `~/.local/bin`:

```bash
curl -fsSL https://raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/main/install.sh | bash
```

Published assets:

- Linux x86_64 (`musl`, portable) and ARM64
- macOS Intel and Apple Silicon
- Windows x86_64 (`zip`; extract and add the folder to `PATH`)

Windows users can use PowerShell instead of downloading the zip manually:

```powershell
irm https://raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/main/install.ps1 | iex
```

Choose a specific release or install location:

```bash
export EXELYN_VERSION=v0.1.0
export PREFIX="$HOME/bin"
curl -fsSL https://raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/main/install.sh | bash
```

If no release exists yet, the URL returns `404`; use the source build below.

### Build from source — developers

**Requirements:** Rust 1.80+, Git, a C compiler (for bundled SQLite), and a POSIX shell. Optional: `ffmpeg` for Telegram voice notes, `mpv`/`ffplay` for local playback.

```bash
git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent
./install.sh --from-source
```

The source installer builds the release binary and places `exelyn` in `~/.local/bin`, with an `exelyn-agent` alias.

Then connect a model:

```bash
exelyn setup
```

`setup` walks the short path: choose a portal, connect it, choose a model (free models are marked and Kilo defaults to `kilo-auto/free`), then opens the TUI automatically. The same flow starts when a fresh `exelyn` binary has no provider configured. Prefer the command line?

```bash
exelyn portal --provider exelyn
exelyn portal --provider openrouter --api-key "$OPENROUTER_API_KEY"
exelyn model --list
exelyn model openai/gpt-5
```

Start the cockpit:

```bash
exelyn
```

Or run one task and exit:

```bash
exelyn run "inspect this repo, fix the failing test, and summarize the change"
```

## The first five minutes

```bash
exelyn doctor                  # config, provider, storage, MCP, binaries, RSS
exelyn roles                   # sub-agent roles and tool allowlists
exelyn mcp                     # MCP servers and discovered tools
exelyn memory                  # persistent-memory profile
exelyn checkpoint create "before refactor"
exelyn checkpoint list
exelyn checkpoint rollback latest --purge
```

`exelyn doctor` is the fastest way to answer: *what is configured, what is connected, and what is missing?*

## Local web cockpit

```bash
exelyn web
# http://127.0.0.1:9119
exelyn web --host 0.0.0.0 --port 9119
```

The dashboard is a dependency-free, responsive panel served by the Rust binary. It includes a session sidebar, a streaming chat surface, live tool cards, an animated six-cat multi-agent board, file/log/terminal inspectors, provider and model settings, portal device login, skill installation, and cron management. Non-loopback binds require a generated token, printed with the URL.

## Command map

| Command | What it does |
|---|---|
| `exelyn` / `exelyn --tui` | Open the terminal UI. |
| `exelyn setup` | Connect a provider, model, and optional Telegram bot. |
| `exelyn portal` | EXELYN device flow, or API-key connection for other providers. |
| `exelyn model --list` | List available models. |
| `exelyn model <id>` | Switch the active model. |
| `exelyn run "<task>"` | Run one prompt headlessly and stream the answer. |
| `exelyn gateway` | Start the Telegram long-polling gateway. |
| `exelyn web` / `exelyn dashboard` | Start the local browser cockpit on `127.0.0.1:9119`. |
| `exelyn checkpoint ...` | Create, list, and restore workspace checkpoints. |
| `exelyn memory` | Print memory-store statistics. |
| `exelyn skills [query]` | List or search the skill library. |
| `exelyn skills --history <name>` | Show a skill's version history. |
| `exelyn skills --validate <name>` | Validate a skill before trusting it. |
| `exelyn roles` | Show resolved sub-agent roles. |
| `exelyn mcp` | Show MCP server health and tools. |
| `exelyn doctor` | Diagnose the whole installation. |

### TUI shortcuts

| Key | Action |
|---|---|
| `Enter` | Send the prompt. |
| `Tab` | Complete a slash command. |
| `Ctrl+N` | New session. |
| `Ctrl+L` | Clear the transcript. |
| `Ctrl+C` / `Ctrl+Q` | Quit. |
| `Up` / `Down` | History or transcript scroll. |
| `y` / `n` | Approve or deny a pending tool action. |

`/help` lists the full TUI catalogue. Core commands include `/model`, `/approvals`, `/agents`, `/roles`, `/mcp`, `/checkpoint`, `/rollback`, `/skills`, `/sessions`, `/status`, `/usage`, `/config`, `/swarm`, `/cron`, `/memory`, `/capsule`, `/agenda`, `/remind`, `/tools`, `/toolsets`, `/kanban`, `/loop`, `/voice`, and `/sleep`.

## Providers

| Provider | Connection | Default gateway |
|---|---|---|
| **EXELYN Portal** | Browser device flow or `sk-exelyn-` key | `https://exelyn-ai-cloud.vercel.app/api/v1` |
| **Legacy Portal** | Browser device flow | Configured endpoint |
| **OpenRouter** | API key | `https://openrouter.ai/api/v1` |
| **OpenCode Zen** | API key | `https://opencode.ai/zen/v1` |
| **Kilo Code** | API key | `https://ai-gateway.kilo.ai/api/v1` |

Environment overrides: `EXELYN_API_KEY`, `LEGACY_API_KEY`, `OPENROUTER_API_KEY`, `OPENCODE_API_KEY` / `OPENCODE_ZEN_API_KEY`, and `KILOCODE_API_KEY` / `KILO_API_KEY`. Set `EXELYN_BASE_URL` for a self-hosted or test gateway, and `EXELYN_HOME` to isolate an entire profile.

## Self-improving skills

Skills are not static prompt snippets. Each one is a small, versioned playbook with metadata, a body, optional tags/triggers, and optional text assets.

```bash
exelyn skills                     # list the library
exelyn skills rust                # ranked search
exelyn skills --history deploy    # every saved version
exelyn skills --validate deploy   # errors and warnings
```

What the agent can do at runtime:

| Tool | Purpose |
|---|---|
| `skill_create` | Create or update a playbook. Updates back up the previous version. |
| `skill_search` | Rank skills by name, description, tags, triggers and body. |
| `skill_view` | Read a skill and increment its usage counter. |
| `skill_history` | Inspect saved versions. |
| `skill_rollback` | Restore an earlier version as a new version (approval-gated). |
| `skill_validate` | Check metadata, size limits and safety constraints. |
| `skill_asset` | Read a text asset bundled with a skill. |

Every skill lives in its own directory:

```text
~/.exelyn/skills/deploy-rust/
├── SKILL.md          # YAML frontmatter + procedure
├── assets/           # optional runbooks, templates, fixtures
└── versions/         # automatic backups
```

The system prompt receives a compact index (name, version, tags, description); the agent reads the full body only when it calls `skill_view`. Usage counts feed search ranking.

### Reflective curator

After a turn with at least three tool results, EXELYN can run a separate curator pass over the transcript. The curator is instructed to save **one** reusable, verified procedure — or nothing. It never edits the workspace and cannot call general tools.

```yaml
skills:
  auto_curate: true
  min_tool_calls: 3
  max_curations_per_session: 1
  curator_model: openai/gpt-5-mini   # optional; defaults to the active model
```

Disable it with `auto_curate: false` if you want to control model spend. The `skill_create` tool remains available either way, and the agent is prompted to save lessons after complex work.

### Safety boundaries

- Skill names are slugified; assets reject absolute paths and `..`.
- Skill bodies are capped at 128 KiB; assets at 256 KiB each.
- Version rollback is approval-gated in `smart` and `manual` modes.
- The curator stores procedures, not secrets; the prompt explicitly forbids credentials and transient paths.
- A skill is text, never auto-executed. The agent reads it as guidance and still goes through normal tool approvals.

## Living intelligence

EXELYN keeps two local systems that work while the agent is idle. Both use the SQLite database at `~/.exelyn/exelyn.db`; FTS5 is compiled into the bundled binary, so there is no external database service to install.

### Memory capsules and contradiction detection

Every user turn is scanned locally for durable statements: rules, preferences, commitments, targets, plans and stable facts. Matching statements are stored as **memory capsules** with:

- the original statement and extracted topic/kind;
- the recent conversation as context;
- the source `tui` or `telegram` and the session id;
- a creation timestamp and an FTS5 index for fast recall.

Before the model answers, the new statement is compared with earlier capsules. If the polarity, values/dates, or rule direction changed, EXELYN shows a notice such as:

```text
Kontradiksi memori terdeteksi:
- Dulu (2026-12-08 09:14 · rule): Jangan push langsung ke main.
  Sekarang: Saya akan push ke main besok.
  Alasan: polaritas pernyataan berbeda
```

The same evidence is passed to the model with an instruction to raise the conflict politely instead of silently overwriting the old statement. Extraction and comparison are local and consume **zero model tokens**. Rules and preferences are mirrored into `~/.exelyn/memory/USER.md`, alongside the existing `MEMORY.md`.

```bash
/capsule                       # newest capsules with context
/capsule search deployment     # FTS5 search
/capsule add Prefer small diffs
/capsule delete 12
```

### Schedule assistant

Write a date or time naturally in the terminal or Telegram; EXELYN stores the agenda item with the surrounding conversation as context.

```text
Meeting besok jam 9 pagi dengan tim produk.
Deadline laporan 2026-12-12 jam 17:00.
Ingatkan saya 15 menit sebelum rapat jam 14:00.
```

```bash
/agenda                        # upcoming items with context
/remind meeting besok jam 9    # add from a slash command
/agenda delete 3
```

The living daemon checks `smart_reminders` on a short local timer and delivers due items as `Reminder` events. A reminder costs no model call. When `auto_tts` is on, the default voice is **`id-ID-GadisNeural`**, and Telegram receives a real voice note while the TUI plays the same audio locally.

```yaml
life:
  enabled: true          # local reminder timer
auto_tts: true
tts_voice: id-ID-GadisNeural
```

### Local-first guarantees

- The database, markdown memory and skills are all under `~/.exelyn`.
- Nothing is sent to a remote memory service.
- Deleting a capsule also removes its FTS5 row through database triggers.
- Missing tables and indexes are created automatically at startup; existing rows are reindexed when the FTS table is out of sync.

## MCP servers

EXELYN speaks the standard stdio MCP handshake: `initialize` → `notifications/initialized` → `tools/list` → `tools/call`. Tools are exposed as `mcp__<server>__<tool>` and participate in the same approval flow as built-in tools.

```yaml
mcp:
  servers:
    - name: filesystem
      command: npx
      args: ["-y", "@modelcontextprotocol/server-filesystem", "/workspace"]
      timeout_secs: 30
      read_only: false
    - name: notes
      command: python3
      args: ["/opt/mcp/notes_server.py"]
      read_only: true
```

`read_only: true` (or an MCP `readOnlyHint`) skips the approval prompt in `smart` mode. Other MCP calls ask first. Check discovery with:

```bash
exelyn mcp
```

## Sub-agent roles

The lead agent can fan out independent work to parallel specialists. Each role owns its own tool allowlist, approval override, iteration cap, and optional model.

```yaml
subagents:
  roles:
    researcher:
      description: "Research the repository and the web without editing."
      tools: [read_file, list_dir, search_files, web_search, web_fetch, memory_search]
      approval: smart
      max_iterations: 8
    coder:
      description: "Implement changes and run focused tests."
      tools: [bash, read_file, write_file, edit_file, list_dir, search_files, todo_write]
      approval: smart
    auditor:
      description: "Read-only audit; no shell or writes."
      tools: [read_file, list_dir, search_files, memory_search]
      approval: manual
      max_iterations: 6
      model: openai/gpt-5-mini
```

Unknown roles fall back to `specialist`. See the resolved configuration with `exelyn roles`.

## Checkpoints

Before the first tool that can change the workspace, EXELYN snapshots it under `~/.exelyn/checkpoints`. The snapshot excludes `.git`, `target`, `node_modules`, and other checkpoints.

```bash
exelyn checkpoint create "before migration"
exelyn checkpoint list
exelyn checkpoint rollback latest --purge
```

- `purge` also removes files created after the checkpoint.
- In the TUI and Telegram, rollback is deliberately two-step: `/rollback <id> confirm [purge]`.
- If a snapshot had to skip files, purge is refused rather than risking an unbacked deletion.

## Telegram gateway

1. Create a bot with [@BotFather](https://t.me/BotFather).
2. Add the token and your numeric user ID to `~/.exelyn/config.yaml`:

```yaml
telegram:
  bot_token: "123456:ABC..."
  allowed_users: ["123456789"]
```

Or use environment variables:

```bash
export TELEGRAM_BOT_TOKEN="123456:ABC..."
export TELEGRAM_ALLOWED_USERS="123456789"
exelyn gateway
```

The gateway refuses to start with an empty allowlist. Dangerous tools arrive as **Approve** / **Deny** buttons. In chat: `/new`, `/model`, `/status`, `/approvals`, `/skills`, `/sessions`, `/roles`, `/mcp`, `/memory`, `/capsule`, `/agenda`, `/checkpoint`, `/rollback`, `/swarm`, `/voice`, `/sleep`.

## Proactive living daemon

The daemon is a zero-token gatekeeper. It watches source and config files, debounces changes, and only wakes the model after meaningful activity or a scheduled briefing. It respects a daily call budget and a sleep window, and runs proactive experiments in isolated Git worktrees under `~/.exelyn/lab`.

The same loop owns the local reminder timer. It polls `smart_reminders`, delivers due items as `Reminder` events, and can synthesize `id-ID-GadisNeural` audio without calling a model. Set `life.enabled: false` to stop the timer while leaving proactive work running.

```yaml
life:
  enabled: true
max_proactive_calls_per_day: 8
sleep_hours: "23:00-06:30"
auto_tts: true
tts_voice: id-ID-GadisNeural
proactive_interval_seconds: 30
proactive_debounce_seconds: 20
proactive_briefing: "0 9 * * 1-5"
```

Set `max_proactive_calls_per_day: 0` to disable proactive calls.

## Voice notes

`/voice on` streams replies as speech. Text is cleaned of code fences, inline code, URLs, and Markdown, split into sentences, synthesized with Edge TTS, and played locally. On Telegram the same setting sends an OGG/Opus voice note via `sendVoice`, falling back to MP3 audio when `ffmpeg` is unavailable. Default voice: `id-ID-GadisNeural`.

## Approval modes

| Mode | Behavior |
|---|---|
| `smart` | Read-only tools and read-only MCP tools run freely. Destructive shell patterns and out-of-workspace writes ask first. |
| `manual` | Every shell, write, edit, non-read-only MCP call, and checkpoint restore asks first. |
| `off` | No prompts. Use only in a disposable environment. |

## Architecture

```mermaid
flowchart LR
    TUI[TUI · ratatui] --> RT[Agent runtime]
    TG[Telegram gateway] --> RT
    CLI[Headless CLI] --> RT
    RT --> P[Provider gateways]
    RT --> T[Toolbox]
    T --> MCP[MCP servers]
    T --> WS[Workspace]
    RT --> S[(~/.exelyn)]
```

```text
src/
├── main.rs        CLI, setup, portal, model, run, gateway, diagnostics
├── agent.rs       streaming loop, sessions, context, delegation, scheduler
├── providers.rs   four OpenAI-compatible gateways and SSE parsing
├── tools.rs       terminal, files, search, web, memory, skills, cron, checkpoints
├── mcp.rs         stdio MCP client and dynamic tool bridge
├── checkpoints.rs workspace snapshots, restore, purge
├── approvals.rs   risk classifier and approval broker
├── sessions.rs    persistent JSON sessions
├── memory/
│   ├── mod.rs         MEMORY.md / USER.md index and profiling
│   └── contradiction.rs SQLite capsules, FTS5, contradiction detector
├── skills.rs      versioned skill store, search, validation, rollback
├── cron.rs        cron parsing and due-job selection
├── telegram.rs    long polling, approvals, documents, voice
├── tui.rs         ratatui interface and slash commands
├── tts.rs         Edge TTS, speech filtering, playback
├── daemon/
│   ├── living.rs       workspace watcher, budget, sleep, lab, reminder timer
│   └── life_assistant.rs smart_reminders, natural-language schedule parser
├── config.rs      YAML/TOML config, roles, MCP, auth, providers
└── types.rs       messages, tool calls, runtime events
```

The runtime is transport-neutral. The TUI, Telegram gateway, and headless CLI all consume the same `AgentEvent` stream, so streaming text, tool cards, approvals, and sub-agent status behave the same everywhere.

## Data layout

```text
~/.exelyn/
├── config.yaml          # preferred config (config.toml also supported)
├── auth.json            # portal token, mode 0600
├── sessions/            # one JSON file per session
├── memory/              # MEMORY.md, USER.md and daily notes
├── exelyn.db            # memory_capsules, smart_reminders, FTS5 indexes
├── skills/              # versioned skills with assets/ and versions/
├── cron.json            # scheduled jobs
├── checkpoints/         # workspace snapshots and manifests
├── downloads/           # Telegram documents
├── lab/                 # isolated proactive worktrees
├── voice/               # temporary TTS audio
└── proactive_budget.json
```

Set `EXELYN_HOME` to use a different root — ideal for test profiles and isolated setups.

## Development

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo build --release
```

The suite covers configuration, dynamic role allowlists, provider URLs and SSE parsing, approval classification and per-agent overrides, memory profiling, versioned skills, sessions, cron, tool execution, checkpoint restore/purge, a real stdio MCP handshake, TUI helpers, sleep windows, proactive budgets, and speech filtering. The live Edge TTS test is ignored by default: `cargo test edge_network -- --ignored`.

### Publishing a release

The release workflow builds Linux x86_64, macOS Intel/Apple Silicon, and Windows x86_64 assets, then publishes them with `SHA256SUMS`:

```bash
git tag v0.1.0
git push origin v0.1.0
```

Installing does not require the source checkout:

```bash
curl -fsSL https://raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/main/install.sh | bash
```

## Security

- Telegram requires an explicit user allowlist.
- Approval defaults to `smart`.
- Secrets are stored with `0600` permissions where supported.
- The agent executes real commands in the real workspace. Review tool cards before granting `off` mode.
- Never commit `~/.exelyn`, API keys, or bot tokens.

## License

MIT. See [LICENSE](LICENSE). Copyright (c) 2026 EXELYN404.

---

<div align="center">

**Built for the terminal. Designed to keep going.**

If EXELYN AGENT saves you time, give the repo a star — it helps more builders find it.

</div>
