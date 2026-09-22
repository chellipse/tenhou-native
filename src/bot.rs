//! The computer opponents of the offline table (`src/local.rs`).
//!
//! Nothing clever happens here. A bot counts shanten and ukeire the same way the info
//! panel does, keeps the widest wait, riichi as soon as it is tenpai, and folds against a
//! riichi by throwing tiles that player has already passed on. It exists to make the
//! table move so the client can be exercised, not to be an opponent worth beating.

use crate::hand;
use crate::meld::{Meld, MeldKind};
use crate::tile::{Tile, counts};

/// Everything a bot is allowed to look at: its own tiles, plus what is public.
pub struct View<'a> {
    /// Concealed tiles, including one just drawn.
    pub hand: &'a [Tile],
    pub melds: &'a [Meld],
    pub seat_wind: u8,
    pub round_wind: u8,
    /// Copies of each kind still unaccounted for, from this seat's point of view.
    pub unseen: [u8; 34],
    /// Kinds that cannot deal in: discarded by every player who has declared riichi.
    pub safe: [bool; 34],
    /// Someone is in riichi.
    pub threat: bool,
    /// Dora value of each kind (red fives are counted per tile, not per kind).
    pub dora: [u8; 34],
    pub wall: usize,
}

/// A call the engine has already worked out is legal; the bot only decides whether to want it.
#[derive(Clone, Debug)]
pub struct CallOption {
    pub kind: MeldKind,
    /// The tiles it would take out of our hand.
    pub consumed: Vec<Tile>,
    /// The tile being claimed.
    pub called: Tile,
}

impl View<'_> {
    fn melded(&self) -> usize {
        self.melds.iter().filter(|m| m.kind != MeldKind::Nuki).count()
    }

    fn open(&self) -> bool {
        self.melds.iter().any(|m| !matches!(m.kind, MeldKind::Ankan | MeldKind::Nuki))
    }

    fn is_yakuhai(&self, kind: u8) -> bool {
        kind >= 31 || kind == 27 + self.seat_wind || kind == 27 + self.round_wind
    }

    /// Dora, red fives included, in a set of tiles.
    fn value_of(&self, tiles: &[Tile]) -> u32 {
        tiles.iter().map(|t| self.dora[t.kind() as usize] as u32 + u32::from(t.is_red())).sum()
    }
}

/// Shanten and ukeire of a concealed hand with `melded` sets already down.
fn shape(c: &[u8; 34], melded: usize, unseen: &[u8; 34]) -> (i8, u32) {
    let s = hand::shanten(c, melded);
    let mut c = *c;
    let mut ukeire = 0;
    for k in 0..34 {
        if c[k] < 4 && unseen[k] > 0 {
            c[k] += 1;
            if hand::shanten(&c, melded) < s {
                ukeire += unseen[k] as u32;
            }
            c[k] -= 1;
        }
    }
    (s, ukeire)
}

/// How likely a tile is to deal in, ignoring what we know about the wait: 0 is safest.
fn danger(v: &View, kind: u8) -> u8 {
    if v.safe[kind as usize] {
        return 0;
    }
    match kind {
        27..=33 => {
            // an honor nobody can use for a yakuhai triplet is nearly free
            if v.unseen[kind as usize] >= 2 { 1 } else { 3 }
        }
        k => match k % 9 + 1 {
            1 | 9 => 4,
            2 | 8 => 5,
            3 | 7 => 6,
            _ => 7,
        },
    }
}

