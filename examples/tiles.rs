//! Print every candidate glyph for each mahjong tile so you can see how your
//! terminal/font renders them.
//!
//!     cargo run --example tiles
//!
//! Sections:
//!   1. The Unicode Mahjong Tiles block (U+1F000..U+1F02B), one per line with
//!      its code point, in Tenhou kind order (1m..9m, 1p..9p, 1s..9s, winds, dragons).
//!   2. Each tile with VS15 (text) and VS16 (emoji) variation selectors, since
//!      🀄 defaults to emoji presentation and the others to text.
//!   3. Alignment tests: rows of tiles between `|` bars so you can tell whether
//!      the glyphs are 1 or 2 cells wide and whether the width is consistent.
//!   4. Plain-text fallbacks (`1m`, `E`, CJK 一萬 / 東) for comparison.

const VS15: char = '\u{FE0E}'; // text presentation
const VS16: char = '\u{FE0F}'; // emoji presentation

struct Tile {
    kind: u8,          // Tenhou kind 0..33 (tile id >> 2)
    short: &'static str,
    cjk: &'static str,
    cp: u32,
}

fn tiles() -> Vec<Tile> {
    let mut v = Vec::new();
    let cjk_num = ["一", "二", "三", "四", "五", "六", "七", "八", "九"];
    let shorts_m = ["1m", "2m", "3m", "4m", "5m", "6m", "7m", "8m", "9m"];
    let shorts_p = ["1p", "2p", "3p", "4p", "5p", "6p", "7p", "8p", "9p"];
    let shorts_s = ["1s", "2s", "3s", "4s", "5s", "6s", "7s", "8s", "9s"];
    let cjk_m: Vec<String> = cjk_num.iter().map(|n| format!("{n}萬")).collect();
    let cjk_p: Vec<String> = cjk_num.iter().map(|n| format!("{n}筒")).collect();
    let cjk_s: Vec<String> = cjk_num.iter().map(|n| format!("{n}索")).collect();
    for i in 0..9 {
        v.push(Tile { kind: i as u8, short: shorts_m[i], cjk: Box::leak(cjk_m[i].clone().into_boxed_str()), cp: 0x1F007 + i as u32 });
    }
    for i in 0..9 {
        v.push(Tile { kind: 9 + i as u8, short: shorts_p[i], cjk: Box::leak(cjk_p[i].clone().into_boxed_str()), cp: 0x1F019 + i as u32 });
    }
    for i in 0..9 {
        v.push(Tile { kind: 18 + i as u8, short: shorts_s[i], cjk: Box::leak(cjk_s[i].clone().into_boxed_str()), cp: 0x1F010 + i as u32 });
    }
    let honors: [(&str, &str, u32); 7] = [
        ("E", "東", 0x1F000),
        ("S", "南", 0x1F001),
        ("W", "西", 0x1F002),
        ("N", "北", 0x1F003),
        ("P", "白", 0x1F006),
        ("F", "發", 0x1F005),
        ("C", "中", 0x1F004),
    ];
    for (i, (short, cjk, cp)) in honors.iter().enumerate() {
        v.push(Tile { kind: 27 + i as u8, short, cjk, cp: *cp });
    }
    v
}

fn ch(cp: u32) -> char {
    char::from_u32(cp).expect("valid code point")
}

fn main() {
    let all = tiles();

    println!("=== 1. Unicode Mahjong Tiles block, Tenhou kind order ===");
    for t in &all {
        println!("kind {:>2}  {:<3} {:<4} U+{:05X}  [{}]", t.kind, t.short, t.cjk, t.cp, ch(t.cp));
    }
    println!();
    println!("Other glyphs in the block:");
    for (name, cp) in [
        ("plum (flower)", 0x1F022u32),
        ("orchid (flower)", 0x1F023),
        ("bamboo (flower)", 0x1F024),
        ("chrysanthemum (flower)", 0x1F025),
        ("spring (season)", 0x1F026),
        ("summer (season)", 0x1F027),
        ("autumn (season)", 0x1F028),
        ("winter (season)", 0x1F029),
        ("joker", 0x1F02A),
        ("back / face-down", 0x1F02B),
    ] {
        println!("{:<24} U+{:05X}  [{}]", name, cp, ch(cp));
    }

    println!();
    println!("=== 2. Variation selectors (plain / VS15 text / VS16 emoji) ===");
    for t in &all {
        let c = ch(t.cp);
        println!("{:<3} [{}] [{}{}] [{}{}]", t.short, c, c, VS15, c, VS16);
    }

    println!();
    println!("=== 3. Alignment tests (each cell should line up with the ruler) ===");
    let ruler: String = (0..40).map(|i| if i % 10 == 0 { '|' } else { '.' }).collect();
    println!("{ruler}");
    let row = |label: &str, f: &dyn Fn(&Tile) -> String| {
        let s: String = all.iter().map(|t| f(t)).collect();
        println!("{s}  <- {label}");
    };
    row("bare glyphs, no separator", &|t| format!("{}", ch(t.cp)));
    row("glyph + space", &|t| format!("{} ", ch(t.cp)));
    row("glyph + VS15", &|t| format!("{}{}", ch(t.cp), VS15));
    row("glyph + VS16", &|t| format!("{}{}", ch(t.cp), VS16));
    println!("{ruler}");
    println!();
    println!("A sample hand three ways:");
    let hand = [0usize, 1, 2, 12, 13, 14, 20, 20, 20, 27, 27, 33, 33];
    let h1: String = hand.iter().map(|&i| ch(all[i].cp).to_string()).collect();
    let h2: String = hand.iter().map(|&i| format!("{} ", ch(all[i].cp))).collect();
    let h3: String = hand.iter().map(|&i| format!("{}{} ", ch(all[i].cp), VS15)).collect();
    println!("  {h1}");
    println!("  {h2}");
    println!("  {h3}");

    println!();
    println!("=== 4. Plain-text fallbacks ===");
    let short: Vec<&str> = all.iter().map(|t| t.short).collect();
    println!("  {}", short.join(" "));
    let cjk: Vec<&str> = all.iter().map(|t| t.cjk).collect();
    println!("  {}", cjk.join(" "));
    println!("  {}", short.join(""));
}
