//! Painting of tiles and the table. Every seat is drawn in its own frame so opponents' tiles
//! face them, riichi tiles lie sideways, and called tiles are turned.

use super::canvas::{Canvas, Rot, upright_rect};
use super::face::{self, TileStyle};
use crate::clock::{Clock, Tick};
use crate::game::{DiscardBlock, GameState, PendingKind, Phase, RoundResult};
use crate::hand;
use crate::meld::{Meld, MeldKind};
use crate::names;
use crate::tile::{Tile, wind_glyph};
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use std::sync::atomic::{AtomicU32, Ordering};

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
pub const CURSOR: Color32 = Color32::from_rgb(0xff, 0xd7, 0x3a);
pub const LEGAL: Color32 = Color32::from_rgb(0x6c, 0xf0, 0x8a);
pub const CLAIM: Color32 = Color32::from_rgb(0xff, 0x8c, 0x3a);
pub const TEXT: Color32 = Color32::from_rgb(0xf0, 0xf0, 0xea);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xb0, 0xc8, 0xb8);
pub const PANEL: Color32 = Color32::from_rgba_premultiplied(8, 22, 15, 225);

/// Text size multiplier, in per mille so it can live in an atomic. Every label on the
/// table goes through `fp`/`fm`, so one setting moves all of them.
static TEXT_SCALE: AtomicU32 = AtomicU32::new(1000);

pub fn set_text_scale(scale: f32) {
    TEXT_SCALE.store((scale.clamp(0.5, 3.0) * 1000.0) as u32, Ordering::Relaxed);
}

pub fn text_scale() -> f32 {
    TEXT_SCALE.load(Ordering::Relaxed) as f32 / 1000.0
}

pub fn fp(size: f32) -> FontId {
    FontId::proportional(size * text_scale())
}

pub fn fm(size: f32) -> FontId {
    FontId::monospace(size * text_scale())
}

/// A font that will not overflow `max_w`, shrunk from `size` only as far as needed. The
/// glossed text is what gets measured, since that is what will be drawn.
fn fit(p: &Painter, s: &str, mut font: FontId, max_w: f32) -> FontId {
    let w = p.layout_no_wrap(names::g(s), font.clone(), TEXT).size().x;
    if w > max_w && w > 0.0 {
        // A window caught mid-resize can leave no room at all, or less than none; a font
        // size of zero or below panics in epaint, so shrink no further than unreadable.
        font.size = (font.size * max_w / w).max(MIN_FONT);
    }
    font
}

/// The smallest size `fit` will shrink a label to.
const MIN_FONT: f32 = 2.0;

/// A small filled badge whose box is measured from the text, so it holds together at any
/// text scale. The label is drawn as given, without the glossary.
fn badge(p: &Painter, center: Pos2, label: &str, size: f32, bg: Color32) {
    let galley = p.layout_no_wrap(label.to_string(), fp(size), TEXT);
    let r = Rect::from_center_size(center, galley.size() + vec2(8.0, 4.0));
    p.rect(r, CornerRadius::same(4), bg, Stroke::NONE, StrokeKind::Inside);
    p.galley(r.center() - galley.size() * 0.5, galley, TEXT);
}

/// Draw a label, with the English glossary laid over it.
pub fn gt(p: &Painter, pos: Pos2, anchor: Align2, text: impl ToString, font: FontId, color: Color32) -> Rect {
    p.text(pos, anchor, names::g(&text.to_string()), font, color)
}

#[derive(Copy, Clone, Default)]
pub struct TileOpts {
    pub outline: Option<Color32>,
    pub dim: bool,
    pub rot: Rot,
}

/// Draw a tile (face-down if `tile` is None) so that it fills `rect` after rotation.
pub fn tile(p: &Painter, rect: Rect, tile: Option<Tile>, style: TileStyle, opts: TileOpts) {
    let up = upright_rect(rect, opts.rot);
    let radius = (up.width() * 0.12).clamp(2.0, 8.0);
    let mut cv = Canvas::new();
    match tile {
        None => {
            cv.rect(up, radius, BACK, Stroke::new(1.0, BORDER));
            cv.rect_stroke(up.shrink(up.width() * 0.18), radius, Stroke::new(1.0, FELT_DARK), StrokeKind::Inside);
        }
        Some(t) => {
            let fill = if opts.dim { IVORY_DIM } else { IVORY };
            cv.rect(up, radius, fill, Stroke::new(1.0, BORDER));
            if let Some(c) = opts.outline {
                cv.rect_stroke(up.expand(1.5), radius, Stroke::new(2.5, c), StrokeKind::Outside);
            }
            face::paint(&mut cv, p.ctx(), up, t, style, opts.dim);
        }
    }
    cv.finish(p, opts.rot, rect.center());
}

/// A seat's coordinate frame: `x` runs to the player's right, `y` toward the player.
#[derive(Copy, Clone)]
pub struct Frame {
    pub origin: Pos2,
    pub ex: Vec2,
    pub ey: Vec2,
    pub rot: Rot,
}

impl Frame {
    pub fn point(&self, x: f32, y: f32) -> Pos2 {
        self.origin + self.ex * x + self.ey * y
    }

    pub fn rect(&self, local: Rect) -> Rect {
        Rect::from_two_pos(self.point(local.min.x, local.min.y), self.point(local.max.x, local.max.y))
    }

    /// Rotation for a tile lying sideways relative to this player (riichi / called tile).
    pub fn sideways(&self) -> Rot {
        self.rot.plus(Rot::R270)
    }
}

pub struct Layout {
    pub rect: Rect,
    pub center: Pos2,
    pub hand: Vec2,
    pub disc: Vec2,
    pub small: Vec2,
    pub center_box: Rect,
    pub gap: f32,
    pub style: TileStyle,
    pub panel_width: f32,
}

impl Layout {
    pub fn new(rect: Rect, style: TileStyle) -> Layout {
        let unit = (rect.height() / 12.0).min(rect.width() / 20.0).clamp(28.0, 120.0);
        let hand = vec2(unit * 0.72, unit);
        let disc = vec2(unit * 0.72 * 0.62, unit * 0.62);
        let small = vec2(unit * 0.72 * 0.52, unit * 0.52);
        let gap = unit * 0.25;
        let center = pos2(rect.center().x, rect.center().y - unit * 0.45);
        let cb = Rect::from_center_size(center, vec2(disc.x * 6.0 + gap * 2.0, disc.y * 6.0 + gap * 2.0));
        Layout { rect, center, hand, disc, small, center_box: cb, gap, style, panel_width: (rect.width() * 0.26).clamp(300.0, 460.0) }
    }

    pub fn back(&self) -> Vec2 {
        self.small * 0.85
    }

    /// Pond origin (local top-left) and axes for each relative seat.
    pub fn frame(&self, seat: u8) -> Frame {
        let cb = self.center_box;
        let g = self.gap;
        match seat {
            0 => Frame { origin: pos2(cb.left() + g, cb.bottom() + g * 0.5), ex: vec2(1.0, 0.0), ey: vec2(0.0, 1.0), rot: Rot::R0 },
            1 => Frame { origin: pos2(cb.right() + g * 0.5, cb.bottom() - g), ex: vec2(0.0, -1.0), ey: vec2(1.0, 0.0), rot: Rot::R270 },
            2 => Frame { origin: pos2(cb.right() - g, cb.top() - g * 0.5), ex: vec2(-1.0, 0.0), ey: vec2(0.0, -1.0), rot: Rot::R180 },
            _ => Frame { origin: pos2(cb.left() - g * 0.5, cb.top() + g), ex: vec2(0.0, 1.0), ey: vec2(-1.0, 0.0), rot: Rot::R90 },
        }
    }

