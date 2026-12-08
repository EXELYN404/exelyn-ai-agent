"""``exelyn web``: serve the EXELYN AGENT local web GUI."""

from __future__ import annotations

from typing import Callable


def build_web_parser(subparsers, *, cmd_web: Callable) -> None:
    parser = subparsers.add_parser(
        "web",
        help="Start the EXELYN AGENT web GUI (default http://127.0.0.1:9119)",
        description=(
            "Serve the local EXELYN AGENT web GUI: streaming chat with tool-call cards, "
            "model and API-key settings, skills management, automation jobs and a "
            "file/terminal/log inspector."
        ),
    )
    parser.add_argument(
        "--host", default="127.0.0.1",
        help="Bind address (default 127.0.0.1; use 0.0.0.0 to expose on the LAN)")
    parser.add_argument("--port", type=int, default=9119, help="Port (default 9119)")
    parser.add_argument("--no-open", action="store_true", help="Do not open a browser")
    parser.add_argument(
        "--token", default=None,
        help="Access token for non-loopback binds (generated and printed when omitted)")
    parser.set_defaults(func=cmd_web)
