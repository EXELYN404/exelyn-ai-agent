# EXELYN AGENT

**EXELYN AGENT** is an autonomous AI agent for the terminal and the local web.
It keeps a persistent workspace, calls tools, manages skills, and can run
scheduled or multi-agent work without leaving the machine.

Built and maintained by **EXELYN404**.
Repository: <https://github.com/EXELYN404/exelyn-ai-agent>

---

## Why EXELYN

- **Native terminal UI** — a full-screen TUI with streaming replies, a live agent
  dock, session history, paging, search, replay, and keyboard-first controls.
- **Local web dashboard** — configure providers, models, skills, sessions, and
  automation from a browser. No terminal commands required after setup.
- **Terminal and file tools** — run shell commands, read and write files, search
  a workspace, and keep every action visible in the transcript.
- **Persistent memory** — sessions, checkpoints, and workspace context survive
  restarts.
- **Skills** — reusable instructions and tool bundles that the agent can load
  when a task needs them.
- **Cron and automation** — schedule recurring work or connect event-driven
  workflows.
- **Multi-agent delegation** — split a goal across researcher, builder, and
  verifier roles while the main session stays in control.
- **Voice input and spoken output** — speech is streamed from assistant prose as
  it arrives; code blocks and terminal output are never read aloud.

## Requirements

- Python 3.14
- Node.js 24+ for the terminal UI and web assets
- pnpm 12
- A model provider: an API key for a hosted provider, or a local compatible
  endpoint

## Install

```bash
git clone https://github.com/EXELYN404/exelyn-ai-agent.git
cd exelyn-ai-agent
uv sync --python 3.14
uv run exelyn setup
```

`exelyn setup` stores the provider, model, and optional voice settings in
`~/.exelyn`.

## Run

Open the native terminal UI:

```bash
uv run exelyn --tui
```

Run one prompt without the full-screen UI:

```bash
uv run exelyn run "summarise the changes in this workspace"
```

Open the local web dashboard:

```bash
uv run exelyn web
```

The dashboard binds to loopback by default. Use `--host 0.0.0.0` only when you
intend to expose it on your network, and set an access token when you do.

## Common commands

```text
exelyn --tui              open the terminal UI
exelyn run <prompt>       run one prompt and print the streamed reply
exelyn web                start the local dashboard
exelyn setup              configure provider, model, and voice
exelyn model              list or switch the active model
exelyn memory             show persistent-memory statistics
exelyn checkpoint         create, list, or restore workspace checkpoints
exelyn cron               manage scheduled jobs
exelyn skills             inspect and manage skills
```

Inside the TUI, type `/help` for the complete command list. Useful entries
include `/model`, `/skills`, `/voice`, `/sessions`, `/checkpoint`, and `/cron`.

## Project layout

| Path | Purpose |
|---|---|
| `exelyn_cli/` | command line, setup, sessions, and launch code |
| `tui_gateway/` | gateway that powers the terminal UI |
| `ui-tui/` | terminal UI source |
| `agent/` | agent loop, providers, and tool orchestration |
| `tools/` | built-in tools |
| `skills/` | bundled skills |
| `web/` | local web dashboard |
| `speech/` | speech input and text-to-speech |

## Development

```bash
uv sync --python 3.14
pnpm install --filter exelyn-tui...
pnpm --dir ui-tui run build
uv run exelyn --tui --dev
```

Run the Python test suite with `uv run pytest`.
Build the TUI with `pnpm --dir ui-tui run build`.
Build the web dashboard with `pnpm --dir web run build`.

## Security

EXELYN executes commands on the machine where it runs. Review tool calls before
approving them, keep the dashboard on loopback unless you add authentication,
and never commit provider keys or local configuration.

## License

MIT. The original MIT notice is preserved in [LICENSE](LICENSE), with EXELYN404
copyright added for this distribution.