    /// Local y where an opponent's hand row starts (beyond three rows of pond).
    pub fn hand_row_y(&self) -> f32 {
        self.disc.y * 3.0 + self.gap * 1.2
    }

    /// Local x of the first tile of an opponent's 13-tile hand, centred on the pond.
    pub fn hand_row_x0(&self) -> f32 {
        self.disc.x * 3.0 - self.back().x * 13.0 / 2.0
    }

    /// Rect of the i-th tile of our hand (`drawn` slot is index == hand_len).
    pub fn hand_tile_rect(&self, i: usize, hand_len: usize) -> Rect {
        let total_w = self.hand.x * hand_len as f32 + self.hand.x * 1.4;
        let x0 = self.center.x - total_w / 2.0;
        let y = self.rect.bottom() - self.hand.y - self.gap * 3.2;
        let x = if i >= hand_len { x0 + self.hand.x * (hand_len as f32 + 0.4) } else { x0 + self.hand.x * i as f32 };
        Rect::from_min_size(pos2(x, y), self.hand)
    }
}

/// One row of the call menu: the meld it would build, drawn as tiles.
#[derive(Clone, Debug, Default)]
pub struct MeldRow {
    /// What the call is called, e.g. "チー".
    pub label: String,
    /// The resulting meld in ascending order; the flag marks the claimed tile.
    pub tiles: Vec<(Tile, bool)>,
    /// Result of making this call, e.g. "→ テンパイ".
    pub note: String,
}

/// A button above the hand for something on offer, as the official client shows them.
#[derive(Clone, Debug)]
pub struct OfferButton {
    /// "ロン", "チー", …
    pub label: &'static str,
    /// The keys that do it, e.g. "o / y".
    pub keys: String,
    /// A win: drawn in red so it cannot be missed.
    pub win: bool,
    /// Under way (riichi, while its discard is being chosen).
    pub active: bool,
    /// Letting the tile go: drawn quieter than the calls.
    pub quiet: bool,
}

/// How one of our discards compared with the fastest discard we had, judged on what we
/// could see when we made it.
#[derive(Clone, Debug)]
pub struct CutReview {
    /// Which of our discards this was in the hand, from one: the 巡目.
    pub turn: usize,
    pub tile: Tile,
    pub ours: hand::Cut,
    pub ours_leave: Leave,
    /// Every kind that was as fast as the fastest.
    pub best: Vec<u8>,
    pub best_cut: hand::Cut,
    /// Hand analysis after discarding `best[0]`.
    pub best_leave: Leave,
}

/// A discard's special form, if it determines shanten, and improving draws with unseen counts.
/// Counts sum to ukeire.
#[derive(Clone, Debug, Default)]
pub struct Leave {
    pub form: Option<&'static str>,
    pub draws: Vec<(u8, u8)>,
}

impl CutReview {
    pub fn ok(&self) -> bool {
        self.ours.as_fast_as(&self.best_cut)
    }
}

/// Discard reviews for the top-left panel: this hand's, and a running count for the game.
#[derive(Default)]
pub struct Efficiency {
    pub hand: Vec<CutReview>,
    /// Fastest discards made, out of discards reviewed, over the whole game.
    pub game: (u32, u32),
}

/// One wait for the info panel.
pub struct WaitInfo {
    pub kind: u8,
    pub remaining: u8,
    pub summary: String,
}

/// Contents of the top-right information panel, computed by the app.
#[derive(Default)]
pub struct Info {
    pub title: String,
    pub title_color: Option<Color32>,
    pub waits: Vec<WaitInfo>,
    pub lines: Vec<(String, Color32)>,
}

pub struct View<'a> {
    pub game: &'a GameState,
    pub sel: (usize, usize),
    pub sel_drawn: bool,
    /// A call menu is open, so the hand cursor is not the active selection.
    pub menu_open: bool,
    /// Our tiles the highlighted menu entry would use.
    pub menu_consumed: &'a [Tile],
    pub split_labels: (&'a str, &'a str),
    pub riichi_mode: bool,
    pub legal: &'a [Tile],
    /// Thinking time for the decision in front of us, if there is one.
    pub clock: Option<(&'a Clock, Tick)>,
    /// Per hand slot (index == hand_len for the drawn tile): discarding it leaves a furiten tenpai.
    pub furiten_warn: &'a [bool],
    pub furiten_now: bool,
    pub info: &'a Info,
    /// What we could do besides discarding, as buttons above the hand.
    pub offers: &'a [OfferButton],
    pub efficiency: &'a Efficiency,
}

pub fn table(p: &Painter, lay: &Layout, v: &View) {
    let g = v.game;
    p.rect_filled(lay.rect, 0.0, FELT);
    ponds(p, lay, g);
    center_box(p, lay, g);
    opponent_hands(p, lay, g);
    melds_all(p, lay, g);
    seats(p, lay, g);
    our_hand(p, lay, v);
    furiten_badge(p, lay, v);
    info_panel(p, lay, v.info);

    if let Some((c, t)) = v.clock {
        clock_box(p, lay, v, c, &t);
    }
    offer_bar(p, lay, v);
    efficiency_panel(p, lay, v.efficiency);
}

fn shanten_label(s: i8) -> String {
    match s {
        ..=-1 => "和了".into(),
        0 => "テンパイ".into(),
        n => format!("{n}向聴"),
    }
}

/// Improving draws with unseen counts, a label, and a display colour.
type DrawGroup<'a> = (&'a str, Vec<(u8, u8)>, Color32);

