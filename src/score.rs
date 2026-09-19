//! Scoring: hand decomposition, yaku detection, fu and point calculation under Tenhou rules
//! (kuitan allowed, red dora, no kiriage mangan, counted yakuman, stacked yakuman, no double yakuman).
//! Produces a full breakdown so the numbers can be checked by hand.

use crate::meld::{Meld, MeldKind};
use crate::tile::{Tile, counts, short_of_kind, wind_glyph};

#[derive(Clone, Debug, Default)]
pub struct WinContext {
    /// 0 = East .. 3 = North
    pub seat_wind: u8,
    pub round_wind: u8,
    pub tsumo: bool,
    pub riichi: bool,
    pub double_riichi: bool,
    pub ippatsu: bool,
    pub haitei: bool,
    pub houtei: bool,
    pub rinshan: bool,
    pub chankan: bool,
    pub tenhou: bool,
    pub chiihou: bool,
    pub dora_indicators: Vec<Tile>,
    pub ura_indicators: Vec<Tile>,
    pub honba: u8,
    pub riichi_sticks: u8,
}

impl WinContext {
    pub fn is_dealer(&self) -> bool {
        self.seat_wind == 0
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum SetKind {
    Seq,
    Trip,
    Kan,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Set {
    pub kind: SetKind,
    /// tile kind; for sequences the lowest tile
    pub base: u8,
    pub closed: bool,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Wait {
    Ryanmen,
    Kanchan,
    Penchan,
    Shanpon,
    Tanki,
    /// special forms (chiitoi / kokushi)
    Special,
}

impl Wait {
    pub fn label(self) -> &'static str {
        match self {
            Wait::Ryanmen => "両面",
            Wait::Kanchan => "嵌張",
            Wait::Penchan => "辺張",
            Wait::Shanpon => "双碰",
            Wait::Tanki => "単騎",
            Wait::Special => "",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Score {
    /// (name, han); han is 0 for entries that only appear as yakuman names
    pub yaku: Vec<(String, u8)>,
    pub yakuman: Vec<String>,
    pub han: u8,
    pub fu: u8,
    /// (description, fu) lines that sum to the unrounded fu
    pub fu_lines: Vec<(String, u8)>,
    pub wait: Wait,
    /// human readable hand form, e.g. "123m 456p 777s 東東東 + 99s"
    pub form: String,
    pub base_points: u32,
    pub limit: &'static str,
    /// what the discarder pays on ron (honba included)
    pub ron: u32,
    /// (from the dealer, from each non-dealer) on tsumo; equal when we are dealer
    pub tsumo: (u32, u32),
    /// total gained, riichi sticks included
    pub total: u32,
}

impl Score {
    pub fn is_yakuman(&self) -> bool {
        !self.yakuman.is_empty()
    }
}

/// Score a winning hand. `closed` are the concealed tiles including the winning tile.
/// Returns None if the hand is not complete or has no yaku.
pub fn score(closed: &[Tile], melds: &[Meld], win_tile: Tile, ctx: &WinContext) -> Option<Score> {
    let c = counts(closed);
    let mut best: Option<Score> = None;
    let mut consider = |s: Score| {
        let better = match &best {
            None => true,
            Some(b) => (s.yakuman.len(), s.han, s.fu) > (b.yakuman.len(), b.han, b.fu),
        };
        if better {
            best = Some(s);
        }
    };
    let menzen = melds.iter().all(|m| m.kind == MeldKind::Ankan || m.kind == MeldKind::Nuki);
    let all_tiles: Vec<Tile> = closed.iter().copied().chain(melds.iter().flat_map(|m| m.tiles.iter().copied())).collect();

    if melds.iter().all(|m| m.kind == MeldKind::Nuki) && closed.len() == 14 {
        if let Some(s) = kokushi(&c, closed, win_tile, ctx, &all_tiles) {
            consider(s);
        }
        if let Some(s) = chiitoi(&c, closed, win_tile, ctx, &all_tiles) {
            consider(s);
        }
    }
    let meld_sets: Vec<Set> = melds
        .iter()
        .filter(|m| m.kind != MeldKind::Nuki)
        .map(|m| Set {
            kind: match m.kind {
                MeldKind::Chi => SetKind::Seq,
                MeldKind::Pon => SetKind::Trip,
                _ => SetKind::Kan,
            },
            base: m.base_kind(),
            closed: m.kind == MeldKind::Ankan,
        })
        .collect();
    for (pair, sets) in decompose(&c) {
        // every way the winning tile could have completed the hand
        let wk = win_tile.kind();
        let mut placements: Vec<(Wait, Option<usize>)> = Vec::new();
        if pair == wk {
            placements.push((Wait::Tanki, None));
        }
        for (i, s) in sets.iter().enumerate() {
            match s.kind {
                SetKind::Trip if s.base == wk => placements.push((Wait::Shanpon, Some(i))),
                SetKind::Seq if wk >= s.base && wk <= s.base + 2 => {
                    let w = if wk == s.base + 1 {
                        Wait::Kanchan
                    } else if (wk == s.base && s.base % 9 == 6) || (wk == s.base + 2 && s.base % 9 == 0) {
                        Wait::Penchan
                    } else {
                        Wait::Ryanmen
                    };
                    placements.push((w, Some(i)));
                }
                _ => {}
            }
        }
        for (wait, won_set) in placements {
            let mut all: Vec<Set> = sets.clone();
            // a triplet completed by ron is not concealed
            if let (Some(i), false, Wait::Shanpon) = (won_set, ctx.tsumo, wait) {
                all[i].closed = false;
            }
            all.extend(meld_sets.iter().copied());
            let s = score_standard(pair, &all, wait, menzen, win_tile, ctx, &all_tiles);
            if let Some(s) = s {
                consider(s);
            }
        }
    }
    best
}

/// All (pair, four sets) decompositions of 3n+2 concealed tiles.
fn decompose(c: &[u8; 34]) -> Vec<(u8, Vec<Set>)> {
    let mut out = Vec::new();
    let mut c = *c;
    for pair in 0..34 {
        if c[pair] >= 2 {
            c[pair] -= 2;
            let mut acc = Vec::new();
            sets(&mut c, 0, &mut acc, &mut |sets| out.push((pair as u8, sets.to_vec())));
            c[pair] += 2;
        }
    }
    out
}

fn sets(c: &mut [u8; 34], from: usize, acc: &mut Vec<Set>, emit: &mut dyn FnMut(&[Set])) {
    let Some(k) = (from..34).find(|&k| c[k] > 0) else {
        emit(acc);
        return;
    };
    if c[k] >= 3 {
        c[k] -= 3;
        acc.push(Set { kind: SetKind::Trip, base: k as u8, closed: true });
        sets(c, k, acc, emit);
        acc.pop();
        c[k] += 3;
    }
    if k < 27 && k % 9 <= 6 && c[k + 1] > 0 && c[k + 2] > 0 {
        c[k] -= 1;
        c[k + 1] -= 1;
        c[k + 2] -= 1;
        acc.push(Set { kind: SetKind::Seq, base: k as u8, closed: true });
        sets(c, k, acc, emit);
        acc.pop();
        c[k] += 1;
        c[k + 1] += 1;
        c[k + 2] += 1;
    }
}

fn is_yaochu(k: u8) -> bool {
    k >= 27 || k % 9 == 0 || k % 9 == 8
}

fn is_terminal(k: u8) -> bool {
    k < 27 && (k % 9 == 0 || k % 9 == 8)
}

fn suit(k: u8) -> u8 {
    if k < 27 { k / 9 } else { 3 }
}

fn dora_of(indicator: Tile) -> u8 {
    let k = indicator.kind();
    match k {
        0..=26 => (k / 9) * 9 + (k % 9 + 1) % 9,
        27..=30 => 27 + (k - 27 + 1) % 4,
        _ => 31 + (k - 31 + 1) % 3,
    }
}

fn dora_lines(all_tiles: &[Tile], ctx: &WinContext, yaku: &mut Vec<(String, u8)>) {
    let mut dora = 0u8;
    for ind in &ctx.dora_indicators {
        let d = dora_of(*ind);
        dora += all_tiles.iter().filter(|t| t.kind() == d).count() as u8;
    }
    if dora > 0 {
        yaku.push(("ドラ".into(), dora));
    }
    if ctx.riichi {
        let mut ura = 0u8;
        for ind in &ctx.ura_indicators {
            let d = dora_of(*ind);
            ura += all_tiles.iter().filter(|t| t.kind() == d).count() as u8;
        }
        if ura > 0 {
            yaku.push(("裏ドラ".into(), ura));
        }
    }
    let aka = all_tiles.iter().filter(|t| t.is_red()).count() as u8;
    if aka > 0 {
        yaku.push(("赤ドラ".into(), aka));
    }
}

fn situational(ctx: &WinContext, menzen: bool, yaku: &mut Vec<(String, u8)>) {
    if ctx.double_riichi {
        yaku.push(("両立直".into(), 2));
    } else if ctx.riichi {
        yaku.push(("立直".into(), 1));
    }
    if ctx.ippatsu && ctx.riichi {
        yaku.push(("一発".into(), 1));
    }
    if menzen && ctx.tsumo {
        yaku.push(("門前清自摸和".into(), 1));
    }
    if ctx.haitei && ctx.tsumo {
        yaku.push(("海底摸月".into(), 1));
    }
    if ctx.houtei && !ctx.tsumo {
        yaku.push(("河底撈魚".into(), 1));
    }
    if ctx.rinshan && ctx.tsumo {
        yaku.push(("嶺上開花".into(), 1));
    }
    if ctx.chankan && !ctx.tsumo {
        yaku.push(("槍槓".into(), 1));
    }
}

fn seq_label(base: u8) -> String {
    let n = base % 9 + 1;
    let suit = short_of_kind(base, false).chars().last().unwrap();
    format!("{}{}{}{}", n, n + 1, n + 2, suit)
}

fn kind_label(k: u8) -> String {
    if k >= 27 { crate::tile::honor_glyph(k).to_string() } else { short_of_kind(k, false) }
}

fn form_string(pair: u8, sets: &[Set]) -> String {
    let mut parts: Vec<String> = sets
        .iter()
        .map(|s| {
            let body = match s.kind {
                SetKind::Seq => seq_label(s.base),
                SetKind::Trip => {
                    if s.base >= 27 {
                        kind_label(s.base).repeat(3)
                    } else {
                        let t = short_of_kind(s.base, false);
                        format!("{}{}{}{}", &t[..1], &t[..1], &t[..1], &t[1..])
                    }
                }
                SetKind::Kan => {
                    if s.base >= 27 {
                        kind_label(s.base).repeat(4)
                    } else {
                        let t = short_of_kind(s.base, false);
                        format!("{}{}{}{}{}", &t[..1], &t[..1], &t[..1], &t[..1], &t[1..])
                    }
                }
            };
            if s.closed { body } else { format!("({body})") }
        })
        .collect();
    let pair_s = if pair >= 27 {
        kind_label(pair).repeat(2)
    } else {
        let t = short_of_kind(pair, false);
        format!("{}{}{}", &t[..1], &t[..1], &t[1..])
    };
    parts.push(format!("+ {pair_s}"));
    parts.join(" ")
}

#[allow(clippy::too_many_arguments)]
fn score_standard(pair: u8, sets: &[Set], wait: Wait, menzen: bool, _win_tile: Tile, ctx: &WinContext, all_tiles: &[Tile]) -> Option<Score> {
    let seqs: Vec<&Set> = sets.iter().filter(|s| s.kind == SetKind::Seq).collect();
    let trips: Vec<&Set> = sets.iter().filter(|s| s.kind != SetKind::Seq).collect();
    let kans = sets.iter().filter(|s| s.kind == SetKind::Kan).count();
    let closed_trips = trips.iter().filter(|s| s.closed).count();
    let all_kinds: Vec<u8> = sets
        .iter()
        .flat_map(|s| match s.kind {
            SetKind::Seq => vec![s.base, s.base + 1, s.base + 2],
            _ => vec![s.base],
        })
        .chain([pair])
        .collect();
    let yakuhai_pair = pair >= 31 || pair == 27 + ctx.seat_wind || pair == 27 + ctx.round_wind;

    let mut yakuman: Vec<String> = Vec::new();
    // ----- yakuman -----
    if ctx.tenhou {
        yakuman.push("天和".into());
    }
    if ctx.chiihou {
        yakuman.push("地和".into());
    }
    if closed_trips == 4 && menzen && (ctx.tsumo || wait == Wait::Tanki) {
        yakuman.push(if wait == Wait::Tanki { "四暗刻単騎".into() } else { "四暗刻".into() });
    }
    if trips.iter().filter(|s| s.base >= 31).count() == 3 {
        yakuman.push("大三元".into());
    }
    let wind_trips = trips.iter().filter(|s| (27..31).contains(&s.base)).count();
    if wind_trips == 4 {
        yakuman.push("大四喜".into());
    } else if wind_trips == 3 && (27..31).contains(&pair) {
        yakuman.push("小四喜".into());
    }
    if all_kinds.iter().all(|&k| k >= 27) {
        yakuman.push("字一色".into());
    }
    if all_kinds.iter().all(|&k| matches!(k, 19 | 20 | 21 | 23 | 25 | 32)) {
        yakuman.push("緑一色".into());
    }
    if all_kinds.iter().all(|&k| is_terminal(k)) {
        yakuman.push("清老頭".into());
    }
    if kans == 4 {
        yakuman.push("四槓子".into());
    }
    if menzen && sets.iter().all(|s| s.closed) {
        // chuuren: single suit, 1112345678999 + any
        let s0 = suit(pair);
        if s0 < 3 && all_kinds.iter().all(|&k| suit(k) == s0) {
            let c = counts(all_tiles);
            let base = s0 * 9;
            let mut pattern = [3u8, 1, 1, 1, 1, 1, 1, 1, 3];
            let mut ok = true;
            for i in 0..9 {
                let have = c[(base + i) as usize];
                if have < pattern[i as usize] {
                    ok = false;
                    break;
                }
                pattern[i as usize] = have - pattern[i as usize];
            }
            if ok && pattern.iter().sum::<u8>() == 1 {
                yakuman.push("九蓮宝燈".into());
            }
        }
    }

    let mut yaku: Vec<(String, u8)> = Vec::new();
    if yakuman.is_empty() {
        situational(ctx, menzen, &mut yaku);
        let pinfu = menzen && seqs.len() == 4 && !yakuhai_pair && wait == Wait::Ryanmen;
        if pinfu {
            yaku.push(("平和".into(), 1));
        }
        if all_kinds.iter().all(|&k| !is_yaochu(k)) {
            yaku.push(("断幺九".into(), 1));
        }
        // iipeikou / ryanpeikou
        if menzen {
            let mut bases: Vec<u8> = seqs.iter().map(|s| s.base).collect();
            bases.sort_unstable();
            let mut pairs = 0;
            let mut i = 0;
            while i + 1 < bases.len() {
                if bases[i] == bases[i + 1] {
                    pairs += 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if pairs == 2 {
                yaku.push(("二盃口".into(), 3));
            } else if pairs == 1 {
                yaku.push(("一盃口".into(), 1));
            }
        }
        for s in &trips {
            match s.base {
                31 => yaku.push(("役牌 白".into(), 1)),
                32 => yaku.push(("役牌 發".into(), 1)),
                33 => yaku.push(("役牌 中".into(), 1)),
                k if k == 27 + ctx.seat_wind => {
                    yaku.push((format!("自風 {}", wind_glyph(ctx.seat_wind)), 1));
                    if ctx.seat_wind == ctx.round_wind {
                        yaku.push((format!("場風 {}", wind_glyph(ctx.round_wind)), 1));
                    }
                }
                k if k == 27 + ctx.round_wind => yaku.push((format!("場風 {}", wind_glyph(ctx.round_wind)), 1)),
                _ => {}
            }
        }
        let open_penalty = if menzen { 0 } else { 1 };
        let all_yaochu_sets = sets.iter().all(|s| match s.kind {
            SetKind::Seq => s.base % 9 == 0 || s.base % 9 == 6,
            _ => is_yaochu(s.base),
        }) && is_yaochu(pair);
        let any_honor = all_kinds.iter().any(|&k| k >= 27);
        if all_yaochu_sets && !seqs.is_empty() {
            if any_honor {
                yaku.push(("混全帯幺九".into(), 2 - open_penalty));
            } else {
                yaku.push(("純全帯幺九".into(), 3 - open_penalty));
            }
        }
        // ittsu
        for s0 in 0..3u8 {
            let b = s0 * 9;
            if [b, b + 3, b + 6].iter().all(|&x| seqs.iter().any(|s| s.base == x)) {
                yaku.push(("一気通貫".into(), 2 - open_penalty));
                break;
            }
        }
        // sanshoku doujun
        for n in 0..7u8 {
            if [n, n + 9, n + 18].iter().all(|&x| seqs.iter().any(|s| s.base == x)) {
                yaku.push(("三色同順".into(), 2 - open_penalty));
                break;
            }
        }
        // sanshoku doukou
        for n in 0..9u8 {
            if [n, n + 9, n + 18].iter().all(|&x| trips.iter().any(|s| s.base == x)) {
                yaku.push(("三色同刻".into(), 2));
                break;
            }
        }
        if kans == 3 {
            yaku.push(("三槓子".into(), 2));
        }
        if trips.len() == 4 {
            yaku.push(("対々和".into(), 2));
        }
        if closed_trips == 3 {
            yaku.push(("三暗刻".into(), 2));
        }
        if trips.iter().filter(|s| s.base >= 31).count() == 2 && pair >= 31 {
            yaku.push(("小三元".into(), 2));
        }
        if all_kinds.iter().all(|&k| is_yaochu(k)) && seqs.is_empty() {
            yaku.push(("混老頭".into(), 2));
        }
        // flushes
        let suits: Vec<u8> = all_kinds.iter().map(|&k| suit(k)).collect();
        let number_suits: Vec<u8> = suits.iter().copied().filter(|&s| s < 3).collect();
        if !number_suits.is_empty() && number_suits.iter().all(|&s| s == number_suits[0]) {
            if any_honor {
                yaku.push(("混一色".into(), 3 - open_penalty));
            } else {
                yaku.push(("清一色".into(), 6 - open_penalty));
            }
        }
        if yaku.is_empty() {
            return None;
        }
        dora_lines(all_tiles, ctx, &mut yaku);
    }

    // ----- fu -----
    let mut fu_lines: Vec<(String, u8)> = Vec::new();
    let pinfu = yaku.iter().any(|(n, _)| n == "平和");
    if pinfu && ctx.tsumo {
        fu_lines.push(("平和ツモ".into(), 20));
    } else if pinfu {
        fu_lines.push(("副底".into(), 20));
        fu_lines.push(("門前ロン".into(), 10));
    } else {
        fu_lines.push(("副底".into(), 20));
        if menzen && !ctx.tsumo {
            fu_lines.push(("門前ロン".into(), 10));
        }
        if ctx.tsumo {
            fu_lines.push(("ツモ".into(), 2));
        }
        for s in &trips {
            let base = if s.kind == SetKind::Kan { 8 } else { 2 };
            let mut f = base;
            if is_yaochu(s.base) {
                f *= 2;
            }
            if s.closed {
                f *= 2;
            }
            let what = match (s.kind == SetKind::Kan, s.closed) {
                (true, true) => "暗槓",
                (true, false) => "明槓",
                (false, true) => "暗刻",
                (false, false) => "明刻",
            };
            fu_lines.push((format!("{what} {}", kind_label(s.base)), f));
        }
        if pair >= 31 {
            fu_lines.push((format!("雀頭 {}", kind_label(pair)), 2));
        } else if (27..31).contains(&pair) {
            let mut f = 0;
            if pair == 27 + ctx.seat_wind {
                f += 2;
            }
            if pair == 27 + ctx.round_wind {
                f += 2;
            }
            if f > 0 {
                fu_lines.push((format!("雀頭 {}", kind_label(pair)), f));
            }
        }
        match wait {
            Wait::Kanchan | Wait::Penchan | Wait::Tanki => fu_lines.push((format!("{}待ち", wait.label()), 2)),
            _ => {}
        }
        let raw: u32 = fu_lines.iter().map(|(_, f)| *f as u32).sum();
        if !menzen && raw == 20 {
            fu_lines.push(("食い平和形".into(), 10));
        }
    }
    let raw: u32 = fu_lines.iter().map(|(_, f)| *f as u32).sum();
    let fu = (raw.div_ceil(10) * 10) as u8;

    let han: u8 = yaku.iter().map(|(_, h)| h).sum();
    let mut s = Score {
        yaku,
        yakuman,
        han,
        fu,
        fu_lines,
        wait,
        form: form_string(pair, sets),
        base_points: 0,
        limit: "",
        ron: 0,
        tsumo: (0, 0),
        total: 0,
    };
    points(&mut s, ctx);
    Some(s)
}

fn chiitoi(c: &[u8; 34], _closed: &[Tile], _win_tile: Tile, ctx: &WinContext, all_tiles: &[Tile]) -> Option<Score> {
    if c.iter().filter(|&&x| x == 2).count() != 7 {
        return None;
    }
    let mut yaku = Vec::new();
    situational(ctx, true, &mut yaku);
    yaku.push(("七対子".into(), 2));
    let kinds: Vec<u8> = (0..34u8).filter(|&k| c[k as usize] == 2).collect();
    if kinds.iter().all(|&k| !is_yaochu(k)) {
        yaku.push(("断幺九".into(), 1));
    }
    let any_honor = kinds.iter().any(|&k| k >= 27);
    let ns: Vec<u8> = kinds.iter().map(|&k| suit(k)).filter(|&s| s < 3).collect();
    if !ns.is_empty() && ns.iter().all(|&s| s == ns[0]) {
        yaku.push((if any_honor { "混一色" } else { "清一色" }.into(), if any_honor { 3 } else { 6 }));
    }
    if kinds.iter().all(|&k| is_yaochu(k)) {
        yaku.push(("混老頭".into(), 2));
    }
    let mut yakuman = Vec::new();
    if kinds.iter().all(|&k| k >= 27) {
        yakuman.push("字一色".into());
    }
    if yakuman.is_empty() {
        dora_lines(all_tiles, ctx, &mut yaku);
    }
    let han = yaku.iter().map(|(_, h)| h).sum();
    let form = kinds.iter().map(|&k| format!("{}{}", kind_label(k), if k >= 27 { kind_label(k) } else { String::new() })).collect::<Vec<_>>().join(" ");
    let mut s = Score {
        yaku,
        yakuman,
        han,
        fu: 25,
        fu_lines: vec![("七対子".into(), 25)],
        wait: Wait::Special,
        form,
        base_points: 0,
        limit: "",
        ron: 0,
        tsumo: (0, 0),
        total: 0,
    };
    points(&mut s, ctx);
    Some(s)
}

fn kokushi(c: &[u8; 34], _closed: &[Tile], win_tile: Tile, ctx: &WinContext, _all_tiles: &[Tile]) -> Option<Score> {
    const YAOCHU: [usize; 13] = [0, 8, 9, 17, 18, 26, 27, 28, 29, 30, 31, 32, 33];
    let mut pair = None;
    for &k in &YAOCHU {
        match c[k] {
            1 => {}
            2 => pair = Some(k),
            _ => return None,
        }
    }
    let pair = pair?;
    if c.iter().enumerate().any(|(k, &x)| x > 0 && !YAOCHU.contains(&k)) {
        return None;
    }
    let thirteen = win_tile.kind() as usize == pair;
    let mut yakuman = vec![if thirteen { "国士無双１３面".to_string() } else { "国士無双".to_string() }];
    if ctx.tenhou {
        yakuman.insert(0, "天和".into());
    }
    if ctx.chiihou {
        yakuman.insert(0, "地和".into());
    }
    let mut s = Score {
        yaku: Vec::new(),
        yakuman,
        han: 0,
        fu: 30,
        fu_lines: Vec::new(),
        wait: Wait::Special,
        form: "国士無双".into(),
        base_points: 0,
        limit: "",
        ron: 0,
        tsumo: (0, 0),
        total: 0,
    };
    points(&mut s, ctx);
    Some(s)
}

fn round100(x: u32) -> u32 {
    x.div_ceil(100) * 100
}

fn points(s: &mut Score, ctx: &WinContext) {
    let (base, limit): (u32, &'static str) = if !s.yakuman.is_empty() {
        (8000 * s.yakuman.len() as u32, if s.yakuman.len() > 1 { "役満×複" } else { "役満" })
    } else {
        match s.han {
            0..=4 => {
                let b = s.fu as u32 * 2u32.pow(s.han as u32 + 2);
                if b >= 2000 { (2000, "満貫") } else { (b, "") }
            }
            5 => (2000, "満貫"),
            6 | 7 => (3000, "跳満"),
            8..=10 => (4000, "倍満"),
            11 | 12 => (6000, "三倍満"),
            _ => (8000, "数え役満"),
        }
    };
    s.base_points = base;
    s.limit = limit;
    let honba = ctx.honba as u32;
    let sticks = ctx.riichi_sticks as u32 * 1000;
    if ctx.is_dealer() {
        s.ron = round100(base * 6) + honba * 300;
        let each = round100(base * 2) + honba * 100;
        s.tsumo = (each, each);
        s.total = if ctx.tsumo { each * 3 } else { s.ron } + sticks;
    } else {
        s.ron = round100(base * 4) + honba * 300;
        let dealer = round100(base * 2) + honba * 100;
        let other = round100(base) + honba * 100;
        s.tsumo = (dealer, other);
        s.total = if ctx.tsumo { dealer + other * 2 } else { s.ron } + sticks;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tile::parse_list;

    fn tiles(s: &str) -> Vec<Tile> {
        // "123m456p" style shorthand, copies chosen to avoid red fives
        let mut out = Vec::new();
        let mut nums = Vec::new();
        for ch in s.chars() {
            match ch {
                '0'..='9' => nums.push(ch.to_digit(10).unwrap() as u8),
                'm' | 'p' | 's' | 'z' => {
                    let off = match ch {
                        'm' => 0,
                        'p' => 9,
                        's' => 18,
                        _ => 27,
                    };
                    for n in nums.drain(..) {
                        let kind = if ch == 'z' { 26 + n } else { off + n - 1 };
                        // pick the next unused copy
                        let used = out.iter().filter(|t: &&Tile| t.kind() == kind).count() as u8;
                        out.push(Tile(kind * 4 + (1 + used) % 4));
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn ctx() -> WinContext {
        WinContext { seat_wind: 1, round_wind: 0, ..Default::default() }
    }

    #[test]
    fn pinfu_tsumo_is_20_fu() {
        let hand = tiles("234m567p234567s99s");
        let win = hand.iter().copied().find(|t| t.short() == "4s").unwrap();
        let c = WinContext { tsumo: true, riichi: true, ..ctx() };
        let s = score(&hand, &[], win, &c).unwrap();
        assert!(s.yaku.iter().any(|(n, _)| n == "平和"), "{:?}", s.yaku);
        assert_eq!(s.fu, 20);
        assert_eq!(s.han, 3); // riichi + tsumo + pinfu
        assert_eq!(s.tsumo, (1300, 700));
    }

    #[test]
    fn closed_ron_terminal_triplet_fu() {
        // 111m 234p 567s 789s 55z, tsumo on 5z (tanki): tsumo yaku; fu 20 + 2 tsumo + 8 closed terminal triplet + 2 pair(白) + 2 tanki = 34 -> 40
        let hand = tiles("111m234p567s789s55z");
        let win = hand.iter().copied().find(|t| t.kind() == 31).unwrap();
        let c = WinContext { tsumo: true, ..ctx() };
        let s = score(&hand, &[], win, &c).unwrap();
        assert_eq!(s.fu, 40, "{:?}", s.fu_lines);
        assert_eq!(s.han, 1);
        assert_eq!(s.tsumo, (700, 400));
    }

    #[test]
    fn no_yaku_returns_none() {
        // 123m 456p 789s 234s 99p, closed ron on 3m (penchan, so no pinfu): no yaku
        let hand = tiles("123m456p789s234s99p");
        let win = hand.iter().copied().find(|t| t.short() == "3m").unwrap();
        // kanchan-free? 123m won on 3m is penchan -> no pinfu; closed ron with no yaku
        assert!(score(&hand, &[], win, &ctx()).is_none());
    }

    #[test]
    fn yakuhai_fu_and_points() {
        // 東東東(seat wind of seat 1? seat_wind=1 is 南) use 南南南 + 234m 567p 678s 99m, ron on 9m tanki
        let hand = tiles("222z234m567p678s99m");
        let win = hand.iter().copied().find(|t| t.short() == "9m").unwrap();
        let s = score(&hand, &[], win, &ctx()).unwrap();
        assert!(s.yaku.iter().any(|(n, _)| n == "自風 南"));
        // fu: 20 + 10 menzen ron + 8 closed honor triplet + 2 tanki = 40
        assert_eq!(s.fu, 40);
        assert_eq!(s.han, 1);
        assert_eq!(s.ron, 1300);
    }

    #[test]
    fn chiitoi_and_limits() {
        let hand = tiles("1133m5577p2299s44z");
        let win = hand.iter().copied().find(|t| t.short() == "北").unwrap();
        let c = WinContext { riichi: true, tsumo: true, ..ctx() };
        let s = score(&hand, &[], win, &c).unwrap();
        assert_eq!(s.fu, 25);
        assert_eq!(s.han, 4); // riichi + tsumo + chiitoi
        assert_eq!(s.base_points, 1600); // 25 * 2^(4+2)
        assert_eq!(s.ron, 6400);
        assert_eq!(s.tsumo, (3200, 1600));
    }

    #[test]
    fn dealer_mangan() {
        let hand = tiles("234m234m567p678s99s");
        let win = hand.iter().copied().find(|t| t.short() == "9s").unwrap();
        let c = WinContext { seat_wind: 0, round_wind: 0, riichi: true, tsumo: true, ippatsu: true, ..Default::default() };
        let s = score(&hand, &[], win, &c).unwrap();
        // riichi 1 + ippatsu 1 + tsumo 1 + iipeikou 1 = 4 han, tanki wait 20+2+2 = 24 -> 30 fu
        assert_eq!(s.han, 4);
        assert_eq!(s.fu, 30);
        assert_eq!(s.limit, "");
        assert_eq!(s.base_points, 1920);
        assert_eq!(s.tsumo, (3900, 3900)); // dealer: 1920*2 rounded up
        // and a real dealer mangan: indicator 5p makes 6p dora, of which the hand holds one
        let c2 = WinContext { dora_indicators: vec![Tile(13 * 4 + 1)], ..c };
        let s2 = score(&hand, &[], win, &c2).unwrap();
        assert_eq!(s2.han, 5);
        assert_eq!(s2.limit, "満貫");
        assert_eq!(s2.tsumo, (4000, 4000));
    }

    #[test]
    fn decode_list_helper() {
        assert_eq!(parse_list("1,2").len(), 2);
    }
}
