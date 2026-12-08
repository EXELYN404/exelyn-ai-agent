# EXELYN AGENT

**An autonomous AI agent for the terminal and the local web.**

EXELYN AGENT reads your workspace, edits files, runs commands, searches the web, and streams every tool call back to you. It runs locally, keeps its state in `~/.exelyn`, and gives you two first-class surfaces: a modern TUI for daily work and a local Web GUI for visual inspection.

```text
exelyn          # opens the TUI
exelyn web      # opens the local Web GUI at http://127.0.0.1:9119
```

## Highlights

- **Modern TUI by default** — a fixed multi-agent sidebar, a clean banner/status header, a large chat transcript with collapsible tool cards, and a full-width composer.
- **Local Web GUI** — chat, sessions, skills, automation, file browser, terminal, live logs, and the Swarm Room; responsive on phone and desktop.
- **Multi-agent cat swarm** — a Lead and five specialists work in parallel and report back through the sidebar and the Web Swarm Room.
- **One-question setup** — choose EXELYN Portal, Kilo Code, OpenCode Zen, or your own provider, pick a model, then enter the TUI, Web GUI, or classic CLI.
- **Persistent memory and sessions** — project notes, conversation history, profiles, checkpoints, and backups.
- **Real tools** — terminal, file read/write, search, browser automation, vision, image/video generation, TTS/STT, MCP, plugins, and skills.
- **Automation** — cron jobs, webhook-driven runs, blueprints, standing goals, and queue/steer controls.
- **Messaging gateway** — Telegram, Discord, Slack, WhatsApp, Signal, Matrix, Email, SMS, Teams, and more.

## Requirements

- Python 3.11+
- Git
- Node.js/pnpm only when modifying the TypeScript frontends; installs use the committed builds
- A terminal with 256 colours for the TUI

## Install

### Recommended: bootstrap installer

```bash
curl -fsSL https://raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/main/scripts/install.sh | bash
```

This installs into `~/.exelyn/exelyn-agent` and publishes the `exelyn` command to `~/.local/bin`.

### From a git clone

Run the installer from inside the clone:

```bash
git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent
bash scripts/install.sh --skip-browser --skip-computer-use
```

This installs the checkout you are standing in, not `~/.exelyn/exelyn-agent`. The TUI and web UI ship prebuilt, so a normal install does not compile frontends. Remove `--skip-browser --skip-computer-use` if you also want Chromium and the computer-use driver.

After either installer:

```bash
export PATH="$HOME/.local/bin:$PATH"
exelyn setup
exelyn --tui
```

`exelyn setup` is required on the first run. It connects a portal or provider and picks a model; the TUI uses that model and its gateway for slash-command completion. If the TUI shows `completion unavailable` or `gateway absent: not ready`, exit it and run `exelyn setup`.

### Manual Python install (development)

```bash
git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent
python -m venv .venv
source .venv/bin/activate
pip install -e .
```

Windows PowerShell:

```powershell
git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent
py -m venv .venv
.\.venv\Scripts\Activate.ps1
pip install -e .
```

## First run

```bash
exelyn setup
```

The short path asks one question:

1. **EXELYN Portal** (recommended) — browser approval or `sk-exelyn-...` API key.
2. **Kilo Code** — Kilo AI Gateway API key.
3. **OpenCode Zen** — OpenCode API key.
4. **Own provider** — OpenAI, Anthropic, OpenRouter, a local server, or any OpenAI-compatible endpoint.

After authentication and model selection, choose where to go:

```text
> Buka TUI (recommended)
  Buka Web GUI lokal
  Mulai classic CLI
  Keluar ke shell
```

Advanced configuration stays out of the happy path:

```bash
exelyn setup --advanced
exelyn setup model
exelyn setup gateway
exelyn setup tools
```

## Surfaces

| Surface | Command | Notes |
|---|---|---|
| TUI | `exelyn` | Default interactive surface. Full-screen layout, fixed multi-agent sidebar, tool cards, streaming. |
| Classic CLI | `exelyn --cli` | Scrollback-friendly REPL for SSH, tmux, pipes, and scripting. |
| Web GUI | `exelyn web` | Local dashboard at `127.0.0.1:9119`; add `--host 0.0.0.0` for LAN. |
| Headless server | `exelyn serve` | Backend for remote clients and the desktop app. |
| Desktop app | `exelyn desktop` | Electron/React workspace. |

