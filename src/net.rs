use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct Iface {
    pub name: String,
    pub kind: String,
    pub ipv4: Option<String>,
    pub up: bool,
    pub gateway: Option<String>,
}

impl Iface {
    pub fn shareable(&self) -> bool {
        matches!(self.kind.as_str(), "ethernet" | "wifi" | "tun") && self.name != "lo"
    }

    pub fn label(&self) -> &'static str {
        match self.kind.as_str() {
            "ethernet" => "LAN",
            "wifi" => "WiFi",
            "tun" => "TUN",
            _ => "NET",
        }
    }
}

#[derive(Deserialize)]
struct IpObj {
    ifname: String,
    #[serde(default)]
    flags: Vec<String>,
    #[serde(default)]
    link_type: String,
    #[serde(default)]
    addr_info: Vec<AddrInfo>,
    #[serde(default)]
    gateway: Option<String>,
    #[serde(default)]
    dst: Option<String>,
    #[serde(default)]
    dev: Option<String>,
    #[serde(default)]
    metric: Option<u32>,
}

#[derive(Deserialize)]
struct AddrInfo {
    family: String,
    local: String,
    prefixlen: u32,
}

fn ip_json(args: &[&str]) -> Result<Vec<IpObj>> {
    let output = Command::new("ip")
        .args(args)
        .output()
        .context("failed to run ip")?;
    if !output.status.success() {
        bail!("ip {} failed", args.join(" "));
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    Ok(serde_json::from_str(&raw).unwrap_or_default())
}

fn is_wifi(name: &str) -> bool {
    Path::new("/sys/class/net")
        .join(name)
        .join("wireless")
        .exists()
}

fn iface_kind(name: &str, link_type: &str) -> String {
    if name == "lo" {
        return "loopback".into();
    }
    if is_wifi(name) {
        return "wifi".into();
    }
    if link_type == "tun"
        || name.starts_with("tun")
        || name.starts_with("tap")
        || name.starts_with("wg")
        || name.starts_with("throne")
    {
        return "tun".into();
    }
    if link_type == "ether" || link_type == "veth" {
        return "ethernet".into();
    }
    if link_type.is_empty() {
        "other".into()
    } else {
        link_type.into()
    }
}

pub fn list_interfaces() -> Result<Vec<Iface>> {
    let links = ip_json(&["-json", "link"])?;
    let addrs = ip_json(&["-json", "addr"])?;
    let gateways = gateways_by_dev()?;
    let mut out = Vec::new();
    for item in addrs {
        let link = links.iter().find(|l| l.ifname == item.ifname);
        let flags = link.map(|l| l.flags.as_slice()).unwrap_or(&item.flags);
        let link_type = link
            .map(|l| l.link_type.as_str())
            .unwrap_or(item.link_type.as_str());
        let ipv4 = item
            .addr_info
            .iter()
            .find(|a| a.family == "inet")
            .map(|a| format!("{}/{}", a.local, a.prefixlen));
        out.push(Iface {
            name: item.ifname.clone(),
            kind: iface_kind(&item.ifname, link_type),
            ipv4,
            up: flags.iter().any(|f| f == "UP"),
            gateway: gateways.get(&item.ifname).cloned(),
        });
    }
    Ok(out)
}

fn gateways_by_dev() -> Result<std::collections::HashMap<String, String>> {
    let mut found = std::collections::HashMap::new();
    for route in ip_json(&["-json", "route"])? {
        let dst = route.dst.as_deref().unwrap_or_default();
        if dst != "default" && dst != "0.0.0.0/0" {
            continue;
        }
        if let (Some(dev), Some(via)) = (route.dev, route.gateway) {
            found.entry(dev).or_insert(via);
        }
    }
    Ok(found)
}

pub fn default_route_dev() -> Option<String> {
    let mut routes: Vec<IpObj> = ip_json(&["-json", "route"])
        .ok()?
        .into_iter()
        .filter(|r| {
            matches!(r.dst.as_deref(), Some("default") | Some("0.0.0.0/0")) && r.dev.is_some()
        })
        .collect();
    routes.sort_by_key(|r| r.metric.unwrap_or(0));
    routes.first().and_then(|r| r.dev.clone())
}

pub fn share_candidates() -> Result<Vec<Iface>> {
    let mut items: Vec<Iface> = list_interfaces()?
        .into_iter()
        .filter(|i| i.shareable())
        .collect();
    let route = default_route_dev();
    items.sort_by(|a, b| {
        let score = |i: &Iface| {
            (
                if Some(i.name.as_str()) == route.as_deref() {
                    0
                } else {
                    1
                },
                match i.kind.as_str() {
                    "ethernet" => 0,
                    "wifi" => 1,
                    _ => 2,
                },
                if i.up && i.ipv4.is_some() { 0 } else { 1 },
                i.name.clone(),
            )
        };
        score(a).cmp(&score(b))
    });
    Ok(items)
}

pub fn pick_ap(preferred: &str) -> Result<Iface> {
    let ifaces = list_interfaces()?;
    if !preferred.is_empty() {
        let found = ifaces
            .iter()
            .find(|i| i.name == preferred)
            .cloned()
            .with_context(|| format!("WiFi radio not found: {preferred}"))?;
        if found.kind != "wifi" {
            bail!("{preferred} is not a WiFi card");
        }
        return Ok(found);
    }
    ifaces
        .into_iter()
        .find(|i| i.kind == "wifi")
        .context("no WiFi radio found")
}

pub fn pick_share(name: &str) -> Result<Iface> {
    let candidates = share_candidates()?;
    candidates
        .into_iter()
        .find(|i| i.name == name)
        .with_context(|| format!("shareable interface not found: {name}"))
}

pub fn wifi_supports_ap(name: &str) -> bool {
    let phy = Path::new("/sys/class/net").join(name).join("phy80211");
    let Ok(resolved) = fs::canonicalize(&phy) else {
        return false;
    };
    let Some(phy_name) = resolved.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let output = Command::new("iw").args(["phy", phy_name, "info"]).output();
    output
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("* AP"))
        .unwrap_or(false)
}
