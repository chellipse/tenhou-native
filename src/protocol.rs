//! JSON messages of the tenhou.net/3/ WebSocket protocol. See docs/tenhou-protocol.md.

use crate::tile::{Tile, parse_list};
use serde_json::{Map, Value, json};

pub mod offer {
    pub const PON: u8 = 1;
    pub const KAN: u8 = 2;
    pub const CHI: u8 = 4;
    pub const RON: u8 = 8;
    pub const TSUMO: u8 = 16;
    pub const RIICHI: u8 = 32;
    pub const KYUUSHU: u8 = 64;
    pub const NUKI: u8 = 128;
}

/// Meld / action type numbers used in outgoing `N` messages.
pub mod ntype {
    pub const PON: u8 = 1;
    pub const DAIMINKAN: u8 = 2;
    pub const CHI: u8 = 3;
    pub const ANKAN: u8 = 4;
    pub const KAKAN: u8 = 5;
    pub const RON: u8 = 6;
    pub const TSUMO: u8 = 7;
    pub const KYUUSHU: u8 = 9;
    pub const NUKI: u8 = 10;
}

#[allow(dead_code)]
pub mod gametype {
    pub const ONLINE: u32 = 1; // versus humans (0 = test play vs COM)
    pub const NO_AKA: u32 = 2;
    pub const NO_KUITAN: u32 = 4;
    pub const HANCHAN: u32 = 8;
    pub const SANMA: u32 = 16;
    pub const TOKUJOU: u32 = 32;
    pub const FAST: u32 = 64;
    pub const JOUKYUU: u32 = 128;
}

