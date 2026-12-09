use ratatui::style::Color;

const CAT_BG: Color = Color::Rgb(17, 17, 19);
const OUTLINE: Color = Color::Rgb(7, 9, 14);

const SPRITE: [&str; 18] = [
    "....................",
    "....DD........DD....",
    "...DFFD......DFFD...",
    "...DFFFDDDDDDFFFD...",
    "..DDFFFFFFFFFFFFDD..",
    "..DFFFFFFFFFFFFFSD..",
    "..DFFFFFFFFFFFFFSD..",
    "..DFFFFFFFFFFFFFSD..",
    "..DFFFFFFFFFFFFFSD..",
    "..DDFFFFCCCCFFFFDD..",
    "...DFFFFCCCCFFFD....",
    "...DFFFFFFFFFFFSD...",
    "...DFFFFFFFFFFFSD...",
    "...DFFFFFFFFFFFSD...",
    "...DFFFDFFFDFFFDD...",
    "....DDD.DDD.DDD.....",
    "....................",
    "....................",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatState {
    Idle,
    Thinking,
    Working,
    Done,
    Error,
}

#[derive(Clone, Copy)]
pub struct CatPalette {
    outline: Color,
    fur: Color,
    shade: Color,
    light: Color,
    chest: Color,
    eye: Color,
    pupil: Color,
    nose: Color,
    accent: Color,
}

pub fn palette(role: &str) -> CatPalette {
    let (fur, shade, light, chest, eye, pupil, nose, accent) = match role {
        "architect" => (
            Color::Rgb(196, 181, 253),
            Color::Rgb(139, 92, 246),
            Color::Rgb(237, 233, 254),
            Color::Rgb(245, 243, 255),
            Color::Rgb(167, 139, 250),
            Color::Rgb(30, 27, 46),
            Color::Rgb(240, 171, 252),
            Color::Rgb(167, 139, 250),
        ),
        "frontend" => (
            Color::Rgb(249, 168, 212),
            Color::Rgb(236, 72, 153),
            Color::Rgb(252, 231, 243),
            Color::Rgb(255, 241, 242),
            Color::Rgb(251, 113, 133),
            Color::Rgb(42, 16, 32),
            Color::Rgb(253, 164, 175),
            Color::Rgb(244, 114, 182),
        ),
        "backend" => (
            Color::Rgb(110, 231, 183),
            Color::Rgb(16, 185, 129),
            Color::Rgb(209, 250, 229),
            Color::Rgb(236, 253, 245),
            Color::Rgb(52, 211, 153),
            Color::Rgb(5, 46, 38),
            Color::Rgb(94, 234, 212),
            Color::Rgb(16, 185, 129),
        ),
        "researcher" => (
            Color::Rgb(125, 211, 252),
            Color::Rgb(14, 165, 233),
            Color::Rgb(224, 242, 254),
            Color::Rgb(240, 249, 255),
            Color::Rgb(56, 189, 248),
            Color::Rgb(8, 47, 73),
            Color::Rgb(125, 211, 252),
            Color::Rgb(56, 189, 248),
        ),
        "qa" => (
            Color::Rgb(252, 211, 77),
            Color::Rgb(245, 158, 11),
            Color::Rgb(254, 243, 199),
            Color::Rgb(255, 251, 235),
            Color::Rgb(251, 191, 36),
            Color::Rgb(43, 27, 4),
            Color::Rgb(251, 191, 36),
            Color::Rgb(245, 158, 11),
        ),
        _ => (
            Color::Rgb(58, 66, 84),
            Color::Rgb(35, 42, 58),
            Color::Rgb(89, 100, 125),
            Color::Rgb(28, 37, 52),
            Color::Rgb(34, 211, 238),
            Color::Rgb(2, 19, 24),
            Color::Rgb(167, 139, 250),
            Color::Rgb(167, 139, 250),
        ),
    };
    CatPalette {
        outline: OUTLINE,
        fur,
        shade,
        light,
        chest,
        eye,
        pupil,
        nose,
        accent,
    }
}

pub fn label(role: &str) -> &'static str {
    match role {
        "architect" => "architect",
        "frontend" => "frontend",
        "backend" => "backend",
        "researcher" => "researcher",
        "qa" => "qa",
        _ => "lead",
    }
}

pub fn marker(state: CatState) -> &'static str {
    match state {
        CatState::Idle => "·",
        CatState::Thinking => "…",
        CatState::Working => "●",
        CatState::Done => "✓",
        CatState::Error => "×",
    }
}

fn base_color(c: u8, p: &CatPalette) -> Option<Color> {
    match c {
        b'D' => Some(p.outline),
        b'F' => Some(p.fur),
        b'S' => Some(p.shade),
        b'L' => Some(p.light),
        b'C' => Some(p.chest),
        b'A' => Some(p.accent),
        _ => None,
    }
}

fn rgb(c: Color) -> (i32, i32, i32) {
    match c {
        Color::Rgb(r, g, b) => (r as i32, g as i32, b as i32),
        _ => (0, 0, 0),
    }
}

