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
- **Multi-Agent Swarm** — split a mission across five specialist cat agents that work in
  parallel, with a live terminal board and an interactive web workspace.
- **Local web GUI** — chat, sessions, skills, automation, a file browser, a terminal, and
  live logs in one responsive dashboard.
- **Four AI portals** — connect Hermes Portal (recommended), EXELYN Portal, Kilo Code, or
  OpenCode once and pull the model catalogue directly from each gateway.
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

Choose one of the four portals, or pick **Other provider** if you already have an OpenAI,
Anthropic, OpenRouter, or custom OpenAI-compatible endpoint.

The fastest one-line route for Hermes Portal:

```bash
exelyn setup --portal hermes
```

EXELYN Portal also accepts a quick-connect key:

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

The authentication method differs by gateway: Hermes Portal and EXELYN Portal use
device-code browser approval, while Kilo Code and OpenCode use API keys. The CLI and the web
GUI expose the same flow for both methods.

| Portal | Provider id | Auth | Key environment variable |
|---|---|---|---|
| **Hermes Portal** (recommended) | `hermes` | Device-code OAuth | `HERMES_API_KEY` |
| **EXELYN Portal** (optional) | `exelyn` | Browser device approval or `sk-exelyn-...` key | `EXELYN_API_KEY` |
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

### Hermes Portal (recommended)

Hermes Portal is the primary route. The CLI prints a verification URL and code, waits for
approval, and stores the OAuth state in `~/.exelyn/auth.json`. The web GUI shows the same
**Approve in browser** action, starts the device flow, and polls until the approval completes.

```bash
exelyn portal login hermes
```

### EXELYN Portal (optional)

EXELYN Portal is an optional route alongside Hermes Portal. It supports two connection styles:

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
exelyn swarm "build a small REST API"   # run the parallel cat swarm
exelyn swarm --simulate "demo mission"  # deterministic board demo, no model calls
```

Inside the TUI, the status bar shows the active portal/model, the current workspace, and the
connection state. Assistant replies stream with syntax highlighting, while tool calls appear
as compact cards you can expand when you need the full command or output.

Keyboard shortcuts:

- `Enter` sends a prompt.
- `Shift+Enter` inserts a newline.
- `Ctrl+C` interrupts the current turn.
- `Ctrl+L` clears the screen.

## Multi-Agent Swarm

`exelyn swarm` turns one mission into a small parallel team. A **Lead** cat decomposes the
work, five specialists execute in isolated directories, and the Lead merges their results
into `SWARM_REPORT.md`.

```bash
exelyn swarm "buatkan contoh struktur proyek REST API sederhana"
exelyn swarm --plain "audit the auth flow"      # line output for CI or non-TTY shells
exelyn swarm --json "map the repository"        # one JSON event per line
exelyn swarm --simulate "demo"                  # deterministic demo, no model calls
exelyn swarm --max-parallel 3 "ship the feature"
```

If no model is configured, the command automatically falls back to the simulation so the
board, event stream, and report are still usable.

### Automatic routing in chat

You do not have to remember the command. In an interactive `exelyn` session, the router
checks each message before the normal agent starts:

- questions, small edits, and single-file work stay on **one agent**;
- missions with several independent workstreams (frontend + backend + tests + docs), a
  full-app/refactor request, or an explicit “pakai swarm” launch the five specialists;
- the cats and their status lines appear in the same terminal transcript.

Disable or tune it in `config.yaml`:

```yaml
swarm:
  auto_route: true      # false = always use one agent
  auto_threshold: 0.5   # higher = more conservative
  max_parallel: 4
  step_delay: 0.12
```

The explicit commands still work and always win over automatic routing:

```bash
exelyn swarm "..."          # force the cat board
exelyn swarm --simulate "..."  # deterministic demo
```

### The six cats

Each role is a different breed with its own coat pattern, eye colour, silhouette, and
accessory — not one cat recoloured six times.

| Role | Breed | Coat & eyes | Personality |
|---|---|---|---|
| **Lead** | Exelyn Tuxedo Cat | Black `#18181B`, white bib `#F8FAFC`, gold eyes `#FACC15`, crown & bow tie | Decisive, orderly, keeps the team on mission |
| **Architect** | Siamese Blueprint Cat | Cream `#FDE68A`, dark points `#78350F`, sapphire eyes `#06B6D4`, thin glasses | Precise, clever, designs the system |
| **Frontend** | Calico Artist Cat | White with orange `#FB923C` and black patches, violet eyes `#A855F7`, beret | Creative, expressive, paints the interface |
| **Backend** | Russian Blue Engineer Cat | Blue-silver `#64748B` / `#475569`, emerald eyes `#10B981`, technical visor | Calm, sturdy, builds servers and APIs |
| **Researcher** | Ginger Tabby Explorer Cat | Warm orange `#F97316` with `#EA580C` stripes, sky eyes `#38BDF8`, magnifier | Curious, nimble, hunts documentation |
| **QA** | Black Void Security Cat | Deep black with `#1E1B4B` contour, amber eyes `#F59E0B`, shield & check | Meticulous, watchful, hunts bugs |

