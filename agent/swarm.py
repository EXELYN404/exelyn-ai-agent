"""Multi-agent swarm orchestration for EXELYN AGENT.

A run has one lead (orchestrator) and five specialist cats.  The specialists
work in parallel inside isolated directories under
``<workspace>/.exelyn/swarm/<run-id>/<role>/``.  Shared writes go through
:class:`FileLockRegistry`, and every status change is published on
:class:`agent.swarm_events.SwarmEventBus` for the CLI TUI and the web GUI.
"""

from __future__ import annotations

import asyncio
import contextvars
import json
import threading
import time
import uuid
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Iterable, Protocol

from agent.swarm_events import SwarmEventBus, get_swarm_bus

DEFAULT_MAX_PARALLEL = 4

SWARM_CHILD: contextvars.ContextVar[bool] = contextvars.ContextVar("exelyn_swarm_child", default=False)


def is_swarm_child() -> bool:
    """True inside a worker agent, so ``delegate_swarm`` cannot recurse forever."""
    return bool(SWARM_CHILD.get())


@dataclass(frozen=True)
class SwarmRole:
    id: str
    label: str
    name: str
    color: str
    badge: str
    focus: str
    worker: bool = True


ROLES: tuple[SwarmRole, ...] = (
    SwarmRole("lead", "Lead", "Tuxedo Lead", "#E5E7EB", "[LEAD]", "Decompose the task, coordinate the team, and merge the result.", worker=False),
    SwarmRole("architect", "Architect", "Siamese Architect", "#06B6D4", "[ARCH]", "Project structure, schemas, and architecture.", True),
    SwarmRole("frontend", "Frontend", "Calico Frontend", "#8B5CF6", "[UI]", "UI, UX, components, and styling.", True),
    SwarmRole("backend", "Backend", "Russian Blue Backend", "#10B981", "[API]", "APIs, server logic, and persistence.", True),
    SwarmRole("researcher", "Researcher", "Ginger Tabby Researcher", "#38BDF8", "[DOCS]", "Documentation, file analysis, and web research.", True),
    SwarmRole("qa", "QA", "Void QA", "#F59E0B", "[TEST]", "Tests, verification, and bug hunting.", True),
)

ROLE_BY_ID = {role.id: role for role in ROLES}
WORKER_ROLES = tuple(role for role in ROLES if role.worker)

_STATUS_PROGRESS = {
    "idle": 0,
    "waiting": 4,
    "thinking": 18,
    "coding": 45,
    "running_tool": 65,
    "done": 100,
    "error": 100,
}


class SwarmRunner(Protocol):
    def run(self, role: SwarmRole, prompt: str, cwd: Path, emit: Callable[..., None]) -> dict[str, Any]:
        ...


class FileLockRegistry:
    """Per-path locks for the few writes the swarm itself performs."""

    def __init__(self) -> None:
        self._locks: dict[str, threading.Lock] = {}
        self._guard = threading.Lock()

    def lock_for(self, path: Path | str) -> threading.Lock:
        key = str(Path(path).resolve())
        with self._guard:
            return self._locks.setdefault(key, threading.Lock())

    def write_text(self, path: Path | str, text: str) -> Path:
        target = Path(path)
        with self.lock_for(target):
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text, encoding="utf-8")
        return target


@dataclass
class SwarmTask:
    role: SwarmRole
    prompt: str
    cwd: Path


@dataclass
class SwarmResult:
    role: str
    status: str
    summary: str
    files: list[str] = field(default_factory=list)
    error: str = ""

    def to_dict(self) -> dict[str, Any]:
        return {
            "role": self.role,
            "status": self.status,
            "summary": self.summary,
            "files": list(self.files),
            "error": self.error,
        }


def _role_prompt(role: SwarmRole, task: str) -> str:
    return (
        f"You are {role.name}, the {role.label} cat in an EXELYN AGENT swarm.\n"
        f"Role: {role.focus}\n"
        f"Mission: {task}\n\n"
        "Work only inside the current directory. Create the files your role owns. "
        "Keep the output focused, practical, and ready for the lead to merge. "
        "When you finish, reply with a short summary and the paths you created."
    )


