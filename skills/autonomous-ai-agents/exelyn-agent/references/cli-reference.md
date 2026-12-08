# Exelyn CLI Reference

Live sources when anything looks stale: `exelyn --help`, `exelyn <command> --help`,
https://exelynagent.com/docs/reference/cli-commands

### Global Flags

```
exelyn [flags] [command]        (no subcommand = interactive chat)

  --version, -V             Show version
  -z, --oneshot PROMPT      One-shot: print ONLY the final response (for scripts/pipes)
  -m MODEL  --provider P    Model/provider override for this invocation
  -t, --toolsets LIST       Comma-separated toolsets for this invocation
  --resume, -r SESSION      Resume session by ID or title
  --continue, -c [NAME]     Resume by name, or most recent session
  --worktree, -w            Isolated git worktree mode (parallel agents)
  --skills, -s SKILL        Preload skills (comma-separate or repeat)
  --profile, -p NAME        Use a named profile
  --yolo                    Skip dangerous command approval
  --tui / --cli             Force the Ink TUI / classic REPL
  --ignore-rules            Skip AGENTS.md/SOUL.md/memory/skill injection
  --safe-mode               Disable ALL customizations (troubleshooting)
  --pass-session-id         Include session ID in system prompt
```

### Chat

```
exelyn chat [flags]
  -q, --query TEXT          Single query, non-interactive
  --image PATH              Attach a local image to a single query
  -Q, --quiet               Suppress banner, spinner, tool previews
  --checkpoints             Enable filesystem checkpoints (/rollback)
  --max-turns N             Cap tool-calling iterations
  --source TAG              Session source tag (default: cli)
```
(plus the global flags above)

### Configuration

```
exelyn setup [section]      Wizard (model|tts|terminal|gateway|tools|agent)
exelyn model                Interactive model/provider picker
exelyn fallback [add|remove|list]  Fallback provider chain
exelyn config [show|edit|get|set|unset|path|env-path|check|migrate]
exelyn login / logout       OAuth sign-in / clear stored auth
exelyn doctor [--fix]       Check dependencies and config
exelyn status [--full]      Component summary (--full: every section)
```

### Tools & Skills

```
exelyn tools [list|enable NAME|disable NAME]   Per-platform toolsets (curses UI with no args)

exelyn skills list|browse|search QUERY|inspect ID
exelyn skills install ID    Hub identifier OR a direct https://…/SKILL.md URL
exelyn skills config        Enable/disable skills per platform
exelyn skills check|update|uninstall|publish PATH
exelyn skills tap add REPO  Add a GitHub repo as a skill source
exelyn bundles              Skill bundles (one /<name> alias loads several skills)
```

### MCP Servers

```
exelyn mcp add NAME (--url or --command) | remove | list | test NAME
exelyn mcp add NAME --url URL --auth oauth   Remote server with OAuth sign-in
exelyn mcp configure NAME             Toggle tool selection
exelyn mcp-serve                      Run Exelyn as an MCP server (mcp-serve plugin)
```
Details (transport, tool discovery): `references/native-mcp.md`.

### Gateway (Messaging Platforms)

```
exelyn gateway run|install|start|stop|restart|status|setup
```

20+ platforms: Telegram, Discord, Slack, WhatsApp (Baileys + Business Cloud API), iMessage (Photon — `exelyn photon setup`), Signal, Email, SMS, Matrix, Mattermost, Teams, LINE, SimpleX, ntfy, Google Chat, Home Assistant, DingTalk, Feishu, WeCom, Weixin, API Server, Webhooks. Open WebUI connects via the API Server adapter. Most adapters ship under `plugins/platforms/`.
Docs: https://exelynagent.com/docs/user-guide/messaging/

### Sessions

```
exelyn sessions list|browse|rename ID TITLE|delete ID|export OUT|prune|stats
```

### Cron / Webhooks

```
exelyn cron list|create SCHED|edit ID|pause|resume|run ID|remove|status
    Schedules: '30m', 'every 2h', '0 9 * * *', ISO timestamp
exelyn webhook subscribe NAME|list|remove NAME|test NAME
```
Webhook payloads/routes: `references/webhooks.md`.

### Profiles

```
exelyn profile list|create NAME (--clone|--clone-all|--clone-from)|use|show|delete
exelyn profile rename A B | alias NAME | export NAME | import FILE
exelyn profile migrate-identity A B   Retry a completed rename's session/routing identity migration
```

### Credentials & Pools

```
exelyn auth                 Interactive credential manager
exelyn auth add [PROVIDER]  Add OAuth or API-key credential (exelyn, openai-codex, qwen-oauth, …)
exelyn auth list|remove P IDX|reset PROVIDER|status
```
Multiple credentials per provider form a pool that rotates automatically and skips exhausted keys.

### Other

```
exelyn desktop / gui        Native desktop app
exelyn dashboard            Web admin panel + embedded chat (--stop / --status)
exelyn proxy                OpenAI-compatible local proxy backed by an OAuth provider
exelyn portal               Quick setup / sign in via Hermes Portal
exelyn kanban <verb>        Multi-agent work-queue board
exelyn project              Named multi-folder workspaces (see references/projects-and-folders.md)
exelyn skin list|use|set    Switch/tweak skins (see references/themes.md)
exelyn pets <verb>          Pet mascots (see references/petdex.md)
exelyn memory setup|status|off|reset   Memory provider
exelyn secrets bitwarden|onepassword   External secret stores
exelyn moa                  Mixture-of-Agents slots
exelyn hooks / security / backup / import / checkpoints / console
exelyn logs [-f] [errors]   View agent/error logs
exelyn send                 One-off message through a gateway platform
exelyn pairing / plugins / insights / journey / computer-use
exelyn acp                  ACP server (IDE integration)
exelyn completion bash|zsh|fish
exelyn update / uninstall
```

Plugin- and provider-supplied subcommands (e.g. `exelyn photon setup`) only appear once their plugin is installed/active. Importing from OpenClaw, Claude Code, Codex CLI or Cursor (`exelyn import-agent <agent>`, plus the older `exelyn claw migrate|cleanup`) comes from the `agent-importers` plugin; a fresh `exelyn setup` that finds one of those agents offers to install it.

### Where to Find Things

| Looking for... | Location |
|---|---|
| Config options | `exelyn config edit` · [Configuration docs](https://exelynagent.com/docs/user-guide/configuration) |
| Tools / toolsets | `exelyn tools list` · [Tools reference](https://exelynagent.com/docs/reference/tools-reference) |
| Skills catalog | `exelyn skills browse` · [Skills catalog](https://exelynagent.com/docs/reference/skills-catalog) |
| Provider setup | `exelyn model` · [Providers guide](https://exelynagent.com/docs/integrations/providers) |
| Env variables | `exelyn config env-path` · [Env vars reference](https://exelynagent.com/docs/reference/environment-variables) |
| Gateway logs | `~/.exelyn/logs/gateway.log` (or `exelyn logs`) |
| Sessions | `exelyn sessions browse` (reads state.db) |
