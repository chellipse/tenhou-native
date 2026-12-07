//! The eframe application: input handling, state, and screen composition.

mod art;
pub mod canvas;
pub mod draw;
pub mod face;

use crate::game::{GameState, PendingKind, Phase};
use crate::hand;
use crate::meld::MeldKind;
use crate::names;
use crate::score;
use crate::tile::counts;
use face::TileStyle;
use crate::keys::{Action, Keymap};
use crate::net::{self, Link, NetEvent};
use crate::protocol::{ClientMsg, ServerMsg, gametype, offer};
use crate::tile::Tile;
use egui::{Align2, Color32, Rect, pos2, vec2};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Options {
    pub name: String,
    pub sx: char,
    pub url: String,
    pub replay: Option<String>,
    pub replay_delay_ms: u64,
    /// Start offline, playing the built-in opponents instead of the server.
    pub local: bool,
    /// Fixed shuffle seed for offline play.
    pub seed: Option<u64>,
    /// Pause before each move an offline opponent makes.
    pub bot_delay_ms: u64,
    pub auto_join: Option<u8>,
    pub autoplay: bool,
    pub autoplay_delay_ms: u64,
    pub verbose: bool,
    pub tile_style: TileStyle,
    pub tilesheet: bool,
    /// Multiplier on every label's font size.
    pub text_scale: f32,
    /// Show English in parentheses beside the Japanese.
    pub gloss: bool,
    /// Scripted key presses for headless testing, see `KeyScript`.
    pub press: Option<String>,
}

/// Timed synthetic key presses, for driving the UI in tests: "1500:c,2200:2".
/// Each entry is `delay_ms:key`, where key is an egui key name optionally prefixed
/// with `S-` (shift) or `C-` (ctrl).
struct KeyScript {
    steps: Vec<(Duration, egui::Key, egui::Modifiers)>,
    start: Instant,
    next: usize,
}

impl KeyScript {
    fn parse(spec: &str) -> KeyScript {
        let mut steps = Vec::new();
        for item in spec.split(',') {
            let Some((ms, key)) = item.trim().split_once(':') else { continue };
            let Ok(ms) = ms.trim().parse::<u64>() else { continue };
            let mut key = key.trim();
            let mut modifiers = egui::Modifiers::NONE;
            if let Some(rest) = key.strip_prefix("S-") {
                modifiers.shift = true;
                key = rest;
            } else if let Some(rest) = key.strip_prefix("C-") {
                modifiers.ctrl = true;
                key = rest;
            }
            let name = if key.len() == 1 { key.to_uppercase() } else { key.to_string() };
            if let Some(k) = egui::Key::from_name(&name) {
                steps.push((Duration::from_millis(ms), k, modifiers));
            } else {
                eprintln!("--press: unknown key {key:?}");
            }
        }
        steps.sort_by_key(|(d, _, _)| *d);
        KeyScript { steps, start: Instant::now(), next: 0 }
    }

    /// Push any presses that are now due into this frame's events.
    fn feed(&mut self, raw: &mut egui::RawInput) {
        let elapsed = self.start.elapsed();
        while self.next < self.steps.len() && self.steps[self.next].0 <= elapsed {
            let (_, key, modifiers) = self.steps[self.next];
            eprintln!("-- press {key:?}");
            for pressed in [true, false] {
                raw.events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
            }
            self.next += 1;
        }
    }
}

pub struct Preset {
    pub key: u8,
    pub label: &'static str,
    pub lobby: u32,
    pub game_type: u32,
}

pub const PRESETS: &[Preset] = &[
    Preset { key: 1, label: "四麻 東風  一般  喰断・赤あり", lobby: 0, game_type: gametype::ONLINE },
    Preset { key: 2, label: "四麻 東南  一般  喰断・赤あり", lobby: 0, game_type: gametype::ONLINE | gametype::HANCHAN },
    Preset { key: 3, label: "四麻 東風  一般 速", lobby: 0, game_type: gametype::ONLINE | gametype::FAST },
    Preset { key: 4, label: "三麻 東風  一般", lobby: 0, game_type: gametype::ONLINE | gametype::SANMA },
    Preset { key: 5, label: "三麻 東南  一般", lobby: 0, game_type: gametype::ONLINE | gametype::SANMA | gametype::HANCHAN },
    Preset { key: 7, label: "テスト対局  四麻 東風  対COM", lobby: 0, game_type: gametype::FAST },
    Preset { key: 8, label: "テスト対局  三麻 東風  対COM", lobby: 0, game_type: gametype::SANMA },
];

/// Tables dealt in this process instead of by the server. The opponents are ours either
/// way, so the only choice left is how long the game runs. Four players only.
pub const LOCAL_PRESETS: &[Preset] = &[
    Preset { key: 1, label: "ローカル対戦  四麻 東風  対COM", lobby: 0, game_type: 0 },
    Preset { key: 2, label: "ローカル対戦  四麻 東南  対COM", lobby: 0, game_type: gametype::HANCHAN },
];

/// What choosing a menu entry does.
#[derive(Clone, Debug)]
pub enum Pick {
    Send(ClientMsg),
    /// Go on to choose the riichi discard, as `r` does.
    Riichi,
    /// Let the tile go by.
    Pass,
}

/// One entry of the call menu: what choosing it does, what it would build, and what it costs us.
#[derive(Clone, Debug)]
pub struct MenuOption {
    pub pick: Pick,
    pub row: draw::MeldRow,
    /// Tiles from our hand the call would use.
    pub consumed: Vec<Tile>,
}

#[derive(Clone, Debug)]
pub enum Mode {
    Normal,
    RiichiSelect,
    Menu { title: String, options: Vec<MenuOption>, cursor: usize },
}

pub struct App {
    opts: Options,
    keymap: Keymap,
    link: Link,
    game: GameState,
    /// Selected hand indices `[lo, hi)`. Narrowed with j/k, or a single index moved with h/l.
    sel: (usize, usize),
    /// Selection is on the drawn tile rather than the hand range.
    sel_drawn: bool,
    /// Enter was pressed once on a multi-tile selection; a second Enter discards the drawn tile.
    confirm_armed: bool,
    /// Previous selections, pushed on every narrowing so `u` can step back.
    sel_history: Vec<((usize, usize), bool)>,
    tile_style: TileStyle,
    text_scale: f32,
    gloss: bool,
    /// Playing the built-in opponents in this process rather than over the wire.
    local: bool,
    mode: Mode,
    log: Vec<String>,
    show_log: bool,
    show_help: bool,
    status: String,
    connected: bool,
    closed: Option<String>,
    queued: Option<String>,
    result_shown_at: Option<Instant>,
    legal_cache: Vec<Tile>,
    auto_pass: bool,
    auto_discard: bool,
    auto_win: bool,
    /// Cached per-frame analysis (info panel, furiten warnings), rebuilt when the hand changes.
    analysis: Analysis,
    /// Our discards measured against the fastest ones, for the top-left panel.
    efficiency: draw::Efficiency,
    /// Last known game id for rejoining after a disconnect.
    rejoin_gpid: Option<String>,
    /// Wall-clock of an automatic reconnect attempt, so we don't spin.
    reconnect_at: Option<Instant>,
    keys_script: Option<KeyScript>,
}

