//! Display names for Tenhou's numeric ids (yaku, ryuukyoku types, ranks), and the
//! English glossary laid over them for players who do not read Japanese.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static GLOSS: AtomicBool = AtomicBool::new(true);

pub fn set_gloss(on: bool) {
    GLOSS.store(on, Ordering::Relaxed);
}

pub fn gloss_on() -> bool {
    GLOSS.load(Ordering::Relaxed)
}

/// Rewrite every term the glossary knows as `term (english)`. Longest match wins, so
/// 両立直 does not come out as 両立直 (riichi), and a whole phrase beats its parts.
pub fn g(s: &str) -> String {
    if !gloss_on() {
        return s.to_string();
    }
    let table = table();
    let mut out = String::with_capacity(s.len() + 24);
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        match table.iter().find(|(ja, _)| rest.starts_with(ja)) {
            Some((ja, en)) => {
                out.push_str(ja);
                out.push_str(" (");
                out.push_str(en);
                out.push(')');
                i += ja.len();
            }
            None => {
                let c = rest.chars().next().unwrap_or(' ');
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    out
}

/// The English for exactly this term, when glosses are on. For labels that set their
/// English apart from the Japanese rather than in parentheses after it.
pub fn gloss(s: &str) -> Option<&'static str> {
    if !gloss_on() {
        return None;
    }
    table().iter().find(|(ja, _)| *ja == s).map(|(_, en)| *en)
}

fn table() -> &'static Vec<(&'static str, &'static str)> {
    static TABLE: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut v = GLOSSARY.to_vec();
        v.sort_by_key(|(ja, _)| std::cmp::Reverse(ja.len()));
        v
    })
}

