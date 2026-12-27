use crate::devices::per_key_effects::is_per_key_effect;
use crate::devices::DeviceManager;
use crate::ipc::{handle_request, send_request};
use crate::models::{IpcRequest, IpcResponse, SystemSummary};
use std::process::Command;

pub fn print_status_summary(summary: &SystemSummary) {
    println!("==================================================================");
    println!("  ⚡ Gear Manager — Stato Periferiche (Mouse, Tastiera, Cuffie)");
    println!("==================================================================");

    for (i, dev) in summary.devices.iter().enumerate() {
        let managed_str = if dev.is_managed {
            "✅ Gestito"
        } else {
            "⚪ Disattivato dall'utente"
        };
        let online_str = if dev.is_online {
            "🟢 Online"
        } else if dev.is_connected {
            "⚪ Standby / Spento"
        } else {
            "🔴 Disconnesso"
        };

        println!("\n{} Periferica #{}: {}", dev.icon, i + 1, dev.name);
        println!("  • Tipo:             {}", dev.device_type);
        println!("  • Stato:            {online_str}");
        println!("  • Connessione:      {}", dev.connection_info);
        println!("  • Batteria:         {}", dev.battery.display_text());
        println!("  • Monitoraggio:     {managed_str}");
        if let Some(ref extra) = dev.extra_info {
            println!("  • Info extra:       {extra}");
        }
    }
    println!("\n==================================================================");
}

pub fn execute_request(req: IpcRequest) -> IpcResponse {
    // 1. Try sending to daemon via socket
    if let Ok(resp) = send_request(&req) {
        return resp;
    }

    // 2. If a per-key effect or profile is requested and daemon is not running, start gear-daemon
    //    in the background so the per-key reactive loop stays alive after gear-ctl exits.
    let needs_daemon = match &req {
        IpcRequest::KeyboardEffect { effect, .. } => is_per_key_effect(effect),
        IpcRequest::ApplyProfile { .. } => true,
        _ => false,
    };

    if needs_daemon {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(&exe)
                .arg("daemon")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();

            for _ in 0..25 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if let Ok(resp) = send_request(&req) {
                    return resp;
                }
            }
        }
    }

    // 3. Fallback: run locally directly on hardware
    let mut mgr = DeviceManager::new();
    handle_request(req, &mut mgr)
}

pub fn run_cli(args: &[String]) {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help();
        return;
    }

    let cmd = args[0].as_str();
    match cmd {
        "status" => {
            let resp = execute_request(IpcRequest::Status);
            if let Some(summary) = resp.summary {
                print_status_summary(&summary);
            } else {
                println!("{}", resp.message);
            }
        }
        "battery" => {
            let is_json = args.iter().any(|a| a == "--json");
            let resp = execute_request(IpcRequest::Battery { json: is_json });
            if is_json {
                if let Some(summary) = resp.summary {
                    if let Ok(j) = serde_json::to_string_pretty(&summary) {
                        println!("{j}");
                        return;
                    }
                }
            }
            println!("{}", resp.message);
        }
        "list" => {
            let resp = execute_request(IpcRequest::List);
            if let Some(summary) = resp.summary {
                println!("Periferiche rilevate:");
                for d in summary.devices {
                    let m_mark = if d.is_managed { "[X]" } else { "[ ]" };
                    println!("  {m_mark} {} {:<18} - {} ({})", d.icon, d.id, d.name, d.connection_info);
                }
                println!("\nPer attivare/disattivare il monitoraggio: gear-ctl manage <id> on|off");
            }
        }
        "manage" => {
            if args.len() < 3 {
                eprintln!("Uso: gear-ctl manage <device_id> on|off");
                return;
            }
            let dev_id = args[1].clone();
            let state = matches!(args[2].to_lowercase().as_str(), "on" | "1" | "true" | "attiva");
            let resp = execute_request(IpcRequest::Manage { device_id: dev_id, state });
            println!("{}", resp.message);
        }
        "keyboard" => {
            handle_keyboard_subcmd(&args[1..]);
        }
        "mouse" => {
            handle_mouse_subcmd(&args[1..]);
        }
        "profile" | "profiles" => {
            handle_profile_subcmd(&args[1..]);
        }
        "reload" => {
            let resp = execute_request(IpcRequest::ReloadConfig);
            println!("{}", resp.message);
        }
        "permissions" => {
            handle_permissions(&args[1..]);
        }
        // Direct shortcuts for keyboard
        "color" => {
            let mut sub = vec!["color".to_string()];
            sub.extend_from_slice(&args[1..]);
            handle_keyboard_subcmd(&sub);
        }
        "brightness" => {
            let mut sub = vec!["brightness".to_string()];
            sub.extend_from_slice(&args[1..]);
            handle_keyboard_subcmd(&sub);
        }
        "off" => {
            handle_keyboard_subcmd(&["off".to_string()]);
        }
        _ => {
            eprintln!("Comando sconosciuto: {cmd}");
            print_help();
        }
    }
}

