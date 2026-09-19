//! Painting of tiles and the table.

use super::face::{self, TileStyle};
use crate::game::{GameState, PendingKind, Phase, RoundResult};
use crate::meld::{Meld, MeldKind};
use crate::names;
use crate::tile::{Tile, wind_glyph};
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

pub const FELT: Color32 = Color32::from_rgb(0x1e, 0x5a, 0x3a);
pub const FELT_DARK: Color32 = Color32::from_rgb(0x17, 0x47, 0x2e);
pub const IVORY: Color32 = Color32::from_rgb(0xf6, 0xf1, 0xe4);
pub const IVORY_DIM: Color32 = Color32::from_rgb(0xb8, 0xb3, 0xa6);
pub const BACK: Color32 = Color32::from_rgb(0x3b, 0x7a, 0x4f);
pub const BORDER: Color32 = Color32::from_rgb(0x2a, 0x24, 0x1c);
pub const MAN: Color32 = Color32::from_rgb(0x8b, 0x1a, 0x1a);
pub const PIN: Color32 = Color32::from_rgb(0x1f, 0x4e, 0xa3);
pub const SOU: Color32 = Color32::from_rgb(0x1f, 0x7a, 0x3a);
pub const RED: Color32 = Color32::from_rgb(0xd6, 0x1c, 0x1c);
pub const INK: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1b);
pub const WHITE_DRAGON: Color32 = Color32::from_rgb(0x4a, 0x7f, 0xb5);
pub const CURSOR: Color32 = Color32::from_rgb(0xff, 0xd7, 0x3a);
pub const LEGAL: Color32 = Color32::from_rgb(0x6c, 0xf0, 0x8a);
pub const CLAIM: Color32 = Color32::from_rgb(0xff, 0x8c, 0x3a);
pub const TEXT: Color32 = Color32::from_rgb(0xf0, 0xf0, 0xea);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xb0, 0xc8, 0xb8);

#[derive(Copy, Clone, Default)]
pub struct TileOpts {
    pub outline: Option<Color32>,
    pub dim: bool,
}