/// Left side, under the left player's name: how our last discard compared with the fastest
/// one, what the fastest was, and this hand's earlier misses. Written after the discard is
/// made, from what we could see then.
fn efficiency_panel(p: &Painter, lay: &Layout, e: &Efficiency) {
    let Some(last) = e.hand.last() else { return };
    // on-screen size, like the info panel
    let fs = 15.0 * text_scale();
    let ts = lay.small * 0.8;
    let pad = fs * 0.8;
    let font = FontId::proportional(fs);
    let small = FontId::proportional(fs * 0.85);
    let width = |s: &str, f: &FontId| p.layout_no_wrap(names::g(s), f.clone(), TEXT).size().x;

    let hand_ok = e.hand.iter().filter(|r| r.ok()).count();
    let title = "牌効率";
    let tally = format!("この局 {hand_ok}/{}   通算 {}/{}", e.hand.len(), e.game.0, e.game.1);
    let verdict = if last.ok() {
        ("最善".to_string(), LEGAL)
    } else if last.ours.shanten > last.best_cut.shanten {
        ("向聴戻し".to_string(), CLAIM)
    } else {
        (format!("受け入れ -{}枚", last.best_cut.ukeire - last.ours.ukeire), CLAIM)
    };
    let head = format!("{}巡目", last.turn);
    let detail = |c: &hand::Cut, l: &Leave| {
        let form = l.form.map(|f| format!(" {f}")).unwrap_or_default();
        format!("{}{form}  {}枚", shanten_label(c.shanten), c.ukeire)
    };
    let ours = detail(&last.ours, &last.ours_leave);
    let best_text = detail(&last.best_cut, &last.best_leave);
    let misses: Vec<String> = e.hand[..e.hand.len() - 1]
        .iter()
        .filter(|r| !r.ok())
        .map(|r| format!("{}巡目 {}→{}", r.turn, r.tile.short(), crate::tile::short_of_kind(r.best[0], false)))
        .collect();
    let misses = if misses.is_empty() { None } else { Some(format!("ミス  {}", misses.join("  "))) };

    let label_w = width("打牌", &font).max(width("最善", &font)) + fs * 0.6;
    let best_tiles = last.best.len().min(5) as f32;
    let row_w = |n: f32, text: &str| label_w + n * (ts.x + 2.0) + fs * 0.6 + width(text, &font);
    let mut w = width(title, &FontId::proportional(fs * 1.1))
        .max(width(&tally, &small))
        .max(width(&head, &font) + fs + width(&verdict.0, &font))
        .max(row_w(1.0, &ours));
    // Unseen counts are independent of the discard. Each cut's ukeire is the shared sum
    // plus its exclusive sum; the ukeire deficit is the difference between exclusive sums.
    let takes = |l: &Leave, k: u8| l.draws.iter().any(|&(x, _)| x == k);
    let split = |a: &Leave, b: &Leave, both: bool| -> Vec<(u8, u8)> {
        a.draws.iter().copied().filter(|&(k, _)| takes(b, k) == both).collect()
    };
    let groups: Vec<DrawGroup> = if last.ok() {
        Vec::new()
    } else {
        let (o, b) = (&last.ours_leave, &last.best_leave);
        vec![("打牌だけ", split(o, b, false), CLAIM), ("最善だけ", split(b, o, false), LEGAL), ("共通", split(b, o, true), TEXT_DIM)]
    };
    let group_head = |g: &DrawGroup| format!("{}  {}枚", g.0, g.1.iter().map(|&(_, n)| n as u32).sum::<u32>());
    let chip_w = ts.x + 2.0 + width("×4", &small) + fs * 0.5;
    let drow = ts.y + fs * 0.3;
    let indent = fs;
    if !last.ok() {
        w = w.max(row_w(best_tiles, &best_text));
    }
    for g in &groups {
        w = w.max(width(&group_head(g), &small)).max(indent + g.1.len().min(8) as f32 * chip_w);
    }
    // Keep the panel below the top and left players' names and beside the left player's hand.
    // Shrink miss text and wrap draws to fit the available width.
    let fr = lay.frame(3);
    let bh = lay.back();
    let top = fr.point(lay.hand_row_x0() - bh.x * 0.5, lay.hand_row_y()).y;
    let right = fr.point(0.0, lay.hand_row_y() + bh.y).x - lay.gap;
    let space = right - lay.rect.left() - lay.gap;
    // too small a window to say anything legible: better nothing than a crushed box
    if space < pad * 2.0 + label_w + ts.x * 2.0 + fs * 6.0 {
        return;
    }
    w = (w + pad * 2.0).min(space);
    let line = fs * 1.5;
    let row = ts.y.max(line) + fs * 0.3;
    let per_line = ((w - pad * 2.0 - indent) / chip_w).floor().max(1.0) as usize;
    let lines_of = |n: usize| n.div_ceil(per_line) as f32;
    let h = pad * 2.0
        + line * (3 + groups.len()) as f32
        + row * if last.ok() { 1.0 } else { 2.0 }
        + if misses.is_some() { line } else { 0.0 };
    // Keep draw lists above the player's hand: hide shared draws first, then all draws.
    // Retain group sums when draws are hidden.
    let floor = lay.hand_tile_rect(0, 13).top() - lay.gap;
    let chips = |upto: usize| groups.iter().take(upto).map(|g| drow * lines_of(g.1.len())).sum::<f32>();
    let with_chips = [3, 2, 0].into_iter().find(|&n| top + h + chips(n) <= floor).unwrap_or(0);
    let h = h + chips(with_chips);
    let r = Rect::from_min_size(pos2(lay.rect.left() + lay.gap, top), vec2(w, h));
    let edge = if last.ok() { Color32::from_white_alpha(30) } else { CLAIM };
    p.rect(r, CornerRadius::same(8), PANEL, Stroke::new(1.0, edge), StrokeKind::Inside);

    let x = r.left() + pad;
    let room = r.width() - pad * 2.0;
    let mut y = r.top() + pad + line * 0.5;
    gt(p, pos2(x, y), Align2::LEFT_CENTER, title, FontId::proportional(fs * 1.1), CURSOR);
    y += line;
    let head_r = gt(p, pos2(x, y), Align2::LEFT_CENTER, &head, font.clone(), TEXT);
    gt(p, pos2(head_r.right() + fs, y), Align2::LEFT_CENTER, &verdict.0, font.clone(), verdict.1);
    y += line * 0.5 + row * 0.5;

    let tiles_row = |y: f32, label: &str, tiles: &[Tile], text: &str, color: Color32| {
        gt(p, pos2(x, y), Align2::LEFT_CENTER, label, font.clone(), TEXT_DIM);
        let mut tx = x + label_w;
        for t in tiles {
            tile(p, Rect::from_min_size(pos2(tx, y - ts.y / 2.0), ts), Some(*t), lay.style, TileOpts::default());
            tx += ts.x + 2.0;
        }
        let rest = r.right() - pad - (tx + fs * 0.6);
        gt(p, pos2(tx + fs * 0.6, y), Align2::LEFT_CENTER, text, fit(p, text, font.clone(), rest), color);
    };
    tiles_row(y, "打牌", &[last.tile], &ours, if last.ok() { TEXT } else { CLAIM });
    if !last.ok() {
        y += row;
        let best: Vec<Tile> = last.best.iter().take(5).map(|k| Tile(k * 4 + 1)).collect();
        tiles_row(y, "最善", &best, &best_text, LEGAL);
    }
    y += row * 0.5 + line * 0.5;
    for (i, g) in groups.iter().enumerate() {
        let head = group_head(g);
        gt(p, pos2(x, y), Align2::LEFT_CENTER, &head, fit(p, &head, small.clone(), room), g.2);
        y += line * 0.5;
        if i < with_chips {
            for (j, &(k, n)) in g.1.iter().enumerate() {
                let cx = x + indent + (j % per_line) as f32 * chip_w;
                let cy = y + drow * ((j / per_line) as f32 + 0.5);
                // Exhausted improving kinds remain visible with zero counts.
                let dead = n == 0;
                let opts = TileOpts { dim: dead, ..Default::default() };
                tile(p, Rect::from_min_size(pos2(cx, cy - ts.y / 2.0), ts), Some(Tile(k * 4 + 1)), lay.style, opts);
                let color = if dead { TEXT_DIM.gamma_multiply(0.6) } else { g.2 };
                p.text(pos2(cx + ts.x + 2.0, cy), Align2::LEFT_CENTER, format!("×{n}"), small.clone(), color);
            }
            y += drow * lines_of(g.1.len());
        }
        y += line * 0.5;
    }
    if let Some(m) = misses {
        gt(p, pos2(x, y), Align2::LEFT_CENTER, &m, fit(p, &m, small.clone(), room), TEXT_DIM);
        y += line;
    }
    gt(p, pos2(x, y), Align2::LEFT_CENTER, &tally, fit(p, &tally, small, room), TEXT_DIM);
}

