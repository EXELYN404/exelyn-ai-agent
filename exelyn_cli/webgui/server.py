"""Lightweight local web GUI for EXELYN AGENT.

Serves a dependency-free single-page app and a small JSON/SSE API on
``127.0.0.1:9119`` (override with ``--host`` / ``--port``). The chat endpoint
drives the real :class:`run_agent.AIAgent`, streaming assistant deltas and
tool-call events to the browser.
"""

from __future__ import annotations

import json
import os
import re
import secrets
import subprocess
import threading
import time
import uuid
import webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import parse_qs, unquote, urlparse

from exelyn_cli.auth_constants import DEFAULT_EXELYN_INFERENCE_URL

PROJECT_ROOT = Path(__file__).resolve().parents[2]
STATIC_DIR = Path(__file__).resolve().parent / "static"
APP_NAME = "EXELYN AGENT"

_MODEL_CATALOG: dict[str, dict[str, Any]] = {
    "openrouter": {
        "label": "OpenRouter",
        "env": "OPENROUTER_API_KEY",
        "base_url": "https://openrouter.ai/api/v1",
        "models": [
            "anthropic/claude-sonnet-4.6",
            "anthropic/claude-opus-4.6",
            "openai/gpt-5.2",
            "google/gemini-3-pro",
            "deepseek/deepseek-v3.2",
            "qwen/qwen3.5-397b-a17b",
        ],
    },
    "openai": {
        "label": "OpenAI",
        "env": "OPENAI_API_KEY",
        "base_url": "https://api.openai.com/v1",
        "models": ["gpt-5.2", "gpt-5.2-mini", "o4", "gpt-4.1"],
    },
    "anthropic": {
        "label": "Anthropic",
        "env": "ANTHROPIC_API_KEY",
        "base_url": "https://api.anthropic.com",
        "models": ["claude-opus-4.6", "claude-sonnet-4.6", "claude-haiku-4.5"],
    },
    "gemini": {
        "label": "Google Gemini",
        "env": "GOOGLE_API_KEY",
        "base_url": "https://generativelanguage.googleapis.com/v1beta",
        "models": ["gemini-3-pro", "gemini-2.5-pro", "gemini-2.5-flash"],
    },
    "deepseek": {
        "label": "DeepSeek",
        "env": "DEEPSEEK_API_KEY",
        "base_url": "https://api.deepseek.com/v1",
        "models": ["deepseek-chat", "deepseek-reasoner"],
    },
    "groq": {
        "label": "Groq",
        "env": "GROQ_API_KEY",
        "base_url": "https://api.groq.com/openai/v1",
        "models": ["llama-4-maverick-17b-128e-instruct", "qwen-3-32b"],
    },
    "exelyn": {
        "label": "EXELYN Portal",
        "env": "EXELYN_API_KEY",
        "base_url": DEFAULT_EXELYN_INFERENCE_URL,
        "models": [],
    },
    "kilocode": {
        "label": "Kilo Code (Kilo Gateway)",
        "env": "KILOCODE_API_KEY",
        "base_url": "https://ai-gateway.kilo.ai/api/v1",
        "models": [],
    },
    "opencode-zen": {
        "label": "OpenCode (OpenCode Zen)",
        "env": "OPENCODE_API_KEY",
        "base_url": "https://opencode.ai/zen/v1",
        "models": [],
    },
    "custom": {
        "label": "Custom (OpenAI-compatible)",
        "env": "MODEL_API_KEY",
        "base_url": "",
        "models": [],
    },
    "auto": {"label": "Auto-detect", "env": "", "base_url": "", "models": []},
}

_AGENT_LOCK = threading.Lock()
_AGENTS: dict[str, Any] = {}
_EVENTS: list[dict[str, Any]] = []
_EVENTS_LOCK = threading.Lock()

_SWARM_LOCK = threading.Lock()
_SWARM_THREAD: threading.Thread | None = None
_SWARM_STATE: dict[str, Any] = {
    "running": False,
    "run_id": "",
    "task": "",
    "started": 0.0,
    "finished": 0.0,
    "summary": "",
    "error": "",
    "simulated": False,
    "report_path": "",
}


# --------------------------------------------------------------------------- paths


def _home() -> Path:
    try:
        from exelyn_constants import get_exelyn_home

        return Path(get_exelyn_home())
    except Exception:
        return Path.home() / ".exelyn"


def _state_dir() -> Path:
    path = _home() / "webgui"
    path.mkdir(parents=True, exist_ok=True)
    return path


def _sessions_dir() -> Path:
    path = _state_dir() / "sessions"
    path.mkdir(parents=True, exist_ok=True)
    return path


def _log(event: str, detail: str = "") -> None:
    entry = {"ts": time.time(), "event": event, "detail": detail}
    with _EVENTS_LOCK:
        _EVENTS.append(entry)
        del _EVENTS[:-300]


# --------------------------------------------------------------------------- config


