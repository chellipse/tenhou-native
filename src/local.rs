//! Offline play: a whole game dealt, judged and scored in this process, with three bots
//! (`src/bot.rs`) in the other seats.
//!
//! The engine writes the same JSON the server does (`docs/tenhou-protocol.md`) and takes
//! the same replies, so it plugs in where the WebSocket would and nothing above
//! `net::Link` can tell the difference. What it deliberately does not have is a clock:
//! every decision blocks until the client answers, for as long as that takes.
//!
//! Divergences from the real thing are listed under "Offline play" in the protocol notes:
//! no head-bumped double ron, no pao, no kan while in riichi, four players only.

use crate::bot;
use crate::hand;
use crate::meld::{self, Meld, MeldKind};
use crate::names;
use crate::net::NetEvent;
use crate::protocol::{ClientMsg, gametype, offer, parse, percent_encode};
use crate::score::{self, Score, WinContext};
use crate::tile::{Tile, counts};
use serde_json::{Value, json};
use std::sync::mpsc::Sender;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

const SEATS: usize = 4;
const START_SCORE: i32 = 25000;
/// Score you have to be back over at the end for the game to stop.
const RETURN_SCORE: i32 = 30000;
const UMA: [f32; 4] = [20.0, 10.0, -10.0, -20.0];

pub struct Options {
    pub name: String,
    /// Fixed shuffle seed, so a game can be dealt again exactly; random when None.
    pub seed: Option<u64>,
    /// Pause before each move a bot makes, so the table is followable.
    pub delay: Duration,
}

/// SplitMix64: all the randomness a shuffled wall needs, and seedable.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

fn random_seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0x5EED)
}

/// The client's end of the wire.
struct Out {
    ev: Sender<NetEvent>,
    ctx: egui::Context,
}

impl Out {
    fn event(&self, e: NetEvent) {
        let _ = self.ev.send(e);
        self.ctx.request_repaint();
    }

    /// Deliver one server message, encoded exactly as it would arrive over the socket so
    /// that it also reads correctly in the protocol log.
    fn msg(&self, v: Value) {
        let raw = v.to_string();
        let msg = parse(&raw);
        self.event(NetEvent::Received { raw, msg });
    }

    /// Block until the client says something. None means it has gone away.
    fn recv(&self, cmd: &mut UnboundedReceiver<ClientMsg>) -> Option<ClientMsg> {
        loop {
            let msg = cmd.blocking_recv()?;
            if msg.is_action() {
                self.event(NetEvent::Sent(msg.to_frame()));
            }
            if msg == ClientMsg::KeepAlive {
                continue;
            }
            return Some(msg);
        }
    }
}

/// The entry point `net::local` runs on its own thread.
pub fn run(opts: Options, mut cmd: UnboundedReceiver<ClientMsg>, ev: Sender<NetEvent>, ctx: egui::Context) {
    let out = Out { ev, ctx };
    out.event(NetEvent::Connected);
    loop {
        let Some(msg) = out.recv(&mut cmd) else { return };
        match msg {
            ClientMsg::Helo { .. } => out.msg(json!({"tag":"HELO","uname":percent_encode(&opts.name)})),
            ClientMsg::Join { t: Some(t) } => {
                let game_type: u32 = t.split(',').nth(1).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                let seed = opts.seed.unwrap_or_else(random_seed);
                let mut game = Game::new(&out, &opts.name, game_type, seed, opts.delay);
                if game.play(&mut cmd).is_none() {
                    return;
                }
            }
            ClientMsg::Bye => {
                out.event(NetEvent::Closed("bye".into()));
                return;
            }
            _ => {}
        }
    }
}

#[derive(Clone, Default)]
struct Seat {
    /// Concealed tiles, sorted, including one just drawn.
    hand: Vec<Tile>,
    drawn: Option<Tile>,
    melds: Vec<Meld>,
    pond: Vec<Tile>,
    riichi: bool,
    ippatsu: bool,
    double: bool,
    /// Let a win go by: furiten until the next draw, or until the hand ends after riichi.
    passed: bool,
    /// Still a candidate for nagashi mangan.
    nagashi: bool,
}

/// What a player does when it is their turn.
enum Act {
    Discard(Tile),
    Riichi(Tile),
    Tsumo,
    Ankan(u8),
    Kakan(Tile),
    Kyuushu,
}

/// What happened to a discard.
enum Claim {
    Pass,
    Ron(u8),
    Meld { who: u8, kind: MeldKind, consumed: Vec<Tile> },
    /// Three players called ron on the same tile: the hand is scrapped.
    TripleRon,
}

/// How a hand ended.
enum Outcome {
    Win { who: u8, from: u8, tile: Tile, tsumo: bool, score: Score },
    Exhaustive,
    Abort(&'static str),
}

/// Where the next move comes from.
#[derive(Clone, Copy)]
enum Step {
    Draw(u8),
    Rinshan(u8),
    /// Discard without drawing, after calling chi or pon.
    Called(u8),
}

struct Game<'a> {
    out: &'a Out,
    rng: Rng,
    delay: Duration,
    game_type: u32,
    names: [String; SEATS],
    scores: [i32; SEATS],
    first_oya: u8,
    oya: u8,
    round: u8,
    honba: u8,
    sticks: u8,
    seats: [Seat; SEATS],
    wall: Vec<Tile>,
    /// 14 tiles held back: 0-4 dora indicators, 5-9 their ura, the rest spare.
    dead: Vec<Tile>,
    dora_shown: usize,
    /// Dora waiting on the discard that follows an open kan.
    pending_dora: usize,
    /// Seats that have called a kan this hand, in order.
    kans: Vec<u8>,
    /// Calls made this hand; while it is zero we are still in the first go-around.
    calls: u32,
    furiten_shown: bool,
}