fn dist(a: Color, b: Color) -> i32 {
    let (ar, ag, ab) = rgb(a);
    let (br, bg, bb) = rgb(b);
    (ar - br).pow(2) + (ag - bg).pow(2) + (ab - bb).pow(2)
}

fn glyph(mask: u8) -> char {
    match mask {
        0b0000 => ' ',
        0b1111 => '█',
        0b1100 => '▀',
        0b0011 => '▄',
        0b1010 => '▌',
        0b0101 => '▐',
        0b1000 => '▘',
        0b0100 => '▝',
        0b0010 => '▖',
        0b0001 => '▗',
        0b1001 => '▚',
        0b0110 => '▞',
        0b0111 => '▛',
        0b1011 => '▜',
        0b1101 => '▙',
        0b1110 => '▟',
        _ => '█',
    }
}

pub fn cell(role: &str, state: CatState, tick: u64, cx: usize, cy: usize) -> (char, Color, Color) {
    let p = palette(role);
    let offset = match state {
        CatState::Working => [(0i32, 0i32), (0, -1), (0, 0), (0, -1)][((tick / 2) % 4) as usize],
        CatState::Done => [(0i32, 0i32), (0, -1), (0, 0), (0, 1)][((tick / 3) % 4) as usize],
        CatState::Error => [(-1i32, 0i32), (1, 0)][(tick % 2) as usize],
        CatState::Idle => [(0i32, 0i32), (0, -1)][((tick / 8) % 2) as usize],
        CatState::Thinking => (0, 0),
    };
    let mut px: [Option<Color>; 4] = [None; 4];
    for (i, (dx, dy)) in [(0usize, 0usize), (1, 0), (0, 1), (1, 1)]
        .into_iter()
        .enumerate()
    {
        let sx = (cx * 2 + dx) as i32 - offset.0;
        let sy = (cy * 2 + dy) as i32 - offset.1;
        px[i] = pixel(&p, state, tick, sx, sy);
    }
    mix_cell(px)
}

fn pixel(p: &CatPalette, state: CatState, tick: u64, x: i32, y: i32) -> Option<Color> {
    if x < 0 || y < 0 || x >= 20 || y >= 18 {
        return None;
    }
    let (x, y) = (x as usize, y as usize);
    let base = base_color(SPRITE[y].as_bytes()[x], p);
    let mut color = base;
    if let Some(c) = face_pixel(p, state, tick, x, y) {
        color = Some(c);
    }
    if let Some(c) = effect_pixel(p, state, tick, x, y) {
        color = Some(c);
    }
    color
}

fn face_pixel(p: &CatPalette, state: CatState, tick: u64, x: usize, y: usize) -> Option<Color> {
    let eye_boxes = [(5usize, 5usize), (11, 5)];
    if let Some((ex, ey)) = eye_boxes
        .into_iter()
        .find(|(ex, ey)| x >= *ex && x < *ex + 4 && y >= *ey && y < *ey + 4)
    {
        let dx = x - ex;
        let dy = y - ey;
        let blink = state == CatState::Idle && tick % 40 < 2;
        let c = match state {
            CatState::Error => match (dx, dy) {
                (0, 0) | (3, 0) | (1, 1) | (2, 1) | (0, 2) | (3, 2) | (1, 3) | (2, 3) => {
                    Some(p.outline)
                }
                _ => None,
            },
            CatState::Done => match (dx, dy) {
                (1, 0) | (2, 0) | (0, 1) | (3, 1) => Some(p.outline),
                _ => None,
            },
            CatState::Thinking => match (dx, dy) {
                (1, 0) | (2, 0) => Some(p.pupil),
                (1, 1) | (2, 1) | (1, 2) | (2, 2) | (1, 3) | (2, 3) => Some(p.eye),
                _ => None,
            },
            CatState::Working => match (dx, dy) {
                (0, 0) | (1, 0) | (2, 0) | (3, 0) => Some(p.outline),
                (0, 1) | (1, 1) | (2, 1) | (3, 1) => {
                    if dx == 1 || dx == 2 {
                        Some(p.pupil)
                    } else {
                        Some(p.eye)
                    }
                }
                (1, 2) | (2, 2) | (1, 3) | (2, 3) => Some(p.eye),
                _ => None,
            },
            CatState::Idle if blink => {
                if dy == 2 {
                    Some(p.outline)
                } else {
                    None
                }
            }
            CatState::Idle => match (dx, dy) {
                (1, 0) | (2, 0) => Some(p.outline),
                (0, 1) | (1, 1) | (2, 1) | (3, 1) | (0, 2) | (1, 2) | (2, 2) | (3, 2) => {
                    if dx == 1 && dy == 1 {
                        Some(p.light)
                    } else if dx == 2 && dy == 2 {
                        Some(p.pupil)
                    } else {
                        Some(p.eye)
                    }
                }
                (1, 3) | (2, 3) => Some(p.eye),
                _ => None,
            },
        };
        if c.is_some() {
            return c;
        }
    }
    if (x == 9 || x == 10) && y == 9 {
        return Some(p.nose);
    }
    if state == CatState::Done && y == 11 && (x == 8 || x == 10) {
        return Some(p.outline);
    }
    if state == CatState::Done && y == 12 && (x == 9 || x == 10) {
        return Some(p.outline);
    }
    if state == CatState::Error && y == 11 && (8..=10).contains(&x) {
        return Some(p.outline);
    }
    if state == CatState::Working && y == 11 && (8..=11).contains(&x) {
        return Some(p.outline);
    }
    if state == CatState::Thinking && y == 11 && x == 10 {
        return Some(p.outline);
    }
    if state == CatState::Idle && y == 11 && (x == 9 || x == 11) {
        return Some(p.outline);
    }
    if state == CatState::Idle && y == 12 && x == 10 {
        return Some(p.outline);
    }
    if y == 2 && (x == 4 || x == 14) {
        return Some(p.nose);
    }
    if y == 8 && (x == 1 || x == 2 || x == 17 || x == 18) {
        return Some(p.light);
    }
    None
}

