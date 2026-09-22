//! Decoding of Tenhou's packed meld field (`m` attribute of `N`, `AGARI`, `REINIT`).

use crate::tile::Tile;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum MeldKind {
    Chi,
    Pon,
    Daiminkan,
    Ankan,
    Kakan,
    Nuki,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Meld {
    pub kind: MeldKind,
    /// All tiles in the meld, sorted ascending by id. For kakan this includes the added tile.
    pub tiles: Vec<Tile>,
    /// The tile that was claimed from another player (None for ankan / nuki).
    pub called: Option<Tile>,
    /// Relative seat the tile came from: 1 = shimocha (next), 2 = toimen, 3 = kamicha (previous).
    /// 0 for closed melds.
    pub from: u8,
    pub raw: u32,
}

impl Meld {
    /// Kind (0..34) of the meld's tiles; for chi, the lowest tile's kind.
    pub fn base_kind(&self) -> u8 {
        self.tiles.iter().map(|t| t.kind()).min().unwrap_or(0)
    }
}

/// Pack a chi. `tiles` are the three tiles of the run (ours plus the claimed one),
/// `from` the relative seat it came from (always 3, the player to our left).
pub fn encode_chi(mut tiles: [Tile; 3], called: Tile, from: u8) -> u32 {
    tiles.sort();
    let base = tiles[0].kind() as u32;
    let called = tiles.iter().position(|t| *t == called).unwrap_or(0) as u32;
    // the base is stored in a 7-per-suit packing, since a run cannot start above the 7
    let b = (base / 9) * 7 + base % 9;
    ((b * 3 + called) << 10)
        | (tiles[2].copy() as u32) << 7
        | (tiles[1].copy() as u32) << 5
        | (tiles[0].copy() as u32) << 3
        | 0x4
        | from as u32
}

/// Pack a pon: the three tiles used, which of them was claimed, and from whom.
pub fn encode_pon(mut tiles: [Tile; 3], called: Tile, from: u8) -> u32 {
    tiles.sort();
    let base = tiles[0].kind() as u32;
    let called = tiles.iter().position(|t| *t == called).unwrap_or(0) as u32;
    let used: Vec<u8> = tiles.iter().map(|t| t.copy()).collect();
    let unused = (0..4).find(|c| !used.contains(c)).unwrap_or(3) as u32;
    ((base * 3 + called) << 9) | (unused << 5) | 0x8 | from as u32
}

/// A pon upgraded to a kan: the same field with the pon bit swapped for the kakan bit.
/// The copy the pon left out is the one being added, so nothing else changes.
pub fn encode_kakan(pon: u32) -> u32 {
    (pon & !0x8) | 0x10
}

pub fn encode_daiminkan(called: Tile, from: u8) -> u32 {
    (called.id() as u32) << 8 | from as u32
}

pub fn encode_ankan(kind: u8) -> u32 {
    (kind as u32 * 4) << 8
}

pub fn decode(m: u32) -> Meld {
    let from = (m & 3) as u8;
    if m & 0x4 != 0 {
        // chi
        let t0 = (m >> 3) & 3;
        let t1 = (m >> 5) & 3;
        let t2 = (m >> 7) & 3;
        let bc = m >> 10;
        let called = bc % 3;
        let mut base = bc / 3;
        base = (base / 7) * 9 + base % 7;
        let tiles = [
            Tile((base * 4 + t0) as u8),
            Tile(((base + 1) * 4 + t1) as u8),
            Tile(((base + 2) * 4 + t2) as u8),
        ];
        Meld {
            kind: MeldKind::Chi,
            tiles: tiles.to_vec(),
            called: Some(tiles[called as usize]),
            from,
            raw: m,
        }
    } else if m & 0x18 != 0 {
        // pon (bit 3) or kakan (bit 4)
        let unused = (m >> 5) & 3;
        let t = m >> 9;
        let called = t % 3;
        let base = t / 3;
        let mut copies: Vec<u32> = (0..4).filter(|&c| c != unused).collect();
        let called_tile = Tile((base * 4 + copies[called as usize]) as u8);
        let kind = if m & 0x8 != 0 { MeldKind::Pon } else { MeldKind::Kakan };
        if kind == MeldKind::Kakan {
            copies.push(unused);
            copies.sort_unstable();
        }
        Meld {
            kind,
            tiles: copies.into_iter().map(|c| Tile((base * 4 + c) as u8)).collect(),
            called: Some(called_tile),
            from,
            raw: m,
        }
    } else if m & 0x20 != 0 {
        let hai = m >> 8;
        Meld {
            kind: MeldKind::Nuki,
            tiles: vec![Tile(hai as u8)],
            called: None,
            from: 0,
            raw: m,
        }
    } else {
        // daiminkan (from != 0) or ankan (from == 0)
        let hai = m >> 8;
        let base = hai / 4;
        let tiles: Vec<Tile> = (0..4).map(|c| Tile((base * 4 + c) as u8)).collect();
        if from == 0 {
            Meld { kind: MeldKind::Ankan, tiles, called: None, from: 0, raw: m }
        } else {
            Meld { kind: MeldKind::Daiminkan, tiles, called: Some(Tile(hai as u8)), from, raw: m }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_chi() {
        // 3 copies of base 0 (1m 2m 3m), called index 0, from kamicha (3)
        let m = (0u32 * 3 + 0) << 10 | 0x4 | 3;
        let meld = decode(m);
        assert_eq!(meld.kind, MeldKind::Chi);
        assert_eq!(meld.tiles.iter().map(|t| t.kind()).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(meld.called, Some(Tile(0)));
        assert_eq!(meld.from, 3);
    }

    #[test]
    fn decodes_pon() {
        // base kind 30 (北), unused copy 1, called index 2, from toimen
        let m = ((30u32 * 3 + 2) << 9) | (1 << 5) | 0x8 | 2;
        let meld = decode(m);
        assert_eq!(meld.kind, MeldKind::Pon);
        assert_eq!(meld.tiles, vec![Tile(120), Tile(122), Tile(123)]);
        assert_eq!(meld.called, Some(Tile(123)));
        assert_eq!(meld.from, 2);
    }

    #[test]
    fn encoding_round_trips_through_decode() {
        // chi 3m4m5m claiming the 5m from the left, with the red five among our tiles
        let chi = encode_chi([Tile(8), Tile(12), Tile(16)], Tile(8), 3);
        let m = decode(chi);
        assert_eq!(m.kind, MeldKind::Chi);
        assert_eq!(m.tiles, vec![Tile(8), Tile(12), Tile(16)]);
        assert_eq!(m.called, Some(Tile(8)));
        assert_eq!(m.from, 3);

        // pon of 東 claiming the third copy from across the table
        let pon = encode_pon([Tile(108), Tile(110), Tile(111)], Tile(111), 2);
        let m = decode(pon);
        assert_eq!(m.kind, MeldKind::Pon);
        assert_eq!(m.tiles, vec![Tile(108), Tile(110), Tile(111)]);
        assert_eq!(m.called, Some(Tile(111)));
        assert_eq!(m.from, 2);

        // and the same pon later upgraded with the copy it left out
        let m = decode(encode_kakan(pon));
        assert_eq!(m.kind, MeldKind::Kakan);
        assert_eq!(m.tiles, vec![Tile(108), Tile(109), Tile(110), Tile(111)]);
        assert_eq!(m.called, Some(Tile(111)));

        let m = decode(encode_daiminkan(Tile(50), 1));
        assert_eq!(m.kind, MeldKind::Daiminkan);
        assert_eq!(m.called, Some(Tile(50)));
        assert_eq!(m.tiles.len(), 4);
        assert_eq!(m.from, 1);

        let m = decode(encode_ankan(33));
        assert_eq!(m.kind, MeldKind::Ankan);
        assert_eq!(m.base_kind(), 33);
    }

    #[test]
    fn decodes_ankan() {
        let m = 8u32 << 8; // tile 8 = 3m copy 0, from 0
        let meld = decode(m);
        assert_eq!(meld.kind, MeldKind::Ankan);
        assert_eq!(meld.tiles.len(), 4);
        assert_eq!(meld.base_kind(), 2);
    }
}
