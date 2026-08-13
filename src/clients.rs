use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

#[derive(Clone, Copy, Default)]
struct Sample {
    rx: u64,
    tx: u64,
    at: Option<Instant>,
}

#[derive(Debug, Clone)]
pub struct Station {
    pub mac: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub signal: Option<i32>,
    pub connected_secs: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct ClientUsage {
    pub mac: String,
    pub ip: String,
    pub hostname: String,
    pub down_bps: f64,
    pub up_bps: f64,
    pub down_total: u64,
    pub up_total: u64,
    pub signal: Option<i32>,
    pub connected_secs: Option<u64>,
}

impl ClientUsage {
    pub fn label(&self) -> String {
        if !self.hostname.is_empty() && self.hostname != "*" {
            self.hostname.clone()
        } else if !self.ip.is_empty() && self.ip != "*" {
            self.ip.clone()
        } else {
            short_mac(&self.mac)
        }
    }
}

#[derive(Default)]
pub struct ClientTracker {
    last: HashMap<String, Sample>,
    pub clients: Vec<ClientUsage>,
}

impl ClientTracker {
    pub fn reset(&mut self) {
        self.last.clear();
        self.clients.clear();
    }

    pub fn poll(&mut self, ap: Option<&str>, pid: Option<u32>) {
        self.clients.clear();
        let Some(ap) = ap else {
            return;
        };
        let stations = station_dump(ap);
        if stations.is_empty() {
            return;
        }
        let leases = load_leases(pid, ap);
        let neigh = load_neigh(ap);
        let now = Instant::now();

        let mut rows = Vec::new();
        for sta in stations {
            let prev = self.last.get(&sta.mac).copied().unwrap_or_default();
            let (up_bps, down_bps) = if let Some(at) = prev.at {
                let dt = now.duration_since(at).as_secs_f64().max(0.05);
                (
                    sta.rx_bytes.saturating_sub(prev.rx) as f64 / dt,
                    sta.tx_bytes.saturating_sub(prev.tx) as f64 / dt,
                )
            } else {
                (0.0, 0.0)
            };
            self.last.insert(
                sta.mac.clone(),
                Sample {
                    rx: sta.rx_bytes,
                    tx: sta.tx_bytes,
                    at: Some(now),
                },
            );
            let ident = leases
                .get(&sta.mac)
                .cloned()
                .or_else(|| neigh.get(&sta.mac).map(|ip| (ip.clone(), String::new())))
                .unwrap_or_else(|| ("*".into(), "*".into()));
            rows.push(ClientUsage {
                mac: sta.mac,
                ip: ident.0,
                hostname: ident.1,
                down_bps,
                up_bps,
                down_total: sta.tx_bytes,
                up_total: sta.rx_bytes,
                signal: sta.signal,
                connected_secs: sta.connected_secs,
            });
        }
        rows.sort_by(|a, b| {
            (b.down_bps + b.up_bps)
                .partial_cmp(&(a.down_bps + a.up_bps))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        self.last
            .retain(|mac, _| rows.iter().any(|c| &c.mac == mac));
        self.clients = rows;
    }
}

fn station_dump(ap: &str) -> Vec<Station> {
    let output = Command::new("iw")
        .args(["dev", ap, "station", "dump"])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    parse_station_dump(&String::from_utf8_lossy(&output.stdout))
}

fn parse_station_dump(text: &str) -> Vec<Station> {
    let mut stations = Vec::new();
    let mut current: Option<Station> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Station ") {
            if let Some(sta) = current.take() {
                stations.push(sta);
            }
            let mac = rest
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            current = Some(Station {
                mac,
                rx_bytes: 0,
                tx_bytes: 0,
                signal: None,
                connected_secs: None,
            });
            continue;
        }
        let Some(sta) = current.as_mut() else {
            continue;
        };
        if let Some(value) = kv(trimmed, "rx bytes:") {
            sta.rx_bytes = value.parse().unwrap_or(0);
        } else if let Some(value) = kv(trimmed, "tx bytes:") {
            sta.tx_bytes = value.parse().unwrap_or(0);
        } else if let Some(value) = kv(trimmed, "signal:") {
            sta.signal = value.split_whitespace().next().and_then(|s| s.parse().ok());
        } else if let Some(value) = kv(trimmed, "connected time:") {
            sta.connected_secs = value.split_whitespace().next().and_then(|s| s.parse().ok());
        }
    }
    if let Some(sta) = current {
        stations.push(sta);
    }
    stations
}

fn kv<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.strip_prefix(key).map(str::trim)
}

fn load_leases(pid: Option<u32>, ap: &str) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    let Some(dir) = find_confdir(pid, ap) else {
        return map;
    };
    let Ok(text) = fs::read_to_string(dir.join("dnsmasq.leases")) else {
        return map;
    };
    // expiry mac ip hostname clientid
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let mac = cols[1].to_ascii_lowercase();
        let ip = cols[2].to_string();
        let host = cols[3].to_string();
        map.insert(mac, (ip, host));
    }
    map
}

fn load_neigh(ap: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let output = Command::new("ip")
        .args(["neigh", "show", "dev", ap])
        .output();
    let Ok(output) = output else {
        return map;
    };
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        // 192.168.12.20 dev wlo1 lladdr aa:bb:cc:dd:ee:ff REACHABLE
        if cols.len() < 5 {
            continue;
        }
        let ip = cols[0];
        if let Some(idx) = cols.iter().position(|c| *c == "lladdr") {
            if let Some(mac) = cols.get(idx + 1) {
                map.insert(mac.to_ascii_lowercase(), ip.to_string());
            }
        }
    }
    map
}

fn find_confdir(pid: Option<u32>, ap: &str) -> Option<PathBuf> {
    let tmp = Path::new("/tmp");
    let entries = fs::read_dir(tmp).ok()?;
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("create_ap.") || !name.contains(".conf.") {
            continue;
        }
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let pid_text = fs::read_to_string(path.join("pid")).unwrap_or_default();
        let iface_text = fs::read_to_string(path.join("wifi_iface")).unwrap_or_default();
        let pid_ok = pid
            .map(|p| pid_text.trim() == p.to_string())
            .unwrap_or(false);
        let iface_ok = iface_text.trim() == ap;
        if pid_ok || iface_ok {
            found.push(path);
        }
    }
    found.into_iter().max_by_key(|p| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0)
    })
}

fn short_mac(mac: &str) -> String {
    let parts: Vec<&str> = mac.split(':').collect();
    if parts.len() >= 3 {
        parts[parts.len() - 3..].join(":")
    } else {
        mac.to_string()
    }
}

pub fn fmt_connected(secs: Option<u64>) -> String {
    let Some(secs) = secs else {
        return "-".into();
    };
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h{:02}m", secs / 3600, (secs % 3600) / 60)
    }
}
