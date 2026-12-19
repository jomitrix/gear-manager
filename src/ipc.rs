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
        .set_read_timeout(Some(Duration::from_secs(5)))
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

fn normalize_hex(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.starts_with('#') {
        trimmed.to_uppercase()
    } else {
        format!("#{}", trimmed.to_uppercase())
    }
}

pub fn handle_request(req: IpcRequest, mgr: &mut DeviceManager) -> IpcResponse {
    match req {
        IpcRequest::Status => IpcResponse {
            success: true,
            message: "Stato periferiche aggiornato".into(),
            summary: Some(mgr.get_summary()),
            config: None,
        },
        IpcRequest::GetConfig => IpcResponse {
            success: true,
            message: "Configurazione corrente".into(),
            summary: Some(mgr.get_summary()),
            config: Some(mgr.config.clone()),
        },
        IpcRequest::Battery { json: _ } => {
            mgr.refresh_all();
            IpcResponse {
                success: true,
                message: mgr.get_summary().tray_text,
                summary: Some(mgr.get_summary()),
                config: None,
            }
        }
        IpcRequest::List => {
            mgr.refresh_all();
            IpcResponse {
                success: true,
                message: "Elenco periferiche".into(),
                summary: Some(mgr.get_summary()),
                config: None,
            }
        }
        IpcRequest::Manage { device_id, state } => {
            let ok = mgr.set_managed(&device_id, state);
            IpcResponse {
                success: ok,
                message: format!(
                    "Monitoraggio {device_id}: {}",
                    if state { "attivo" } else { "disattivato" }
                ),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::KeyboardEffect {
            effect,
            color,
            reactive_color,
            reactive_duration_ms,
            reactive_fade_in_ms,
            reactive_fade_out_ms,
            brightness,
            reactive_brightness,
            speed,
            direction,
        } => {
            if let Some(c) = color {
                mgr.config.g515.color = normalize_hex(&c);
            }
            if let Some(rc) = reactive_color {
                mgr.config.g515.reactive_color = normalize_hex(&rc);
            }
            if let Some(dur) = reactive_duration_ms {
                mgr.config.g515.reactive_duration_ms = dur.clamp(0, 10000);
            }
            if let Some(fi) = reactive_fade_in_ms {
                mgr.config.g515.reactive_fade_in_ms = fi.clamp(0, 3000);
            }
            if let Some(fo) = reactive_fade_out_ms {
                mgr.config.g515.reactive_fade_out_ms = fo.clamp(0, 5000);
            }
            if let Some(b) = brightness {
                mgr.config.g515.brightness = b.min(100);
            }
            if let Some(rb) = reactive_brightness {
                mgr.config.g515.reactive_brightness = rb.clamp(1, 100);
            }
            if let Some(s) = speed {
                mgr.config.g515.speed = s.clamp(1, 10);
            }
            if let Some(d) = direction {
                mgr.config.g515.direction = d;
            }
            mgr.config.g515.effect = effect.clone();
            mgr.config.active_profile = None;
            save_config(&mgr.config);

            let ok = mgr.apply_saved_keyboard_settings();
            IpcResponse {
                success: ok,
                message: if ok {
                    format!("Effetto G515 impostato su '{effect}'")
                } else {
                    format!("Impossibile applicare l'effetto '{effect}' alla tastiera G515")
                },
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::KeyboardColor { color, brightness } => {
            mgr.config.g515.effect = "static".into();
            mgr.config.g515.color = normalize_hex(&color);
            if let Some(b) = brightness {
                mgr.config.g515.brightness = b.min(100);
            }
            mgr.config.active_profile = None;
            save_config(&mgr.config);
            let ok = mgr.apply_saved_keyboard_settings();
            IpcResponse {
                success: ok,
                message: format!("Colore G515 impostato su '{}'", mgr.config.g515.color),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::KeyboardBrightness { level } => {
            mgr.config.g515.brightness = level.min(100);
            mgr.config.active_profile = None;
            save_config(&mgr.config);
            let ok = mgr.apply_saved_keyboard_settings();
            IpcResponse {
                success: ok,
                message: format!("Luminosità G515 impostata a {}%", mgr.config.g515.brightness),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::KeyboardOff => {
            mgr.config.g515.effect = "off".into();
            mgr.config.g515.brightness = 0;
            mgr.config.active_profile = None;
            save_config(&mgr.config);
            let ok = mgr.g515.apply_off();
            IpcResponse {
                success: ok,
                message: "LED tastiera G515 spenti".into(),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::MouseDpi { dpi } => {
            mgr.config.deathadder.dpi = dpi;
            mgr.config.active_profile = None;
            save_config(&mgr.config);
            let ok = mgr.deathadder.set_dpi(dpi);
            IpcResponse {
                success: ok,
                message: format!("DPI DeathAdder V3 impostati a {dpi}"),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::MousePollRate { rate } => {
            mgr.config.deathadder.poll_rate = rate;
            mgr.config.active_profile = None;
            save_config(&mgr.config);
            let ok = mgr.deathadder.set_poll_rate(rate);
            IpcResponse {
                success: ok,
                message: format!("Polling rate DeathAdder V3 impostato a {rate} Hz"),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::UpdateGeneral {
            poll_interval_sec,
            autostart,
            low_battery_notify,
            low_battery_threshold,
        } => {
            if let Some(p) = poll_interval_sec {
                mgr.config.general.poll_interval_sec = p.clamp(2, 300);
            }
            if let Some(a) = autostart {
                mgr.config.general.autostart = a;
            }
            let mut reset_alerts = false;
            if let Some(n) = low_battery_notify {
                mgr.config.general.low_battery_notify = n;
                reset_alerts = true;
            }
            if let Some(th) = low_battery_threshold {
                mgr.config.general.low_battery_threshold = th.clamp(5, 50);
                reset_alerts = true;
            }
            let ok = save_config(&mgr.config);
            if reset_alerts {
                mgr.reset_low_battery_alerts();
                mgr.check_low_battery_notifications();
            }
            IpcResponse {
                success: ok,
                message: "Impostazioni generali salvate".into(),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::ApplyProfile { name } => match mgr.apply_profile(&name) {
            Ok(applied) => IpcResponse {
                success: true,
                message: format!("Profilo '{applied}' applicato"),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            },
            Err(e) => IpcResponse {
                success: false,
                message: e,
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            },
        },
        IpcRequest::SaveProfile { name } => match mgr.save_profile(&name) {
            Ok(saved) => IpcResponse {
                success: true,
                message: format!("Profilo '{saved}' salvato"),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            },
            Err(e) => IpcResponse {
                success: false,
                message: e,
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            },
        },
        IpcRequest::DeleteProfile { name } => match mgr.delete_profile(&name) {
            Ok(deleted) => IpcResponse {
                success: true,
                message: format!("Profilo '{deleted}' eliminato"),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            },
            Err(e) => IpcResponse {
                success: false,
                message: e,
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            },
        },
        IpcRequest::ReloadConfig => {
            mgr.config = crate::config::load_config();
            mgr.apply_saved_settings();
            IpcResponse {
                success: true,
                message: "Configurazione ricaricata e impostazioni applicate".into(),
                summary: Some(mgr.get_summary()),
                config: Some(mgr.config.clone()),
            }
        }
        IpcRequest::OpenGui => {
            let _ = Command::new("gear-gui").spawn();
            IpcResponse {
                success: true,
                message: "Pannello di controllo avviato".into(),
                summary: None,
                config: None,
            }
        }
        IpcRequest::Refresh => {
            mgr.refresh_all();
            mgr.check_low_battery_notifications();
            IpcResponse {
                success: true,
                message: "Periferiche aggiornate".into(),
                summary: Some(mgr.get_summary()),
                config: None,
            }
        }
        IpcRequest::Quit => IpcResponse {
            success: true,
            message: "Arresto demone".into(),
            summary: None,
            config: None,
        },
    }
}

pub fn run_socket_server(
    mgr: Arc<Mutex<DeviceManager>>,
    on_update: Option<Arc<dyn Fn() + Send + Sync>>,
) {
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
            let on_update_clone = on_update.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() && !line.trim().is_empty() {
                    let mut w = &stream;
                    match serde_json::from_str::<IpcRequest>(&line) {
                        Ok(req) => {
                            let is_quit = matches!(req, IpcRequest::Quit);
                            let should_notify_tray = !matches!(
                                req,
                                IpcRequest::Status
                                    | IpcRequest::GetConfig
                                    | IpcRequest::OpenGui
                                    | IpcRequest::Quit
                            );
                            let resp = {
                                let mut m = mgr_clone.lock().unwrap();
                                handle_request(req, &mut m)
                            };
                            if let Ok(resp_json) = serde_json::to_string(&resp) {
                                let _ = writeln!(w, "{resp_json}");
                                let _ = w.flush();
                            }
                            if is_quit {
                                let _ = fs::remove_file(get_socket_path());
                                std::process::exit(0);
                            }
                            if should_notify_tray {
                                if let Some(ref cb) = on_update_clone {
                                    cb();
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!(
                                "⚠️ [IPC] Richiesta JSON non valida: {e} (payload: {})",
                                line.trim()
                            );
                            let err_resp = IpcResponse {
                                success: false,
                                message: format!("Richiesta IPC non valida: {e}"),
                                summary: None,
                                config: None,
                            };
                            if let Ok(resp_json) = serde_json::to_string(&err_resp) {
                                let _ = writeln!(w, "{resp_json}");
                                let _ = w.flush();
                            }
                        }
                    }
                }
            });
        }
    });
}