impl<'a> Game<'a> {
    fn new(out: &'a Out, name: &str, game_type: u32, seed: u64, delay: Duration) -> Game<'a> {
        let mut rng = Rng(seed);
        let first_oya = rng.below(SEATS) as u8;
        Game {
            out,
            rng,
            delay,
            game_type,
            names: [name.to_string(), "COM1".into(), "COM2".into(), "COM3".into()],
            scores: [START_SCORE; SEATS],
            first_oya,
            oya: first_oya,
            round: 0,
            honba: 0,
            sticks: 0,
            seats: Default::default(),
            wall: Vec::new(),
            dead: Vec::new(),
            dora_shown: 1,
            pending_dora: 0,
            kans: Vec::new(),
            calls: 0,
            furiten_shown: false,
        }
    }

    fn hanchan(&self) -> bool {
        self.game_type & gametype::HANCHAN != 0
    }

    // ----- the session -----

    fn play(&mut self, cmd: &mut UnboundedReceiver<ClientMsg>) -> Option<()> {
        self.out.msg(json!({"tag":"GO","type":self.game_type.to_string(),"lobby":"0"}));
        self.out.msg(json!({
            "tag":"UN",
            "n0": percent_encode(&self.names[0]), "n1": percent_encode(&self.names[1]),
            "n2": percent_encode(&self.names[2]), "n3": percent_encode(&self.names[3]),
            "dan":"0,0,0,0", "rate":"1500.00,1500.00,1500.00,1500.00", "sx":"M,C,C,C",
        }));
        self.out.msg(json!({"tag":"TAIKYOKU","oya":self.first_oya.to_string()}));
        loop {
            self.wait_ready(cmd)?;
            if self.hand(cmd)? {
                return Some(());
            }
        }
    }

    /// Wait for the client to ask for the next deal.
    fn wait_ready(&mut self, cmd: &mut UnboundedReceiver<ClientMsg>) -> Option<()> {
        loop {
            match self.out.recv(cmd)? {
                ClientMsg::NextReady => return Some(()),
                ClientMsg::Bye => return None,
                _ => {}
            }
        }
    }

    /// One hand, start to payment. True when that was the last one.
    fn hand(&mut self, cmd: &mut UnboundedReceiver<ClientMsg>) -> Option<bool> {
        self.deal();
        let outcome = self.turns(cmd)?;
        let mut hands: [Option<Vec<Tile>>; SEATS] = Default::default();
        let (deltas, keeps, honba_up, kind) = match &outcome {
            Outcome::Win { who, from, score, tsumo, .. } => {
                (self.win_deltas(*who, *from, score, *tsumo), *who == self.oya, *who == self.oya, None)
            }
            Outcome::Exhaustive => {
                let (d, tenpai, nagashi) = self.draw_deltas();
                for i in 0..SEATS {
                    if tenpai[i] && !nagashi {
                        hands[i] = Some(self.seats[i].hand.clone());
                    }
                }
                (d, tenpai[self.oya as usize], true, nagashi.then_some("nm"))
            }
            Outcome::Abort(k) => ([0; SEATS], true, true, Some(*k)),
        };
        // scores as they stand going into the payment: riichi sticks have already left
        // the players who paid them, which is what the client has been told as well
        let before = self.scores;
        let ba = (self.honba, self.sticks);
        for (score, delta) in self.scores.iter_mut().zip(deltas.iter()) {
            *score += delta;
        }
        if matches!(outcome, Outcome::Win { .. }) {
            self.sticks = 0;
        }
        let over = self.is_over(keeps);
        let owari = over.then(|| self.owari());
        match &outcome {
            Outcome::Win { who, from, tile, tsumo, score } => {
                self.emit_agari(*who, *from, *tile, *tsumo, score, ba, &before, &deltas, owari)
            }
            _ => self.emit_ryuukyoku(kind, ba, &hands, &before, &deltas, owari),
        }
        if !over {
            self.honba = if honba_up { self.honba + 1 } else { 0 };
            if !keeps {
                self.oya = (self.oya + 1) % SEATS as u8;
                self.round += 1;
            }
        }
        Some(over)
    }

    /// Whether the game stops here: someone is bankrupt, or the last hand is played out
    /// and somebody is back over the return score.
    fn is_over(&self, keeps: bool) -> bool {
        if self.scores.iter().any(|s| *s < 0) {
            return true;
        }
        let last = if self.hanchan() { 7 } else { 3 };
        if self.round < last {
            return false;
        }
        let top = *self.scores.iter().max().unwrap_or(&0);
        if keeps {
            // the dealer is holding the final seat: they may stop while ahead
            return top >= RETURN_SCORE && self.scores[self.oya as usize] == top;
        }
        // otherwise play into extra rounds until someone makes the cut
        self.round >= last + 4 || top >= RETURN_SCORE
    }

    /// Final standings: points over the return score, plus oka to the winner and uma,
    /// ranked by score and then by seat order from the first dealer.
    fn owari(&self) -> Vec<(i32, f32)> {
        let mut order: Vec<u8> = (0..SEATS as u8).collect();
        order.sort_by_key(|s| (-self.scores[*s as usize], (*s + SEATS as u8 - self.first_oya) % SEATS as u8));
        let mut out = vec![(0, 0.0); SEATS];
        for (rank, seat) in order.iter().enumerate() {
            let i = *seat as usize;
            let mut pt = (self.scores[i] - RETURN_SCORE) as f32 / 1000.0 + UMA[rank];
            if rank == 0 {
                pt += (RETURN_SCORE - START_SCORE) as f32 * SEATS as f32 / 1000.0;
            }
            out[i] = (self.scores[i] / 100, pt);
        }
        out
    }

    // ----- dealing -----

    fn deal(&mut self) {
        let mut tiles: Vec<Tile> = (0..136u8).map(Tile).collect();
        self.rng.shuffle(&mut tiles);
        self.dead = tiles.split_off(tiles.len() - 14);
        self.wall = tiles;
        self.dora_shown = 1;
        self.pending_dora = 0;
        self.kans.clear();
        self.calls = 0;
        self.furiten_shown = false;
        for i in 0..SEATS {
            let mut hand: Vec<Tile> = self.wall.drain(..13).collect();
            hand.sort();
            self.seats[i] = Seat { hand, nagashi: true, ..Default::default() };
        }
        let dice = (self.rng.below(6) + 1, self.rng.below(6) + 1);
        let ten: Vec<String> = self.scores.iter().map(|s| (s / 100).to_string()).collect();
        let hai: Vec<String> = self.seats[0].hand.iter().map(|t| t.id().to_string()).collect();
        self.out.msg(json!({
            "tag":"INIT",
            "seed": format!("{},{},{},{},{},{}", self.round, self.honba, self.sticks, dice.0, dice.1, self.dead[0].id()),
            "ten": ten.join(","),
            "oya": self.oya.to_string(),
            "hai": hai.join(","),
        }));
    }

    fn dora_indicators(&self) -> Vec<Tile> {
        self.dead[..self.dora_shown].to_vec()
    }

    fn ura_indicators(&self) -> Vec<Tile> {
        self.dead[5..5 + self.dora_shown].to_vec()
    }

    fn reveal_dora(&mut self) {
        if self.dora_shown >= 5 {
            return;
        }
        self.dora_shown += 1;
        let tile = self.dead[self.dora_shown - 1];
        self.out.msg(json!({"tag":"DORA","hai":tile.id().to_string()}));
    }

    // ----- the turn loop -----

    fn turns(&mut self, cmd: &mut UnboundedReceiver<ClientMsg>) -> Option<Outcome> {
        let mut step = Step::Draw(self.oya);
        loop {
            let (who, rinshan) = match step {
                Step::Draw(w) => {
                    if self.wall.is_empty() {
                        return Some(Outcome::Exhaustive);
                    }
                    let tile = self.wall.remove(0);
                    self.give(w, tile, false);
                    (w, false)
                }
                Step::Rinshan(w) => {
                    let Some(tile) = self.wall.pop() else { return Some(Outcome::Exhaustive) };
                    self.give(w, tile, true);
                    (w, true)
                }
                Step::Called(w) => (w, false),
            };
            // after our own chi or pon the client is already waiting to discard, and the
            // meld it was sent carries no offers of its own
            let offers = match (who, step) {
                (0, Step::Called(_)) => 0,
                (0, _) => self.turn_offers(0, rinshan),
                _ => 0,
            };

            let act = if who == 0 { self.human_turn(cmd, offers)? } else { self.bot_turn(who, rinshan) };

            let (tile, declaring) = match act {
                Act::Tsumo => match self.tsumo_score(who, rinshan) {
                    Some(score) => {
                        let tile = self.seats[who as usize].drawn.unwrap_or(score_tile(&self.seats[who as usize].hand));
                        return Some(Outcome::Win { who, from: who, tile, tsumo: true, score });
                    }
                    // not actually a winning hand: treat it as a tsumogiri rather than
                    // leaving the table wedged
                    None => (self.seats[who as usize].drawn.unwrap_or(score_tile(&self.seats[who as usize].hand)), false),
                },
                Act::Kyuushu => return Some(Outcome::Abort("yao9")),
                Act::Ankan(kind) => {
                    self.call_kan(who, kind);
                    self.reveal_dora();
                    step = Step::Rinshan(who);
                    continue;
                }
                Act::Kakan(tile) => {
                    self.call_kakan(who, tile);
                    // the added tile can be robbed before it settles
                    let robbing = if who != 0 { self.claim_offers(0, tile, true) } else { 0 };
                    match self.resolve(cmd, who, tile, true, robbing)? {
                        Claim::Ron(w) => {
                            if let Some(score) = self.ron_score(w, tile, true) {
                                return Some(Outcome::Win { who: w, from: who, tile, tsumo: false, score });
                            }
                        }
                        Claim::TripleRon => return Some(Outcome::Abort("ron3")),
                        _ => {}
                    }
                    self.pending_dora += 1;
                    step = Step::Rinshan(who);
                    continue;
                }
                Act::Riichi(tile) => (tile, true),
                Act::Discard(tile) => (tile, false),
            };

            if declaring {
                self.out.msg(json!({"tag":"REACH","who":who.to_string(),"step":"1"}));
                self.seats[who as usize].double = self.calls == 0 && self.seats[who as usize].pond.is_empty();
            }
            let tile = self.discard(who, tile);
            let claimable = if who != 0 { self.claim_offers(0, tile, false) } else { 0 };
            self.emit_discard(who, tile, claimable);
            // a dora held back by an open kan turns over as the replacement tile is thrown
            for _ in 0..std::mem::take(&mut self.pending_dora) {
                self.reveal_dora();
            }

            let claim = self.resolve(cmd, who, tile, false, claimable)?;
            match &claim {
                Claim::Ron(w) => {
                    if let Some(score) = self.ron_score(*w, tile, false) {
                        return Some(Outcome::Win { who: *w, from: who, tile, tsumo: false, score });
                    }
                }
                Claim::TripleRon => return Some(Outcome::Abort("ron3")),
                _ => {}
            }
            let called = matches!(claim, Claim::Meld { .. });
            if called {
                for s in &mut self.seats {
                    s.ippatsu = false;
                }
                self.seats[who as usize].nagashi = false;
                self.calls += 1;
            }
            if declaring {
                self.complete_riichi(who, !called);
                if self.seats.iter().all(|s| s.riichi) {
                    return Some(Outcome::Abort("reach4"));
                }
            }
            if self.kans.len() >= 4 && self.kans.iter().any(|k| *k != self.kans[0]) {
                return Some(Outcome::Abort("kan4"));
            }
            if self.four_winds() {
                return Some(Outcome::Abort("kaze4"));
            }
            self.update_furiten();

            step = match claim {
                Claim::Meld { who: w, kind: MeldKind::Daiminkan, consumed } => {
                    self.take_meld(w, who, tile, MeldKind::Daiminkan, &consumed);
                    Step::Rinshan(w)
                }
                Claim::Meld { who: w, kind, consumed } => {
                    self.take_meld(w, who, tile, kind, &consumed);
                    Step::Called(w)
                }
                _ => Step::Draw((who + 1) % SEATS as u8),
            };
        }
    }

    /// Hand a drawn tile to a seat and tell the client about it.
    fn give(&mut self, who: u8, tile: Tile, rinshan: bool) {
        let s = &mut self.seats[who as usize];
        s.hand.push(tile);
        s.hand.sort();
        s.drawn = Some(tile);
        if !s.riichi {
            // passing on a win only holds us furiten until we draw again
            s.passed = false;
        }
        if who == 0 {
            let offers = self.turn_offers(0, rinshan);
            let mut v = json!({"tag": format!("T{}", tile.id())});
            if offers != 0 {
                v["t"] = json!(offers.to_string());
            }
            self.out.msg(v);
            self.update_furiten();
        } else {
            let tag = ["T", "U", "V", "W"][who as usize];
            self.out.msg(json!({ "tag": tag }));
        }
    }

    /// Take the tile out of the hand and into the pond. Returns the tile actually thrown,
    /// which may differ from a client's request if it asked for something it does not hold.
    fn discard(&mut self, who: u8, want: Tile) -> Tile {
        let s = &mut self.seats[who as usize];
        let tile = if s.hand.contains(&want) {
            want
        } else if let Some(t) = s.hand.iter().find(|t| t.kind() == want.kind()) {
            *t
        } else {
            s.drawn.or_else(|| s.hand.last().copied()).unwrap_or(want)
        };
        if let Some(i) = s.hand.iter().position(|t| *t == tile) {
            s.hand.remove(i);
        }
        s.pond.push(tile);
        if !(tile.is_honor() || tile.is_terminal()) {
            s.nagashi = false;
        }
        tile
    }

    fn emit_discard(&mut self, who: u8, tile: Tile, offers: u8) {
        let tsumogiri = self.seats[who as usize].drawn == Some(tile);
        self.seats[who as usize].drawn = None;
        let letter = ["D", "E", "F", "G"][who as usize];
        let letter = if tsumogiri { letter.to_lowercase() } else { letter.to_string() };
        let mut v = json!({"tag": format!("{letter}{}", tile.id())});
        if offers != 0 {
            v["t"] = json!(offers.to_string());
        }
        self.out.msg(v);
    }

    fn complete_riichi(&mut self, who: u8, ippatsu: bool) {
        self.seats[who as usize].riichi = true;
        self.seats[who as usize].ippatsu = ippatsu;
        self.scores[who as usize] -= 1000;
        self.sticks += 1;
        let ten: Vec<String> = self.scores.iter().map(|s| (s / 100).to_string()).collect();
        self.out.msg(json!({"tag":"REACH","who":who.to_string(),"step":"2","ten":ten.join(",")}));
    }

    /// Four winds: the first four discards are the same wind and nobody has called.
    fn four_winds(&self) -> bool {
        self.calls == 0
            && self.seats.iter().all(|s| s.pond.len() == 1)
            && self.seats[0].pond[0].kind() >= 27
            && self.seats[0].pond[0].kind() < 31
            && self.seats.iter().all(|s| s.pond[0].kind() == self.seats[0].pond[0].kind())
    }

    // ----- what a seat may do -----

    fn menzen(&self, who: u8) -> bool {
        self.seats[who as usize].melds.iter().all(|m| m.kind == MeldKind::Ankan)
    }

    fn melded(&self, who: u8) -> usize {
        self.seats[who as usize].melds.iter().filter(|m| m.kind != MeldKind::Nuki).count()
    }

    /// Ankan and kakan available on this seat's own turn: (closed, tile kind).
    fn kan_options(&self, who: u8) -> Vec<(bool, u8)> {
        let s = &self.seats[who as usize];
        if s.riichi || self.wall.is_empty() || self.kans.len() >= 4 {
            return Vec::new();
        }
        let c = counts(&s.hand);
        let mut out: Vec<(bool, u8)> = (0..34u8).filter(|k| c[*k as usize] == 4).map(|k| (true, k)).collect();
        for m in &s.melds {
            if m.kind == MeldKind::Pon && c[m.base_kind() as usize] > 0 {
                out.push((false, m.base_kind()));
            }
        }
        out
    }

    /// Tiles whose discard would leave this seat tenpai.
    fn riichi_discards(&self, who: u8) -> Vec<Tile> {
        let s = &self.seats[who as usize];
        let melded = self.melded(who);
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for t in &s.hand {
            if seen.contains(&t.kind()) {
                continue;
            }
            let mut c = counts(&s.hand);
            c[t.kind() as usize] -= 1;
            if hand::shanten(&c, melded) == 0 {
                seen.push(t.kind());
                out.push(*t);
            }
        }
        out
    }

    fn first_turn(&self, who: u8) -> bool {
        self.calls == 0 && self.seats[who as usize].pond.is_empty()
    }

    fn nine_kinds(&self, who: u8) -> bool {
        let c = counts(&self.seats[who as usize].hand);
        (0..34u8).filter(|k| c[*k as usize] > 0 && (*k >= 27 || k % 9 == 0 || k % 9 == 8)).count() >= 9
    }

    /// What the seat may do with the tile it just drew.
    fn turn_offers(&self, who: u8, rinshan: bool) -> u8 {
        let mut o = 0;
        if self.tsumo_score(who, rinshan).is_some() {
            o |= offer::TSUMO;
        }
        let s = &self.seats[who as usize];
        if !s.riichi
            && self.menzen(who)
            && self.scores[who as usize] >= 1000
            && self.wall.len() >= 4
            && !self.riichi_discards(who).is_empty()
        {
            o |= offer::RIICHI;
        }
        if !self.kan_options(who).is_empty() {
            o |= offer::KAN;
        }
        if self.first_turn(who) && self.nine_kinds(who) {
            o |= offer::KYUUSHU;
        }
        o
    }

    /// What the seat may claim from a discard (or from a tile added to a pon).
    fn claim_offers(&self, who: u8, tile: Tile, chankan: bool) -> u8 {
        if self.ron_score(who, tile, chankan).is_some() {
            return offer::RON;
        }
        if chankan || self.seats[who as usize].riichi || self.wall.is_empty() {
            return 0;
        }
        let from = self.discarder(tile);
        let c = counts(&self.seats[who as usize].hand);
        let mut o = 0;
        if c[tile.kind() as usize] >= 2 {
            o |= offer::PON;
        }
        if c[tile.kind() as usize] >= 3 && self.kans.len() < 4 {
            o |= offer::KAN;
        }
        if from.is_some_and(|f| (f + 1) % SEATS as u8 == who) && !self.chi_options(who, tile).is_empty() {
            o |= offer::CHI;
        }
        o
    }

    /// Who threw the tile currently on the table (the only discard anyone can claim).
    fn discarder(&self, tile: Tile) -> Option<u8> {
        (0..SEATS as u8).find(|s| self.seats[*s as usize].pond.last() == Some(&tile))
    }

    /// Pairs of our tiles that form a run with `tile`.
    fn chi_options(&self, who: u8, tile: Tile) -> Vec<[Tile; 2]> {
        if tile.is_honor() {
            return Vec::new();
        }
        let hand = &self.seats[who as usize].hand;
        let k = tile.kind() as i32;
        let n = (tile.kind() % 9) as i32;
        let pick = |kind: i32| -> Option<Tile> {
            // prefer the plain copy; a red five is worth keeping out of a meld
            let mut v: Vec<Tile> = hand.iter().copied().filter(|t| t.kind() as i32 == kind).collect();
            v.sort_by_key(|t| t.is_red());
            v.first().copied()
        };
        let mut out = Vec::new();
        for (a, b) in [(-2, -1), (-1, 1), (1, 2)] {
            if n + a < 0 || n + b > 8 {
                continue;
            }
            if let (Some(x), Some(y)) = (pick(k + a), pick(k + b)) {
                out.push([x, y]);
            }
        }
        out
    }

    /// Pairs of our tiles usable for a pon.
    fn pon_options(&self, who: u8, tile: Tile) -> Vec<[Tile; 2]> {
        let mut same: Vec<Tile> = self.seats[who as usize].hand.iter().copied().filter(|t| t.kind() == tile.kind()).collect();
        same.sort_by_key(|t| t.is_red());
        if same.len() >= 2 { vec![[same[0], same[1]]] } else { Vec::new() }
    }

    // ----- winning -----

    fn win_context(&self, who: u8, tsumo: bool, chankan: bool, rinshan: bool) -> WinContext {
        let s = &self.seats[who as usize];
        let first = self.calls == 0 && self.seats.iter().all(|x| x.pond.is_empty());
        WinContext {
            seat_wind: (who + SEATS as u8 - self.oya) % SEATS as u8,
            round_wind: self.round / 4,
            tsumo,
            riichi: s.riichi,
            double_riichi: s.riichi && s.double,
            ippatsu: s.ippatsu,
            // the replacement tile after a kan is rinshan, never the last draw
            haitei: tsumo && !rinshan && self.wall.is_empty(),
            houtei: !tsumo && self.wall.is_empty(),
            rinshan,
            chankan,
            tenhou: tsumo && first && who == self.oya,
            chiihou: tsumo && first && who != self.oya,
            dora_indicators: self.dora_indicators(),
            ura_indicators: if s.riichi { self.ura_indicators() } else { Vec::new() },
            honba: self.honba,
            riichi_sticks: self.sticks,
        }
    }

    /// The hand this seat would win with on its own draw, if it can.
    fn tsumo_score(&self, who: u8, rinshan: bool) -> Option<Score> {
        let s = &self.seats[who as usize];
        let tile = s.drawn?;
        score::score(&s.hand, &s.melds, tile, &self.win_context(who, true, false, rinshan))
    }

    /// The hand this seat would win with on `tile`, if it may take it: complete, with a
    /// yaku, and not furiten.
    fn ron_score(&self, who: u8, tile: Tile, chankan: bool) -> Option<Score> {
        let s = &self.seats[who as usize];
        if s.passed || s.hand.len() % 3 != 1 {
            return None;
        }
        let waits = hand::waits(&counts(&s.hand));
        if !waits.contains(&tile.kind()) || s.pond.iter().any(|t| waits.contains(&t.kind())) {
            return None;
        }
        let mut full = s.hand.clone();
        full.push(tile);
        score::score(&full, &s.melds, tile, &self.win_context(who, false, chankan, false))
    }

    /// Furiten as the client should display it for us.
    fn update_furiten(&mut self) {
        let s = &self.seats[0];
        if s.hand.len() % 3 != 1 {
            return; // mid-turn, with a tile still in hand: nothing to say yet
        }
        let waits = hand::waits(&counts(&s.hand));
        let now = !waits.is_empty() && (s.passed || s.pond.iter().any(|t| waits.contains(&t.kind())));
        if now != self.furiten_shown {
            self.furiten_shown = now;
            self.out.msg(json!({"tag":"FURITEN","show": if now { "1" } else { "0" }}));
        }
    }

    // ----- claims -----

    /// Offer the tile around and settle who gets it: ron beats pon and kan, which beat
    /// chi, and the seat nearest the discarder wins a tie.
    fn resolve(
        &mut self,
        cmd: &mut UnboundedReceiver<ClientMsg>,
        from: u8,
        tile: Tile,
        chankan: bool,
        human_offers: u8,
    ) -> Option<Claim> {
        let mut bids: Vec<(u8, u8, Claim)> = Vec::new();
        if human_offers != 0 {
            if let Some(claim) = self.human_claim(cmd, tile, human_offers)? {
                let rank = claim_rank(&claim);
                bids.push((rank, (SEATS as u8 - from) % SEATS as u8, claim));
            } else {
                // letting a win go by makes us furiten until our next draw
                if human_offers & offer::RON != 0 {
                    self.seats[0].passed = true;
                }
            }
        }
        for who in 1..SEATS as u8 {
            if who == from {
                continue;
            }
            if let Some(claim) = self.bot_claim(who, from, tile, chankan) {
                let rank = claim_rank(&claim);
                bids.push((rank, (who + SEATS as u8 - from) % SEATS as u8, claim));
            }
        }
        if bids.iter().filter(|b| b.0 == 3).count() >= 3 {
            return Some(Claim::TripleRon);
        }
        bids.sort_by_key(|(rank, dist, _)| (std::cmp::Reverse(*rank), *dist));
        Some(bids.into_iter().next().map(|(_, _, c)| c).unwrap_or(Claim::Pass))
    }

    fn bot_claim(&self, who: u8, from: u8, tile: Tile, chankan: bool) -> Option<Claim> {
        if self.ron_score(who, tile, chankan).is_some() {
            std::thread::sleep(self.delay);
            return Some(Claim::Ron(who));
        }
        if chankan || self.seats[who as usize].riichi || self.wall.is_empty() {
            return None;
        }
        let mut options: Vec<bot::CallOption> = Vec::new();
        let c = counts(&self.seats[who as usize].hand);
        if c[tile.kind() as usize] >= 3 && self.kans.len() < 4 {
            let four: Vec<Tile> = self.seats[who as usize].hand.iter().copied().filter(|t| t.kind() == tile.kind()).take(3).collect();
            options.push(bot::CallOption { kind: MeldKind::Daiminkan, consumed: four, called: tile });
        }
        for pair in self.pon_options(who, tile) {
            options.push(bot::CallOption { kind: MeldKind::Pon, consumed: pair.to_vec(), called: tile });
        }
        if (from + 1) % SEATS as u8 == who {
            for pair in self.chi_options(who, tile) {
                options.push(bot::CallOption { kind: MeldKind::Chi, consumed: pair.to_vec(), called: tile });
            }
        }
        if options.is_empty() {
            return None;
        }
        let view = self.bot_view(who);
        let pick = bot::choose_call(&view, &options)?;
        std::thread::sleep(self.delay);
        let o = &options[pick];
        Some(Claim::Meld { who, kind: o.kind, consumed: o.consumed.clone() })
    }

    /// Ask the player what to do with a tile they may claim.
    fn human_claim(&mut self, cmd: &mut UnboundedReceiver<ClientMsg>, tile: Tile, offers: u8) -> Option<Option<Claim>> {
        loop {
            match self.out.recv(cmd)? {
                ClientMsg::Bye => return None,
                ClientMsg::Pass => return Some(None),
                ClientMsg::Ron if offers & offer::RON != 0 => return Some(Some(Claim::Ron(0))),
                ClientMsg::Pon { hai0, hai1 } if offers & offer::PON != 0 => {
                    return Some(Some(Claim::Meld { who: 0, kind: MeldKind::Pon, consumed: self.held(0, &[hai0, hai1], tile.kind()) }));
                }
                ClientMsg::Chi { hai0, hai1 } if offers & offer::CHI != 0 => {
                    let hand = &self.seats[0].hand;
                    let consumed = if hand.contains(&hai0) && hand.contains(&hai1) {
                        vec![hai0, hai1]
                    } else {
                        match self.chi_options(0, tile).first() {
                            Some(pair) => pair.to_vec(),
                            None => return Some(None),
                        }
                    };
                    return Some(Some(Claim::Meld { who: 0, kind: MeldKind::Chi, consumed }));
                }
                ClientMsg::Daiminkan if offers & offer::KAN != 0 => {
                    let three: Vec<Tile> = self.seats[0].hand.iter().copied().filter(|t| t.kind() == tile.kind()).take(3).collect();
                    return Some(Some(Claim::Meld { who: 0, kind: MeldKind::Daiminkan, consumed: three }));
                }
                _ => {}
            }
        }
    }

    /// Tiles the client named, replaced by ones it actually holds if it named something else.
    fn held(&self, who: u8, want: &[Tile], kind: u8) -> Vec<Tile> {
        let hand = &self.seats[who as usize].hand;
        if want.iter().all(|t| hand.contains(t)) {
            return want.to_vec();
        }
        hand.iter().copied().filter(|t| t.kind() == kind).take(want.len()).collect()
    }

    /// Move a claimed tile and the tiles it was claimed with into a meld.
    fn take_meld(&mut self, who: u8, from: u8, tile: Tile, kind: MeldKind, consumed: &[Tile]) {
        let rel = (from + SEATS as u8 - who) % SEATS as u8;
        let raw = match kind {
            MeldKind::Chi => meld::encode_chi([consumed[0], consumed[1], tile], tile, rel),
            MeldKind::Pon => meld::encode_pon([consumed[0], consumed[1], tile], tile, rel),
            _ => meld::encode_daiminkan(tile, rel),
        };
        for t in consumed {
            if let Some(i) = self.seats[who as usize].hand.iter().position(|x| x == t) {
                self.seats[who as usize].hand.remove(i);
            }
        }
        self.seats[who as usize].drawn = None;
        self.seats[who as usize].melds.push(meld::decode(raw));
        if kind == MeldKind::Daiminkan {
            self.kans.push(who);
            self.pending_dora += 1;
        }
        self.out.msg(json!({"tag":"N","who":who.to_string(),"m":raw.to_string()}));
    }

    fn call_kan(&mut self, who: u8, kind: u8) {
        let raw = meld::encode_ankan(kind);
        self.seats[who as usize].hand.retain(|t| t.kind() != kind);
        self.seats[who as usize].drawn = None;
        self.seats[who as usize].melds.push(meld::decode(raw));
        self.kans.push(who);
        self.calls += 1;
        for s in &mut self.seats {
            s.ippatsu = false;
        }
        self.out.msg(json!({"tag":"N","who":who.to_string(),"m":raw.to_string()}));
    }

    fn call_kakan(&mut self, who: u8, tile: Tile) {
        let s = &mut self.seats[who as usize];
        let Some(pon) = s.melds.iter().position(|m| m.kind == MeldKind::Pon && m.base_kind() == tile.kind()) else { return };
        let raw = meld::encode_kakan(s.melds[pon].raw);
        if let Some(i) = s.hand.iter().position(|t| t.kind() == tile.kind()) {
            s.hand.remove(i);
        }
        s.drawn = None;
        s.melds[pon] = meld::decode(raw);
        self.kans.push(who);
        self.calls += 1;
        for s in &mut self.seats {
            s.ippatsu = false;
        }
        let mut v = json!({"tag":"N","who":who.to_string(),"m":raw.to_string()});
        if who != 0 && self.ron_score(0, tile, true).is_some() {
            v["t"] = json!(offer::RON.to_string());
        }
        self.out.msg(v);
    }

    // ----- the two kinds of player -----

    fn human_turn(&mut self, cmd: &mut UnboundedReceiver<ClientMsg>, offers: u8) -> Option<Act> {
        let mut declaring = false;
        loop {
            match self.out.recv(cmd)? {
                ClientMsg::Bye => return None,
                ClientMsg::Reach => declaring = true,
                ClientMsg::Discard(t) => return Some(if declaring { Act::Riichi(t) } else { Act::Discard(t) }),
                ClientMsg::Tsumo if offers & offer::TSUMO != 0 => return Some(Act::Tsumo),
                ClientMsg::Kyuushu if offers & offer::KYUUSHU != 0 => return Some(Act::Kyuushu),
                ClientMsg::Ankan { hai } if offers & offer::KAN != 0 => return Some(Act::Ankan(hai.kind())),
                ClientMsg::Kakan { hai } if offers & offer::KAN != 0 => return Some(Act::Kakan(hai)),
                _ => {}
            }
        }
    }

    fn bot_view(&self, who: u8) -> bot::View<'_> {
        let s = &self.seats[who as usize];
        let mut unseen = [4u8; 34];
        let mut take = |t: &Tile| unseen[t.kind() as usize] = unseen[t.kind() as usize].saturating_sub(1);
        s.hand.iter().for_each(&mut take);
        for p in &self.seats {
            p.pond.iter().for_each(&mut take);
            // a claimed tile stays in its pond, where it has been counted already
            p.melds.iter().flat_map(|m| m.tiles.iter().filter(move |t| Some(**t) != m.called)).for_each(&mut take);
        }
        self.dora_indicators().iter().for_each(&mut take);
        let mut dora = [0u8; 34];
        for ind in self.dora_indicators() {
            dora[next_kind(ind.kind()) as usize] += 1;
        }
        let mut safe = [true; 34];
        let mut threat = false;
        for (i, p) in self.seats.iter().enumerate() {
            if i == who as usize || !p.riichi {
                continue;
            }
            threat = true;
            let passed = counts(&p.pond);
            for k in 0..34 {
                safe[k] &= passed[k] > 0;
            }
        }
        if !threat {
            safe = [false; 34];
        }
        bot::View {
            hand: &s.hand,
            melds: &s.melds,
            seat_wind: (who + SEATS as u8 - self.oya) % SEATS as u8,
            round_wind: self.round / 4,
            unseen,
            safe,
            threat,
            dora,
            wall: self.wall.len(),
        }
    }

