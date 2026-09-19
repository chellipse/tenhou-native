//! Table state reconstructed from server messages. Seats are relative: 0 = us,
//! 1 = shimocha (right), 2 = toimen (across), 3 = kamicha (left).

use crate::hand;
use crate::meld::{self, Meld, MeldKind};
use crate::protocol::{AgariData, InitData, RyuukyokuData, ServerMsg, gametype};
use crate::tile::{Tile, counts};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct Discard {
    pub tile: Tile,
    pub tsumogiri: bool,
    pub riichi: bool,
    pub called: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Player {
    pub name: String,
    pub dan: i32,
    pub rate: f32,
    pub score: i32,
    pub riichi: bool,
    /// REACH step 1 seen; the next discard is the riichi tile.
    pub riichi_declaring: bool,
    pub discards: Vec<Discard>,
    pub melds: Vec<Meld>,
    pub connected: bool,
    /// Concealed tile count (opponents only; ours is `hand.len()`).
    pub concealed: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Lobby,
    Queued,
    Starting,
    Playing,
    RoundEnd,
    GameOver,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PendingKind {
    /// We must discard (after a draw, or after calling pon/chi).
    OurTurn { drawn: Option<Tile> },
    /// Someone discarded (or added a kan) and we may claim it.
    Claim { tile: Tile, from: u8 },
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub kind: PendingKind,
    pub offers: u8,
    pub since: Instant,
}

#[derive(Clone, Debug)]
pub enum RoundResult {
    Agari(AgariData),
    Ryuukyoku(RyuukyokuData),
}

#[derive(Clone, Debug)]
pub struct GameState {
    pub phase: Phase,
    pub players: [Player; 4],
    pub player_count: usize,
    /// Our concealed tiles, sorted, excluding the freshly drawn one.
    pub hand: Vec<Tile>,
    pub drawn: Option<Tile>,
    pub round: u8,
    pub honba: u8,
    pub riichi_sticks: u8,
    pub dora_indicators: Vec<Tile>,
    pub oya: u8,
    pub wall_remaining: i32,
    pub pending: Option<Pending>,
    pub riichi_pending: bool,
    pub furiten: bool,
    pub last_result: Option<RoundResult>,
    pub final_scores: Option<Vec<(i32, f32)>>,
    pub game_type: u32,
    pub lobby: u32,
    pub log_id: Option<String>,
    pub uname: String,
    pub last_error: Option<u32>,
}

impl Default for GameState {
    fn default() -> Self {
        GameState {
            phase: Phase::Lobby,
            players: Default::default(),
            player_count: 4,
            hand: Vec::new(),
            drawn: None,
            round: 0,
            honba: 0,
            riichi_sticks: 0,
            dora_indicators: Vec::new(),
            oya: 0,
            wall_remaining: 70,
            pending: None,
            riichi_pending: false,
            furiten: false,
            last_result: None,
            final_scores: None,
            game_type: 0,
            lobby: 0,
            log_id: None,
            uname: String::new(),
            last_error: None,
        }
    }
}

impl GameState {
    pub fn is_sanma(&self) -> bool {
        self.game_type & gametype::SANMA != 0
    }

    pub fn is_fast(&self) -> bool {
        self.game_type & gametype::FAST != 0
    }

    /// Seat wind (0 = East) of a relative seat.
    pub fn seat_wind(&self, seat: u8) -> u8 {
        (seat + 4 - self.oya) % 4
    }

    pub fn round_wind(&self) -> u8 {
        self.round / 4
    }

    pub fn kyoku(&self) -> u8 {
        self.round % 4 + 1
    }

    /// Time limit for the current decision: (base, bank) seconds.
    pub fn time_limit(&self) -> (u32, u32) {
        if self.is_fast() { (3, 5) } else { (5, 10) }
    }

    pub fn all_tiles(&self) -> Vec<Tile> {
        let mut v = self.hand.clone();
        v.extend(self.drawn);
        v
    }

    pub fn apply(&mut self, msg: &ServerMsg) {
        match msg {
            ServerMsg::Helo { uname, .. } => self.uname = uname.clone(),
            ServerMsg::Rejoin { .. } => self.phase = Phase::Queued,
            ServerMsg::Go { game_type, lobby, .. } => {
                self.game_type = *game_type;
                self.lobby = *lobby;
                self.player_count = if self.is_sanma() { 3 } else { 4 };
                self.phase = Phase::Starting;
                self.final_scores = None;
            }
            ServerMsg::Un { names, dan, rate } => {
                let full = names.iter().filter(|n| n.is_some()).count() >= 3;
                for i in 0..4 {
                    if let Some(Some(n)) = names.get(i) {
                        if full {
                            self.players[i].name = n.clone();
                            self.players[i].dan = dan.get(i).copied().unwrap_or(0);
                            self.players[i].rate = rate.get(i).copied().unwrap_or(0.0);
                        }
                        self.players[i].connected = true;
                    }
                }
            }
            ServerMsg::Taikyoku { oya, log } => {
                self.oya = *oya;
                self.log_id = log.clone();
                for p in &mut self.players {
                    p.connected = true;
                }
            }
            ServerMsg::Init(d) => self.start_round(d),
            ServerMsg::Draw { who, tile, offers } => {
                self.wall_remaining -= 1;
                if *who == 0 {
                    self.drawn = *tile;
                    self.pending = Some(Pending {
                        kind: PendingKind::OurTurn { drawn: *tile },
                        offers: *offers,
                        since: Instant::now(),
                    });
                } else {
                    self.players[*who as usize].concealed += 1;
                }
            }
            ServerMsg::Discard { who, tile, tsumogiri, offers } => {
                let who = *who as usize;
                let riichi = std::mem::take(&mut self.players[who].riichi_declaring);
                self.players[who].discards.push(Discard { tile: *tile, tsumogiri: *tsumogiri, riichi, called: false });
                if who == 0 {
                    self.remove_from_hand(*tile);
                    if let Some(d) = self.drawn.take() {
                        self.hand.push(d);
                        self.hand.sort();
                    }
                    self.pending = None;
                    self.riichi_pending = false;
                } else {
                    self.players[who].concealed = self.players[who].concealed.saturating_sub(1);
                    self.pending = (*offers != 0).then(|| Pending {
                        kind: PendingKind::Claim { tile: *tile, from: who as u8 },
                        offers: *offers,
                        since: Instant::now(),
                    });
                }
            }
            ServerMsg::Naki { who, m, offers } => {
                let who = *who as usize;
                let meld = meld::decode(*m);
                // grey out the claimed discard
                if let Some(called) = meld.called {
                    let from = (who as u8 + meld.from) % 4;
                    if let Some(d) = self.players[from as usize].discards.iter_mut().rev().find(|d| d.tile == called) {
                        d.called = true;
                    }
                }
                if who == 0 {
                    self.apply_own_meld(&meld);
                } else {
                    let p = &mut self.players[who];
                    match meld.kind {
                        MeldKind::Kakan => {
                            p.concealed = p.concealed.saturating_sub(1);
                            if let Some(existing) = p.melds.iter_mut().find(|x| x.kind == MeldKind::Pon && x.base_kind() == meld.base_kind()) {
                                *existing = meld.clone();
                            } else {
                                p.melds.push(meld.clone());
                            }
                        }
                        MeldKind::Ankan => {
                            p.concealed = p.concealed.saturating_sub(4);
                            p.melds.push(meld.clone());
                        }
                        MeldKind::Nuki => {
                            p.concealed = p.concealed.saturating_sub(1);
                            p.melds.push(meld.clone());
                        }
                        MeldKind::Chi | MeldKind::Pon => {
                            p.concealed = p.concealed.saturating_sub(2);
                            p.melds.push(meld.clone());
                        }
                        MeldKind::Daiminkan => {
                            p.concealed = p.concealed.saturating_sub(3);
                            p.melds.push(meld.clone());
                        }
                    }
                    self.pending = (*offers != 0).then(|| Pending {
                        kind: PendingKind::Claim {
                            tile: meld.called.or(meld.tiles.last().copied()).unwrap_or(Tile(0)),
                            from: who as u8,
                        },
                        offers: *offers,
                        since: Instant::now(),
                    });
                }
            }
            ServerMsg::Reach { who, step, scores } => {
                let p = &mut self.players[*who as usize];
                match step {
                    1 => p.riichi_declaring = true,
                    _ => {
                        p.riichi = true;
                        self.riichi_sticks += 1;
                        if let Some(s) = scores {
                            for i in 0..4 {
                                self.players[i].score = s[i] * 100;
                            }
                        }
                    }
                }
            }
            ServerMsg::Dora { tile } => self.dora_indicators.push(*tile),
            ServerMsg::Agari(a) => {
                self.apply_scores(&a.sc);
                self.pending = None;
                self.drawn = None;
                self.last_result = Some(RoundResult::Agari(a.clone()));
                self.phase = if a.owari.is_some() { Phase::GameOver } else { Phase::RoundEnd };
                self.final_scores = a.owari.clone();
            }
            ServerMsg::Ryuukyoku(r) => {
                self.apply_scores(&r.sc);
                self.pending = None;
                self.drawn = None;
                self.last_result = Some(RoundResult::Ryuukyoku(r.clone()));
                self.phase = if r.owari.is_some() { Phase::GameOver } else { Phase::RoundEnd };
                self.final_scores = r.owari.clone();
            }
            ServerMsg::Bye { who } => self.players[*who as usize].connected = false,
            ServerMsg::Furiten { show } => self.furiten = *show,
            ServerMsg::Err { code } => self.last_error = Some(*code),
            _ => {}
        }
    }

    fn start_round(&mut self, d: &InitData) {
        self.phase = Phase::Playing;
        self.round = d.round;
        self.honba = d.honba;
        self.riichi_sticks = d.riichi_sticks;
        self.dora_indicators = d.dora_indicator.into_iter().collect();
        self.oya = d.oya;
        self.pending = None;
        self.riichi_pending = false;
        self.furiten = false;
        self.last_result = None;
        self.drawn = None;
        self.hand = d.hand.clone();
        self.hand.sort();
        let n = self.player_count;
        self.wall_remaining = if n == 3 { 108 - 14 - 13 * 3 } else { 136 - 14 - 13 * 4 };
        for i in 0..4 {
            let p = &mut self.players[i];
            p.score = d.scores[i] * 100;
            p.riichi = false;
            p.riichi_declaring = false;
            p.discards.clear();
            p.melds.clear();
            p.concealed = if i < n { 13 } else { 0 };
        }
        if d.reinit {
            for i in 0..4 {
                let p = &mut self.players[i];
                for &m in &d.melds[i] {
                    p.melds.push(meld::decode(m));
                }
                p.concealed = if i < n { 13 - p.melds.iter().filter(|m| m.kind != MeldKind::Nuki).count() * 3 } else { 0 };
                for &t in &d.kawa[i] {
                    p.discards.push(Discard { tile: t, tsumogiri: false, riichi: false, called: false });
                }
                p.riichi = p.discards.iter().any(|x| x.riichi);
            }
            if self.hand.len() % 3 == 2 {
                self.drawn = self.hand.pop();
            }
        }
    }

    fn apply_scores(&mut self, sc: &[(i32, i32); 4]) {
        for i in 0..4 {
            self.players[i].score = (sc[i].0 + sc[i].1) * 100;
        }
    }

    fn remove_from_hand(&mut self, tile: Tile) {
        if self.drawn == Some(tile) {
            self.drawn = None;
        } else if let Some(pos) = self.hand.iter().position(|&t| t == tile) {
            self.hand.remove(pos);
        } else if let Some(pos) = self.hand.iter().position(|t| t.kind() == tile.kind()) {
            self.hand.remove(pos);
        }
    }

    fn apply_own_meld(&mut self, meld: &Meld) {
        // fold the drawn tile back into the hand first
        if let Some(d) = self.drawn.take() {
            self.hand.push(d);
            self.hand.sort();
        }
        for &t in &meld.tiles {
            if Some(t) != meld.called {
                self.remove_from_hand(t);
            }
        }
        let p = &mut self.players[0];
        match meld.kind {
            MeldKind::Kakan => {
                if let Some(existing) = p.melds.iter_mut().find(|x| x.kind == MeldKind::Pon && x.base_kind() == meld.base_kind()) {
                    *existing = meld.clone();
                } else {
                    p.melds.push(meld.clone());
                }
            }
            _ => p.melds.push(meld.clone()),
        }
        self.pending = match meld.kind {
            MeldKind::Chi | MeldKind::Pon => Some(Pending {
                kind: PendingKind::OurTurn { drawn: None },
                offers: 0,
                since: Instant::now(),
            }),
            _ => None, // a rinshan draw (T) follows for kans; nothing for nuki until the draw
        };
    }

    // ----- local move helpers (the server still validates everything) -----

    pub fn is_our_turn(&self) -> bool {
        matches!(self.pending, Some(Pending { kind: PendingKind::OurTurn { .. }, .. }))
    }

    /// Pairs of our tiles usable for a pon on `tile` (distinct only when a red five is involved).
    pub fn pon_options(&self, tile: Tile) -> Vec<(Tile, Tile)> {
        let same: Vec<Tile> = self.all_tiles().into_iter().filter(|t| t.kind() == tile.kind()).collect();
        let mut out: Vec<(Tile, Tile)> = Vec::new();
        for i in 0..same.len() {
            for j in i + 1..same.len() {
                let pair = (same[i], same[j]);
                let sig = (pair.0.is_red(), pair.1.is_red());
                if !out.iter().any(|p| (p.0.is_red(), p.1.is_red()) == sig) {
                    out.push(pair);
                }
            }
        }
        out
    }

    /// Pairs of our tiles forming a sequence with `tile`.
    pub fn chi_options(&self, tile: Tile) -> Vec<(Tile, Tile)> {
        if tile.is_honor() {
            return Vec::new();
        }
        let k = tile.kind() as i32;
        let n = tile.number() as i32;
        let mine = self.all_tiles();
        let pick = |kind: i32| -> Vec<Tile> {
            let mut v: Vec<Tile> = mine.iter().copied().filter(|t| t.kind() as i32 == kind).collect();
            v.sort_by_key(|t| !t.is_red()); // prefer red first so both variants show up
            v.dedup_by_key(|t| t.is_red());
            v
        };
        let mut out = Vec::new();
        for (a, b) in [(-2, -1), (-1, 1), (1, 2)] {
            if n + a < 1 || n + b > 9 || n + a > 9 || n + b < 1 {
                continue;
            }
            for &ta in &pick(k + a) {
                for &tb in &pick(k + b) {
                    out.push((ta.min(tb), ta.max(tb)));
                }
            }
        }
        out
    }

    /// Tiles we could ankan (4 in hand) or kakan (pon + 4th tile) on our turn.
    pub fn kan_options(&self) -> Vec<(bool, Tile)> {
        let all = self.all_tiles();
        let c = counts(&all);
        let mut out = Vec::new();
        for k in 0..34u8 {
            if c[k as usize] == 4 {
                if let Some(t) = all.iter().find(|t| t.kind() == k) {
                    out.push((true, *t));
                }
            }
        }
        for m in &self.players[0].melds {
            if m.kind == MeldKind::Pon {
                if let Some(t) = all.iter().find(|t| t.kind() == m.base_kind()) {
                    out.push((false, *t));
                }
            }
        }
        out
    }

    /// Tiles whose discard leaves us tenpai (candidates for riichi).
    pub fn riichi_discards(&self) -> Vec<Tile> {
        let all = self.all_tiles();
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for &t in &all {
            if seen.contains(&t.kind()) {
                continue;
            }
            let mut c = counts(&all);
            c[t.kind() as usize] -= 1;
            if hand::is_tenpai(&c) {
                seen.push(t.kind());
                out.push(t);
            }
        }
        out
    }

    /// Current waits if we're tenpai (13 concealed tiles, no drawn tile considered).
    pub fn waits(&self) -> Vec<u8> {
        if self.hand.len() % 3 != 1 {
            return Vec::new();
        }
        hand::waits(&counts(&self.hand))
    }
}
