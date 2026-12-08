"""The web chat auto-swarm path must stream a room start and finish."""

from __future__ import annotations

import queue
import threading
import time

from exelyn_cli.swarm_router import classify_task
from exelyn_cli.webgui import server


def test_web_chat_auto_swarm_streams_start_and_done(tmp_path, monkeypatch):
    monkeypatch.setattr(server, "_save_session", lambda session: None)

    def fake_start(body):
        with server._SWARM_LOCK:
            server._SWARM_STATE.update(
                running=True,
                run_id="",
                task=body.get("task"),
                summary="",
                report_path="",
                error="",
            )

        def worker():
            time.sleep(0.02)
            with server._SWARM_LOCK:
                server._SWARM_STATE.update(
                    running=False,
                    run_id="run-1",
                    summary="Swarm completed with 5/5 cats successful.",
                    report_path="/tmp/SWARM_REPORT.md",
                    simulated=True,
                )

        threading.Thread(target=worker).start()
        return server._swarm_state_payload()

    monkeypatch.setattr(server, "_swarm_start", fake_start)
    q = queue.Queue()
    session = {"id": "s1", "title": "New session", "messages": []}
    task = "build a full REST API with frontend, backend, tests, and docs"

    server._run_auto_swarm(session, task, q, classify_task(task))

    events = []
    while not q.empty():
        events.append(q.get())
        if events[-1].get("type") == "done":
            break
    assert [event["type"] for event in events] == ["swarm.started", "status", "done"]
    assert events[0]["roles"]
    assert "Swarm completed" in events[-1]["text"]
    assert session["messages"][0]["role"] == "user"
    assert session["messages"][-1]["role"] == "assistant"
