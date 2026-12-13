#![windows_subsystem = "windows"]

mod capture;
mod config;
mod host;
mod input;
mod ui;

use std::sync::Arc;

use airhand_link::host::{HostCmd, run};
use airhand_link::secure::Identity;
use tokio::sync::mpsc;
use tracing_subscriber::EnvFilter;

fn main() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .try_init();

    let cfg = config::load();
    ui::update_snapshot(|s| {
        s.server = cfg.server.clone();
        s.status = "Iniciando...".to_string();
    });

    let identity = Identity::from_private(cfg.identity);
    let gate = Arc::new(host::XpGate::new(identity, cfg.pairing.clone()));
    let events = Arc::new(host::XpEvents::new(gate.clone()));
    let link = Arc::new(config::link_config());
    let reclaim = cfg.reclaim;

    let (ui_tx, mut ui_rx) = mpsc::unbounded_channel();
    ui::set_action_sender(ui_tx);

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let gate_cmd = gate.clone();

    std::thread::Builder::new()
        .name("xp-tokio".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                tokio::spawn(async move {
                    while let Some(action) = ui_rx.recv().await {
                        match action {
                            ui::UiAction::NewCode => {
                                gate_cmd.pairing.new_code();
                            }
                            ui::UiAction::KickAll => {
                                let _ = cmd_tx.send(HostCmd::KickAll);
                            }
                        }
                    }
                });

                let gate_sess = gate.clone();
                let events_sess = events.clone();
                run(link, true, reclaim, events, move |inc| {
                    let g = gate_sess.clone();
                    let ev = events_sess.clone();
                    async move {
                        host::run_session(inc, g, ev).await;
                    }
                }, cmd_rx)
                .await;
            });
        })
        .expect("spawn tokio thread");

    ui::run_event_loop();
}
