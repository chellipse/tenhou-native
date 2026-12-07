# tenhou-native

A keyboard-only desktop client for playing riichi mahjong on [tenhou.net](https://tenhou.net/),
talking directly to the server the official web client (tenhou.net/3/) uses. Written in Rust
with egui. An unofficial, third-party client: not made, endorsed or supported by Tenhou or
its operator, C-EGG.

```
nix develop
cargo run --release -- --name ID12345678-abcdefgh    # your Tenhou ID from the browser's localStorage
cargo run --release                                    # anonymous NoName session
cargo run --release -- --local                         # play the built-in opponents, no server, no clock
cargo run -- --join 7 --autoplay                       # smoke test against the server's COM table
cargo run -- --replay fixtures/testplay-4p-tonpuu.log  # replay a recorded game offline
```

Needs a CJK font. Noto Sans CJK is found through `fc-match`; override with `TENHOU_FONT=/path/to/font.ttf`.

The tile faces are FluffyStuff's [riichi-mahjong-tiles](https://github.com/FluffyStuff/riichi-mahjong-tiles),
the artwork of a standard Japanese set, public domain (`assets/tiles/LICENSE.md`), with the
winds recoloured from navy to black as on Tenhou. They are
built into the binary and rendered at whatever size each tile is drawn, so they stay sharp at
any window size or text scale. `v` swaps the suited tiles for plain numerals.

The table is labelled in Japanese, as the game is, with an English gloss in parentheses after
every term it knows — 振聴 (furiten), 東1局 (east 1), 平和 (pinfu), 持ち時間 (bank). Turn them
off with `e` once they stop being useful, or start without them via `--no-english`. All text
scales together with `+` / `-`, or `--text-scale 1.6` to start larger.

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
| `y` | take what is on offer — ron, a call, tsumo, riichi, a kan: at once when there is only one thing to take, otherwise a menu of every choice |
| `Enter` | on a call offer: the same as `y` (on your own turn `Enter` discards, so there only `y` does it) |
| `o` | ron |
| `p` `c` `K` | pon / chi / kan directly |
| `n` `Esc` | pass on a call |
| `9` | kyuushu kyuuhai |
| `U` | nuki (3-player north) |
| `↑` `↓` `j` `k` `h` `l` + `Enter`, or `1`-`9` | pick an entry in a menu, or a table in the lobby |
| `Enter` | continue after a round result |
| `v` `F2` | switch tile artwork between traditional faces and numerals (`--tiles` sets the default) |
| `F4` | in the lobby: play offline against the built-in opponents, or back to the server |
| `+` `-` | bigger / smaller text (`--text-scale` sets the default) |
| `e` `F3` | English glosses beside the Japanese, on or off (`--no-english` starts them off) |
| `F5` `F6` `F7` | toggle auto-pass on calls / auto-tsumogiri after riichi / auto-win |
| `y` | after the game: copy the game log URL (shown on the final result screen) |
| `C-r` | reconnect; rejoins the running game when there is one |
| `` ` `` `F12` | toggle the protocol log |
| `?` `F1` | key help |
| `q` `C-q` | quit (in the lobby or after a game) |

All bindings live in `src/keys.rs`.

When a call can be made in more than one way, a menu opens showing each option as the meld it
would build: your tiles upright, the claimed tile turned sideways and outlined, and the shanten
you would be left with. The tiles the highlighted option takes from your hand are raised and
outlined while the rest dim, so you can see the combination before committing. Move with `↑`/`↓`
(or `j`/`k`, `h`/`l`), confirm with `Enter` or `y`, or press the option's number. A call with only one possible
shape is sent immediately without a menu.

Whatever is on offer also shows as large buttons above the hand, as in the official client:
ロン and ツモ in red, every button with its key, and `y` on the one it would take. When there
is more than one thing to take, `y` sits on a 選ぶ (choose) button of its own instead, and the
menu it opens lists every option — ending with スルー (pass) when it is a call.

## What the table shows

- **Info panel** (top right): shanten count; when tenpai, each wait as a tile with the number of
  copies still unseen and the yaku and value it would give on ron and tsumo; when the hand is
  complete, the full scoring breakdown: hand form, every yaku with its han, every fu source, the
  wait shape, the base-point arithmetic and the payment split. Scoring is computed locally in
  `src/score.rs` so you can check it against the server's result at the end of the round.
- **Furiten**: a red 振聴 badge above any tile whose discard would leave you tenpai but furiten
  (waiting on a tile in your own pond, or after passing a ron), and a large badge beside the
  hand while you are tenpai and furiten.
- **Dead wall** with the revealed dora indicators, dora tiles in your hand marked with a dot.
- Dealer marker (親), whose turn it is (▶), each player's score difference from you, your placement,
  riichi tiles lying sideways, called tiles turned in melds, the latest discard outlined.
- **Clock** beside the hand whenever it is your decision: seconds left, the per-turn allowance and
  the hand's remaining bank as separate bars. See [Thinking time](#thinking-time). Offline there is
  nothing to count, so the box stays away.
- **Barred tiles** are dimmed and the discard is refused: 喰い替え after your own chi or pon (the
  tile you called, plus the far end of the run when your two tiles were consecutive — marked
  喰替), and every tile but the drawn one once your riichi is live. Neither is enforced by the
  server, so the client is the only guard; see `docs/tenhou-protocol.md`.
- **Discard review** (left, under the left player's name): after each discard, whether it was
  the fastest one you had — 最善 — or what was. Fastest means the fewest steps from tenpai
  (shanten), then the most unseen tiles that would take you a step closer (ukeire), the same
  measure Tenhou's 牌理 tool uses. It is judged only on what you could see when you threw:
  your tiles, the ponds, the melds and the dora indicators. A miss shows your tile against the
  best ones with the shanten and tile count of each, and is either 向聴戻し (you went a step
  back) or 受け入れ -N (same distance, N fewer tiles to improve with). Under a miss is the
  working: every improving draw, each with how many are still unseen, split into those only
  your cut takes (打牌だけ), those only the best takes (最善だけ) and those both take (共通), so
  your count is 共通 + 打牌だけ and the best's is 共通 + 最善だけ. A draw marked ×0 would help
  but all of it is in sight. When shanten is counted as seven pairs or thirteen orphans rather
  than four sets and a pair, the form is named beside it. If the window is short, the shared
  draws, then all of them, are cut down to their sums. Earlier misses in the
  hand are listed below it, with a count for the hand and for the game. It is speed alone and
  one draw deep: it knows nothing of hand value, yaku, safety or shape beyond the next draw,
  so a deliberate slower cut for value or defence will show as a miss. Discards after riichi
  are not reviewed, since there is no choice to make.

## Offline play

`F4` in the lobby (or `--local`) swaps the server for a game dealt in this process, with
three built-in opponents. Nothing is sent anywhere, nothing is timed: the engine simply
waits for you, for as long as you like, so there is no clock on screen and no socket to
be dropped from. Useful for trying a line out, for reading the scoring panel without a
countdown, and for exercising the client without the server's patience running out.

The engine (`src/local.rs`) writes the same JSON the server does — the protocol log shows
the same frames — so everything above it behaves identically: calls, riichi, furiten,
kuikae, dora and ura, honba and riichi sticks, tenpai payments, uma and oka at the end.
Scoring goes through the same `src/score.rs` the info panel uses, which does mean a
scoring bug would agree with itself here; the server remains the honest referee.

The opponents (`src/bot.rs`) count shanten and ukeire, riichi when they are tenpai, call
only when there is a yaku in sight, and throw safe tiles against a riichi. They are there
to make the table move, not to be a challenge.

```
--local              start offline (F4 toggles it in the lobby)
--seed 1234          fix the shuffle, so the same game can be dealt again
--bot-delay 450      pause before each opponent's move, in milliseconds
```

Four players only, and the rules stop a little short of the real thing: no double ron
(the player nearest the discarder takes it), no pao, no kan while in riichi, and the
four-kan abort fires as soon as the fourth kan's discard passes. Everything else — the
abortive draws, nagashi mangan, dealer repeats, the extra rounds when nobody has 30000 —
is there.

## Thinking time

The clock beside your hand mirrors the official client, which computes it locally — the server
sends no timing at all. Every decision gets a fresh allowance (**手番**, 5 s, or 3 s on fast
tables including test play), and behind it a bank (**持ち時間**, 10 s / 5 s) granted once per
hand. The allowance bar empties first; only then does the bank start draining, and whatever is
left of it carries to your next decision, so the bank bar shows three bands: what you have left,
what this decision is eating, and what earlier turns already took. Answering within a second puts
a second back. The bank refills at the start of each hand.

Past zero the box turns red and counts up. The official client would have discarded for you at
that point; this one waits, but the *server* will eventually hang up on you — measured against
the COM tables that happens somewhere after 50 s of silence, with no warning and no way back
into a test game, since those carry no game id to rejoin with. See `docs/tenhou-protocol.md`.

Reconnection is otherwise automatic after a dropped socket mid-game: the client logs in again
with the game id and the server replays the table state.

## Layout

- `src/protocol.rs` message parsing and encoding, see `docs/tenhou-protocol.md`
- `src/net.rs` WebSocket thread with keepalive, plus a log replayer and the offline engine's thread
- `src/local.rs` offline play: wall, rules, scoring and result messages, with no clock
- `src/bot.rs` the opponents it deals against
- `src/game.rs` table state from server messages, call/riichi helpers
- `src/hand.rs` completeness, waits and shanten
- `src/score.rs` yaku detection, fu and points with a full breakdown (Tenhou rules)
- `src/ui/` egui app and table painting; `src/ui/art.rs` renders the tile faces from `assets/tiles/`
- `tools/tenhou_probe.py` dependency-free protocol probe that can also record fixtures

## License

The code is MIT licensed; see [LICENSE](LICENSE). The tile artwork under `assets/tiles/` is
public domain; see `assets/tiles/LICENSE.md`.