fn handle_profile_subcmd(args: &[String]) {
    if args.is_empty() || args[0] == "list" {
        let resp = execute_request(IpcRequest::GetConfig);
        if let Some(cfg) = resp.config {
            println!("🎨 Profili configurati:");
            for p in &cfg.profiles {
                let mark = if cfg.active_profile.as_deref() == Some(p.name.as_str()) {
                    "✓"
                } else {
                    " "
                };
                println!(
                    "  [{mark}] {}  —  G515: {} ({}, {}%) | Mouse: {} DPI @ {} Hz",
                    p.name, p.g515.effect, p.g515.color, p.g515.brightness, p.deathadder.dpi, p.deathadder.poll_rate
                );
            }
            println!("\nUso: gear-ctl profile [list|apply <nome>|save <nome>|delete <nome>]");
        } else {
            println!("{}", resp.message);
        }
        return;
    }

    let action = args[0].as_str();
    let name = args[1..].join(" ").trim().to_string();
    match action {
        "apply" | "load" | "use" => {
            if name.is_empty() {
                eprintln!("Uso: gear-ctl profile apply <nome>");
                return;
            }
            let resp = execute_request(IpcRequest::ApplyProfile { name });
            println!("🎨 {}", resp.message);
        }
        "save" | "add" => {
            if name.is_empty() {
                eprintln!("Uso: gear-ctl profile save <nome>");
                return;
            }
            let resp = execute_request(IpcRequest::SaveProfile { name });
            println!("💾 {}", resp.message);
        }
        "delete" | "rm" | "remove" => {
            if name.is_empty() {
                eprintln!("Uso: gear-ctl profile delete <nome>");
                return;
            }
            let resp = execute_request(IpcRequest::DeleteProfile { name });
            println!("🗑️ {}", resp.message);
        }
        _ => {
            // Allow shorthand: `gear-ctl profile "<nome>"` -> apply
            let full_name = args.join(" ");
            let resp = execute_request(IpcRequest::ApplyProfile { name: full_name });
            println!("🎨 {}", resp.message);
        }
    }
}

fn handle_keyboard_subcmd(args: &[String]) {
    if args.is_empty() {
        eprintln!("Uso: gear-ctl keyboard [color|brightness|effect|off] ...");
        return;
    }

    match args[0].as_str() {
        "color" => {
            if args.len() < 2 {
                eprintln!("Uso: gear-ctl keyboard color <#HEX> [-b luminosità]");
                return;
            }
            let color = args[1].clone();
            let mut bri = None;
            let mut i = 2;
            while i < args.len() {
                if args[i] == "-b" || args[i] == "--brightness" {
                    if i + 1 < args.len() {
                        bri = args[i + 1].parse::<u8>().ok();
                        i += 1;
                    }
                }
                i += 1;
            }
            let resp = execute_request(IpcRequest::KeyboardColor { color, brightness: bri });
            println!("✨ {}", resp.message);
        }
        "brightness" => {
            if args.len() < 2 {
                eprintln!("Uso: gear-ctl keyboard brightness <0-100>");
                return;
            }
            if let Ok(lvl) = args[1].parse::<u8>() {
                let resp = execute_request(IpcRequest::KeyboardBrightness { level: lvl });
                println!("💡 {}", resp.message);
            }
        }
        "effect" => {
            if args.len() < 2 {
                eprintln!("Uso: gear-ctl keyboard effect <static|reactive|reactive_rainbow|ripple|heatmap|breathe|cycle|wave|off> [opzioni]");
                eprintln!("  Opzioni per-tasto: -c <colore_base> -r <colore_tocco> --fade-in <ms> --duration <ms> --fade-out <ms> -rb <lum_tocco>");
                eprintln!("  Opzioni generali:  -b <luminosità_base> -s <velocità 1-10> -d <direzione>");
                return;
            }
            let effect = args[1].clone();
            let mut color = None;
            let mut reactive_color = None;
            let mut reactive_duration_ms = None;
            let mut reactive_fade_in_ms = None;
            let mut reactive_fade_out_ms = None;
            let mut bri = None;
            let mut react_bri = None;
            let mut spd = None;
            let mut dir = None;

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "-c" | "--color" if i + 1 < args.len() => {
                        color = Some(args[i + 1].clone());
                        i += 1;
                    }
                    "-r" | "--reactive-color" | "--react" if i + 1 < args.len() => {
                        reactive_color = Some(args[i + 1].clone());
                        i += 1;
                    }
                    "--duration" | "--hold" | "-t" | "--time" if i + 1 < args.len() => {
                        reactive_duration_ms = args[i + 1].parse::<u64>().ok();
                        i += 1;
                    }
                    "--fade-in" | "--fi" if i + 1 < args.len() => {
                        reactive_fade_in_ms = args[i + 1].parse::<u64>().ok();
                        i += 1;
                    }
                    "--fade-out" | "--fo" if i + 1 < args.len() => {
                        reactive_fade_out_ms = args[i + 1].parse::<u64>().ok();
                        i += 1;
                    }
                    "-b" | "--brightness" if i + 1 < args.len() => {
                        bri = args[i + 1].parse::<u8>().ok();
                        i += 1;
                    }
                    "-rb" | "--reactive-brightness" if i + 1 < args.len() => {
                        react_bri = args[i + 1].parse::<u8>().ok();
                        i += 1;
                    }
                    "-s" | "--speed" if i + 1 < args.len() => {
                        spd = args[i + 1].parse::<u8>().ok();
                        i += 1;
                    }
                    "-d" | "--direction" if i + 1 < args.len() => {
                        if let Ok(ms) = args[i + 1].parse::<u64>() {
                            reactive_duration_ms = Some(ms);
                        } else {
                            dir = Some(args[i + 1].clone());
                        }
                        i += 1;
                    }
                    _ => {}
                }
                i += 1;
            }

            let resp = execute_request(IpcRequest::KeyboardEffect {
                effect,
                color,
                reactive_color,
                reactive_duration_ms,
                reactive_fade_in_ms,
                reactive_fade_out_ms,
                brightness: bri,
                reactive_brightness: react_bri,
                speed: spd,
                direction: dir,
            });
            println!("✨ {}", resp.message);
        }
        "off" => {
            let resp = execute_request(IpcRequest::KeyboardOff);
            println!("🌑 {}", resp.message);
        }
        _ => {
            eprintln!("Azione tastiera non valida: {}", args[0]);
        }
    }
}