/// The calls, wins and declarations on offer, as a row of large buttons ending at the right
/// edge of the hand, high enough to clear the selection marks and furiten badges above it.
fn offer_bar(p: &Painter, lay: &Layout, v: &View) {
    if v.offers.is_empty() {
        return;
    }
    let fs = (lay.hand.y * 0.34).max(16.0) * text_scale();
    let small = fs * 0.42;
    let pad = fs * 0.35;
    let gap = fs * 0.3;
    // each button: the Japanese large, then the English and the keys on one line beneath
    let sizes: Vec<Vec2> = v
        .offers
        .iter()
        .map(|b| {
            let big = p.layout_no_wrap(b.label.to_string(), FontId::proportional(fs), TEXT).size().x;
            let en = names::gloss(b.label).map(|s| p.layout_no_wrap(s.to_string(), FontId::proportional(small), TEXT).size().x + small).unwrap_or(0.0);
            let keys = p.layout_no_wrap(b.keys.clone(), FontId::monospace(small), TEXT).size().x;
            vec2(big.max(en + keys) + pad * 2.0, fs * 1.15 + small * 1.3 + pad * 1.4)
        })
        .collect();
    let w: f32 = sizes.iter().map(|s| s.x).sum::<f32>() + gap * (sizes.len() - 1) as f32;
    let h = sizes.iter().map(|s| s.y).fold(0.0, f32::max);
    let n = v.game.hand.len();
    let hand = lay.hand_tile_rect(n, n);
    let left = (hand.right() - w).max(lay.rect.left() + lay.gap);
    let top = hand.top() - lay.gap * 3.0 - h;
    let mut x = left;
    for (b, size) in v.offers.iter().zip(sizes) {
        let r = Rect::from_min_size(pos2(x, top + h - size.y), size);
        let (fill, edge, ink) = if b.active {
            (CURSOR, CURSOR, BORDER)
        } else if b.win {
            (Color32::from_rgb(0xb0, 0x1e, 0x1e), Color32::from_rgb(0xff, 0x9a, 0x7a), TEXT)
        } else if b.quiet {
            (PANEL, Color32::from_white_alpha(60), TEXT_DIM)
        } else {
            (PANEL, CURSOR, TEXT)
        };
        p.rect(r, CornerRadius::same(8), fill, Stroke::new(2.0, edge), StrokeKind::Inside);
        p.text(pos2(r.center().x, r.top() + pad * 0.7 + fs * 0.58), Align2::CENTER_CENTER, b.label, FontId::proportional(fs), ink);
        let foot = r.bottom() - pad * 0.7 - small * 0.6;
        let sub = if b.active { BORDER } else { TEXT_DIM };
        if let Some(en) = names::gloss(b.label) {
            p.text(pos2(r.left() + pad, foot), Align2::LEFT_CENTER, en, FontId::proportional(small), sub);
            p.text(pos2(r.right() - pad, foot), Align2::RIGHT_CENTER, &b.keys, FontId::monospace(small), if b.active { BORDER } else { CURSOR });
        } else {
            p.text(pos2(r.center().x, foot), Align2::CENTER_CENTER, &b.keys, FontId::monospace(small), if b.active { BORDER } else { CURSOR });
        }
        x += size.x + gap;
    }
}

/// How long past the clock we let you sit before warning that the server is about to
/// hang up. Measured against the COM tables it drops you somewhere after 50 s of silence.
const DROP_WARN_SECS: u64 = 25;

/// Thinking-time box beside the hand: seconds left, the per-turn allowance draining,
/// and below it the bank for this hand, which only moves once the allowance is gone.
fn clock_box(p: &Painter, lay: &Layout, v: &View, c: &Clock, t: &Tick) {
    let fs = (lay.hand.y * 0.23).max(11.0);
    let big = lay.hand.y * 0.62;
    let bar_h = (lay.hand.y * 0.1).max(5.0);
    let pad = lay.gap * 0.6;
    // wide enough for the labels, which grow with the text scale and the glossary
    let label = |s: &str| p.layout_no_wrap(names::g(s), fp(fs), TEXT).size().x;
    let w = (lay.hand.x * 3.4).max(label("手番 0秒") + pad * 2.0).max(label("持ち時間") + label("00秒") + pad * 3.0);
    // big number, gap, turn bar + its label, bank label, bank bar
    let h = pad * 2.0 + big + fs * 0.9 + bar_h + fs * 0.35 + fs * 1.25 + fs * 1.2 + bar_h;

    let n = v.game.hand.len();
    let hand = lay.hand_tile_rect(n, n);
    let left = (lay.rect.right() - lay.gap - w).max(hand.right() + lay.gap * 0.5);
    if left + w > lay.rect.right() {
        return;
    }
    let r = Rect::from_min_size(pos2(left, hand.bottom() - h), vec2(w, h));
    let hot = if t.expired() {
        RED
    } else if t.in_bank() {
        CLAIM
    } else {
        CURSOR
    };
    let edge = if t.expired() { RED } else { Color32::from_white_alpha(30) };
    p.rect(r, CornerRadius::same(8), PANEL, Stroke::new(1.0, edge), StrokeKind::Inside);

    let mut y = r.top() + pad;
    if t.expired() {
        let over = t.over.as_secs();
        gt(p,
            pos2(r.center().x, y + big * 0.5),
            Align2::CENTER_CENTER,
            format!("+{over}"),
            fm(big * 0.8),
            RED,
        );
        let note = if over >= DROP_WARN_SECS { "切断されます" } else { "時間切れ" };
        gt(p,pos2(r.center().x, y + big + fs * 0.4), Align2::CENTER_CENTER, note, fp(fs), RED);
    } else {
        gt(p,
            pos2(r.center().x, y + big * 0.5),
            Align2::CENTER_CENTER,
            t.shown.to_string(),
            fm(big),
            if t.in_bank() { hot } else { TEXT },
        );
    }
    y += big + fs * 0.9;

    // per-turn allowance
    let track = Rect::from_min_size(pos2(r.left() + pad, y), vec2(w - pad * 2.0, bar_h));
    p.rect_filled(track, CornerRadius::same(2), Color32::from_black_alpha(90));
    if t.base_frac > 0.0 {
        let fill = Rect::from_min_size(track.min, vec2(track.width() * t.base_frac, bar_h));
        p.rect_filled(fill, CornerRadius::same(2), CURSOR);
    }
    y += bar_h + fs * 0.35;
    gt(p,pos2(r.left() + pad, y), Align2::LEFT_TOP, format!("手番 {}秒", c.base.as_secs()), fp(fs), TEXT_DIM);
    y += fs * 1.25;

    // bank, shared across the hand
    let secs = t.bank_left.as_secs();
    let label = if t.in_bank() { hot } else { TEXT_DIM };
    gt(p,pos2(r.left() + pad, y), Align2::LEFT_TOP, "持ち時間", fp(fs), label);
    gt(p,pos2(r.right() - pad, y), Align2::RIGHT_TOP, format!("{secs}秒"), fp(fs), label);
    y += fs * 1.2;
    // Three bands: what is left, what this decision is eating, what earlier turns took.
    let track = Rect::from_min_size(pos2(r.left() + pad, y), vec2(w - pad * 2.0, bar_h));
    let full = c.bank_full.as_secs_f32().max(0.001);
    let band = |frac: f32, color: Color32| {
        if frac > 0.0 {
            p.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * frac.clamp(0.0, 1.0), bar_h)), CornerRadius::same(2), color);
        }
    };
    p.rect_filled(track, CornerRadius::same(2), Color32::from_rgba_unmultiplied(0xd6, 0x1c, 0x1c, 70));
    band(t.bank_was.as_secs_f32() / full, RED);
    band(t.bank_left.as_secs_f32() / full, if t.in_bank() { hot } else { LEGAL });
}

