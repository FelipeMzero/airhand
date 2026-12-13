use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use airhand_link::ServerState;
use airhand_link::host::{
    Acks, Admitted, Flows, Gate, HostEvents, Incoming, Outbox, Pairing, PairingState, PairingStore,
    Platform, Request, Senders, Start, serve,
};
use airhand_link::secure::Identity;
use airhand_link::secure::PairingAttempt;
use airhand_proto::MAX_STREAMS;
use airhand_proto::media::{self, VideoHeader};
use airhand_proto::session::{
    Codec, HostHello, HostMsg, Platform as ProtoPlatform,
};
use airhand_proto::signal::Reclaim;
use anyhow::Result;
use bytes::Bytes;
use tokio::sync::mpsc;
use tracing::{info, warn};

use crate::{capture, config, input, ui};

struct XpPairingStore;

impl PairingStore for XpPairingStore {
    fn changed(&self, state: &PairingState) {
        config::update_pairing(state.clone());
        let code = state.code.clone();
        let locked = state.locked;
        ui::update_snapshot(|s| {
            s.pairing_code = code;
            s.pairing_locked = locked;
        });
    }
}

pub struct XpGate {
    identity: Identity,
    pub pairing: Pairing,
}

impl XpGate {
    pub fn new(identity: Identity, initial: PairingState) -> Self {
        let saved = if initial.code.is_empty() {
            None
        } else {
            Some(initial)
        };
        let pairing = Pairing::new(saved, XpPairingStore);
        let cur = pairing.state();
        ui::update_snapshot(|s| {
            s.pairing_code = cur.code;
            s.pairing_locked = cur.locked;
        });
        Self { identity, pairing }
    }
}

impl Gate for XpGate {
    fn identity(&self) -> Identity {
        self.identity.clone()
    }

    fn begin_pairing(&self) -> Option<Box<dyn PairingAttempt + '_>> {
        self.pairing.begin()
    }

    fn is_known(&self, key: &[u8; 32]) -> bool {
        self.pairing.is_known(key)
    }

    fn terminal(&self) -> bool {
        false
    }
}

pub struct XpEvents {
    gate: Arc<XpGate>,
    active_peers: Mutex<Vec<(u64, String)>>,
}

impl XpEvents {
    pub fn new(gate: Arc<XpGate>) -> Self {
        Self {
            gate,
            active_peers: Mutex::new(Vec::new()),
        }
    }

    pub fn add_peer(&self, session_id: u64, name: String) {
        let mut g = self.active_peers.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|(id, _)| *id != session_id);
        g.push((session_id, name));
        let label = g.last().map(|(_, n)| n.clone());
        ui::update_snapshot(|s| s.peer = label);
    }

    fn remove_peer(&self, session_id: u64) {
        let mut g = self.active_peers.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|(id, _)| *id != session_id);
        let label = g.last().map(|(_, n)| n.clone());
        ui::update_snapshot(|s| s.peer = label);
    }
}

impl HostEvents for XpEvents {
    fn server(&self, state: ServerState) {
        let label = match state {
            ServerState::Connecting => "Conectando ao servidor...",
            ServerState::Connected => "Conectado — pronto para acesso",
            ServerState::Disconnected { .. } => "Offline — tentando reconectar...",
        };
        ui::update_snapshot(|s| s.status = label.to_string());
    }

    async fn registered(&self, code: Reclaim, changed: bool) {
        let formatted = format_code(code.code);
        ui::update_snapshot(|s| s.host_id = formatted);
        if changed {
            config::update_reclaim(Some(code));
        }
    }

    async fn released(&self) {
        config::update_reclaim(None);
        self.gate.pairing.reset();
        ui::update_snapshot(|s| s.host_id.clear());
    }

    fn ended(&self, session_id: u64) {
        self.remove_peer(session_id);
    }

    fn offline(&self) {
        self.active_peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        ui::update_snapshot(|s| {
            s.peer = None;
            s.status = "Offline — tentando reconectar...".to_string();
        });
    }
}

fn format_code(code: u32) -> String {
    let s = format!("{code:09}");
    format!("{} {} {}", &s[0..3], &s[3..6], &s[6..9])
}

struct CaptureWorker {
    stop: Arc<AtomicBool>,
    force_key: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl CaptureWorker {
    fn start(video_tx: mpsc::Sender<Bytes>, flows: Arc<Flows>, fps: u8, kbps: u32) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let force_key = Arc::new(AtomicBool::new(true));
        let s_stop = stop.clone();
        let s_key = force_key.clone();

        let thread = std::thread::Builder::new()
            .name("xp-gdi-capture".into())
            .spawn(move || {
                capture_loop(s_stop, s_key, video_tx, flows, fps, kbps);
            })
            .ok();

        Self {
            stop,
            force_key,
            thread,
        }
    }

