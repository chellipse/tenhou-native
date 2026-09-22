//! Tile faces. The "traditional" style is the artwork of a real Japanese set (`art.rs`); the
//! "modern" style writes suited tiles as an Arabic numeral over the suit character and keeps
//! the artwork for honors, which have no number to write. Everything is drawn into a `Canvas`
//! so it can be rotated.

use super::art;
use super::canvas::Canvas;
use super::draw::{MAN, PIN, RED, SOU};
use crate::tile::{Suit, Tile};
use egui::{Align2, Color32, Context, FontId, Rect, pos2, vec2};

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

pub fn paint(cv: &mut Canvas, ctx: &Context, rect: Rect, t: Tile, style: TileStyle, dim: bool) {
    if style == TileStyle::Modern && !t.is_honor() {
        let dimmer = |c: Color32| if dim { c.gamma_multiply(0.55) } else { c };
        modern(cv, rect, t, dimmer);
    } else {
        artwork(cv, ctx, rect, t, dim);
    }
}

/// The set's own face, inset on the tile body at its own proportions.
fn artwork(cv: &mut Canvas, ctx: &Context, rect: Rect, t: Tile, dim: bool) {
    let h = (rect.height() * 0.84).min(rect.width() * 0.88 / art::ASPECT);
    let ppp = ctx.pixels_per_point();
    let w_px = (h * art::ASPECT * ppp).round().max(1.0) as u32;
    let h_px = (h * ppp).round().max(1.0) as u32;
    let r = Rect::from_center_size(rect.center(), vec2(w_px as f32, h_px as f32) / ppp);
    if let Some(tex) = art::texture(ctx, t, w_px, h_px) {
        let tint = if dim { Color32::WHITE.gamma_multiply(0.55) } else { Color32::WHITE };
        cv.image(r, tex, tint);
    }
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
