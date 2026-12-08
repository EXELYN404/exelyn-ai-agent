"""TrueColor pixel-art cats for the EXELYN swarm.

Each swarm role owns a different breed: a tuxedo lead, a Siamese architect,
a calico frontend, a Russian Blue backend, a ginger tabby researcher, and a
black void QA cat. The art is drawn into a 20x20 hex matrix and rendered in
the terminal with ``▀`` half-blocks: the upper pixel becomes the foreground
colour and the lower pixel the background colour. That gives a dense 24-bit
image without an external image file.

The same matrices are exposed by :func:`sprite_catalog` so the local web GUI
can render the exact same pixel art as crisp SVG rectangles.
"""

from __future__ import annotations

from dataclasses import dataclass
from functools import lru_cache
from typing import Any, Iterable

WIDTH = 20
HEIGHT = 20
CANVAS = "#0A0A0B"
GREEN = "#10B981"
RED = "#F87171"

STATUS_LABELS: dict[str, str] = {
    "idle": "IDLE",
    "waiting": "WAITING",
    "thinking": "THINKING",
    "coding": "CODING",
    "running_tool": "RUNNING TOOL",
    "done": "COMPLETED",
    "error": "ERROR",
}

STATUS_COLORS: dict[str, str] = {
    "idle": "#6B7280",
    "waiting": "#A1A1AA",
    "thinking": "#38BDF8",
    "coding": "#8B5CF6",
    "running_tool": "#06B6D4",
    "done": GREEN,
    "error": RED,
}

ROLE_ACCESSORIES: dict[str, str] = {
    "lead": "♛",
    "architect": "⌁",
    "frontend": "◈",
    "backend": "⚙",
    "researcher": "⌕",
    "qa": "⚗",
}

WORKING_STATUSES = {"thinking", "coding", "running_tool"}


@dataclass(frozen=True)
class CatBreed:
    role_id: str
    display: str
    breed: str
    role: str
    personality: str
    base: str
    shade: str
    light: str
    eye: str
    pupil: str
    nose: str
    accent: str
    secondary: str
    head: tuple[int, int, int, int]
    body: tuple[int, int, int, int]
    ear: str
    tail: str
    pattern: str
    accessory: str


BREEDS: tuple[CatBreed, ...] = (
    CatBreed(
        "lead", "Exelyn Tuxedo Cat", "Tuxedo", "Lead / Orchestrator",
        "Decisive, orderly, keeps every cat on the mission.",
        "#18181B", "#09090B", "#F8FAFC", "#FACC15", "#111827", "#F472B6", "#FACC15", "#E5E7EB",
        (10, 8, 7, 5), (10, 15, 6, 4), "tall", "curl", "tuxedo", "crown_bow",
    ),
    CatBreed(
        "architect", "Siamese Blueprint Cat", "Siamese", "Architect",
        "Precise, clever, draws the system before the first line of code.",
        "#FDE68A", "#78350F", "#FEF3C7", "#06B6D4", "#083344", "#92400E", "#0E7490", "#78350F",
        (10, 8, 6, 5), (10, 15, 5, 4), "large", "thin", "points", "glasses",
    ),
    CatBreed(
        "frontend", "Calico Artist Cat", "Calico", "Frontend",
        "Creative, expressive, paints the interface with colour.",
        "#F8FAFC", "#18181B", "#FB923C", "#A855F7", "#2E1065", "#FB7185", "#FB923C", "#18181B",
        (10, 8, 7, 5), (10, 15, 6, 4), "fold", "fluffy", "calico", "beret",
    ),
    CatBreed(
        "backend", "Russian Blue Engineer Cat", "Russian Blue", "Backend",
        "Calm, sturdy, builds the server, database, and API.",
        "#64748B", "#475569", "#94A3B8", "#10B981", "#022C22", "#94A3B8", "#22D3EE", "#334155",
        (10, 8, 7, 5), (10, 15, 6, 4), "short", "straight", "solid", "visor",
    ),
    CatBreed(
        "researcher", "Ginger Tabby Explorer Cat", "Ginger Tabby", "Researcher",
        "Curious, nimble, hunts documentation and signals in the noise.",
        "#F97316", "#EA580C", "#FDBA74", "#38BDF8", "#082F49", "#9A3412", "#FACC15", "#EA580C",
        (10, 8, 7, 5), (10, 15, 6, 4), "tuft", "hook", "tabby", "magnifier",
    ),
    CatBreed(
        "qa", "Black Void Security Cat", "Void", "QA / Tester",
        "Meticulous, watchful, hunts bugs before they reach the user.",
        "#09090B", "#1E1B4B", "#312E81", "#F59E0B", "#111827", "#A78BFA", "#F59E0B", "#8B5CF6",
        (10, 8, 6, 5), (10, 15, 6, 4), "sharp", "hook", "void", "shield",
    ),
)

