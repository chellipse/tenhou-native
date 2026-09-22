# Tenhou web-client protocol (tenhou.net/3/)

Reverse-engineered on 2026-09-19 from `https://tenhou.net/3/latest.js` (Closure-minified,
~228 KB) and confirmed live against the server with `tools/tenhou_probe.py`.
The protocol is a thin JSON re-encoding of the classic Tenhou XML protocol, so the
`mjlog` documentation that exists for the Flash client applies almost verbatim.

## Transport

| Item | Value |
|---|---|
| Endpoint | `wss://b-ww.mjv.jp` (no path). `wss://b-wc.mjv.jp` is used for spectating/替 servers, `wss://b-ww.ron2.jp` for the paid ron2 variant. |
| Handshake | Plain RFC 6455 WebSocket. Works with `Origin: https://tenhou.net`; no cookies. |
| Framing | One JSON object per text frame, always with a `"tag"` field. |
| Also accepted | Raw XML strings. The client sends `<Z/>`, `<BYE/>`, `<PXR V="…"/>`, `<DATE />` as literal strings on the same socket. |
| Keepalive | Send `<Z/>` every 10 s (client does every 2 s while waiting for a match). Server drops idle sockets after ~30 s. |
| Idle timeout | Keepalives do **not** count as answering. When the server is waiting for a move it closes the socket after ~50 s and up (see [Thinking time](#thinking-time)). |
| Reconnect | On close, the web client just reloads the page; `HELO` with `gpid` (last game id from `GO`) re-enters a running game. Test-play games carry no `gpid` and cannot be rejoined. |

All attribute values arrive as **strings** even when numeric (`"oya":"2"`, `"t":"4"`).
The client coerces with `~~x`.

## Tag normalisation

Tags of the form `<letter><digits>` carry the number in the tag itself:

```
{"tag":"T54"}           -> tag "T", tile 54       (our draw)
{"tag":"D54"}           -> tag "D", tile 54       (our discard, echoed back)
{"tag":"e29","t":"1"}   -> tag "e", tile 29, offer bits 1
```

Letters (seat relative to us, 0 = self):

| Seat | Draw | Draw hidden | Discard (tedashi) | Discard (tsumogiri) |
|---|---|---|---|---|
| 0 (self) | `T` | | `D` | `d` |
| 1 (shimocha) | `U` | `u` | `E` | `e` |
| 2 (toimen) | `V` | `v` | `F` | `f` |
| 3 (kamicha) | `W` | `w` | `G` | `g` |

Opponent draws arrive as a bare `{"tag":"U"}` (tile hidden). Lowercase discard letters
mean the tile was just drawn (tsumogiri). Live tsumogiri discards from bots came as
lowercase `e`/`f`/`g`.

## Tile encoding

Tile ids `0..135`, four copies each: `id >> 2` is the tile kind, `id & 3` the copy.
Kinds 0-8 = 1m..9m, 9-17 = 1p..9p, 18-26 = 1s..9s, 27-30 = 東南西北, 31-33 = 白發中.
Red fives are copy 0 of the fives (ids 16, 52, 88) when aka dora is enabled.
`136` is used by the client as "unknown/face-down".

Unicode mapping for the CLI (Mahjong Tiles block U+1F000-1F02B):

| Kind | Tiles | Code points |
|---|---|---|
| 0-8 | 🀇🀈🀉🀊🀋🀌🀍🀎🀏 1m-9m | U+1F007-1F00F |
| 9-17 | 🀙🀚🀛🀜🀝🀞🀟🀠🀡 1p-9p | U+1F019-1F021 |
| 18-26 | 🀐🀑🀒🀓🀔🀕🀖🀗🀘 1s-9s | U+1F010-1F018 |
| 27-30 | 🀀🀁🀂🀃 東南西北 | U+1F000-1F003 |
| 31, 32, 33 | 🀆 白, 🀅 發, 🀄 中 | U+1F006, U+1F005, U+1F004 |
| face-down | 🀫 | U+1F02B |

Note the block orders dragons 中發白 (opposite to Tenhou's 白發中) and puts souzu before pinzu.

## Session flow (confirmed live)

```
>> {"tag":"HELO","name":"NoName","sx":"M"}             sx: "M"|"F" voice; name = "NoName" or an "ID12345678-abcdefgh" token
<< {"tag":"HELO","uname":"%4E%6F%4E%61%6D%65","ratingscale":"PF3=…","opt":"3"}
<< {"tag":"LN","n":"1072,1035,208,101","j":"…","g":"…"}    lobby populations, repeats periodically
>> {"tag":"JOIN","t":"0,64"}                             t = "<lobby>,<gametype>"
<< {"tag":"REJOIN","t":"0,64,r"}                         (only when queueing) -> resend JOIN with the given t
<< {"tag":"GO","type":"64","lobby":"0"}                  may also carry gpid, csrule
>> {"tag":"GOK"}
<< {"tag":"UN","n0":"…","n1":"…","n2":"…","n3":"…","dan":"0,0,0,0","rate":"1500.00,…","sx":"M,C,C,C"}
<< {"tag":"TAIKYOKU","oya":"0"}                          may carry "log" (game log id)
>> {"tag":"NEXTREADY"}                                   REQUIRED, or the server never deals
<< {"tag":"INIT","seed":"0,0,0,3,2,121","ten":"250,250,250,250","oya":"0","hai":"3,11,134,…"}
   ... round loop ...
<< {"tag":"RYUUKYOKU","ba":"0,0","sc":"250,0,250,0,250,0,250,0"}       or AGARI
>> {"tag":"NEXTREADY"}
<< {"tag":"INIT",…}  …
<< {"tag":"RYUUKYOKU",…,"owari":"250,35.0,250,5.0,250,-15.0,250,-25.0"}  game over
>> <BYE/>
```

Names in `UN` and `uname` are percent-encoded UTF-8. `dan` and `rate` are per seat.
`UN` with only some `nN` fields present means "player N reconnected"; `BYE` with `who`
means a player disconnected.

### INIT

| Field | Meaning |
|---|---|
| `seed` | `round,honba,riichi_sticks,dice0,dice1,dora_indicator` |
| `ten` | scores ×100 (`250` = 25000) |
| `oya` | dealer seat (absolute, 0..3) |
| `hai` | our 13 starting tiles |
| `hai0..3`, `m0..3`, `kawa0..3`, `chip` | present in `REINIT` (rejoin) only: hands, melds, discards |

Seat numbering: `oya` is absolute; messages from the server are relative to us as seat 0.
`who`/`fromWho` in `N`, `REACH`, `AGARI` are also relative.

### Turn loop

Our draw: `{"tag":"T<tile>"}` optionally with `"t":"<bits>"` when we may act.
Reply with one of:

```
{"tag":"D","p":<tile>}                 discard (any tile in hand, incl. the drawn one)
{"tag":"REACH"}  then {"tag":"D","p":…} declare riichi, then the discard
{"tag":"N","type":7}                   tsumo
{"tag":"N","type":4,"hai":<tile>}      ankan (any id of the four; client sends 4*kind)
{"tag":"N","type":5,"hai":<tile>}      kakan (the tile from hand)
{"tag":"N","type":9}                   kyuushu kyuuhai
{"tag":"N","type":10,"hai":<tile>}     nuki (3-player north)
```

Opponent discard: `{"tag":"e<tile>","t":"<bits>"}`; `t` present only when we may call.
Reply within the time limit with:

```
{"tag":"N"}                                  pass
{"tag":"N","type":1,"hai0":a,"hai1":b}       pon  (a,b = our two tiles used)
{"tag":"N","type":3,"hai0":a,"hai1":b}       chi
{"tag":"N","type":2}                         daiminkan
{"tag":"N","type":6}                         ron
```

Offer bits (`t`):

| Bit | Meaning |
|---|---|
| 1 | pon |
| 2 | kan (dai/ankan/kakan) |
| 4 | chi |
| 8 | ron |
| 16 | tsumo |
| 32 | riichi |
| 64 | kyuushu kyuuhai |
| 128 | nuki (3p) |

Time limits from `GO`: 5 s + 10 s bank normally, 3 s + 5 s in 速 (fast) tables; custom
lobbies override via `csrule`.

### Server-side events

| Tag | Fields | Meaning |
|---|---|---|
| `N` | `who`, `m` (mjlog meld bitfield), `t` | someone called; `m` is the classic Tenhou meld encoding |
| `REACH` | `who`, `step` (1 = declared, 2 = stick paid), `ten` | riichi |
| `DORA` | `hai` | new dora indicator after kan |
| `AGARI` | `who`, `fromWho`, `hai`, `m`, `machi`, `ten` (`fu,points,limit`), `yaku`, `yakuman`, `doraHai`, `doraHaiUra`, `ba`, `sc`, `paoWho`, `owari` | win |
| `RYUUKYOKU` | `type` (`yao9`, `kaze4`, `reach4`, `ron3`, `kan4`, `nm`), `hai0..3`, `ba`, `sc`, `owari` | draw |
| `FURITEN` | `show` | client hint to display furiten |
| `SAIKAI` | like `TAIKYOKU` | game resumed after reconnect |
| `CHAT` | `uname`, `text`, `lobby`, `color`, `hidden` | lobby chat; also carries `/lobby` moves |
| `CS` / `DATE` / `RANKING` | | tournament lobby plumbing |
| `ERR` | `code` | e.g. 1020 premium-only, 1029 bad session |
| `REHELO` | | server asks us to reconnect and re-HELO |
| `PROF`, `VOICE`, `WGC`, `INITBYLOG`, `TRAININGINIT` | | ignorable / spectator / training |

`sc` is `score0,delta0,score1,delta1,…` in hundreds. `owari` is `score0,uma0,…` (final).

## Game type (`t` after the lobby comma)

Bitmask, identical to the classic `GO type=`:

| Bit | Value | Meaning |
|---|---|---|
| 0 | 1 | ranked / versus humans (0 = test play vs COM) |
| 1 | 2 | no red dora |
| 2 | 4 | no open tanyao |
| 3 | 8 | hanchan (0 = tonpuu) |
| 4 | 16 | 3-player |
| 5 | 32 | 特上 tier |
| 6 | 64 | 速 fast timers |
| 7 | 128 | 上級 tier (32+128 = 鳳凰) |
| 8 | 256 | (used with event tables) |
| 9,10 | 512,1024 | chip / 祝儀 variants |
| 11 | 2048 | 東天紅 3p variant |
| 12 | 4096 | event table |

Examples: `"0,1"` 4p tonpuu 一般 with aka+kuitan, `"0,9"` 4p hanchan 一般, `"0,64"`
4p tonpuu **test play vs COM** (used by the probe), `"0,16"` 3p test play.
A queued join is cancelled with `{"tag":"JOIN"}` (no `t`).

## Thinking time

No message carries any timing, and the server never prompts. The clock is entirely a
client-side construct, implemented in `latest.js` by the `rc` object — `kk` picks the
constants, `o` starts a countdown, `qa` stops it:

```js
z.Qe=z.Se=z.Ue=1E3*(t.ed(z.ic,z.H)?3:5);   // per-turn allowance, fast tables : the rest
z.Re=z.Te=z.Ve=1E3*(t.ed(z.ic,z.H)?5:10);  // bank, granted once per hand
a=(m||l)+g+1E3;                             // countdown = allowance + bank (+1 s so "0" shows)
a<g&&(g=1E3*~~(0>a?0:a/1E3));               // time past the allowance comes out of the bank
vg:function(){g<e&&(g+=1E3);…}              // answering within 1 s puts 1 s back
kg:function(){…z.zg(k.ma)…}                 // at zero the client discards for you
```

* Allowance is per decision (draw *and* call offers), bank is per hand; `rc.kk()` is
  called from the INIT/REINIT handler, so the bank refills every hand.
* `t.ed(lobby, type)` is the speed rule: in lobby 0 a chip table (bits 512/1024) uses the
  short clock for tonpuu games, otherwise it is the 速 bit. So test play (`"0,64"`) is 3 s + 5 s.
* Custom lobbies override all nine constants from `csrule` fields 36–44, as
  (allowance, bank, result-screen timer) for the first hand / middle hands / last hand.
* The result screen has its own flat 5 s timer with no bank, after which the client
  sends `NEXTREADY` itself.

**The server's own patience is separate and much longer.** Measured against the COM
tables by answering nothing while still sending `<Z/>` (`tools/tenhou_probe.py` plus the
scratch probes): it sends a WebSocket Close frame after ~50 s of silence on the first
turn, ~60 s a few turns in, ~110 s eleven turns in — it grows with the turn, and repeats
of the same setup vary by ~10 s, so the sweep is coarse. It never auto-discards and sends
no warning. Since test-play `GO` carries no `gpid`, a client dropped this way cannot
rejoin: logging back in yields only `LN`.

## Rules the server does not enforce

The server checks that an action is *possible* — it rejects a chi you cannot assemble —
but not that it is *legal* under tenhou's own rules. Two discard restrictions live only
in the client, in `xc()`, the function that grays out hand tiles:

```js
if("T"==a.tag&&q[64])for(e=q[32].length-1,l[e]|=X.ya,--e;0<=e;--e)l[e]|=X.Eb;  // riichi: only the drawn tile
…
1==(a[0][2]>>2)-(a[0][1]>>2)                      // our two tiles are consecutive
  ? (g[(a[0][1]>>2)-1]=1, g[(a[0][2]>>2)+1]=1)    // …so both ends of the run are barred
  : g[a[0][0]>>2]=1                                // kanchan chi or pon: the called tile only
```

`a[0]` is the meld with the called tile first, so after a two-sided chi both the tile you
called and the suji tile at the far end go, while a kanchan chi or a pon bars only the
called kind.

**Kuikae is accepted by the server.** Tested on the COM tables by calling chi and then
deliberately discarding the barred tile:

```
>> {"tag":"N","type":3,"hai0":77,"hai1":80}   chi 123s, called the 1s
>> {"tag":"D","p":87}                          discard 4s — suji kuikae
<< {"tag":"D87"}                               echoed back, play continues
```

The same-tile form (chi 456s calling the 6s, then discarding our other 6s) is likewise
accepted. Whether the server also accepts a discard that breaks the riichi lock is
untested — our client refuses both regardless.

## Offline play

`src/local.rs` speaks the server's half of all of the above, so the client can be run with
no connection at all (`--local`, or `F4` in the lobby). It emits `HELO`, `GO`, `UN`,
`TAIKYOKU`, `INIT`, the draw and discard tags, `N`, `REACH`, `DORA`, `FURITEN`, `AGARI`
and `RYUUKYOKU` exactly as written above — including the offer bits, so the client's
prompts, its furiten display and its kuikae bars all behave the same — and it accepts
every client message the server does. Two things differ on purpose:

* **No timing at all.** The engine blocks on the socket's stand-in until an answer comes,
  so there is neither the client clock nor the server's ~50 s patience. The UI hides the
  clock box in this mode.
* **No game id.** `GO` carries no `gpid` and `TAIKYOKU` no `log`, like test play, so there
  is nothing to rejoin and no 牌譜 URL to copy.

Rules the offline engine simplifies, all of them rare: a tile claimed by two players goes
to the one nearest the discarder rather than paying both (three claims is still a `ron3`
abort), there is no pao liability, kans are not offered to a player in riichi, and the
`kan4` abort fires as soon as the fourth kan's discard passes rather than on the turn
after. Four players only — the 3-player variant needs nuki and its own wall.

## Identity

`HELO.name` is either `NoName` (anonymous, 一般 only, no stats) or an ID string that the
web client keeps in `localStorage`. New IDs are created over HTTPS:

```
GET https://b.mjv.jp/regid?q=1&uname=<name>     -> validates the name
GET https://b.mjv.jp/regid?uname=<name>         -> {"res":1012,"id":"ID12345678-abcdefgh"}
```

There is **no cryptographic AUTH challenge** in the web protocol (the old Flash protocol
had one). An existing Tenhou ID pasted from the browser's localStorage works as-is.
Paid (ron2 / premium) accounts use `tsssessionid` instead of `name`.

## What this means for a CLI

Everything needed to play is: a TLS WebSocket client, a JSON codec for ~20 tags, a 10 s
`<Z/>` ticker, and prompt replies to `T*`/`E*`-style messages within the time limit.
Hand evaluation (what can be called, shanten, waits) is optional because the server tells
us exactly which actions are legal via `t`; only *which* tiles form the pon/chi must be
chosen locally, and the server rejects illegal choices.