def _load_config() -> dict[str, Any]:
    path = _home() / "config.yaml"
    if not path.exists():
        return {}
    try:
        from ruamel.yaml import YAML

        data = YAML(typ="safe").load(path.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except Exception:
        return {}


def _save_config(update: dict[str, Any]) -> None:
    from ruamel.yaml import YAML

    path = _home() / "config.yaml"
    path.parent.mkdir(parents=True, exist_ok=True)
    yaml = YAML()
    yaml.preserve_quotes = True
    data = {}
    if path.exists():
        try:
            data = yaml.load(path.read_text(encoding="utf-8")) or {}
        except Exception:
            data = {}
    model = data.get("model")
    if not isinstance(model, dict):
        model = {}
        data["model"] = model
    model.update(update)
    with path.open("w", encoding="utf-8") as handle:
        yaml.dump(data, handle)


def _save_config_section(section: str, value: Any) -> None:
    """Write one top-level config section without touching unrelated settings."""
    from ruamel.yaml import YAML

    path = _home() / "config.yaml"
    path.parent.mkdir(parents=True, exist_ok=True)
    yaml = YAML()
    yaml.preserve_quotes = True
    data = {}
    if path.exists():
        try:
            data = yaml.load(path.read_text(encoding="utf-8")) or {}
        except Exception:
            data = {}
    data[section] = value
    with path.open("w", encoding="utf-8") as handle:
        yaml.dump(data, handle)


def _write_env(name: str, value: str) -> None:
    if not name:
        return
    path = _home() / ".env"
    path.parent.mkdir(parents=True, exist_ok=True)
    lines: list[str] = []
    if path.exists():
        lines = path.read_text(encoding="utf-8").splitlines()
    replaced = False
    for i, line in enumerate(lines):
        if re.match(rf"\s*{re.escape(name)}\s*=", line):
            lines[i] = f"{name}={value}"
            replaced = True
    if not replaced:
        lines.append(f"{name}={value}")
    path.write_text("\n".join(lines).rstrip() + "\n", encoding="utf-8")
    try:
        path.chmod(0o600)
    except OSError:
        pass


def _env_has(name: str) -> bool:
    if name and os.environ.get(name):
        return True
    env_path = _home() / ".env"
    if name and env_path.exists():
        try:
            for line in env_path.read_text(encoding="utf-8").splitlines():
                if re.match(rf"\s*{re.escape(name)}\s*=\s*\S", line):
                    return True
        except Exception:
            pass
    return False


def _settings() -> dict[str, Any]:
    cfg = _load_config()
    model = cfg.get("model") if isinstance(cfg.get("model"), dict) else {}
    provider = str(model.get("provider") or "auto")
    spec = _MODEL_CATALOG.get(provider, {})
    env_name = spec.get("env", "")
    if provider == "exelyn":
        try:
            from exelyn_cli.portal_registry import active_portal_id
            from exelyn_cli.portal_store import portal_is_logged_in

            has_key = portal_is_logged_in(active_portal_id()) or _env_has("EXELYN_API_KEY")
        except Exception:
            has_key = _env_has("EXELYN_API_KEY")
    else:
        has_key = bool(model.get("api_key")) or _env_has(env_name)
    return {
        "provider": provider,
        "model": str(model.get("default") or ""),
        "base_url": str(model.get("base_url") or ""),
        "has_key": has_key,
        "env_var": env_name,
    }


# --------------------------------------------------------------------------- swarm


def _swarm_settings() -> dict[str, Any]:
    from agent.swarm import ROLES, load_role_models
    from exelyn_cli.cat_sprites import breed_for

    saved = load_role_models()
    roles = []
    for role in ROLES:
        entry = saved.get(role.id, {})
        breed = breed_for(role.id)
        roles.append({
            "id": role.id,
            "label": role.label,
            "name": role.name,
            "display": breed.display,
            "breed": breed.breed,
            "breed_role": breed.role,
            "personality": breed.personality,
            "color": role.color,
            "badge": role.badge,
            "focus": role.focus,
            "worker": role.worker,
            "model": entry.get("model", ""),
            "provider": entry.get("provider", ""),
        })
    return {"roles": roles, "default_model": _settings().get("model", "")}


def _swarm_save_settings(body: dict[str, Any]) -> dict[str, Any]:
    from agent.swarm import ROLE_BY_ID

    incoming = body.get("roles")
    if not isinstance(incoming, dict):
        raise ValueError("roles must be an object keyed by role id")
    clean: dict[str, dict[str, str]] = {}
    for role_id, value in incoming.items():
        if role_id not in ROLE_BY_ID:
            continue
        if isinstance(value, str):
            entry = {"model": value.strip()}
        elif isinstance(value, dict):
            entry = {k: str(value.get(k) or "").strip() for k in ("model", "provider") if str(value.get(k) or "").strip()}
        else:
            continue
        if entry.get("model"):
            clean[role_id] = entry
    _save_config_section("swarm", {"roles": clean})
    _log("swarm.settings.saved", f"{len(clean)} roles")
    return _swarm_settings()


def _swarm_state_payload() -> dict[str, Any]:
    from agent.swarm_events import get_swarm_bus

    with _SWARM_LOCK:
        state = dict(_SWARM_STATE)
    state["ok"] = True
    state["events"] = get_swarm_bus().history(250)
    return state


def _swarm_start(body: dict[str, Any]) -> dict[str, Any]:
    from agent.swarm import SwarmOrchestrator
    from agent.swarm_events import get_swarm_bus

    global _SWARM_THREAD
    task = str(body.get("task") or "").strip()
    if not task:
        raise ValueError("task is required")
    with _SWARM_LOCK:
        if _SWARM_STATE.get("running"):
            raise ValueError("A swarm run is already active.")
        _SWARM_STATE.update({
            "running": True,
            "run_id": "",
            "task": task,
            "started": time.time(),
            "finished": 0.0,
            "summary": "",
            "error": "",
            "simulated": bool(body.get("simulate")),
            "report_path": "",
        })
    bus = get_swarm_bus()
    bus.clear()
    try:
        max_parallel = max(1, min(5, int(body.get("max_parallel") or 4)))
    except (TypeError, ValueError):
        max_parallel = 4
    simulate = bool(body.get("simulate"))
    orchestrator = SwarmOrchestrator(PROJECT_ROOT, bus=bus, max_parallel=max_parallel, step_delay=0.05 if simulate else 0.12)

    def _worker() -> None:
        import asyncio

        try:
            result = asyncio.run(orchestrator.run(task, simulate=simulate)) or {}
            with _SWARM_LOCK:
                _SWARM_STATE.update({
                    "running": False,
                    "run_id": str(result.get("run_id") or ""),
                    "finished": time.time(),
                    "summary": str(result.get("summary") or ""),
                    "simulated": bool(result.get("simulated")),
                    "report_path": str(result.get("report_path") or ""),
                })
            _log("swarm.done", str(result.get("run_id") or ""))
        except Exception as exc:
            message = f"{type(exc).__name__}: {exc}"
            bus.publish({"type": "run.error", "message": message})
            with _SWARM_LOCK:
                _SWARM_STATE.update({"running": False, "finished": time.time(), "error": message})
            _log("swarm.error", message)

    _SWARM_THREAD = threading.Thread(target=_worker, name="exelyn-swarm-web", daemon=True)
    _SWARM_THREAD.start()
    return _swarm_state_payload()


# --------------------------------------------------------------------------- sessions


def _session_path(session_id: str) -> Path:
    safe = re.sub(r"[^a-zA-Z0-9_-]", "", session_id)[:64]
    return _sessions_dir() / f"{safe}.json"


def _new_session(title: str = "New session") -> dict[str, Any]:
    now = time.time()
    session = {
        "id": uuid.uuid4().hex[:12],
        "title": title,
        "created": now,
        "updated": now,
        "messages": [],
    }
    _save_session(session)
    return session


def _save_session(session: dict[str, Any]) -> None:
    session["updated"] = time.time()
    _session_path(session["id"]).write_text(
        json.dumps(session, ensure_ascii=False, indent=2), encoding="utf-8"
    )


def _load_session(session_id: str) -> dict[str, Any] | None:
    path = _session_path(session_id)
    if not path.exists():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception:
        return None


def _list_sessions() -> list[dict[str, Any]]:
    items = []
    for path in _sessions_dir().glob("*.json"):
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except Exception:
            continue
        items.append(
            {
                "id": data.get("id", path.stem),
                "title": data.get("title") or "Untitled",
                "updated": data.get("updated", 0),
                "count": len(data.get("messages") or []),
            }
        )
    items.sort(key=lambda item: item["updated"], reverse=True)
    return items


# --------------------------------------------------------------------------- skills


def _skill_roots() -> list[Path]:
    return [PROJECT_ROOT / "skills", PROJECT_ROOT / "optional-skills"]


def _parse_skill(path: Path) -> dict[str, Any]:
    text = ""
    try:
        text = path.read_text(encoding="utf-8", errors="replace")[:6000]
    except Exception:
        pass
    name = path.parent.name
    description = ""
    front = re.match(r"^---\s*\n(.*?)\n---", text, re.S)
    if front:
        for line in front.group(1).splitlines():
            if line.lower().startswith("name:"):
                name = line.split(":", 1)[1].strip().strip('"\'') or name
            elif line.lower().startswith("description:"):
                description = line.split(":", 1)[1].strip().strip('"\'')
    if not description:
        for line in text.splitlines():
            stripped = line.strip()
            if stripped and not stripped.startswith(("#", "---", "!")):
                description = stripped.lstrip("# ").strip()
                break
    rel = path.parent.relative_to(PROJECT_ROOT)
    return {
        "name": name,
        "description": description[:220],
        "category": rel.parts[1] if len(rel.parts) > 2 else "general",
        "path": str(rel),
        "bundled": rel.parts[0] == "skills",
    }


def _list_skills() -> list[dict[str, Any]]:
    skills = []
    for root in _skill_roots():
        if not root.exists():
            continue
        for path in root.glob("*/*/SKILL.md"):
            skills.append(_parse_skill(path))
    skills.sort(key=lambda item: (item["category"], item["name"]))
    disabled = _disabled_skills()
    for item in skills:
        item["enabled"] = item["path"] not in disabled
    return skills


def _disabled_path() -> Path:
    return _state_dir() / "disabled-skills.json"


def _disabled_skills() -> set[str]:
    path = _disabled_path()
    if not path.exists():
        return set()
    try:
        return set(json.loads(path.read_text(encoding="utf-8")))
    except Exception:
        return set()


def _toggle_skill(path: str, enabled: bool) -> None:
    disabled = _disabled_skills()
    if enabled:
        disabled.discard(path)
    else:
        disabled.add(path)
    _disabled_path().write_text(json.dumps(sorted(disabled)), encoding="utf-8")


# --------------------------------------------------------------------------- cron


def _cron_list() -> list[dict[str, Any]]:
    try:
        from cron.jobs import list_jobs

        jobs = list_jobs(include_disabled=True)
    except Exception as exc:  # pragma: no cover - optional subsystem
        _log("cron.error", str(exc))
        return []
    out = []
    for job in jobs:
        schedule = job.get("schedule_display") or job.get("schedule") or ""
        if isinstance(schedule, dict):
            schedule = schedule.get("display") or schedule.get("expr") or ""
        out.append(
            {
                "id": job.get("id", ""),
                "name": job.get("name") or job.get("prompt", "")[:60],
                "schedule": schedule,
                "enabled": job.get("enabled", True),
                "next_run": job.get("next_run_at") or job.get("next_run") or "",
                "last_status": job.get("last_status") or "",
                "prompt": job.get("prompt", ""),
            }
        )
    return out


def _cron_create(payload: dict[str, Any]) -> dict[str, Any]:
    from cron.jobs import create_job

    job = create_job(
        prompt=payload.get("prompt") or "",
        schedule=payload.get("schedule") or "0 9 * * *",
        name=payload.get("name") or None,
        workdir=str(PROJECT_ROOT),
    )
    return {"ok": True, "job": {"id": job.get("id", ""), "name": job.get("name", "")}}


def _cron_action(job_id: str, action: str) -> dict[str, Any]:
    from cron.jobs import pause_job, remove_job, resume_job, trigger_job

    if action == "pause":
        pause_job(job_id, reason="paused from web GUI")
    elif action == "resume":
        resume_job(job_id)
    elif action == "run":
        trigger_job(job_id)
    elif action == "delete":
        remove_job(job_id)
    else:
        raise ValueError(f"unknown action {action!r}")
    return {"ok": True}


# --------------------------------------------------------------------------- files


def _safe_path(raw: str) -> Path:
    candidate = (PROJECT_ROOT / unquote(raw or ".")).resolve()
    root = PROJECT_ROOT.resolve()
    if candidate != root and root not in candidate.parents:
        raise ValueError("path escapes the workspace")
    return candidate


def _list_files(raw: str) -> dict[str, Any]:
    path = _safe_path(raw)
    if not path.is_dir():
        raise ValueError("not a directory")
    entries = []
    for child in sorted(path.iterdir(), key=lambda p: (p.is_file(), p.name.lower())):
        if child.name in {".git", "node_modules", "__pycache__", ".venv"}:
            continue
        try:
            stat = child.stat()
        except OSError:
            continue
        entries.append(
            {
                "name": child.name,
                "dir": child.is_dir(),
                "size": stat.st_size,
                "rel": str(child.relative_to(PROJECT_ROOT)),
            }
        )
    return {"path": str(path.relative_to(PROJECT_ROOT)), "entries": entries[:400]}


def _read_file(raw: str) -> dict[str, Any]:
    path = _safe_path(raw)
    if not path.is_file():
        raise ValueError("not a file")
    if path.stat().st_size > 400_000:
        raise ValueError("file is larger than 400 KB")
    text = path.read_text(encoding="utf-8", errors="replace")
    return {"path": str(path.relative_to(PROJECT_ROOT)), "content": text}


# --------------------------------------------------------------------------- terminal


def _run_terminal(command: str, timeout: int = 60) -> dict[str, Any]:
    if not command.strip():
        raise ValueError("empty command")
    started = time.time()
    env = dict(os.environ)
    env.setdefault("EXELYN_HOME", str(_home()))
    proc = subprocess.run(
        ["bash", "-lc", command],
        cwd=str(PROJECT_ROOT),
        capture_output=True,
        text=True,
        timeout=timeout,
        env=env,
    )
    out = (proc.stdout or "") + (proc.stderr or "")
    return {
        "exit_code": proc.returncode,
        "output": out[-120_000:],
        "duration": round(time.time() - started, 2),
    }


# --------------------------------------------------------------------------- agent


def _truncate(value: Any, limit: int = 20_000) -> str:
    if value is None:
        return ""
    text = value if isinstance(value, str) else json.dumps(value, ensure_ascii=False, default=str)
    return text if len(text) <= limit else text[:limit] + "\n… (truncated)"


def _emit(agent: Any, payload: dict[str, Any]) -> None:
    queue = getattr(agent, "_webgui_queue", None)
    if queue is not None:
        try:
            queue.put(payload)
        except Exception:
            pass


def _build_agent(settings: dict[str, Any], queue: Any) -> Any:
    from run_agent import AIAgent

    api_key = None
    model_cfg = _load_config().get("model") or {}
    if isinstance(model_cfg, dict):
        api_key = model_cfg.get("api_key")
    if isinstance(api_key, str):
        ref = re.fullmatch(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}", api_key.strip())
        api_key = os.environ.get(ref.group(1)) if ref else api_key.strip()
    env_name = settings.get("env_var") or ""
    if not api_key and env_name:
        api_key = os.environ.get(env_name)

    provider = settings.get("provider")
    if provider in (None, "", "auto"):
        provider = None
    base_url = settings.get("base_url") or None
    if provider == "exelyn":
        try:
            from exelyn_cli.auth_exelyn import resolve_exelyn_runtime_credentials

            creds = resolve_exelyn_runtime_credentials()
            base_url = creds.get("base_url") or base_url
            api_key = creds.get("api_key") or api_key
        except Exception:
            from exelyn_cli.portal_connect import inference_base_url
            from exelyn_cli.portal_registry import get_portal

            spec = get_portal("exelyn")
            base_url = (base_url or (inference_base_url(spec) if spec else "")).rstrip("/") or None
            api_key = api_key or os.environ.get("EXELYN_API_KEY")

    def on_delta(text: Any) -> None:
        if text is None:
            _emit(agent_ref[0], {"type": "delta_end"})
        else:
            _emit(agent_ref[0], {"type": "delta", "text": str(text)})

    def on_progress(event: str, name: str = "", preview: Any = None, args: Any = None, **kw: Any) -> None:
        target = agent_ref[0]
        if event == "tool.started":
            _emit(target, {"type": "tool_start", "name": name, "preview": _truncate(preview, 500), "args": _truncate(args, 4000)})
        elif event == "tool.completed":
            _emit(
                target,
                {
                    "type": "tool_end",
                    "name": name,
                    "duration": kw.get("duration"),
                    "is_error": kw.get("is_error", False),
                    "result": _truncate(kw.get("result"), 12_000),
                },
            )
        elif event == "_thinking":
            _emit(target, {"type": "thinking", "text": _truncate(preview, 800)})

    def on_event(name: str, payload: dict[str, Any]) -> None:
        _emit(agent_ref[0], {"type": "event", "name": name, "payload": _truncate(payload, 2000)})

    agent_ref: list[Any] = [None]
    agent = AIAgent(
        model=settings.get("model") or "",
        provider=provider,
        base_url=base_url,
        api_key=api_key,
        cwd=str(PROJECT_ROOT),
        platform="webgui",
        quiet_mode=True,
        tool_progress_callback=on_progress,
        stream_delta_callback=on_delta,
        event_callback=on_event,
    )
    agent._webgui_queue = queue
    agent_ref[0] = agent
    return agent


def _run_auto_swarm(session: dict[str, Any], message: str, queue: Any, decision: Any) -> None:
    """Run a web chat turn through the swarm and stream the existing cat board."""
    queue.put({
        "type": "swarm.started",
        "task": message,
        "roles": list(getattr(decision, "roles", ()) or ()),
        "reason": getattr(decision, "reason", ""),
        "score": getattr(decision, "score", 0.0),
    })
    queue.put({"type": "status", "status": "thinking"})
    try:
        _swarm_start({"task": message})
    except Exception as exc:
        queue.put({"type": "error", "message": f"Swarm could not start: {exc}"})
        return
    deadline = time.monotonic() + 1800
    while time.monotonic() < deadline:
        with _SWARM_LOCK:
            state = dict(_SWARM_STATE)
        if not state.get("running"):
            break
        time.sleep(0.2)
    with _SWARM_LOCK:
        state = dict(_SWARM_STATE)
    if state.get("running"):
        queue.put({"type": "error", "message": "Swarm is still running after 30 minutes."})
        return
    summary = str(state.get("summary") or state.get("error") or "Swarm finished without a summary.")
    report = str(state.get("report_path") or "")
    final = summary + (f"\n\nReport: `{report}`" if report else "")
    session["messages"].append({"role": "user", "content": message})
    session["messages"].append({"role": "assistant", "content": final})
    if session["title"] in ("", "New session"):
        session["title"] = message.strip().splitlines()[0][:60] or "New session"
    _save_session(session)
    _log("chat.swarm.done", session["id"])
    queue.put({
        "type": "done",
        "text": final,
        "session_id": session["id"],
        "swarm": {
            "run_id": state.get("run_id", ""),
            "report_path": report,
            "simulated": bool(state.get("simulated")),
        },
    })


def _run_turn(session: dict[str, Any], message: str, queue: Any) -> None:
    try:
        settings = _settings()
        if not settings["model"]:
            queue.put(
                {
                    "type": "error",
                    "message": "No model configured. Open Settings, choose a provider and model, then save.",
                }
            )
            return
        try:
            from exelyn_cli.swarm_router import route_task

            decision = route_task(message)
        except Exception:
            decision = None
        if decision is not None and decision.use_swarm:
            _run_auto_swarm(session, message, queue, decision)
            return
        queue.put({"type": "status", "status": "initializing"})
        with _AGENT_LOCK:
            agent = _AGENTS.get(session["id"])
            if agent is None:
                agent = _build_agent(settings, queue)
                _AGENTS[session["id"]] = agent
            else:
                agent._webgui_queue = queue
        queue.put({"type": "status", "status": "thinking"})
        result = agent.run_conversation(message) or {}
        final = result.get("final_response") or ""
        session["messages"].append({"role": "user", "content": message})
        if final:
            session["messages"].append({"role": "assistant", "content": final})
        if session["title"] in ("", "New session"):
            session["title"] = message.strip().splitlines()[0][:60] or "New session"
        _save_session(session)
        _log("chat.done", session["id"])
        queue.put({"type": "done", "text": final, "session_id": session["id"]})
    except Exception as exc:  # surface the real error to the browser
        _log("chat.error", str(exc))
        queue.put({"type": "error", "message": f"{type(exc).__name__}: {exc}"})
    finally:
        queue.put(None)


# --------------------------------------------------------------------------- HTTP


class _Handler(BaseHTTPRequestHandler):
    server_version = "ExelynAgent/1.0"
    protocol_version = "HTTP/1.1"

    # -- helpers ---------------------------------------------------------
    def log_message(self, fmt: str, *args: Any) -> None:  # noqa: A003
        pass

    def _json(self, data: Any, status: int = 200) -> None:
        body = json.dumps(data, ensure_ascii=False, default=str).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self._security_headers()
        self.end_headers()
        self.wfile.write(body)

    def _error(self, message: str, status: int = 400) -> None:
        self._json({"ok": False, "error": message}, status)

    def _security_headers(self) -> None:
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("X-Frame-Options", "DENY")
        self.send_header("Referrer-Policy", "no-referrer")

    def _authorized(self, query: dict[str, list[str]]) -> bool:
        if not self.server.requires_token:  # type: ignore[attr-defined]
            return True
        supplied = self.headers.get("X-Exelyn-Token") or (query.get("token", [""])[0])
        return secrets.compare_digest(str(supplied or ""), self.server.token)  # type: ignore[attr-defined]

    def _body(self) -> dict[str, Any]:
        length = int(self.headers.get("Content-Length") or 0)
        if not length:
            return {}
        raw = self.rfile.read(length)
        try:
            data = json.loads(raw.decode("utf-8"))
            return data if isinstance(data, dict) else {}
        except Exception:
            return {}

    # -- routing ---------------------------------------------------------
    def do_GET(self) -> None:  # noqa: N802
        parsed = urlparse(self.path)
        query = parse_qs(parsed.query)
        if not self._authorized(query):
            self._error("unauthorized", 401)
            return
        try:
            self._route_get(parsed.path, query)
        except ValueError as exc:
            self._error(str(exc), 400)
        except Exception as exc:
            _log("http.error", f"{parsed.path}: {exc}")
            self._error(f"{type(exc).__name__}: {exc}", 500)

    def do_POST(self) -> None:  # noqa: N802
        parsed = urlparse(self.path)
        query = parse_qs(parsed.query)
        if not self._authorized(query):
            self._error("unauthorized", 401)
            return
        try:
            self._route_post(parsed.path, query)
        except ValueError as exc:
            self._error(str(exc), 400)
        except Exception as exc:
            _log("http.error", f"{parsed.path}: {exc}")
            self._error(f"{type(exc).__name__}: {exc}", 500)

    def do_DELETE(self) -> None:  # noqa: N802
        parsed = urlparse(self.path)
        query = parse_qs(parsed.query)
        if not self._authorized(query):
            self._error("unauthorized", 401)
            return
        try:
            if parsed.path.startswith("/api/sessions/"):
                session_id = parsed.path.rsplit("/", 1)[-1]
                _session_path(session_id).unlink(missing_ok=True)
                _AGENTS.pop(session_id, None)
                self._json({"ok": True})
                return
            self._error("not found", 404)
        except Exception as exc:
            self._error(f"{type(exc).__name__}: {exc}", 500)

    def _route_get(self, path: str, query: dict[str, list[str]]) -> None:
        if path in ("/", "/index.html"):
            self._static("index.html", "text/html; charset=utf-8")
        elif path == "/app.css":
            self._static("app.css", "text/css; charset=utf-8")
        elif path == "/app.js":
            self._static("app.js", "text/javascript; charset=utf-8")
        elif path == "/favicon.svg":
            self._static("favicon.svg", "image/svg+xml")
        elif path == "/api/state":
            self._json(
                {
                    "ok": True,
                    "app": APP_NAME,
                    "version": _version(),
                    "cwd": str(PROJECT_ROOT),
                    "home": str(_home()),
                    "settings": _settings(),
                    "providers": _providers(),
                    "portals": _portals_state(),
                    "swarm": _swarm_settings(),
                    "auth_required": self.server.requires_token,  # type: ignore[attr-defined]
                }
            )
        elif path == "/api/portals":
            self._json({"ok": True, **_portals_state()})
        elif path == "/api/portal/models":
            self._json({"ok": True, **_portal_models(query.get("id", [""])[0])})
        elif path == "/api/sessions":
            self._json({"ok": True, "sessions": _list_sessions()})
        elif path.startswith("/api/sessions/"):
            session = _load_session(path.rsplit("/", 1)[-1])
            self._json({"ok": bool(session), "session": session}, 200 if session else 404)
        elif path == "/api/skills":
            self._json({"ok": True, "skills": _list_skills()})
        elif path == "/api/cron":
            self._json({"ok": True, "jobs": _cron_list()})
        elif path == "/api/files":
            self._json({"ok": True, **_list_files(query.get("path", ["."])[0])})
        elif path == "/api/file":
            self._json({"ok": True, **_read_file(query.get("path", [""])[0])})
        elif path == "/api/logs":
            with _EVENTS_LOCK:
                events = list(_EVENTS[-120:])
            self._json({"ok": True, "events": events})
        elif path == "/api/swarm/state":
            self._json(_swarm_state_payload())
        elif path == "/api/swarm/settings":
            self._json({"ok": True, **_swarm_settings()})
        elif path == "/api/swarm/sprites":
            from exelyn_cli.cat_sprites import sprite_catalog

            self._json({"ok": True, "roles": sprite_catalog()})
        elif path == "/api/swarm/stream":
            self._swarm_stream()
        elif path == "/api/health":
            self._json({"ok": True, "app": APP_NAME, "pid": os.getpid()})
        else:
            self._error("not found", 404)

    def _route_post(self, path: str, query: dict[str, list[str]]) -> None:
        body = self._body()
        if path == "/api/settings":
            self._save_settings(body)
            self._json({"ok": True, "settings": _settings()})
        elif path == "/api/portal/select":
            self._json({"ok": True, **_select_portal(str(body.get("id") or ""))})
        elif path == "/api/portal/discover":
            self._json({"ok": True, **_portal_discover(str(body.get("id") or ""))})
        elif path == "/api/portal/connect":
            self._json({"ok": True, **_portal_connect(
                str(body.get("id") or ""), str(body.get("api_key") or ""))})
        elif path == "/api/portal/device/start":
            self._json({"ok": True, **_portal_device_start(str(body.get("id") or ""))})
        elif path == "/api/portal/device/poll":
            self._json({"ok": True, **_portal_device_poll(
                str(body.get("id") or ""), str(body.get("device_code") or ""))})
        elif path == "/api/portal/models":
            self._json({"ok": True, **_portal_models(str(body.get("id") or ""))})
        elif path == "/api/sessions":
            session = _new_session(str(body.get("title") or "New session"))
            self._json({"ok": True, "session": session})
        elif path == "/api/skills/toggle":
            _toggle_skill(str(body.get("path") or ""), bool(body.get("enabled", True)))
            self._json({"ok": True, "skills": _list_skills()})
        elif path == "/api/cron":
            self._json({"ok": True, **_cron_create(body)})
        elif path.startswith("/api/cron/"):
            parts = path.strip("/").split("/")
            job_id = parts[2] if len(parts) > 2 else ""
            action = parts[3] if len(parts) > 3 else ""
            self._json({"ok": True, **_cron_action(job_id, action)})
        elif path == "/api/terminal":
            self._json({"ok": True, **_run_terminal(str(body.get("command") or ""))})
        elif path == "/api/swarm":
            self._json(_swarm_start(body))
        elif path == "/api/swarm/settings":
            self._json({"ok": True, **_swarm_save_settings(body)})
        elif path == "/api/chat":
            self._chat(body)
        else:
            self._error("not found", 404)

    def _save_settings(self, body: dict[str, Any]) -> None:
        provider = str(body.get("provider") or "auto")
        if provider not in _MODEL_CATALOG:
            raise ValueError("unknown provider")
        update: dict[str, Any] = {"provider": provider}
        if body.get("model"):
            update["default"] = str(body["model"]).strip()
        if body.get("base_url"):
            update["base_url"] = str(body["base_url"]).strip()
        elif provider not in ("custom", "auto"):
            update["base_url"] = _MODEL_CATALOG[provider].get("base_url") or ""
        key = str(body.get("api_key") or "").strip()
        if key:
            update["api_key"] = key
            _write_env(_MODEL_CATALOG[provider].get("env", ""), key)
        _save_config(update)
        _AGENTS.clear()
        _log("settings.saved", provider)

    def _chat(self, body: dict[str, Any]) -> None:
        message = str(body.get("message") or "").strip()
        if not message:
            self._error("message is required")
            return
        session_id = str(body.get("session_id") or "")
        session = _load_session(session_id) if session_id else None
        if session is None:
            session = _new_session()
        queue: Any = __import__("queue").Queue()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream; charset=utf-8")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Connection", "close")
        self.send_header("X-Accel-Buffering", "no")
        self._security_headers()
        self.end_headers()
        self.wfile.flush()

        def send(payload: dict[str, Any]) -> None:
            self.wfile.write(f"data: {json.dumps(payload, ensure_ascii=False)}\n\n".encode("utf-8"))
            self.wfile.flush()

        send({"type": "session", "session_id": session["id"], "title": session.get("title", "")})
        worker = threading.Thread(target=_run_turn, args=(session, message, queue), daemon=True)
        worker.start()
        last = time.time()
        try:
            while True:
                try:
                    item = queue.get(timeout=1.0)
                except Exception:
                    if time.time() - last > 15:
                        self.wfile.write(b": keep-alive\n\n")
                        self.wfile.flush()
                        last = time.time()
                    if not worker.is_alive() and queue.empty():
                        break
                    continue
                if item is None:
                    break
                send(item)
                last = time.time()
        except (BrokenPipeError, ConnectionResetError):
            pass
        finally:
            self.close_connection = True

    def _swarm_stream(self) -> None:
        """Server-Sent Events feed for the live cat board."""
        from agent.swarm_events import get_swarm_bus

        bus = get_swarm_bus()
        subscriber, history = bus.subscribe(replay=True)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream; charset=utf-8")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Connection", "close")
        self.send_header("X-Accel-Buffering", "no")
        self._security_headers()
        self.end_headers()
        self.wfile.flush()

        def send(payload: dict[str, Any]) -> None:
            self.wfile.write(f"data: {json.dumps(payload, ensure_ascii=False)}\n\n".encode("utf-8"))
            self.wfile.flush()

        try:
            send({"type": "stream.open", "ok": True})
            for event in history:
                send(event)
            last = time.time()
            while True:
                try:
                    event = subscriber.get(timeout=1.0)
                except Exception:
                    if time.time() - last > 15:
                        self.wfile.write(b": keep-alive\n\n")
                        self.wfile.flush()
                        last = time.time()
                    continue
                send(event)
                last = time.time()
        except (BrokenPipeError, ConnectionResetError):
            pass
        finally:
            bus.unsubscribe(subscriber)
            self.close_connection = True

    def _static(self, name: str, content_type: str) -> None:
        path = STATIC_DIR / name
        if not path.exists():
            self._error("not found", 404)
            return
        data = path.read_bytes()
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-cache")
        self._security_headers()
        self.end_headers()
        self.wfile.write(data)


