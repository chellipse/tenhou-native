//! Tenhou tile ids: 0..=135, four copies of each of 34 kinds.
//! kind = id / 4: 0-8 = 1m..9m, 9-17 = 1p..9p, 18-26 = 1s..9s,
//! 27-30 = 東南西北, 31-33 = 白發中. Copy 0 of each five is the red five.

use std::fmt;

#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Tile(pub u8);

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Suit {
    Man,
    Pin,
    Sou,
    Wind,
    Dragon,
}

#[allow(dead_code)]
impl Tile {
    pub fn new(id: u32) -> Option<Tile> {
        (id < 136).then_some(Tile(id as u8))
    }

    pub fn id(self) -> u8 {
        self.0
    }

    /// 0..34
    pub fn kind(self) -> u8 {
        self.0 / 4
    }

    pub fn copy(self) -> u8 {
        self.0 % 4
    }

    pub fn suit(self) -> Suit {
        suit_of_kind(self.kind())
    }

    /// 1..=9 for suited tiles; 1..=4 for winds (E S W N); 1..=3 for dragons (白 發 中).
    pub fn number(self) -> u8 {
        number_of_kind(self.kind())
    }

    pub fn is_honor(self) -> bool {
        self.kind() >= 27
    }

    pub fn is_terminal(self) -> bool {
        !self.is_honor() && matches!(self.number(), 1 | 9)
    }

    pub fn is_red(self) -> bool {
        self.copy() == 0 && matches!(self.kind(), 4 | 13 | 22)
    }

    /// Short notation: "5p", "0p" for red five, "E" "S" "W" "N" "P" "F" "C" for honors.
    pub fn short(self) -> String {
        short_of_kind(self.kind(), self.is_red())
    }
}

impl fmt::Display for Tile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.short())
    }
}

pub fn suit_of_kind(kind: u8) -> Suit {
    match kind {
        0..=8 => Suit::Man,
        9..=17 => Suit::Pin,
        18..=26 => Suit::Sou,
        27..=30 => Suit::Wind,
        _ => Suit::Dragon,
    }
}

pub fn number_of_kind(kind: u8) -> u8 {
    match kind {
        0..=26 => kind % 9 + 1,
        27..=30 => kind - 26,
        _ => kind - 30,
    }
}

pub fn short_of_kind(kind: u8, red: bool) -> String {
    let honors = ["E", "S", "W", "N", "P", "F", "C"];
    match suit_of_kind(kind) {
        Suit::Man => format!("{}m", if red { 0 } else { number_of_kind(kind) }),
        Suit::Pin => format!("{}p", if red { 0 } else { number_of_kind(kind) }),
        Suit::Sou => format!("{}s", if red { 0 } else { number_of_kind(kind) }),
        _ => honors[(kind - 27) as usize].to_string(),
    }
}

/// Japanese label used on the tile face for honors.
pub fn honor_glyph(kind: u8) -> &'static str {
    match kind {
        27 => "東",
        28 => "南",
        29 => "西",
        30 => "北",
        31 => "白",
        32 => "發",
        33 => "中",
        _ => "?",
    }
}

pub fn wind_glyph(wind: u8) -> &'static str {
    ["東", "南", "西", "北"][(wind % 4) as usize]
}

/// Count tiles per kind.
pub fn counts(tiles: &[Tile]) -> [u8; 34] {
    let mut c = [0u8; 34];
    for t in tiles {
        c[t.kind() as usize] += 1;
    }
    c
}

/// Parse a comma separated list of tile ids as Tenhou sends them.
pub fn parse_list(s: &str) -> Vec<Tile> {
    s.split(',')
        .filter_map(|x| x.trim().parse::<u32>().ok())
        .filter_map(Tile::new)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_reds() {
        assert_eq!(Tile(0).short(), "1m");
        assert_eq!(Tile(16).short(), "0m");
        assert_eq!(Tile(17).short(), "5m");
        assert_eq!(Tile(52).short(), "0p");
        assert_eq!(Tile(88).short(), "0s");
        assert_eq!(Tile(108).short(), "E");
        assert_eq!(Tile(135).short(), "C");
        assert_eq!(Tile(135).kind(), 33);
        assert!(Tile(35).is_terminal()); // 9m
        assert!(Tile(36).is_terminal()); // 1p
        assert!(!Tile(40).is_terminal()); // 2p
    }
}