/// The tile to throw from a 3n+2 hand.
pub fn discard(v: &View) -> Tile {
    let melded = v.melded();
    let c = counts(v.hand);
    let mut cands: Vec<(u8, i8, u32, u8, u32)> = Vec::new(); // kind, shanten, ukeire, danger, value
    for k in 0..34u8 {
        if c[k as usize] == 0 {
            continue;
        }
        let mut after = c;
        after[k as usize] -= 1;
        let (s, u) = shape(&after, melded, &v.unseen);
        // the cheapest copy is the one we would actually part with
        let value = v.hand.iter().filter(|t| t.kind() == k).map(|t| v.value_of(&[*t])).min().unwrap_or(0);
        cands.push((k, s, u, danger(v, k), value));
    }
    let best_shanten = cands.iter().map(|c| c.1).min().unwrap_or(0);
    // far from tenpai with a riichi out there, stop pushing and throw the safest tile
    let fold = v.threat && best_shanten >= 2;
    let key = |c: &(u8, i8, u32, u8, u32)| -> (i32, i32, i32, i32) {
        let (_, s, u, d, val) = *c;
        if fold {
            (d as i32, s as i32, -(u as i32), val as i32)
        } else {
            (s as i32, -(u as i32), d as i32, val as i32)
        }
    };
    cands.sort_by_key(key);
    let kind = cands.first().map(|c| c.0).unwrap_or_else(|| v.hand[0].kind());
    // of that kind, part with the least valuable copy: never the red five if there is a plain one
    let mut copies: Vec<Tile> = v.hand.iter().copied().filter(|t| t.kind() == kind).collect();
    copies.sort_by_key(|t| t.is_red());
    copies.first().copied().unwrap_or(v.hand[0])
}

/// Whether to turn a tenpai hand into a riichi. The engine has already checked that it may.
pub fn wants_riichi(v: &View, discarding: Tile) -> bool {
    let mut c = counts(v.hand);
    c[discarding.kind() as usize] -= 1;
    let waits = hand::waits(&c);
    // never riichi into a wait that is already exhausted
    waits.iter().map(|k| v.unseen[*k as usize] as u32).sum::<u32>() > 0 && v.wall >= 4
}

/// Which of the offered calls to take, if any.
pub fn choose_call(v: &View, options: &[CallOption]) -> Option<usize> {
    let melded = v.melded();
    let before = hand::shanten(&counts(v.hand), melded);
    let mut best: Option<(i8, u32, usize)> = None;
    for (i, o) in options.iter().enumerate() {
        let mut c = counts(v.hand);
        for t in &o.consumed {
            let k = t.kind() as usize;
            if c[k] == 0 {
                continue;
            }
            c[k] -= 1;
        }
        let (s, u) = shape(&c, melded + 1, &v.unseen);
        if s >= before || !worth_opening(v, o, s) {
            continue;
        }
        let entry = (s, u, i);
        if best.is_none_or(|b| (entry.0, -(entry.1 as i64)) < (b.0, -(b.1 as i64))) {
            best = Some(entry);
        }
    }
    best.map(|(_, _, i)| i)
}

/// Would the hand still have a yaku after opening it up for this call? A bot that
/// chis its way into a yakuless tenpai just stalls the table, so the plan has to be
/// visible before it calls: a yakuhai, all simples, or a flush.
fn worth_opening(v: &View, o: &CallOption, after: i8) -> bool {
    if v.threat && after >= 2 {
        return false;
    }
    let called = o.called.kind();
    if o.kind != MeldKind::Chi && v.is_yakuhai(called) {
        return true;
    }
    let mut rest: Vec<u8> = v.hand.iter().map(|t| t.kind()).collect();
    for t in &o.consumed {
        if let Some(i) = rest.iter().position(|k| *k == t.kind()) {
            rest.remove(i);
        }
    }
    let melded: Vec<u8> = v.melds.iter().flat_map(|m| m.tiles.iter().map(|t| t.kind())).collect();
    let all: Vec<u8> = rest.iter().chain(melded.iter()).copied().chain([called]).collect();
    // a yakuhai triplet already in hand keeps the hand scoring
    if (0..34u8).any(|k| v.is_yakuhai(k) && all.iter().filter(|x| **x == k).count() >= 3) {
        return true;
    }
    // tanyao
    if all.iter().all(|k| *k < 27 && k % 9 != 0 && k % 9 != 8) {
        return true;
    }
    // honitsu / chinitsu
    let suits: Vec<u8> = all.iter().filter(|k| **k < 27).map(|k| k / 9).collect();
    suits.len() >= 9 && suits.iter().all(|s| *s == suits[0])
}

