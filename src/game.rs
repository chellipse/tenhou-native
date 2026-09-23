//! Table state reconstructed from server messages. Seats are relative: 0 = us,
//! 1 = shimocha (right), 2 = toimen (across), 3 = kamicha (left).

use crate::clock::Clock;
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

/// Why the client refuses to send a discard. Neither rule is enforced by the server —
/// the official client is the only thing stopping you, so we have to be too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DiscardBlock {
    /// Our riichi has locked the hand: only the tile we just drew may go.
    Riichi,
    /// 喰い替え: the tile we called, or the far end of the run we called into.
    Kuikae,
}

impl DiscardBlock {
    pub fn note(self) -> &'static str {
        match self {
            DiscardBlock::Riichi => "立直中はツモ切りのみ",
            DiscardBlock::Kuikae => "喰い替えはできません",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            DiscardBlock::Riichi => "立直",
            DiscardBlock::Kuikae => "喰替",
        }
    }
}

/// Tile kinds barred by kuikae after our own chi or pon, as the official client works it
/// out: the tile we called, and — when our own two tiles were consecutive, so the call
/// filled one end of a run — the tile at the other end as well.
fn kuikae_kinds(meld: &Meld) -> Vec<u8> {
    let Some(called) = meld.called else { return Vec::new() };
    let mut ours: Vec<u8> = meld.tiles.iter().filter(|t| Some(**t) != meld.called).map(|t| t.kind()).collect();
    ours.sort_unstable();
    let run = matches!(ours[..], [a, b] if a < 27 && a % 9 < 8 && b == a + 1);
    if !run {
        // kanchan chi, or a pon: only the called tile itself
        return vec![called.kind()];
    }
    let (a, b) = (ours[0], ours[1]);
    let mut out = Vec::new();
    if a % 9 > 0 {
        out.push(a - 1);
    }
    if b % 9 < 8 {
        out.push(b + 1);
    }
    out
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
    /// Server game id from GO, used to rejoin after a disconnect.
    pub gpid: Option<String>,
    /// Relative seat of the very first dealer (TAIKYOKU); gives our absolute seat for log links.
    pub first_oya: Option<u8>,
    /// Seat whose turn it is (last to draw or call).
    pub turn: Option<u8>,
    /// Most recent discard on the table: (seat, index into that seat's discards).
    pub last_discard: Option<(u8, usize)>,
    /// Our riichi is still within its ippatsu window.
    pub ippatsu: bool,
    /// We declined a ron this go-around (temporary furiten), or after riichi (permanent).
    pub passed_ron: bool,
    /// The tile we hold was drawn from the dead wall after our kan.
    pub rinshan: bool,
    /// Our next draw will be a rinshan draw.
    rinshan_next: bool,
    /// Any call happened this round (breaks double riichi / tenhou / chiihou).
    pub any_call: bool,
    pub our_draws: u32,
    pub double_riichi: bool,
    /// The claimable tile came from a kakan (chankan ron).
    pub claim_is_kakan: bool,
    /// Thinking time: per-turn allowance plus the bank left for this hand.
    pub clock: Clock,
    /// Tile kinds our own chi/pon has just barred from the discard that follows it.
    pub kuikae: Vec<u8>,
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
            gpid: None,
            first_oya: None,
            turn: None,
            last_discard: None,
            ippatsu: false,
            passed_ron: false,
            rinshan: false,
            rinshan_next: false,
            any_call: false,
            our_draws: 0,
            double_riichi: false,
            claim_is_kakan: false,
            clock: Clock::default(),
            kuikae: Vec::new(),
        }
    }
}