/// Draw a tile face (or a face-down tile if `tile` is None) filling `rect`.
pub fn tile(p: &Painter, rect: Rect, tile: Option<Tile>, style: TileStyle, opts: TileOpts) {
    let r = CornerRadius::same((rect.width() * 0.12).clamp(2.0, 8.0) as u8);
    let Some(t) = tile else {
        p.rect(rect, r, BACK, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        let inner = rect.shrink(rect.width() * 0.18);
        p.rect_stroke(inner, r, Stroke::new(1.0, FELT_DARK), StrokeKind::Inside);
        return;
    };
    let fill = if opts.dim { IVORY_DIM } else { IVORY };
    p.rect(rect, r, fill, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    if let Some(c) = opts.outline {
        p.rect_stroke(rect.expand(1.5), r, Stroke::new(2.5, c), StrokeKind::Outside);
    }
    face::paint(p, rect, t, style, opts.dim);
}

/// Geometry of the table for a given available rect.
pub struct Layout {
    pub rect: Rect,
    pub center: Pos2,
    pub hand: Vec2,
    pub disc: Vec2,
    pub small: Vec2,
    pub center_box: Rect,
    pub gap: f32,
    pub style: TileStyle,
}

impl Layout {
    pub fn new(rect: Rect, style: TileStyle) -> Layout {
        let unit = (rect.height() / 11.5).min(rect.width() / 18.0).clamp(28.0, 120.0);
        let hand = vec2(unit * 0.72, unit);
        let disc = vec2(unit * 0.72 * 0.62, unit * 0.62);
        let small = vec2(unit * 0.72 * 0.52, unit * 0.52);
        let gap = unit * 0.25;
        let center = pos2(rect.center().x, rect.center().y - unit * 0.55);
        let cb = Rect::from_center_size(center, vec2(disc.x * 6.0 + gap * 2.0, disc.y * 6.0 + gap * 2.0));
        Layout { rect, center, hand, disc, small, center_box: cb, gap, style }
    }

    /// Face-down opponent tile size.
    pub fn back(&self) -> Vec2 {
        self.small * 0.85
    }

    /// Top edge of toimen's face-down hand.
    pub fn top_hand_y(&self) -> f32 {
        self.center_box.top() - self.gap * 1.5 - self.disc.y * 3.0 - self.back().y
    }

    /// Right edge of toimen's hand row when it has 13 tiles (label anchor).
    pub fn top_hand_x1(&self) -> f32 {
        self.center.x + self.back().x * 13.0 / 2.0
    }

    /// Left x of the vertical face-down hand of a side player (1 = right, 3 = left).
    pub fn side_hand_x(&self, seat: u8) -> f32 {
        let cb = self.center_box;
        if seat == 1 { cb.right() + self.gap * 1.5 + self.disc.x * 3.0 } else { cb.left() - self.gap * 1.5 - self.disc.x * 3.0 - self.back().y }
    }

    pub fn side_hand_y0(&self) -> f32 {
        self.center.y - self.back().x * 13.0 / 2.0
    }

    pub fn side_hand_y1(&self) -> f32 {
        self.center.y + self.back().x * 13.0 / 2.0
    }

    /// Rect of the i-th tile of our hand (`drawn` slot is index == hand_len).
    pub fn hand_tile_rect(&self, i: usize, hand_len: usize) -> Rect {
        let total_w = self.hand.x * hand_len as f32 + self.hand.x * 1.4;
        let x0 = self.center.x - total_w / 2.0;
        let y = self.rect.bottom() - self.hand.y - self.gap * 3.2;
        let x = if i >= hand_len { x0 + self.hand.x * (hand_len as f32 + 0.4) } else { x0 + self.hand.x * i as f32 };
        Rect::from_min_size(pos2(x, y), self.hand)
    }

    /// Rect of the n-th discard of a relative seat.
    pub fn discard_rect(&self, seat: u8, n: usize) -> Rect {
        let row = (n / 6).min(3);
        let col = if n >= 18 { n - 12 } else { n % 6 }; // 4th row continues rightwards past 6
        let (dw, dh) = (self.disc.x, self.disc.y);
        let cb = self.center_box;
        let g = self.gap;
        let min = match seat {
            0 => pos2(cb.left() + g + dw * col as f32, cb.bottom() + g * 0.5 + dh * row as f32),
            2 => pos2(cb.right() - g - dw * (col as f32 + 1.0), cb.top() - g * 0.5 - dh * (row as f32 + 1.0)),
            3 => pos2(cb.left() - g * 0.5 - dw * (row as f32 + 1.0), cb.top() + g + dh * col as f32),
            _ => pos2(cb.right() + g * 0.5 + dw * row as f32, cb.bottom() - g - dh * (col as f32 + 1.0)),
        };
        Rect::from_min_size(min, self.disc)
    }
}

pub struct View<'a> {
    pub game: &'a GameState,
    /// Selected range of hand indices `[lo, hi)`; a single index is the cursor.
    pub sel: (usize, usize),
    /// The drawn tile is selected instead of the range.
    pub sel_drawn: bool,
    /// Key names shown over the left and right halves of a wide selection.
    pub split_labels: (&'a str, &'a str),
    pub riichi_mode: bool,
    pub legal: &'a [Tile],
    pub timer_fraction: Option<f32>,
}

pub fn table(p: &Painter, lay: &Layout, v: &View) {
    let g = v.game;
    p.rect_filled(lay.rect, 0.0, FELT);

    // discards
    for seat in 0..4u8 {
        let claimed = match &g.pending {
            Some(pd) => match pd.kind {
                PendingKind::Claim { tile, from } if from == seat => Some(tile),
                _ => None,
            },
            None => None,
        };
        for (n, d) in g.players[seat as usize].discards.iter().enumerate() {
            let r = lay.discard_rect(seat, n);
            let outline = if d.riichi {
                Some(RED)
            } else if Some(d.tile) == claimed && n + 1 == g.players[seat as usize].discards.len() {
                Some(CLAIM)
            } else {
                None
            };
            tile(p, r, Some(d.tile), lay.style, TileOpts { outline, dim: d.called });
            if d.tsumogiri {
                p.circle_filled(pos2(r.left() + 4.0, r.bottom() - 4.0), 2.0, TEXT_DIM);
            }
        }
    }

    center_box(p, lay, g);
    seats(p, lay, g);
    our_hand(p, lay, v);
    melds_all(p, lay, g);
    opponent_hands(p, lay, g);

    if let Some(f) = v.timer_fraction {
        let bar = Rect::from_min_size(
            pos2(lay.center_box.left(), lay.center_box.bottom() + lay.gap * 0.1),
            vec2(lay.center_box.width() * f.clamp(0.0, 1.0), 3.0),
        );
        p.rect_filled(bar, 0.0, if f < 0.3 { RED } else { CURSOR });
    }
}

fn center_box(p: &Painter, lay: &Layout, g: &GameState) {
    let cb = lay.center_box;
    p.rect(cb, CornerRadius::same(6), FELT_DARK, Stroke::new(1.0, Color32::from_black_alpha(80)), StrokeKind::Inside);
    let fs = (lay.disc.y * 0.42).max(11.0);
    if g.phase == Phase::Lobby || g.phase == Phase::Queued {
        return;
    }
    let at = |f: f32| cb.top() + cb.height() * f;
    let title = format!("{}{}局  {}本場", wind_glyph(g.round_wind()), g.kyoku(), g.honba);
    p.text(pos2(cb.center().x, at(0.24)), Align2::CENTER_CENTER, title, FontId::proportional(fs), TEXT);
    let sub = format!("残 {}   供託 {}", g.wall_remaining.max(0), g.riichi_sticks);
    p.text(pos2(cb.center().x, at(0.36)), Align2::CENTER_CENTER, sub, FontId::proportional(fs * 0.85), TEXT_DIM);
    // dora indicators
    let dw = lay.small.x;
    let n = 5usize;
    let x0 = cb.center().x - dw * n as f32 / 2.0;
    let y = at(0.70) - lay.small.y / 2.0;
    for i in 0..n {
        let r = Rect::from_min_size(pos2(x0 + dw * i as f32, y), lay.small);
        tile(p, r, g.dora_indicators.get(i).copied(), lay.style, TileOpts::default());
    }
    // scores at the four edges
    for seat in 0..4u8 {
        if seat as usize >= g.player_count {
            continue;
        }
        let pl = &g.players[seat as usize];
        let wind = wind_glyph(g.seat_wind(seat));
        let s = format!("{wind} {}", pl.score);
        let col = if pl.riichi { CURSOR } else { TEXT };
        let (pos, align) = match seat {
            0 => (pos2(cb.center().x, at(0.91)), Align2::CENTER_CENTER),
            1 => (pos2(cb.right() - fs * 0.4, at(0.50)), Align2::RIGHT_CENTER),
            2 => (pos2(cb.center().x, at(0.09)), Align2::CENTER_CENTER),
            _ => (pos2(cb.left() + fs * 0.4, at(0.50)), Align2::LEFT_CENTER),
        };
        p.text(pos, align, s, FontId::proportional(fs * 0.9), col);
    }
}

fn seats(p: &Painter, lay: &Layout, g: &GameState) {
    let fs = (lay.disc.y * 0.42).max(11.0);
    for seat in 0..4u8 {
        if seat as usize >= g.player_count {
            continue;
        }
        let pl = &g.players[seat as usize];
        let mut label = if pl.name.is_empty() { "-".to_string() } else { pl.name.clone() };
        if pl.dan > 0 || pl.rate > 0.0 {
            label = format!("{label}  {}  R{:.0}", names::dan(pl.dan), pl.rate);
        }
        if !pl.connected {
            label.push_str("  (切断)");
        }
        if pl.riichi {
            label.push_str("  立直");
        }
        let (pos, align) = match seat {
            0 => (pos2(lay.hand_tile_rect(0, g.hand.len()).left(), lay.rect.bottom() - lay.gap * 1.6), Align2::LEFT_CENTER),
            1 => (pos2(lay.side_hand_x(1) + lay.back().y, lay.side_hand_y0() - lay.back().x * 1.5 - lay.gap), Align2::RIGHT_CENTER),
            2 => (pos2(lay.top_hand_x1() + lay.gap, lay.top_hand_y() + lay.small.y * 0.42), Align2::LEFT_CENTER),
            _ => (pos2(lay.side_hand_x(3), lay.side_hand_y1() + lay.back().x * 1.5 + lay.gap), Align2::LEFT_CENTER),
        };
        p.text(pos, align, label, FontId::proportional(fs), TEXT);
    }
}

fn our_hand(p: &Painter, lay: &Layout, v: &View) {
    let g = v.game;
    let n = g.hand.len();
    let (lo, hi) = v.sel;
    let active = g.is_our_turn();
    let group = active && !v.sel_drawn && hi - lo > 1;
    // a multi-tile selection gets a translucent band behind the group, split at the j/k midpoint
    if group && lo < n {
        let a = lay.hand_tile_rect(lo, n);
        let b = lay.hand_tile_rect((hi - 1).min(n - 1), n);
        let band = Rect::from_min_max(pos2(a.left() - 3.0, a.top() - lay.gap * 0.8), pos2(b.right() + 3.0, a.bottom() + 3.0));
        p.rect(band, CornerRadius::same(6), Color32::from_rgba_unmultiplied(0xff, 0xd7, 0x3a, 60), Stroke::new(1.5, CURSOR), StrokeKind::Outside);
        let mid = super::split_point(lo, hi);
        let m = lay.hand_tile_rect(mid, n);
        let x = m.left() - (lay.hand.x - m.width()) / 2.0; // centre of the gap before tile `mid`
        let x = if mid >= n { b.right() + 1.5 } else { x - 0.0 };
        // dashed divider from above the band to below it
        let top = band.top() - lay.gap * 0.9;
        let bottom = band.bottom() + lay.gap * 0.3;
        let mut y = top;
        while y < bottom {
            p.line_segment([pos2(x, y), pos2(x, (y + 5.0).min(bottom))], Stroke::new(2.0, CURSOR));
            y += 9.0;
        }
        // key labels over each half
        let fs = (lay.hand.y * 0.26).max(12.0);
        let left_c = (a.left() + m.left()) / 2.0;
        let right_c = (m.left() + b.right()) / 2.0;
        let ly = band.top() - fs * 0.75;
        p.text(pos2(left_c, ly), Align2::CENTER_CENTER, v.split_labels.0, FontId::monospace(fs), CURSOR);
        p.text(pos2(right_c, ly), Align2::CENTER_CENTER, v.split_labels.1, FontId::monospace(fs), CURSOR);
        p.text(pos2(x, top - fs * 0.5), Align2::CENTER_CENTER, "▼", FontId::proportional(fs * 0.8), CURSOR);
    }
    for (i, t) in g.hand.iter().enumerate() {
        let mut r = lay.hand_tile_rect(i, n);
        let in_sel = active && !v.sel_drawn && i >= lo && i < hi;
        let single = in_sel && !group;
        let legal = v.riichi_mode && v.legal.iter().any(|l| l.kind() == t.kind());
        if in_sel {
            r = r.translate(vec2(0.0, -lay.gap * if single { 0.8 } else { 0.4 }));
        }
        let outline = if single { Some(CURSOR) } else if legal { Some(LEGAL) } else { None };
        tile(p, r, Some(*t), lay.style, TileOpts { outline, dim: v.riichi_mode && !legal });
    }
    if let Some(d) = g.drawn {
        let mut r = lay.hand_tile_rect(n, n);
        let selected = v.sel_drawn && active;
        let legal = v.riichi_mode && v.legal.iter().any(|l| l.kind() == d.kind());
        if selected {
            r = r.translate(vec2(0.0, -lay.gap * 0.8));
        }
        let outline = if selected { Some(CURSOR) } else if legal { Some(LEGAL) } else { None };
        tile(p, r, Some(d), lay.style, TileOpts { outline, dim: v.riichi_mode && !legal });
    }
}

fn meld_tiles(p: &Painter, origin: Pos2, size: Vec2, m: &Meld, style: TileStyle) -> f32 {
    // draws the meld starting at origin (top-left), returns the width used
    let mut x = origin.x;
    let tiles: Vec<(Option<Tile>, bool)> = match m.kind {
        MeldKind::Ankan => vec![(None, false), (Some(m.tiles[1]), false), (Some(m.tiles[2]), false), (None, false)],
        _ => m.tiles.iter().map(|t| (Some(*t), Some(*t) == m.called)).collect(),
    };
    let sideways_h = size.x;
    for (t, called) in tiles {
        let r = if called {
            // rotated tile shown as a shorter, wider box
            Rect::from_min_size(pos2(x, origin.y + size.y - sideways_h), vec2(size.y, sideways_h))
        } else {
            Rect::from_min_size(pos2(x, origin.y), size)
        };
        tile(p, r, t, style, TileOpts { outline: called.then_some(CLAIM), dim: false });
        x += r.width() + 1.0;
    }
    x - origin.x
}

fn melds_all(p: &Painter, lay: &Layout, g: &GameState) {
    let size = lay.small;
    // ours: right of hand, aligned to the bottom of the hand row
    let hand_r = lay.hand_tile_rect(g.hand.len(), g.hand.len());
    let mut x = hand_r.right() + lay.gap * 1.5;
    let y = hand_r.bottom() - size.y;
    for m in g.players[0].melds.iter().rev() {
        let w = meld_tiles(p, pos2(x, y), size, m, lay.style);
        x += w + lay.gap * 0.6;
    }
    // opponents: toimen's to the left of their hand row, side players' below/above their columns
    for seat in 1..4u8 {
        let pl = &g.players[seat as usize];
        if pl.melds.is_empty() {
            continue;
        }
        let (mut x, y) = match seat {
            2 => (lay.center.x - lay.back().x * 13.0 / 2.0 - lay.back().x * 2.0 - lay.gap, lay.top_hand_y()),
            1 => (lay.side_hand_x(1) - size.y * 0.5, lay.side_hand_y1() + lay.gap * 1.5),
            _ => (lay.side_hand_x(3) - size.y * 0.5, lay.side_hand_y0() - lay.back().x * 1.5 - lay.gap * 1.5 - size.y),
        };
        if seat == 2 {
            // grow leftwards
            for m in &pl.melds {
                let w = size.x * m.tiles.len() as f32 + size.y * 0.3;
                x -= w + lay.gap * 0.6;
                meld_tiles(p, pos2(x, y), size, m, lay.style);
            }
        } else {
            for m in &pl.melds {
                let w = meld_tiles(p, pos2(x, y), size, m, lay.style);
                x += w + lay.gap * 0.6;
            }
        }
    }
}

fn opponent_hands(p: &Painter, lay: &Layout, g: &GameState) {
    let s = lay.back();
    for seat in 1..4u8 {
        if seat as usize >= g.player_count {
            continue;
        }
        let n = g.players[seat as usize].concealed.min(14);
        match seat {
            2 => {
                let x0 = lay.center.x - s.x * 13.0 / 2.0;
                let y = lay.top_hand_y();
                for i in 0..n {
                    // toimen's tiles run right-to-left from their point of view; the 14th sits apart on our left
                    let x = if i == 13 { x0 - s.x * 1.4 } else { x0 + s.x * (12 - i) as f32 };
                    tile(p, Rect::from_min_size(pos2(x, y), s), None, lay.style, TileOpts::default());
                }
            }
            1 => {
                let x = lay.side_hand_x(1);
                let y0 = lay.side_hand_y0();
                for i in 0..n {
                    let y = if i == 13 { y0 - s.x * 1.4 } else { y0 + s.x * (12 - i) as f32 };
                    tile(p, Rect::from_min_size(pos2(x, y), vec2(s.y, s.x)), None, lay.style, TileOpts::default());
                }
            }
            _ => {
                let x = lay.side_hand_x(3);
                let y0 = lay.side_hand_y0();
                for i in 0..n {
                    let y = if i == 13 { y0 + s.x * 13.4 } else { y0 + s.x * i as f32 };
                    tile(p, Rect::from_min_size(pos2(x, y), vec2(s.y, s.x)), None, lay.style, TileOpts::default());
                }
            }
        }
    }
}

/// Round result overlay. Returns nothing; caller decides when to dismiss.
pub fn result_overlay(p: &Painter, lay: &Layout, g: &GameState) {
    let Some(res) = &g.last_result else { return };
    let w = (lay.rect.width() * 0.7).min(760.0);
    let h = (lay.rect.height() * 0.6).min(520.0);
    let r = Rect::from_center_size(lay.rect.center(), vec2(w, h));
    p.rect(r, CornerRadius::same(10), Color32::from_rgba_unmultiplied(12, 30, 20, 235), Stroke::new(1.5, CURSOR), StrokeKind::Inside);
    let fs = 18.0;
    let mut y = r.top() + fs * 1.4;
    let line = |p: &Painter, y: &mut f32, s: String, col: Color32, size: f32| {
        p.text(pos2(r.left() + fs, *y), Align2::LEFT_CENTER, s, FontId::proportional(size), col);
        *y += size * 1.4;
    };
    // score rows: name | score | delta | note, in columns
    let score_row = |p: &Painter, y: &mut f32, name: String, score: i32, delta: i32, note: &str| {
        let col = if delta > 0 { LEGAL } else if delta < 0 { CLAIM } else { TEXT };
        let x = r.left() + fs;
        p.text(pos2(x, *y), Align2::LEFT_CENTER, name, FontId::proportional(fs), col);
        p.text(pos2(x + fs * 14.0, *y), Align2::RIGHT_CENTER, score.to_string(), FontId::monospace(fs), col);
        p.text(pos2(x + fs * 19.0, *y), Align2::RIGHT_CENTER, format!("{delta:+}"), FontId::monospace(fs), col);
        p.text(pos2(x + fs * 20.0, *y), Align2::LEFT_CENTER, note, FontId::proportional(fs), col);
        *y += fs * 1.4;
    };
    let name = |seat: u8| -> String {
        let n = &g.players[seat as usize].name;
        if n.is_empty() { format!("seat{seat}") } else { n.clone() }
    };
    match res {
        RoundResult::Agari(a) => {
            let kind = if a.who == a.from_who { "ツモ" } else { "ロン" };
            let title = if a.who == a.from_who {
                format!("{} {kind}", name(a.who))
            } else {
                format!("{} {kind} ← {}", name(a.who), name(a.from_who))
            };
            line(p, &mut y, title, CURSOR, fs * 1.3);
            // hand
            let size = lay.small;
            let mut x = r.left() + fs;
            for t in &a.hand {
                tile(p, Rect::from_min_size(pos2(x, y - size.y / 2.0), size), Some(*t), lay.style, TileOpts::default());
                x += size.x + 1.0;
            }
            for m in a.melds.iter().map(|m| crate::meld::decode(*m)) {
                x += lay.gap;
                x += meld_tiles(p, pos2(x, y - size.y / 2.0), size, &m, lay.style);
            }
            if let Some(m) = a.machi {
                x += lay.gap;
                tile(p, Rect::from_min_size(pos2(x, y - size.y / 2.0), size), Some(m), lay.style, TileOpts { outline: Some(CLAIM), ..Default::default() });
            }
            y += size.y * 0.8 + fs;
            let mut yaku_line = String::new();
            for (id, han) in &a.yaku {
                yaku_line.push_str(&format!("{} {}翻   ", names::yaku(*id), han));
            }
            for id in &a.yakuman {
                yaku_line.push_str(&format!("{} 役満   ", names::yaku(*id)));
            }
            line(p, &mut y, yaku_line, TEXT, fs * 0.95);
            let han: u32 = a.yaku.iter().map(|(_, h)| h).sum();
            let (fu, pts, lim) = a.ten;
            let lim_s = names::limit(lim);
            line(p, &mut y, format!("{fu}符 {han}翻  {lim_s}  {pts}点"), TEXT, fs);
            if !a.dora.is_empty() || !a.ura.is_empty() {
                let d: Vec<String> = a.dora.iter().map(|t| t.short()).collect();
                let u: Vec<String> = a.ura.iter().map(|t| t.short()).collect();
                line(p, &mut y, format!("ドラ表示 {}   裏 {}", d.join(" "), u.join(" ")), TEXT_DIM, fs * 0.9);
            }
            y += fs * 0.4;
            for seat in 0..4u8 {
                if seat as usize >= g.player_count {
                    continue;
                }
                let (s, d) = a.sc[seat as usize];
                score_row(p, &mut y, name(seat), (s + d) * 100, d * 100, "");
            }
        }
        RoundResult::Ryuukyoku(rk) => {
            line(p, &mut y, names::ryuukyoku(rk.kind.as_deref()).to_string(), CURSOR, fs * 1.3);
            let size = lay.small;
            for seat in 0..4u8 {
                if seat as usize >= g.player_count {
                    continue;
                }
                let (s, d) = rk.sc[seat as usize];
                let tenpai = rk.hands[seat as usize].is_some();
                score_row(p, &mut y, name(seat), (s + d) * 100, d * 100, if tenpai { "テンパイ" } else { "ノーテン" });
                if let Some(hand) = &rk.hands[seat as usize] {
                    let mut x = r.left() + fs * 2.0;
                    for t in hand {
                        tile(p, Rect::from_min_size(pos2(x, y - size.y / 2.0), size), Some(*t), lay.style, TileOpts::default());
                        x += size.x + 1.0;
                    }
                    y += size.y + fs * 0.3;
                }
            }
        }
    }
    if let Some(fin) = &g.final_scores {
        y += fs * 0.5;
        line(p, &mut y, "終局".to_string(), CURSOR, fs * 1.2);
        let mut order: Vec<(usize, &(i32, f32))> = fin.iter().enumerate().collect();
        order.sort_by(|a, b| b.1.1.partial_cmp(&a.1.1).unwrap_or(std::cmp::Ordering::Equal));
        for (rank, (seat, (score, uma))) in order.iter().enumerate() {
            let x = r.left() + fs;
            p.text(pos2(x, y), Align2::LEFT_CENTER, format!("{}位  {}", rank + 1, name(*seat as u8)), FontId::proportional(fs), TEXT);
            p.text(pos2(x + fs * 14.0, y), Align2::RIGHT_CENTER, (score * 100).to_string(), FontId::monospace(fs), TEXT);
            p.text(pos2(x + fs * 19.0, y), Align2::RIGHT_CENTER, format!("{uma:+.1}"), FontId::monospace(fs), if *uma >= 0.0 { LEGAL } else { CLAIM });
            y += fs * 1.4;
        }
    }
    p.text(
        pos2(r.center().x, r.bottom() - fs),
        Align2::CENTER_CENTER,
        if g.phase == Phase::GameOver { "Enter: ロビーへ" } else { "Enter: 次局へ" },
        FontId::proportional(fs * 0.9),
        TEXT_DIM,
    );
}
