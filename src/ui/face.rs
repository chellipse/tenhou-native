//! Tile face artwork: the "traditional" style mimics a real set (Chinese numerals for 萬子,
//! dot layouts for 筒子, bamboo sticks for 索子, a bird for 1索); the "modern" style uses
//! Arabic numerals with a suit character. Everything is drawn into a `Canvas` so it can be rotated.

use super::canvas::Canvas;
use super::draw::{INK, IVORY, MAN, PIN, RED, SOU, WHITE_DRAGON};
use crate::tile::{Suit, Tile, honor_glyph};
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum TileStyle {
    #[default]
    Traditional,
    Modern,
}

impl TileStyle {
    pub fn toggle(self) -> TileStyle {
        match self {
            TileStyle::Traditional => TileStyle::Modern,
            TileStyle::Modern => TileStyle::Traditional,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TileStyle::Traditional => "伝統",
            TileStyle::Modern => "数字",
        }
    }
}

const CJK_NUM: [&str; 9] = ["一", "二", "三", "四", "五", "六", "七", "八", "九"];

pub fn paint(cv: &mut Canvas, rect: Rect, t: Tile, style: TileStyle, dim: bool) {
    let dimmer = |c: Color32| if dim { c.gamma_multiply(0.55) } else { c };
    match (t.suit(), style) {
        (Suit::Wind | Suit::Dragon, _) => honor(cv, rect, t, dimmer),
        (_, TileStyle::Modern) => modern(cv, rect, t, dimmer),
        (Suit::Man, TileStyle::Traditional) => man(cv, rect, t, dimmer),
        (Suit::Pin, TileStyle::Traditional) => pin(cv, rect, t, dimmer),
        (Suit::Sou, TileStyle::Traditional) => sou(cv, rect, t, dimmer),
    }
}

fn honor(cv: &mut Canvas, rect: Rect, t: Tile, dimmer: impl Fn(Color32) -> Color32) {
    let h = rect.height();
    let col = match t.kind() {
        31 => WHITE_DRAGON,
        32 => SOU,
        33 => RED,
        _ => INK,
    };
    if t.kind() == 31 {
        let inner = rect.shrink2(vec2(rect.width() * 0.16, h * 0.14));
        cv.rect_stroke(inner, 2.0, Stroke::new((h * 0.035).max(1.0), dimmer(col)), StrokeKind::Inside);
        return;
    }
    cv.text(rect.center(), Align2::CENTER_CENTER, honor_glyph(t.kind()), FontId::proportional(h * 0.58), dimmer(col));
}

fn modern(cv: &mut Canvas, rect: Rect, t: Tile, dimmer: impl Fn(Color32) -> Color32) {
    let h = rect.height();
    let (col, label) = match t.suit() {
        Suit::Man => (MAN, "萬"),
        Suit::Pin => (PIN, "筒"),
        _ => (SOU, "索"),
    };
    let num_col = if t.is_red() { RED } else { col };
    cv.text(pos2(rect.center().x, rect.top() + h * 0.36), Align2::CENTER_CENTER, t.number().to_string(), FontId::proportional(h * 0.50), dimmer(num_col));
    cv.text(pos2(rect.center().x, rect.top() + h * 0.76), Align2::CENTER_CENTER, label, FontId::proportional(h * 0.30), dimmer(col));
    if t.is_red() {
        cv.circle_filled(pos2(rect.right() - h * 0.11, rect.top() + h * 0.11), h * 0.05, dimmer(RED));
    }
}

fn man(cv: &mut Canvas, rect: Rect, t: Tile, dimmer: impl Fn(Color32) -> Color32) {
    let h = rect.height();
    let num_col = if t.is_red() { RED } else { INK };
    cv.text(pos2(rect.center().x, rect.top() + h * 0.30), Align2::CENTER_CENTER, CJK_NUM[(t.number() - 1) as usize], FontId::proportional(h * 0.40), dimmer(num_col));
    cv.text(pos2(rect.center().x, rect.top() + h * 0.70), Align2::CENTER_CENTER, "萬", FontId::proportional(h * 0.42), dimmer(MAN));
}

