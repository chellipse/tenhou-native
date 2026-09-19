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
    fn decodes_ankan() {
        let m = 8u32 << 8; // tile 8 = 3m copy 0, from 0
        let meld = decode(m);
        assert_eq!(meld.kind, MeldKind::Ankan);
        assert_eq!(meld.tiles.len(), 4);
        assert_eq!(meld.base_kind(), 2);
    }
}