def _safe_text(value: Any, limit: int = 500) -> str:
    text = str(value or "").replace("\r", " ").replace("\n", " ").strip()
    return text[:limit]


def _runtime_from_config() -> dict[str, Any]:
    """Best-effort runtime from the normal EXELYN config and active portal."""
    runtime: dict[str, Any] = {"model": "", "provider": None, "base_url": None, "api_key": None}
    try:
        from exelyn_cli.config import load_config

        cfg = load_config()
        model_cfg = cfg.get("model") if isinstance(cfg.get("model"), dict) else {}
        runtime["model"] = str(model_cfg.get("default") or "").strip()
        runtime["provider"] = str(model_cfg.get("provider") or "").strip() or None
        runtime["base_url"] = str(model_cfg.get("base_url") or "").strip() or None
        api_key = model_cfg.get("api_key")
        runtime["api_key"] = str(api_key).strip() if isinstance(api_key, str) and api_key.strip() else None
    except Exception:
        pass
    if runtime["provider"] == "exelyn":
        try:
            from exelyn_cli.auth_exelyn import resolve_exelyn_runtime_credentials

            creds = resolve_exelyn_runtime_credentials()
            runtime["base_url"] = creds.get("base_url") or runtime["base_url"]
            runtime["api_key"] = creds.get("api_key") or runtime["api_key"]
        except Exception:
            pass
    return runtime


def load_role_models() -> dict[str, dict[str, str]]:
    """Read ``swarm.roles`` from config; accepts a string or a small mapping per role."""
    out: dict[str, dict[str, str]] = {}
    try:
        from exelyn_cli.config import load_config

        cfg = load_config()
        roles = cfg.get("swarm", {}).get("roles", {}) if isinstance(cfg.get("swarm"), dict) else {}
        if not isinstance(roles, dict):
            return out
        for role_id, value in roles.items():
            if role_id not in ROLE_BY_ID:
                continue
            if isinstance(value, str) and value.strip():
                out[role_id] = {"model": value.strip()}
            elif isinstance(value, dict):
                entry = {k: str(v).strip() for k, v in value.items() if k in ("model", "provider", "base_url") and str(v).strip()}
                if entry:
                    out[role_id] = entry
    except Exception:
        pass
    return out


class AIAgentRunner:
    """Run a real EXELYN sub-agent for one role."""

    def __init__(self, runtime: dict[str, Any], role_models: dict[str, dict[str, str]] | None = None, *, max_iterations: int = 30) -> None:
        self.runtime = dict(runtime)
        self.role_models = role_models or {}
        self.max_iterations = max_iterations

    def _runtime_for(self, role: SwarmRole) -> dict[str, Any]:
        runtime = dict(self.runtime)
        override = self.role_models.get(role.id) or {}
        for key in ("model", "provider", "base_url"):
            if override.get(key):
                runtime[key] = override[key]
        return runtime

    def run(self, role: SwarmRole, prompt: str, cwd: Path, emit: Callable[..., None]) -> dict[str, Any]:
        from run_agent import AIAgent

        runtime = self._runtime_for(role)
        thought: list[str] = []

        def on_delta(text: Any) -> None:
            if text:
                thought.append(str(text))
                if len(thought) > 8:
                    del thought[:-8]
                emit("thinking", thought_snippet=_safe_text("".join(thought), 280))

        def on_progress(event: str, name: str = "", preview: Any = None, args: Any = None, **kw: Any) -> None:
            if event == "tool.started":
                target = ""
                if isinstance(args, dict):
                    target = str(args.get("path") or args.get("file") or args.get("filename") or "")
                emit(
                    "running_tool",
                    current_action=f"⚡ {name}: {_safe_text(preview, 120)}",
                    tool_name=name,
                    target_file=target,
                    thought_snippet=_safe_text(preview, 280),
                )
            elif event == "tool.completed":
                emit(
                    "coding",
                    current_action=f"✓ {name}",
                    tool_name=name,
                    thought_snippet=_safe_text(kw.get("result"), 280),
                    preview=_safe_text(kw.get("result"), 1200),
                )
            elif event == "_thinking":
                emit("thinking", thought_snippet=_safe_text(preview, 280))

        emit("thinking", current_action="Reading the mission…")
        token = SWARM_CHILD.set(True)
        try:
            agent = AIAgent(
                model=runtime.get("model") or "",
                provider=runtime.get("provider"),
                base_url=runtime.get("base_url"),
                api_key=runtime.get("api_key"),
                cwd=str(cwd),
                platform="swarm",
                quiet_mode=True,
                max_iterations=self.max_iterations,
                ephemeral_system_prompt=_role_prompt(role, prompt),
                skip_context_files=True,
                skip_memory=True,
                tool_progress_callback=on_progress,
                stream_delta_callback=on_delta,
            )
            emit("coding", current_action="Working in the role workspace…")
            result = agent.run_conversation(f"Mission: {prompt}") or {}
        finally:
            SWARM_CHILD.reset(token)
        summary = str(result.get("final_response") or "").strip() or "Completed without a written summary."
        files = sorted(str(path.relative_to(cwd)) for path in cwd.rglob("*") if path.is_file())
        return {"summary": summary, "files": files}


