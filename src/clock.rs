//! Thinking-time clock.
//!
//! The server never sends any timing information, so the clock is entirely client-side.
//! This mirrors the arithmetic of the official client (`tenhou.net/3/1911.js`, the `rc`
//! object: `kk` picks the constants, `o` starts a countdown, `qa` stops it):
//!
//! * every decision gets a fresh `base` allowance — 3 s on fast tables, otherwise 5 s;
//! * on top of that you may spend `bank`, which is granted once per hand (5 s / 10 s);
//! * whatever is left of the bank when you act is carried to your next decision, so the
//!   bank only starts draining once the per-turn allowance is gone;
//! * answering within the first second puts one second back (never above the full bank);
//! * the displayed figure is `base + bank + 1` counting down, and the official client
//!   discards for you the moment it goes below zero.
//!
//! We only display it. The server itself is far more lenient — measured against the COM
//! tables it drops an unresponsive client somewhere upwards of 50 s — but it *does* drop
//! you, with no warning and no way back into a test game.

use crate::protocol::gametype;
use std::time::Duration;

/// The countdown starts one second above the real allowance so that the number on screen
/// spends a full second on each value, including zero.
pub const DISPLAY_OFFSET: Duration = Duration::from_secs(1);

/// Chip / 祝儀 table bits, which the official client tests in `t.ed`.
const CHIP: u32 = 512 | 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    /// Allowance refreshed for every decision.
    pub base: Duration,
    /// Bank granted at the start of each hand.
    pub bank_full: Duration,
    /// Bank not yet spent this hand.
    pub bank: Duration,
}

impl Default for Clock {
    fn default() -> Self {
        Clock::new(0, 0)
    }
}

/// Table-speed rule: chip tables in lobby 0 run the short clock for east-only games,
/// everywhere else it is the 速 flag that decides.
pub fn is_fast(lobby: u32, game_type: u32) -> bool {
    if lobby == 0 && game_type & CHIP != 0 {
        game_type & gametype::HANCHAN == 0
    } else {
        game_type & gametype::FAST != 0
    }
}

/// The clock as it stands part-way through a decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    /// Seconds the official client would be showing.
    pub shown: i64,
    /// Per-turn allowance left, as a fraction of `base`.
    pub base_frac: f32,
    /// Bank we would have left if we acted right now.
    pub bank_left: Duration,
    /// Bank at the start of this decision, for drawing the drained part.
    pub bank_was: Duration,
    /// How far past the whole allowance we are; zero until then.
    pub over: Duration,
}

impl Tick {
    /// The per-turn allowance is used up and we are into the bank.
    pub fn in_bank(&self) -> bool {
        self.base_frac <= 0.0
    }

    /// Out of time altogether: the official client would already have discarded.
    pub fn expired(&self) -> bool {
        !self.over.is_zero()
    }
}

impl Clock {
    pub fn new(lobby: u32, game_type: u32) -> Clock {
        let fast = is_fast(lobby, game_type);
        let bank = Duration::from_secs(if fast { 5 } else { 10 });
        Clock { base: Duration::from_secs(if fast { 3 } else { 5 }), bank_full: bank, bank }
    }

    /// A new hand starts with the bank refilled.
    pub fn reset_hand(&mut self) {
        self.bank = self.bank_full;
    }

    /// Everything we are allowed to spend on one decision, display offset included.
    pub fn allowance(&self) -> Duration {
        self.base + self.bank + DISPLAY_OFFSET
    }

    pub fn tick(&self, elapsed: Duration) -> Tick {
        let allowance = self.allowance();
        let left = allowance.checked_sub(elapsed).unwrap_or_default();
        let over = elapsed.checked_sub(allowance).unwrap_or_default();
        let base_left = (self.base + DISPLAY_OFFSET).checked_sub(elapsed).unwrap_or_default();
        Tick {
            shown: left.as_secs() as i64,
            base_frac: (base_left.as_secs_f32() / (self.base + DISPLAY_OFFSET).as_secs_f32()).clamp(0.0, 1.0),
            bank_left: self.drained(left),
            bank_was: self.bank,
            over,
        }
    }