#[derive(Default)]
struct Analysis {
    key: (Vec<Tile>, Option<Tile>, bool, u8, u32),
    info: draw::Info,
    furiten_warn: Vec<bool>,
    furiten_now: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        install_fonts(&cc.egui_ctx);
        let link = open_link(&opts, opts.local, cc.egui_ctx.clone());
        draw::set_text_scale(opts.text_scale);
        names::set_gloss(opts.gloss);
        App {
            tile_style: opts.tile_style,
            text_scale: opts.text_scale,
            gloss: opts.gloss,
            local: opts.local,
            keys_script: opts.press.as_deref().map(KeyScript::parse),
            opts,
            keymap: Keymap::default(),
            link,
            game: GameState::default(),
            sel: (0, 0),
            sel_drawn: false,
            confirm_armed: false,
            sel_history: Vec::new(),
            mode: Mode::Normal,
            log: Vec::new(),
            show_log: false,
            show_help: false,
            status: "connecting…".into(),
            connected: false,
            closed: None,
            queued: None,
            result_shown_at: None,
            legal_cache: Vec::new(),
            auto_pass: false,
            auto_discard: false,
            auto_win: false,
            analysis: Analysis::default(),
            efficiency: draw::Efficiency::default(),
            rejoin_gpid: None,
            reconnect_at: None,
        }
    }

    fn feed_scripted_keys(&mut self, raw: &mut egui::RawInput) {
        if let Some(s) = &mut self.keys_script {
            s.feed(raw);
        }
    }

    fn push_log(&mut self, s: String) {
        if self.opts.verbose {
            eprintln!("{s}");
        }
        self.log.push(s);
        if self.log.len() > 400 {
            self.log.drain(0..100);
        }
    }

    fn send(&mut self, msg: ClientMsg) {
        self.link.send(msg);
    }

    /// Send an in-game action and stop showing the prompt for it.
    fn act(&mut self, msg: ClientMsg) {
        if let ClientMsg::Discard(t) = msg {
            self.review_discard(t);
        }
        self.send(msg);
        self.game.spend_clock();
        self.game.pending = None;
        self.mode = Mode::Normal;
        self.confirm_armed = false;
    }

    /// Measure a discard we are making against the fastest one we had, using only what we can
    /// see: our tiles, the ponds, the melds and the dora indicators. Speed alone, one draw
    /// ahead; value, yaku and safety do not enter into it. After riichi there is no choice to
    /// judge, so those discards are left out.
    fn review_discard(&mut self, t: Tile) {
        let g = &self.game;
        if g.players[0].riichi {
            return;
        }
        let all = g.all_tiles();
        let c = counts(&all);
        let melds = g.players[0].melds.iter().filter(|m| m.kind != MeldKind::Nuki).count();
        let visible = g.visible_counts();
        let mut unseen: [u8; 34] = std::array::from_fn(|k| 4u8.saturating_sub(visible[k]));
        if g.player_count == 3 {
            // no 2m-8m in a three-player set
            unseen[1..8].fill(0);
        }
        let open = |k: u8| all.iter().any(|x| x.kind() == k && g.discard_block(*x).is_none());
        let cuts = hand::cuts(&c, melds, &unseen, open);
        let (Some(best), Some(ours)) = (cuts.first().copied(), cuts.iter().find(|x| x.kind == t.kind()).copied()) else {
            return;
        };
        // Retain each cut's hand analysis for manual verification of the verdict.
        let leave = |k: u8| {
            let mut after = c;
            after[k as usize] -= 1;
            let mut draws = hand::improving(&after, melds, &unseen);
            if g.player_count == 3 {
                draws.retain(|&(k, _)| !(1..8).contains(&k));
            }
            draw::Leave { form: hand::special_form(&after, melds), draws }
        };
        let review = draw::CutReview {
            turn: g.players[0].discards.len() + 1,
            tile: t,
            ours,
            ours_leave: leave(ours.kind),
            best: cuts.iter().filter(|x| x.as_fast_as(&best)).map(|x| x.kind).collect(),
            best_cut: best,
            best_leave: leave(best.kind),
        };
        self.efficiency.game.1 += 1;
        self.efficiency.game.0 += u32::from(review.ok());
        self.efficiency.hand.push(review);
    }

    fn pick(&mut self, pick: Pick) {
        match pick {
            Pick::Send(msg) => self.act(msg),
            Pick::Riichi => {
                self.mode = Mode::Normal;
                self.begin_riichi();
            }
            Pick::Pass => {
                self.game.note_pass();
                self.act(ClientMsg::Pass);
            }
        }
    }

    /// Reset the selection for a new decision: the whole hand, ready to be narrowed with j/k.
    fn reset_selection(&mut self) {
        let n = self.game.hand.len();
        self.sel = (0, n);
        self.sel_drawn = false;
        self.confirm_armed = false;
        self.sel_history.clear();
    }

    /// Open a fresh connection. With `rejoin`, HELO carries the last game id so the server
    /// puts us back into a running game (REINIT follows).
    fn reconnect(&mut self, ctx: &egui::Context, rejoin: bool) {
        self.link = open_link(&self.opts, self.local, ctx.clone());
        if !rejoin {
            self.rejoin_gpid = None;
        }
        self.game = GameState::default();
        self.connected = false;
        self.closed = None;
        self.queued = None;
        self.mode = Mode::Normal;
        self.reconnect_at = None;
        self.status = if rejoin { "再接続中…".into() } else { "connecting…".into() };
    }

    fn handle_net(&mut self, ctx: &egui::Context) {
        for ev in self.link.poll() {
            match ev {
                NetEvent::Connected => {
                    self.connected = true;
                    self.status = "connected".into();
                    let msg = ClientMsg::Helo { name: self.opts.name.clone(), sx: self.opts.sx, gpid: self.rejoin_gpid.clone() };
                    self.send(msg);
                }
                NetEvent::Sent(frame) => self.push_log(format!(">> {frame}")),
                NetEvent::Closed(why) => {
                    self.closed = Some(why.clone());
                    self.status = format!("disconnected: {why}");
                    self.push_log(format!("-- closed: {why}"));
                    // mid-game drop: try to get back in automatically
                    let mid_game = matches!(self.game.phase, Phase::Playing | Phase::Starting | Phase::RoundEnd);
                    if mid_game && self.opts.replay.is_none() && why != "bye" {
                        self.rejoin_gpid = self.game.gpid.clone();
                        self.reconnect_at = Some(Instant::now() + Duration::from_secs(2));
                    }
                }
                NetEvent::Received { raw, msg } => {
                    self.push_log(format!("<< {raw}"));
                    let Some(msg) = msg else { continue };
                    self.game.apply(&msg);
                    self.on_msg(&msg, ctx);
                }
            }
        }
    }

    fn on_msg(&mut self, msg: &ServerMsg, _ctx: &egui::Context) {
        match msg {
            ServerMsg::Helo { uname, .. } => {
                self.status = format!("logged in as {uname}");
                if let Some(n) = self.opts.auto_join.take() {
                    self.lobby_key(Action::Choice(n));
                }
            }
            ServerMsg::Rejoin { t } => {
                self.send(ClientMsg::Join { t: Some(t.clone()) });
                self.status = "waiting for players…".into();
            }
            ServerMsg::Go { .. } => {
                self.send(ClientMsg::Gok);
                self.queued = None;
                self.rejoin_gpid = None;
                self.efficiency = draw::Efficiency::default();
                self.status = "game found".into();
            }
            ServerMsg::Taikyoku { .. } => self.send(ClientMsg::NextReady),
            ServerMsg::Init(_) => {
                self.reset_selection();
                self.efficiency.hand.clear();
                self.mode = Mode::Normal;
                self.result_shown_at = None;
                self.status.clear();
            }
            ServerMsg::Draw { who: 0, .. } => {
                self.reset_selection();
                self.mode = Mode::Normal;
                self.legal_cache = self.game.riichi_discards();
            }
            ServerMsg::Naki { who: 0, .. } => {
                self.reset_selection();
                self.mode = Mode::Normal;
            }
            ServerMsg::Discard { offers, .. } | ServerMsg::Naki { offers, .. } if *offers != 0 => {
                self.mode = Mode::Normal;
            }
            ServerMsg::Agari(_) | ServerMsg::Ryuukyoku(_) => {
                self.result_shown_at = Some(Instant::now());
                self.mode = Mode::Normal;
            }
            ServerMsg::Err { code } => self.status = format!("server error {code}"),
            ServerMsg::Rehelo => self.status = "server asked for reconnect (REHELO)".into(),
            _ => {}
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        let actions = self.keymap.actions_from_events(&events);
        for a in actions {
            if self.show_help {
                self.show_help = false;
                continue;
            }
            match a {
                Action::ToggleLog => self.show_log = !self.show_log,
                Action::ToggleTileStyle => {
                    self.tile_style = self.tile_style.toggle();
                    self.status = format!("牌の表示: {}", self.tile_style.label());
                }
                Action::TextBigger | Action::TextSmaller => {
                    let step = if a == Action::TextBigger { 0.1 } else { -0.1 };
                    self.text_scale = (self.text_scale + step).clamp(0.6, 2.5);
                    draw::set_text_scale(self.text_scale);
                    self.status = format!("文字サイズ {:.0}%", self.text_scale * 100.0);
                }
                Action::ToggleLocal if matches!(self.game.phase, Phase::Lobby | Phase::Queued) => {
                    let on = !self.local;
                    self.set_local(ctx, on);
                }
                Action::ToggleGloss => {
                    self.gloss = !self.gloss;
                    names::set_gloss(self.gloss);
                    self.status = if self.gloss { "英語併記: on".into() } else { "英語併記: off".into() };
                }
                Action::ToggleAutoPass => {
                    self.auto_pass = !self.auto_pass;
                    self.status = format!("自動スルー: {}", on_off(self.auto_pass));
                }
                Action::ToggleAutoDiscard => {
                    self.auto_discard = !self.auto_discard;
                    self.status = format!("リーチ後自動ツモ切り: {}", on_off(self.auto_discard));
                }
                Action::ToggleAutoWin => {
                    self.auto_win = !self.auto_win;
                    self.status = format!("自動和了: {}", on_off(self.auto_win));
                }
                // the log only exists once the game is over, when there is nothing left to accept
                Action::Accept if self.game.phase != Phase::Playing => {
                    if let Some(url) = self.game.log_url() {
                        ctx.copy_text(url.clone());
                        self.status = format!("コピーしました: {url}");
                    } else {
                        self.status = "牌譜はまだありません".into();
                    }
                }
                Action::Reconnect if self.opts.replay.is_none() => {
                    let rejoin = self.game.gpid.is_some() && self.game.phase != Phase::GameOver;
                    if rejoin {
                        self.rejoin_gpid = self.game.gpid.clone();
                    }
                    self.send(ClientMsg::Bye);
                    self.reconnect(ctx, rejoin);
                }
                Action::Help => self.show_help = true,
                Action::Quit if self.game.phase == Phase::Lobby || self.game.phase == Phase::GameOver || self.closed.is_some() => {
                    self.send(ClientMsg::Bye);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                _ => self.dispatch(a, ctx),
            }
        }
    }

    fn dispatch(&mut self, a: Action, ctx: &egui::Context) {
        // menus first: digits pick directly, h/l/j/k move, Enter confirms
        if let Mode::Menu { options, cursor, .. } = &mut self.mode {
            let n = options.len();
            match a {
                Action::Choice(i) => {
                    if let Some(o) = options.get(i as usize - 1) {
                        let pick = o.pick.clone();
                        self.pick(pick);
                    }
                }
                Action::Confirm | Action::Accept => {
                    if let Some(o) = options.get(*cursor) {
                        let pick = o.pick.clone();
                        self.pick(pick);
                    }
                }
                Action::Left | Action::Up | Action::SplitLeft => *cursor = cursor.saturating_sub(1),
                Action::Right | Action::Down | Action::SplitRight => *cursor = (*cursor + 1).min(n.saturating_sub(1)),
                Action::First => *cursor = 0,
                Action::Last => *cursor = n.saturating_sub(1),
                Action::Cancel => self.mode = Mode::Normal,
                _ => {}
            }
            return;
        }
        match self.game.phase {
            Phase::Lobby | Phase::Queued => self.lobby_key(a),
            Phase::RoundEnd => {
                if a == Action::Confirm {
                    self.send(ClientMsg::NextReady);
                    self.game.phase = Phase::Starting;
                    self.status = "next round…".into();
                }
            }
            Phase::GameOver => {
                if a == Action::Confirm {
                    self.send(ClientMsg::Bye);
                    self.reconnect(ctx, false);
                }
            }
            Phase::Starting => {}
            Phase::Playing => self.play_key(a),
        }
    }

    /// Tables on offer: the server's, or the ones we can deal ourselves.
    fn presets(&self) -> &'static [Preset] {
        if self.local { LOCAL_PRESETS } else { PRESETS }
    }

    /// Switch between playing the server and playing the built-in opponents. Either way
    /// this means a fresh link, so it is only allowed from the lobby.
    fn set_local(&mut self, ctx: &egui::Context, on: bool) {
        self.send(ClientMsg::Bye);
        self.local = on;
        self.reconnect(ctx, false);
        self.status = if on { "ローカル対戦: サーバーに接続しません".into() } else { "天鳳サーバー".into() };
    }

    fn lobby_key(&mut self, a: Action) {
        match a {
            Action::Choice(n) if self.queued.is_none() && self.connected => {
                if let Some(p) = self.presets().iter().find(|p| p.key == n) {
                    let t = format!("{},{}", p.lobby, p.game_type);
                    self.send(ClientMsg::Join { t: Some(t.clone()) });
                    self.queued = Some(p.label.to_string());
                    self.game.phase = Phase::Queued;
                    self.status = format!("queued: {}", p.label);
                }
            }
            Action::Cancel if self.queued.is_some() => {
                self.send(ClientMsg::Join { t: None });
                self.queued = None;
                self.game.phase = Phase::Lobby;
                self.status = "queue cancelled".into();
            }
            _ => {}
        }
    }

    fn play_key(&mut self, a: Action) {
        let Some(pending) = self.game.pending.clone() else { return };
        match pending.kind {
            PendingKind::OurTurn { drawn } => self.turn_key(a, drawn, pending.offers),
            PendingKind::Claim { tile, .. } => self.claim_key(a, tile, pending.offers),
        }
    }

    /// The single tile the selection points at, if it is narrowed to one.
    fn selected_tile(&self) -> Option<Tile> {
        if self.sel_drawn {
            return self.game.drawn;
        }
        let (lo, hi) = self.sel;
        if hi - lo == 1 { self.game.hand.get(lo).copied() } else { None }
    }

    /// Cursor position used as the anchor for h/l movement.
    fn anchor(&self) -> usize {
        if self.sel_drawn { self.game.hand.len() } else { self.sel.0 }
    }

    fn set_cursor(&mut self, i: usize) {
        let n = self.game.hand.len();
        if i >= n && self.game.drawn.is_some() {
            self.sel_drawn = true;
            self.sel = (n, n);
        } else {
            self.sel_drawn = false;
            let i = i.min(n.saturating_sub(1));
            self.sel = (i, i + 1);
        }
        self.confirm_armed = false;
    }

    /// Try to discard `t`, honouring riichi mode.
    fn discard(&mut self, t: Tile) {
        if let Some(b) = self.game.discard_block(t) {
            self.status = b.note().into();
            return;
        }
        if matches!(self.mode, Mode::RiichiSelect) {
            if !self.legal_cache.iter().any(|l| l.kind() == t.kind()) {
                self.status = "その牌ではテンパイしません".into();
                return;
            }
            self.send(ClientMsg::Reach);
            self.game.riichi_pending = true;
        }
        self.act(ClientMsg::Discard(t));
    }

    fn turn_key(&mut self, a: Action, drawn: Option<Tile>, offers: u8) {
        let n = self.game.hand.len();
        let max = if drawn.is_some() { n } else { n.saturating_sub(1) };
        let riichi_mode = matches!(self.mode, Mode::RiichiSelect);
        match a {
            Action::Left => {
                let i = if self.sel_drawn || self.sel.1 - self.sel.0 > 1 { self.anchor() } else { self.anchor().saturating_sub(1) };
                self.set_cursor(i.min(max));
            }
            Action::Right => {
                let i = if self.sel.1 - self.sel.0 > 1 && !self.sel_drawn { self.sel.1 - 1 } else { (self.anchor() + 1).min(max) };
                self.set_cursor(i);
            }
            Action::First => self.set_cursor(0),
            Action::Last => self.set_cursor(max),
            Action::SelectDrawn => {
                if drawn.is_some() {
                    self.set_cursor(n);
                }
            }
            Action::SplitLeft | Action::SplitRight => {
                // narrow the hand range to one half; from the drawn tile, start with the whole hand
                let (lo, hi) = if self.sel_drawn { (0, n) } else { self.sel };
                if hi - lo > 1 {
                    self.sel_history.push((self.sel, self.sel_drawn));
                    let mid = split_point(lo, hi);
                    self.sel = if a == Action::SplitLeft { (lo, mid) } else { (mid, hi) };
                    self.sel_drawn = false;
                }
                self.confirm_armed = false;
            }
            Action::UndoSplit => {
                if let Some((sel, drawn)) = self.sel_history.pop() {
                    self.sel = sel;
                    self.sel_drawn = drawn;
                }
                self.confirm_armed = false;
            }
            Action::Confirm => {
                if let Some(t) = self.selected_tile() {
                    self.discard(t);
                } else if self.confirm_armed {
                    if let Some(d) = drawn {
                        self.discard(d);
                    }
                } else {
                    self.confirm_armed = true;
                }
            }
            Action::Discard => {
                if let Some(t) = self.selected_tile() {
                    self.discard(t);
                }
            }
            Action::Tsumogiri => {
                if let Some(d) = drawn {
                    self.discard(d);
                }
            }
            Action::Riichi if offers & offer::RIICHI != 0 => {
                if riichi_mode {
                    self.mode = Mode::Normal;
                } else {
                    self.begin_riichi();
                }
            }
            Action::Accept => {
                let options = self.turn_menu(offers);
                self.offer_menu("選ぶ", options);
            }
            Action::Cancel => {
                if riichi_mode {
                    self.mode = Mode::Normal;
                } else {
                    self.reset_selection();
                }
            }
            Action::Tsumo if offers & offer::TSUMO != 0 => self.act(ClientMsg::Tsumo),
            Action::Kan if offers & offer::KAN != 0 => {
                let options = self.kan_menu();
                self.offer_menu("カン", options);
            }
            Action::Kyuushu if offers & offer::KYUUSHU != 0 => self.act(ClientMsg::Kyuushu),
            Action::Nuki if offers & offer::NUKI != 0 => {
                if let Some(t) = self.game.all_tiles().into_iter().find(|t| t.kind() == 30) {
                    self.act(ClientMsg::Nuki { hai: t });
                }
            }
            _ => {}
        }
    }

    /// Mark the tiles that keep tenpai and put the cursor on one, so the next discard declares.
    fn begin_riichi(&mut self) {
        self.legal_cache = self.game.riichi_discards();
        self.mode = Mode::RiichiSelect;
        if let Some(first) = self.legal_cache.first().copied()
            && !self.selected_tile().map(|t| self.legal_cache.iter().any(|l| l.kind() == t.kind())).unwrap_or(false)
        {
            let n = self.game.hand.len();
            let max = if self.game.drawn.is_some() { n } else { n.saturating_sub(1) };
            let i = self.game.hand.iter().position(|t| t.kind() == first.kind()).unwrap_or(max);
            self.set_cursor(i);
        }
    }

    /// Everything we could declare on our own turn besides a discard: tsumo, riichi, kans,
    /// the nine-terminal abort, a north.
    fn turn_menu(&self, offers: u8) -> Vec<MenuOption> {
        let mut v = Vec::new();
        let plain = |label: &str, pick: Pick, tiles: Vec<Tile>, note: &str| MenuOption {
            pick,
            row: draw::MeldRow { label: label.into(), tiles: tiles.into_iter().map(|t| (t, false)).collect(), note: note.into() },
            consumed: Vec::new(),
        };
        if offers & offer::TSUMO != 0 {
            v.push(plain("ツモ", Pick::Send(ClientMsg::Tsumo), self.game.drawn.into_iter().collect(), "→ 和了"));
        }
        if offers & offer::RIICHI != 0 {
            v.push(plain("リーチ", Pick::Riichi, Vec::new(), "→ 捨て牌を選ぶ"));
        }
        if offers & offer::KAN != 0 {
            v.extend(self.kan_menu());
        }
        if offers & offer::KYUUSHU != 0 {
            v.push(plain("九種九牌", Pick::Send(ClientMsg::Kyuushu), Vec::new(), "→ 流局"));
        }
        if offers & offer::NUKI != 0
            && let Some(t) = self.game.all_tiles().into_iter().find(|t| t.kind() == 30)
        {
            v.push(plain("北抜き", Pick::Send(ClientMsg::Nuki { hai: t }), vec![t], ""));
        }
        v
    }

    /// Build a menu entry: the meld it forms (claimed tile marked), and the shanten it leaves.
    fn meld_option(&self, label: &str, msg: ClientMsg, called: Option<Tile>, consumed: Vec<Tile>, extra: &[Tile], new_meld: bool) -> MenuOption {
        let mut tiles: Vec<(Tile, bool)> = consumed.iter().map(|t| (*t, false)).collect();
        tiles.extend(extra.iter().map(|t| (*t, false)));
        if let Some(c) = called {
            tiles.push((c, true));
        }
        tiles.sort_by_key(|(t, _)| (t.kind(), !t.is_red()));
        let note = self.after_call_note(&consumed, new_meld);
        MenuOption { pick: Pick::Send(msg), row: draw::MeldRow { label: label.to_string(), tiles, note }, consumed }
    }

    /// What our hand looks like after giving up `consumed` and gaining a meld.
    fn after_call_note(&self, consumed: &[Tile], new_meld: bool) -> String {
        let mut c = counts(&self.game.all_tiles());
        for t in consumed {
            let k = t.kind() as usize;
            c[k] = c[k].saturating_sub(1);
        }
        let melds = self.game.players[0].melds.iter().filter(|m| m.kind != MeldKind::Nuki).count() + usize::from(new_meld);
        match hand::shanten(&c, melds) {
            i8::MIN..=-1 => "→ 和了".to_string(),
            0 => "→ テンパイ".to_string(),
            n => format!("→ {n}向聴"),
        }
    }

    fn pon_menu(&self, tile: Tile) -> Vec<MenuOption> {
        self.game
            .pon_options(tile)
            .into_iter()
            .map(|(a, b)| self.meld_option("ポン", ClientMsg::Pon { hai0: a, hai1: b }, Some(tile), vec![a, b], &[], true))
            .collect()
    }

    fn chi_menu(&self, tile: Tile) -> Vec<MenuOption> {
        self.game
            .chi_options(tile)
            .into_iter()
            .map(|(a, b)| self.meld_option("チー", ClientMsg::Chi { hai0: a, hai1: b }, Some(tile), vec![a, b], &[], true))
            .collect()
    }

    /// Everything we could do with the offered tile, best first: ron, kan, pon, chi.
    fn claim_menu(&self, tile: Tile, offers: u8) -> Vec<MenuOption> {
        let mut v = Vec::new();
        if offers & offer::RON != 0 {
            let mut o = self.meld_option("ロン", ClientMsg::Ron, Some(tile), Vec::new(), &[], false);
            o.row.note = "→ 和了".into();
            v.push(o);
        }
        if offers & offer::KAN != 0 {
            let mine: Vec<Tile> = self.game.all_tiles().into_iter().filter(|t| t.kind() == tile.kind()).take(3).collect();
            v.push(self.meld_option("カン", ClientMsg::Daiminkan, Some(tile), mine, &[], true));
        }
        if offers & offer::PON != 0 {
            v.extend(self.pon_menu(tile));
        }
        if offers & offer::CHI != 0 {
            v.extend(self.chi_menu(tile));
        }
        v
    }

    /// Ankan and kakan available on our own turn.
    fn kan_menu(&self) -> Vec<MenuOption> {
        let all = self.game.all_tiles();
        self.game
            .kan_options()
            .into_iter()
            .map(|(closed, t)| {
                if closed {
                    let four: Vec<Tile> = all.iter().copied().filter(|x| x.kind() == t.kind()).take(4).collect();
                    self.meld_option("暗槓", ClientMsg::Ankan { hai: t }, None, four, &[], true)
                } else {
                    // the pon is already melded; only the fourth tile leaves our hand
                    let pon: Vec<Tile> = self
                        .game
                        .players[0]
                        .melds
                        .iter()
                        .find(|m| m.kind == MeldKind::Pon && m.base_kind() == t.kind())
                        .map(|m| m.tiles.clone())
                        .unwrap_or_default();
                    self.meld_option("加槓", ClientMsg::Kakan { hai: t }, None, vec![t], &pon, false)
                }
            })
            .collect()
    }

    fn claim_key(&mut self, a: Action, tile: Tile, offers: u8) {
        match a {
            Action::Pass | Action::Cancel => {
                self.game.note_pass();
                self.act(ClientMsg::Pass);
            }
            // Enter and y accept: directly when there is one thing to do, otherwise through a
            // menu of every choice, letting the tile go included
            Action::Confirm | Action::Accept => {
                let mut options = self.claim_menu(tile, offers);
                if options.len() > 1 {
                    options.push(MenuOption { pick: Pick::Pass, row: draw::MeldRow { label: "スルー".into(), ..Default::default() }, consumed: Vec::new() });
                }
                self.offer_menu("鳴く", options);
            }
            Action::Ron if offers & offer::RON != 0 => self.act(ClientMsg::Ron),
            Action::Pon if offers & offer::PON != 0 => {
                let options = self.pon_menu(tile);
                self.offer_menu("ポン", options);
            }
            Action::Chi if offers & offer::CHI != 0 => {
                let options = self.chi_menu(tile);
                self.offer_menu("チー", options);
            }
            Action::Kan if offers & offer::KAN != 0 => self.act(ClientMsg::Daiminkan),
            _ => {}
        }
    }

    fn offer_menu(&mut self, title: &str, options: Vec<MenuOption>) {
        match options.len() {
            0 => self.status = format!("{title}: 選択肢なし"),
            1 => {
                let pick = options[0].pick.clone();
                self.pick(pick);
            }
            _ => self.mode = Mode::Menu { title: title.to_string(), options, cursor: 0 },
        }
    }

    /// The buttons above the hand: each thing on offer with its own key, `y` on the one it
    /// would take, or on a 選ぶ button of its own when there is more than one to take.
    fn offer_buttons(&self) -> Vec<draw::OfferButton> {
        let Some(p) = &self.game.pending else { return Vec::new() };
        if matches!(self.mode, Mode::Menu { .. }) || self.game.phase != Phase::Playing {
            return Vec::new();
        }
        let k = |a: Action| self.keymap.keys_for(a);
        let button = |label: &'static str, keys: String| draw::OfferButton { label, keys, win: false, active: false, quiet: false };
        let o = p.offers;
        let mut v = Vec::new();
        let takes = match p.kind {
            PendingKind::OurTurn { .. } => {
                if o & offer::TSUMO != 0 {
                    v.push(draw::OfferButton { win: true, ..button("ツモ", k(Action::Tsumo)) });
                }
                if o & offer::RIICHI != 0 {
                    v.push(draw::OfferButton { active: matches!(self.mode, Mode::RiichiSelect), ..button("リーチ", k(Action::Riichi)) });
                }
                if o & offer::KAN != 0 {
                    v.push(button("カン", k(Action::Kan)));
                }
                if o & offer::KYUUSHU != 0 {
                    v.push(button("九種九牌", k(Action::Kyuushu)));
                }
                if o & offer::NUKI != 0 {
                    v.push(button("北抜き", k(Action::Nuki)));
                }
                self.turn_menu(o).len()
            }
            PendingKind::Claim { tile, .. } => {
                if o & offer::RON != 0 {
                    v.push(draw::OfferButton { win: true, ..button("ロン", k(Action::Ron)) });
                }
                if o & offer::KAN != 0 {
                    v.push(button("カン", k(Action::Kan)));
                }
                if o & offer::PON != 0 {
                    v.push(button("ポン", k(Action::Pon)));
                }
                if o & offer::CHI != 0 {
                    v.push(button("チー", k(Action::Chi)));
                }
                v.push(draw::OfferButton { quiet: true, ..button("スルー", k(Action::Pass)) });
                self.claim_menu(tile, o).len()
            }
        };
        if v.iter().all(|b| b.quiet) {
            return Vec::new();
        }
        let accept = match p.kind {
            // Enter discards on our own turn, so only y takes what is offered
            PendingKind::OurTurn { .. } => k(Action::Accept),
            PendingKind::Claim { .. } => format!("{} / {}", k(Action::Accept), self.keymap.keys_for(Action::Confirm).split('/').next().unwrap_or("Enter")),
        };
        match takes {
            0 => {}
            1 => {
                // one way to do one thing: y goes on its button. Two ways to pon (with or
                // without the red five) count as two, and get the 選ぶ button instead.
                if let Some(b) = v.iter_mut().find(|b| !b.quiet) {
                    b.keys = format!("{} / {accept}", b.keys);
                }
            }
            _ => v.insert(0, button("選ぶ", accept)),
        }
        v
    }

    /// Tiles the highlighted menu entry would take from our hand.
    fn menu_consumed(&self) -> &[Tile] {
        match &self.mode {
            Mode::Menu { options, cursor, .. } => options.get(*cursor).map(|o| o.consumed.as_slice()).unwrap_or(&[]),
            _ => &[],
        }
    }

    /// Apply the auto toggles to the pending decision.
    fn auto_step(&mut self) {
        let Some(p) = self.game.pending.clone() else { return };
        if !matches!(self.mode, Mode::Normal) {
            return;
        }
        match p.kind {
            PendingKind::OurTurn { drawn } => {
                if self.auto_win && p.offers & offer::TSUMO != 0 {
                    self.act(ClientMsg::Tsumo);
                } else if self.auto_discard && self.game.players[0].riichi && p.offers & (offer::TSUMO | offer::KAN) == 0 {
                    if let Some(d) = drawn {
                        if p.since.elapsed() >= Duration::from_millis(400) {
                            self.act(ClientMsg::Discard(d));
                        }
                    }
                }
            }
            PendingKind::Claim { .. } => {
                if self.auto_win && p.offers & offer::RON != 0 {
                    self.act(ClientMsg::Ron);
                } else if self.auto_pass && p.offers & offer::RON == 0 {
                    self.act(ClientMsg::Pass);
                }
            }
        }
    }

    /// Rebuild the info panel and furiten warnings when the hand or situation changed.
    fn refresh_analysis(&mut self) {
        let g = &self.game;
        let key = (g.hand.clone(), g.drawn, g.players[0].riichi, g.pending_offers(), g.our_draws + (g.players.iter().map(|p| p.discards.len() as u32).sum::<u32>() << 8));
        if key == self.analysis.key && g.phase == Phase::Playing {
            return;
        }
        self.analysis.key = key;
        self.analysis.info = draw::Info::default();
        self.analysis.furiten_warn.clear();
        self.analysis.furiten_now = false;
        if g.phase != Phase::Playing {
            return;
        }
        let visible = g.visible_counts();
        let remaining = |k: u8| 4u8.saturating_sub(visible[k as usize]);
        let melds = &g.players[0].melds;
        let mut info = draw::Info::default();

        let holding_14 = g.drawn.is_some() || g.hand.len() % 3 == 2;
        if holding_14 {
            // can we win on the drawn tile right now?
            let all = g.all_tiles();
            let win_tile = g.drawn.unwrap_or(*all.last().unwrap());
            if hand::is_complete(&counts(&all)) {
                if let Some(s) = score::score(&all, melds, win_tile, &g.win_context(true)) {
                    info.title = format!("和了形  {}", if s.is_yakuman() { "役満".to_string() } else { format!("{}翻{}符", s.han, s.fu) });
                    info.lines = score_lines(&s, true);
                } else {
                    info.title = "和了形 (役なし)".into();
                    info.title_color = Some(draw::CLAIM);
                }
            }
            // furiten warnings per slot
            let mut warn = Vec::new();
            for (i, t) in g.hand.iter().enumerate() {
                let (w, f) = g.after_discard(*t);
                warn.push(!w.is_empty() && f);
                let _ = i;
            }
            if let Some(d) = g.drawn {
                let (w, f) = g.after_discard(d);
                warn.push(!w.is_empty() && f);
            }
            self.analysis.furiten_warn = warn;
            // waits after discarding the selected tile (or the best candidate) when tenpai
            if info.title.is_empty() {
                let sel = self.selected_tile().or(g.drawn);
                let cand: Vec<Tile> = sel.into_iter().chain(g.riichi_discards()).collect();
                if let Some(t) = cand.iter().find(|t| !g.after_discard(**t).0.is_empty()) {
                    let (w, f) = g.after_discard(*t);
                    let thirteen: Vec<Tile> = {
                        let mut v = g.all_tiles();
                        if let Some(pos) = v.iter().position(|x| x == t) {
                            v.remove(pos);
                        }
                        v
                    };
                    info.title = format!("{} 切りでテンパイ{}", t.short(), if f { "（振聴）" } else { "" });
                    if f {
                        info.title_color = Some(draw::RED);
                    }
                    let mut ctx_r = g.win_context(false);
                    ctx_r.riichi = ctx_r.riichi || matches!(self.mode, Mode::RiichiSelect);
                    for k in w {
                        let win = Tile(k * 4 + 1);
                        let mut full = thirteen.clone();
                        full.push(win);
                        let summary = match score::score(&full, melds, win, &ctx_r) {
                            Some(s) => format!("{} {}", yaku_summary(&s), points_summary(&s)),
                            None => "役なし".into(),
                        };
                        info.waits.push(draw::WaitInfo { kind: k, remaining: remaining(k), summary });
                    }
                } else {
                    let sh = g.shanten();
                    info.title = if sh <= 0 { "テンパイ".into() } else { format!("{sh}向聴") };
                    info.title_color = Some(draw::TEXT_DIM);
                }
            }
        } else {
            // 13 tiles: show waits and what each would score on ron / tsumo
            let w = g.waits();
            if !w.is_empty() {
                let furiten = g.furiten_now();
                self.analysis.furiten_now = furiten;
                info.title = if furiten { "テンパイ（振聴）".into() } else { "テンパイ".into() };
                if furiten {
                    info.title_color = Some(draw::RED);
                }
                let ctx_r = g.win_context(false);
                let ctx_t = g.win_context(true);
                for k in w {
                    let win = Tile(k * 4 + 1);
                    let mut full = g.hand.clone();
                    full.push(win);
                    let ron = score::score(&full, melds, win, &ctx_r);
                    let tsumo = score::score(&full, melds, win, &ctx_t);
                    let summary = match (ron, tsumo) {
                        (Some(r), Some(t)) => format!("{}  ロン{} / ツモ{}", yaku_summary(&r), r.ron, tsumo_summary(&t)),
                        (None, Some(t)) => format!("{}  ツモのみ {}", yaku_summary(&t), tsumo_summary(&t)),
                        _ => "役なし".into(),
                    };
                    info.waits.push(draw::WaitInfo { kind: k, remaining: remaining(k), summary });
                }
            } else {
                let sh = g.shanten();
                info.title = format!("{sh}向聴");
                info.title_color = Some(draw::TEXT_DIM);
            }
        }
        self.analysis.info = info;
    }

    /// Test helper: play like the probe script does, after a short pause so the state is visible.
    fn autoplay_step(&mut self) {
        let Some(p) = self.game.pending.clone() else { return };
        if p.since.elapsed() < Duration::from_millis(self.opts.autoplay_delay_ms) {
            return;
        }
        match p.kind {
            PendingKind::OurTurn { drawn } => {
                if p.offers & offer::TSUMO != 0 {
                    self.act(ClientMsg::Tsumo);
                } else {
                    // after a call there is no drawn tile, and some of the hand may be barred
                    let pick = drawn.or_else(|| self.game.hand.iter().rev().find(|t| self.game.discard_block(**t).is_none()).copied());
                    if let Some(t) = pick {
                        self.act(ClientMsg::Discard(t));
                    }
                }
            }
            PendingKind::Claim { .. } => {
                if p.offers & offer::RON != 0 {
                    self.act(ClientMsg::Ron);
                } else {
                    self.act(ClientMsg::Pass);
                }
            }
        }
    }

    fn hint_line(&self) -> String {
        let k = |a: Action| self.keymap.keys_for(a);
        let mut parts: Vec<String> = Vec::new();
        match self.game.phase {
            Phase::Lobby | Phase::Queued => {
                if self.queued.is_some() {
                    parts.push(format!("[{}] キャンセル", k(Action::Cancel)));
                } else {
                    let last = self.presets().iter().map(|p| p.key).max().unwrap_or(1);
                    parts.push(format!("[1-{last}] 卓を選ぶ"));
                }
                parts.push(format!("[{}] 終了", k(Action::Quit)));
            }
            Phase::RoundEnd | Phase::GameOver => parts.push(format!("[{}] 続ける", k(Action::Confirm))),
            Phase::Starting => parts.push("開始待ち…".into()),
            Phase::Playing => {
                if let Mode::Menu { options, cursor, .. } = &self.mode {
                    parts.push(format!("[{}/{} {}/{}] 選ぶ", k(Action::Up), k(Action::Down), k(Action::SplitLeft), k(Action::SplitRight)));
                    if let Some(o) = options.get(*cursor) {
                        let shape: Vec<String> = o.row.tiles.iter().map(|(t, c)| if *c { format!("[{}]", t.short()) } else { t.short() }).collect();
                        parts.push(format!("[{}] {} {}", k(Action::Confirm), o.row.label, shape.join("")));
                    }
                    parts.push(format!("[1-{}] 直接", options.len()));
                    parts.push(format!("[{}] 戻る", k(Action::Cancel)));
                } else if let Some(p) = &self.game.pending {
                    let o = p.offers;
                    match p.kind {
                        PendingKind::OurTurn { .. } => {
                            if self.game.players[0].riichi {
                                parts.push("立直中: ツモ切りのみ".into());
                            } else if !self.game.kuikae.is_empty() {
                                let tiles: Vec<String> = self.game.kuikae.iter().map(|k| crate::tile::short_of_kind(*k, false)).collect();
                                parts.push(format!("喰い替え禁止: {}", tiles.join(" ")));
                            }
                            parts.push(format!("[{}] 移動", k(Action::Left) + "/" + &k(Action::Right)));
                            parts.push(format!("[{}] 絞る", k(Action::SplitLeft) + "/" + &k(Action::SplitRight)));
                            if !self.sel_history.is_empty() {
                                parts.push(format!("[{}] 戻す", k(Action::UndoSplit)));
                            }
                            if self.confirm_armed {
                                parts.push(format!("[{}] もう一度でツモ切り", k(Action::Confirm)));
                            } else if self.selected_tile().is_some() {
                                parts.push(format!("[{}] 捨てる", k(Action::Confirm)));
                            } else {
                                parts.push(format!("[{}×2] ツモ切り", k(Action::Confirm)));
                            }
                            if self.game.drawn.is_some() {
                                parts.push(format!("[{}] ツモ切り", k(Action::Tsumogiri)));
                            }
                            let turn = self.turn_menu(o);
                            match turn.as_slice() {
                                [] => {}
                                [one] => parts.push(format!("[{}] {}", k(Action::Accept), one.row.label)),
                                _ => parts.push(format!("[{}] 選ぶ…", k(Action::Accept))),
                            }
                            if o & offer::TSUMO != 0 {
                                parts.push(format!("[{}] ツモ", k(Action::Tsumo)));
                            }
                            if o & offer::RIICHI != 0 {
                                let on = matches!(self.mode, Mode::RiichiSelect);
                                parts.push(format!("[{}] リーチ{}", k(Action::Riichi), if on { " (選択中)" } else { "" }));
                            }
                            if o & offer::KAN != 0 {
                                parts.push(format!("[{}] カン", k(Action::Kan)));
                            }
                            if o & offer::KYUUSHU != 0 {
                                parts.push(format!("[{}] 九種九牌", k(Action::Kyuushu)));
                            }
                            if o & offer::NUKI != 0 {
                                parts.push(format!("[{}] 北抜き", k(Action::Nuki)));
                            }
                        }
                        PendingKind::Claim { tile, .. } => {
                            let n = self.claim_menu(tile, o).len();
                            let what = match (n, o & offer::RON != 0, o & offer::KAN != 0, o & offer::PON != 0) {
                                (1, true, _, _) => "ロン",
                                (1, _, true, _) => "カン",
                                (1, _, _, true) => "ポン",
                                (1, _, _, _) => "チー",
                                _ => "選ぶ…",
                            };
                            parts.push(format!("[{}/{}] {what}", k(Action::Accept), k(Action::Confirm)));
                            if o & offer::RON != 0 {
                                parts.push(format!("[{}] ロン", k(Action::Ron)));
                            }
                            if o & offer::PON != 0 {
                                parts.push(format!("[{}] ポン", k(Action::Pon)));
                            }
                            if o & offer::CHI != 0 {
                                parts.push(format!("[{}] チー", k(Action::Chi)));
                            }
                            if o & offer::KAN != 0 {
                                parts.push(format!("[{}] カン", k(Action::Kan)));
                            }
                            parts.push(format!("[{}] スルー", k(Action::Pass)));
                        }
                    }
                } else {
                    parts.push("相手の番…".into());
                }
            }
        }
        parts.join("   ")
    }

    /// The clock for the decision in front of us, if any. Offline there is nothing
    /// counting down — the engine waits as long as it takes — so the box stays away.
    fn clock(&self) -> Option<(&crate::clock::Clock, crate::clock::Tick)> {
        if self.local {
            return None;
        }
        let p = self.game.pending.as_ref()?;
        Some((&self.game.clock, self.game.clock.tick(p.since.elapsed())))
    }

    fn draw_lobby(&self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter();
        let fs = 20.0;
        let mut y = rect.top() + rect.height() * 0.18;
        draw::gt(p,pos2(rect.center().x, y), Align2::CENTER_CENTER, "天鳳", draw::fp(fs * 2.6), draw::TEXT);
        y += fs * 3.0;
        let who = if self.game.uname.is_empty() { self.opts.name.clone() } else { self.game.uname.clone() };
        draw::gt(p,pos2(rect.center().x, y), Align2::CENTER_CENTER, format!("{who}   {}", self.status), draw::fp(fs * 0.9), draw::TEXT_DIM);
        y += fs * 1.6;
        let where_ = if self.local { "ローカル対戦  時計なし" } else { "天鳳サーバー" };
        let col = if self.local { draw::LEGAL } else { draw::TEXT_DIM };
        draw::gt(p,
            pos2(rect.center().x, y),
            Align2::CENTER_CENTER,
            format!("[{}] 対局場所: {where_}", self.keymap.keys_for(Action::ToggleLocal)),
            draw::fp(fs * 0.9),
            col,
        );
        y += fs * 2.0;
        for pr in self.presets() {
            let col = if self.queued.as_deref() == Some(pr.label) { draw::CURSOR } else { draw::TEXT };
            draw::gt(p,pos2(rect.center().x - fs * 9.0, y), Align2::LEFT_CENTER, format!("[{}]  {}", pr.key, pr.label), draw::fp(fs), col);
            y += fs * 1.6;
        }
        if self.local {
            y += fs;
            draw::gt(p,pos2(rect.center().x, y), Align2::CENTER_CENTER, "この対局はこのPCの中だけで進みます", draw::fp(fs * 0.8), draw::TEXT_DIM);
        } else if self.opts.replay.is_some() {
            y += fs;
            draw::gt(p,pos2(rect.center().x, y), Align2::CENTER_CENTER, "リプレイモード: どれかを選ぶと記録が再生されます", draw::fp(fs * 0.8), draw::TEXT_DIM);
        }
    }

    fn draw_help(&self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter();
        let rows: Vec<(String, &str)> = vec![
            (self.keymap.keys_for(Action::Left) + " / " + &self.keymap.keys_for(Action::Right), "手牌の選択を移動"),
            (self.keymap.keys_for(Action::SplitLeft) + " / " + &self.keymap.keys_for(Action::SplitRight), "選択を左半分 / 右半分に絞る"),
            (self.keymap.keys_for(Action::UndoSplit), "絞り込みを一つ戻す"),
            (self.keymap.keys_for(Action::First) + " / " + &self.keymap.keys_for(Action::Last), "先頭 / 末尾へ"),
            (self.keymap.keys_for(Action::SelectDrawn), "ツモ牌を選択"),
            (self.keymap.keys_for(Action::Confirm), "選択牌を捨てる / 決定 (絞り切る前に2回でツモ切り)"),
            (self.keymap.keys_for(Action::ToggleTileStyle), "牌の絵柄を切替 (伝統 / 数字)"),
            (self.keymap.keys_for(Action::TextBigger) + " / " + &self.keymap.keys_for(Action::TextSmaller), "文字を大きく / 文字を小さく"),
            (self.keymap.keys_for(Action::ToggleGloss), "英語併記 切替"),
            (self.keymap.keys_for(Action::ToggleLocal), "ローカル対戦 切替 (ロビー時)"),
            (self.keymap.keys_for(Action::Accept), "鳴き・和了を受ける (一つなら即決、複数なら選ぶ)"),
            (self.keymap.keys_for(Action::Tsumogiri), "ツモ切り"),
            (self.keymap.keys_for(Action::Riichi), "リーチ (選択モード切替)"),
            (self.keymap.keys_for(Action::Tsumo), "ツモ和了"),
            (self.keymap.keys_for(Action::Ron), "ロン"),
            (self.keymap.keys_for(Action::Pon), "ポン"),
            (self.keymap.keys_for(Action::Chi), "チー"),
            (self.keymap.keys_for(Action::Kan), "カン"),
            (self.keymap.keys_for(Action::Pass), "スルー"),
            (self.keymap.keys_for(Action::Kyuushu), "九種九牌"),
            (self.keymap.keys_for(Action::Nuki), "北抜き (三麻)"),
            ("1-9".into(), "メニュー / ロビーの選択"),
            (self.keymap.keys_for(Action::Cancel), "キャンセル / 戻る"),
            (self.keymap.keys_for(Action::ToggleAutoPass), "自動スルー 切替"),
            (self.keymap.keys_for(Action::ToggleAutoDiscard), "リーチ後の自動ツモ切り 切替"),
            (self.keymap.keys_for(Action::ToggleAutoWin), "自動和了 切替"),
            (self.keymap.keys_for(Action::Accept), "終局後: 牌譜URLをコピー"),
            (self.keymap.keys_for(Action::Reconnect), "再接続 (対局中なら復帰)"),
            (self.keymap.keys_for(Action::ToggleLog), "通信ログ表示"),
            (self.keymap.keys_for(Action::Help), "このヘルプ"),
            (self.keymap.keys_for(Action::Quit), "終了 (ロビー時)"),
        ];
        // shrink to fit the window, then size the box to whatever the rows actually need
        let mut fs = 17.0 * draw::text_scale();
        let need = fs * 3.5 + rows.len() as f32 * fs * 1.35;
        let room = rect.height() - 24.0;
        if need > room {
            fs *= room / need;
        }
        let (kf, wf) = (egui::FontId::monospace(fs), egui::FontId::proportional(fs));
        let width = |s: String, f: &egui::FontId| p.layout_no_wrap(s, f.clone(), draw::TEXT).size().x;
        let keys_w = rows.iter().map(|(k, _)| width(k.clone(), &kf)).fold(0.0f32, f32::max);
        let what_w = rows.iter().map(|(_, w)| width(names::g(w), &wf)).fold(0.0f32, f32::max);
        let size = vec2((keys_w + what_w + fs * 3.0).min(rect.width() - 24.0), fs * 3.0 + rows.len() as f32 * fs * 1.35);
        let r = Rect::from_center_size(rect.center(), size);
        p.rect_filled(r, 10.0, Color32::from_rgba_unmultiplied(10, 25, 18, 240));
        let mut y = r.top() + fs * 1.3;
        draw::gt(p, pos2(r.center().x, y), Align2::CENTER_CENTER, "キー操作", egui::FontId::proportional(fs * 1.25), draw::CURSOR);
        y += fs * 1.9;
        for (keys, what) in rows {
            draw::gt(p, pos2(r.left() + fs, y), Align2::LEFT_CENTER, keys, kf.clone(), draw::TEXT);
            draw::gt(p, pos2(r.left() + fs * 2.0 + keys_w, y), Align2::LEFT_CENTER, what, wf.clone(), draw::TEXT_DIM);
            y += fs * 1.35;
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.feed_scripted_keys(raw_input);
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        self.handle_net(ctx);
        self.handle_keys(ctx);

        if self.opts.autoplay {
            self.autoplay_step();
        }
        self.auto_step();
        self.refresh_analysis();
        if let Some(t) = self.reconnect_at {
            if Instant::now() >= t {
                self.reconnect(ctx, true);
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
        // auto-advance after a round result if the player walks away
        if self.game.phase == Phase::RoundEnd {
            if let Some(t) = self.result_shown_at {
                if t.elapsed() > Duration::from_secs(if self.opts.autoplay { 3 } else { 30 }) {
                    self.send(ClientMsg::NextReady);
                    self.game.phase = Phase::Starting;
                    self.result_shown_at = None;
                }
            }
        }
        // scripted keys arrive through raw_input_hook, so there has to be a frame to hook
        if self.keys_script.as_ref().is_some_and(|s| s.next < s.steps.len()) {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if self.game.pending.is_some() {
            // the clock is ticking on screen, so keep it smooth
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.game.phase == Phase::RoundEnd {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        if self.show_log {
            egui::Panel::right("log").default_size(380.0).show(root, |ui| {
                egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    for line in &self.log {
                        ui.add(egui::Label::new(egui::RichText::new(line).monospace().size(11.0)).wrap());
                    }
                });
            });
        }

        egui::Panel::bottom("hints").show(root, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(names::g(&self.hint_line())).size(15.0 * draw::text_scale()));
            });
            ui.horizontal(|ui| {
                let mut s = self.status.clone();
                if let Some(w) = &self.closed {
                    s = if self.reconnect_at.is_some() {
                        format!("切断: {w}   再接続します…")
                    } else {
                        format!("切断: {w}   [{}] 再接続  [{}] 終了", self.keymap.keys_for(Action::Reconnect), self.keymap.keys_for(Action::Quit))
                    };
                }
                let mut autos = Vec::new();
                if self.auto_pass {
                    autos.push("自動スルー");
                }
                if self.auto_discard {
                    autos.push("自動ツモ切り");
                }
                if self.auto_win {
                    autos.push("自動和了");
                }
                if !autos.is_empty() {
                    s.push_str(&format!("   [{}]", autos.join(" ")));
                }
                ui.label(egui::RichText::new(names::g(&s)).size(13.0 * draw::text_scale()).color(Color32::from_gray(180)));
            });
        });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(draw::FELT))
            .show(root, |ui| {
                let rect = ui.max_rect();
                match self.game.phase {
                    Phase::Lobby | Phase::Queued if self.opts.tilesheet => draw_tilesheet(ui, rect),
                    Phase::Lobby | Phase::Queued => self.draw_lobby(ui, rect),
                    _ => {
                        let lay = draw::Layout::new(rect, self.tile_style);
                        let split_labels = (self.keymap.keys_for(Action::SplitLeft), self.keymap.keys_for(Action::SplitRight));
                        let offers = self.offer_buttons();
                        let view = draw::View {
                            game: &self.game,
                            sel: self.sel,
                            sel_drawn: self.sel_drawn,
                            menu_open: matches!(self.mode, Mode::Menu { .. }),
                            menu_consumed: self.menu_consumed(),
                            split_labels: (&split_labels.0, &split_labels.1),
                            riichi_mode: matches!(self.mode, Mode::RiichiSelect),
                            legal: &self.legal_cache,
                            clock: self.clock(),
                            furiten_warn: &self.analysis.furiten_warn,
                            furiten_now: self.analysis.furiten_now,
                            info: &self.analysis.info,
                            offers: &offers,
                            efficiency: &self.efficiency,
                        };
                        draw::table(ui.painter(), &lay, &view);
                        if let Mode::Menu { title, options, cursor } = &self.mode {
                            let rows: Vec<draw::MeldRow> = options.iter().map(|o| o.row.clone()).collect();
                            draw::menu(ui.painter(), &lay, title, &rows, *cursor, self.game.hand.len());
                        }
                        if matches!(self.game.phase, Phase::RoundEnd | Phase::GameOver) {
                            draw::result_overlay(ui.painter(), &lay, &self.game);
                        }
                        if self.game.phase == Phase::Starting {
                            draw::gt(ui.painter(), lay.center, Align2::CENTER_CENTER, "対局開始…", draw::fp(28.0), draw::TEXT);
                        }
                    }
                }
                if self.show_help {
                    self.draw_help(ui, rect);
                }
            });
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "ON" } else { "OFF" }
}