fn pin_layout(n: u8) -> Vec<(f32, f32)> {
    match n {
        1 => vec![(0.5, 0.5)],
        2 => vec![(0.5, 0.28), (0.5, 0.72)],
        3 => vec![(0.25, 0.22), (0.5, 0.5), (0.75, 0.78)],
        4 => vec![(0.28, 0.28), (0.72, 0.28), (0.28, 0.72), (0.72, 0.72)],
        5 => vec![(0.25, 0.25), (0.75, 0.25), (0.5, 0.5), (0.25, 0.75), (0.75, 0.75)],
        6 => vec![(0.3, 0.2), (0.7, 0.2), (0.3, 0.5), (0.7, 0.5), (0.3, 0.8), (0.7, 0.8)],
        7 => vec![(0.22, 0.16), (0.5, 0.26), (0.78, 0.36), (0.3, 0.62), (0.7, 0.62), (0.3, 0.86), (0.7, 0.86)],
        8 => vec![(0.3, 0.14), (0.7, 0.14), (0.3, 0.38), (0.7, 0.38), (0.3, 0.62), (0.7, 0.62), (0.3, 0.86), (0.7, 0.86)],
        _ => {
            let mut v = Vec::new();
            for y in [0.2, 0.5, 0.8] {
                for x in [0.22, 0.5, 0.78] {
                    v.push((x, y));
                }
            }
            v
        }
    }
}

fn pin(cv: &mut Canvas, rect: Rect, t: Tile, dimmer: impl Fn(Color32) -> Color32) {
    let n = t.number();
    let inner = rect.shrink2(vec2(rect.width() * 0.10, rect.height() * 0.08));
    let pts = pin_layout(n);
    let r = match n {
        1 => inner.width() * 0.34,
        2 | 3 => inner.width() * 0.17,
        4 | 5 => inner.width() * 0.15,
        _ => (inner.width() * 0.13).min(inner.height() * 0.085),
    };
    let red = t.is_red();
    for (i, (fx, fy)) in pts.iter().enumerate() {
        let c = pos2(inner.left() + inner.width() * fx, inner.top() + inner.height() * fy);
        let col = if red || n == 1 || (n == 5 && i == 2) || (n == 9 && (3..6).contains(&i)) || (n == 7 && i < 3) { RED } else { PIN };
        let col = if n == 3 && i == 1 && !red { SOU } else { col };
        coin(cv, c, r, dimmer(col), n == 1);
    }
}

fn coin(cv: &mut Canvas, c: Pos2, r: f32, col: Color32, big: bool) {
    cv.circle(c, r, col, Stroke::new((r * 0.12).max(1.0), col.gamma_multiply(0.6)));
    if big {
        cv.circle_stroke(c, r * 0.72, Stroke::new((r * 0.09).max(1.0), IVORY));
        cv.circle_stroke(c, r * 0.45, Stroke::new((r * 0.09).max(1.0), IVORY));
        cv.circle_filled(c, r * 0.2, SOU);
    } else {
        cv.circle_filled(c, r * 0.35, IVORY.gamma_multiply(0.85));
    }
}

fn sou_layout(n: u8) -> (Vec<(f32, f32, bool)>, u8) {
    match n {
        2 => (vec![(0.5, 0.28, false), (0.5, 0.72, true)], 2),
        3 => (vec![(0.5, 0.26, false), (0.3, 0.74, false), (0.7, 0.74, false)], 2),
        4 => (vec![(0.3, 0.28, false), (0.7, 0.28, false), (0.3, 0.72, false), (0.7, 0.72, false)], 2),
        5 => (vec![(0.25, 0.25, false), (0.75, 0.25, false), (0.5, 0.5, true), (0.25, 0.75, false), (0.75, 0.75, false)], 3),
        6 => (vec![(0.25, 0.28, false), (0.5, 0.28, false), (0.75, 0.28, false), (0.25, 0.72, false), (0.5, 0.72, false), (0.75, 0.72, false)], 2),
        7 => (
            vec![(0.5, 0.17, true), (0.25, 0.5, false), (0.5, 0.5, false), (0.75, 0.5, false), (0.25, 0.83, false), (0.5, 0.83, false), (0.75, 0.83, false)],
            3,
        ),
        8 => (
            vec![(0.2, 0.22, false), (0.4, 0.3, false), (0.6, 0.3, false), (0.8, 0.22, false), (0.2, 0.78, false), (0.4, 0.7, false), (0.6, 0.7, false), (0.8, 0.78, false)],
            3,
        ),
        _ => {
            let mut v = Vec::new();
            for (row, y) in [0.17, 0.5, 0.83].iter().enumerate() {
                for x in [0.25, 0.5, 0.75] {
                    v.push((x, *y, row == 1));
                }
            }
            (v, 3)
        }
    }
}