fn effect_pixel(p: &CatPalette, state: CatState, tick: u64, x: usize, y: usize) -> Option<Color> {
    match state {
        CatState::Thinking => {
            if y == 0 && (x == 16 || x == 17 || x == 18) {
                let phase = (tick / 3) % 3;
                if (x - 16) as u64 <= phase {
                    return Some(p.accent);
                }
            }
            None
        }
        CatState::Working => {
            if y <= 2 && x <= 2 && (x == 0 || y == 0 || (x == 1 && y == 1)) {
                return Some(p.accent);
            }
            None
        }
        CatState::Done => {
            if (tick / 4).is_multiple_of(2)
                && ((x == 0 && y == 4)
                    || (x == 19 && y == 2)
                    || (x == 18 && y == 14)
                    || (x == 1 && y == 7))
            {
                return Some(Color::Rgb(254, 240, 138));
            }
            None
        }
        CatState::Error => {
            if (x == 18 && y == 5) || (x == 18 && y == 6) || (x == 17 && y == 7) {
                return Some(Color::Rgb(248, 113, 113));
            }
            None
        }
        _ => None,
    }
}

fn mix_cell(px: [Option<Color>; 4]) -> (char, Color, Color) {
    if px.iter().all(Option::is_none) {
        return (' ', CAT_BG, CAT_BG);
    }
    if px.iter().any(Option::is_none) {
        let fg = px.iter().flatten().next().copied().unwrap_or(CAT_BG);
        let mut mask = 0u8;
        for (i, p) in px.iter().enumerate() {
            if p.is_some() {
                mask |= 1 << i;
            }
        }
        return (glyph(mask), fg, CAT_BG);
    }
    let mut counts: Vec<(Color, usize)> = Vec::new();
    for c in px.iter().flatten() {
        if let Some(entry) = counts.iter_mut().find(|(k, _)| k == c) {
            entry.1 += 1;
        } else {
            counts.push((*c, 1));
        }
    }
    if counts.len() == 1 {
        return ('█', counts[0].0, counts[0].0);
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let bg = counts[0].0;
    let fg = counts[1].0;
    let mut mask = 0u8;
    for (i, p) in px.iter().enumerate() {
        let c = p.unwrap_or(bg);
        let is_fg = if c == bg {
            false
        } else if c == fg {
            true
        } else {
            dist(c, fg) < dist(c, bg)
        };
        if is_fg {
            mask |= 1 << i;
        }
    }
    if mask == 0 {
        return ('█', bg, bg);
    }
    if mask == 0b1111 {
        return ('█', fg, fg);
    }
    (glyph(mask), fg, bg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quadrant_glyphs_cover_all_patterns() {
        assert_eq!(glyph(0b1000), '▘');
        assert_eq!(glyph(0b0100), '▝');
        assert_eq!(glyph(0b0010), '▖');
        assert_eq!(glyph(0b0001), '▗');
        assert_eq!(glyph(0b1001), '▚');
        assert_eq!(glyph(0b0110), '▞');
        assert_eq!(glyph(0b1111), '█');
    }

    #[test]
    fn state_changes_the_rendered_eye_pixels() {
        let idle = cell("lead", CatState::Idle, 0, 3, 3);
        let thinking = cell("lead", CatState::Thinking, 0, 3, 3);
        let error = cell("lead", CatState::Error, 0, 3, 3);
        assert_ne!(idle, thinking);
        assert_ne!(idle, error);
    }

    #[test]
    fn every_role_has_a_distinct_fur_palette() {
        let roles = [
            "lead",
            "architect",
            "frontend",
            "backend",
            "researcher",
            "qa",
        ];
        for (i, left) in roles.iter().enumerate() {
            for right in &roles[i + 1..] {
                assert_ne!(palette(left).fur, palette(right).fur);
            }
        }
    }

    #[test]
    fn rendered_cells_are_non_empty_for_six_cats() {
        for role in [
            "lead",
            "architect",
            "frontend",
            "backend",
            "researcher",
            "qa",
        ] {
            let cells = (0..9)
                .flat_map(|cy| (0..10).map(move |cx| cell(role, CatState::Idle, 0, cx, cy)))
                .filter(|(ch, _, _)| *ch != ' ')
                .count();
            assert!(cells > 8, "{role} rendered only {cells} cells");
        }
    }
}