fn yaku_summary(s: &score::Score) -> String {
    if s.is_yakuman() {
        return s.yakuman.join(" ");
    }
    s.yaku.iter().map(|(n, h)| if *h > 1 { format!("{n}{h}") } else { n.clone() }).collect::<Vec<_>>().join(" ")
}

fn points_summary(s: &score::Score) -> String {
    if s.limit.is_empty() { format!("{}翻{}符 {}", s.han, s.fu, s.ron) } else { format!("{} {}", s.limit, s.ron) }
}

fn tsumo_summary(s: &score::Score) -> String {
    if s.tsumo.0 == s.tsumo.1 { format!("{}∀", s.tsumo.0) } else { format!("{}/{}", s.tsumo.0, s.tsumo.1) }
}

/// Full breakdown lines for the info panel: hand form, each yaku, each fu source, the arithmetic.
fn score_lines(s: &score::Score, tsumo: bool) -> Vec<(String, Color32)> {
    let mut v = Vec::new();
    v.push((s.form.clone(), draw::TEXT_DIM));
    for name in &s.yakuman {
        v.push((format!("{name:<14} 役満"), draw::CURSOR));
    }
    for (name, han) in &s.yaku {
        v.push((format!("{name:<14} {han}翻"), draw::TEXT));
    }
    if !s.is_yakuman() {
        v.push((format!("{:<14} {}翻", "合計", s.han), draw::CURSOR));
        for (what, fu) in &s.fu_lines {
            v.push((format!("  {what:<12} {fu}符"), draw::TEXT_DIM));
        }
        if s.wait != score::Wait::Special {
            v.push((format!("  {:<12} {}", "待ちの形", s.wait.label()), draw::TEXT_DIM));
        }
        let raw: u32 = s.fu_lines.iter().map(|(_, f)| *f as u32).sum();
        if raw != s.fu as u32 {
            v.push((format!("  {:<12} {raw} → {}符", "切り上げ", s.fu), draw::TEXT_DIM));
        }
        if s.limit.is_empty() {
            v.push((format!("基本点 {}符 × 2^({}翻+2) = {}", s.fu, s.han, s.base_points), draw::TEXT));
        } else {
            v.push((format!("{}  基本点 {}", s.limit, s.base_points), draw::TEXT));
        }
    } else {
        v.push((format!("基本点 {}", s.base_points), draw::TEXT));
    }
    if tsumo {
        if s.tsumo.0 == s.tsumo.1 {
            v.push((format!("ツモ {} オール  計 {}", s.tsumo.0, s.total), draw::CURSOR));
        } else {
            v.push((format!("ツモ 親{} 子{}  計 {}", s.tsumo.0, s.tsumo.1, s.total), draw::CURSOR));
        }
    } else {
        v.push((format!("ロン {}  計 {}", s.ron, s.total), draw::CURSOR));
    }
    v
}

