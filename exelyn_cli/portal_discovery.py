"""Discover API keys already stored by local Kilo Code or OpenCode clients.

The discovery is read-only and best-effort.  It never prints or returns a token
to a caller that only needs status: callers receive the token solely to import it
into the EXELYN credential store, and the UI displays only the source label.
"""

from __future__ import annotations

import json
import os
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterator, Optional

from exelyn_cli.portal_registry import PortalSpec


@dataclass(frozen=True)
class DiscoveredCredential:
    """A locally found credential plus the non-secret source label."""

    portal_id: str
    token: str
    source: str
    models: tuple[str, ...] = ()


_KEY_HINTS = (
    "api_key", "apikey", "api-key", "access_token", "accesstoken", "access-token",
    "token", "secret", "key", "access",
)
_KEY_VALUE_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._\-]{15,511}$")
_ENV_LINE_RE = re.compile(r"^\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.+?)\s*$")


def _looks_like_key(value: str) -> bool:
    token = (value or "").strip().strip("'\"")
    if not token or any(ch.isspace() for ch in token):
        return False
    if token.startswith(("sk-", "kilo_", "oc_", "opencode_")):
        return True
    return bool(_KEY_VALUE_RE.match(token))


def _is_key_name(name: str) -> bool:
    leaf = name.rsplit(".", 1)[-1].strip("[]").lower()
    return any(leaf == hint or leaf.endswith(hint) for hint in _KEY_HINTS)


def _iter_strings(value: Any, prefix: str = "") -> Iterator[tuple[str, str]]:
    if isinstance(value, dict):
        for key, child in value.items():
            child_prefix = f"{prefix}.{key}" if prefix else str(key)
            yield from _iter_strings(child, child_prefix)
    elif isinstance(value, list):
        for index, child in enumerate(value):
            yield from _iter_strings(child, f"{prefix}[{index}]")
    elif isinstance(value, str):
        yield prefix, value


def _payload_candidates(payload: Any, path: Path) -> list[tuple[str, str]]:
    scored: list[tuple[int, str, str]] = []
    for name, value in _iter_strings(payload):
        if not _is_key_name(name) or not _looks_like_key(value):
            continue
        leaf = name.rsplit(".", 1)[-1].lower()
        score = 0
        if "api" in leaf:
            score += 2
        if "key" in leaf:
            score += 2
        if "token" in leaf:
            score += 1
        scored.append((score, value.strip().strip("'\""), f"file:{path}:{name}"))
    scored.sort(key=lambda item: item[0], reverse=True)
    return [(value, source) for _, value, source in scored]


def _json_candidates(path: Path) -> list[tuple[str, str]]:
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError, TypeError):
        return []
    return _payload_candidates(payload, path)


def _toml_candidates(path: Path) -> list[tuple[str, str]]:
    try:
        import tomllib

        payload = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError, TypeError):
        return []
    return _payload_candidates(payload, path)


def _env_file_candidates(path: Path, names: set[str]) -> list[tuple[str, str]]:
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except OSError:
        return []
    found: list[tuple[str, str]] = []
    for line in lines:
        match = _ENV_LINE_RE.match(line)
        if not match or match.group(1) not in names:
            continue
        value = match.group(2).strip().strip("'\"")
        if _looks_like_key(value):
            found.append((value, f"file:{path}:{match.group(1)}"))
    return found


def _dotenv_value(name: str) -> str:
    try:
        from exelyn_cli.config import get_env_value_prefer_dotenv

        return str(get_env_value_prefer_dotenv(name) or "").strip()
    except Exception:
        return ""


def _user_home() -> Path:
    try:
        from exelyn_constants import sudo_invoker_default_home

        native = sudo_invoker_default_home()
        if native is not None:
            return native.parent
    except Exception:
        pass
    return Path.home()


def _home_paths(*parts: str) -> Path:
    return _user_home().joinpath(*parts)