class SimulationRunner:
    """Deterministic runner used by tests, ``--simulate``, and unconfigured installs."""

    _STEPS: dict[str, tuple[str, ...]] = {
        "architect": ("Mapping modules and contracts…", "Writing ARCHITECTURE.md…", "Checking dependency boundaries…"),
        "frontend": ("Sketching the component tree…", "Writing frontend/App.jsx…", "Polishing responsive states…"),
        "backend": ("Designing routes and models…", "Writing backend/api.py…", "Wiring validation and errors…"),
        "researcher": ("Scanning local project files…", "Writing RESEARCH.md…", "Collecting implementation notes…"),
        "qa": ("Deriving test cases…", "Writing tests/test_api.py…", "Running the verification checklist…"),
    }
    _FILES: dict[str, tuple[str, str]] = {
        "architect": ("ARCHITECTURE.md", "# Architecture\n\n- API layer: backend/api.py\n- UI layer: frontend/App.jsx\n- Tests: tests/test_api.py\n"),
        "frontend": ("frontend/App.jsx", "export default function App() {\n  return <main>EXELYN REST API demo</main>;\n}\n"),
        "backend": ("backend/api.py", "from http.server import BaseHTTPRequestHandler, HTTPServer\n\nclass Handler(BaseHTTPRequestHandler):\n    def do_GET(self):\n        self.send_response(200)\n        self.end_headers()\n        self.wfile.write(b'{\"ok\": true}')\n\nif __name__ == '__main__':\n    HTTPServer(('127.0.0.1', 8080), Handler).serve_forever()\n"),
        "researcher": ("RESEARCH.md", "# Research notes\n\n- Keep the demo dependency-free.\n- Use a small JSON HTTP handler for the REST example.\n"),
        "qa": ("tests/test_api.py", "def test_demo_placeholder():\n    assert True\n"),
    }

    def __init__(self, *, step_delay: float = 0.12, locks: FileLockRegistry | None = None) -> None:
        self.step_delay = step_delay
        self.locks = locks or FileLockRegistry()

    def run(self, role: SwarmRole, prompt: str, cwd: Path, emit: Callable[..., None]) -> dict[str, Any]:
        steps = self._STEPS.get(role.id, ("Thinking…", "Writing files…", "Finishing…"))
        for index, action in enumerate(steps, start=1):
            time.sleep(self.step_delay)
            emit(
                "coding" if index > 1 else "thinking",
                current_action=action,
                progress=min(90, 15 + index * 22),
                thought_snippet=f"{role.label} is working on: {action}",
            )
        filename, content = self._FILES.get(role.id, ("NOTES.md", f"# {role.label}\n"))
        path = self.locks.write_text(cwd / filename, content)
        emit("running_tool", current_action=f"✎ write: {filename}", tool_name="write_file", target_file=filename, progress=92, preview=content)
        time.sleep(self.step_delay)
        return {
            "summary": f"{role.label} produced {filename}.",
            "files": [str(path.relative_to(cwd))],
        }


