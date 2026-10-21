mod cli;
mod config;
mod devices;
mod ipc;
mod models;
mod tray;

use devices::DeviceManager;
use ipc::run_socket_server;
use ksni::blocking::TrayMethods;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tray::GearTray;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prog_name = args.first().map(|s| s.as_str()).unwrap_or("gear-manager");

    let is_daemon_invocation = prog_name.ends_with("gear-daemon")
        || args.iter().any(|a| a == "daemon" || a == "--daemon" || a == "--tray");

    let is_ctl_invocation = prog_name.ends_with("gear-ctl")
        || prog_name.ends_with("g515-ctl")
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

fn run_daemon() {
    // Check if another instance is already running
    if ipc::send_request(&models::IpcRequest::Status).is_ok() {
        eprintln!("⚡ Gear Manager daemon è già in esecuzione in background.");
        return;
    }

    eprintln!("🚀 Avvio Gear Manager daemon ultraleggero in background...");

    let mgr = Arc::new(Mutex::new(DeviceManager::new()));

    // Start IPC socket server for gear-ctl and gear-gui
    run_socket_server(Arc::clone(&mgr));

    // Get initial summary
    let initial_summary = {
        let m = mgr.lock().unwrap();
        m.get_summary()
    };

    let tray = GearTray {
        summary: initial_summary,
        mgr: Arc::clone(&mgr),
    };

    // Spawn native StatusNotifierItem tray
    let handle = match tray.spawn() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("Avviso StatusNotifierItem: {e}. Il demone rimarrà attivo via socket.");
            loop {
                let poll_sec = {
                    let mut m = mgr.lock().unwrap();
                    m.refresh_all();
                    m.config.general.poll_interval_sec
                };
                std::thread::sleep(Duration::from_secs(poll_sec.max(2)));
            }
        }
    };

    eprintln!("✅ Gear Manager daemon attivo nel vassoio di sistema (SNI) e socket IPC.");

    // Background loop: poll peripherals and update tray
    loop {
        let (poll_sec, summary) = {
            let mut m = mgr.lock().unwrap();
            m.refresh_all();
            (m.config.general.poll_interval_sec, m.get_summary())
        };

        handle.update(|t| {
            t.summary = summary;
        });

        std::thread::sleep(Duration::from_secs(poll_sec.max(2)));
    }
}