The TUI and CLI share the same agent, tools, sessions, and config. The TUI is a shell around the same runtime, not a separate agent.

### TUI layout

```text
┌──────────────────────────────────────────────────────────────┐
│ ┌────────────────┐  ┌──────────────────────────────────────┐ │
│ │  MULTI AGENT   │  │              BANNER                  │ │
│ │  ● Lead        │  └──────────────────────────────────────┘ │
│ │  ● Architect   │  ┌──────────────────────────────────────┐ │
│ │  ● Frontend    │  │                                      │ │
│ │  ● Backend     │  │        CHAT / TOOL CARDS             │ │
│ │  ● Researcher  │  │                                      │ │
│ │  ● QA          │  │                                      │ │
│ └────────────────┘  └──────────────────────────────────────┘ │
│ ┌──────────────────────────────────────────────────────────┐ │
│ │                     INPUT CHAT                           │ │
│ └──────────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────┘
```

The left sidebar is reserved for multi-agent status. Sessions, skills, and automation open from slash commands or the command palette, not from that sidebar.

## Multi-agent swarm

```bash
exelyn swarm "build a small REST API"
exelyn swarm --plain "audit the auth flow"
exelyn swarm --json "map the repository"
exelyn swarm --simulate "demo mission"
exelyn swarm --max-parallel 3 "ship the feature"
```

In an interactive session the router detects complex, multi-workstream requests and can escalate to the swarm automatically. The Web GUI opens the Swarm Room when a swarm starts.

## Portals

| Portal | Auth |
|---|---|
| **EXELYN Portal** | Browser device approval or `sk-exelyn-...` API key |
| **Kilo Code** | `KILOCODE_API_KEY` / `KILO_API_KEY` |
| **OpenCode Zen** | `OPENCODE_API_KEY` / `OPENCODE_ZEN_API_KEY` |

```bash
exelyn portal list
exelyn portal login exelyn
exelyn portal use exelyn
exelyn connect sk-exelyn-your-key
```

Portal credentials live in `~/.exelyn/auth.json`; API keys live in `~/.exelyn/.env` with `0600` permissions.

## Common commands

```bash
exelyn model          # choose provider and model
exelyn doctor         # environment and credential checks
exelyn status         # component status
exelyn sessions       # list sessions
exelyn skills         # inspect and manage skills
exelyn tools          # enable or disable tools
exelyn cron           # scheduled runs
exelyn gateway        # messaging integrations
exelyn update         # update the install
```

## Inside a chat

- `Enter` sends.
- `Shift+Enter` inserts a newline.
- `Ctrl+C` interrupts the turn.
- `Ctrl+P` opens the command palette.
- `/help` lists slash commands.
- `/swarm` starts a multi-agent mission.
- `/resume`, `/skills`, `/cron`, and `/status` cover the common workflows.

## Configuration

- `~/.exelyn/config.yaml` — agent, model, tools, terminal, gateway, memory.
- `~/.exelyn/.env` — API keys and secrets.
- `~/.exelyn/auth.json` — portal OAuth state.
- `~/.exelyn/sessions/` — session database and history.

Run `exelyn config edit` to edit the active profile, or use `exelyn setup <section>` for one area at a time.

## Project layout

```text
exelyn_cli/       CLI, TUI launcher, setup, local web GUI
agent/            agent runtime, tools, swarm, memory, checkpoints
gateway/          messaging adapters and API server
tools/            tool implementations and toolsets
skills/           bundled skills
optional-skills/  optional catalog
plugins/          bundled and platform plugins
ui-tui/           TypeScript TUI
web/              React web app
apps/desktop/     Electron desktop app
website/          documentation site
tests/            Python and TypeScript tests
```

## License

MIT. The original MIT notice is preserved in `LICENSE`; copyright also includes EXELYN404.

## Links

- Repository: <https://github.com/EXELYN404/exelyn-ai-agent>
- Issues: <https://github.com/EXELYN404/exelyn-ai-agent/issues>
