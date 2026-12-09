"""Keyless Pollinations must fit its 16k-character Classic API cap."""

from __future__ import annotations

from agent.transports import chat_completions
from providers import get_provider_profile


def test_keyless_pollinations_drops_tools_and_compacts_the_system_prompt(monkeypatch):
    monkeypatch.setattr(chat_completions, "_pollinations_keyless", lambda _profile: True)
    profile = get_provider_profile("pollinations")
    assert profile is not None

    messages = [
        {"role": "system", "content": "x" * 50_000},
        {"role": "user", "content": "Reply with only OK"},
    ]
    tools = [{"type": "function", "function": {"name": "terminal", "parameters": {}}}]

    kwargs = chat_completions.ChatCompletionsTransport().build_kwargs(
        provider_profile=profile, model="openai-fast", messages=messages, tools=tools)

    assert "tools" not in kwargs
    assert kwargs["messages"][0]["content"] == chat_completions._POLLINATIONS_COMPACT_SYSTEM
    assert kwargs["messages"][-1] == {"role": "user", "content": "Reply with only OK"}
    body_chars = sum(len(str(message.get("content", ""))) for message in kwargs["messages"])
    assert body_chars < chat_completions._POLLINATIONS_CHAR_BUDGET
