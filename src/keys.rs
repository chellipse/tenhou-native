//! Keyboard bindings. Everything in the app is driven from here so remapping is one place.

use egui::{Event, Key, Modifiers};
use std::collections::HashMap;

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    Left,
    Right,
    /// Menus only: the previous / next entry.
    Up,
    Down,
    First,
    Last,
    SelectDrawn,
    Discard,
    Tsumogiri,
    Riichi,
    Tsumo,
    Ron,
    Pon,
    Chi,
    Kan,
    Pass,
    Kyuushu,
    Nuki,
    Confirm,
    Cancel,
    /// Numeric choice 1..=9 (menus, lobby presets).
    Choice(u8),
    /// Narrow the hand selection to its left / right half.
    SplitLeft,
    SplitRight,
    /// Undo the last narrowing of the selection.
    UndoSplit,
    ToggleTileStyle,
    /// Text size, and the English glosses beside the Japanese.
    TextBigger,
    TextSmaller,
    ToggleGloss,
    /// Play the built-in opponents instead of the server (lobby only).
    ToggleLocal,
    /// Auto toggles: pass on calls, tsumogiri after riichi, win automatically.
    ToggleAutoPass,
    ToggleAutoDiscard,
    ToggleAutoWin,
    /// Take what is on offer: the call, win or declaration when there is only one, a menu of
    /// them when there are several. After the game, copy the log URL instead.
    Accept,
    /// Reconnect to the server (rejoins a running game).
    Reconnect,
    ToggleLog,
    Help,
    Quit,
}

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Chord {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
}

impl Chord {
    pub const fn plain(key: Key) -> Chord {
        Chord { key, ctrl: false, shift: false }
    }
    pub const fn ctrl(key: Key) -> Chord {
        Chord { key, ctrl: true, shift: false }
    }
    pub const fn shift(key: Key) -> Chord {
        Chord { key, ctrl: false, shift: true }
    }
}

pub struct Keymap {
    map: HashMap<Chord, Action>,
}

impl Default for Keymap {
    fn default() -> Self {
        use Action::*;
        let binds: &[(Chord, Action)] = &[
            (Chord::plain(Key::H), Left),
            (Chord::plain(Key::ArrowLeft), Left),
            (Chord::plain(Key::L), Right),
            (Chord::plain(Key::ArrowRight), Right),
            (Chord::plain(Key::ArrowUp), Up),
            (Chord::plain(Key::ArrowDown), Down),
            (Chord::plain(Key::Home), First),
            (Chord::plain(Key::Num0), First),
            (Chord::plain(Key::End), Last),
            (Chord::shift(Key::Num4), Last), // $
            (Chord::plain(Key::Tab), SelectDrawn),
            (Chord::plain(Key::Enter), Confirm),
            (Chord::plain(Key::Space), Confirm),
            (Chord::plain(Key::D), Discard),
            (Chord::plain(Key::X), Tsumogiri),
            (Chord::plain(Key::R), Riichi),
            (Chord::plain(Key::T), Tsumo),
            (Chord::plain(Key::O), Ron),
            (Chord::plain(Key::P), Pon),
            (Chord::plain(Key::C), Chi),
            (Chord::shift(Key::K), Kan),
            (Chord::plain(Key::J), SplitLeft),
            (Chord::plain(Key::K), SplitRight),
            (Chord::plain(Key::U), UndoSplit),
            (Chord::plain(Key::V), ToggleTileStyle),
            (Chord::plain(Key::F2), ToggleTileStyle),
            (Chord::plain(Key::Plus), TextBigger),
            (Chord::shift(Key::Equals), TextBigger), // +
            (Chord::plain(Key::Equals), TextBigger),
            (Chord::plain(Key::Minus), TextSmaller),
            (Chord::plain(Key::E), ToggleGloss),
            (Chord::plain(Key::F3), ToggleGloss),
            (Chord::plain(Key::F4), ToggleLocal),
            (Chord::plain(Key::F5), ToggleAutoPass),
            (Chord::plain(Key::F6), ToggleAutoDiscard),
            (Chord::plain(Key::F7), ToggleAutoWin),
            (Chord::plain(Key::Y), Accept),
            (Chord::ctrl(Key::R), Reconnect),
            (Chord::plain(Key::N), Pass),
            (Chord::plain(Key::Num9), Kyuushu),
            (Chord::shift(Key::U), Nuki),
            (Chord::plain(Key::Escape), Cancel),
            (Chord::plain(Key::Num1), Choice(1)),
            (Chord::plain(Key::Num2), Choice(2)),
            (Chord::plain(Key::Num3), Choice(3)),
            (Chord::plain(Key::Num4), Choice(4)),
            (Chord::plain(Key::Num5), Choice(5)),
            (Chord::plain(Key::Num6), Choice(6)),
            (Chord::plain(Key::Num7), Choice(7)),
            (Chord::plain(Key::Num8), Choice(8)),
            (Chord::plain(Key::Backtick), ToggleLog),
            (Chord::plain(Key::F12), ToggleLog),
            (Chord::plain(Key::F1), Help),
            (Chord::shift(Key::Slash), Help), // ?
            (Chord::plain(Key::Questionmark), Help),
            (Chord::shift(Key::Questionmark), Help),
            (Chord::plain(Key::Q), Quit),
            (Chord::ctrl(Key::Q), Quit),
            (Chord::ctrl(Key::C), Quit),
        ];
        Keymap { map: binds.iter().copied().collect() }
    }
}

impl Keymap {
    pub fn action(&self, key: Key, modifiers: Modifiers) -> Option<Action> {
        let chord = Chord { key, ctrl: modifiers.ctrl || modifiers.command, shift: modifiers.shift };
        self.map.get(&chord).copied()
    }

    /// Collect the actions triggered by this frame's input events, in order.
    pub fn actions_from_events(&self, events: &[Event]) -> Vec<Action> {
        let mut out = Vec::new();
        for ev in events {
            if let Event::Key { key, pressed: true, modifiers, .. } = ev {
                if let Some(a) = self.action(*key, *modifiers) {
                    out.push(a);
                }
            }
        }
        out
    }

    /// Human readable key list for an action (for the on-screen hints).
    pub fn keys_for(&self, action: Action) -> String {
        let mut names: Vec<String> = self
            .map
            .iter()
            .filter(|(_, a)| **a == action)
            .map(|(c, _)| {
                let k = match c.key {
                    Key::ArrowLeft => "←".to_string(),
                    Key::ArrowRight => "→".to_string(),
                    Key::ArrowUp => "↑".to_string(),
                    Key::ArrowDown => "↓".to_string(),
                    Key::Enter => "Enter".to_string(),
                    Key::Space => "Space".to_string(),
                    Key::Escape => "Esc".to_string(),
                    Key::Tab => "Tab".to_string(),
                    Key::Backtick => "`".to_string(),
                    Key::Slash if c.shift => "?".to_string(),
                    Key::Num4 if c.shift => "$".to_string(),
                    k if c.shift && k.symbol_or_name().len() == 1 => k.symbol_or_name().to_uppercase(),
                    k => k.symbol_or_name().to_lowercase(),
                };
                if c.ctrl { format!("C-{k}") } else { k }
            })
            .collect();
        names.sort_by_key(|s| (s.len(), s.clone()));
        names.dedup();
        names.into_iter().take(2).collect::<Vec<_>>().join("/")
    }
}