    fn stop_and_join(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for CaptureWorker {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

fn capture_loop(
    stop: Arc<AtomicBool>,
    force_key: Arc<AtomicBool>,
    video_tx: mpsc::Sender<Bytes>,
    flows: Arc<Flows>,
    fps: u8,
    kbps: u32,
) {
    let interval = Duration::from_millis((1000 / fps.clamp(5, 30) as u64).max(33));
    let epoch = Instant::now();
    let mut bgra = Vec::new();
    let mut enc: Option<capture::XpEncoder> = None;
    let mut seq: u32 = 0;

    while !stop.load(Ordering::Acquire) {
        let tick_start = Instant::now();
        match capture::capture_primary_bgra(&mut bgra) {
            Ok((w, h)) => {
                let need_new = enc
                    .as_ref()
                    .is_none_or(|e| e.info.width != (w & !1) || e.info.height != (h & !1));
                if need_new {
                    match capture::XpEncoder::new(w, h, fps.clamp(5, 30), kbps) {
                        Ok(new_enc) => {
                            enc = Some(new_enc);
                            force_key.store(true, Ordering::Release);
                        }
                        Err(e) => {
                            warn!("xp encoder init failed: {e:#}");
                            std::thread::sleep(Duration::from_millis(250));
                            continue;
                        }
                    }
                }

                if let Some(e) = enc.as_mut() {
                    let key_req = force_key.swap(false, Ordering::AcqRel);
                    match e.encode(&bgra, w * 4, key_req) {
                        Ok(Some(ef)) => {
                            seq = seq.wrapping_add(1);
                            let _ = &flows;
                            let header = VideoHeader {
                                seq,
                                stream: 0,
                                key: ef.key,
                                codec: Codec::H264,
                                width: e.info.width as u16,
                                height: e.info.height as u16,
                                capture_us: epoch.elapsed().as_micros() as u64,
                                reference: None,
                            };
                            let pkt = Bytes::from(media::frame(&header.encode(), &[&ef.data]));
                            if pkt.len() <= media::MAX_VIDEO_PACKET {
                                while !stop.load(Ordering::Acquire) {
                                    match video_tx.try_send(pkt.clone()) {
                                        Ok(()) => break,
                                        Err(mpsc::error::TrySendError::Full(_)) => {
                                            std::thread::sleep(Duration::from_millis(5));
                                        }
                                        Err(mpsc::error::TrySendError::Closed(_)) => return,
                                    }
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(err) => {
                            warn!("xp encode error: {err:#}");
                            enc = None;
                        }
                    }
                }
            }
            Err(err) => {
                warn!("xp gdi capture error: {err:#}");
                std::thread::sleep(Duration::from_millis(200));
            }
        }

        let elapsed = tick_start.elapsed();
        if elapsed < interval {
            std::thread::sleep(interval - elapsed);
        }
    }
}

struct XpPlatform {
    session_id: u64,
    peer_name: String,
    events: Arc<XpEvents>,
    out: Outbox,
    video_tx: Option<mpsc::Sender<Bytes>>,
    flows: Arc<Flows>,
    worker: Option<CaptureWorker>,
}

impl Platform for XpPlatform {
    type Event = ();

    fn confirmed(&mut self) {
        self.events.add_peer(self.session_id, self.peer_name.clone());
    }

    fn acks(&self) -> Arc<dyn Acks> {
        self.flows.clone()
    }

    async fn start(&mut self, start: Start) -> Result<()> {
        let disp = capture::primary_display();
        info!(
            session_id = self.session_id,
            w = disp.width,
            h = disp.height,
            "xp desktop session starting"
        );
        self.out.send(&HostMsg::Hello(HostHello {
            hostname: config::hostname(),
            os: "Windows XP (x86 Legado)".to_string(),
            version: config::VERSION.to_string(),
            displays: vec![disp],
            current_display: 0,
            codecs: vec![Codec::H264],
            platform: ProtoPlatform::Windows,
            touch: false,
            actions: Vec::new(),
            shown: vec![0],
            streams: MAX_STREAMS,
        }))?;

        if let Some(tx) = self.video_tx.take() {
            let fps = start.settings.fps.clamp(5, 30);
            let kbps = 2500;
            self.worker = Some(CaptureWorker::start(tx, self.flows.clone(), fps, kbps));
        }
        Ok(())
    }

    async fn request(&mut self, req: Request) -> Result<()> {
        match req {
            Request::Input(events) => {
                input::apply_events(&events);
            }
            Request::Keyframe(_) => {
                if let Some(w) = &self.worker {
                    w.force_key.store(true, Ordering::Release);
                }
            }
            Request::Settings(_)
            | Request::View(_)
            | Request::Clipboard(_)
            | Request::ClipboardFiles(_)
            | Request::Audio(_)
            | Request::Mic(_)
            | Request::Privacy(_)
            | Request::Terminal(_) => {}
        }
        Ok(())
    }

    async fn next_event(&mut self) -> Self::Event {
        std::future::pending().await
    }

    async fn event(&mut self, _: Self::Event) -> Result<()> {
        Ok(())
    }

    async fn stop(mut self) {
        if let Some(mut w) = self.worker.take() {
            w.stop_and_join();
        }
    }
}

pub async fn run_session(inc: Incoming, gate: Arc<XpGate>, events: Arc<XpEvents>) {
    let session_id = inc.session_id;
    let peer_name = if inc.peer.name.is_empty() {
        inc.peer.ip.to_string()
    } else {
        format!("{} ({})", inc.peer.name, inc.peer.ip)
    };
    let res = serve(inc, gate.as_ref(), 4, 4, |_admitted: &Admitted, mut senders: Senders| {
        let video_tx = if !senders.video.is_empty() {
            Some(senders.video.remove(0))
        } else {
            None
        };
        XpPlatform {
            session_id,
            peer_name,
            events: events.clone(),
            out: senders.out,
            video_tx,
            flows: Arc::new(Flows::default()),
            worker: None,
        }
    })
    .await;
    if let Err(e) = res {
        warn!(session_id, "xp session ended with error: {e:#}");
    }
}