/// Where `[lo, hi)` splits when narrowing: the left half takes the extra tile on odd counts.
pub fn split_point(lo: usize, hi: usize) -> usize {
    lo + (hi - lo).div_ceil(2)
}

/// Every tile kind (plus red fives) in both styles, at hand size and discard size.
fn draw_tilesheet(ui: &mut egui::Ui, rect: Rect) {
    let p = ui.painter();
    let ids: Vec<Tile> = (0..34u8).map(|k| Tile(k * 4 + 1)).chain([Tile(16), Tile(52), Tile(88)]).collect();
    let mut y = rect.top() + 20.0;
    for style in [TileStyle::Traditional, TileStyle::Modern] {
        for h in [96.0f32, 60.0] {
            let w = h * 0.72;
            let mut x = rect.left() + 20.0;
            for (i, t) in ids.iter().enumerate() {
                if i > 0 && i % 9 == 0 && i < 27 {
                    x += w * 0.4;
                }
                draw::tile(p, Rect::from_min_size(pos2(x, y), vec2(w, h)), Some(*t), style, draw::TileOpts::default());
                x += w + 3.0;
            }
            y += h + 14.0;
        }
        y += 20.0;
    }
}

fn open_link(opts: &Options, local: bool, ctx: egui::Context) -> Link {
    if local {
        let game = crate::local::Options {
            name: opts.name.clone(),
            seed: opts.seed,
            delay: Duration::from_millis(opts.bot_delay_ms),
        };
        return net::local(game, ctx);
    }
    match &opts.replay {
        Some(path) => net::replay(path.clone(), Duration::from_millis(opts.replay_delay_ms), ctx),
        None => net::connect(opts.url.clone(), ctx),
    }
}

