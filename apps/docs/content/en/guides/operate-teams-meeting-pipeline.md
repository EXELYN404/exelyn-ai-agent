---
title: "Operate the Teams Meeting Pipeline"
description: "Runbook, go-live checklist, and operator worksheet for the Microsoft Teams meeting pipeline"
---

# Operate the Teams Meeting Pipeline

Use this guide after you have already installed the `teams-pipeline` catalog plugin (`exelyn plugins install teams-pipeline --enable`) and enabled the feature from [Teams Meetings](../user-guide/messaging/teams-meetings.md).

This page covers:
- operator CLI flows
- routine subscription maintenance
- failure triage
- go-live checks
- rollout worksheet

## Core Operator Commands

### Validate the config snapshot

```bash
exelyn teams-pipeline validate
```

Use this first after any config change.

### Inspect token health

```bash
exelyn teams-pipeline token-health
exelyn teams-pipeline token-health --force-refresh
```

Use `--force-refresh` when you suspect stale auth state.

### Inspect subscriptions

```bash
exelyn teams-pipeline subscriptions
```

### Renew near-expiry subscriptions

```bash
exelyn teams-pipeline maintain-subscriptions
exelyn teams-pipeline maintain-subscriptions --dry-run
```

### Automating subscription renewal (REQUIRED for production)

**Microsoft Graph subscriptions expire in at most 72 hours.** If nothing renews them, meeting notifications silently stop after 3 days and the pipeline looks "broken." This is the #1 operational failure mode for any Graph-backed integration.

You MUST run `maintain-subscriptions` on a schedule. Pick one of these three options:

#### Option 1: EXELYN cron (recommended if you already run the EXELYN gateway)

EXELYN ships a built-in cron scheduler. The `--no-agent` mode runs a script as the job (rather than using an LLM), and `--script` must point at a file under `~/.exelyn/scripts/`. First create the script:

```bash
mkdir -p ~/.exelyn/scripts
cat > ~/.exelyn/scripts/maintain-teams-subscriptions.sh <<'EOF'
#!/usr/bin/env bash
exec exelyn teams-pipeline maintain-subscriptions
EOF
chmod +x ~/.exelyn/scripts/maintain-teams-subscriptions.sh
```

Then register a script-only cron job that runs every 12 hours (gives 6x headroom against the 72h expiry window):

```bash
exelyn cron create "0 */12 * * *" \
  --name "teams-pipeline-maintain-subscriptions" \
  --no-agent \
  --script maintain-teams-subscriptions.sh \
  --deliver local
```

Verify it was registered and inspect the next run time:

```bash
exelyn cron list
exelyn cron status        # scheduler status
```

#### Option 2: systemd timer (recommended for Linux production deployments)

Create `/etc/systemd/system/exelyn-teams-pipeline-maintain.service`:

```ini
[Unit]
Description=EXELYN Teams pipeline subscription maintenance
After=network-online.target

[Service]
Type=oneshot
User=exelyn
EnvironmentFile=/etc/exelyn/env
ExecStart=/usr/local/bin/exelyn teams-pipeline maintain-subscriptions
```

And `/etc/systemd/system/exelyn-teams-pipeline-maintain.timer`:

```ini
[Unit]
Description=Run EXELYN Teams pipeline subscription maintenance every 12 hours

[Timer]
OnBootSec=5min
OnUnitActiveSec=12h
Persistent=true

[Install]
WantedBy=timers.target
```