def _providers() -> list[dict[str, Any]]:
    return [
        {"id": key, "label": value["label"], "models": value["models"], "base_url": value["base_url"]}
        for key, value in _MODEL_CATALOG.items()
    ]


def _portals_state() -> dict[str, Any]:
    from exelyn_cli.portal_registry import PORTALS, active_portal_id
    from exelyn_cli.portal_store import portal_state_summary

    active = active_portal_id()
    return {
        "active": active,
        "portals": [portal_state_summary(portal.id) for portal in PORTALS],
    }


def _select_portal(portal_id: str) -> dict[str, Any]:
    from exelyn_cli.portal_store import set_active_portal

    set_active_portal(portal_id)
    _AGENTS.clear()
    _log("portal.selected", portal_id)
    return _portals_state()


def _portal_discover(portal_id: str) -> dict[str, Any]:
    from exelyn_cli.portal_connect import PortalError, connect_discovered_credentials
    from exelyn_cli.portal_registry import get_portal

    spec = get_portal(portal_id)
    if spec is None:
        raise ValueError(f"Unknown portal: {portal_id}")
    if spec.auth_kind != "api_key":
        raise ValueError(f"{spec.label} does not use an API key")
    try:
        result = connect_discovered_credentials(spec)
    except PortalError as exc:
        raise ValueError(str(exc)) from exc
    if result is None:
        return {**_portals_state(), "found": False, "portal_id": spec.id, "models": []}
    _AGENTS.clear()
    _log("portal.discovered", spec.id)
    return {
        **_portals_state(),
        "found": True,
        "connected": spec.id,
        "source": result.get("source") or "",
        "models": result.get("models") or [],
    }