fn ponds(p: &Painter, lay: &Layout, g: &GameState) {
    let (dw, dh) = (lay.disc.x, lay.disc.y);
    for seat in 0..4u8 {
        let fr = lay.frame(seat);
        let claimed = match &g.pending {
            Some(pd) => match pd.kind {
                PendingKind::Claim { tile, from } if from == seat => Some(tile),
                _ => None,
            },
            None => None,
        };
        let discards = &g.players[seat as usize].discards;
        let mut x = 0.0f32;
        let mut row = 0usize;
        let mut in_row = 0usize;
        for (n, d) in discards.iter().enumerate() {
            if in_row == 6 && row < 2 {
                row += 1;
                in_row = 0;
                x = 0.0;
            }
            let last = n + 1 == discards.len();
            let outline = if Some(d.tile) == claimed && last {
                Some(CLAIM)
            } else if g.last_discard == Some((seat, n)) {
                Some(TEXT_DIM)
            } else {
                None
            };
            let (local, rot) = if d.riichi {
                (Rect::from_min_size(pos2(x, row as f32 * dh + (dh - dw)), vec2(dh, dw)), fr.sideways())
            } else {
                (Rect::from_min_size(pos2(x, row as f32 * dh), vec2(dw, dh)), fr.rot)
            };
            let r = fr.rect(local);
            tile(p, r, Some(d.tile), lay.style, TileOpts { outline, dim: d.called, rot });
            if d.tsumogiri {
                // small dot at the player's bottom-left corner of the tile
                let c = fr.point(local.min.x + 4.0, local.max.y - 4.0);
                p.circle_filled(c, 2.0, TEXT_DIM);
            }
            x += local.width() + 1.0;
            in_row += 1;
        }
    }
}

fn center_box(p: &Painter, lay: &Layout, g: &GameState) {
    let cb = lay.center_box;
    p.rect(cb, CornerRadius::same(6), FELT_DARK, Stroke::new(1.0, Color32::from_black_alpha(80)), StrokeKind::Inside);
    let fs = (lay.disc.y * 0.40).max(11.0);
    if g.phase == Phase::Lobby || g.phase == Phase::Queued {
        return;
    }
    let at = |f: f32| cb.top() + cb.height() * f;
    let room = cb.width() - fs;
    let title = format!("{}{}局  {}本場", wind_glyph(g.round_wind()), g.kyoku(), g.honba);
    gt(p,pos2(cb.center().x, at(0.24)), Align2::CENTER_CENTER, &title, fit(p, &title, fp(fs), room), TEXT);
    let sub = format!("残 {}   供託 {}", g.wall_remaining.max(0), g.riichi_sticks);
    gt(p,pos2(cb.center().x, at(0.36)), Align2::CENTER_CENTER, &sub, fit(p, &sub, fp(fs * 0.85), room), TEXT_DIM);

    // dead wall: seven stacks, indicators revealed on stacks 3..7
    let s = lay.small * 0.9;
    let n = 7usize;
    let x0 = cb.center().x - s.x * n as f32 / 2.0;
    let y = at(0.70) - s.y / 2.0;
    for i in 0..n {
        let base = Rect::from_min_size(pos2(x0 + s.x * i as f32, y + 4.0), s);
        tile(p, base, None, lay.style, TileOpts::default());
        let top = Rect::from_min_size(pos2(x0 + s.x * i as f32, y - 2.0), s);
        let face = if i >= 2 { g.dora_indicators.get(i - 2).copied() } else { None };
        tile(p, top, face, lay.style, TileOpts::default());
    }

    // scores with difference from us
    let ours = g.players[0].score;
    let mut order: Vec<(usize, i32)> = (0..g.player_count).map(|i| (i, g.players[i].score)).collect();
    order.sort_by(|a, b| b.1.cmp(&a.1));
    for seat in 0..4u8 {
        if seat as usize >= g.player_count {
            continue;
        }
        let pl = &g.players[seat as usize];
        let wind = wind_glyph(g.seat_wind(seat));
        let extra = if seat == 0 {
            let rank = order.iter().position(|(i, _)| *i == 0).unwrap_or(0) + 1;
            format!("{rank}位")
        } else {
            format!("{:+}", pl.score - ours)
        };
        let s = format!("{wind} {}  {extra}", pl.score);
        let col = if pl.riichi { CURSOR } else { TEXT };
        // the two side seats sit on their own rows: glossed labels are too wide to share one
        let (pos, align) = match seat {
            0 => (pos2(cb.center().x, at(0.91)), Align2::CENTER_CENTER),
            1 => (pos2(cb.right() - fs * 0.4, at(0.45)), Align2::RIGHT_CENTER),
            2 => (pos2(cb.center().x, at(0.09)), Align2::CENTER_CENTER),
            _ => (pos2(cb.left() + fs * 0.4, at(0.57)), Align2::LEFT_CENTER),
        };
        gt(p,pos, align, &s, fit(p, &s, fp(fs * 0.85), room), col);
    }
}

fn seats(p: &Painter, lay: &Layout, g: &GameState) {
    let fs = (lay.disc.y * 0.40).max(11.0);
    for seat in 0..4u8 {
        if seat as usize >= g.player_count {
            continue;
        }
        let pl = &g.players[seat as usize];
        let mut label = if pl.name.is_empty() { "-".to_string() } else { pl.name.clone() };
        if pl.dan > 0 || pl.rate > 0.0 {
            label = format!("{label}  {}  R{:.0}", names::dan(pl.dan), pl.rate);
        }
        if g.seat_wind(seat) == 0 && g.phase != Phase::Lobby {
            label = format!("親  {label}");
        }
        if !pl.connected {
            label.push_str("  (切断)");
        }
        if pl.riichi {
            label.push_str("  立直");
        }
        let fr = lay.frame(seat);
        let bh = lay.back();
        let hand_end_local = pos2(lay.hand_row_x0() + bh.x * 14.5, lay.hand_row_y() + bh.y);
        let (pos, align) = match seat {
            0 => (pos2(lay.hand_tile_rect(0, g.hand.len()).left(), lay.rect.bottom() - lay.gap * 1.6), Align2::LEFT_CENTER),
            1 => {
                let q = fr.point(lay.hand_row_x0() - bh.x * 0.5, lay.hand_row_y());
                (pos2(lay.rect.right() - lay.gap, q.y + lay.gap), Align2::RIGHT_TOP)
            }
            2 => {
                let q = fr.point(hand_end_local.x, hand_end_local.y);
                (pos2(q.x - lay.gap, q.y + bh.y * 0.5), Align2::RIGHT_CENTER)
            }
            _ => {
                let q = fr.point(lay.hand_row_x0() - bh.x * 0.5, lay.hand_row_y());
                (pos2(lay.rect.left() + lay.gap, q.y - lay.gap), Align2::LEFT_BOTTOM)
            }
        };
        let turn = g.turn == Some(seat) && g.phase == Phase::Playing;
        let col = if turn { CURSOR } else { TEXT };
        let label = if turn { format!("▶ {label}") } else { label };
        gt(p,pos, align, label, fp(fs), col);
    }
}