    /// Bank remaining once a decision that had `left` on the clock is over. Anything
    /// beyond the per-turn allowance comes out of the bank, rounded down to whole seconds.
    fn drained(&self, left: Duration) -> Duration {
        if left < self.bank { Duration::from_secs(left.as_secs()) } else { self.bank }
    }

    /// Book the time a decision took.
    pub fn spend(&mut self, elapsed: Duration) {
        let left = self.allowance().checked_sub(elapsed).unwrap_or_default();
        self.bank = self.drained(left);
        // Answering inside the first second hands a second back.
        if elapsed < DISPLAY_OFFSET {
            self.bank = (self.bank + DISPLAY_OFFSET).min(self.bank_full);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn table_speed() {
        assert!(is_fast(0, gametype::FAST));
        assert!(!is_fast(0, gametype::ONLINE));
        assert!(!is_fast(0, gametype::ONLINE | gametype::HANCHAN));
        // chip tables in lobby 0: east-only games get the short clock
        assert!(is_fast(0, CHIP | gametype::ONLINE));
        assert!(!is_fast(0, CHIP | gametype::HANCHAN));
        // custom lobbies always go by the flag
        assert!(is_fast(7447, gametype::FAST | gametype::HANCHAN));
    }

    #[test]
    fn constants_match_the_official_client() {
        let normal = Clock::new(0, gametype::ONLINE | gametype::HANCHAN);
        assert_eq!((normal.base, normal.bank_full), (secs(5), secs(10)));
        let fast = Clock::new(0, gametype::FAST);
        assert_eq!((fast.base, fast.bank_full), (secs(3), secs(5)));
        // 5 + 10 counts down from 16 so that "0" is on screen for a whole second
        assert_eq!(normal.tick(Duration::ZERO).shown, 16);
    }

    #[test]
    fn quick_moves_leave_the_bank_alone() {
        let mut c = Clock::new(0, gametype::FAST);
        c.spend(Duration::from_millis(1500));
        assert_eq!(c.bank, secs(5));
        let t = c.tick(Duration::from_millis(1500));
        assert!(!t.in_bank() && !t.expired());
    }

    #[test]
    fn overtime_comes_out_of_the_bank_and_stays_gone() {
        let mut c = Clock::new(0, gametype::ONLINE);
        // 5 s base + 1 s display offset, so 9 s spent costs 3 s of bank
        c.spend(secs(9));
        assert_eq!(c.bank, secs(7));
        c.spend(secs(9));
        assert_eq!(c.bank, secs(4));
        assert_eq!(c.tick(Duration::ZERO).shown, 10);
    }

    #[test]
    fn a_second_comes_back_for_answering_at_once() {
        let mut c = Clock::new(0, gametype::ONLINE);
        c.spend(secs(9));
        assert_eq!(c.bank, secs(7));
        c.spend(Duration::from_millis(200));
        assert_eq!(c.bank, secs(8));
        // never past the full bank
        for _ in 0..10 {
            c.spend(Duration::from_millis(200));
        }
        assert_eq!(c.bank, c.bank_full);
    }

    #[test]
    fn the_bank_empties_then_the_clock_expires() {
        let mut c = Clock::new(0, gametype::FAST);
        c.spend(secs(30));
        assert_eq!(c.bank, Duration::ZERO);
        let t = c.tick(secs(10));
        assert!(t.in_bank() && t.expired());
        assert_eq!(t.over, secs(6)); // 3 s base + 1 s offset, nothing banked
    }

    #[test]
    fn the_bank_refills_next_hand() {
        let mut c = Clock::new(0, gametype::FAST);
        c.spend(secs(30));
        c.reset_hand();
        assert_eq!(c.bank, secs(5));
    }
}
