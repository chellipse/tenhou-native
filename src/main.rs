mod bot;
mod clock;
mod game;
mod hand;
mod keys;
mod local;
mod meld;
mod names;
mod net;
mod protocol;
mod score;
mod tile;
mod ui;

use clap::Parser;

/// Keyboard-driven desktop client for tenhou.net.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Tenhou ID ("ID12345678-abcdefgh") or "NoName" for an anonymous session.
    #[arg(long, default_value = "NoName")]
    name: String,

    /// Voice/avatar sex flag sent at login: M or F.
    #[arg(long, default_value = "M")]
    sx: String,

    /// WebSocket endpoint.
    #[arg(long, default_value = net::DEFAULT_URL)]
    url: String,

    /// Replay a recorded log (from tools/tenhou_probe.py) instead of connecting.
    #[arg(long)]
    replay: Option<String>,

    /// Delay between replayed messages in milliseconds.
    #[arg(long, default_value_t = 350)]
    replay_delay: u64,

    /// Join a preset immediately after login: the number shown in the lobby, e.g. 7 for
    /// the server's COM test table, or 1 and 2 for the offline tables under --local.
    #[arg(long)]
    join: Option<u8>,

    /// Play offline against the built-in opponents: no server, no connection, no clock.
    /// Can also be switched on from the lobby.
    #[arg(long)]
    local: bool,

    /// Fixed shuffle seed for offline play, so the same game can be dealt again.
    #[arg(long)]
    seed: Option<u64>,

    /// Pause before each move an offline opponent makes, in milliseconds.
    #[arg(long, default_value_t = 450)]
    bot_delay: u64,

    /// Play automatically (tsumogiri, pass on calls, take wins). For testing the client, not for real lobbies.
    #[arg(long)]
    autoplay: bool,

    /// Pause before each automatic move, in milliseconds.
    #[arg(long, default_value_t = 600)]
    autoplay_delay: u64,

    /// Echo every frame sent and received to stderr.
    #[arg(short, long)]
    verbose: bool,

    /// Tile artwork: "traditional" (real-set faces) or "modern" (numerals). Toggle in-game with v / F2.
    #[arg(long, default_value = "traditional")]
    tiles: String,

    /// Show every tile in both styles instead of the lobby (artwork check).
    #[arg(long)]
    tilesheet: bool,

    /// Multiplier on every label's font size. Adjust in-game with + / -.
    #[arg(long, default_value_t = 1.25)]
    text_scale: f32,

    /// Drop the English glosses beside the Japanese terms (toggle in-game with e / F3).
    #[arg(long)]
    no_english: bool,

    /// Timed synthetic key presses for testing, e.g. "1500:c,2200:2".
    #[arg(long)]
    press: Option<String>,
}

fn main() -> eframe::Result {
    let args = Args::parse();
    // Several dependencies enable different rustls crypto backends; pick one explicitly.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let opts = ui::Options {
        name: args.name,
        sx: args.sx.chars().next().unwrap_or('M').to_ascii_uppercase(),
        url: args.url,
        replay: args.replay,
        replay_delay_ms: args.replay_delay,
        local: args.local,
        seed: args.seed,
        bot_delay_ms: args.bot_delay,
        auto_join: args.join,
        autoplay: args.autoplay,
        autoplay_delay_ms: args.autoplay_delay,
        verbose: args.verbose,
        tile_style: if args.tiles.starts_with('m') { ui::face::TileStyle::Modern } else { ui::face::TileStyle::Traditional },
        tilesheet: args.tilesheet,
        text_scale: args.text_scale,
        gloss: !args.no_english,
        press: args.press,
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 820.0]).with_title("天鳳 / tenhou-native"),
        ..Default::default()
    };
    eframe::run_native("tenhou-native", native, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, opts)))))
}