fn our_hand(p: &Painter, lay: &Layout, v: &View) {
    let g = v.game;
    let n = g.hand.len();
    let (lo, hi) = v.sel;
    let active = g.is_our_turn() && !v.menu_open;
    let group = active && !v.sel_drawn && hi - lo > 1;
    if group && lo < n {
        let a = lay.hand_tile_rect(lo, n);
        let b = lay.hand_tile_rect((hi - 1).min(n - 1), n);
        let band = Rect::from_min_max(pos2(a.left() - 3.0, a.top() - lay.gap * 0.8), pos2(b.right() + 3.0, a.bottom() + 3.0));
        p.rect(band, CornerRadius::same(6), Color32::from_rgba_unmultiplied(0xff, 0xd7, 0x3a, 60), Stroke::new(1.5, CURSOR), StrokeKind::Outside);
        let mid = super::split_point(lo, hi);
        let m = lay.hand_tile_rect(mid, n);
        let x = if mid >= n { b.right() + 1.5 } else { m.left() - (lay.hand.x - m.width()) / 2.0 };
        let top = band.top() - lay.gap * 0.9;
        let bottom = band.bottom() + lay.gap * 0.3;
        let mut y = top;
        while y < bottom {
            p.line_segment([pos2(x, y), pos2(x, (y + 5.0).min(bottom))], Stroke::new(2.0, CURSOR));
            y += 9.0;
        }
        let fs = (lay.hand.y * 0.26).max(12.0);
        let ly = band.top() - fs * 0.75;
        gt(p,pos2((a.left() + m.left()) / 2.0, ly), Align2::CENTER_CENTER, v.split_labels.0, fm(fs), CURSOR);
        gt(p,pos2((m.left() + b.right()) / 2.0, ly), Align2::CENTER_CENTER, v.split_labels.1, fm(fs), CURSOR);
        gt(p,pos2(x, top - fs * 0.5), Align2::CENTER_CENTER, "▼", fp(fs * 0.8), CURSOR);
    }
    let dora: Vec<u8> = g.dora_indicators.iter().map(|t| next_kind(t.kind())).collect();
    let draw_one = |i: usize, t: Tile, selected: bool, raise: f32| {
        let mut r = lay.hand_tile_rect(i, n);
        let legal = v.riichi_mode && v.legal.iter().any(|l| l.kind() == t.kind());
        let used = v.menu_consumed.contains(&t);
        let block = if active { g.discard_block(t) } else { None };
        if raise > 0.0 || used {
            r = r.translate(vec2(0.0, -lay.gap * if used { 0.8 } else { raise }));
        }
        let outline = if used {
            Some(CLAIM)
        } else if selected {
            Some(CURSOR)
        } else if legal {
            Some(LEGAL)
        } else {
            None
        };
        let dim = (v.riichi_mode && !legal) || (v.menu_open && !used) || block.is_some();
        tile(p, r, Some(t), lay.style, TileOpts { outline, dim, rot: Rot::R0 });
        if dora.contains(&t.kind()) {
            p.circle_filled(pos2(r.left() + 6.0, r.top() + 6.0), 3.5, CURSOR);
        }
        // a barred tile says why; otherwise warn about discarding into furiten
        let label = match block {
            Some(DiscardBlock::Kuikae) => Some(DiscardBlock::Kuikae.badge()),
            _ if active && v.furiten_warn.get(i).copied().unwrap_or(false) => Some("振聴"),
            _ => None,
        };
        if let Some(label) = label {
            // no room over a single tile for the English; the hint line carries that
            badge(p, pos2(r.center().x, r.top() - lay.gap * 1.5), label, lay.hand.y * 0.2, RED);
        }
    };
    for (i, t) in g.hand.iter().enumerate() {
        let in_sel = active && !v.sel_drawn && i >= lo && i < hi;
        let single = in_sel && !group;
        draw_one(i, *t, single, if single { 0.8 } else if in_sel { 0.4 } else { 0.0 });
    }
    if let Some(d) = g.drawn {
        let selected = v.sel_drawn && active;
        draw_one(n, d, selected, if selected { 0.8 } else { 0.0 });
    }
}

pub fn next_kind(k: u8) -> u8 {
    match k {
        0..=26 => (k / 9) * 9 + (k % 9 + 1) % 9,
        27..=30 => 27 + (k - 27 + 1) % 4,
        _ => 31 + (k - 31 + 1) % 3,
    }
}

fn furiten_badge(p: &Painter, lay: &Layout, v: &View) {
    if !v.furiten_now || v.game.phase != Phase::Playing {
        return;
    }
    let r0 = lay.hand_tile_rect(0, v.game.hand.len());
    let galley = p.layout_no_wrap(names::g("振聴"), fp(lay.hand.y * 0.28), TEXT);
    let size = galley.size() + vec2(lay.gap, lay.gap * 0.6);
    let r = Rect::from_min_size(pos2(r0.left() - size.x - lay.gap, r0.center().y - size.y * 0.5), size);
    p.rect(r, CornerRadius::same(6), RED, Stroke::new(2.0, TEXT), StrokeKind::Inside);
    p.galley(r.center() - galley.size() * 0.5, galley, TEXT);
}

/// Draw a meld in a frame at local (x, y); returns the local width used.
fn meld_tiles(p: &Painter, fr: &Frame, x: f32, y: f32, size: Vec2, m: &Meld, style: TileStyle) -> f32 {
    let mut cx = x;
    let tiles: Vec<(Option<Tile>, bool)> = match m.kind {
        MeldKind::Ankan => vec![(None, false), (Some(m.tiles[1]), false), (Some(m.tiles[2]), false), (None, false)],
        _ => m.tiles.iter().map(|t| (Some(*t), Some(*t) == m.called)).collect(),
    };
    for (t, called) in tiles {
        let local = if called {
            Rect::from_min_size(pos2(cx, y + size.y - size.x), vec2(size.y, size.x))
        } else {
            Rect::from_min_size(pos2(cx, y), size)
        };
        let rot = if called { fr.sideways() } else { fr.rot };
        tile(p, fr.rect(local), t, style, TileOpts { outline: None, dim: false, rot });
        cx += local.width() + 1.0;
    }
    cx - x
}

