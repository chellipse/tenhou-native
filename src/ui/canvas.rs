//! A tiny drawing recorder so a tile can be painted upright and then emitted rotated by a
//! multiple of 90° (opponents' tiles, riichi tiles, called tiles).

use egui::epaint::{Mesh, TextShape, Vertex};
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureId, Vec2, pos2, vec2};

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
    Text { pos: Pos2, anchor: Align2, text: String, font: FontId, color: Color32 },
    Image { r: Rect, tex: TextureId, tint: Color32 },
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

    pub fn text(&mut self, pos: Pos2, anchor: Align2, text: impl Into<String>, font: FontId, color: Color32) {
        self.prims.push(Prim::Text { pos, anchor, text: text.into(), font, color });
    }

    /// A texture stretched over `r`, its colours multiplied by `tint`.
    pub fn image(&mut self, r: Rect, tex: TextureId, tint: Color32) {
        self.prims.push(Prim::Image { r, tex, tint });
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
                Prim::Text { pos, anchor, text, font, color } => {
                    let galley = p.layout_no_wrap(text, font, color);
                    let upright = anchor.anchor_size(pos, galley.size());
                    // rotating the box about `center` == moving its top-left there and spinning about that corner
                    let tl = rot.point(upright.min, center);
                    let mut shape = TextShape::new(tl, galley, color);
                    shape.angle = rot.angle();
                    p.add(Shape::Text(shape));
                }
                Prim::Image { r, tex, tint } => {
                    // The texture was rendered at this size in physical pixels; lining its
                    // corner up with a pixel keeps it from being resampled half a pixel off.
                    let ppp = p.pixels_per_point();
                    let min = rot.rect(r, center).min;
                    let shift = vec2((min.x * ppp).round() / ppp - min.x, (min.y * ppp).round() / ppp - min.y);
                    let mut mesh = Mesh::with_texture(tex);
                    for (corner, uv) in [(r.left_top(), pos2(0.0, 0.0)), (r.right_top(), pos2(1.0, 0.0)), (r.right_bottom(), pos2(1.0, 1.0)), (r.left_bottom(), pos2(0.0, 1.0))] {
                        mesh.vertices.push(Vertex { pos: rot.point(corner, center) + shift, uv, color: tint });
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    p.add(Shape::mesh(mesh));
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
