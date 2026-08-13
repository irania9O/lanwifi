use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::time::Instant;

const SPARK_LEN: usize = 48;

#[derive(Clone, Copy, Default)]
struct Sample {
    rx: u64,
    tx: u64,
    at: Option<Instant>,
}

#[derive(Debug, Clone)]
pub struct IfaceUsage {
    pub name: String,
    pub role: String,
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub rx_session: u64,
    pub tx_session: u64,
}

#[derive(Default)]
pub struct UsageTracker {
    last: HashMap<String, Sample>,
    baseline: HashMap<String, Sample>,
    pub spark: VecDeque<u64>,
    pub ifaces: Vec<IfaceUsage>,
}

impl UsageTracker {
    pub fn reset_session(&mut self) {
        self.baseline.clear();
        self.spark.clear();
        for (name, sample) in &self.last {
            self.baseline.insert(name.clone(), *sample);
        }
    }

    pub fn poll(&mut self, targets: &[(String, String)]) {
        self.ifaces.clear();
        let mut combined = 0.0_f64;
        for (name, role) in targets {
            let Some((rx, tx)) = read_bytes(name) else {
                continue;
            };
            let now = Instant::now();
            let prev = self.last.get(name).copied().unwrap_or_default();
            let (rx_bps, tx_bps) = if let Some(at) = prev.at {
                let dt = now.duration_since(at).as_secs_f64().max(0.05);
                (
                    rx.saturating_sub(prev.rx) as f64 / dt,
                    tx.saturating_sub(prev.tx) as f64 / dt,
                )
            } else {
                (0.0, 0.0)
            };
            self.last.insert(
                name.clone(),
                Sample {
                    rx,
                    tx,
                    at: Some(now),
                },
            );
            if !self.baseline.contains_key(name) {
                self.baseline.insert(
                    name.clone(),
                    Sample {
                        rx,
                        tx,
                        at: Some(now),
                    },
                );
            }
            let base = self.baseline.get(name).copied().unwrap_or_default();
            self.ifaces.push(IfaceUsage {
                name: name.clone(),
                role: role.clone(),
                rx_bps,
                tx_bps,
                rx_session: rx.saturating_sub(base.rx),
                tx_session: tx.saturating_sub(base.tx),
            });
            combined += rx_bps + tx_bps;
        }
        self.spark.push_back(combined.max(0.0) as u64);
        while self.spark.len() > SPARK_LEN {
            self.spark.pop_front();
        }
    }
}

fn read_bytes(name: &str) -> Option<(u64, u64)> {
    let dir = Path::new("/sys/class/net").join(name).join("statistics");
    let rx = fs::read_to_string(dir.join("rx_bytes"))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let tx = fs::read_to_string(dir.join("tx_bytes"))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Some((rx, tx))
}

pub fn fmt_bps(bytes_per_sec: f64) -> String {
    let bits = bytes_per_sec * 8.0;
    if bits < 1_000.0 {
        format!("{bits:.0} bps")
    } else if bits < 1_000_000.0 {
        format!("{:.1} Kbps", bits / 1_000.0)
    } else if bits < 1_000_000_000.0 {
        format!("{:.2} Mbps", bits / 1_000_000.0)
    } else {
        format!("{:.2} Gbps", bits / 1_000_000_000.0)
    }
}

pub fn fmt_bytes(n: u64) -> String {
    const K: f64 = 1024.0;
    let n = n as f64;
    if n < K {
        format!("{n:.0} B")
    } else if n < K * K {
        format!("{:.1} KB", n / K)
    } else if n < K * K * K {
        format!("{:.2} MB", n / (K * K))
    } else {
        format!("{:.2} GB", n / (K * K * K))
    }
}
