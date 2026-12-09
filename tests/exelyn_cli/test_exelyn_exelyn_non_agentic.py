"""Tests for the EXELYN-EXELYN-3/4 non-agentic warning detector.

Prior to this check, the warning fired on any model whose name contained
``"exelyn"`` anywhere (case-insensitive). That false-positived on unrelated
local Modelfiles such as ``exelyn-brain:qwen3-14b-ctx16k`` — a tool-capable
Qwen3 wrapper that happens to live under the "exelyn" tag namespace.

``is_exelyn_exelyn_non_agentic`` should only match the actual EXELYN404
EXELYN-3 / EXELYN-4 chat family.
"""

from __future__ import annotations

import pytest

from exelyn_cli.model_switch import (
    _EXELYN_MODEL_WARNING,
    _check_exelyn_model_warning,
    is_exelyn_exelyn_non_agentic,
)


@pytest.mark.parametrize(
    "model_name",
    [
        "EXELYN404/EXELYN-3-Llama-3.1-70B",
        "EXELYN404/EXELYN-3-Llama-3.1-405B",
        "exelyn-3",
        "EXELYN-3",
        "exelyn-4",
        "exelyn-4-405b",
        "exelyn_4_70b",
        "openrouter/exelyn3:70b",
        "openrouter/exelyn404/exelyn-4-405b",
        "EXELYN404/EXELYN3",
        "exelyn-3.1",
    ],
)
def test_matches_real_exelyn_exelyn_chat_models(model_name: str) -> None:
    assert is_exelyn_exelyn_non_agentic(model_name), (
        f"expected {model_name!r} to be flagged as EXELYN EXELYN 3/4"
    )
    assert _check_exelyn_model_warning(model_name) == _EXELYN_MODEL_WARNING