def _candidate_files(portal_id: str) -> list[Path]:
    paths: list[Path] = []
    if portal_id == "kilocode":
        paths.extend([
            _home_paths(".kilocode", "auth.json"),
            _home_paths(".kilocode", "config.json"),
            _home_paths(".kilocode", "credentials.json"),
            _home_paths(".kilocode", "settings.json"),
            _home_paths(".kilocode", "kilo.json"),
            _home_paths(".kilocode", "config.toml"),
            _home_paths(".kilocode", ".env"),
            _home_paths(".kilocode", "cli", "config.json"),
            _home_paths(".config", "kilocode", "auth.json"),
            _home_paths(".config", "kilocode", "config.json"),
            _home_paths(".config", "kilocode", "settings.json"),
            _home_paths(".config", "kilocode", ".env"),
            _home_paths(".config", "kilo", "auth.json"),
            _home_paths(".config", "kilo", "config.json"),
            _home_paths(".config", "kilo", "kilo.json"),
            _home_paths(".config", "kilo", "settings.json"),
            _home_paths(".config", "kilo", "config.toml"),
            _home_paths(".config", "kilo", ".env"),
            _home_paths(".kilo", "auth.json"),
            _home_paths(".kilo", "config.json"),
            _home_paths(".kilo", "settings.json"),
            _home_paths(".kilo", ".env"),
            _home_paths(".config", "Code", "User", "settings.json"),
            _home_paths(".config", "Code", "User", "globalStorage", "kilocode.kilo-code", "settings.json"),
            _home_paths(".config", "Code", "User", "globalStorage", "kilocode.kilo-code", "auth.json"),
            _home_paths(".config", "Code - OSS", "User", "settings.json"),
            _home_paths(".config", "VSCodium", "User", "settings.json"),
            _home_paths(".vscode-server", "data", "User", "settings.json"),
            _home_paths(".vscode-server", "data", "User", "globalStorage", "kilocode.kilo-code", "settings.json"),
        ])
        appdata = os.environ.get("APPDATA")
        if appdata:
            paths.extend([
                Path(appdata) / "kilocode" / "config.json",
                Path(appdata) / "Code" / "User" / "settings.json",
                Path(appdata) / "Code" / "User" / "globalStorage" / "kilocode.kilo-code" / "settings.json",
            ])
    elif portal_id == "opencode":
        paths.extend([
            _home_paths(".local", "share", "opencode", "auth.json"),
            _home_paths(".local", "share", "opencode", "config.json"),
            _home_paths(".local", "share", "opencode", "opencode.json"),
            _home_paths(".local", "share", "opencode", ".env"),
            _home_paths(".local", "state", "opencode", "auth.json"),
            _home_paths(".config", "opencode", "auth.json"),
            _home_paths(".config", "opencode", "config.json"),
            _home_paths(".config", "opencode", "opencode.json"),
            _home_paths(".config", "opencode", "config.toml"),
            _home_paths(".config", "opencode", ".env"),
            _home_paths(".opencode", "auth.json"),
            _home_paths(".opencode", "config.json"),
            _home_paths(".opencode", "opencode.json"),
            _home_paths(".opencode", ".env"),
        ])
        appdata = os.environ.get("APPDATA")
        if appdata:
            paths.append(Path(appdata) / "opencode" / "auth.json")
    seen: set[Path] = set()
    unique: list[Path] = []
    for path in paths:
        if path in seen or not path.is_file():
            continue
        seen.add(path)
        unique.append(path)
    return unique


def _file_candidates(portal_id: str, env_names: set[str]) -> list[tuple[str, str]]:
    found: list[tuple[str, str]] = []
    for path in _candidate_files(portal_id):
        if path.suffix == ".env" or path.name.startswith(".env"):
            found.extend(_env_file_candidates(path, env_names))
        elif path.suffix == ".toml":
            found.extend(_toml_candidates(path))
        else:
            found.extend(_json_candidates(path))
    return found


def discover_portal_credentials(
    spec: PortalSpec,
    *,
    validate: bool = True,
    fetch_models: Optional[Any] = None,
) -> Optional[DiscoveredCredential]:
    """Return the first valid local credential for *spec*, or ``None``.

    Environment variables win over files.  When *validate* is true each candidate
    is tested against the portal's ``/models`` endpoint and only a candidate that
    returns at least one model is accepted.
    """
    if spec.auth_kind != "api_key":
        return None

    env_names = set(spec.all_env_vars)
    candidates: list[tuple[str, str]] = []
    for name in spec.all_env_vars:
        value = (os.environ.get(name) or "").strip()
        if value:
            candidates.append((value, f"env:{name}"))
            continue
        value = _dotenv_value(name)
        if value:
            candidates.append((value, f"exelyn-env:{name}"))
    candidates.extend(_file_candidates(spec.id, env_names))

    seen: set[str] = set()
    for token, source in candidates:
        if token in seen:
            continue
        seen.add(token)
        models: tuple[str, ...] = ()
        if validate:
            try:
                loader = fetch_models
                if loader is None:
                    from exelyn_cli.portal_connect import fetch_models as loader  # type: ignore[assignment]
                models = tuple(loader(spec, token) or ())
            except Exception:
                continue
            if not models:
                continue
        return DiscoveredCredential(spec.id, token, source, models)
    return None