fn sou(cv: &mut Canvas, rect: Rect, t: Tile, dimmer: impl Fn(Color32) -> Color32) {
    let n = t.number();
    let inner = rect.shrink2(vec2(rect.width() * 0.12, rect.height() * 0.08));
    if n == 1 {
        bird(cv, inner, t.is_red(), dimmer);
        return;
    }
    let (pts, rows) = sou_layout(n);
    let sh = inner.height() / rows as f32 * 0.80;
    let cols = match n {
        2..=5 => 2.0,
        8 => 4.0,
        _ => 3.0,
    };
    let sw = (inner.width() / cols * 0.55).min(sh * 0.55);
    for (fx, fy, r) in pts {
        let c = pos2(inner.left() + inner.width() * fx, inner.top() + inner.height() * fy);
        let col = if t.is_red() || r { RED } else { SOU };
        stick(cv, c, sw, sh, dimmer(col));
    }
}

fn stick(cv: &mut Canvas, c: Pos2, w: f32, h: f32, col: Color32) {
    let r = Rect::from_center_size(c, vec2(w, h));
    cv.rect(r, (w * 0.35).clamp(1.0, 6.0), col, Stroke::new(1.0, col.gamma_multiply(0.6)));
    for f in [0.33, 0.66] {
        let y = r.top() + h * f;
        cv.line(pos2(r.left() + 0.5, y), pos2(r.right() - 0.5, y), Stroke::new((h * 0.05).clamp(1.0, 2.5), IVORY));
    }
}

fn bird(cv: &mut Canvas, inner: Rect, red: bool, dimmer: impl Fn(Color32) -> Color32) {
    let body = if red { RED } else { SOU };
    let w = inner.width();
    let h = inner.height();
    let c = inner.center();
    let body_r = Rect::from_center_size(pos2(c.x + w * 0.02, c.y + h * 0.08), vec2(w * 0.62, h * 0.36));
    cv.ellipse(body_r.center(), body_r.size() / 2.0, dimmer(body));
    let wing = Rect::from_center_size(pos2(c.x - w * 0.02, c.y), vec2(w * 0.42, h * 0.16));
    cv.ellipse(wing.center(), wing.size() / 2.0, dimmer(body.gamma_multiply(0.7)));
    let tail = pos2(body_r.left() + w * 0.04, body_r.center().y);
    for (dx, dy) in [(-0.22, -0.12), (-0.26, 0.0), (-0.22, 0.12)] {
        cv.line(tail, pos2(tail.x + w * dx, tail.y + h * dy), Stroke::new((h * 0.04).max(1.0), dimmer(body)));
    }
    let head = pos2(body_r.right() - w * 0.06, body_r.top() - h * 0.06);
    cv.circle_filled(head, w * 0.15, dimmer(body));
    cv.circle_filled(pos2(head.x + w * 0.05, head.y - h * 0.02), w * 0.035, IVORY);
    let beak = vec![pos2(head.x + w * 0.13, head.y - h * 0.03), pos2(head.x + w * 0.13, head.y + h * 0.03), pos2(head.x + w * 0.28, head.y + h * 0.01)];
    cv.polygon(beak, dimmer(RED), Stroke::NONE);
    let foot_y = body_r.bottom() + h * 0.14;
    for dx in [-0.06, 0.08] {
        let x = body_r.center().x + w * dx;
        cv.line(pos2(x, body_r.bottom() - h * 0.02), pos2(x, foot_y), Stroke::new((h * 0.035).max(1.0), dimmer(RED)));
        cv.line(pos2(x - w * 0.06, foot_y), pos2(x + w * 0.06, foot_y), Stroke::new((h * 0.035).max(1.0), dimmer(RED)));
    }
}
