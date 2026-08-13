use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::ListState;

use crate::clients::ClientTracker;
use crate::config::{load_config, save_config, Config};
use crate::hotspot::{self, HotspotState};
use crate::net::{pick_ap, share_candidates, Iface};
use crate::usage::UsageTracker;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Main,
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditField {
    Ssid,
    Password,
    Hidden,
}

#[derive(Debug, Clone)]
pub enum Pending {
    Start(String),
    Stop,
}

pub struct App {
    pub config: Config,
    pub ifaces: Vec<Iface>,
    pub list: ListState,
    pub status: HotspotState,
    pub log: String,
    pub mode: Mode,
    pub edit_field: EditField,
    pub edit_ssid: String,
    pub edit_password: String,
    pub edit_hidden: bool,
    pub busy: Option<String>,
    pub pending: Option<Pending>,
    pub message: Option<(String, bool)>,
    pub should_quit: bool,
    pub tick: u64,
    pub usage: UsageTracker,
    pub clients: ClientTracker,
}

impl App {
    pub fn new() -> Result<Self> {
        let config = load_config().unwrap_or_default();
        let ifaces = share_candidates().unwrap_or_default();
        let mut list = ListState::default();
        if !ifaces.is_empty() {
            let preferred = ifaces.iter().position(|i| {
                !config.share_interface.is_empty() && i.name == config.share_interface
            });
            list.select(Some(preferred.unwrap_or(0)));
        }
        let mut app = Self {
            config,
            ifaces,
            list,
            status: hotspot::current_status(),
            log: String::new(),
            mode: Mode::Main,
            edit_field: EditField::Ssid,
            edit_ssid: String::new(),
            edit_password: String::new(),
            edit_hidden: false,
            busy: None,
            pending: None,
            message: None,
            should_quit: false,
            tick: 0,
            usage: UsageTracker::default(),
            clients: ClientTracker::default(),
        };
        app.refresh_light();
        Ok(app)
    }

    pub fn selected_iface(&self) -> Option<&Iface> {
        self.list.selected().and_then(|i| self.ifaces.get(i))
    }

    pub fn refresh_light(&mut self) {
        if let Ok(ifaces) = share_candidates() {
            let current = self.selected_iface().map(|i| i.name.clone());
            self.ifaces = ifaces;
            if self.ifaces.is_empty() {
                self.list.select(None);
            } else if let Some(name) = current {
                if let Some(idx) = self.ifaces.iter().position(|i| i.name == name) {
                    self.list.select(Some(idx));
                } else if self.list.selected().is_none() {
                    self.list.select(Some(0));
                }
            } else if self.list.selected().is_none() {
                self.list.select(Some(0));
            }
        }
        self.status = hotspot::current_status();
        self.log = hotspot::tail_log(80);
    }