BREED_BY_ROLE = {breed.role_id: breed for breed in BREEDS}
FRAME_NAMES: tuple[str, ...] = ("idle_a", "idle_b", "working_a", "working_b", "done")


class _Canvas:
    def __init__(self) -> None:
        self.grid: list[list[str | None]] = [[None] * WIDTH for _ in range(HEIGHT)]

    def set(self, x: int, y: int, color: str | None) -> None:
        if 0 <= x < WIDTH and 0 <= y < HEIGHT and color:
            self.grid[y][x] = color

    def rect(self, x0: int, y0: int, x1: int, y1: int, color: str) -> None:
        for y in range(min(y0, y1), max(y0, y1) + 1):
            for x in range(min(x0, x1), max(x0, x1) + 1):
                self.set(x, y, color)

    def ellipse(self, cx: float, cy: float, rx: float, ry: float, color: str) -> None:
        if rx <= 0 or ry <= 0:
            return
        for y in range(int(cy - ry), int(cy + ry) + 1):
            for x in range(int(cx - rx), int(cx + rx) + 1):
                if ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1.0:
                    self.set(x, y, color)

    def polygon(self, points: Iterable[tuple[float, float]], color: str) -> None:
        pts = list(points)
        if len(pts) < 3:
            return
        min_y = max(0, int(min(y for _, y in pts)))
        max_y = min(HEIGHT - 1, int(max(y for _, y in pts)))
        for y in range(min_y, max_y + 1):
            nodes: list[float] = []
            j = len(pts) - 1
            for i in range(len(pts)):
                xi, yi = pts[i]
                xj, yj = pts[j]
                if (yi < y <= yj) or (yj < y <= yi):
                    nodes.append(xi + (y - yi) * (xj - xi) / (yj - yi))
                j = i
            nodes.sort()
            for left, right in zip(nodes[0::2], nodes[1::2]):
                for x in range(max(0, int(round(left))), min(WIDTH - 1, int(round(right))) + 1):
                    self.set(x, y, color)

    def line(self, x0: int, y0: int, x1: int, y1: int, color: str) -> None:
        dx = abs(x1 - x0)
        sx = 1 if x0 < x1 else -1
        dy = -abs(y1 - y0)
        sy = 1 if y0 < y1 else -1
        err = dx + dy
        while True:
            self.set(x0, y0, color)
            if x0 == x1 and y0 == y1:
                break
            e2 = 2 * err
            if e2 >= dy:
                err += dy
                x0 += sx
            if e2 <= dx:
                err += dx
                y0 += sy

    def polyline(self, points: Iterable[tuple[int, int]], color: str, *, width: int = 1) -> None:
        pts = list(points)
        for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
            for offset in range(max(1, width)):
                self.line(x0 + offset, y0, x1 + offset, y1, color)


def _draw_tail(c: _Canvas, b: CatBreed, pose: str) -> None:
    sway = 1 if pose == "idle_b" else 0
    if b.tail == "curl":
        c.polyline(((15, 15), (18, 14 + sway), (19, 12), (18, 9 + sway), (16, 8)), b.base, width=2)
        c.set(18, 10, b.shade)
    elif b.tail == "thin":
        c.polyline(((15, 15), (18, 14 + sway), (19, 11), (17, 9)), b.shade, width=1)
    elif b.tail == "fluffy":
        c.ellipse(17, 14, 2.4, 3.6, b.base)
        c.ellipse(18, 15, 1.4, 2.2, b.accent)
        c.set(17, 10 + sway, b.secondary)
    elif b.tail == "straight":
        c.polyline(((15, 15), (18, 15 + sway), (19, 14)), b.shade, width=2)
    else:
        c.polyline(((15, 15), (18, 15 + sway), (19, 12), (17, 10)), b.base, width=2)
        c.set(18, 12, b.shade)