fn handle_mouse_subcmd(args: &[String]) {
    if args.is_empty() {
        eprintln!("Uso: gear-ctl mouse [dpi|pollrate] <valore> oppure gear-ctl mouse --dpi <val>");
        return;
    }

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "dpi" | "--dpi" if i + 1 < args.len() => {
                if let Ok(dpi) = args[i + 1].parse::<u32>() {
                    let resp = execute_request(IpcRequest::MouseDpi { dpi });
                    println!("🎯 {}", resp.message);
                }
                return;
            }
            "pollrate" | "poll" | "--poll" if i + 1 < args.len() => {
                if let Ok(rate) = args[i + 1].parse::<u32>() {
                    let resp = execute_request(IpcRequest::MousePollRate { rate });
                    println!("⚡ {}", resp.message);
                }
                return;
            }
            _ => {}
        }
        i += 1;
    }
}

fn handle_permissions(args: &[String]) {
    if args.iter().any(|a| a == "--install") {
        println!("Installazione regole udev in corso...");
        let paths = [
            "/usr/lib/udev/rules.d/70-gear-manager.rules",
            "70-gear-manager.rules",
        ];
        let mut found = None;
        for p in paths {
            if std::path::Path::new(p).exists() {
                found = Some(p);
                break;
            }
        }
        let src = found.unwrap_or("70-gear-manager.rules");
        let dest = "/etc/udev/rules.d/70-gear-manager.rules";
        let status = Command::new("sudo")
            .args(["cp", src, dest])
            .status()
            .or_else(|_| Command::new("pkexec").args(["cp", src, dest]).status());

        if let Ok(s) = status {
            if s.success() {
                let _ = Command::new("sudo").args(["udevadm", "control", "--reload-rules"]).status();
                let _ = Command::new("sudo").args(["udevadm", "trigger"]).status();
                println!("✅ Regole udev installate e attivate con successo!");
                return;
            }
        }
        eprintln!("❌ Errore durante l'installazione delle regole udev (richiesto sudo o pkexec).");
    } else {
        println!("Per installare le regole udev: gear-ctl permissions --install");
    }
}

fn print_help() {
    println!("⚡ gear-ctl {} — Gestore unificato periferiche", env!("CARGO_PKG_VERSION"));
    println!("Comandi:");
    println!("  status                      Mostra lo stato di tutte le periferiche");
    println!("  battery [--json]            Mostra la batteria di mouse, tastiera e cuffie");
    println!("  list                        Elenco delle periferiche gestibili");
    println!("  manage <id> <on|off>        Attiva/disattiva periferica");
    println!("  profile [list|apply|save|delete] <nome>");
    println!("                              Gestisce e applica i profili rapidi");
    println!("  keyboard effect <nome> ...  Effetti: static, reactive, reactive_rainbow, ripple,");
    println!("                              heatmap, breathe, cycle, wave, off");
    println!("  keyboard color <#HEX>       Imposta colore statico G515");
    println!("  keyboard brightness <0-100> Imposta luminosità base G515");
    println!("  keyboard off                Spegni LED tastiera G515");
    println!("  mouse dpi <val>             Imposta DPI Razer DeathAdder V3");
    println!("  mouse pollrate <val>        Imposta polling rate (125, 500, 1000 Hz)");
    println!("  reload                      Ricarica configurazione e riapplica impostazioni");
    println!("  permissions [--install]     Installa regole udev");
}
