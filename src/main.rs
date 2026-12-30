mod cli;
mod config;
mod devices;
mod ipc;
mod ipc_client;
mod models;
mod tray;

use devices::DeviceManager;
use ipc::run_socket_server;
use ksni::blocking::{Handle, TrayMethods};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tray::GearTray;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prog_name = args.first().map(|s| s.as_str()).unwrap_or("gear-manager");

    let is_daemon_invocation = prog_name.ends_with("gear-daemon")
        || args.iter().any(|a| a == "daemon" || a == "--daemon" || a == "--tray");

    let is_ctl_invocation = prog_name.ends_with("gear-ctl")
        || (!is_daemon_invocation && args.len() > 1 && !args[1].starts_with('-'));

    if is_daemon_invocation {
        run_daemon();
    } else if is_ctl_invocation {
        let cli_args = if args.len() > 1 && args[1] == "ctl" {
            &args[2..]
        } else {
            &args[1..]
        };
        cli::run_cli(cli_args);
    } else if args.len() > 1 {
        cli::run_cli(&args[1..]);
    } else {
        // Default when run as "gear-manager" with no arguments: start daemon
        run_daemon();
    }
}

fn spawn_tray(
    mgr: &Arc<Mutex<DeviceManager>>,
    summary: models::SystemSummary,
    profiles: Vec<String>,
    active_profile: Option<String>,
) -> Result<Handle<GearTray>, ksni::Error> {
    let tray = GearTray {
        summary,
        profiles,
        active_profile,
        mgr: Arc::clone(mgr),
    };
    tray.spawn()
}

fn run_daemon() {
    // Ignore SIGHUP so launching `gear-daemon &` from a terminal survives closing the terminal
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
    }

    // Check if another instance is already running
    if ipc::send_request(&models::IpcRequest::Status).is_ok() {
        eprintln!("⚡ Gear Manager daemon è già in esecuzione in background.");
        return;
    }

    eprintln!("🚀 Avvio Gear Manager daemon ultraleggero in background...");

    let mgr = Arc::new(Mutex::new(DeviceManager::new()));
    let tray_handle: Arc<Mutex<Option<Handle<GearTray>>>> = Arc::new(Mutex::new(None));

    // Start IPC socket server immediately so CLI/GUI work even before the desktop tray is up
    let tray_ipc = Arc::clone(&tray_handle);
    let mgr_ipc = Arc::clone(&mgr);
    let on_ipc_update: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let (summary, profiles, active_profile) = {
            let m = mgr_ipc.lock().unwrap();
            let profs: Vec<String> = m.config.profiles.iter().map(|p| p.name.clone()).collect();
            (m.get_summary(), profs, m.config.active_profile.clone())
        };
        if let Ok(guard) = tray_ipc.lock() {
            if let Some(ref h) = *guard {
                let _ = h.update(|t| {
                    t.summary = summary;
                    t.profiles = profiles;
                    t.active_profile = active_profile;
                });
            }
        }
    });
    run_socket_server(Arc::clone(&mgr), Some(on_ipc_update));

    // Initial attempt to register StatusNotifierItem tray
    let mut logged_waiting = false;
    {
        let (summary, profiles, active_profile) = {
            let m = mgr.lock().unwrap();
            let profs: Vec<String> = m.config.profiles.iter().map(|p| p.name.clone()).collect();
            (m.get_summary(), profs, m.config.active_profile.clone())
        };
        match spawn_tray(&mgr, summary, profiles, active_profile) {
            Ok(h) => {
                *tray_handle.lock().unwrap() = Some(h);
                eprintln!("✅ Gear Manager daemon attivo nel vassoio di sistema (SNI) e socket IPC.");
            }
            Err(e) => {
                eprintln!(
                    "⏳ Vassoio di sistema non ancora pronto ({e}). Il demone resta attivo via socket e riproverà automaticamente..."
                );
                logged_waiting = true;
            }
        }
    }

    // Background loop: poll peripherals, check low-battery alerts, keep SNI tray registered & updated
    loop {
        let (poll_sec, summary, profiles, active_profile) = {
            let mut m = mgr.lock().unwrap();
            m.refresh_all();
            m.check_low_battery_notifications();
            let profs: Vec<String> = m.config.profiles.iter().map(|p| p.name.clone()).collect();
            (
                m.config.general.poll_interval_sec,
                m.get_summary(),
                profs,
                m.config.active_profile.clone(),
            )
        };

        let tray_is_active = {
            let mut guard = tray_handle.lock().unwrap();
            if let Some(ref h) = *guard {
                let alive = h
                    .update(|t| {
                        t.summary = summary.clone();
                        t.profiles = profiles.clone();
                        t.active_profile = active_profile.clone();
                    })
                    .is_some();
                if !alive {
                    *guard = None;
                    false
                } else {
                    true
                }
            } else {
                false
            }
        };

        if !tray_is_active {
            match spawn_tray(&mgr, summary, profiles, active_profile) {
                Ok(h) => {
                    *tray_handle.lock().unwrap() = Some(h);
                    logged_waiting = false;
                    eprintln!("✅ Icona Gear Manager registrata nel vassoio di sistema (SNI).");
                }
                Err(e) => {
                    if !logged_waiting {
                        eprintln!(
                            "⏳ Vassoio di sistema non disponibile ({e}). Riprovo automaticamente..."
                        );
                        logged_waiting = true;
                    }
                }
            }
        }

        // Retry faster (every 2s) while waiting for StatusNotifierWatcher at session boot
        let sleep_sec = if tray_handle.lock().unwrap().is_some() {
            poll_sec.max(2)
        } else {
            2
        };
        std::thread::sleep(Duration::from_secs(sleep_sec));
    }
}