The CLI renders a responsive 1–3 column board with **TrueColor 20×20 half-block pixel art**
(`▀` foreground over background), per-role accents, a live timer, a status pill, the current
action, a short thought ticker, and a progress bar. Each breed has `idle`, `working`, and
`done` frames: open eyes and a swaying tail, focused eyes with typing paws and particles, and
happy eyes with a green check. `rich` is used when available; otherwise the command prints the
same events as plain lines.

The web board receives the same matrices from `GET /api/swarm/sprites` and renders them as
crisp SVG rectangles (`shape-rendering="crispEdges"`) at 20×20. Thinking cards tilt with a
glowing thought bubble, coding cards bounce while the keyboard glows, running-tool cards pulse
their visor/eye glow, and completed cards bounce with confetti and a `COMPLETED` badge.

### Event stream

Every status change is a JSON event:

```json
{
  "type": "agent",
  "agent_id": "backend",
  "role": "backend",
  "name": "Russian Blue Backend",
  "status": "running_tool",
  "current_action": "write_file: backend/api.py",
  "tool_name": "write_file",
  "target_file": "backend/api.py",
  "progress": 72,
  "elapsed_sec": 12.4,
  "thought_snippet": "Wiring validation and errors…"
}
```

Statuses are `idle`, `thinking`, `coding`, `running_tool`, `waiting`, `done`, and `error`.
The web GUI consumes the same events from `GET /api/swarm/stream` (Server-Sent Events), and
`GET /api/swarm/state` returns the current board plus recent history.

### Isolation and safety

- Each worker writes under `.exelyn/swarm/<run-id>/<role>/` inside the workspace.
- The Lead writes the merged report and `run.json` through a per-path file lock.
- Worker results are separate, so two cats never write the same file at the same time.
- `exelyn swarm --simulate` never calls a model and is safe for tests and demos.

### Web Cat Board

Open `exelyn web` and click the **Cat Board** card in the left sidebar, or send a complex
mission in **Chat** — the router detects it, starts the swarm, and opens the **Swarm Room**
automatically. You can also enter a mission in the room and click **Launch swarm**. The board
shows:

- a mission header with active cats, total progress, and elapsed time;
- interactive breed cards with crisp 20×20 pixel-art SVG, breed and role labels, status pill,
  live action, target file/tool, thought preview, and progress bar;
- a right-side **Agent** inspector: click any cat to see its full thought stream, tool history,
  target file, and live file preview;
- a **Chat View** toggle for the normal conversation surface.

In **Settings → Swarm Role Models**, pin a different provider and model to each cat. Leave a
row blank to inherit the main model.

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

- **Chat** with streaming assistant output and interactive tool-call cards. Complex missions
  automatically switch to the **Swarm Room** and stream the cat board.
- **Sessions** — create, revisit, and delete conversations from the left sidebar.
- **Portals** — connect Hermes Portal with browser approval, connect EXELYN Portal with browser
  approval or a key, connect Kilo Code or OpenCode, switch the active portal, and load the live
  model list.
- **Settings** — choose a provider and model, save an API key, and override a base URL.
- **Skills** — see every bundled and optional skill, and toggle it on or off.
- **Automation** — create, pause, resume, run, and delete cron jobs.
- **Swarm** — launch a parallel cat team and inspect every agent live.
- **Inspector** — browse files, read a file, run a shell command in the workspace, follow
  recent server events, and inspect a selected swarm agent.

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

<workspace>/.exelyn/swarm/<run-id>/
├── architect/        # isolated worker output
├── frontend/
├── backend/
├── researcher/
├── qa/
├── SWARM_REPORT.md   # merged Lead report
└── run.json          # machine-readable run record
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
