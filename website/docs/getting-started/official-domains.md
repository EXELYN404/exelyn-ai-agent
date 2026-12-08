---
title: Official Domains & Phishing Safety
description: How to verify you are using genuine Exelyn Agent resources, and how to spot impersonation scams.
---

# Official Domains & Phishing Safety

Exelyn Agent's popularity has attracted impersonation campaigns: fake "Exelyn" websites, GitHub accounts that mass-mention contributors with shortlinks, and cold emails offering "credits" on lookalike products. This page lists the official sources so you can check anything that claims to be Exelyn Agent.

## Official sources

EXELYN404 operates `exelynagent.com`, plus `exelyn.ai` and its subdomains. The ones Exelyn Agent uses:

| Address | What it is |
|---|---|
| [exelynagent.com](https://exelynagent.com/) | The Exelyn website: documentation, Desktop downloads, and the `install.sh` / `install.ps1` installers. The docs moved here from `exelyn404.github.io/exelyn-ai-agent` in December 2026 |
| [exelyn404.github.io/exelyn-ai-agent](https://exelyn404.github.io/exelyn-ai-agent/) | The previous address. Its website, documentation, and Desktop pages now redirect to `exelynagent.com`, and it still serves the `install.sh` / `install.ps1` installers |
| `exelyn-assets.exelyn.ai` | Release artifacts: Desktop packages and updates, the Termux APT repository, installer mirrors |
| [exelyn404.github.io/exelyn-ai-agent](https://exelyn404.github.io/exelyn-ai-agent/) | EXELYN Portal: account sign-in, subscriptions, billing |
| `api.exelyn.ai` | The Exelyn inference API Exelyn calls when you use the Exelyn provider (no web page) |
| [exelyn.ai](https://exelyn.ai/) | EXELYN404 website |

Outside `exelyn.ai`:

- **GitHub:** the [EXELYN404 organization](https://github.com/EXELYN404) and its [exelyn-agent repository](https://github.com/EXELYN404/exelyn-ai-agent) (source, releases, the Nix flake). Raw files from that repository are served from `raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/...`; that is the same repository, not a separate source. Any other account or repository is not ours.
- **Docker Hub:** the [`exelyn/exelyn-agent`](https://hub.docker.com/r/exelyn/exelyn-agent) image, published by the repository's release workflow (see [Docker](../user-guide/docker.md)). Only the `exelyn` namespace is official; images under other names or registries are not.
- **X (Twitter):** [@EXELYN404](https://x.com/EXELYN404)
- **Discord:** [discord.gg/EXELYN404](https://discord.gg/EXELYN404)

## Installing from an official source

The script installers are served from `exelynagent.com`:

```bash
# Linux / macOS / WSL2
curl -fsSL https://exelynagent.com/install.sh | bash
```

```powershell
# Windows (native)
iex (irm https://exelynagent.com/install.ps1)
```

The other supported routes also stay on official sources: Desktop packages download from the [Exelyn website](https://exelynagent.com/), Termux uses the signed APT repository on `exelyn-assets.exelyn.ai` (see the [Termux guide](./termux.md), not the script above), Nix builds from the GitHub repository (see [Nix & NixOS](./nix-setup.md)), and Docker pulls `exelyn/exelyn-agent` from Docker Hub. Some guides fetch `install.ps1` straight from the repository at `raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/main/scripts/install.ps1`; it is the same script.

If an installer, download, image, or "portal" is hosted anywhere other than the sources listed on this page, treat it as untrusted.

## Not official

- **Any domain that is not `exelynagent.com`, `exelyn.ai`, or a subdomain of `exelyn.ai`** (apart from the accounts listed above), even when it contains "exelyn" or "exelyn-agent" (`.icu`, `.org`, `.ai` and other variants), copies the branding, or says it "points to official docs". Only the exact host `exelynagent.com` is official; variations of it, such as an added hyphen or a different ending, are not. Read the whole host name: `exelyn404.github.io/exelyn-ai-agent.example.net` is not a EXELYN404 subdomain, and `exelynagent.com.example.net` is not ours either.
- **Cryptocurrency tokens.** There is **no Exelyn Agent or EXELYN404 token**. Any account or site promoting one is a scam.
- **GitHub accounts that mass-mention users** in discussions or issues with "community notice" posts and URL-shortener links (`goo.su`, `bit.ly`, etc.). Genuine project announcements never arrive as mass @-mentions with shortlinks.
- **Unsolicited emails** offering credits, hosted "multiplayer Exelyn" products, or partnership deals that name-drop the project to build trust.

## If you receive a suspicious message

1. **Don't click** shortened or off-domain links; don't enter credentials or connect wallets.
2. **Report the account** to GitHub (`Report abuse` on the profile) or the relevant platform.
3. **Check the host name** against the rule above: if it is not `exelynagent.com`, `exelyn.ai`, or a subdomain of `exelyn.ai`, and not one of the accounts listed here, it isn't ours.
4. Optionally flag it in the [EXELYN404 Discord](https://discord.gg/EXELYN404) or an issue so others see it, but note that impersonation campaigns are external abuse: they're handled by platform reports, not code changes.

Exelyn Agent is MIT-licensed and free to self-host. Nobody legitimate will ever ask you to pay for the open-source agent itself, claim "your account has credits waiting", or DM you an alternate download link.