/// Whether to close a kan (or add to a pon). Bots keep it simple: only when the hand is
/// not about to be wrecked by it, and never while folding.
pub fn wants_kan(v: &View, kind: u8, open: bool) -> bool {
    if v.threat {
        return false;
    }
    let melded = v.melded();
    let mut c = counts(v.hand);
    let before = hand::shanten(&c, melded);
    let take = if open { 1 } else { 4 };
    if c[kind as usize] < take {
        return false;
    }
    c[kind as usize] -= take;
    let after = hand::shanten(&c, melded + usize::from(!open));
    after <= before && (!v.open() || after <= 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiles(spec: &str) -> Vec<Tile> {
        let mut seen = [0u8; 34];
        let mut out = Vec::new();
        let b = spec.as_bytes();
        let mut i = 0;
        while i + 1 < b.len() {
            let base: u8 = match b[i + 1] {
                b'm' => 0,
                b'p' => 9,
                b's' => 18,
                _ => 27,
            };
            let kind = if base == 27 { 27 + b[i] - b'1' } else { base + (b[i] - b'0') - 1 };
            // copy 0 of a five is the red one, so hand it out last
            out.push(Tile(kind * 4 + (seen[kind as usize] + 1) % 4));
            seen[kind as usize] += 1;
            i += 2;
        }
        out
    }

    fn view<'a>(hand: &'a [Tile], melds: &'a [Meld]) -> View<'a> {
        let mut unseen = [4u8; 34];
        for t in hand {
            unseen[t.kind() as usize] -= 1;
        }
        View {
            hand,
            melds,
            seat_wind: 0,
            round_wind: 0,
            unseen,
            safe: [false; 34],
            threat: false,
            dora: [0; 34],
            wall: 40,
        }
    }

    #[test]
    fn throws_the_isolated_tile() {
        // 123m 456p 789s 11z 22z + 5m: everything is working except the lone 5m
        let h = tiles("1m2m3m4p5p6p7s8s9s1z1z2z2z5m");
        let v = view(&h, &[]);
        assert_eq!(discard(&v).short(), "5m");
    }

    #[test]
    fn keeps_the_wider_wait() {
        // 234m 567p 234s 99s + 1z2z: both honors are dead weight, drop one and keep tenpai
        let h = tiles("2m3m4m5p6p7p2s3s4s9s9s1z2z");
        let v = view(&h, &[]);
        let t = discard(&v);
        assert!(matches!(t.kind(), 27 | 28), "dropped {} instead of an honour", t.short());
    }

    #[test]
    fn folds_to_a_riichi_when_far_from_tenpai() {
        let h = tiles("1m9m3p7p2s8s1z2z3z4z5z6z7z");
        let mut v = view(&h, &[]);
        v.threat = true;
        v.safe[tiles("7p")[0].kind() as usize] = true;
        assert_eq!(discard(&v).short(), "7p", "should throw the tile the riichi has passed on");
    }

    #[test]
    fn will_not_open_a_hand_with_no_yaku_in_sight() {
        // 123m 456m 99p + junk: a chi here leaves an open hand with nothing to score
        let h = tiles("1m2m3m4m5m6m9p9p1s5s9s1z");
        let v = view(&h, &[]);
        let chi = CallOption { kind: MeldKind::Chi, consumed: tiles("2s3s"), called: tiles("4s")[0] };
        assert_eq!(choose_call(&v, &[chi]), None);
    }

    #[test]
    fn pons_a_dragon() {
        // two sets, a pair and spare shapes: the dragon completes a third set
        let h = tiles("1m2m3m4m5m6m1p1p5s7s9s6z6z");
        let v = view(&h, &[]);
        let pon = CallOption { kind: MeldKind::Pon, consumed: tiles("6z6z"), called: Tile(32 * 4 + 2) };
        assert_eq!(choose_call(&v, &[pon]), Some(0));
    }
}