class SwarmOrchestrator:
    """Coordinate one swarm run and publish live events."""

    def __init__(
        self,
        workspace: Path | str,
        *,
        bus: SwarmEventBus | None = None,
        runner: SwarmRunner | None = None,
        max_parallel: int = DEFAULT_MAX_PARALLEL,
        role_models: dict[str, dict[str, str]] | None = None,
        step_delay: float = 0.12,
    ) -> None:
        self.workspace = Path(workspace).resolve()
        self.bus = bus or get_swarm_bus()
        self.max_parallel = max(1, int(max_parallel))
        self.role_models = role_models if role_models is not None else load_role_models()
        self.step_delay = step_delay
        self.locks = FileLockRegistry()
        self._runner = runner
        self._logs: dict[str, list[str]] = {}
        self._log_lock = threading.Lock()
        self._started = time.monotonic()

    def _runner_for(self, simulate: bool) -> SwarmRunner:
        if simulate:
            return SimulationRunner(step_delay=self.step_delay, locks=self.locks)
        if self._runner is not None:
            return self._runner
        runtime = _runtime_from_config()
        role_ready = all((self.role_models.get(role.id) or {}).get("model") for role in WORKER_ROLES)
        if runtime.get("model") or role_ready:
            return AIAgentRunner(runtime, self.role_models)
        return SimulationRunner(step_delay=self.step_delay, locks=self.locks)

    def _emit(self, run_id: str, role: SwarmRole, status: str, **fields: Any) -> None:
        action = _safe_text(fields.pop("current_action", ""), 220)
        thought = _safe_text(fields.pop("thought_snippet", ""), 280)
        if action:
            with self._log_lock:
                log = self._logs.setdefault(role.id, [])
                if not log or log[-1] != action:
                    log.append(action)
                    del log[:-4]
        with self._log_lock:
            log = list(self._logs.get(role.id, []))
        self.bus.publish({
            "type": "agent",
            "run_id": run_id,
            "agent_id": role.id,
            "role": role.id,
            "name": role.name,
            "label": role.label,
            "color": role.color,
            "badge": role.badge,
            "status": status,
            "current_action": action,
            "tool_name": _safe_text(fields.pop("tool_name", ""), 80),
            "target_file": _safe_text(fields.pop("target_file", ""), 160),
            "progress": int(fields.pop("progress", _STATUS_PROGRESS.get(status, 0)) or 0),
            "elapsed_sec": round(time.monotonic() - self._started, 1),
            "thought_snippet": thought,
            "log": log,
            "preview": _safe_text(fields.pop("preview", ""), 1600),
            **fields,
        })

    def _run_role(self, run_id: str, role: SwarmRole, task: str, cwd: Path, runner: SwarmRunner) -> SwarmResult:
        self._emit(run_id, role, "thinking", current_action=f"Taking the {role.label} lane…")
        try:
            result = runner.run(role, task, cwd, lambda status, **kw: self._emit(run_id, role, status, **kw))
            summary = str(result.get("summary") or "").strip() or "Completed."
            files = list(result.get("files") or [])
            self._emit(run_id, role, "done", current_action="Completed", progress=100, thought_snippet=summary[:280])
            return SwarmResult(role.id, "done", summary, files)
        except Exception as exc:
            message = f"{type(exc).__name__}: {exc}"
            self._emit(run_id, role, "error", current_action=message, progress=100, thought_snippet=message)
            return SwarmResult(role.id, "error", "", error=message)

    async def run(self, task: str, *, simulate: bool = False) -> dict[str, Any]:
        task = str(task or "").strip()
        if not task:
            raise ValueError("A swarm task is required.")
        run_id = time.strftime("%Y%m%d-%H%M%S") + "-" + uuid.uuid4().hex[:6]
        self._started = time.monotonic()
        self._logs.clear()
        run_dir = self.workspace / ".exelyn" / "swarm" / run_id
        run_dir.mkdir(parents=True, exist_ok=True)
        runner = self._runner_for(simulate)
        simulated = isinstance(runner, SimulationRunner)

        self.bus.publish({
            "type": "run.started",
            "run_id": run_id,
            "task": task,
            "total_agents": len(WORKER_ROLES),
            "started_at": time.time(),
            "simulated": simulated,
            "workspace": str(self.workspace),
            "run_dir": str(run_dir),
        })
        lead = ROLE_BY_ID["lead"]
        self._emit(run_id, lead, "thinking", current_action="Decomposing the mission…", progress=8)

        for role in WORKER_ROLES:
            self._emit(run_id, role, "idle", current_action="Queued", progress=0)

        semaphore = asyncio.Semaphore(self.max_parallel)
        completed = 0
        progress_lock = asyncio.Lock()

        async def worker(role: SwarmRole) -> SwarmResult:
            nonlocal completed
            self._emit(run_id, role, "waiting", current_action="Waiting for a worker slot…", progress=4)
            async with semaphore:
                self._emit(run_id, role, "thinking", current_action="Starting…", progress=10)
                result = await asyncio.to_thread(self._run_role, run_id, role, task, run_dir / role.id, runner)
            async with progress_lock:
                completed += 1
                self.bus.publish({
                    "type": "run.progress",
                    "run_id": run_id,
                    "completed": completed,
                    "total": len(WORKER_ROLES),
                    "progress": round(completed / len(WORKER_ROLES) * 100),
                    "elapsed_sec": round(time.monotonic() - self._started, 1),
                })
            return result

        results = await asyncio.gather(*(worker(role) for role in WORKER_ROLES))
        summary = self._write_report(run_id, task, run_dir, results)
        self._emit(run_id, lead, "done", current_action="Merged the team result", progress=100, thought_snippet=summary[:280])
        elapsed = round(time.monotonic() - self._started, 1)
        payload = {
            "type": "run.done",
            "run_id": run_id,
            "task": task,
            "status": "done",
            "summary": summary,
            "results": [result.to_dict() for result in results],
            "run_dir": str(run_dir),
            "report_path": str(run_dir / "SWARM_REPORT.md"),
            "elapsed_sec": elapsed,
            "simulated": simulated,
        }
        self.bus.publish(payload)
        return payload

    def _write_report(self, run_id: str, task: str, run_dir: Path, results: Iterable[SwarmResult]) -> str:
        rows = []
        for result in results:
            role = ROLE_BY_ID.get(result.role)
            label = role.label if role else result.role
            rows.append(f"| {label} | {result.status} | {', '.join(result.files) or '—'} |")
        summary = f"Swarm completed with {sum(1 for r in results if r.status == 'done')}/{len(WORKER_ROLES)} cats successful."
        body = "\n".join([
            "# EXELYN AGENT — Swarm Report",
            "",
            f"- Run: `{run_id}`",
            f"- Mission: {task}",
            f"- Result: {summary}",
            "",
            "| Role | Status | Files |",
            "|---|---|---|",
            *rows,
            "",
            "## Summaries",
            "",
            *[f"### {ROLE_BY_ID[r.role].label if r.role in ROLE_BY_ID else r.role}\n\n{r.summary or r.error or '—'}\n" for r in results],
        ])
        self.locks.write_text(run_dir / "SWARM_REPORT.md", body)
        self.locks.write_text(run_dir / "run.json", json.dumps({
            "run_id": run_id,
            "task": task,
            "summary": summary,
            "results": [result.to_dict() for result in results],
        }, indent=2))
        return summary


async def run_swarm(task: str, *, workspace: Path | str = ".", simulate: bool = False, bus: SwarmEventBus | None = None) -> dict[str, Any]:
    """Convenience entry point for scripts and tests."""
    return await SwarmOrchestrator(workspace, bus=bus).run(task, simulate=simulate)