def _draw_body(c: _Canvas, b: CatBreed) -> None:
    cx, cy, rx, ry = b.body
    if b.pattern == "void":
        c.ellipse(cx, cy, rx + 1, ry + 1, b.shade)
    c.ellipse(cx, cy, rx, ry, b.base)
    if b.pattern == "tuxedo":
        c.ellipse(cx, cy + 1, 3.1, 2.6, b.light)
        c.ellipse(cx, cy + 3, 1.4, 1.0, b.light)
    elif b.pattern == "points":
        c.ellipse(cx, cy + 2, 2.4, 1.5, b.shade)
    elif b.pattern == "calico":
        c.ellipse(7, 14, 2.7, 2.2, b.accent)
        c.ellipse(13, 14, 2.2, 2.0, b.secondary)
    elif b.pattern == "solid":
        c.ellipse(cx, cy + 2, 2.2, 1.6, b.shade)
    elif b.pattern == "tabby":
        for y in (13, 15, 17):
            c.line(cx - 4, y, cx + 4, y + (1 if y == 15 else 0), b.shade)
    elif b.pattern == "void":
        c.ellipse(cx, cy + 2, 2.3, 1.5, b.light)


def _draw_ears(c: _Canvas, b: CatBreed, pose: str) -> None:
    boost = 1 if pose == "done" else 0
    droop = 1 if pose == "error" else 0
    ear_color = b.shade if b.pattern == "points" else b.base
    if b.ear == "tall":
        c.polygon(((2, 7), (4, 0 - boost), (8, 6)), ear_color)
        c.polygon(((12, 6), (16, 0 - boost), (18, 7)), ear_color)
    elif b.ear == "large":
        c.polygon(((0, 8), (3, 0 - boost), (9, 6)), ear_color)
        c.polygon(((11, 6), (17, 0 - boost), (20, 8)), ear_color)
    elif b.ear == "fold":
        c.polygon(((2, 7), (4, 0 - boost), (8, 6)), ear_color)
        c.polygon(((12, 6), (18, 4 + droop), (16, 9)), b.secondary)
    elif b.ear == "short":
        c.polygon(((3, 7), (5, 3 - boost), (8, 6)), ear_color)
        c.polygon(((12, 6), (15, 3 - boost), (17, 7)), ear_color)
    elif b.ear == "tuft":
        c.polygon(((1, 8), (4, 0 - boost), (9, 6)), ear_color)
        c.polygon(((11, 6), (16, 0 - boost), (19, 8)), ear_color)
        c.set(4, 0 - boost, b.light)
        c.set(16, 0 - boost, b.light)
    else:
        c.polygon(((2, 7), (5, 0 - boost), (8, 6)), ear_color)
        c.polygon(((12, 6), (15, 0 - boost), (18, 7)), ear_color)
    if b.pattern == "points":
        inner = b.shade
    elif b.pattern == "calico":
        inner = b.accent
    else:
        inner = b.secondary
    c.polygon(((4, 6), (5, 2), (7, 6)), inner)
    c.polygon(((13, 6), (15, 2), (16, 6)), inner)


def _draw_head(c: _Canvas, b: CatBreed) -> None:
    cx, cy, rx, ry = b.head
    if b.pattern == "void":
        c.ellipse(cx, cy, rx + 1, ry + 1, b.shade)
    c.ellipse(cx, cy, rx, ry, b.base)


