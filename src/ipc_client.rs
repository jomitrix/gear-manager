use crate::models::{IpcRequest, IpcResponse};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SYSTEMD_UNIT_NAME: &str = "gear-daemon.service";

const AUTOSTART_DESKTOP_CONTENT: &str = "[Desktop Entry]
Type=Application
Name=Gear Manager
GenericName=Unified Desk Setup Manager
Comment=Gestione unificata periferiche (Logitech G515, Razer DeathAdder V3, Razer BlackShark V2)
Exec=gear-daemon
Icon=gear-manager
Terminal=false
Categories=Utility;Settings;HardwareSettings;
X-GNOME-Autostart-enabled=true
";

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

#[allow(dead_code)]
pub fn is_daemon_running() -> bool {
    let sock_path = get_socket_path();
    if !sock_path.exists() {
        return false;
    }
    UnixStream::connect(&sock_path).is_ok()
}

#[allow(dead_code)]
fn get_autostart_file() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join(".config/autostart/gear-manager.desktop"))
}

#[allow(dead_code)]
pub fn has_systemd_user_unit() -> bool {
    let home_unit = std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join(".config/systemd/user/gear-daemon.service"));

    let unit_exists = home_unit.as_ref().map(|p| p.exists()).unwrap_or(false)
        || Path::new("/usr/lib/systemd/user/gear-daemon.service").exists()
        || Path::new("/etc/systemd/user/gear-daemon.service").exists();

    if !unit_exists {
        return false;
    }

    Command::new("systemctl")
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[allow(dead_code)]
pub fn is_autostart_enabled() -> bool {
    if has_systemd_user_unit() {
        if let Ok(status) = Command::new("systemctl")
            .args(["--user", "is-enabled", SYSTEMD_UNIT_NAME])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            if status.success() {
                return true;
            }
        }
    }
    get_autostart_file().map(|p| p.exists()).unwrap_or(false)
}

#[allow(dead_code)]
pub fn set_autostart_enabled(enabled: bool) -> bool {
    if has_systemd_user_unit() {
        let action = if enabled { "enable" } else { "disable" };
        if let Ok(status) = Command::new("systemctl")
            .args(["--user", action, SYSTEMD_UNIT_NAME])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            // Clean up legacy XDG autostart when managed by systemd --user
            if let Some(p) = get_autostart_file() {
                if p.exists() {
                    let _ = fs::remove_file(p);
                }
            }
            if status.success() {
                return true;
            }
        }
    }

    let Some(path) = get_autostart_file() else {
        return false;
    };
    if enabled {
        if let Some(parent) = path.parent() {
            if fs::create_dir_all(parent).is_err() {
                return false;
            }
        }
        fs::write(path, AUTOSTART_DESKTOP_CONTENT).is_ok()
    } else if path.exists() {
        fs::remove_file(path).is_ok()
    } else {
        true
    }
}

#[allow(dead_code)]
fn find_daemon_command() -> Option<(PathBuf, Vec<&'static str>)> {
    // 1. Sibling binary in same directory as gear-gui (works for both /usr/bin and target/release!)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let daemon = dir.join("gear-daemon");
            if daemon.exists() {
                return Some((daemon, vec![]));
            }
            let mgr = dir.join("gear-manager");
            if mgr.exists() {
                return Some((mgr, vec!["daemon"]));
            }
        }
    }
    // 2. System PATH fallback
    for p in ["/usr/bin/gear-daemon", "/usr/local/bin/gear-daemon"] {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some((pb, vec![]));
        }
    }
    for p in ["/usr/bin/gear-manager", "/usr/local/bin/gear-manager"] {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some((pb, vec!["daemon"]));
        }
    }
    None
}

#[allow(dead_code)]
pub fn ensure_daemon_running(wait_ms: u64) -> bool {
    if is_daemon_running() {
        return true;
    }

    let mut started = false;
    if has_systemd_user_unit() {
        if let Ok(st) = Command::new("systemctl")
            .args(["--user", "start", SYSTEMD_UNIT_NAME])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            started = st.success();
        }
    }

    if !started {
        if let Some((bin, args)) = find_daemon_command() {
            let _ = Command::new(bin)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        } else {
            return false;
        }
    }

    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    while Instant::now() < deadline {
        if is_daemon_running() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    is_daemon_running()
}
