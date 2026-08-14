use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::Config;
use crate::net::{pick_ap, pick_share, wifi_supports_ap};
use crate::paths::{log_path, pid_path, run_dir, state_path};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HotspotState {
    #[serde(default)]
    pub running: bool,
    pub pid: Option<u32>,
    pub ap: Option<String>,
    pub share: Option<String>,
    pub share_kind: Option<String>,
    pub ssid: Option<String>,
    pub method: Option<String>,
    pub virt_ap: Option<bool>,
    pub started_at: Option<String>,
    pub log_file: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

fn run_cmd(args: &[&str]) -> Result<std::process::Output> {
    Command::new(args[0])
        .args(&args[1..])
        .output()
        .with_context(|| format!("failed to run {}", args[0]))
}

fn create_ap_bin() -> Result<String> {
    let output = Command::new("which").arg("create_ap").output()?;
    if !output.status.success() {
        bail!("create_ap not found (install linux-wifi-hotspot)");
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn pid_from_file() -> Option<u32> {
    let text = fs::read_to_string(pid_path()).ok()?;
    let pid: u32 = text.trim().parse().ok()?;
    if Path::new(&format!("/proc/{pid}")).exists() {
        Some(pid)
    } else {
        None
    }
}

fn load_state_file() -> HotspotState {
    fs::read_to_string(state_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_state(state: &HotspotState) -> Result<()> {
    let _ = run_dir();
    fs::write(state_path(), serde_json::to_string_pretty(state)? + "\n")?;
    Ok(())
}

pub fn list_running() -> String {
    let Ok(bin) = create_ap_bin() else {
        return String::new();
    };
    let output = Command::new(&bin).arg("--list-running").output();
    match output {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => String::new(),
    }
}

pub fn current_status() -> HotspotState {
    let mut saved = load_state_file();
    let pid = pid_from_file();
    let running_text = list_running();
    let ap = saved.ap.clone();
    let running = pid.is_some()
        || ap
            .as_ref()
            .map(|name| running_text.split_whitespace().any(|t| t == name))
            .unwrap_or(false);
    saved.running = running;
    saved.pid = pid.or(saved.pid.filter(|_| running));
    saved
}

pub fn tail_log(lines: usize) -> String {
    let Ok(text) = fs::read_to_string(log_path()) else {
        return String::new();
    };
    let all: Vec<&str> = text.lines().collect();
    all.iter()
        .rev()
        .take(lines)
        .cloned()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
}

fn iface_type(name: &str) -> Option<String> {
    let output = Command::new("iw")
        .args(["dev", name, "info"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.trim().strip_prefix("type ").map(|s| s.to_string()))
}

fn wait_for_pid(timeout: Duration) -> Option<u32> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Some(pid) = pid_from_file() {
            return Some(pid);
        }
        thread::sleep(Duration::from_millis(200));
    }
    None
}

fn wait_for_ap(name: &str, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if iface_type(name).as_deref() == Some("AP") {
            return true;
        }
        if let Ok(output) = Command::new("iw").arg("dev").output() {
            if String::from_utf8_lossy(&output.stdout).contains("type AP") {
                return true;
            }
        }
        if pid_from_file().is_none() {
            return false;
        }
        thread::sleep(Duration::from_millis(300));
    }
    false
}

fn start_failure(message: &str) -> String {
    let log = tail_log(40);
    if log.is_empty() {
        message.to_string()
    } else {
        format!("{message}\n--- log ---\n{log}")
    }
}

pub fn start(cfg: &Config, share_name: &str) -> Result<HotspotState> {
    if current_status().running {
        bail!("hotspot is already running");
    }
    let share = pick_share(share_name)?;
    let ap = pick_ap(&cfg.ap_interface)?;
    if share.ipv4.is_none() {
        bail!("{} has no IPv4 address", share.name);
    }
    if !wifi_supports_ap(&ap.name) {
        bail!("{} does not support AP mode", ap.name);
    }
    let same_radio = share.name == ap.name;
    if same_radio && share.kind != "wifi" {
        bail!("source and radio are the same but not WiFi");
    }

    cfg.validate()?;
    let _ = run_dir();
    let log_file = log_path();
    let pid_file = pid_path();
    fs::write(&log_file, "")?;
    let _ = fs::remove_file(&pid_file);

    let bin = create_ap_bin()?;
    let mut args: Vec<String> = vec![
        "--daemon".into(),
        "--pidfile".into(),
        pid_file.to_string_lossy().into(),
        "--logfile".into(),
        log_file.to_string_lossy().into(),
        "--freq-band".into(),
        cfg.band.clone(),
        "-c".into(),
        cfg.channel.to_string(),
        "-m".into(),
        cfg.method.clone(),
        "-w".into(),
        "2".into(),
    ];
    if !same_radio {
        args.push("--no-virt".into());
        let _ = Command::new("nmcli")
            .args(["device", "disconnect", &ap.name])
            .output();
    }
    if cfg.ieee80211n {
        args.push("--ieee80211n".into());
    }
    if cfg.hidden {
        args.push("--hidden".into());
    }
    if cfg.isolate_clients {
        args.push("--isolate-clients".into());
    }
    args.extend([
        ap.name.clone(),
        share.name.clone(),
        cfg.ssid.clone(),
        cfg.password.clone(),
    ]);

    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut cmd = vec![bin.as_str()];
    cmd.extend(arg_refs);
    let output = run_cmd(&cmd)?;
    if !output.status.success() {
        restore_wifi_to_nm(&ap.name);
        let detail = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let msg = if detail.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            detail.trim().to_string()
        };
        bail!(if msg.is_empty() {
            format!("create_ap failed with {}", output.status)
        } else {
            msg
        });
    }

    let Some(pid) = wait_for_pid(Duration::from_secs(12)) else {
        restore_wifi_to_nm(&ap.name);
        bail!("{}", start_failure("create_ap did not write a pid"));
    };
    if !wait_for_ap(&ap.name, Duration::from_secs(25)) {
        restore_wifi_to_nm(&ap.name);
        bail!(
            "{}",
            start_failure("radio did not enter AP mode; SSID is not broadcasting")
        );
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let state = HotspotState {
        running: true,
        pid: Some(pid),
        ap: Some(ap.name),
        share: Some(share.name.clone()),
        share_kind: Some(share.kind.clone()),
        ssid: Some(cfg.ssid.clone()),
        method: Some(cfg.method.clone()),
        virt_ap: Some(same_radio),
        started_at: Some(now.to_string()),
        log_file: Some(log_file.to_string_lossy().into()),
        error: None,
    };
    save_state(&state)?;
    Ok(current_status())
}

fn restore_wifi_to_nm(name: &str) {
    let _ = Command::new("iw")
        .args(["dev", name, "set", "type", "managed"])
        .output();
    if let Ok(bin) = create_ap_bin() {
        let _ = Command::new(&bin).arg("--fix-unmanaged").output();
    }
    let _ = Command::new("nmcli")
        .args(["device", "set", name, "managed", "yes"])
        .output();
}

pub fn stop() -> Result<()> {
    let bin = create_ap_bin()?;
    let saved = load_state_file();
    let ap_name = saved.ap.clone();
    let pid = pid_from_file();
    let mut targets = Vec::new();
    if let Some(pid) = pid {
        targets.push(pid.to_string());
    }
    if let Some(ap) = saved.ap.clone() {
        targets.push(ap);
    }
    if targets.is_empty() {
        let running = list_running();
        if let Some(first) = running.split_whitespace().next() {
            targets.push(first.to_string());
        }
    }

    let mut last_err = String::new();
    let mut ok = targets.is_empty();
    for target in &targets {
        let output = Command::new(&bin).args(["--stop", target]).output()?;
        if output.status.success() {
            ok = true;
            break;
        }
        last_err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if last_err.is_empty() {
            last_err = String::from_utf8_lossy(&output.stdout).trim().to_string();
        }
    }
    if let Some(name) = ap_name.as_deref().filter(|n| !n.is_empty()) {
        restore_wifi_to_nm(name);
    } else if let Ok(ap) = pick_ap("") {
        restore_wifi_to_nm(&ap.name);
    }
    if !ok && !last_err.is_empty() {
        bail!(last_err);
    }

    let _ = fs::remove_file(pid_path());
    let mut saved = saved;
    saved.running = false;
    saved.pid = None;
    save_state(&saved)?;
    Ok(())
}
