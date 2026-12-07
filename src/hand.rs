//! Hand shape analysis on tile-kind counts: completeness, tenpai and waits.
//! Only used to help the player (riichi candidates, wait display); the server has final say.

/// Whether 3n+2 tiles form a complete hand (standard, seven pairs or thirteen orphans).
pub fn is_complete(counts: &[u8; 34]) -> bool {
    let total: u32 = counts.iter().map(|&c| c as u32).sum();
    if total % 3 != 2 {
        return false;
    }
    if total == 14 && (is_chiitoi(counts) || is_kokushi(counts)) {
        return true;
    }
    let mut c = *counts;
    for pair in 0..34 {
        if c[pair] >= 2 {
            c[pair] -= 2;
            let ok = melds_only(&mut c);
            c[pair] += 2;
            if ok {
                return true;
            }
        }
    }
    false
}

fn melds_only(c: &mut [u8; 34]) -> bool {
    let Some(k) = (0..34).find(|&k| c[k] > 0) else { return true };
    // triplet
    if c[k] >= 3 {
        c[k] -= 3;
        let ok = melds_only(c);
        c[k] += 3;
        if ok {
            return true;
        }
    }
    // sequence
    if k < 27 && k % 9 <= 6 && c[k + 1] > 0 && c[k + 2] > 0 {
        c[k] -= 1;
        c[k + 1] -= 1;
        c[k + 2] -= 1;
        let ok = melds_only(c);
        c[k] += 1;
        c[k + 1] += 1;
        c[k + 2] += 1;
        if ok {
            return true;
        }
    }
    false
}

fn is_chiitoi(counts: &[u8; 34]) -> bool {
    counts.iter().filter(|&&c| c == 2).count() == 7
}

const YAOCHU: [usize; 13] = [0, 8, 9, 17, 18, 26, 27, 28, 29, 30, 31, 32, 33];

fn is_kokushi(counts: &[u8; 34]) -> bool {
    let mut pair = false;
    for &k in &YAOCHU {
        match counts[k] {
            0 => return false,
            2 => pair = true,
            1 => {}
            _ => return false,
        }
    }
    pair && counts.iter().enumerate().all(|(k, &c)| c == 0 || YAOCHU.contains(&k))
}

/// Tile kinds that would complete a 3n+1 hand.
pub fn waits(counts: &[u8; 34]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut c = *counts;
    for k in 0..34 {
        if c[k] < 4 {
            c[k] += 1;
            if is_complete(&c) {
                out.push(k as u8);
            }
            c[k] -= 1;
        }
    }
    out
}

pub fn is_tenpai(counts: &[u8; 34]) -> bool {
    !waits(counts).is_empty()
}

/// Shanten number (0 = tenpai, -1 = complete) for `counts` with `melds` declared sets.
pub fn shanten(counts: &[u8; 34], melds: usize) -> i8 {
    let total: u32 = counts.iter().map(|&c| c as u32).sum();
    let mut best = standard_shanten(counts, melds);
    if melds == 0 && total >= 13 {
        best = best.min(chiitoi_shanten(counts)).min(kokushi_shanten(counts));
    }
    best
}

/// Shanten and ukeire of `c` with `melds` sets down: how far the hand is from tenpai, and how
/// many of the `unseen` tiles would bring it a step closer (or win, from tenpai).
pub fn ukeire(c: &[u8; 34], melds: usize, unseen: &[u8; 34]) -> (i8, u32) {
    (shanten(c, melds), improving(c, melds, unseen).iter().map(|&(_, n)| n as u32).sum())
}

/// Tile kinds that reduce shanten for `c`, including winning draws, with their `unseen` counts.
/// Counts sum to ukeire; exhausted kinds remain listed with zero counts.
pub fn improving(c: &[u8; 34], melds: usize, unseen: &[u8; 34]) -> Vec<(u8, u8)> {
    let s = shanten(c, melds);
    let mut c = *c;
    let mut out = Vec::new();
    for k in 0..34 {
        if c[k] < 4 {
            c[k] += 1;
            if shanten(&c, melds) < s {
                out.push((k as u8, unseen[k]));
            }
            c[k] -= 1;
        }
    }
    out
}

/// Seven pairs or thirteen orphans when its shanten is strictly lower than the standard form.
pub fn special_form(c: &[u8; 34], melds: usize) -> Option<&'static str> {
    let total: u32 = c.iter().map(|&x| x as u32).sum();
    if melds > 0 || total < 13 {
        return None;
    }
    let standard = standard_shanten(c, melds);
    if kokushi_shanten(c) < standard.min(chiitoi_shanten(c)) {
        Some("国士無双")
    } else if chiitoi_shanten(c) < standard {
        Some("七対子")
    } else {
        None
    }
}

/// One possible discard, judged on speed alone: the shanten it leaves and the ukeire after it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    pub kind: u8,
    pub shanten: i8,
    pub ukeire: u32,
}