#[rustfmt::skip]
const GLOSSARY: &[(&str, &str)] = &[
    // whole messages first, so they are not glossed piecemeal
    ("その牌ではテンパイしません", "that tile breaks tenpai"),
    ("立直中はツモ切りのみ", "riichi: tsumogiri only"),
    ("立直中: ツモ切りのみ", "riichi: tsumogiri only"),
    ("喰い替えはできません", "kuikae is not allowed"),
    ("喰い替え禁止", "kuikae barred"),
    ("牌譜はまだありません", "no log yet"),
    ("コピーしました", "copied"),
    ("相手の番", "opponents' turn"),
    ("開始待ち", "waiting to start"),
    ("対局開始", "game starting"),
    ("再接続中", "reconnecting"),
    ("再接続します", "reconnecting"),
    ("選択肢なし", "nothing to pick"),
    ("捨て牌を選ぶ", "pick the discard"),
    ("鳴き・和了を受ける", "take the call or win on offer"),
    ("終局後", "after the game"),
    ("一つなら即決、複数なら選ぶ", "at once if only one, else choose"),
    // discard review
    ("牌効率", "efficiency"), ("この局", "this hand"), ("通算", "game"), ("巡目", "turn"),
    ("最善", "best"), ("向聴戻し", "a step back"), ("受け入れ", "ukeire"), ("打牌", "your cut"),
    ("ミス", "misses"), ("打牌だけ", "only your cut takes"), ("最善だけ", "only the best takes"),
    ("共通", "both take"),
    ("もう一度でツモ切り", "again to tsumogiri"),
    ("リプレイモード: どれかを選ぶと記録が再生されます", "replay mode: pick any table"),
    ("この対局はこのPCの中だけで進みます", "played entirely on this machine"),
    ("ローカル対戦: サーバーに接続しません", "offline: no server involved"),
    ("ローカル対戦 切替", "offline play on/off"),
    ("ローカル対戦", "offline"),
    ("対局場所", "playing at"),
    ("天鳳サーバー", "the tenhou server"),
    ("時計なし", "no clock"),
    // rounds
    ("東1局", "east 1"), ("東2局", "east 2"), ("東3局", "east 3"), ("東4局", "east 4"),
    ("南1局", "south 1"), ("南2局", "south 2"), ("南3局", "south 3"), ("南4局", "south 4"),
    ("西1局", "west 1"), ("西2局", "west 2"), ("西3局", "west 3"), ("西4局", "west 4"),
    // calls and turn actions
    ("ツモ切り", "tsumogiri"), ("ツモ和了", "tsumo win"), ("ツモ", "tsumo"),
    ("ロン", "ron"), ("ポン", "pon"), ("チー", "chi"), ("カン", "kan"),
    ("スルー", "pass"), ("鳴く", "call"), ("九種九牌", "nine terminals"), ("北抜き", "north draw"),
    ("リーチ", "riichi"), ("立直", "riichi"), ("両立直", "double riichi"),
    // hand state
    ("テンパイ", "tenpai"), ("ノーテン", "no tenpai"), ("向聴", "shanten"),
    ("振聴", "furiten"), ("喰替", "kuikae"), ("待ちの形", "wait shape"),
    ("和了形", "winning hand"), ("和了", "win"), ("役なし", "no yaku"),
    ("流局", "exhaustive draw"), ("終局", "game over"),
    // table furniture
    ("本場", "honba"), ("供託", "riichi sticks"), ("残", "wall"), ("親", "dealer"),
    ("ドラ表示", "dora indicator"), ("裏ドラ", "ura dora"), ("赤ドラ", "red five"), ("ドラ", "dora"),
    ("手番", "turn"), ("持ち時間", "bank"), ("時間切れ", "out of time"),
    ("切断されます", "about to be dropped"), ("切断", "disconnected"), ("牌譜", "game log"),
    // scoring
    ("基本点", "base points"), ("副底", "base fu"), ("門前ロン", "closed ron"),
    ("切り上げ", "rounded up"), ("合計", "total"), ("食い平和形", "open pinfu shape"),
    ("暗刻", "closed triplet"), ("明刻", "open triplet"),
    ("暗槓", "closed kan"), ("明槓", "open kan"), ("加槓", "added kan"),
    ("雀頭", "pair"), ("待ち", "wait"),
    ("両面", "two-sided"), ("嵌張", "closed wait"), ("辺張", "edge wait"),
    ("単騎", "single wait"), ("双碰", "dual pair wait"),
    ("満貫", "mangan"), ("跳満", "haneman"), ("倍満", "baiman"), ("三倍満", "sanbaiman"),
    ("数え役満", "counted yakuman"), ("役満×複", "multiple yakuman"), ("役満", "yakuman"),
    // yaku
    ("門前清自摸和", "menzen tsumo"), ("一発", "ippatsu"), ("槍槓", "chankan"),
    ("嶺上開花", "rinshan"), ("海底摸月", "haitei"), ("河底撈魚", "houtei"),
    ("平和ツモ", "pinfu tsumo"), ("平和", "pinfu"), ("断幺九", "tanyao"),
    ("一盃口", "iipeikou"), ("二盃口", "ryanpeikou"),
    ("自風", "seat wind"), ("場風", "round wind"), ("役牌", "dragon"),
    ("七対子", "chiitoitsu"), ("混全帯幺九", "chanta"), ("純全帯幺九", "junchan"),
    ("一気通貫", "ittsuu"), ("三色同順", "sanshoku"), ("三色同刻", "sanshoku doukou"),
    ("三暗刻", "sanankou"), ("三槓子", "sankantsu"), ("対々和", "toitoi"),
    ("混老頭", "honroutou"), ("清老頭", "chinroutou"), ("小三元", "shousangen"),
    ("混一色", "honitsu"), ("清一色", "chinitsu"),
    ("国士無双１３面", "kokushi 13-sided"), ("国士無双", "kokushi musou"),
    ("四暗刻単騎", "suuankou tanki"), ("四暗刻", "suuankou"), ("大三元", "daisangen"),
    ("緑一色", "ryuuiisou"), ("字一色", "tsuuiisou"), ("九蓮宝燈", "chuuren"),
    ("小四喜", "shousuushii"), ("大四喜", "daisuushii"), ("四槓子", "suukantsu"),
    ("天和", "tenhou"), ("地和", "chiihou"),
    ("四家立直", "four riichi"), ("三家和了", "three ron"), ("四槓散了", "four kans"),
    ("四風連打", "four winds"), ("流し満貫", "nagashi mangan"),
    // lobby and help
    ("テスト対局", "test play"), ("対COM", "vs bots"), ("四麻", "4-player"), ("三麻", "3-player"),
    ("東風", "east only"), ("東南", "hanchan"), ("一般", "ordinary"), ("速", "fast"),
    ("喰断・赤あり", "kuitan, red fives"),
    ("キー操作", "keys"), ("このヘルプ", "this help"), ("通信ログ表示", "protocol log"),
    ("卓を選ぶ", "pick a table"), ("牌譜URLをコピー", "copy log URL"), ("ロビーへ", "to the lobby"),
    ("次局へ", "next hand"), ("キャンセル", "cancel"), ("直接", "direct"), ("選択中", "selecting"),
    ("移動", "move"), ("絞る", "narrow"), ("戻す", "undo"), ("戻る", "back"),
    ("捨てる", "discard"), ("選ぶ", "choose"), ("続ける", "continue"), ("終了", "quit"),
    ("再接続", "reconnect"), ("復帰", "rejoin"),
    ("自動スルー", "auto pass"), ("自動ツモ切り", "auto tsumogiri"), ("自動和了", "auto win"),
    ("切替", "toggle"), ("牌の絵柄", "tile artwork"), ("牌の表示", "tiles"),
    ("伝統", "traditional"), ("数字", "numerals"),
    ("手牌の選択を移動", "move the hand cursor"),
    ("絞り込みを一つ戻す", "undo one narrowing"),
    ("選択を左半分 / 右半分に絞る", "narrow left / right"),
    ("選択牌を捨てる / 決定", "discard the selection / confirm"),
    ("メニュー / ロビーの選択", "menu and lobby choices"),
    ("先頭 / 末尾へ", "first / last"),
    ("ツモ牌を選択", "select the drawn tile"),
    ("リーチ後の自動ツモ切り", "auto tsumogiri after riichi"),
    ("リーチ後自動ツモ切り", "auto tsumogiri after riichi"),
    ("文字を大きく", "bigger text"), ("文字を小さく", "smaller text"),
    ("英語併記", "english glosses"),
];

