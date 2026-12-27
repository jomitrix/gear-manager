mod cli;
mod config;
mod devices;
mod ipc;
mod ipc_client;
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

    // Get initial summary and profile state
    let (initial_summary, initial_profiles, initial_active) = {
        let m = mgr.lock().unwrap();
        let profs: Vec<String> = m.config.profiles.iter().map(|p| p.name.clone()).collect();
        (m.get_summary(), profs, m.config.active_profile.clone())
    };

    let tray = GearTray {
        summary: initial_summary,
        profiles: initial_profiles,
        active_profile: initial_active,
        mgr: Arc::clone(&mgr),
    };

    // Spawn native StatusNotifierItem tray
    let handle = match tray.spawn() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("Avviso StatusNotifierItem: {e}. Il demone rimarrà attivo via socket.");
            run_socket_server(Arc::clone(&mgr), None);
            loop {
                let poll_sec = {
                    let mut m = mgr.lock().unwrap();
                    m.refresh_all();
                    m.check_low_battery_notifications();
                    m.config.general.poll_interval_sec
                };
                std::thread::sleep(Duration::from_secs(poll_sec.max(2)));
            }
        }
    };

    // Start IPC socket server with immediate tray refresh callback on mutations
    let handle_ipc = handle.clone();
    let mgr_ipc = Arc::clone(&mgr);
    let on_ipc_update: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let (summary, profiles, active_profile) = {
            let m = mgr_ipc.lock().unwrap();
            let profs: Vec<String> = m.config.profiles.iter().map(|p| p.name.clone()).collect();
            (m.get_summary(), profs, m.config.active_profile.clone())
        };
        handle_ipc.update(|t| {
            t.summary = summary;
            t.profiles = profiles;
            t.active_profile = active_profile;
        });
    });
    run_socket_server(Arc::clone(&mgr), Some(on_ipc_update));

    eprintln!("✅ Gear Manager daemon attivo nel vassoio di sistema (SNI) e socket IPC.");

    // Background loop: poll peripherals, check low battery alerts, and update tray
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

        handle.update(|t| {
            t.summary = summary;
            t.profiles = profiles;
            t.active_profile = active_profile;
        });

        std::thread::sleep(Duration::from_secs(poll_sec.max(2)));
    }
}