def _draw_pattern(c: _Canvas, b: CatBreed) -> None:
    cx, cy, _, _ = b.head
    if b.pattern == "tuxedo":
        c.ellipse(cx, cy + 3, 2.0, 1.2, b.light)
    elif b.pattern == "points":
        c.ellipse(cx, cy + 3, 2.8, 1.7, b.shade)
        c.rect(4, 17, 6, 19, b.shade)
        c.rect(14, 17, 16, 19, b.shade)
    elif b.pattern == "calico":
        c.ellipse(6, 7, 2.3, 2.1, b.accent)
        c.ellipse(14, 8, 2.0, 2.1, b.secondary)
        c.rect(4, 17, 6, 19, b.secondary)
        c.rect(14, 17, 16, 19, b.accent)
    elif b.pattern == "tabby":
        c.line(cx - 3, cy - 3, cx - 2, cy - 1, b.shade)
        c.line(cx, cy - 4, cx, cy - 1, b.shade)
        c.line(cx + 3, cy - 3, cx + 2, cy - 1, b.shade)
        c.line(4, 6, 6, 5, b.shade)
        c.line(14, 5, 16, 6, b.shade)
    elif b.pattern == "void":
        c.line(cx - 4, cy - 3, cx - 3, cy - 2, b.secondary)
        c.line(cx + 4, cy - 3, cx + 3, cy - 2, b.secondary)


def _eye(c: _Canvas, b: CatBreed, x: int, y: int, pose: str) -> None:
    if pose == "done":
        c.line(x - 2, y + 1, x - 1, y, b.eye)
        c.line(x - 1, y, x, y, b.eye)
        c.line(x, y, x + 1, y, b.eye)
        c.line(x + 1, y, x + 2, y + 1, b.eye)
    elif pose == "error":
        c.line(x - 1, y - 1, x + 1, y + 1, RED)
        c.line(x + 1, y - 1, x - 1, y + 1, RED)
    elif pose == "waiting":
        c.rect(x - 1, y, x + 1, y + 1, b.eye)
        c.set(x, y + 1, b.pupil)
    elif pose == "working_b":
        c.line(x - 2, y, x + 2, y, b.pupil)
        c.set(x - 1, y + 1, b.shade)
    elif pose == "working_a":
        c.rect(x - 1, y - 1, x + 1, y + 1, b.eye)
        c.rect(x, y - 1, x, y + 1, b.pupil)
    else:
        c.ellipse(x, y, 1.6, 1.5, b.eye)
        c.set(x, y, b.pupil)
        c.set(x - 1, y - 1, b.light)


def _draw_face(c: _Canvas, b: CatBreed, pose: str) -> None:
    cx, cy, _, _ = b.head
    ey = cy - 1
    _eye(c, b, cx - 3, ey, pose)
    _eye(c, b, cx + 3, ey, pose)
    if pose in {"working_a", "working_b"}:
        c.line(cx - 5, ey - 2, cx - 2, ey - 1, b.shade)
        c.line(cx + 2, ey - 1, cx + 5, ey - 2, b.shade)
    muzzle = b.shade if b.pattern == "points" else b.light
    c.ellipse(cx, cy + 3, 2.1, 1.3, muzzle)
    c.polygon(((cx - 1, cy + 2), (cx + 1, cy + 2), (cx, cy + 3)), b.nose)
    c.line(cx, cy + 3, cx, cy + 4, b.shade)
    c.line(cx, cy + 4, cx - 1, cy + 4, b.shade)
    c.line(cx, cy + 4, cx + 1, cy + 4, b.shade)
    for offset in (2, 3):
        c.line(cx - 4, cy + offset, 1, cy + offset - 1, b.shade)
        c.line(cx + 4, cy + offset, 18, cy + offset - 1, b.shade)


def _draw_paws(c: _Canvas, b: CatBreed, pose: str) -> None:
    cx, cy, _, _ = b.body
    paw_color = b.shade if b.pattern == "points" else b.base
    if pose in {"working_a", "working_b"}:
        c.rect(3, 17, 16, 19, "#111827")
        for x in range(4, 16, 2):
            c.set(x, 18, b.accent)
        c.rect(5, 15, 8, 17, paw_color)
        c.rect(11, 15, 14, 17, paw_color)
        if pose == "working_b":
            c.rect(6, 14, 9, 16, paw_color)
            c.rect(10, 16, 13, 18, paw_color)
        else:
            c.rect(5, 14, 8, 16, paw_color)
            c.rect(11, 16, 14, 18, paw_color)
        c.set(6, 17, b.light)
        c.set(12, 17, b.light)
    elif pose == "done":
        c.rect(3, 15, 6, 17, paw_color)
        c.rect(14, 15, 17, 17, paw_color)
        c.set(4, 16, b.light)
        c.set(15, 16, b.light)
    else:
        c.rect(cx - 3, 18, cx - 1, 19, paw_color)
        c.rect(cx + 1, 18, cx + 3, 19, paw_color)
        c.set(cx - 2, 19, b.light)
        c.set(cx + 2, 19, b.light)


