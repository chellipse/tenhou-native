//! A tiny drawing recorder so a tile can be painted upright and then emitted rotated by a
//! multiple of 90° (opponents' tiles, riichi tiles, called tiles).

use egui::epaint::TextShape;
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

/// Clockwise quarter turns.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum Rot {
    #[default]
    R0,
    R90,
    R180,
    R270,
}

impl Rot {
    pub fn turns(self) -> u8 {
        match self {
            Rot::R0 => 0,
            Rot::R90 => 1,
            Rot::R180 => 2,
            Rot::R270 => 3,
        }
    }

    pub fn from_turns(t: u8) -> Rot {
        match t % 4 {
            0 => Rot::R0,
            1 => Rot::R90,
            2 => Rot::R180,
            _ => Rot::R270,
        }
    }

    pub fn plus(self, other: Rot) -> Rot {
        Rot::from_turns(self.turns() + other.turns())
    }

    pub fn is_sideways(self) -> bool {
        matches!(self, Rot::R90 | Rot::R270)
    }

    fn angle(self) -> f32 {
        self.turns() as f32 * std::f32::consts::FRAC_PI_2
    }

    fn point(self, p: Pos2, c: Pos2) -> Pos2 {
        let d = p - c;
        let r = match self {
            Rot::R0 => d,
            Rot::R90 => vec2(-d.y, d.x),
            Rot::R180 => vec2(-d.x, -d.y),
            Rot::R270 => vec2(d.y, -d.x),
        };
        c + r
    }

    fn rect(self, r: Rect, c: Pos2) -> Rect {
        Rect::from_two_pos(self.point(r.min, c), self.point(r.max, c))
    }

    fn size(self, s: Vec2) -> Vec2 {
        if self.is_sideways() { vec2(s.y, s.x) } else { s }
    }
}

enum Prim {
    Rect { r: Rect, radius: f32, fill: Color32, stroke: Stroke },
    RectStroke { r: Rect, radius: f32, stroke: Stroke, kind: StrokeKind },
    Circle { c: Pos2, r: f32, fill: Color32, stroke: Stroke },
    Line { a: Pos2, b: Pos2, stroke: Stroke },
    Text { pos: Pos2, anchor: Align2, text: String, font: FontId, color: Color32 },
    Ellipse { c: Pos2, radius: Vec2, fill: Color32 },
    Poly { pts: Vec<Pos2>, fill: Color32, stroke: Stroke },
}

pub struct Canvas {
    prims: Vec<Prim>,
}

impl Canvas {
    pub fn new() -> Canvas {
        Canvas { prims: Vec::new() }
    }

    pub fn rect(&mut self, r: Rect, radius: f32, fill: Color32, stroke: Stroke) {
        self.prims.push(Prim::Rect { r, radius, fill, stroke });
    }

    pub fn rect_stroke(&mut self, r: Rect, radius: f32, stroke: Stroke, kind: StrokeKind) {
        self.prims.push(Prim::RectStroke { r, radius, stroke, kind });
    }

    pub fn circle(&mut self, c: Pos2, r: f32, fill: Color32, stroke: Stroke) {
        self.prims.push(Prim::Circle { c, r, fill, stroke });
    }

    pub fn circle_filled(&mut self, c: Pos2, r: f32, fill: Color32) {
        self.circle(c, r, fill, Stroke::NONE);
    }

    pub fn circle_stroke(&mut self, c: Pos2, r: f32, stroke: Stroke) {
        self.circle(c, r, Color32::TRANSPARENT, stroke);
    }

    pub fn line(&mut self, a: Pos2, b: Pos2, stroke: Stroke) {
        self.prims.push(Prim::Line { a, b, stroke });
    }

    pub fn text(&mut self, pos: Pos2, anchor: Align2, text: impl Into<String>, font: FontId, color: Color32) {
        self.prims.push(Prim::Text { pos, anchor, text: text.into(), font, color });
    }

    pub fn ellipse(&mut self, c: Pos2, radius: Vec2, fill: Color32) {
        self.prims.push(Prim::Ellipse { c, radius, fill });
    }

    pub fn polygon(&mut self, pts: Vec<Pos2>, fill: Color32, stroke: Stroke) {
        self.prims.push(Prim::Poly { pts, fill, stroke });
    }

    /// Emit everything to `p`, rotated by `rot` around `center`.
    pub fn finish(self, p: &Painter, rot: Rot, center: Pos2) {
        let cr = |radius: f32| CornerRadius::same(radius.clamp(0.0, 255.0) as u8);
        for prim in self.prims {
            match prim {
                Prim::Rect { r, radius, fill, stroke } => {
                    p.rect(rot.rect(r, center), cr(radius), fill, stroke, StrokeKind::Inside);
                }
                Prim::RectStroke { r, radius, stroke, kind } => {
                    p.rect_stroke(rot.rect(r, center), cr(radius), stroke, kind);
                }
                Prim::Circle { c, r, fill, stroke } => {
                    p.circle(rot.point(c, center), r, fill, stroke);
                }
                Prim::Line { a, b, stroke } => {
                    p.line_segment([rot.point(a, center), rot.point(b, center)], stroke);
                }
                Prim::Text { pos, anchor, text, font, color } => {
                    let galley = p.layout_no_wrap(text, font, color);
                    let upright = anchor.anchor_size(pos, galley.size());
                    // rotating the box about `center` == moving its top-left there and spinning about that corner
                    let tl = rot.point(upright.min, center);
                    let mut shape = TextShape::new(tl, galley, color);
                    shape.angle = rot.angle();
                    p.add(Shape::Text(shape));
                }
                Prim::Ellipse { c, radius, fill } => {
                    p.add(Shape::ellipse_filled(rot.point(c, center), rot.size(radius), fill));
                }
                Prim::Poly { pts, fill, stroke } => {
                    let pts: Vec<Pos2> = pts.into_iter().map(|q| rot.point(q, center)).collect();
                    p.add(Shape::convex_polygon(pts, fill, stroke));
                }
            }
        }
    }
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

/// The upright rect to draw into so that, after `rot`, the result fills `screen`.
pub fn upright_rect(screen: Rect, rot: Rot) -> Rect {
    Rect::from_center_size(screen.center(), rot.size(screen.size()))
}

#[allow(dead_code)]
pub fn pos(x: f32, y: f32) -> Pos2 {
    pos2(x, y)
}
