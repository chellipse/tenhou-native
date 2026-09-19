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