Enable:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now exelyn-teams-pipeline-maintain.timer
systemctl list-timers exelyn-teams-pipeline-maintain.timer
```

#### Option 3: Plain crontab

```cron
0 */12 * * * /usr/local/bin/exelyn teams-pipeline maintain-subscriptions >> /var/log/exelyn/teams-pipeline-maintain.log 2>&1
```

Make sure the cron environment has the `MSGRAPH_*` credentials. Simplest fix: source `~/.exelyn/.env` at the top of a wrapper script that crontab calls.

#### Verifying renewal is working

After you've set up the schedule, check renewal activity after the first scheduled run:

```bash
exelyn teams-pipeline subscriptions   # should show expirationDateTime advanced
exelyn teams-pipeline maintain-subscriptions --dry-run   # should show "0 expiring soon" most of the time
```

If you ever see your Graph webhook mysteriously "stop working" after exactly ~72 hours, this is the first thing to check: did the renewal job actually run?

### Inspect recent jobs

```bash
exelyn teams-pipeline list
exelyn teams-pipeline list --status failed
exelyn teams-pipeline show <job-id>
```

### Replay a stored job

```bash
exelyn teams-pipeline run <job-id>
```

`run` re-fetches the meeting artifacts and re-summarizes the stored job into
the job store, with an empty pipeline config and no sinks: it does not deliver
the summary anywhere. It has no automated test and has not been run against a
real tenant.

### Dry-run meeting artifact fetches

```bash
exelyn teams-pipeline fetch --meeting-id <meeting-id>
exelyn teams-pipeline fetch --join-web-url "<join-url>"
exelyn teams-pipeline fetch --join-web-url "<join-url>" --organizer-user-id <entra-user-id>
```

Pass `--organizer-user-id` (the organizer's Microsoft Entra user ID) to resolve
through the organizer-scoped `/users/{id}/onlineMeetings` Graph path. This is
required for Teams `/meet/` short URLs, which Graph rejects on the
`/communications/onlineMeetings` endpoint. Webhook-driven jobs derive the
organizer automatically from the notification's `@odata.id`.

## Routine Runbook

### After first setup

Run these in order:

```bash
exelyn teams-pipeline validate
exelyn teams-pipeline token-health --force-refresh
exelyn teams-pipeline subscriptions
```

Then trigger or wait for a real meeting event and confirm:

```bash
exelyn teams-pipeline list
exelyn teams-pipeline show <job-id>
```

### Daily or periodic checks

- run `exelyn teams-pipeline maintain-subscriptions --dry-run`
- inspect `exelyn teams-pipeline list --status failed`
- verify the Teams delivery target is still the correct chat or channel

### Before changing webhook URLs or delivery targets

- update the public notification URL or Teams target config
- run `exelyn teams-pipeline validate`
- renew or recreate affected subscriptions
- confirm new events land in the expected sink

## Failure Triage

### No jobs are being created

Check:
- `msgraph_webhook` is enabled
- the public notification URL points to `/msgraph/webhook`
- the client state in the subscription matches `MSGRAPH_WEBHOOK_CLIENT_STATE`
- subscriptions still exist remotely and are not expired

### Jobs stay in retry or fail before summarization

Check:
- transcript permissions and availability
- recording permissions and artifact availability
- `ffmpeg` availability if recording fallback is enabled
- Graph token health

### Summaries are produced but not delivered to Teams

Check:
- `platforms.teams.enabled: true`
- `delivery_mode`
- `incoming_webhook_url` for webhook mode
- `chat_id` or `team_id` plus `channel_id` for Graph mode
- Teams auth config if Graph posting is used

### Duplicate or unexpected replays

Check:
- whether you manually replayed a job with `exelyn teams-pipeline run`
- whether the sink record already exists for that meeting
- whether you intentionally enabled a resend path in your local config

## Go-Live Checklist

- [ ] Graph credentials are present and correct
- [ ] `msgraph_webhook` is enabled and reachable from the public internet
- [ ] `MSGRAPH_WEBHOOK_CLIENT_STATE` is set and matches subscriptions
- [ ] transcript subscription is created
- [ ] recording subscription is created if STT fallback is required
- [ ] `ffmpeg` is installed if recording fallback is enabled
- [ ] Teams outbound delivery target is configured and verified
- [ ] Notion and Linear sinks are configured only if actually needed
- [ ] `exelyn teams-pipeline validate` returns an OK snapshot
- [ ] `exelyn teams-pipeline token-health --force-refresh` succeeds
- [ ] **`maintain-subscriptions` is scheduled** (EXELYN cron, systemd timer, or crontab — see [Automating subscription renewal](#automating-subscription-renewal-required-for-production)). Without this, Graph subscriptions silently expire within 72 hours.
- [ ] a real end-to-end meeting event has produced a stored job
- [ ] at least one summary has reached the intended delivery sink

## Delivery-Mode Decision Guide

| Mode | Use when | Tradeoff |
|------|----------|----------|
| `incoming_webhook` | you only need simple posting into Teams | simplest setup, less control |
| `graph` | you need channel or chat posting through Graph | more control, more auth and target config |

## Operator Worksheet

Fill this out before rollout:

| Item | Value |
|------|-------|
| Public notification URL | |
| Graph tenant ID | |
| Graph client ID | |
| Webhook client state | |
| Transcript resource subscription | |
| Recording resource subscription | |
| Teams delivery mode | |
| Teams chat ID or team/channel | |
| Notion database ID | |
| Linear team ID | |
| Store path override, if any | |
| Owner for daily checks | |

## Change Review Worksheet

Use this before changing the deployment:

| Question | Answer |
|----------|--------|
| Are we changing the public webhook URL? | |
| Are we rotating Graph credentials? | |
| Are we changing Teams delivery mode? | |
| Are we moving to a new Teams chat or channel? | |
| Do subscriptions need to be recreated or renewed? | |
| Do we need a fresh end-to-end verification run? | |

## Related Docs

- [Teams Meetings setup](../user-guide/messaging/teams-meetings.md)
- [Microsoft Teams bot setup](../user-guide/messaging/teams.md)