    fn bot_turn(&mut self, who: u8, rinshan: bool) -> Act {
        std::thread::sleep(self.delay);
        if self.tsumo_score(who, rinshan).is_some() {
            return Act::Tsumo;
        }
        if self.first_turn(who) && self.nine_kinds(who) {
            return Act::Kyuushu;
        }
        let view = self.bot_view(who);
        for (closed, kind) in self.kan_options(who) {
            if bot::wants_kan(&view, kind, !closed) {
                return if closed {
                    Act::Ankan(kind)
                } else {
                    Act::Kakan(self.seats[who as usize].hand.iter().copied().find(|t| t.kind() == kind).unwrap_or(Tile(kind * 4)))
                };
            }
        }
        if self.seats[who as usize].riichi {
            // locked in: the drawn tile is the only one that may go
            return Act::Discard(self.seats[who as usize].drawn.unwrap_or(self.seats[who as usize].hand[0]));
        }
        let tile = bot::discard(&view);
        let may_riichi = self.turn_offers(who, rinshan) & offer::RIICHI != 0;
        if may_riichi && self.riichi_discards(who).iter().any(|t| t.kind() == tile.kind()) && bot::wants_riichi(&view, tile) {
            Act::Riichi(tile)
        } else {
            Act::Discard(tile)
        }
    }

