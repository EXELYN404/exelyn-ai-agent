<div align="center">

# EXELYN AGENT

**An autonomous AI agent for your terminal and your browser.**

Plan, execute, inspect, and ship — with a fast CLI, a focused TUI, and a local web GUI that puts the whole agent on one screen.

[Quick start](#quick-start) · [Web GUI](#web-gui) · [CLI](#cli) · [Skills](#skills) · [Automation](#automation)

</div>

---

## What it is

EXELYN AGENT is a local-first coding and operations agent. You describe an outcome; it reads the workspace, runs commands, edits files, searches the web, and reports back with a clear trail of every tool call it made.

It is built for people who live in a terminal but occasionally want a proper interface: the same agent runs behind `exelyn`, `exelyn tui`, and `exelyn web`.

```
  ░█▀▀░█░█░█▀▀░█░░░█░█░█▀█░░░█▀█░█▀▀░█▀▀░█▀█░▀█▀
  ░█▀▀░▄▀▄░█▀▀░█░░░░█░░█░█░░░█▀█░█░█░█▀▀░█░█░░█░
  ░▀▀▀░▀░▀░▀▀▀░▀▀▀░░▀░░▀░▀░░░▀░▀░▀▀▀░▀▀▀░▀░▀░░▀░
```

## Highlights

| | |
|---|---|
| **Modern CLI & TUI** | Hairline panels, generous spacing, a live status bar, and collapsible tool-execution blocks. Dark-first palette with cyan, emerald, and violet accents. |
| **Local Web GUI** | `exelyn web` serves a three-column workspace at `http://127.0.0.1:9119`: sessions, streaming chat, and a file/terminal/log inspector. No cloud account required. |
| **Persistent memory** | Project notes, session history, and learned preferences survive restarts and follow you between CLI and web. |
| **Real execution** | Terminal commands, file reads and writes, patches, search, and browser automation — each surfaced as an inspectable tool card. |
| **Skills** | A large catalog of on-demand capabilities. Enable, disable, and inspect them from the CLI or the web GUI. |
| **Automation** | Cron-style jobs that run the agent on a schedule, with pause, resume, and manual trigger from either interface. |
| **Bring your own model** | OpenRouter, OpenAI, Anthropic, Gemini, DeepSeek, Groq, or any OpenAI-compatible endpoint. Keys stay on your machine. |

## Quick start

### From source

The pinned dependency set targets **Python 3.14**. Use `uv` so the correct
interpreter is provisioned automatically:

```bash
curl -LsSf https://astral.sh/uv/install.sh | sh
source ~/.local/bin/env

git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent

uv venv --python 3.14
source .venv/bin/activate
uv pip install -e .

exelyn setup      # choose a provider and paste an API key
exelyn            # start the interactive CLI
```

> Python 3.11–3.13 can run the source, but `pip install -e .` will not install
> the pinned core dependencies there. Use Python 3.14 or `bash scripts/install.sh`.
>
> **Debian/Ubuntu/ChromeOS:** if you create the environment manually with
> `python3 -m venv` and see `ensurepip is not available`, install the matching
> venv package first (for example `sudo apt install python3.13-venv`).

### With the installer

```bash
git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent
bash scripts/install.sh
```

The installer sets up an isolated environment, links the `exelyn` and `exelyn-agent` commands, and runs the first-time setup wizard.

> Requires Python 3.11–3.14. Windows, macOS, and Linux are supported.

## Web GUI

```bash
exelyn web
```

Opens `http://127.0.0.1:9119` in your default browser.

```bash
exelyn web --port 8080          # different port
exelyn web --host 0.0.0.0       # expose on the LAN (prints an access token)
exelyn web --no-open            # headless
```

`exelyn dashboard` is an alias for `exelyn web`.

The interface is a single responsive page with three regions:

- **Sidebar** — new session, chat history, and navigation for Chat, Skills, Automation, and Settings.
- **Main** — streaming assistant output, markdown and code rendering, and tool-call cards for bash, file reads/writes, and searches.
- **Inspector** — browse workspace files, open a file preview, run a terminal command, or watch live server events.

Settings, model selection, API keys, skill toggles, and cron jobs are all editable from the browser. No terminal round-trip needed.

## CLI

```bash
exelyn                      # interactive CLI
exelyn "fix the failing tests"
exelyn --tui                # full-screen terminal UI
exelyn web                  # local web GUI
exelyn model                # switch model and provider
exelyn status               # health of every component
exelyn cron list            # scheduled jobs
exelyn --help               # all commands
```

Useful flags:

| Flag | Purpose |
|---|---|
| `-m, --model` | Override the model for one run |
| `--provider` | Override the inference provider |
| `-t, --toolsets` | Restrict the tools available to the agent |
| `--resume` | Continue a previous session |
| `--yolo` | Skip approval prompts (use with care) |
| `--safe-mode` | Disable risky tools |

## Portals

EXELYN AGENT can sign in through a portal instead of an API key. List the available portals and switch the active one:

```bash
exelyn portal list
exelyn portal use hermes
exelyn portal login
exelyn portal status
```

The setup wizard, model picker, and login command accept the portal directly:

```bash
exelyn setup --portal hermes
exelyn model --portal hermes
exelyn auth add exelyn --portal hermes
```

Exelyn Portal is shown as **coming soon**. Hermes Portal remains available for existing subscriptions and keeps its own saved login, so switching portals never signs you out of the other one. The same picker appears in `exelyn web` under **Settings → Portal**.

## Configuration

EXELYN AGENT keeps its state in `~/.exelyn`:

```
~/.exelyn/
├── config.yaml      # model, provider, agent settings
├── .env             # provider credentials
├── sessions/        # conversation history
├── cron/            # scheduled jobs and output
└── webgui/          # web sessions and UI state
```

Edit settings interactively with `exelyn setup`, or open **Settings** in the web GUI. The GUI writes the same `config.yaml` and `.env` files the CLI reads, so a model chosen in the browser is immediately available on the command line.

## Skills

Skills are small, self-contained capabilities the agent loads only when relevant. List and manage them with:

```bash
exelyn skills list
exelyn skills inspect <name>
```

The web GUI's **Skills** page shows the full catalog with descriptions and one-click enable/disable.

## Automation

Schedule recurring work without leaving the agent:

```bash
exelyn cron add "0 9 * * 1-5" "Summarize yesterday's CI failures"
exelyn cron list
exelyn cron run <job-id>
```

The **Automation** page in the web GUI exposes the same store: create a job, pause it, resume it, trigger a run, or delete it.

## Project layout

```
agent/               core agent loop, tools, memory, model routing
exelyn_cli/          CLI entrypoints, banner, skin engine, web GUI
exelyn_cli/webgui/   self-contained local web server and static UI
exelyn_platform/     gateway and platform integrations
skills/              bundled skill catalog
optional-skills/     opt-in skill catalog
cron/                scheduler and job store
ui-tui/              terminal UI (TypeScript)
tests/               unit, integration, and end-to-end suites
```

## Development

```bash
pip install -e .
pytest tests/ -q
```

The web GUI has no build step: `exelyn_cli/webgui/static/` is plain HTML, CSS, and JavaScript served directly by the Python process.

## License

MIT. See [LICENSE](LICENSE).