def _rect_outline(c: _Canvas, x0: int, y0: int, x1: int, y1: int, color: str) -> None:
    c.line(x0, y0, x1, y0, color)
    c.line(x1, y0, x1, y1, color)
    c.line(x1, y1, x0, y1, color)
    c.line(x0, y1, x0, y0, color)


def _draw_accessory(c: _Canvas, b: CatBreed, pose: str) -> None:
    cx, cy, _, _ = b.head
    if b.accessory == "crown_bow":
        c.polygon(((6, 3), (7, 0), (9, 2), (10, 0), (11, 2), (13, 0), (14, 3)), b.accent)
        c.rect(cx - 2, 12, cx - 1, 13, b.accent)
        c.rect(cx + 1, 12, cx + 2, 13, b.accent)
        c.set(cx, 13, b.accent)
    elif b.accessory == "glasses":
        _rect_outline(c, cx - 6, cy - 2, cx - 1, cy + 1, b.accent)
        _rect_outline(c, cx + 1, cy - 2, cx + 6, cy + 1, b.accent)
        c.line(cx - 1, cy - 1, cx + 1, cy - 1, b.accent)
        c.set(cx - 6, cy - 2, b.light)
        c.set(cx + 6, cy - 2, b.light)
    elif b.accessory == "beret":
        c.polygon(((5, 4), (8, 0), (14, 1), (15, 4), (8, 5)), b.accent)
        c.rect(cx - 4, 12, cx + 4, 13, b.secondary)
        c.set(cx, 12, b.light)
    elif b.accessory == "visor":
        c.rect(3, cy - 3, 17, cy - 2, b.accent)
        c.rect(4, cy - 3, 16, cy - 3, b.secondary)
        c.rect(1, cy - 1, 2, cy + 2, b.secondary)
        c.rect(17, cy - 1, 18, cy + 2, b.secondary)
        c.set(17, cy - 3, b.light)
    elif b.accessory == "magnifier":
        c.ellipse(17, 5, 3.0, 3.0, b.accent)
        c.ellipse(17, 5, 2.0, 2.0, b.light)
        c.line(19, 7, 19, 10, b.accent)
        c.set(17, 3, b.light)
    elif b.accessory == "shield":
        c.polygon(((16, 9), (19, 10), (18, 15), (16, 17), (14, 15), (13, 10)), b.accent)
        c.line(15, 13, 16, 14, b.light)
        c.line(16, 14, 18, 11, b.light)
    if pose == "done":
        c.set(17, 3, GREEN)
        c.set(18, 3, GREEN)
        c.set(19, 3, GREEN)


def _draw_effects(c: _Canvas, b: CatBreed, pose: str) -> None:
    if pose in {"working_a", "working_b"}:
        c.line(17, 2, 19, 2, b.accent)
        c.line(18, 1, 18, 3, b.accent)
        c.set(16, 4, b.secondary)
        c.set(19, 5, b.secondary)
        c.set(16, 7, b.accent)
        c.set(17, 7, b.accent)
        c.set(18, 7, b.accent)
    elif pose == "done":
        c.line(17, 4, 18, 5, GREEN)
        c.line(18, 5, 19, 3, GREEN)
        for x, y, color in ((1, 2, b.accent), (3, 0, b.secondary), (18, 0, b.accent), (19, 7, b.secondary), (2, 9, GREEN)):
            c.set(x, y, color)
    elif pose == "error":
        c.line(17, 3, 19, 5, RED)
        c.line(19, 3, 17, 5, RED)
    elif pose == "waiting":
        c.set(17, 3, b.accent)
        c.set(18, 4, b.accent)
        c.set(19, 3, b.accent)