def _portal_connect(portal_id: str, api_key: str) -> dict[str, Any]:
    from exelyn_cli.portal_connect import PortalError, connect_with_api_key

    if not portal_id:
        raise ValueError("portal id is required")
    if not api_key:
        raise ValueError("API key is required")
    try:
        result = connect_with_api_key(portal_id, api_key)
    except PortalError as exc:
        raise ValueError(str(exc)) from exc
    _AGENTS.clear()
    _log("portal.connected", portal_id)
    return {**_portals_state(), "models": result.get("models") or [], "connected": portal_id}


def _portal_device_start(portal_id: str) -> dict[str, Any]:
    from exelyn_cli.portal_connect import PortalError, start_device_flow
    from exelyn_cli.portal_registry import get_portal

    spec = get_portal(portal_id)
    if spec is None:
        raise ValueError(f"Unknown portal: {portal_id}")
    try:
        info = start_device_flow(spec)
    except PortalError as exc:
        raise ValueError(str(exc)) from exc
    _log("portal.device.started", spec.id)
    return info


def _portal_device_poll(portal_id: str, device_code: str) -> dict[str, Any]:
    from exelyn_cli.portal_connect import PortalError, poll_device_flow
    from exelyn_cli.portal_registry import get_portal

    spec = get_portal(portal_id)
    if spec is None:
        raise ValueError(f"Unknown portal: {portal_id}")
    if not device_code:
        raise ValueError("device_code is required")
    try:
        result = poll_device_flow(spec, device_code)
    except PortalError as exc:
        raise ValueError(str(exc)) from exc
    if result.get("status") == "approved":
        _AGENTS.clear()
        _log("portal.device.approved", spec.id)
        result.pop("access_token", None)
        result.update(_portals_state())
    return result


