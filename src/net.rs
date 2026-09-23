//! Connection to the Tenhou server (or a recorded replay), running on its own thread.
//! The UI thread talks to it through channels and gets repainted on every event.

use crate::protocol::{ClientMsg, ServerMsg, parse};
use futures_util::{SinkExt, StreamExt};
use std::sync::mpsc as std_mpsc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

pub const DEFAULT_URL: &str = "wss://b-ww.mjv.jp";
pub const KEEPALIVE: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum NetEvent {
    Connected,
    Received { raw: String, msg: Option<ServerMsg> },
    Sent(String),
    Closed(String),
}

pub struct Link {
    tx: mpsc::UnboundedSender<ClientMsg>,
    pub rx: std_mpsc::Receiver<NetEvent>,
}

impl Link {
    pub fn send(&self, msg: ClientMsg) {
        let _ = self.tx.send(msg);
    }

    /// Drain everything the network thread has produced so far.
    pub fn poll(&self) -> Vec<NetEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }
}

pub fn connect(url: String, ctx: egui::Context) -> Link {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (ev_tx, ev_rx) = std_mpsc::channel();
    std::thread::Builder::new()
        .name("tenhou-ws".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            rt.block_on(run_ws(url, cmd_rx, ev_tx, ctx));
        })
        .expect("spawn network thread");
    Link { tx: cmd_tx, rx: ev_rx }
}

async fn run_ws(
    url: String,
    mut cmd_rx: mpsc::UnboundedReceiver<ClientMsg>,
    ev_tx: std_mpsc::Sender<NetEvent>,
    ctx: egui::Context,
) {
    let emit = |ev: NetEvent| {
        let _ = ev_tx.send(ev);
        ctx.request_repaint();
    };
    let mut request = match url.as_str().into_client_request() {
        Ok(r) => r,
        Err(e) => return emit(NetEvent::Closed(format!("bad url: {e}"))),
    };
    request.headers_mut().insert("Origin", "https://tenhou.net".parse().unwrap());
    let (ws, _) = match tokio_tungstenite::connect_async(request).await {
        Ok(x) => x,
        Err(e) => return emit(NetEvent::Closed(format!("connect failed: {e}"))),
    };
    emit(NetEvent::Connected);
    let (mut sink, mut stream) = ws.split();
    let mut keepalive = tokio::time::interval(KEEPALIVE);
    keepalive.tick().await; // first tick fires immediately; skip it
    loop {
        tokio::select! {
            frame = stream.next() => {
                match frame {
                    Some(Ok(Message::Text(text))) => {
                        let raw = text.to_string();
                        let msg = parse(&raw);
                        emit(NetEvent::Received { raw, msg });
                    }
                    Some(Ok(Message::Close(c))) => {
                        emit(NetEvent::Closed(format!("server closed: {c:?}")));
                        return;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => { emit(NetEvent::Closed(format!("socket error: {e}"))); return; }
                    None => { emit(NetEvent::Closed("socket ended".into())); return; }
                }
            }
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else { let _ = sink.close().await; return; };
                let frame = cmd.to_frame();
                if sink.send(Message::Text(frame.clone().into())).await.is_err() {
                    emit(NetEvent::Closed("send failed".into()));
                    return;
                }
                emit(NetEvent::Sent(frame));
                if cmd == ClientMsg::Bye {
                    let _ = sink.close().await;
                    emit(NetEvent::Closed("bye".into()));
                    return;
                }
            }
            _ = keepalive.tick() => {
                if sink.send(Message::Text("<Z/>".into())).await.is_err() {
                    emit(NetEvent::Closed("keepalive failed".into()));
                    return;
                }
            }
        }
    }
}

/// Play against the built-in opponents with no server involved. The engine in
/// `src/local.rs` answers on this thread exactly as the server would, minus the clock.
pub fn local(opts: crate::local::Options, ctx: egui::Context) -> Link {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (ev_tx, ev_rx) = std_mpsc::channel();
    std::thread::Builder::new()
        .name("tenhou-native-local".into())
        .spawn(move || crate::local::run(opts, cmd_rx, ev_tx, ctx))
        .expect("spawn local game thread");
    Link { tx: cmd_tx, rx: ev_rx }
}

/// Replay a recorded log (lines of `HH:MM:SS << {json}` as written by tools/tenhou_probe.py).
/// Server lines are fed to the UI with `delay` between them; whenever the recorded message
/// expects an answer from us, the replay waits for any action from the UI (which is otherwise ignored).
pub fn replay(path: String, delay: Duration, ctx: egui::Context) -> Link {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (ev_tx, ev_rx) = std_mpsc::channel();
    std::thread::Builder::new()
        .name("tenhou-replay".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            rt.block_on(run_replay(path, delay, cmd_rx, ev_tx, ctx));
        })
        .expect("spawn replay thread");
    Link { tx: cmd_tx, rx: ev_rx }
}

async fn run_replay(
    path: String,
    delay: Duration,
    mut cmd_rx: mpsc::UnboundedReceiver<ClientMsg>,
    ev_tx: std_mpsc::Sender<NetEvent>,
    ctx: egui::Context,
) {
    let emit = |ev: NetEvent| {
        let _ = ev_tx.send(ev);
        ctx.request_repaint();
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => return emit(NetEvent::Closed(format!("cannot read {path}: {e}"))),
    };
    emit(NetEvent::Connected);
    let mut joined = false;
    for line in text.lines() {
        let Some(raw) = line.splitn(3, ' ').nth(2) else { continue };
        if !line.contains(" << ") || !raw.starts_with('{') {
            continue;
        }
        let msg = parse(raw);
        // Hold the recorded game back until the UI joins, so the lobby behaves like online.
        if !joined && matches!(msg, Some(ServerMsg::Go { .. })) {
            loop {
                match cmd_rx.recv().await {
                    Some(ClientMsg::Join { t: Some(_) }) => break,
                    Some(ClientMsg::Bye) | None => return emit(NetEvent::Closed("bye".into())),
                    Some(_) => {}
                }
            }
            joined = true;
        }
        let needs_reply = match &msg {
            Some(ServerMsg::Draw { who: 0, .. }) => true,
            Some(ServerMsg::Discard { offers, .. }) | Some(ServerMsg::Naki { offers, .. }) => *offers != 0,
            Some(ServerMsg::Agari(_)) | Some(ServerMsg::Ryuukyoku(_)) | Some(ServerMsg::Taikyoku { .. }) => true,
            _ => false,
        };
        emit(NetEvent::Received { raw: raw.to_string(), msg });
        if needs_reply {
            loop {
                match cmd_rx.recv().await {
                    Some(ClientMsg::Bye) | None => return emit(NetEvent::Closed("bye".into())),
                    Some(cmd) if cmd.is_action() => {
                        emit(NetEvent::Sent(cmd.to_frame()));
                        break;
                    }
                    Some(_) => {}
                }
            }
        } else {
            tokio::time::sleep(delay).await;
        }
    }
    emit(NetEvent::Closed("replay finished".into()));
}