    // ----- payment and result messages -----

    fn win_deltas(&self, who: u8, from: u8, s: &Score, tsumo: bool) -> [i32; SEATS] {
        let mut d = [0i32; SEATS];
        if tsumo {
            for seat in 0..SEATS as u8 {
                if seat == who {
                    continue;
                }
                let pay = if seat == self.oya { s.tsumo.0 } else { s.tsumo.1 } as i32;
                d[seat as usize] -= pay;
                d[who as usize] += pay;
            }
        } else {
            d[from as usize] -= s.ron as i32;
            d[who as usize] += s.ron as i32;
        }
        d[who as usize] += self.sticks as i32 * 1000;
        d
    }

    /// Payments for an exhaustive draw: (deltas, who was tenpai, whether it was nagashi).
    fn draw_deltas(&self) -> ([i32; SEATS], [bool; SEATS], bool) {
        let mut tenpai = [false; SEATS];
        for (i, t) in tenpai.iter_mut().enumerate() {
            *t = hand::shanten(&counts(&self.seats[i].hand), self.melded(i as u8)) == 0;
        }
        let nagashi: Vec<u8> = (0..SEATS as u8).filter(|i| self.seats[*i as usize].nagashi && !self.seats[*i as usize].pond.is_empty()).collect();
        let mut d = [0i32; SEATS];
        if !nagashi.is_empty() {
            // paid like a mangan tsumo, by everyone, for each player who managed it
            for w in &nagashi {
                let dealer = *w == self.oya;
                for seat in 0..SEATS as u8 {
                    if seat == *w {
                        continue;
                    }
                    let pay = if dealer || seat == self.oya { 4000 } else { 2000 };
                    d[seat as usize] -= pay;
                    d[*w as usize] += pay;
                }
            }
            return (d, tenpai, true);
        }
        let n = tenpai.iter().filter(|t| **t).count();
        let (gain, pay) = match n {
            1 => (3000, 1000),
            2 => (1500, 1500),
            3 => (1000, 3000),
            _ => (0, 0),
        };
        for i in 0..SEATS {
            d[i] = if tenpai[i] { gain } else { -pay };
        }
        (d, tenpai, false)
    }