    pub fn poll_usage(&mut self) {
        let mut targets = Vec::new();
        if self.status.running {
            if let Some(share) = &self.status.share {
                let role = match self.status.share_kind.as_deref() {
                    Some("wifi") => "WiFi",
                    Some("tun") => "TUN",
                    _ => "LAN",
                };
                targets.push((share.clone(), role.into()));
            }
            if let Some(ap) = &self.status.ap {
                if targets.iter().all(|(name, _)| name != ap) {
                    targets.push((ap.clone(), "AP".into()));
                }
            }
        } else {
            if let Some(sel) = self.selected_iface() {
                targets.push((sel.name.clone(), sel.label().to_string()));
            }
            if let Ok(ap) = pick_ap(&self.config.ap_interface) {
                if targets.iter().all(|(name, _)| name != &ap.name) {
                    targets.push((ap.name, "AP".into()));
                }
            }
        }
        self.usage.poll(&targets);
        if self.status.running {
            self.clients
                .poll(self.status.ap.as_deref(), self.status.pid);
        } else {
            self.clients.reset();
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        match self.mode {
            Mode::Edit => self.on_edit_key(key),
            Mode::Main => self.on_main_key(key),
        }
    }

    fn on_main_key(&mut self, key: KeyEvent) {
        if self.busy.is_some() && !matches!(key.code, KeyCode::Char('q') | KeyCode::Esc) {
            return;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::Enter | KeyCode::Char('s') => self.start_selected(),
            KeyCode::Char('x') | KeyCode::Char('t') => self.stop_hotspot(),
            KeyCode::Char('e') => self.open_edit(),
            KeyCode::Char('m') => self.toggle_method(),
            KeyCode::Char('r') => {
                self.refresh_light();
                self.flash("refreshed", false);
            }
            _ => {}
        }
    }

    fn on_edit_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.mode = Mode::Main,
            KeyCode::Tab | KeyCode::Down => self.edit_field = self.edit_field.next(),
            KeyCode::BackTab | KeyCode::Up => self.edit_field = self.edit_field.prev(),
            KeyCode::Enter => self.commit_edit(),
            KeyCode::Char(' ') if self.edit_field == EditField::Hidden => {
                self.edit_hidden = !self.edit_hidden;
            }
            KeyCode::Left | KeyCode::Right if self.edit_field == EditField::Hidden => {
                self.edit_hidden = !self.edit_hidden;
            }
            KeyCode::Char('y') | KeyCode::Char('Y') if self.edit_field == EditField::Hidden => {
                self.edit_hidden = true;
            }
            KeyCode::Char('n') | KeyCode::Char('N') if self.edit_field == EditField::Hidden => {
                self.edit_hidden = false;
            }
            KeyCode::Backspace if self.edit_field != EditField::Hidden => {
                self.edit_buf().pop();
            }
            KeyCode::Char(c)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && self.edit_field != EditField::Hidden =>
            {
                self.edit_buf().push(c);
            }
            _ => {}
        }
    }

    fn edit_buf(&mut self) -> &mut String {
        match self.edit_field {
            EditField::Ssid => &mut self.edit_ssid,
            EditField::Password => &mut self.edit_password,
            EditField::Hidden => unreachable!("hidden is not a text field"),
        }
    }

    fn open_edit(&mut self) {
        self.edit_ssid = self.config.ssid.clone();
        self.edit_password = self.config.password.clone();
        self.edit_hidden = self.config.hidden;
        self.edit_field = EditField::Ssid;
        self.mode = Mode::Edit;
    }

    fn commit_edit(&mut self) {
        self.config.ssid = self.edit_ssid.trim().to_string();
        self.config.password = self.edit_password.clone();
        self.config.hidden = self.edit_hidden;
        match save_config(&self.config) {
            Ok(()) => {
                self.mode = Mode::Main;
                self.flash("settings saved", false);
            }
            Err(err) => self.flash(err.to_string(), true),
        }
    }

    fn toggle_method(&mut self) {
        self.config.method = if self.config.method == "nat" {
            "bridge".into()
        } else {
            "nat".into()
        };
        match save_config(&self.config) {
            Ok(()) => self.flash(format!("method = {}", self.config.method), false),
            Err(err) => self.flash(err.to_string(), true),
        }
    }

    fn move_sel(&mut self, delta: i32) {
        if self.ifaces.is_empty() {
            return;
        }
        let len = self.ifaces.len() as i32;
        let cur = self.list.selected().unwrap_or(0) as i32;
        let next = (cur + delta).rem_euclid(len) as usize;
        self.list.select(Some(next));
    }

    fn start_selected(&mut self) {
        if self.status.running {
            self.flash("already running — press x to stop", true);
            return;
        }
        let Some(iface) = self.selected_iface() else {
            self.flash("no interface selected", true);
            return;
        };
        if iface.ipv4.is_none() {
            self.flash(format!("{} has no IPv4", iface.name), true);
            return;
        }
        let name = iface.name.clone();
        self.busy = Some(format!("starting AP from {name}…"));
        self.message = None;
        self.pending = Some(Pending::Start(name));
    }

    fn stop_hotspot(&mut self) {
        if !self.status.running && self.busy.is_none() {
            self.flash("hotspot is not running", true);
            return;
        }
        self.busy = Some("stopping…".into());
        self.message = None;
        self.pending = Some(Pending::Stop);
    }

    pub fn finish_start(&mut self, result: Result<(), String>) {
        self.busy = None;
        self.refresh_light();
        match result {
            Ok(()) => {
                self.usage.reset_session();
                self.clients.reset();
                self.poll_usage();
                self.flash(format!("broadcasting {}", self.config.ssid), false);
            }
            Err(err) => self.flash(err, true),
        }
    }

    pub fn finish_stop(&mut self, result: Result<(), String>) {
        self.busy = None;
        self.refresh_light();
        match result {
            Ok(()) => {
                self.clients.reset();
                self.flash("hotspot stopped", false);
            }
            Err(err) => self.flash(err, true),
        }
    }

    pub fn flash(&mut self, msg: impl Into<String>, error: bool) {
        self.message = Some((msg.into(), error));
    }

    pub fn on_tick(&mut self) {
        self.tick += 1;
        if self.busy.is_none() {
            self.refresh_light();
        }
    }
}

impl EditField {
    fn next(self) -> Self {
        match self {
            Self::Ssid => Self::Password,
            Self::Password => Self::Hidden,
            Self::Hidden => Self::Ssid,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::Ssid => Self::Hidden,
            Self::Password => Self::Ssid,
            Self::Hidden => Self::Password,
        }
    }
}
