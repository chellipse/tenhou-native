#!/usr/bin/env python3
"""Dependency-free probe for the tenhou.net/3/ WebSocket protocol.

    python3 tools/tenhou_probe.py                # HELO as NoName, keepalive, BYE
    python3 tools/tenhou_probe.py game 0,64 240  # join a test-play game vs COM, play tsumogiri

Writes every frame to tenhou_probe.log. See docs/tenhou-protocol.md.
"""
import base64, json, os, socket, ssl, struct, sys, time

HOST = "b-ww.mjv.jp"
ORIGIN = "https://tenhou.net"
PON, KAN, CHI, RON, TSUMO = 1, 2, 4, 8, 16


def ws_connect():
    ctx = ssl.create_default_context()
    s = ctx.wrap_socket(socket.create_connection((HOST, 443), timeout=10), server_hostname=HOST)
    key = base64.b64encode(os.urandom(16)).decode()
    s.sendall(
        (
            f"GET / HTTP/1.1\r\nHost: {HOST}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nOrigin: {ORIGIN}\r\n\r\n"
        ).encode()
    )
    resp = b""
    while b"\r\n\r\n" not in resp:
        chunk = s.recv(4096)
        if not chunk:
            raise RuntimeError("handshake failed")
        resp += chunk
    head, _, rest = resp.partition(b"\r\n\r\n")
    if b" 101 " not in head.split(b"\r\n")[0]:
        raise RuntimeError(head.decode(errors="replace"))
    return s, rest


def ws_send(s, text):
    data = text.encode()
    mask = os.urandom(4)
    hdr = bytearray([0x81])
    n = len(data)
    if n < 126:
        hdr.append(0x80 | n)
    elif n < 65536:
        hdr.append(0x80 | 126)
        hdr += struct.pack(">H", n)
    else:
        hdr.append(0x80 | 127)
        hdr += struct.pack(">Q", n)
    s.sendall(bytes(hdr) + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))


def ws_frames(buf):
    """Split complete frames off buf. Returns (list of str | None-for-close, remaining buf)."""
    out = []
    while len(buf) >= 2:
        op, ln, off = buf[0] & 0x0F, buf[1] & 0x7F, 2
        if ln == 126:
            if len(buf) < 4:
                break
            ln, off = struct.unpack(">H", buf[2:4])[0], 4
        elif ln == 127:
            if len(buf) < 10:
                break
            ln, off = struct.unpack(">Q", buf[2:10])[0], 10
        if buf[1] & 0x80:
            off += 4
        if len(buf) < off + ln:
            break
        payload, buf = buf[off : off + ln], buf[off + ln :]
        if op == 1:
            out.append(payload.decode(errors="replace"))
        elif op == 8:
            out.append(None)
    return out, buf


def split_tag(tag):
    """'T54' -> ('T', 54); 'INIT' -> ('INIT', None)."""
    if len(tag) > 1 and tag[1].isdigit():
        return tag[0], int(tag[1:])
    return tag, None


def run(mode, game_type, cap):
    s, buf = ws_connect()
    log = open("tenhou_probe.log", "w")

    def emit(direction, text):
        line = f"{time.strftime('%H:%M:%S')} {direction} {text}"
        print(line)
        log.write(line + "\n")
        log.flush()

    def tx(obj):
        text = obj if isinstance(obj, str) else json.dumps(obj, separators=(",", ":"))
        ws_send(s, text)
        emit(">>", text)

    tx({"tag": "HELO", "name": "NoName", "sx": "M"})
    start = last_z = time.time()
    joined = done = False
    s.settimeout(0.5)
    while time.time() - start < cap and not done:
        if time.time() - last_z > 10:
            tx("<Z/>")
            last_z = time.time()
        try:
            chunk = s.recv(65536)
        except socket.timeout:
            continue
        if not chunk:
            emit("<<", "[closed]")
            break
        buf += chunk
        msgs, buf = ws_frames(buf)
        for raw in msgs:
            if raw is None:
                emit("<<", "[close frame]")
                done = True
                break
            emit("<<", raw)
            if mode != "game":
                continue
            try:
                m = json.loads(raw)
            except ValueError:
                continue
            tag, num = split_tag(m.get("tag", ""))
            t = int(m.get("t", 0) or 0)
            if tag == "LN" and not joined:
                joined = True
                tx({"tag": "JOIN", "t": game_type})
            elif tag == "REJOIN":
                tx({"tag": "JOIN", "t": m["t"]})
            elif tag == "GO":
                tx({"tag": "GOK"})
            elif tag == "TAIKYOKU":
                tx({"tag": "NEXTREADY"})
            elif tag == "T":
                tx({"tag": "N", "type": 7} if t & TSUMO else {"tag": "D", "p": num})
            elif tag in "DEFGdefg" or tag in ("N", "REACH"):
                if t & RON:
                    tx({"tag": "N", "type": 6})
                elif t:
                    tx({"tag": "N"})
            elif tag in ("AGARI", "RYUUKYOKU"):
                if "owari" in m:
                    done = True
                else:
                    time.sleep(1.0)
                    tx({"tag": "NEXTREADY"})
            elif tag == "ERR":
                done = True
    tx("<BYE/>")
    time.sleep(0.3)
    s.close()


if __name__ == "__main__":
    args = sys.argv[1:]
    mode = args[0] if args else "hello"
    run(mode, args[1] if len(args) > 1 else "0,64", int(args[2]) if len(args) > 2 else (240 if mode == "game" else 8))
