# mahjong

A keyboard-only desktop client for playing riichi mahjong on [tenhou.net](https://tenhou.net/),
talking directly to the server the official web client (tenhou.net/3/) uses. Written in Rust
with egui.

```
nix develop
cargo run --release -- --name ID12345678-abcdefgh    # your Tenhou ID from the browser's localStorage
cargo run --release                                    # anonymous NoName session
cargo run -- --join 7 --autoplay                       # smoke test against the server's COM table
cargo run -- --replay fixtures/testplay-4p-tonpuu.log  # replay a recorded game offline
```

Needs a CJK font. Noto Sans CJK is found through `fc-match`; override with `MAHJONG_FONT=/path/to/font.ttf`.

## Keys

| Key | Action |
|---|---|
| `h` `l` `←` `→` | move the hand cursor |
| `0` `Home` / `$` `End` | first / last tile |
| `Tab` | select the drawn tile |
| `Enter` `Space` `d` | discard the selected tile |
| `x` | tsumogiri (discard the drawn tile) |
| `r` | riichi: highlights tiles that keep tenpai, then discard one; `r`/`Esc` cancels |
| `t` | tsumo |
| `o` | ron |
| `p` `c` `k` | pon / chi / kan (a numbered menu appears when there is a choice) |
| `n` `Esc` | pass on a call |
| `9` | kyuushu kyuuhai |
| `u` | nuki (3-player north) |
| `1`-`9` | pick a menu entry, or a table in the lobby |
| `Enter` | continue after a round result |
| `` ` `` `F12` | toggle the protocol log |
| `?` `F1` | key help |
| `q` `C-q` | quit (in the lobby or after a game) |

All bindings live in `src/keys.rs`.

## Layout

- `src/protocol.rs` message parsing and encoding, see `docs/tenhou-protocol.md`
- `src/net.rs` WebSocket thread with keepalive, plus a log replayer
- `src/game.rs` table state from server messages, call/riichi helpers
- `src/hand.rs` completeness and wait computation
- `src/ui/` egui app and table painting
- `tools/tenhou_probe.py` dependency-free protocol probe that can also record fixtures