/// Add a system CJK font as fallback so tile faces and Japanese names render.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Some((path, index)) = find_cjk_font() {
        if let Ok(bytes) = std::fs::read(&path) {
            let mut data = egui::FontData::from_owned(bytes);
            data.index = index;
            // Variable CJK fonts can default to Thin after the named instance is stripped.
            // Request Regular explicitly; static fonts ignore variation coordinates.
            data.tweak.coords.push("wght", 400.0);
            fonts.font_data.insert("cjk".into(), std::sync::Arc::new(data));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push("cjk".into());
            }
        } else {
            eprintln!("could not read CJK font at {path}");
        }
    } else {
        eprintln!("no CJK font found; tile labels will show as boxes. Install Noto Sans CJK.");
    }
    ctx.set_fonts(fonts);
}

fn find_cjk_font() -> Option<(String, u32)> {
    if let Ok(p) = std::env::var("TENHOU_FONT") {
        return Some((p, 0));
    }
    let candidates = ["Noto Sans CJK JP", "Noto Sans JP", "Source Han Sans JP", "IPAGothic", "VL Gothic", ":lang=ja"];
    for pat in candidates {
        if let Ok(out) = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", pat]).output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                let mut lines = s.lines();
                if let (Some(file), idx) = (lines.next(), lines.next()) {
                    let file = file.trim();
                    if !file.is_empty() && std::path::Path::new(file).exists() {
                        let lower = file.to_lowercase();
                        if lower.contains("cjk") || lower.contains("jp") || lower.contains("han") || lower.contains("ipa") || lower.contains("gothic") || pat == ":lang=ja" {
                            // fontconfig encodes variable-font named instances in the high bits; the face index is the low 16
                            let index = idx.and_then(|i| i.trim().parse::<u32>().ok()).unwrap_or(0) & 0xFFFF;
                            return Some((file.to_string(), index));
                        }
                    }
                }
            }
        }
    }
    None
}