def _portal_models(portal_id: str) -> dict[str, Any]:
    from exelyn_cli.portal_connect import PortalError, fetch_models
    from exelyn_cli.portal_registry import get_portal

    spec = get_portal(portal_id)
    if spec is None:
        raise ValueError(f"Unknown portal: {portal_id}")
    try:
        models = fetch_models(spec)
    except PortalError as exc:
        raise ValueError(str(exc)) from exc
    return {"portal_id": spec.id, "models": models, "count": len(models)}


def _version() -> str:
    try:
        from exelyn_cli.version_info import get_version_info

        info = get_version_info()
        return str(getattr(info, "display_version", "") or getattr(info, "base_version", "") or "")
    except Exception:
        return ""


def _lan_ip() -> str:
    import socket

    try:
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            sock.connect(("8.8.8.8", 80))
            return sock.getsockname()[0]
        finally:
            sock.close()
    except Exception:
        return "127.0.0.1"


def _open_browser(url: str) -> None:
    try:
        webbrowser.open(url)
    except Exception:
        pass


def run_web_gui(
    host: str = "127.0.0.1",
    port: int = 9119,
    open_browser: bool = True,
    token: str | None = None,
) -> int:
    """Serve the EXELYN AGENT web GUI and block until interrupted."""
    loopback = host in ("127.0.0.1", "localhost", "::1")
    requires_token = not loopback
    if requires_token and not token:
        token = secrets.token_urlsafe(18)
    httpd = ThreadingHTTPServer((host, port), _Handler)
    httpd.daemon_threads = True
    httpd.requires_token = requires_token  # type: ignore[attr-defined]
    httpd.token = token or ""  # type: ignore[attr-defined]
    shown = _lan_ip() if host in ("0.0.0.0", "::") else host
    suffix = f"?token={token}" if requires_token else ""
    url = f"http://{shown}:{port}/{suffix}"
    print()
    print(f"  {APP_NAME}  ·  local web GUI")
    print(f"  → {url}")
    print(f"  workspace: {PROJECT_ROOT}")
    print("  press Ctrl+C to stop")
    print()
    _log("server.start", url)
    if open_browser:
        threading.Thread(target=_open_browser, args=(url,), daemon=True).start()
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        print("\n  stopping…")
    finally:
        httpd.shutdown()
        httpd.server_close()
    return 0