impl GameState {
    pub fn is_sanma(&self) -> bool {
        self.game_type & gametype::SANMA != 0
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
    /// Whether we are allowed to discard `t` right now. The server accepts both of these,
    /// so refusing them is up to us.
    pub fn discard_block(&self, t: Tile) -> Option<DiscardBlock> {
        if self.players[0].riichi {
            if let Some(d) = self.drawn {
                if d.kind() != t.kind() {
                    return Some(DiscardBlock::Riichi);
                }
            }
        }
        if self.kuikae.contains(&t.kind()) {
            return Some(DiscardBlock::Kuikae);
        }
        None
    }

    /// Book the time our last decision took, so the bank carries to the next one.
    pub fn spend_clock(&mut self) {
        if let Some(p) = &self.pending {
            self.clock.spend(p.since.elapsed());
        }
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
            ServerMsg::Go { game_type, lobby, gpid } => {
                self.game_type = *game_type;
                self.lobby = *lobby;
                self.clock = Clock::new(*lobby, *game_type);
                self.player_count = if self.is_sanma() { 3 } else { 4 };
                self.phase = Phase::Starting;
                self.final_scores = None;
                if gpid.is_some() {
                    self.gpid = gpid.clone();
                }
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
                if self.first_oya.is_none() {
                    self.first_oya = Some(*oya);
                }
                if log.is_some() {
                    self.log_id = log.clone();
                }
                for p in &mut self.players {
                    p.connected = true;
                }
            }
            ServerMsg::Init(d) => self.start_round(d),
            ServerMsg::Draw { who, tile, offers } => {
                self.turn = Some(*who);
                self.kuikae.clear();
                if self.rinshan_next && *who == 0 {
                    self.rinshan = true;
                    self.rinshan_next = false;
                } else {
                    self.wall_remaining -= 1;
                }
                if *who == 0 {
                    self.our_draws += 1;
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
                self.turn = Some(who as u8);
                if who == 0 {
                    self.kuikae.clear();
                }
                let riichi = std::mem::take(&mut self.players[who].riichi_declaring);
                self.players[who].discards.push(Discard { tile: *tile, tsumogiri: *tsumogiri, riichi, called: false });
                self.last_discard = Some((who as u8, self.players[who].discards.len() - 1));
                if who == 0 {
                    self.remove_from_hand(*tile);
                    if let Some(d) = self.drawn.take() {
                        self.hand.push(d);
                        self.hand.sort();
                    }
                    self.pending = None;
                    self.riichi_pending = false;
                    self.rinshan = false;
                    if !riichi {
                        self.ippatsu = false;
                    }
                    if !self.players[0].riichi {
                        self.passed_ron = false;
                    }
                } else {
                    self.players[who].concealed = self.players[who].concealed.saturating_sub(1);
                    self.claim_is_kakan = false;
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
                self.turn = Some(who as u8);
                self.any_call = true;
                self.ippatsu = false;
                if who == 0 && matches!(meld.kind, MeldKind::Ankan | MeldKind::Kakan | MeldKind::Daiminkan) {
                    self.rinshan_next = true;
                }
                self.claim_is_kakan = who != 0 && meld.kind == MeldKind::Kakan;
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
                    1 => {
                        p.riichi_declaring = true;
                        if *who == 0 {
                            self.double_riichi = !self.any_call && self.players[0].discards.is_empty();
                        }
                    }
                    _ => {
                        p.riichi = true;
                        if *who == 0 {
                            self.ippatsu = true;
                        }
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
        self.clock.reset_hand();
        self.kuikae.clear();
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
        self.turn = None;
        self.last_discard = None;
        self.ippatsu = false;
        self.passed_ron = false;
        self.rinshan = false;
        self.rinshan_next = false;
        self.any_call = false;
        self.our_draws = 0;
        self.double_riichi = false;
        self.claim_is_kakan = false;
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
            MeldKind::Chi | MeldKind::Pon => {
                self.kuikae = kuikae_kinds(meld);
                Some(Pending { kind: PendingKind::OurTurn { drawn: None }, offers: 0, since: Instant::now() })
            }
            _ => None, // a rinshan draw (T) follows for kans; nothing for nuki until the draw
        };
    }

    // ----- local move helpers (the server still validates everything) -----

    pub fn is_our_turn(&self) -> bool {
        matches!(self.pending, Some(Pending { kind: PendingKind::OurTurn { .. }, .. }))
    }

    pub fn pending_offers(&self) -> u8 {
        self.pending.as_ref().map(|p| p.offers).unwrap_or(0)
    }

    /// Record that we let a ron offer go by.
    pub fn note_pass(&mut self) {
        if let Some(p) = &self.pending {
            if p.offers & crate::protocol::offer::RON != 0 {
                self.passed_ron = true;
            }
        }
    }

    /// Our absolute seat index in the game log (0 = first dealer).
    pub fn log_seat(&self) -> u8 {
        (4 - self.first_oya.unwrap_or(0)) % 4
    }

    pub fn log_url(&self) -> Option<String> {
        self.log_id.as_ref().map(|id| format!("https://tenhou.net/0/?log={id}&tw={}", self.log_seat()))
    }

    /// Tiles per kind that are visible to us (our hand, all discards, melds, dora indicators).
    pub fn visible_counts(&self) -> [u8; 34] {
        let mut c = counts(&self.all_tiles());
        for p in &self.players {
            // a called discard stays in the pond, greyed, but it is counted with the meld
            for d in p.discards.iter().filter(|d| !d.called) {
                c[d.tile.kind() as usize] += 1;
            }
            for m in &p.melds {
                for t in &m.tiles {
                    c[t.kind() as usize] += 1;
                }
            }
        }
        for t in &self.dora_indicators {
            c[t.kind() as usize] += 1;
        }
        c
    }

    /// Whether waiting on `waits` (kinds) is furiten because of our own pond.
    pub fn pond_furiten(&self, waits: &[u8]) -> bool {
        self.players[0].discards.iter().any(|d| waits.contains(&d.tile.kind()))
    }

    /// Current furiten state for our 13-tile hand (pond, or a passed ron).
    pub fn furiten_now(&self) -> bool {
        let w = self.waits();
        if w.is_empty() {
            return false;
        }
        self.furiten || self.passed_ron || self.pond_furiten(&w)
    }

    /// Would discarding `t` from the 14 tiles leave a tenpai hand that is furiten?
    /// Returns (tenpai, furiten).
    pub fn after_discard(&self, t: Tile) -> (Vec<u8>, bool) {
        let mut c = counts(&self.all_tiles());
        if c[t.kind() as usize] == 0 {
            return (Vec::new(), false);
        }
        c[t.kind() as usize] -= 1;
        let w = hand::waits(&c);
        if w.is_empty() {
            return (w, false);
        }
        let furiten = w.contains(&t.kind()) || self.pond_furiten(&w) || self.passed_ron;
        (w, furiten)
    }

    /// Scoring context for a win right now (`tsumo` = on our draw, else ron on the pending claim).
    pub fn win_context(&self, tsumo: bool) -> crate::score::WinContext {
        crate::score::WinContext {
            seat_wind: self.seat_wind(0),
            round_wind: self.round_wind(),
            tsumo,
            riichi: self.players[0].riichi || self.riichi_pending,
            double_riichi: self.players[0].riichi && self.double_riichi,
            ippatsu: self.ippatsu,
            haitei: tsumo && self.wall_remaining <= 0,
            houtei: !tsumo && self.wall_remaining <= 0,
            rinshan: tsumo && self.rinshan,
            chankan: !tsumo && self.claim_is_kakan,
            tenhou: tsumo && self.our_draws == 1 && !self.any_call && self.seat_wind(0) == 0 && self.players.iter().all(|p| p.discards.is_empty()),
            chiihou: tsumo && self.our_draws == 1 && !self.any_call && self.seat_wind(0) != 0 && self.players[0].discards.is_empty(),
            dora_indicators: self.dora_indicators.clone(),
            ura_indicators: Vec::new(),
            honba: self.honba,
            riichi_sticks: self.riichi_sticks,
        }
    }

    pub fn shanten(&self) -> i8 {
        let tiles = if self.hand.len() % 3 == 2 { self.hand.clone() } else { self.all_tiles() };
        let melds = self.players[0].melds.iter().filter(|m| m.kind != MeldKind::Nuki).count();
        hand::shanten(&counts(&tiles), melds)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// "1s2s3s" -> tiles, using a fresh copy of each kind.
    fn tiles(spec: &str) -> Vec<Tile> {
        let mut seen = [0u8; 34];
        spec.as_bytes()
            .chunks(2)
            .map(|c| {
                let base: u8 = match c[1] {
                    b'm' => 0,
                    b'p' => 9,
                    _ => 18,
                };
                let kind = base + (c[0] - b'0') - 1;
                seen[kind as usize] += 1;
                Tile(kind * 4 + seen[kind as usize] - 1)
            })
            .collect()
    }

    /// A chi/pon of `spec` where `called` is the index of the claimed tile.
    fn call(kind: MeldKind, spec: &str, called: usize) -> Meld {
        let tiles = tiles(spec);
        Meld { kind, called: Some(tiles[called]), tiles, from: 3, raw: 0 }
    }

    fn kinds(m: &Meld) -> Vec<String> {
        kuikae_kinds(m).iter().map(|k| crate::tile::short_of_kind(*k, false)).collect()
    }

    #[test]
    fn a_called_discard_is_seen_once() {
        let mut g = GameState::default();
        let pon = call(MeldKind::Pon, "5p5p5p", 2);
        g.players[1].discards.push(Discard { tile: pon.called.unwrap(), tsumogiri: false, riichi: false, called: true });
        g.players[2].melds.push(pon);
        assert_eq!(g.visible_counts()[13], 3);
    }

    #[test]
    fn kuikae_bars_the_called_tile_and_the_suji_end() {
        // 2s3s + called 1s: the 1s itself, and the 4s at the other end of the run
        assert_eq!(kinds(&call(MeldKind::Chi, "1s2s3s", 0)), ["1s", "4s"]);
        // 4s5s + called 6s: the 6s, and the 3s below
        assert_eq!(kinds(&call(MeldKind::Chi, "4s5s6s", 2)), ["3s", "6s"]);
    }

    #[test]
    fn kuikae_bars_only_the_called_tile_for_a_kanchan_or_pon() {
        assert_eq!(kinds(&call(MeldKind::Chi, "4s5s6s", 1)), ["5s"]);
        assert_eq!(kinds(&call(MeldKind::Pon, "5p5p5p", 0)), ["5p"]);
    }

    #[test]
    fn kuikae_stops_at_the_ends_of_a_suit() {
        // 1m2m + called 3m: no 0m to bar, and the run must not wrap into pinzu
        assert_eq!(kinds(&call(MeldKind::Chi, "1m2m3m", 2)), ["3m"]);
        assert_eq!(kinds(&call(MeldKind::Chi, "7s8s9s", 0)), ["7s"]);
    }

    #[test]
    fn riichi_locks_everything_but_the_drawn_tile() {
        let mut g = GameState::default();
        g.hand = tiles("1m2m3m");
        g.drawn = Some(tiles("9p")[0]);
        assert_eq!(g.discard_block(g.hand[0]), None);
        g.players[0].riichi = true;
        assert_eq!(g.discard_block(g.hand[0]), Some(DiscardBlock::Riichi));
        assert_eq!(g.discard_block(g.drawn.unwrap()), None);
    }

    #[test]
    fn a_called_chi_bars_the_swap_until_we_discard() {
        let mut g = GameState::default();
        g.hand = tiles("2s3s4s");
        g.apply_own_meld(&call(MeldKind::Chi, "1s2s3s", 0));
        assert_eq!(g.discard_block(tiles("4s")[0]), Some(DiscardBlock::Kuikae));
        assert_eq!(g.discard_block(tiles("9m")[0]), None);
        g.apply(&ServerMsg::Discard { who: 0, tile: tiles("9m")[0], tsumogiri: false, offers: 0 });
        assert!(g.kuikae.is_empty());
    }
}
