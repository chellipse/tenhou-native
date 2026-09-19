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

Two ways to pick a discard. Move a cursor with `h`/`l`, or narrow the whole hand by halves:
`j` keeps the left half of the current selection, `k` the right half, until one tile is left.
`Enter` discards a single selected tile. Pressing `Enter` twice while the selection still
holds several tiles discards the tile you just drew.

| Key | Action |
|---|---|
| `h` `l` `←` `→` | move the hand cursor |
| `j` `k` | narrow the selection to its left / right half (the split point is marked) |
| `u` | undo the last narrowing |
| `0` `Home` / `$` `End` | first / last tile |
| `Tab` | select the drawn tile |
| `Enter` `Space` | discard the selected tile (twice on a wide selection: tsumogiri) |
| `d` | discard the selected tile |
| `x` | tsumogiri (discard the drawn tile) |
| `Esc` | reset the selection to the whole hand |
| `r` | riichi: highlights tiles that keep tenpai, then discard one; `r`/`Esc` cancels |
| `t` | tsumo |
| `Enter` | on a call offer: accept it (a menu lists the choices when there is more than one) |
| `o` | ron |
| `p` `c` `K` | pon / chi / kan directly |
| `h` `l` `j` `k` + `Enter`, or `1`-`9` | pick an entry in a menu |
| `v` `F2` | switch tile artwork between traditional faces and numerals (`--tiles` sets the default) |
| `n` `Esc` | pass on a call |
| `9` | kyuushu kyuuhai |
| `U` | nuki (3-player north) |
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