fn melds_all(p: &Painter, lay: &Layout, g: &GameState) {
    let size = lay.small;
    // ours: right of the hand, bottom-aligned with it
    let hand_r = lay.hand_tile_rect(g.hand.len(), g.hand.len());
    let fr0 = Frame { origin: pos2(hand_r.right() + lay.gap * 1.5, hand_r.bottom() - size.y), ex: vec2(1.0, 0.0), ey: vec2(0.0, 1.0), rot: Rot::R0 };
    let mut x = 0.0;
    for m in g.players[0].melds.iter().rev() {
        x += meld_tiles(p, &fr0, x, 0.0, size, m, lay.style) + lay.gap * 0.6;
    }
    // opponents: to the right (their right) of their hand row
    for seat in 1..4u8 {
        let pl = &g.players[seat as usize];
        if pl.melds.is_empty() {
            continue;
        }
        let fr = lay.frame(seat);
        let bh = lay.back();
        let mut x = lay.hand_row_x0() + bh.x * 14.6;
        let y = lay.hand_row_y() + bh.y - size.y;
        for m in &pl.melds {
            x += meld_tiles(p, &fr, x, y, size, m, lay.style) + lay.gap * 0.6;
        }
    }
}

fn opponent_hands(p: &Painter, lay: &Layout, g: &GameState) {
    let s = lay.back();
    for seat in 1..4u8 {
        if seat as usize >= g.player_count {
            continue;
        }
        let fr = lay.frame(seat);
        let n = g.players[seat as usize].concealed.min(14);
        let x0 = lay.hand_row_x0();
        let y = lay.hand_row_y();
        for i in 0..n {
            let x = if i == 13 { x0 + s.x * 13.4 } else { x0 + s.x * i as f32 };
            let local = Rect::from_min_size(pos2(x, y), s);
            tile(p, fr.rect(local), None, lay.style, TileOpts { rot: fr.rot, ..Default::default() });
        }
    }
}