impl Cut {
    /// As fast as `other`: no further from tenpai, and as many tiles to get closer.
    pub fn as_fast_as(&self, other: &Cut) -> bool {
        self.shanten <= other.shanten && (self.shanten < other.shanten || self.ukeire >= other.ukeire)
    }
}

/// Every discard from `c` (a hand holding a tile to throw) that `allowed` lets us make, one per
/// kind, fastest first: fewest shanten, then the most unseen tiles that improve the hand. This is
/// the usual measure of tile efficiency; it looks one draw ahead and knows nothing of value.
pub fn cuts(c: &[u8; 34], melds: usize, unseen: &[u8; 34], allowed: impl Fn(u8) -> bool) -> Vec<Cut> {
    let mut v: Vec<Cut> = (0..34u8)
        .filter(|&k| c[k as usize] > 0 && allowed(k))
        .map(|k| {
            let mut after = *c;
            after[k as usize] -= 1;
            let (shanten, ukeire) = ukeire(&after, melds, unseen);
            Cut { kind: k, shanten, ukeire }
        })
        .collect();
    v.sort_by_key(|c| (c.shanten, std::cmp::Reverse(c.ukeire), c.kind));
    v
}

fn chiitoi_shanten(c: &[u8; 34]) -> i8 {
    let pairs = c.iter().filter(|&&x| x >= 2).count() as i8;
    let kinds = c.iter().filter(|&&x| x >= 1).count() as i8;
    6 - pairs + (7 - kinds).max(0)
}

fn kokushi_shanten(c: &[u8; 34]) -> i8 {
    let mut have = 0i8;
    let mut pair = false;
    for &k in &YAOCHU {
        if c[k] >= 1 {
            have += 1;
        }
        if c[k] >= 2 {
            pair = true;
        }
    }
    13 - have - if pair { 1 } else { 0 }
}

fn standard_shanten(counts: &[u8; 34], melds: usize) -> i8 {
    let mut c = *counts;
    let mut best = 8i8;
    // try every pair (and no pair)
    search(&mut c, 0, melds as i8, 0, 0, false, &mut best);
    for p in 0..34 {
        if c[p] >= 2 {
            c[p] -= 2;
            search(&mut c, 0, melds as i8, 0, 0, true, &mut best);
            c[p] += 2;
        }
    }
    best
}