    fn sc(&self, before: &[i32; SEATS], deltas: &[i32; SEATS]) -> String {
        (0..SEATS).map(|i| format!("{},{}", before[i] / 100, deltas[i] / 100)).collect::<Vec<_>>().join(",")
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_agari(
        &self,
        who: u8,
        from: u8,
        tile: Tile,
        tsumo: bool,
        s: &Score,
        ba: (u8, u8),
        before: &[i32; SEATS],
        deltas: &[i32; SEATS],
        owari: Option<Vec<(i32, f32)>>,
    ) {
        let seat = &self.seats[who as usize];
        let mut tiles = seat.hand.clone();
        if !tsumo {
            tiles.push(tile);
            tiles.sort();
        }
        let hai: Vec<String> = tiles.iter().map(|t| t.id().to_string()).collect();
        let melds: Vec<String> = seat.melds.iter().map(|m| m.raw.to_string()).collect();
        let yaku: Vec<String> = s.yaku.iter().filter_map(|(n, h)| names::yaku_id(n).map(|id| format!("{id},{h}"))).collect();
        let yakuman: Vec<String> = s.yakuman.iter().filter_map(|n| names::yaku_id(n).map(|id| id.to_string())).collect();
        let dora: Vec<String> = self.dora_indicators().iter().map(|t| t.id().to_string()).collect();
        let ura: Vec<String> = if seat.riichi { self.ura_indicators().iter().map(|t| t.id().to_string()).collect() } else { Vec::new() };
        let honba = self.honba as u32;
        let points = if tsumo {
            if who == self.oya { (s.tsumo.0 - honba * 100) * 3 } else { (s.tsumo.0 - honba * 100) + (s.tsumo.1 - honba * 100) * 2 }
        } else {
            s.ron - honba * 300
        };
        let mut v = json!({
            "tag":"AGARI",
            "who": who.to_string(),
            "fromWho": from.to_string(),
            "hai": hai.join(","),
            "machi": tile.id().to_string(),
            "ten": format!("{},{},{}", s.fu, points, limit_level(s.limit)),
            "yaku": yaku.join(","),
            "doraHai": dora.join(","),
            "ba": format!("{},{}", ba.0, ba.1),
            "sc": self.sc(before, deltas),
        });
        if !melds.is_empty() {
            v["m"] = json!(melds.join(","));
        }
        if !yakuman.is_empty() {
            v["yakuman"] = json!(yakuman.join(","));
        }
        if !ura.is_empty() {
            v["doraHaiUra"] = json!(ura.join(","));
        }
        if let Some(o) = owari {
            v["owari"] = json!(owari_string(&o));
        }
        self.out.msg(v);
    }

    fn emit_ryuukyoku(
        &self,
        kind: Option<&str>,
        ba: (u8, u8),
        hands: &[Option<Vec<Tile>>; SEATS],
        before: &[i32; SEATS],
        deltas: &[i32; SEATS],
        owari: Option<Vec<(i32, f32)>>,
    ) {
        let mut v = json!({
            "tag":"RYUUKYOKU",
            "ba": format!("{},{}", ba.0, ba.1),
            "sc": self.sc(before, deltas),
        });
        if let Some(k) = kind {
            v["type"] = json!(k);
        }
        for (i, h) in hands.iter().enumerate() {
            if let Some(h) = h {
                let tiles: Vec<String> = h.iter().map(|t| t.id().to_string()).collect();
                v[format!("hai{i}")] = json!(tiles.join(","));
            }
        }
        if let Some(o) = owari {
            v["owari"] = json!(owari_string(&o));
        }
        self.out.msg(v);
    }
}

/// Fallback winning tile when a client claims a tsumo with nothing drawn.
fn score_tile(hand: &[Tile]) -> Tile {
    hand.last().copied().unwrap_or(Tile(0))
}

fn claim_rank(c: &Claim) -> u8 {
    match c {
        Claim::Ron(_) => 3,
        Claim::Meld { kind: MeldKind::Chi, .. } => 1,
        Claim::Meld { .. } => 2,
        _ => 0,
    }
}

/// The dora a given indicator points at.
fn next_kind(k: u8) -> u8 {
    match k {
        0..=26 => (k / 9) * 9 + (k % 9 + 1) % 9,
        27..=30 => 27 + (k - 27 + 1) % 4,
        _ => 31 + (k - 31 + 1) % 3,
    }
}

fn limit_level(limit: &str) -> u32 {
    match limit {
        "満貫" => 1,
        "跳満" => 2,
        "倍満" => 3,
        "三倍満" => 4,
        "" => 0,
        _ => 5,
    }
}

fn owari_string(o: &[(i32, f32)]) -> String {
    o.iter().map(|(s, u)| format!("{s},{u:.1}")).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game<'a>(out: &'a Out) -> Game<'a> {
        Game::new(out, "test", 0, 12345, Duration::ZERO)
    }

    fn out() -> Out {
        Out { ev: std::sync::mpsc::channel().0, ctx: egui::Context::default() }
    }

    #[test]
    fn a_deal_uses_every_tile_once() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        let mut all: Vec<Tile> = g.wall.clone();
        all.extend(g.dead.iter().copied());
        for s in &g.seats {
            all.extend(s.hand.iter().copied());
        }
        all.sort();
        assert_eq!(all.len(), 136);
        assert!(all.windows(2).all(|w| w[0] != w[1]), "a tile was dealt twice");
        assert_eq!(g.wall.len(), 70, "live wall after the deal");
        assert!(g.seats.iter().all(|s| s.hand.len() == 13));
    }

    /// 234m 345p 678p 234s + 5s: tanyao, waiting on the 5s alone.
    fn tanyao_tenpai() -> Vec<Tile> {
        [1, 2, 3, 11, 12, 13, 14, 15, 16, 19, 20, 21, 22].iter().map(|k| Tile(k * 4 + 1)).collect()
    }

    #[test]
    fn a_tenpai_hand_is_offered_the_moves_it_has() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        g.oya = 0;
        let mut hand = tanyao_tenpai();
        let drawn = Tile(22 * 4 + 2); // the 5s that completes it
        hand.push(drawn);
        hand.sort();
        g.seats[0].hand = hand;
        g.seats[0].drawn = Some(drawn);
        let offers = g.turn_offers(0, false);
        assert!(offers & offer::TSUMO != 0, "a complete hand should be offered the win");
        assert!(offers & offer::RIICHI != 0, "a closed tenpai hand should be offered riichi");
        assert_eq!(offers & offer::KYUUSHU, 0);
    }

    #[test]
    fn ron_is_offered_unless_the_wait_is_in_our_own_pond() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        g.oya = 0;
        g.seats[0].hand = tanyao_tenpai();
        let tile = Tile(22 * 4 + 2);
        assert!(g.claim_offers(0, tile, false) & offer::RON != 0);
        // the same tile already thrown once: furiten, and the hand can only be completed
        // by drawing it
        g.seats[0].pond.push(Tile(22 * 4 + 3));
        assert_eq!(g.claim_offers(0, tile, false) & offer::RON, 0);
    }

    #[test]
    fn a_riichi_hand_may_only_ron() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        g.oya = 0;
        g.seats[0].hand = tanyao_tenpai();
        // our 3p4p could take a 2p from the player on our left
        let chi = Tile(10 * 4 + 2);
        g.seats[3].pond.push(chi);
        assert!(g.claim_offers(0, chi, false) & offer::CHI != 0);
        g.seats[0].riichi = true;
        assert_eq!(g.claim_offers(0, chi, false), 0, "no calling after riichi");
        assert!(g.kan_options(0).is_empty(), "no kan after riichi either");
        assert!(g.claim_offers(0, Tile(22 * 4 + 2), false) & offer::RON != 0, "but the win still stands");
    }

    #[test]
    fn a_riichi_costs_a_stick_and_is_announced() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        g.complete_riichi(1, true);
        assert_eq!(g.scores[1], START_SCORE - 1000);
        assert_eq!(g.sticks, 1);
        assert!(g.seats[1].riichi && g.seats[1].ippatsu);
        // a call in the same go-around takes the ippatsu away
        g.complete_riichi(2, false);
        assert!(g.seats[2].riichi && !g.seats[2].ippatsu);
        assert_eq!(g.sticks, 2);
    }

    #[test]
    fn four_of_the_same_wind_to_start_is_an_abortive_draw() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        for (i, s) in g.seats.iter_mut().enumerate() {
            s.pond.push(Tile(27 * 4 + i as u8)); // 東 all round
        }
        assert!(g.four_winds());
        g.seats[3].pond[0] = Tile(28 * 4); // …except the last one throws 南
        assert!(!g.four_winds());
        g.seats[3].pond[0] = Tile(27 * 4 + 3);
        g.calls = 1; // a call in between keeps the hand alive too
        assert!(!g.four_winds());
    }

    #[test]
    fn nine_terminal_kinds_may_be_abandoned() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        let junk: Vec<Tile> = [0, 8, 9, 17, 18, 26, 27, 28, 29, 30, 31, 32, 33, 1]
            .iter()
            .map(|k| Tile(k * 4))
            .collect();
        g.seats[0].hand = junk;
        assert!(g.nine_kinds(0));
        assert!(g.turn_offers(0, false) & offer::KYUUSHU != 0);
        g.seats[0].hand = tanyao_tenpai();
        assert!(!g.nine_kinds(0));
    }

    #[test]
    fn payments_match_the_scorer() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        g.honba = 2;
        g.sticks = 1;
        // 234m 234p 234s 234s + 55z, a plain non-dealer hand
        let hand: Vec<Tile> = [1, 2, 3, 10, 11, 12, 19, 20, 21, 19, 20, 21, 31]
            .iter()
            .enumerate()
            .map(|(i, k)| Tile(k * 4 + (i % 4) as u8))
            .collect();
        g.seats[1].hand = hand.clone();
        g.oya = 0;
        let win = Tile(31 * 4 + 1);
        let mut full = hand.clone();
        full.push(win);
        let s = score::score(&full, &[], win, &g.win_context(1, false, false, false)).expect("a scoring hand");
        let d = g.win_deltas(1, 0, &s, false);
        assert_eq!(d[1], s.total as i32, "the winner gains exactly what the scorer says");
        assert_eq!(d[0], -(s.ron as i32));
        assert_eq!(d.iter().sum::<i32>(), g.sticks as i32 * 1000);
    }

    #[test]
    fn a_tsumo_is_paid_by_everyone() {
        let o = out();
        let mut g = game(&o);
        g.oya = 2;
        let s = score::Score {
            yaku: vec![("立直".into(), 1)],
            yakuman: Vec::new(),
            han: 1,
            fu: 40,
            fu_lines: Vec::new(),
            wait: score::Wait::Ryanmen,
            form: String::new(),
            base_points: 0,
            limit: "",
            ron: 0,
            tsumo: (1300, 700),
            total: 2700,
        };
        let d = g.win_deltas(0, 0, &s, true);
        assert_eq!(d[2], -1300, "the dealer pays the larger share");
        assert_eq!(d[1], -700);
        assert_eq!(d[3], -700);
        assert_eq!(d[0], 2700);
    }

    #[test]
    fn exhaustive_draw_splits_three_thousand() {
        let o = out();
        let mut g = game(&o);
        g.deal();
        // give seats 0 and 1 a tenpai hand, leave the others hopeless
        let tenpai: Vec<Tile> = [0, 1, 2, 9, 10, 11, 18, 19, 20, 27, 27, 30, 30]
            .iter()
            .enumerate()
            .map(|(i, k)| Tile(k * 4 + (i % 4) as u8))
            .collect();
        let junk: Vec<Tile> = [0, 4, 8, 9, 13, 17, 18, 22, 26, 27, 29, 31, 33]
            .iter()
            .map(|k| Tile(k * 4 + 3))
            .collect();
        g.seats[0].hand = tenpai.clone();
        g.seats[1].hand = tenpai;
        g.seats[2].hand = junk.clone();
        g.seats[3].hand = junk;
        let (d, tenpai, nagashi) = g.draw_deltas();
        assert!(!nagashi);
        assert_eq!(tenpai, [true, true, false, false]);
        assert_eq!(d, [1500, 1500, -1500, -1500]);
    }

    #[test]
    fn final_scores_add_up_to_the_table() {
        let o = out();
        let mut g = game(&o);
        g.first_oya = 0;
        g.scores = [35000, 28000, 22000, 15000];
        let owari = g.owari();
        assert_eq!(owari[0], (350, 5.0 + 20.0 + 20.0)); // over the line, oka and uma
        assert_eq!(owari[3].1, -15.0 - 20.0);
        let total: f32 = owari.iter().map(|(_, u)| u).sum();
        assert!(total.abs() < 0.001, "uma and oka cancel out: {total}");
    }

    #[test]
    fn the_last_hand_ends_the_game_only_once_someone_is_over_the_line() {
        let o = out();
        let mut g = game(&o);
        g.round = 3; // 東4
        g.scores = [29000, 25000, 25000, 21000];
        assert!(!g.is_over(false), "nobody has 30000 yet, so play continues into 南");
        g.scores[0] = 31000;
        assert!(g.is_over(false));
        g.scores = [10000, 10000, 10000, 70000];
        g.round = 0;
        assert!(!g.is_over(false), "east 1 with a big leader still has hands to play");
        g.scores[0] = -500;
        assert!(g.is_over(false), "a bankrupt player ends it immediately");
    }
}
