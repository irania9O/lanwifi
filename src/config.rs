use anyhow::{bail, Result};
use serde::Deserialize;
use std::fs;

use crate::paths::{config_path, example_config_path};

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default = "default_ssid")]
    pub ssid: String,
    #[serde(default = "default_password")]
    pub password: String,
    #[serde(default)]
    pub share_interface: String,
    #[serde(default)]
    pub ap_interface: String,
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default = "default_band")]
    pub band: String,
    #[serde(default = "default_channel")]
    pub channel: u16,
    #[serde(default = "default_true")]
    pub ieee80211n: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub isolate_clients: bool,
}

fn default_ssid() -> String {
    "LanHotspot".into()
}
fn default_password() -> String {
    "lanwifi12".into()
}
fn default_method() -> String {
    "nat".into()
}
fn default_band() -> String {
    "2.4".into()
}
fn default_channel() -> u16 {
    6
}
fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ssid: default_ssid(),
            password: default_password(),
            share_interface: String::new(),
            ap_interface: String::new(),
            method: default_method(),
            band: default_band(),
            channel: default_channel(),
            ieee80211n: true,
            hidden: false,
            isolate_clients: false,
        }
    }
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        let ssid = self.ssid.trim();
        if ssid.is_empty() {
            bail!("SSID is empty");
        }
        if ssid.len() > 32 {
            bail!("SSID must be at most 32 characters");
        }
        if self.password.len() < 8 {
            bail!("WPA password must be at least 8 characters");
        }
        if self.password.len() > 63 {
            bail!("WPA password must be at most 63 characters");
        }
        if self.method != "nat" && self.method != "bridge" {
            bail!("method must be nat or bridge");
        }
        if self.band != "2.4" && self.band != "5" {
            bail!("band must be 2.4 or 5");
        }
        if !(1..=165).contains(&self.channel) {
            bail!("invalid channel");
        }
        Ok(())
    }
}

pub fn load_config() -> Result<Config> {
    let path = config_path();
    if !path.exists() {
        if let Some(example) = example_config_path() {
            if let Ok(text) = fs::read_to_string(&example) {
                if let Ok(cfg) = toml::from_str::<Config>(&text) {
                    save_config(&cfg)?;
                    return Ok(cfg);
                }
            }
        }
        let cfg = Config::default();
        save_config(&cfg)?;
        return Ok(cfg);
    }
    let text = fs::read_to_string(&path)?;
    let cfg: Config = toml::from_str(&text)?;
    cfg.validate()?;
    Ok(cfg)
}

pub fn save_config(cfg: &Config) -> Result<()> {
    cfg.validate()?;
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = format!(
        "\
# hotspot settings — stays in this folder

ssid = \"{ssid}\"
password = \"{password}\"

# empty = pick in the TUI
share_interface = \"{share}\"
ap_interface = \"{ap}\"

# nat | bridge
method = \"{method}\"

# 2.4 or 5
band = \"{band}\"
channel = {channel}

ieee80211n = {n}
hidden = {hidden}
isolate_clients = {isolate}
",
        ssid = escape(&cfg.ssid),
        password = escape(&cfg.password),
        share = escape(&cfg.share_interface),
        ap = escape(&cfg.ap_interface),
        method = escape(&cfg.method),
        band = escape(&cfg.band),
        channel = cfg.channel,
        n = bool_toml(cfg.ieee80211n),
        hidden = bool_toml(cfg.hidden),
        isolate = bool_toml(cfg.isolate_clients),
    );
    fs::write(path, text)?;
    Ok(())
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn bool_toml(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}
