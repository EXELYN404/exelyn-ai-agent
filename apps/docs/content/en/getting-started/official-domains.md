---
title: Official Domains & Phishing Safety
description: How to verify you are using genuine EXELYN AGENT resources, and how to spot impersonation scams.
---

# Official Domains & Phishing Safety

EXELYN AGENT's popularity has attracted impersonation campaigns: fake "EXELYN" websites, GitHub accounts that mass-mention contributors with shortlinks, and cold emails offering "credits" on lookalike products. This page lists the official sources so you can check anything that claims to be EXELYN AGENT.

## Official sources

EXELYN404 operates `exelynagent.com`, plus `exelyn404.com` and its subdomains. The ones EXELYN AGENT uses:

| Address | What it is |
|---|---|
| [exelynagent.com](https://exelynagent.com/) | The EXELYN website: documentation, Desktop downloads, and the `install.sh` / `install.ps1` installers. The docs moved here from `exelyn-agent.exelyn404.com` in December 2026 |
| [exelyn-agent.exelyn404.com](https://exelyn-agent.exelyn404.com/) | The previous address. Its website, documentation, and Desktop pages now redirect to `exelynagent.com`, and it still serves the `install.sh` / `install.ps1` installers |
| `exelyn-assets.exelyn404.com` | Release artifacts: Desktop packages and updates, the Termux APT repository, installer mirrors |
| [portal.exelyn404.com](https://portal.exelyn404.com/) | EXELYN Portal: account sign-in, subscriptions, billing |
| `inference-api.exelyn404.com` | The EXELYN inference API EXELYN calls when you use the EXELYN provider (no web page) |
| [exelyn404.com](https://exelyn404.com/) | EXELYN404 website |

Outside `exelyn404.com`:

- **GitHub:** the [EXELYN404 organization](https://github.com/EXELYN404) and its [exelyn-agent repository](https://github.com/EXELYN404/exelyn-agent) (source, releases, the Nix flake). Raw files from that repository are served from `raw.githubusercontent.com/EXELYN404/exelyn-agent/...`; that is the same repository, not a separate source. Any other account or repository is not ours.
- **Docker Hub:** the [`exelyn404/exelyn-agent`](https://hub.docker.com/r/exelyn404/exelyn-agent) image, published by the repository's release workflow (see [Docker](../user-guide/docker.md)). Only the `exelyn404` namespace is official; images under other names or registries are not.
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

The other supported routes also stay on official sources: Desktop packages download from the [EXELYN website](https://exelynagent.com/), Termux uses the signed APT repository on `exelyn-assets.exelyn404.com` (see the [Termux guide](./termux.md), not the script above), Nix builds from the GitHub repository (see [Nix & NixOS](./nix-setup.md)), and Docker pulls `exelyn404/exelyn-agent` from Docker Hub. Some guides fetch `install.ps1` straight from the repository at `raw.githubusercontent.com/EXELYN404/exelyn-agent/main/scripts/install.ps1`; it is the same script.

If an installer, download, image, or "portal" is hosted anywhere other than the sources listed on this page, treat it as untrusted.

## Not official

- **Any domain that is not `exelynagent.com`, `exelyn404.com`, or a subdomain of `exelyn404.com`** (apart from the accounts listed above), even when it contains "exelyn" or "exelyn-agent" (`.icu`, `.org`, `.ai` and other variants), copies the branding, or says it "points to official docs". Only the exact host `exelynagent.com` is official; variations of it, such as an added hyphen or a different ending, are not. Read the whole host name: `exelyn-agent.exelyn404.com.example.net` is not a EXELYN404 subdomain, and `exelynagent.com.example.net` is not ours either.
- **Cryptocurrency tokens.** There is **no EXELYN AGENT or EXELYN404 token**. Any account or site promoting one is a scam.
- **GitHub accounts that mass-mention users** in discussions or issues with "community notice" posts and URL-shortener links (`goo.su`, `bit.ly`, etc.). Genuine project announcements never arrive as mass @-mentions with shortlinks.
- **Unsolicited emails** offering credits, hosted "multiplayer EXELYN" products, or partnership deals that name-drop the project to build trust.

## If you receive a suspicious message

1. **Don't click** shortened or off-domain links; don't enter credentials or connect wallets.
2. **Report the account** to GitHub (`Report abuse` on the profile) or the relevant platform.
3. **Check the host name** against the rule above: if it is not `exelynagent.com`, `exelyn404.com`, or a subdomain of `exelyn404.com`, and not one of the accounts listed here, it isn't ours.
4. Optionally flag it in the [EXELYN404 Discord](https://discord.gg/EXELYN404) or an issue so others see it, but note that impersonation campaigns are external abuse: they're handled by platform reports, not code changes.

EXELYN AGENT is MIT-licensed and free to self-host. Nobody legitimate will ever ask you to pay for the open-source agent itself, claim "your account has credits waiting", or DM you an alternate download link.
