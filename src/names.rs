//! Display names for Tenhou's numeric ids (yaku, ryuukyoku types, ranks).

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