#[derive(Clone, Debug, Default)]
pub struct InitData {
    /// round index (0 = 東1), honba, riichi sticks, dice, dice, dora indicator
    pub round: u8,
    pub honba: u8,
    pub riichi_sticks: u8,
    pub dora_indicator: Option<Tile>,
    pub scores: [i32; 4],
    pub oya: u8,
    pub hand: Vec<Tile>,
    /// Only for REINIT: hands (hai0..3, ours in hai0), melds and discards for every seat.
    pub hands: [Vec<Tile>; 4],
    pub melds: [Vec<u32>; 4],
    pub kawa: [Vec<Tile>; 4],
    pub reinit: bool,
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)] // parsed in full; not every field is displayed yet
pub struct AgariData {
    pub who: u8,
    pub from_who: u8,
    pub pao_who: Option<u8>,
    pub hand: Vec<Tile>,
    pub melds: Vec<u32>,
    pub machi: Option<Tile>,
    /// fu, points, limit-level
    pub ten: (u32, u32, u32),
    /// pairs of (yaku id, han)
    pub yaku: Vec<(u32, u32)>,
    pub yakuman: Vec<u32>,
    pub dora: Vec<Tile>,
    pub ura: Vec<Tile>,
    pub honba: u8,
    pub riichi_sticks: u8,
    /// score, delta per seat (in hundreds)
    pub sc: [(i32, i32); 4],
    pub owari: Option<Vec<(i32, f32)>>,
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct RyuukyokuData {
    pub kind: Option<String>,
    pub hands: [Option<Vec<Tile>>; 4],
    pub honba: u8,
    pub riichi_sticks: u8,
    pub sc: [(i32, i32); 4],
    pub owari: Option<Vec<(i32, f32)>>,
}

#[derive(Clone, Debug)]
#[allow(dead_code)] // every message is parsed in full; the UI reads what it needs
pub enum ServerMsg {
    Helo { uname: String, expire: Option<String> },
    Ln,
    Rejoin { t: String },
    Go { game_type: u32, lobby: u32, gpid: Option<String> },
    Un { names: Vec<Option<String>>, dan: Vec<i32>, rate: Vec<f32> },
    Taikyoku { oya: u8, log: Option<String> },
    Init(InitData),
    /// Draw by `who` (0 = us). Tile is None for opponents.
    Draw { who: u8, tile: Option<Tile>, offers: u8 },
    Discard { who: u8, tile: Tile, tsumogiri: bool, offers: u8 },
    Naki { who: u8, m: u32, offers: u8 },
    Reach { who: u8, step: u8, scores: Option<[i32; 4]> },
    Dora { tile: Tile },
    Agari(AgariData),
    Ryuukyoku(RyuukyokuData),
    Bye { who: u8 },
    Furiten { show: bool },
    Chat { uname: Option<String>, text: String },
    Err { code: u32 },
    Rehelo,
    Other { tag: String },
}

fn str_of(o: &Map<String, Value>, key: &str) -> Option<String> {
    match o.get(key)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn num_of(o: &Map<String, Value>, key: &str) -> Option<i64> {
    match o.get(key)? {
        Value::String(s) => s.trim().parse().ok(),
        Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

fn u8_of(o: &Map<String, Value>, key: &str) -> u8 {
    num_of(o, key).unwrap_or(0) as u8
}

fn nums_of(o: &Map<String, Value>, key: &str) -> Vec<i64> {
    str_of(o, key)
        .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_default()
}

fn tiles_of(o: &Map<String, Value>, key: &str) -> Vec<Tile> {
    str_of(o, key).map(|s| parse_list(&s)).unwrap_or_default()
}

fn scores4(v: &[i64]) -> [i32; 4] {
    let mut s = [0; 4];
    for (i, x) in v.iter().take(4).enumerate() {
        s[i] = *x as i32;
    }
    s
}

fn sc_pairs(v: &[i64]) -> [(i32, i32); 4] {
    let mut s = [(0, 0); 4];
    for i in 0..4 {
        s[i] = (
            v.get(i * 2).copied().unwrap_or(0) as i32,
            v.get(i * 2 + 1).copied().unwrap_or(0) as i32,
        );
    }
    s
}

fn owari_of(o: &Map<String, Value>) -> Option<Vec<(i32, f32)>> {
    let s = str_of(o, "owari")?;
    let parts: Vec<&str> = s.split(',').collect();
    Some(
        parts
            .chunks(2)
            .filter_map(|c| {
                let score = c.first()?.trim().parse::<i32>().ok()?;
                let uma = c.get(1).and_then(|u| u.trim().parse::<f32>().ok()).unwrap_or(0.0);
                Some((score, uma))
            })
            .collect(),
    )
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("zz"), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse one frame from the server.
pub fn parse(raw: &str) -> Option<ServerMsg> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let o = v.as_object()?;
    let full_tag = str_of(o, "tag")?;
    // T123 style tags carry the tile in the tag itself
    let (tag, tag_num): (String, Option<u32>) = match full_tag.as_bytes() {
        [c, rest @ ..] if !rest.is_empty() && rest[0].is_ascii_digit() => (
            (*c as char).to_string(),
            std::str::from_utf8(rest).ok().and_then(|s| s.parse().ok()),
        ),
        _ => (full_tag.clone(), None),
    };
    let offers = u8_of(o, "t");
    let msg = match tag.as_str() {
        "HELO" => ServerMsg::Helo {
            uname: str_of(o, "uname").map(|s| percent_decode(&s)).unwrap_or_default(),
            expire: str_of(o, "expire"),
        },
        "LN" => ServerMsg::Ln,
        "REJOIN" => ServerMsg::Rejoin { t: str_of(o, "t").unwrap_or_default() },
        "GO" => ServerMsg::Go {
            game_type: num_of(o, "type").unwrap_or(0) as u32,
            lobby: num_of(o, "lobby").unwrap_or(0) as u32,
            gpid: str_of(o, "gpid"),
        },
        "UN" => ServerMsg::Un {
            names: (0..4).map(|i| str_of(o, &format!("n{i}")).map(|s| percent_decode(&s))).collect(),
            dan: nums_of(o, "dan").iter().map(|x| *x as i32).collect(),
            rate: str_of(o, "rate")
                .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
                .unwrap_or_default(),
        },
        "TAIKYOKU" | "SAIKAI" | "KANSEN" => ServerMsg::Taikyoku { oya: u8_of(o, "oya"), log: str_of(o, "log") },
        "INIT" | "REINIT" => {
            let seed = nums_of(o, "seed");
            let mut d = InitData {
                round: seed.first().copied().unwrap_or(0) as u8,
                honba: seed.get(1).copied().unwrap_or(0) as u8,
                riichi_sticks: seed.get(2).copied().unwrap_or(0) as u8,
                dora_indicator: seed.get(5).and_then(|x| Tile::new(*x as u32)),
                scores: scores4(&nums_of(o, "ten")),
                oya: u8_of(o, "oya"),
                hand: tiles_of(o, "hai"),
                reinit: tag == "REINIT",
                ..Default::default()
            };
            for i in 0..4 {
                d.hands[i] = tiles_of(o, &format!("hai{i}"));
                d.melds[i] = nums_of(o, &format!("m{i}")).iter().map(|x| *x as u32).collect();
                d.kawa[i] = tiles_of(o, &format!("kawa{i}"));
            }
            if d.hand.is_empty() && !d.hands[0].is_empty() {
                d.hand = d.hands[0].clone();
            }
            ServerMsg::Init(d)
        }
        "T" | "U" | "V" | "W" | "t" | "u" | "v" | "w" => {
            let c = tag.as_bytes()[0].to_ascii_uppercase();
            ServerMsg::Draw { who: c - b'T', tile: tag_num.and_then(Tile::new), offers }
        }
        "D" | "E" | "F" | "G" | "d" | "e" | "f" | "g" => {
            let b = tag.as_bytes()[0];
            let tsumogiri = b.is_ascii_lowercase();
            let tile = tag_num
                .and_then(Tile::new)
                .or_else(|| num_of(o, "p").and_then(|p| Tile::new(p as u32)))?;
            ServerMsg::Discard { who: b.to_ascii_uppercase() - b'D', tile, tsumogiri, offers }
        }
        "N" => ServerMsg::Naki { who: u8_of(o, "who"), m: num_of(o, "m").unwrap_or(0) as u32, offers },
        "REACH" => ServerMsg::Reach {
            who: u8_of(o, "who"),
            step: u8_of(o, "step"),
            scores: str_of(o, "ten").map(|_| scores4(&nums_of(o, "ten"))),
        },
        "DORA" => ServerMsg::Dora { tile: Tile::new(num_of(o, "hai").unwrap_or(999) as u32)? },
        "AGARI" => {
            let ten = nums_of(o, "ten");
            let yaku = nums_of(o, "yaku");
            let ba = nums_of(o, "ba");
            ServerMsg::Agari(AgariData {
                who: u8_of(o, "who"),
                from_who: u8_of(o, "fromWho"),
                pao_who: num_of(o, "paoWho").map(|x| x as u8),
                hand: tiles_of(o, "hai"),
                melds: nums_of(o, "m").iter().map(|x| *x as u32).collect(),
                machi: num_of(o, "machi").and_then(|x| Tile::new(x as u32)),
                ten: (
                    ten.first().copied().unwrap_or(0) as u32,
                    ten.get(1).copied().unwrap_or(0) as u32,
                    ten.get(2).copied().unwrap_or(0) as u32,
                ),
                yaku: yaku.chunks(2).map(|c| (c[0] as u32, c.get(1).copied().unwrap_or(0) as u32)).collect(),
                yakuman: nums_of(o, "yakuman").iter().map(|x| *x as u32).collect(),
                dora: tiles_of(o, "doraHai"),
                ura: tiles_of(o, "doraHaiUra"),
                honba: ba.first().copied().unwrap_or(0) as u8,
                riichi_sticks: ba.get(1).copied().unwrap_or(0) as u8,
                sc: sc_pairs(&nums_of(o, "sc")),
                owari: owari_of(o),
            })
        }
        "RYUUKYOKU" => {
            let ba = nums_of(o, "ba");
            let mut d = RyuukyokuData {
                kind: str_of(o, "type"),
                honba: ba.first().copied().unwrap_or(0) as u8,
                riichi_sticks: ba.get(1).copied().unwrap_or(0) as u8,
                sc: sc_pairs(&nums_of(o, "sc")),
                owari: owari_of(o),
                ..Default::default()
            };
            for i in 0..4 {
                if o.contains_key(&format!("hai{i}")) {
                    d.hands[i] = Some(tiles_of(o, &format!("hai{i}")));
                }
            }
            ServerMsg::Ryuukyoku(d)
        }
        "BYE" => ServerMsg::Bye { who: u8_of(o, "who") },
        "FURITEN" => ServerMsg::Furiten { show: num_of(o, "show").unwrap_or(0) != 0 },
        "CHAT" => ServerMsg::Chat {
            uname: str_of(o, "uname").map(|s| percent_decode(&s)),
            text: str_of(o, "text").map(|s| percent_decode(&s)).unwrap_or_default(),
        },
        "ERR" => ServerMsg::Err { code: num_of(o, "code").unwrap_or(0) as u32 },
        "REHELO" => ServerMsg::Rehelo,
        _ => ServerMsg::Other { tag: full_tag },
    };
    Some(msg)
}

#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
pub enum ClientMsg {
    /// `gpid` = last game id to rejoin a running game after a disconnect.
    Helo { name: String, sx: char, gpid: Option<String> },
    /// `t` = "lobby,type" or None to cancel a queued join.
    Join { t: Option<String> },
    Gok,
    NextReady,
    Discard(Tile),
    Reach,
    /// Pass on a call offer.
    Pass,
    Pon { hai0: Tile, hai1: Tile },
    Chi { hai0: Tile, hai1: Tile },
    Daiminkan,
    Ankan { hai: Tile },
    Kakan { hai: Tile },
    Ron,
    Tsumo,
    Kyuushu,
    Nuki { hai: Tile },
    Chat(String),
    KeepAlive,
    Bye,
}

impl ClientMsg {
    /// Wire representation: JSON for tagged messages, raw XML strings for the legacy ones.
    pub fn to_frame(&self) -> String {
        let v = match self {
            ClientMsg::Helo { name, sx, gpid: None } => json!({"tag":"HELO","name":name,"sx":sx.to_string()}),
            ClientMsg::Helo { name, sx, gpid: Some(g) } => json!({"tag":"HELO","name":name,"sx":sx.to_string(),"gpid":g}),
            ClientMsg::Join { t: Some(t) } => json!({"tag":"JOIN","t":t}),
            ClientMsg::Join { t: None } => json!({"tag":"JOIN"}),
            ClientMsg::Gok => json!({"tag":"GOK"}),
            ClientMsg::NextReady => json!({"tag":"NEXTREADY"}),
            ClientMsg::Discard(t) => json!({"tag":"D","p":t.id()}),
            ClientMsg::Reach => json!({"tag":"REACH"}),
            ClientMsg::Pass => json!({"tag":"N"}),
            ClientMsg::Pon { hai0, hai1 } => json!({"tag":"N","type":ntype::PON,"hai0":hai0.id(),"hai1":hai1.id()}),
            ClientMsg::Chi { hai0, hai1 } => json!({"tag":"N","type":ntype::CHI,"hai0":hai0.id(),"hai1":hai1.id()}),
            ClientMsg::Daiminkan => json!({"tag":"N","type":ntype::DAIMINKAN}),
            ClientMsg::Ankan { hai } => json!({"tag":"N","type":ntype::ANKAN,"hai":hai.id()}),
            ClientMsg::Kakan { hai } => json!({"tag":"N","type":ntype::KAKAN,"hai":hai.id()}),
            ClientMsg::Ron => json!({"tag":"N","type":ntype::RON}),
            ClientMsg::Tsumo => json!({"tag":"N","type":ntype::TSUMO}),
            ClientMsg::Kyuushu => json!({"tag":"N","type":ntype::KYUUSHU}),
            ClientMsg::Nuki { hai } => json!({"tag":"N","type":ntype::NUKI,"hai":hai.id()}),
            ClientMsg::Chat(text) => json!({"tag":"CHAT","text":percent_encode(text)}),
            ClientMsg::KeepAlive => return "<Z/>".to_string(),
            ClientMsg::Bye => return "<BYE/>".to_string(),
        };
        v.to_string()
    }

    /// True if the server is waiting on this message to advance the game.
    pub fn is_action(&self) -> bool {
        !matches!(self, ClientMsg::KeepAlive | ClientMsg::Chat(_) | ClientMsg::Helo { .. } | ClientMsg::Join { .. } | ClientMsg::Gok)
    }
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_draw_and_discard_tags() {
        match parse(r#"{"tag":"T54"}"#).unwrap() {
            ServerMsg::Draw { who: 0, tile: Some(Tile(54)), offers: 0 } => {}
            m => panic!("{m:?}"),
        }
        match parse(r#"{"tag":"U"}"#).unwrap() {
            ServerMsg::Draw { who: 1, tile: None, .. } => {}
            m => panic!("{m:?}"),
        }
        match parse(r#"{"tag":"g85","t":"4"}"#).unwrap() {
            ServerMsg::Discard { who: 3, tile: Tile(85), tsumogiri: true, offers: 4 } => {}
            m => panic!("{m:?}"),
        }
    }

    #[test]
    fn parses_init() {
        let raw = r#"{"tag":"INIT","seed":"1,1,0,0,2,122","ten":"250,250,250,250","oya":"1","hai":"65,80,13"}"#;
        match parse(raw).unwrap() {
            ServerMsg::Init(d) => {
                assert_eq!(d.round, 1);
                assert_eq!(d.honba, 1);
                assert_eq!(d.dora_indicator, Some(Tile(122)));
                assert_eq!(d.oya, 1);
                assert_eq!(d.hand.len(), 3);
            }
            m => panic!("{m:?}"),
        }
    }

    #[test]
    fn parses_owari() {
        let raw = r#"{"tag":"RYUUKYOKU","ba":"7,0","sc":"250,0,250,0,250,0,250,0","owari":"250,35.0,250,5.0,250,-15.0,250,-25.0"}"#;
        match parse(raw).unwrap() {
            ServerMsg::Ryuukyoku(d) => {
                let o = d.owari.unwrap();
                assert_eq!(o.len(), 4);
                assert_eq!(o[3], (250, -25.0));
            }
            m => panic!("{m:?}"),
        }
    }

    #[test]
    fn frames() {
        assert_eq!(ClientMsg::Discard(Tile(54)).to_frame(), r#"{"p":54,"tag":"D"}"#);
        assert_eq!(ClientMsg::KeepAlive.to_frame(), "<Z/>");
        assert_eq!(percent_decode("%4E%6F%4E%61%6D%65"), "NoName");
    }
}
