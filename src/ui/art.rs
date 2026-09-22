//! The traditional tile faces: FluffyStuff's riichi-mahjong-tiles, public domain (see
//! `assets/tiles/LICENSE.md`). Each face is rasterised with resvg at the exact pixel size it is
//! drawn at, so the art stays sharp at every tile size and text scale, and kept as a texture.

use crate::tile::Tile;
use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use resvg::{tiny_skia, usvg};
use std::cell::RefCell;
use std::collections::HashMap;

/// Tenhou kind order (1m..9m, 1p..9p, 1s..9s, 東南西北, 白發中), then the three red fives.
const FACES: [&[u8]; 37] = [
    include_bytes!("../../assets/tiles/Man1.svg"),
    include_bytes!("../../assets/tiles/Man2.svg"),
    include_bytes!("../../assets/tiles/Man3.svg"),
    include_bytes!("../../assets/tiles/Man4.svg"),
    include_bytes!("../../assets/tiles/Man5.svg"),
    include_bytes!("../../assets/tiles/Man6.svg"),
    include_bytes!("../../assets/tiles/Man7.svg"),
    include_bytes!("../../assets/tiles/Man8.svg"),
    include_bytes!("../../assets/tiles/Man9.svg"),
    include_bytes!("../../assets/tiles/Pin1.svg"),
    include_bytes!("../../assets/tiles/Pin2.svg"),
    include_bytes!("../../assets/tiles/Pin3.svg"),
    include_bytes!("../../assets/tiles/Pin4.svg"),
    include_bytes!("../../assets/tiles/Pin5.svg"),
    include_bytes!("../../assets/tiles/Pin6.svg"),
    include_bytes!("../../assets/tiles/Pin7.svg"),
    include_bytes!("../../assets/tiles/Pin8.svg"),
    include_bytes!("../../assets/tiles/Pin9.svg"),
    include_bytes!("../../assets/tiles/Sou1.svg"),
    include_bytes!("../../assets/tiles/Sou2.svg"),
    include_bytes!("../../assets/tiles/Sou3.svg"),
    include_bytes!("../../assets/tiles/Sou4.svg"),
    include_bytes!("../../assets/tiles/Sou5.svg"),
    include_bytes!("../../assets/tiles/Sou6.svg"),
    include_bytes!("../../assets/tiles/Sou7.svg"),
    include_bytes!("../../assets/tiles/Sou8.svg"),
    include_bytes!("../../assets/tiles/Sou9.svg"),
    include_bytes!("../../assets/tiles/Ton.svg"),
    include_bytes!("../../assets/tiles/Nan.svg"),
    include_bytes!("../../assets/tiles/Shaa.svg"),
    include_bytes!("../../assets/tiles/Pei.svg"),
    include_bytes!("../../assets/tiles/Haku.svg"),
    include_bytes!("../../assets/tiles/Hatsu.svg"),
    include_bytes!("../../assets/tiles/Chun.svg"),
    include_bytes!("../../assets/tiles/Man5-Dora.svg"),
    include_bytes!("../../assets/tiles/Pin5-Dora.svg"),
    include_bytes!("../../assets/tiles/Sou5-Dora.svg"),
];

/// Width over height of the art. It is drawn on a 300×400 canvas and runs to its edges,
/// so it needs a margin of tile body around it.
pub const ASPECT: f32 = 0.75;

/// Once there are this many textures, the ones not drawn lately are dropped. Resizing the
/// window walks through every tile size on the way, and each one is a texture.
const KEEP: usize = 400;

fn face(t: Tile) -> usize {
    if t.is_red() { 34 + t.kind() as usize / 9 } else { t.kind() as usize }
}

struct Entry {
    tex: TextureHandle,
    used: u64,
}

#[derive(Default)]
struct Cache {
    trees: HashMap<usize, Option<usvg::Tree>>,
    textures: HashMap<(usize, u32, u32), Entry>,
}

thread_local! {
    // painting only happens on the UI thread
    static CACHE: RefCell<Cache> = RefCell::default();
}

/// The face of `t` as a texture exactly `w`×`h` physical pixels, rendered on first use.
pub fn texture(ctx: &Context, t: Tile, w: u32, h: u32) -> Option<TextureId> {
    let f = face(t);
    let frame = ctx.cumulative_frame_nr();
    CACHE.with_borrow_mut(|c| {
        if let Some(e) = c.textures.get_mut(&(f, w, h)) {
            e.used = frame;
            return Some(e.tex.id());
        }
        if c.textures.len() >= KEEP {
            c.textures.retain(|_, e| frame.saturating_sub(e.used) < 60);
        }
        let tree = c.trees.entry(f).or_insert_with(|| usvg::Tree::from_data(FACES[f], &usvg::Options::default()).ok()).as_ref()?;
        let image = rasterize(tree, w, h)?;
        let tex = ctx.load_texture(format!("tile-face-{f}-{w}x{h}"), image, TextureOptions::LINEAR);
        let id = tex.id();
        c.textures.insert((f, w, h), Entry { tex, used: frame });
        Some(id)
    })
}

fn rasterize(tree: &usvg::Tree, w: u32, h: u32) -> Option<ColorImage> {
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    let size = tree.size();
    let transform = tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
    resvg::render(tree, transform, &mut pixmap.as_mut());
    // tiny-skia's pixels are premultiplied RGBA, which is what egui keeps as well
    Some(ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_face_parses_and_draws_something() {
        for (i, svg) in FACES.iter().enumerate() {
            let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).unwrap_or_else(|e| panic!("face {i}: {e}"));
            let image = rasterize(&tree, 60, 80).expect("pixmap");
            let inked = image.pixels.iter().filter(|p| p.a() > 0).count();
            // 白 is a blank tile, everything else has ink on it
            if i == 31 {
                assert_eq!(inked, 0, "haku should be blank");
            } else {
                assert!(inked > 100, "face {i} drew only {inked} pixels");
            }
        }
    }

    #[test]
    fn red_fives_have_their_own_faces() {
        assert_eq!(face(Tile(16)), 34);
        assert_eq!(face(Tile(17)), 4);
        assert_eq!(face(Tile(52)), 35);
        assert_eq!(face(Tile(88)), 36);
        assert_eq!(face(Tile(135)), 33);
    }
}
