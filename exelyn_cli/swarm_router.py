"""Decide whether an interactive CLI turn should use one agent or the cat swarm.

The router is deliberately conservative: a normal question stays on the single agent,
and only a mission that names several independent workstreams (or explicitly asks for
the swarm) crosses the threshold.  An explicit ``swarm``/``single`` override always
wins, so the user can steer the decision from the prompt.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Any

from agent.swarm import WORKER_ROLES

SINGLE = "single"
SWARM = "swarm"

_DEFAULT_THRESHOLD = 0.5
_FULL_ROLES: tuple[str, ...] = tuple(role.id for role in WORKER_ROLES)

_SWARM_PHRASES = {
    "multi agent": 0.9,
    "multi-agent": 0.9,
    "beberapa agent": 0.9,
    "beberapa agen": 0.9,
    "parallel agents": 0.9,
    "pakai swarm": 1.0,
    "gunakan swarm": 1.0,
    "use swarm": 1.0,
    "run swarm": 1.0,
    "swarm": 0.55,
    "full stack": 0.35,
    "fullstack": 0.35,
    "end to end": 0.3,
    "end-to-end": 0.3,
    "entire repo": 0.3,
    "whole repo": 0.3,
    "seluruh repo": 0.3,
    "entire codebase": 0.3,
    "seluruh codebase": 0.3,
    "rest api": 0.2,
    "web app": 0.2,
    "aplikasi web": 0.2,
}

_DOMAIN_TERMS = (
    "frontend", "front-end", "ui", "backend", "back-end", "api", "server",
    "database", "db", "schema", "migration", "test", "tests", "qa",
    "documentation", "docs", "research", "architecture", "design",
)

_SINGLE_PHRASES = (
    "apa itu", "what is", "jelaskan", "explain", "mengapa", "why does",
    "fix typo", "perbaiki typo", "rename", "ganti nama", "one file",
    "single file", "satu file", "quick", "cepat", "simple", "sederhana",
    "hello", "hi ", "halo",
)

_OVERRIDE_SINGLE = (
    "jangan pakai swarm", "tanpa swarm", "single agent", "one agent",
    "satu agent", "satu agen", "no swarm",
)


@dataclass(frozen=True)
class SwarmDecision:
    mode: str
    score: float
    confidence: float
    roles: tuple[str, ...]
    reason: str
    forced: bool = False

    @property
    def use_swarm(self) -> bool:
        return self.mode == SWARM


def _words(text: str) -> list[str]:
    return re.findall(r"[a-zA-Z0-9_+-]+", text.lower())


def _config_values() -> tuple[bool, float]:
    """Read ``swarm.auto_route`` / ``swarm.auto_threshold`` with safe defaults."""
    try:
        from exelyn_cli.config import load_config

        cfg = load_config()
        swarm = cfg.get("swarm") if isinstance(cfg.get("swarm"), dict) else {}
        enabled = bool(swarm.get("auto_route", True))
        threshold = float(swarm.get("auto_threshold", _DEFAULT_THRESHOLD))
    except Exception:
        enabled, threshold = True, _DEFAULT_THRESHOLD
    return enabled, max(0.0, min(1.0, threshold))


def _detect_roles(text: str) -> tuple[str, ...]:
    """Return a focused subset when the mission names one domain, else all workers."""
    lowered = text.lower()
    has_frontend = any(term in lowered for term in ("frontend", "front-end", "ui ", " react", " vue", " css"))
    has_backend = any(term in lowered for term in ("backend", "back-end", "api", "server", "database", "schema"))
    has_research = any(term in lowered for term in ("research", "riset", "documentation", "docs", "analisis"))
    has_qa = any(term in lowered for term in ("test", "qa", "verifikasi", "verification"))
    domains = sum((has_frontend, has_backend, has_research, has_qa))
    if domains >= 3:
        return _FULL_ROLES
    if has_frontend and not has_backend:
        return ("frontend", "qa")
    if has_backend and not has_frontend:
        return ("backend", "qa")
    if has_research and not (has_frontend or has_backend):
        return ("researcher", "qa")
    return _FULL_ROLES


def classify_task(message: str, *, force: str | None = None, threshold: float | None = None) -> SwarmDecision:
    """Classify one message without touching config or running a model."""
    text = str(message or "").strip()
    lowered = text.lower()

    if force in (SWARM, SINGLE):
        return SwarmDecision(
            mode=force,
            score=1.0 if force == SWARM else 0.0,
            confidence=1.0,
            roles=_FULL_ROLES if force == SWARM else (),
            reason="explicit override",
            forced=True,
        )

    if any(phrase in lowered for phrase in _OVERRIDE_SINGLE):
        return SwarmDecision(SINGLE, 0.0, 1.0, (), "explicit single-agent request", True)

    forced_swarm = any(phrase in lowered for phrase in ("pakai swarm", "gunakan swarm", "use swarm", "run swarm"))
    if forced_swarm:
        return SwarmDecision(SWARM, 1.0, 1.0, _detect_roles(text), "user asked for the swarm", True)

    score = 0.0
    reasons: list[str] = []
    words = _words(text)
    word_count = len(words)

    if word_count >= 18:
        score += 0.08
    if word_count >= 40:
        score += 0.12
    if word_count >= 80:
        score += 0.1
    if text.count("\n") >= 2 or len(re.findall(r"(?m)^\s*[-*\d]+[.)]?\s", text)) >= 3:
        score += 0.1
        reasons.append("multiple deliverables")

    domains = {term for term in _DOMAIN_TERMS if term in lowered}
    if domains:
        score += min(0.45, 0.15 * len(domains))
        reasons.append("multiple workstreams" if len(domains) >= 2 else "specialist workstream")

    for phrase, weight in _SWARM_PHRASES.items():
        if phrase in lowered:
            score += weight
            reasons.append(phrase)
            if weight >= 0.55:
                break

    if any(term in lowered for term in ("build", "buat", "buatkan", "create", "implement", "kembangkan", "develop", "refactor", "rombak", "migrate", "migrasi", "audit")):
        score += 0.08
    if any(term in lowered for term in ("complex", "kompleks", "besar", "large", "menyeluruh", "thorough", "lengkap", "complete")):
        score += 0.12
        reasons.append("large scope")

    if any(phrase in lowered for phrase in _SINGLE_PHRASES):
        score -= 0.5
        reasons.append("simple request")

    if word_count <= 8 and "?" in text:
        score -= 0.25

    score = max(0.0, min(1.0, score))
    effective_threshold = _DEFAULT_THRESHOLD if threshold is None else max(0.0, min(1.0, float(threshold)))
    mode = SWARM if score >= effective_threshold else SINGLE
    confidence = min(1.0, abs(score - effective_threshold) / max(effective_threshold, 0.01) + 0.5)
    reason = ", ".join(dict.fromkeys(reasons)) or "routine request"
    return SwarmDecision(
        mode=mode,
        score=round(score, 3),
        confidence=round(confidence, 3),
        roles=_detect_roles(text) if mode == SWARM else (),
        reason=reason,
    )


def route_task(message: str, *, force: str | None = None) -> SwarmDecision:
    """Config-aware entry point used by the interactive CLI."""
    enabled, threshold = _config_values()
    if not enabled and force != SWARM:
        return SwarmDecision(SINGLE, 0.0, 1.0, (), "swarm auto-route disabled", True)
    return classify_task(message, force=force, threshold=threshold)


def summarize_decision(decision: SwarmDecision) -> str:
    """One compact line for the CLI before a swarm starts."""
    roles = ", ".join(decision.roles) if decision.roles else "none"
    return f"multi-agent: {decision.mode} (score {decision.score:.2f}, roles: {roles}) — {decision.reason}"
