use crate::config::save_config;
use crate::devices::DeviceManager;
use crate::models::{IpcRequest, IpcResponse};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn get_socket_path() -> PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        PathBuf::from(runtime_dir).join("gear-manager.sock")
    } else {
        let uid = unsafe { libc::getuid() };
        PathBuf::from(format!("/tmp/gear-manager-{uid}.sock"))
    }
}

pub fn send_request(req: &IpcRequest) -> Result<IpcResponse, String> {
    let sock_path = get_socket_path();
    let mut stream = UnixStream::connect(&sock_path)
        .map_err(|e| format!("Impossibile connettersi al demone ({sock_path:?}): {e}"))?;

    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .map_err(|e| e.to_string())?;

    let req_json = serde_json::to_string(req).map_err(|e| e.to_string())?;
    writeln!(stream, "{req_json}").map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|e| e.to_string())?;

    let resp: IpcResponse = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    Ok(resp)
}

pub fn handle_request(req: IpcRequest, mgr: &mut DeviceManager) -> IpcResponse {
    match req {
        IpcRequest::Status => {
            mgr.refresh_all();
            IpcResponse {
                success: true,
                message: "Stato periferiche aggiornato".into(),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::Battery { json: _ } => {
            mgr.refresh_all();
            IpcResponse {
                success: true,
                message: mgr.get_summary().tray_text,
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::List => {
            mgr.refresh_all();
            IpcResponse {
                success: true,
                message: "Elenco periferiche".into(),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::Manage { device_id, state } => {
            let ok = mgr.set_managed(&device_id, state);
            IpcResponse {
                success: ok,
                message: format!("Monitoraggio {device_id}: {}", if state { "attivo" } else { "disattivato" }),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::KeyboardEffect {
            effect,
            color,
            brightness,
            speed,
            direction,
        } => {
            if let Some(c) = color {
                mgr.config.g515.color = c;
            }
            if let Some(b) = brightness {
                mgr.config.g515.brightness = b;
            }
            if let Some(s) = speed {
                mgr.config.g515.speed = s;
            }
            if let Some(d) = direction {
                mgr.config.g515.direction = d;
            }
            mgr.config.g515.effect = effect.clone();
            save_config(&mgr.config);

            let ok = mgr.apply_saved_keyboard_settings();
            IpcResponse {
                success: ok,
                message: format!("Effetto G515 impostato su '{effect}'"),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::KeyboardColor { color, brightness } => {
            mgr.config.g515.effect = "static".into();
            mgr.config.g515.color = color.clone();
            if let Some(b) = brightness {
                mgr.config.g515.brightness = b;
            }
            save_config(&mgr.config);
            let ok = mgr.apply_saved_keyboard_settings();
            IpcResponse {
                success: ok,
                message: format!("Colore G515 impostato su '{color}'"),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::KeyboardBrightness { level } => {
            mgr.config.g515.brightness = level.min(100);
            save_config(&mgr.config);
            let ok = mgr.apply_saved_keyboard_settings();
            IpcResponse {
                success: ok,
                message: format!("Luminosità G515 impostata a {level}%"),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::KeyboardOff => {
            mgr.config.g515.effect = "off".into();
            mgr.config.g515.brightness = 0;
            save_config(&mgr.config);
            let ok = mgr.g515.apply_effect("off", "#000000", 0, 5, "left-to-right");
            IpcResponse {
                success: ok,
                message: "LED tastiera G515 spenti".into(),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::MouseDpi { dpi } => {
            mgr.config.deathadder.dpi = dpi;
            save_config(&mgr.config);
            let ok = mgr.deathadder.set_dpi(dpi);
            IpcResponse {
                success: ok,
                message: format!("DPI DeathAdder V3 impostati a {dpi}"),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::MousePollRate { rate } => {
            mgr.config.deathadder.poll_rate = rate;
            save_config(&mgr.config);
            let ok = mgr.deathadder.set_poll_rate(rate);
            IpcResponse {
                success: ok,
                message: format!("Polling rate DeathAdder V3 impostato a {rate} Hz"),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::ReloadConfig => {
            mgr.config = crate::config::load_config();
            mgr.apply_saved_settings();
            IpcResponse {
                success: true,
                message: "Configurazione ricaricata e impostazioni applicate".into(),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::OpenGui => {
            let _ = Command::new("gear-gui").spawn();
            IpcResponse {
                success: true,
                message: "Pannello di controllo avviato".into(),
                summary: None,
            }
        }
        IpcRequest::Refresh => {
            mgr.refresh_all();
            IpcResponse {
                success: true,
                message: "Periferiche aggiornate".into(),
                summary: Some(mgr.get_summary()),
            }
        }
        IpcRequest::Quit => IpcResponse {
            success: true,
            message: "Arresto demone".into(),
            summary: None,
        },
    }
}

pub fn run_socket_server(mgr: Arc<Mutex<DeviceManager>>) {
    let sock_path = get_socket_path();
    if sock_path.exists() {
        let _ = fs::remove_file(&sock_path);
    }

    let listener = match UnixListener::bind(&sock_path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Impossibile creare socket IPC {sock_path:?}: {e}");
            return;
        }
    };

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mgr_clone = Arc::clone(&mgr);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() && !line.trim().is_empty() {
                    if let Ok(req) = serde_json::from_str::<IpcRequest>(&line) {
                        let is_quit = matches!(req, IpcRequest::Quit);
                        let resp = {
                            let mut m = mgr_clone.lock().unwrap();
                            handle_request(req, &mut m)
                        };
                        let mut w = &stream;
                        if let Ok(resp_json) = serde_json::to_string(&resp) {
                            let _ = writeln!(w, "{resp_json}");
                            let _ = w.flush();
                        }
                        if is_quit {
                            let _ = fs::remove_file(get_socket_path());
                            std::process::exit(0);
                        }
                    }
                }
            });
        }
    });
}
