"""Thread-safe event bus for multi-agent swarm runs.

The orchestrator publishes plain JSON-ready dictionaries; the CLI TUI and the
web GUI's SSE endpoint subscribe without sharing process state.  Events are
kept in a bounded history so a browser that connects late still receives the
current board.
"""

from __future__ import annotations

import queue
import threading
import time
from collections import deque
from typing import Any, Iterable

_MAX_HISTORY = 2000
_SUBSCRIBER_QUEUE_SIZE = 1000


class SwarmEventBus:
    """Fan-out bus with replay for late subscribers.

    ``publish`` is safe to call from worker threads.  A slow subscriber never
    blocks the orchestrator: its queue drops the oldest event when full.
    """

    def __init__(self, *, max_history: int = _MAX_HISTORY) -> None:
        self._history: deque[dict[str, Any]] = deque(maxlen=max_history)
        self._subscribers: set[queue.Queue[dict[str, Any]]] = set()
        self._lock = threading.RLock()

    def publish(self, event: dict[str, Any]) -> dict[str, Any]:
        payload = dict(event)
        payload.setdefault("ts", time.time())
        with self._lock:
            self._history.append(payload)
            subscribers = list(self._subscribers)
        for subscriber in subscribers:
            try:
                subscriber.put_nowait(payload)
            except queue.Full:
                try:
                    subscriber.get_nowait()
                except queue.Empty:
                    pass
                try:
                    subscriber.put_nowait(payload)
                except queue.Full:
                    pass
        return payload

    def subscribe(self, *, replay: bool = True) -> tuple[queue.Queue[dict[str, Any]], list[dict[str, Any]]]:
        """Return ``(queue, history)``; register before copying history to avoid a gap."""
        subscriber: queue.Queue[dict[str, Any]] = queue.Queue(maxsize=_SUBSCRIBER_QUEUE_SIZE)
        with self._lock:
            self._subscribers.add(subscriber)
            history = list(self._history) if replay else []
        return subscriber, history

    def unsubscribe(self, subscriber: queue.Queue[dict[str, Any]]) -> None:
        with self._lock:
            self._subscribers.discard(subscriber)

    def history(self, limit: int | None = None) -> list[dict[str, Any]]:
        with self._lock:
            events = list(self._history)
        return events[-limit:] if limit else events

    def clear(self) -> None:
        with self._lock:
            self._history.clear()

    def subscriber_count(self) -> int:
        with self._lock:
            return len(self._subscribers)


_BUS = SwarmEventBus()


def get_swarm_bus() -> SwarmEventBus:
    """Process-wide bus shared by the CLI and the local web GUI."""
    return _BUS


def iter_until_done(bus: SwarmEventBus, *, timeout: float = 1.0) -> Iterable[dict[str, Any]]:
    """Yield events until a terminal ``run.done`` / ``run.error`` event."""
    subscriber, history = bus.subscribe(replay=True)
    try:
        yield from history
        while True:
            try:
                event = subscriber.get(timeout=timeout)
            except queue.Empty:
                continue
            yield event
            if event.get("type") in {"run.done", "run.error"}:
                return
    finally:
        bus.unsubscribe(subscriber)