fn search(c: &mut [u8; 34], from: usize, sets: i8, partial: i8, _depth: u8, pair: bool, best: &mut i8) {
    let Some(k) = (from..34).find(|&k| c[k] > 0) else {
        let s = (8 - 2 * sets - partial - if pair { 1 } else { 0 }).max(-1);
        let s = if sets + partial > 4 { s + (sets + partial - 4) } else { s };
        if s < *best {
            *best = s;
        }
        return;
    };
    // complete set
    if c[k] >= 3 {
        c[k] -= 3;
        search(c, k, sets + 1, partial, 0, pair, best);
        c[k] += 3;
    }
    if k < 27 && k % 9 <= 6 && c[k + 1] > 0 && c[k + 2] > 0 {
        c[k] -= 1;
        c[k + 1] -= 1;
        c[k + 2] -= 1;
        search(c, k, sets + 1, partial, 0, pair, best);
        c[k] += 1;
        c[k + 1] += 1;
        c[k + 2] += 1;
    }
    // partial set (only useful while sets + partial < 4)
    if sets + partial < 4 {
        if c[k] >= 2 {
            c[k] -= 2;
            search(c, k, sets, partial + 1, 0, pair, best);
            c[k] += 2;
        }
        if k < 27 && k % 9 <= 7 && c[k + 1] > 0 {
            c[k] -= 1;
            c[k + 1] -= 1;
            search(c, k, sets, partial + 1, 0, pair, best);
            c[k] += 1;
            c[k + 1] += 1;
        }
        if k < 27 && k % 9 <= 6 && c[k + 2] > 0 {
            c[k] -= 1;
            c[k + 2] -= 1;
            search(c, k, sets, partial + 1, 0, pair, best);
            c[k] += 1;
            c[k + 2] += 1;
        }
    }
    // skip this tile (isolated)
    c[k] -= 1;
    search(c, k, sets, partial, 0, pair, best);
    c[k] += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts_from(kinds: &[u8]) -> [u8; 34] {
        let mut c = [0u8; 34];
        for &k in kinds {
            c[k as usize] += 1;
        }
        c
    }

    /// Four of everything unseen, less what the hand itself holds.
    fn unseen_but(c: &[u8; 34]) -> [u8; 34] {
        std::array::from_fn(|k| 4 - c[k])
    }

    #[test]
    fn the_fastest_cut_throws_the_isolated_tile() {
        // 123456789m 11p 57p 9s: the 9s leaves tenpai on the 6p, anything else goes back a step
        let c = counts_from(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 13, 15, 26]);
        let cuts = cuts(&c, 0, &unseen_but(&c), |_| true);
        assert_eq!(cuts[0], Cut { kind: 26, shanten: 0, ukeire: 4 });
        assert!(cuts[1..].iter().all(|x| !x.as_fast_as(&cuts[0])));
    }

    #[test]
    fn ukeire_counts_only_tiles_still_unseen() {
        // the same tenpai with every 6p already on the table: still tenpai, nothing to draw
        let c = counts_from(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 13, 15]);
        let mut unseen = unseen_but(&c);
        unseen[14] = 0;
        assert_eq!(ukeire(&c, 0, &unseen), (0, 0));
    }

    #[test]
    fn a_wider_wait_beats_a_narrower_one_at_the_same_shanten() {
        // 2345m 9m 456p 789s 11z 4z, one step from tenpai whichever floater goes. Throwing
        // the 北 or the 9m keeps the 2345m block, which almost any manzu improves; throwing
        // the 2m leaves only the two floaters to pair up or connect to
        let c = counts_from(&[1, 2, 3, 4, 8, 12, 13, 14, 24, 25, 26, 27, 27, 30]);
        let cuts = cuts(&c, 0, &unseen_but(&c), |_| true);
        let best = cuts[0];
        assert!([8, 30].contains(&best.kind), "{cuts:?}");
        let two = cuts.iter().find(|x| x.kind == 1).unwrap();
        assert!(best.as_fast_as(two) && !two.as_fast_as(&best), "{cuts:?}");
    }

    #[test]
    fn the_improving_draws_add_up_to_the_ukeire() {
        // 123456789m 11p 57p: tenpai on 6p only, with two copies already seen.
        let c = counts_from(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 13, 15]);
        let mut unseen = unseen_but(&c);
        unseen[14] = 2;
        assert_eq!(improving(&c, 0, &unseen), vec![(14, 2)]);
        assert_eq!(ukeire(&c, 0, &unseen), (0, 2));
        // Exhausted 6p remains listed with a zero count.
        unseen[14] = 0;
        assert_eq!(improving(&c, 0, &unseen), vec![(14, 0)]);
    }

    #[test]
    fn six_pairs_count_as_seven_pairs() {
        // 11m 33m 55p 77p 99s 11z 2z: chiitoi tenpai, below standard-form shanten.
        let c = counts_from(&[0, 0, 2, 2, 13, 13, 15, 15, 26, 26, 27, 27, 28]);
        assert_eq!(special_form(&c, 0), Some("七対子"));
        let plain = counts_from(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 13, 15]);
        assert_eq!(special_form(&plain, 0), None);
    }

    #[test]
    fn barred_tiles_are_not_candidates() {
        let c = counts_from(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 13, 15, 26]);
        let cuts = cuts(&c, 0, &unseen_but(&c), |k| k != 26);
        assert!(cuts.iter().all(|x| x.kind != 26));
        // one candidate per kind held: 1-9m, 1p, 5p, 7p, and the barred 9s left out
        assert_eq!(cuts.len(), 12);
    }

    #[test]
    fn complete_standard() {
        // 123m 456p 789s 111z 22z  (kinds: 0 1 2, 12 13 14, 24 25 26, 27x3, 28x2)
        let c = counts_from(&[0, 1, 2, 12, 13, 14, 24, 25, 26, 27, 27, 27, 28, 28]);
        assert!(is_complete(&c));
    }

    #[test]
    fn waits_of_ryanmen() {
        // 23m 456p 789s 111z 22z -> waits 1m 4m
        let c = counts_from(&[1, 2, 12, 13, 14, 24, 25, 26, 27, 27, 27, 28, 28]);
        assert_eq!(waits(&c), vec![0, 3]);
    }

    #[test]
    fn shanten_numbers() {
        // tenpai
        assert_eq!(shanten(&counts_from(&[1, 2, 12, 13, 14, 24, 25, 26, 27, 27, 27, 28, 28]), 0), 0);
        // complete
        assert_eq!(shanten(&counts_from(&[0, 1, 2, 12, 13, 14, 24, 25, 26, 27, 27, 27, 28, 28]), 0), -1);
        // one away: 123m 456p 789s 11z 3s 6s (need a set)
        assert_eq!(shanten(&counts_from(&[0, 1, 2, 12, 13, 14, 24, 25, 26, 27, 27, 20, 23]), 0), 1);
        // with one meld and 10 tiles: 123m 456p 11z 3s 6s -> 1
        assert_eq!(shanten(&counts_from(&[0, 1, 2, 12, 13, 14, 27, 27, 20, 23]), 1), 1);
        // chiitoi 6 pairs + 1 = tenpai
        assert_eq!(shanten(&counts_from(&[0, 0, 3, 3, 9, 9, 15, 15, 20, 20, 30, 30, 33]), 0), 0);
    }

    #[test]
    fn chiitoi_and_kokushi() {
        assert!(is_complete(&counts_from(&[0, 0, 3, 3, 9, 9, 15, 15, 20, 20, 30, 30, 33, 33])));
        assert!(is_complete(&counts_from(&[0, 8, 9, 17, 18, 26, 27, 28, 29, 30, 31, 32, 33, 33])));
        assert!(!is_complete(&counts_from(&[0, 8, 9, 17, 18, 26, 27, 28, 29, 30, 31, 32, 33, 1])));
    }
}