pub fn yaku(id: u32) -> &'static str {
    const NAMES: [&str; 55] = [
        "門前清自摸和",
        "立直",
        "一発",
        "槍槓",
        "嶺上開花",
        "海底摸月",
        "河底撈魚",
        "平和",
        "断幺九",
        "一盃口",
        "自風 東",
        "自風 南",
        "自風 西",
        "自風 北",
        "場風 東",
        "場風 南",
        "場風 西",
        "場風 北",
        "役牌 白",
        "役牌 發",
        "役牌 中",
        "両立直",
        "七対子",
        "混全帯幺九",
        "一気通貫",
        "三色同順",
        "三色同刻",
        "三槓子",
        "対々和",
        "三暗刻",
        "小三元",
        "混老頭",
        "二盃口",
        "純全帯幺九",
        "混一色",
        "清一色",
        "人和",
        "天和",
        "地和",
        "大三元",
        "四暗刻",
        "四暗刻単騎",
        "字一色",
        "緑一色",
        "清老頭",
        "九蓮宝燈",
        "純正九蓮宝燈",
        "国士無双",
        "国士無双１３面",
        "大四喜",
        "小四喜",
        "四槓子",
        "ドラ",
        "裏ドラ",
        "赤ドラ",
    ];
    NAMES.get(id as usize).copied().unwrap_or("役?")
}

/// Tenhou's id for a yaku named the way `score.rs` names it. The offline engine needs it
/// to write AGARI messages that look like the server's.
pub fn yaku_id(name: &str) -> Option<u32> {
    (0..55).find(|&i| yaku(i) == name)
}

pub fn ryuukyoku(kind: Option<&str>) -> &'static str {
    match kind {
        None => "流局",
        Some("yao9") => "九種九牌",
        Some("reach4") => "四家立直",
        Some("ron3") => "三家和了",
        Some("kan4") => "四槓散了",
        Some("kaze4") => "四風連打",
        Some("nm") => "流し満貫",
        Some(_) => "流局",
    }
}

pub fn dan(d: i32) -> String {
    const NAMES: [&str; 21] = [
        "新人", "９級", "８級", "７級", "６級", "５級", "４級", "３級", "２級", "１級", "初段", "二段", "三段", "四段",
        "五段", "六段", "七段", "八段", "九段", "十段", "天鳳位",
    ];
    NAMES.get(d.max(0) as usize).map(|s| s.to_string()).unwrap_or_else(|| format!("dan{d}"))
}

pub fn limit(level: u32) -> &'static str {
    match level {
        1 => "満貫",
        2 => "跳満",
        3 => "倍満",
        4 => "三倍満",
        5 => "役満",
        _ => "",
    }
}