def _draw(role_id: str, pose: str) -> tuple[tuple[str | None, ...], ...]:
    b = BREED_BY_ROLE.get(str(role_id or "").lower(), BREED_BY_ROLE["lead"])
    c = _Canvas()
    _draw_tail(c, b, pose)
    _draw_body(c, b)
    _draw_ears(c, b, pose)
    _draw_head(c, b)
    _draw_pattern(c, b)
    _draw_face(c, b, pose)
    _draw_paws(c, b, pose)
    _draw_accessory(c, b, pose)
    _draw_effects(c, b, pose)
    return tuple(tuple(row) for row in c.grid)


@lru_cache(maxsize=512)
def sprite_matrix(role_id: str, pose: str = "idle_a") -> tuple[tuple[str | None, ...], ...]:
    """Return a 20x20 hex-colour matrix for one breed and pose."""
    return _draw(role_id, pose)


def pose_for_status(status: str, frame: int = 0) -> str:
    status = str(status or "").strip().lower()
    if status in WORKING_STATUSES:
        return "working_a" if frame % 2 == 0 else "working_b"
    if status == "done":
        return "done"
    if status == "error":
        return "error"
    if status == "waiting":
        return "waiting"
    return "idle_a" if frame % 2 == 0 else "idle_b"


def frames_for(role_id: str) -> tuple[str, ...]:
    """At least idle, working, and done poses; two idle/working animation frames."""
    _ = BREED_BY_ROLE.get(str(role_id or "").lower(), BREED_BY_ROLE["lead"])
    return FRAME_NAMES


def sprite_for(status: str, role_id: str = "lead", frame: int = 0) -> tuple[str, ...]:
    """Plain half-block rows, useful for fallback output and tests."""
    matrix = sprite_matrix(role_id, pose_for_status(status, frame))
    return tuple(
        "".join("▀" if matrix[y][x] or matrix[y + 1][x] else " " for x in range(WIDTH))
        for y in range(0, HEIGHT, 2)
    )


def sprite_text(status: str, role_id: str = "lead", frame: int = 0) -> str:
    return "\n".join(sprite_for(status, role_id, frame))


def render_sprite(role_id: str, status: str, frame: int = 0, *, canvas: str = CANVAS):
    """Render a TrueColor half-block sprite as a Rich ``Text``."""
    from rich.style import Style
    from rich.text import Text

    matrix = sprite_matrix(role_id, pose_for_status(status, frame))
    text = Text()
    for y in range(0, HEIGHT, 2):
        for x in range(WIDTH):
            top = matrix[y][x] or canvas
            bottom = matrix[y + 1][x] or canvas
            text.append("▀", style=Style(color=top, bgcolor=bottom))
        if y < HEIGHT - 2:
            text.append("\n")
    return text


def status_label(status: str) -> str:
    return STATUS_LABELS.get(str(status or "").strip().lower(), "IDLE")


def status_color(status: str) -> str:
    return STATUS_COLORS.get(str(status or "").strip().lower(), "#6B7280")


def accessory_for(role_id: str) -> str:
    return ROLE_ACCESSORIES.get(str(role_id or "").strip().lower(), "·")


def breed_for(role_id: str) -> CatBreed:
    return BREED_BY_ROLE.get(str(role_id or "").strip().lower(), BREED_BY_ROLE["lead"])


def breed_name(role_id: str) -> str:
    return breed_for(role_id).display


def breed_short(role_id: str) -> str:
    breed = breed_for(role_id)
    return f"{breed.breed} {breed.role.split(' / ')[0]}"


def breed_role(role_id: str) -> str:
    return breed_for(role_id).role


def breed_personality(role_id: str) -> str:
    return breed_for(role_id).personality


def sprite_catalog() -> list[dict[str, Any]]:
    """JSON-ready matrices for the web GUI, including all animation frames."""
    roles = []
    for breed in BREEDS:
        roles.append({
            "id": breed.role_id,
            "display": breed.display,
            "breed": breed.breed,
            "role": breed.role,
            "personality": breed.personality,
            "palette": {
                "base": breed.base,
                "shade": breed.shade,
                "light": breed.light,
                "eye": breed.eye,
                "pupil": breed.pupil,
                "nose": breed.nose,
                "accent": breed.accent,
                "secondary": breed.secondary,
            },
            "frames": {pose: [list(row) for row in sprite_matrix(breed.role_id, pose)] for pose in FRAME_NAMES},
        })
    return roles