fn info_panel(p: &Painter, lay: &Layout, info: &Info) {
    if info.title.is_empty() && info.lines.is_empty() {
        return;
    }
    // fs is the on-screen size here, so this function sets its own fonts rather than
    // going through fp(), which would scale twice.
    let fs = 15.0 * text_scale();
    let body = FontId::monospace(fs * 0.9);
    let n_lines = info.lines.len() as f32 + if info.waits.is_empty() { 0.0 } else { 1.0 };
    let h = fs * 2.2 + n_lines * fs * 1.45 + if info.waits.is_empty() { 0.0 } else { lay.small.y + fs * 1.6 } + fs;
    // grow to whatever the glossed lines need, up to half the table
    let mut w = lay.panel_width;
    let mut fits = |s: String, font: FontId, pad: f32| w = w.max(p.layout_no_wrap(s, font, TEXT).size().x + pad);
    fits(names::g(&info.title), FontId::proportional(fs * 1.15), fs * 2.0);
    for (line, _) in &info.lines {
        fits(names::g(line), body.clone(), fs * 2.0);
    }
    for wi in &info.waits {
        fits(names::g(&wi.summary), body.clone(), fs * 5.0);
    }
    let w = w.min(lay.rect.width() * 0.56);
    let room = w - fs * 2.0;
    let r = Rect::from_min_size(pos2(lay.rect.right() - w - lay.gap, lay.rect.top() + lay.gap), vec2(w, h));
    p.rect(r, CornerRadius::same(8), PANEL, Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
    let x = r.left() + fs;
    let mut y = r.top() + fs * 1.2;
    let title_font = fit(p, &info.title, FontId::proportional(fs * 1.15), room);
    gt(p,pos2(x, y), Align2::LEFT_CENTER, &info.title, title_font, info.title_color.unwrap_or(CURSOR));
    y += fs * 1.7;
    if !info.waits.is_empty() {
        let mut wx = x;
        let sz = lay.small;
        for wi in &info.waits {
            let t = Tile(wi.kind * 4 + 1);
            tile(p, Rect::from_min_size(pos2(wx, y - sz.y * 0.1), sz), Some(t), lay.style, TileOpts::default());
            gt(p,pos2(wx + sz.x / 2.0, y + sz.y + fs * 0.6), Align2::CENTER_CENTER, format!("{}枚", wi.remaining), FontId::proportional(fs * 0.85), TEXT_DIM);
            wx += sz.x + 8.0;
        }
        y += sz.y + fs * 1.6;
        for wi in &info.waits {
            if !wi.summary.is_empty() {
                let line = format!("{}  {}", crate::tile::short_of_kind(wi.kind, false), wi.summary);
                gt(p,pos2(x, y), Align2::LEFT_CENTER, &line, fit(p, &line, body.clone(), room), TEXT);
                y += fs * 1.45;
            }
        }
    }
    for (line, col) in &info.lines {
        gt(p,pos2(x, y), Align2::LEFT_CENTER, line, fit(p, line, body.clone(), room), *col);
        y += fs * 1.45;
    }
}

/// The call menu: one row per possible meld, drawn as the tiles it would produce.
/// The claimed tile is turned sideways and outlined, exactly as it will sit in the meld.
pub fn menu(p: &Painter, lay: &Layout, title: &str, rows: &[MeldRow], cursor: usize, hand_len: usize) {
    let fs = (lay.hand.y * 0.34).clamp(16.0, 30.0);
    let ts = lay.hand * 0.72;
    let row_h = (ts.y + fs * 0.7).max(fs * 2.0);
    // measure the glossed text: "チー (chi)" is a good deal wider than "チー"
    let text_w = |s: String, size: f32| p.layout_no_wrap(names::g(&s), fp(size), TEXT).size().x;
    let label_w = rows.iter().enumerate().map(|(i, r)| text_w(format!("{}  {}", i + 1, r.label), fs)).fold(fs * 3.6, f32::max) + fs * 0.6;
    let tiles_w = ts.x * 4.0 + ts.y + 14.0;
    let note_w = rows.iter().map(|r| text_w(r.note.clone(), fs * 0.9)).fold(0.0f32, f32::max) + fs;
    let w = (fs * 2.0 + label_w + tiles_w + note_w).max(text_w(title.to_string(), fs * 1.1) + fs * 2.0);
    let h = fs * 2.4 + rows.len() as f32 * row_h + fs * 0.8;
    // sit above the hand, tucked to its left so the centre box stays readable
    let hand = lay.hand_tile_rect(0, hand_len);
    let margin = lay.gap * 0.5;
    let room = hand.left() - lay.rect.left() - margin;
    let left = if room >= w { (hand.left() - lay.gap - w).max(lay.rect.left() + margin) } else { lay.center.x - w / 2.0 };
    let r = Rect::from_min_size(pos2(left, (hand.top() - lay.gap * 1.4 - h).max(lay.rect.top() + margin)), vec2(w, h));
    p.rect(r, CornerRadius::same(8), PANEL, Stroke::new(1.5, CURSOR), StrokeKind::Inside);
    gt(p,pos2(r.left() + fs, r.top() + fs * 1.1), Align2::LEFT_CENTER, title, fp(fs * 1.1), CURSOR);

    let mut y = r.top() + fs * 2.4 + row_h / 2.0;
    for (i, row) in rows.iter().enumerate() {
        let hot = i == cursor;
        if hot {
            let band = Rect::from_min_size(pos2(r.left() + 5.0, y - row_h / 2.0), vec2(r.width() - 10.0, row_h));
            p.rect_filled(band, 5.0, Color32::from_rgba_unmultiplied(0xff, 0xd7, 0x3a, 45));
        }
        let col = if hot { CURSOR } else { TEXT };
        gt(p,pos2(r.left() + fs, y), Align2::LEFT_CENTER, format!("{}  {}", i + 1, row.label), fp(fs), col);
        let mut x = r.left() + fs + label_w;
        let top = y - ts.y / 2.0;
        for (t, called) in &row.tiles {
            let rect = if *called {
                Rect::from_min_size(pos2(x, top + ts.y - ts.x), vec2(ts.y, ts.x))
            } else {
                Rect::from_min_size(pos2(x, top), ts)
            };
            let opts = TileOpts { outline: called.then_some(CLAIM), dim: false, rot: if *called { Rot::R270 } else { Rot::R0 } };
            tile(p, rect, Some(*t), lay.style, opts);
            x += rect.width() + 2.0;
        }
        if !row.note.is_empty() {
            gt(p,pos2(r.right() - fs, y), Align2::RIGHT_CENTER, &row.note, fp(fs * 0.9), if hot { TEXT } else { TEXT_DIM });
        }
        y += row_h;
    }
}

/// Round result overlay.
pub fn result_overlay(p: &Painter, lay: &Layout, g: &GameState) {
    let Some(res) = &g.last_result else { return };
    // on-screen size: this function lays itself out in fs units, so it sets fonts directly
    let fs = 18.0 * text_scale();
    let players = g.player_count as f32;
    // size the box to its content
    let body = match res {
        RoundResult::Agari(a) => fs * 1.3 * 1.4 + lay.small.y * 0.8 + fs + fs * 0.95 * 1.4 + fs * 1.4 + if a.dora.is_empty() && a.ura.is_empty() { 0.0 } else { fs * 0.9 * 1.4 } + fs * 0.4 + players * fs * 1.4,
        RoundResult::Ryuukyoku(rk) => {
            let tenpai = rk.hands.iter().filter(|h| h.is_some()).count() as f32;
            fs * 1.3 * 1.4 + players * fs * 1.4 + tenpai * (lay.small.y + fs * 0.3)
        }
    };
    let fin = if g.final_scores.is_some() { fs * 0.5 + fs * 1.2 * 1.4 + players * fs * 1.4 + fs * 0.3 + fs * 0.85 * 1.4 } else { 0.0 };
    let w = (lay.rect.width() * 0.8).min(760.0 * text_scale());
    let h = (body + fin + fs * 4.2).min(lay.rect.height() * 0.9);
    let r = Rect::from_center_size(lay.rect.center(), vec2(w, h));
    p.rect(r, CornerRadius::same(10), Color32::from_rgba_unmultiplied(12, 30, 20, 235), Stroke::new(1.5, CURSOR), StrokeKind::Inside);
    let mut y = r.top() + fs * 1.4;
    let line = |p: &Painter, y: &mut f32, s: String, col: Color32, size: f32| {
        let font = fit(p, &s, FontId::proportional(size), w - fs * 2.0);
        gt(p,pos2(r.left() + fs, *y), Align2::LEFT_CENTER, s, font, col);
        *y += size * 1.4;
    };
    let score_row = |p: &Painter, y: &mut f32, name: String, score: i32, delta: i32, note: &str| {
        let col = if delta > 0 { LEGAL } else if delta < 0 { CLAIM } else { TEXT };
        let x = r.left() + fs;
        gt(p,pos2(x, *y), Align2::LEFT_CENTER, name, FontId::proportional(fs), col);
        gt(p,pos2(x + fs * 14.0, *y), Align2::RIGHT_CENTER, score.to_string(), FontId::monospace(fs), col);
        gt(p,pos2(x + fs * 19.0, *y), Align2::RIGHT_CENTER, format!("{delta:+}"), FontId::monospace(fs), col);
        gt(p,pos2(x + fs * 20.0, *y), Align2::LEFT_CENTER, note, FontId::proportional(fs), col);
        *y += fs * 1.4;
    };
    let name = |seat: u8| -> String {
        let n = &g.players[seat as usize].name;
        if n.is_empty() { format!("seat{seat}") } else { n.clone() }
    };
    let fr0 = Frame { origin: pos2(0.0, 0.0), ex: vec2(1.0, 0.0), ey: vec2(0.0, 1.0), rot: Rot::R0 };
    match res {
        RoundResult::Agari(a) => {
            let kind = if a.who == a.from_who { "ツモ" } else { "ロン" };
            let title = if a.who == a.from_who { format!("{} {kind}", name(a.who)) } else { format!("{} {kind} ← {}", name(a.who), name(a.from_who)) };
            line(p, &mut y, title, CURSOR, fs * 1.3);
            let size = lay.small;
            let mut x = r.left() + fs;
            for t in &a.hand {
                tile(p, Rect::from_min_size(pos2(x, y - size.y / 2.0), size), Some(*t), lay.style, TileOpts::default());
                x += size.x + 1.0;
            }
            for m in a.melds.iter().map(|m| crate::meld::decode(*m)) {
                x += lay.gap;
                x += meld_tiles(p, &fr0, x, y - size.y / 2.0, size, &m, lay.style);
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
            line(p, &mut y, format!("{fu}符 {han}翻  {}  {pts}点", names::limit(lim)), TEXT, fs);
            if !a.dora.is_empty() || !a.ura.is_empty() {
                let d: Vec<String> = a.dora.iter().map(|t| t.short()).collect();
                let u: Vec<String> = a.ura.iter().map(|t| t.short()).collect();
                // the ura only exists when the winner was in riichi
                let ura = if u.is_empty() { String::new() } else { format!("   裏ドラ {}", u.join(" ")) };
                line(p, &mut y, format!("ドラ表示 {}{ura}", d.join(" ")), TEXT_DIM, fs * 0.9);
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
                        tile(p, Rect::from_min_size(pos2(x, y - fs * 0.5), size), Some(*t), lay.style, TileOpts::default());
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
            gt(p,pos2(x, y), Align2::LEFT_CENTER, format!("{}位  {}", rank + 1, name(*seat as u8)), FontId::proportional(fs), TEXT);
            gt(p,pos2(x + fs * 14.0, y), Align2::RIGHT_CENTER, (score * 100).to_string(), FontId::monospace(fs), TEXT);
            gt(p,pos2(x + fs * 19.0, y), Align2::RIGHT_CENTER, format!("{uma:+.1}"), FontId::monospace(fs), if *uma >= 0.0 { LEGAL } else { CLAIM });
            y += fs * 1.4;
        }
        if let Some(url) = g.log_url() {
            y += fs * 0.3;
            line(p, &mut y, format!("牌譜: {url}"), TEXT_DIM, fs * 0.85);
        }
    }
    gt(p,
        pos2(r.center().x, r.bottom() - fs),
        Align2::CENTER_CENTER,
        if g.phase == Phase::GameOver { "Enter: ロビーへ   y: 牌譜URLをコピー" } else { "Enter: 次局へ" },
        FontId::proportional(fs * 0.9),
        TEXT_DIM,
    );
}
