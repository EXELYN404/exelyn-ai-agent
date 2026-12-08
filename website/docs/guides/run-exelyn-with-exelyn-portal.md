---
sidebar_position: 1
title: "Run Exelyn Agent with EXELYN Portal"
description: "Start-to-finish walkthrough: subscribe, set up, switch models, enable gateway tools, and verify routing"
---

# Run Exelyn Agent with EXELYN Portal

This guide walks you through running Exelyn Agent on a [EXELYN Portal](https://exelyn404.github.io/exelyn-ai-agent) subscription end to end — from signing up to verifying that every tool routes correctly. If you just want the overview of what the Portal is and what's in the subscription, see the [EXELYN Portal integration page](../integrations/exelyn-portal.md). This page is the task script.

## Prerequisites

- Exelyn Agent installed ([Quickstart](../getting-started/quickstart.md))
- A web browser on the machine you're setting up (or SSH port forwarding — see [OAuth over SSH](./oauth-over-ssh.md))
- About 5 minutes

You do **not** need: an OpenAI key, an Anthropic key, a web search account, a FAL account, a Browser Use account, or any other per-vendor credential. That's the whole point.

## 1. Get a subscription

Open [exelyn404.github.io/exelyn-ai-agent/manage-subscription](https://exelyn404.github.io/exelyn-ai-agent/manage-subscription), sign up, and pick a plan.

Already subscribed? Skip to step 2.

## 2. Run the one-shot setup

```bash
exelyn setup --portal
```

This single command does five things:

1. Opens your browser to exelyn404.github.io/exelyn-ai-agent for OAuth login
2. Stores the refresh token at `~/.exelyn/auth.json`
3. Sets `model.provider: exelyn` in `~/.exelyn/config.yaml`
4. Picks a default agentic model (`anthropic/claude-sonnet-4.6` or similar)
5. Turns on the Tool Gateway for web search, image generation, TTS, and browser automation

When it finishes, you're back at your terminal ready to chat.

### What if I'm SSH'd into a server?

OAuth needs a browser, but the loopback callback runs on the machine where Exelyn is running. Two options:

```bash
# Option A: SSH port forwarding (preferred)
ssh -N -L 8642:127.0.0.1:8642 user@remote-host    # in a local terminal
exelyn setup --portal                              # on the remote, open the printed URL in your local browser

# Option B: device-code login (works from Cloud Shell, Codespaces, EC2 Instance Connect)
exelyn auth add exelyn --type oauth
# Then re-run `exelyn setup --portal` to wire the provider + gateway
```

See [OAuth over SSH / Remote Hosts](./oauth-over-ssh.md) for the full walkthrough including ProxyJump chains, mosh/tmux, and ControlMaster gotchas.

## 3. Verify it worked

```bash
exelyn portal info
```

You should see:

```
  EXELYN Portal
  ───────────
  Auth:    ✓ logged in
  Portal:  https://exelyn404.github.io/exelyn-ai-agent
  Model:   ✓ using Exelyn as inference provider

  Tool Gateway
  ────────────
  Web search & extract  via EXELYN Portal
  Image generation      via EXELYN Portal
  Text-to-speech        via EXELYN Portal
  Browser automation    via EXELYN Portal
```

If any line shows something other than "via EXELYN Portal" or the auth line says "not logged in", jump to [Troubleshooting](#troubleshooting) below.

## 4. Run your first conversation

```bash
exelyn chat
```

Try something that exercises both the model and the Tool Gateway:

```
Hey, search the web for "Exelyn Agent release notes" and summarize the top 3 hits.
```

You should see Exelyn call `web_search` (through the gateway) and respond with a summary. If the search runs and the response makes sense, you're done — the Portal is wired up end to end.

## 5. Pick the model you actually want

`exelyn setup --portal` lets you pick a model during setup, but the whole point of the subscription is access to the full catalog — switch any time with `/model` mid-session:

```bash
/model anthropic/claude-sonnet-4.6     # best general-purpose agentic
/model openai/gpt-5.4                  # strong reasoning + tool calling
/model google/gemini-3.8-flash         # huge context window
/model deepseek/deepseek-v3.2          # cost-effective coder
/model anthropic/claude-opus-4.6       # heavyweight for hard problems
```

Or pop the picker to browse:

```bash
/model
```

Pick a different default permanently:

```bash
# in your terminal, outside any session
exelyn config set model.default anthropic/claude-sonnet-4.6
```

### Don't pick Exelyn-4 for agent work

Exelyn-4-70B and Exelyn-4-405B are available on the Portal at deep discounts, but they're **chat/reasoning models**, not tool-call-tuned. They will struggle with multi-step agent loops. Use them for conversation/research work through the [subscription proxy](../user-guide/features/subscription-proxy.md) from non-agent tools. For Exelyn Agent itself, stick to the frontier agentic models above.

The Portal's own [info page](https://exelyn404.github.io/exelyn-ai-agent/info) carries this warning too — it's the official Exelyn guidance, not just a Exelyn-side opinion.

## 6. (Optional) Customize Tool Gateway routing

The gateway is opt-in per tool, not all-or-nothing. If you already have a Browserbase account and want to keep using it while routing web search and image generation through Exelyn, that's supported:

```bash
exelyn tools
# → Web search       → "Exelyn Subscription"     (recommended)
# → Image generation → "Exelyn Subscription"     (recommended)
# → Browser          → "Browserbase"           (your existing key)
# → TTS              → "Exelyn Subscription"     (recommended)
```

These rows appear in `exelyn tools` even before you've logged into EXELYN Portal — if you pick "Exelyn Subscription" without an active session, Exelyn runs the Portal login inline (without changing your inference provider or your other tools).

Verify your mix with:

```bash
exelyn portal tools
```

You'll see per-tool routing — `via EXELYN Portal` for the ones routed through the subscription, and the partner name (`browserbase`, `firecrawl`, etc.) for the ones using your own keys.

## 7. (Optional) Enable voice mode

Because the Tool Gateway includes OpenAI TTS, [voice mode](../user-guide/features/voice-mode.md) works without a separate OpenAI key:

```bash
exelyn setup tts
# → pick "Exelyn Subscription" for TTS
# → pick a speech-to-text backend (local faster-whisper is free, no setup)
```

Then in any messaging-platform session (Telegram, Discord, Signal, etc.), send a voice message and Exelyn will transcribe it, respond, and reply with synthesized voice — all on your Portal subscription.

## 8. (Optional) Cron + always-on workflows

The Portal subscription works for [cron jobs](../user-guide/features/cron.md) and [batch processing](../user-guide/features/batch-processing.md) the same way it works for interactive chat — the OAuth refresh token is reused automatically. No additional setup; just schedule cron jobs and they'll bill against your subscription.

```bash
exelyn cron create "0 9 * * *" \
  "Search the web for top AI news and summarize the 5 most important stories" \
  --name "Daily AI news"
```

The cron job runs unattended, calls the model + web search + summarization all through your Portal subscription.

## Agents and multi-user setups {#profiles-and-multi-user-setups}

If you use [Exelyn agents](../user-guide/profiles.md) (e.g. a separate config per project), each agent is an independent credential island: an agent that has never signed in to the Portal fails closed instead of adopting another agent's session. Sign in once per agent with `exelyn -p <name> portal` — when a shared Portal session already exists on the machine it offers to import it without a browser round-trip, and from then on the shared token store keeps that agent's token current. See [Agent setup](../integrations/exelyn-portal.md#profile-setup).

For team setups where multiple humans share a machine, each human has their own Portal account → each home directory holds its own `~/.exelyn/auth.json` → no token sharing across users. This is the right boundary.

## Troubleshooting

### `exelyn portal info` shows "not logged in" after `exelyn setup --portal`

The OAuth flow didn't complete. Re-run it:

```bash
exelyn portal
```

If your browser doesn't open or the callback fails, you're likely on a remote/headless host — see [OAuth over SSH](./oauth-over-ssh.md) for the port-forwarding workarounds.

### "Model: currently openrouter" (or some other provider) instead of "using Exelyn as inference provider"

Your local config drifted. The OAuth worked but `model.provider` is still pointing at a different provider. Fix:

```bash
exelyn config set model.provider exelyn
```

Or interactively:

```bash
exelyn model
# pick EXELYN Portal
```

Re-verify with `exelyn portal info`.

### Tool Gateway tools showing partner names instead of "via EXELYN Portal"

Per-tool config is overriding the gateway. Run:

```bash
exelyn tools
# pick "Exelyn Subscription" for any tool you want gateway-routed
```

Some users intentionally mix — e.g. routing web through Exelyn but using their own Browserbase key for browser. If that's intentional, leave it alone. If not, this command fixes it.

### "Re-authentication required" mid-session

Your Portal refresh token was invalidated (password change, manual revoke, session expiry). The token is now quarantined locally so Exelyn doesn't replay it endlessly. Just log in again:

```bash
exelyn auth add exelyn
```

The quarantine clears automatically on successful re-login.

### Model I want isn't in the `/model` picker

The Portal catalog draws on OpenRouter's model list (300+) plus models served through proprietary or secondary providers. If a model is missing, try typing the OpenRouter-style slug directly:

```bash
/model anthropic/claude-opus-4.6
/model openai/o1-2025-12-17
```

If a model is genuinely unavailable, [open an issue](https://github.com/EXELYN404/exelyn-ai-agent/issues) — most gaps are routing config we can update.

### Billing not appearing on my Portal account

`exelyn portal info` will tell you whether you're actually routing through the Portal or some other provider. Common causes:

- `model.provider` set to `openrouter`/`anthropic`/etc. instead of `exelyn`
- An OAuth refresh failure that fell back to a different configured provider
- Multiple Exelyn agents where you're using the wrong one (check `exelyn profile list`)

### Want to revoke and start clean

```bash
exelyn auth logout exelyn       # wipes the local refresh token
# Then re-run setup or remove the subscription from the Portal web UI
```

## What this gets you, in plain numbers

| Without Portal | With Portal |
|----------------|-------------|
| 1× OpenRouter / Anthropic / OpenAI key in `.env` | 1× OAuth refresh token, no `.env` keys |
| 1× web search key | Web routed through gateway |
| 1× FAL key for image gen | Image gen routed through gateway |
| 1× Browser Use / Browserbase key for browser | Browser routed through gateway |
| 1× OpenAI key for TTS / voice mode | TTS routed through gateway |
| 5 separate dashboards, top-ups, invoices | 1 subscription, 1 invoice |
| Cross-machine: replicate all 5 keys | Cross-machine: re-OAuth once |

That's the deal. If you're using more than two of those backends anyway, the subscription pays for itself.

## See also

- **[EXELYN Portal integration page](../integrations/exelyn-portal.md)** — Overview of what's in the subscription
- **[Tool Gateway](../user-guide/features/tool-gateway.md)** — Full details on every gateway-routed tool
- **[Subscription proxy](../user-guide/features/subscription-proxy.md)** — Use your Portal subscription from non-Exelyn tools
- **[Voice mode](../user-guide/features/voice-mode.md)** — Set up voice conversations on the Portal subscription
- **[OAuth over SSH](./oauth-over-ssh.md)** — Remote / headless login patterns
- **[Agents](../user-guide/profiles.md)** — Share one Portal login across multiple Exelyn configurations
