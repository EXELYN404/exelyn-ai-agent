<div align="center">

# EXELYN AGENT

**An autonomous AI agent for your terminal and your local browser.**

Plan, write code, run commands, inspect files, and automate recurring work — with a clean
CLI/TUI and a local web GUI that stay out of your way.

[Quick start](#quick-start) · [Portals](#portals--quick-connect) · [CLI](#cli-and-tui) · [Web GUI](#local-web-gui) · [Configuration](#configuration) · [License](#license)

</div>

---

## What is EXELYN AGENT?

EXELYN AGENT is a local-first autonomous agent. You give it a goal in natural language; it
reads your workspace, edits files, runs terminal commands, searches the web, and reports back
with a trace of every tool call it made.

It runs as a normal command-line program on Linux, macOS, and Windows (WSL), keeps its state
in `~/.exelyn`, and never requires a hosted control plane. You can drive it from the terminal
or from `exelyn web`, a lightweight local dashboard served on `127.0.0.1:9119`.

The interface is built around three ideas:

- **Clarity over noise.** A compact status bar, hairline borders, and generous spacing.
- **Visible work.** Tool calls stream as small, collapsible cards instead of a wall of logs.
- **Local control.** Keys, sessions, skills, and automation jobs live on your machine.

## Highlights

- **Modern CLI/TUI** — a dark, minimal terminal surface with a live status bar, streaming
  assistant output, syntax-highlighted code, and compact tool-execution blocks.
- **Local web GUI** — chat, sessions, skills, automation, a file browser, a terminal, and
  live logs in one responsive dashboard.
- **Four AI portals** — connect EXELYN Portal, Hermes Portal, Kilo Code, or OpenCode once and pull the
  model catalogue directly from each gateway.
- **Persistent memory** — project notes, session history, and user preferences survive
  restarts.
- **Terminal and file tools** — run commands, read and write files, search a repository, and
  inspect diffs without leaving the conversation.
- **Skills** — load reusable capabilities on demand and enable or disable them per workspace.
- **Automation** — schedule recurring agent runs with standard five-field cron expressions.
- **LAN-ready dashboard** — bind `exelyn web --host 0.0.0.0` when you want to open the same
  dashboard from a phone or another machine on your network.

## Quick start

### Requirements

- Python 3.11 or newer
- Git
- A terminal that supports 256 colours (recommended)

### Install

```bash
git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent
python -m venv .venv
source .venv/bin/activate
pip install -e .
```

On Windows PowerShell:

```powershell
git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent
py -m venv .venv
.\.venv\Scripts\Activate.ps1
pip install -e .
```

### Connect a portal

```bash
exelyn setup
```

Choose one of the three portals, or pick **Other provider** if you already have an OpenAI,
Anthropic, OpenRouter, or custom OpenAI-compatible endpoint.

The fastest one-line route for EXELYN Portal:

```bash
exelyn connect sk-exelyn-your-key
```

### Start the agent

```bash
exelyn
```

### Start the web GUI

```bash
exelyn web
```

Open <http://127.0.0.1:9119>. To expose the dashboard on your LAN:

```bash
exelyn web --host 0.0.0.0
```

The server prints a one-time access token. Open the printed URL, or paste the token into the
dashboard when prompted.

## Portals & quick connect

EXELYN AGENT treats a **portal** as an account or gateway that can provide models and,
optionally, managed tools. Every portal follows the same lifecycle: reuse an existing login
when possible, authenticate, validate the credential against `/models`, store it under
`~/.exelyn`, mark the portal active, and load the model list.

The authentication method differs by gateway: EXELYN Portal and Hermes Portal use
device-code browser approval, while Kilo Code and OpenCode use API keys. The CLI and the web
GUI expose the same flow for both methods.

| Portal | Provider id | Auth | Key environment variable |
|---|---|---|---|
| **EXELYN Portal** (recommended) | `exelyn` | Browser device approval or `sk-exelyn-...` key | `EXELYN_API_KEY` |
| **Hermes Portal** | `hermes` | Device-code OAuth | `HERMES_API_KEY` |
| **Kilo Code** | `kilocode` | API key | `KILOCODE_API_KEY` |
| **OpenCode** (OpenCode Zen) | `opencode` | API key | `OPENCODE_API_KEY` |

### Automatic local key discovery

When you choose **Kilo Code** or **OpenCode**, EXELYN AGENT first looks for a key that is
already on the machine:

- **Kilo Code** — `KILOCODE_API_KEY`, `KILO_API_KEY`, and config files under
  `~/.kilocode/`, `~/.config/kilo/`, or `~/.kilo/`.
- **OpenCode** — `OPENCODE_API_KEY`, `OPENCODE_ZEN_API_KEY`, and
  `~/.local/share/opencode/auth.json`, `~/.config/opencode/auth.json`, or
  `~/.opencode/auth.json`.

A candidate is imported only after it returns a non-empty model list from the gateway's
`/models` endpoint. If nothing valid is found, the CLI opens the provider dashboard in your
browser and shows a masked prompt ready for a pasted key. In the web GUI, use **Auto-detect
local key** or click **Save & connect** with an empty field to run the same check.

### EXELYN Portal

EXELYN Portal is the primary route. It supports two connection styles:

1. **Browser approval (device authorization).** The CLI prints a short code and opens the
   approval page. Sign in, click **Approve**, and the CLI receives a key automatically.
2. **Quick connect API key.** Paste a key created at
   <https://exelyn-ai-cloud.vercel.app/dashboard/portal>.

```bash
# Interactive: choose browser approval or paste a key
exelyn portal login exelyn

# One-line quick connect
exelyn connect sk-exelyn-your-key
```

The key is written to `~/.exelyn/.env` with `0600` permissions. The portal dashboard also
shows your monthly quota and lets you revoke keys.

### Hermes Portal

Hermes Portal keeps the original device-code login. The CLI prints a verification URL and
code, waits for approval, and stores the OAuth state in `~/.exelyn/auth.json`. The web GUI
shows the same **Approve in browser** action, starts the device flow, and polls until the
approval completes.

```bash
exelyn portal login hermes
```

### Kilo Code

```bash
exelyn portal login kilocode
```

The Kilo flow validates the key against the Kilo AI Gateway's `/models` endpoint and saves
it as the `kilocode` provider.

### OpenCode

```bash
exelyn portal login opencode
```

The OpenCode flow validates the key against the Zen gateway's `/models` endpoint, saves it
locally, sets the provider as active, and then lets you pick a default model from the live
catalogue.

### Switching portals

```bash
exelyn portal list          # status for all four
exelyn portal use hermes    # switch without deleting other keys
exelyn portal info          # active portal, provider, base URL, model
exelyn portal open          # open the portal dashboard
```

Switching portals never deletes another portal's credentials. Use
`exelyn portal use exelyn` to switch back.

## CLI and TUI

```bash
exelyn                 # start a chat session
exelyn model           # choose a provider and model
exelyn setup           # full setup wizard
exelyn setup --portal  # one-shot portal setup
exelyn portal          # portal menu
exelyn connect KEY     # EXELYN Portal quick connect
exelyn doctor          # environment and credential checks
exelyn cron            # manage scheduled runs
exelyn skills          # inspect and manage skills
```

Inside the TUI, the status bar shows the active portal/model, the current workspace, and the
connection state. Assistant replies stream with syntax highlighting, while tool calls appear
as compact cards you can expand when you need the full command or output.

Keyboard shortcuts:

- `Enter` sends a prompt.
- `Shift+Enter` inserts a newline.
- `Ctrl+C` interrupts the current turn.
- `Ctrl+L` clears the screen.

## Local web GUI

`exelyn web` serves a dependency-free single-page app and a small JSON/SSE API. Nothing is
compiled at runtime and no external CDN is required.

```bash
exelyn web
exelyn web --port 9119
exelyn web --host 0.0.0.0
exelyn web --no-open
```

What you can do from the dashboard:

- **Chat** with streaming assistant output and interactive tool-call cards.
- **Sessions** — create, revisit, and delete conversations from the left sidebar.
- **Portals** — connect EXELYN Portal with browser approval or a key, connect Hermes, Kilo Code, or
  OpenCode, switch the active portal, and load the live model list.
- **Settings** — choose a provider and model, save an API key, and override a base URL.
- **Skills** — see every bundled and optional skill, and toggle it on or off.
- **Automation** — create, pause, resume, run, and delete cron jobs.
- **Inspector** — browse files, read a file, run a shell command in the workspace, and follow
  recent server events.

The dashboard is dark by default, uses `JetBrains Mono`/`Fira Code` for code and terminal
surfaces, and collapses cleanly to a single column on phones.

### LAN access

When `--host` is not a loopback address, the server generates an access token and prints it
in the URL. Keep that token private. The dashboard is intended for a trusted local network;
put it behind a reverse proxy with TLS if you need remote access.

## Configuration

Everything lives under `~/.exelyn`:

```text
~/.exelyn/
├── config.yaml       # model, agent, and UI configuration
├── .env              # API keys (mode 0600)
├── auth.json         # portal and OAuth state
├── webgui/           # dashboard sessions, disabled skills, local state
├── logs/             # agent and tool logs
└── sessions/         # conversation history
```

Override the home directory with `EXELYN_HOME`:

```bash
EXELYN_HOME=/path/to/profile exelyn
```

Useful environment variables:

| Variable | Purpose |
|---|---|
| `EXELYN_HOME` | Profile directory (default `~/.exelyn`) |
| `EXELYN_API_KEY` | EXELYN Portal key |
| `EXELYN_PORTAL_BASE_URL` | Override the EXELYN Portal origin |
| `EXELYN_INFERENCE_BASE_URL` | Override the EXELYN inference base URL |
| `HERMES_API_KEY` | Hermes Portal key (legacy device login stores OAuth state instead) |
| `KILOCODE_API_KEY` | Kilo Code gateway key |
| `OPENCODE_API_KEY` | OpenCode Zen key |
| `OPENCODE_ZEN_BASE_URL` | Override the OpenCode Zen base URL |

## Development

```bash
python -m venv .venv
source .venv/bin/activate
pip install -e ".[dev]"
pytest
ruff check .
```

The web GUI assets are plain HTML, CSS, and JavaScript in
`exelyn_cli/webgui/static/`. Edit them directly; there is no build step.

## Security

- Portal keys are stored locally in `~/.exelyn/.env` with owner-only permissions.
- The dashboard binds to loopback by default.
- Non-loopback binds require a generated access token.
- File and terminal APIs are restricted to the current workspace.
- Never commit `.env`, `auth.json`, or a profile directory to version control.

Report security issues privately to the repository owner rather than opening a public issue.

## Contributing

Issues and pull requests are welcome. Keep changes focused, include a test when behaviour
changes, and run `pytest` plus `ruff check .` before opening a pull request.

## License

MIT. See [LICENSE](LICENSE).

Copyright © 2026 EXELYN404.
