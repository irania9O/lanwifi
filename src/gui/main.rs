use std::cell::RefCell;
use std::process::{self, Command};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use adw::prelude::*;
use anyhow::Result;
use gtk4 as gtk;
use gtk4::glib;
use lanwifi::clients::{fmt_connected, ClientTracker};
use lanwifi::config::{load_config, save_config, Config};
use lanwifi::hotspot::{self, HotspotState};
use lanwifi::monitor;
use lanwifi::net::{share_candidates, Iface};
use lanwifi::usage::{fmt_bps, fmt_bytes, UsageTracker};

const APP_ID: &str = "org.lanwifi.Lanwifi";

enum WorkerMsg {
    StartDone(std::result::Result<(), String>),
    StopDone(std::result::Result<(), String>),
}

struct Model {
    config: Config,
    ifaces: Vec<Iface>,
    selected: Option<String>,
    status: HotspotState,
    busy: Option<String>,
    usage: UsageTracker,
    clients: ClientTracker,
    iface_sig: String,
}

struct Widgets {
    window_title: adw::WindowTitle,
    banner: adw::Banner,
    start_btn: gtk::Button,
    stop_btn: gtk::Button,
    share_list: gtk::ListBox,
    ssid: adw::EntryRow,
    password: adw::PasswordEntryRow,
    hidden: adw::SwitchRow,
    method: adw::ComboRow,
    radio: adw::ActionRow,
    band: adw::ActionRow,
    share: adw::ActionRow,
    ap: adw::ActionRow,
    pid: adw::ActionRow,
    traffic: adw::ActionRow,
    clients_list: gtk::ListBox,
    log: gtk::TextBuffer,
    overlay: adw::ToastOverlay,
}

fn is_root() -> bool {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim() == "0")
        .unwrap_or(false)
}

fn command_exists(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn ensure_privileged() -> Result<()> {
    if is_root() {
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scheme = detect_color_scheme();
    let status = if command_exists("pkexec") {
        let mut cmd = Command::new("pkexec");
        cmd.arg("env");
        for key in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_RUNTIME_DIR",
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XAUTHORITY",
            "LANWIFI_ROOT",
            "DBUS_SESSION_BUS_ADDRESS",
            "GDK_BACKEND",
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_DESKTOP",
            "XDG_SESSION_TYPE",
        ] {
            if let Ok(value) = std::env::var(key) {
                cmd.arg(format!("{key}={value}"));
            }
        }
        cmd.arg(format!("LANWIFI_COLOR_SCHEME={scheme}"));
        cmd.arg(&exe).args(&args).status()?
    } else {
        Command::new("sudo")
            .arg("-E")
            .arg(format!("LANWIFI_COLOR_SCHEME={scheme}"))
            .arg(&exe)
            .args(&args)
            .status()?
    };
    process::exit(status.code().unwrap_or(1));
}

fn original_username() -> Option<String> {
    for key in ["SUDO_USER", "PKEXEC_USER"] {
        if let Ok(user) = std::env::var(key) {
            if !user.is_empty() && user != "root" {
                return Some(user);
            }
        }
    }
    let uid = std::env::var("PKEXEC_UID").ok()?;
    let output = Command::new("getent")
        .args(["passwd", &uid])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout)
        .ok()?
        .split(':')
        .next()
        .filter(|u| !u.is_empty() && *u != "root")
        .map(str::to_string)
}

fn user_home(user: &str) -> Option<std::path::PathBuf> {
    let output = Command::new("getent")
        .args(["passwd", user])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout)
        .ok()?
        .split(':')
        .nth(5)
        .map(|h| std::path::PathBuf::from(h.trim()))
}

fn ini_prefers_dark(text: &str) -> Option<bool> {
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line
            .strip_prefix("gtk-application-prefer-dark-theme")
            .and_then(|rest| rest.split('=').nth(1))
        {
            let value = value.trim();
            return Some(value == "true" || value == "1");
        }
        if let Some(value) = line
            .strip_prefix("gtk-interface-color-scheme")
            .and_then(|rest| rest.split('=').nth(1))
        {
            let value = value.trim().trim_matches('"').to_ascii_lowercase();
            if value.contains("dark") {
                return Some(true);
            }
            if value.contains("light") {
                return Some(false);
            }
        }
    }
    None
}

fn parse_scheme_token(value: &str) -> Option<&'static str> {
    let value = value
        .trim()
        .trim_matches('\'')
        .trim_matches('"')
        .to_ascii_lowercase();
    if value.contains("dark") || value == "1" {
        Some("dark")
    } else if value.contains("light") || value == "2" {
        Some("light")
    } else {
        None
    }
}

fn portal_color_scheme() -> Option<&'static str> {
    let output = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "color-scheme",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    if text.contains("uint32 1") {
        Some("dark")
    } else if text.contains("uint32 2") {
        Some("light")
    } else {
        None
    }
}

fn detect_color_scheme() -> &'static str {
    if let Ok(value) = std::env::var("LANWIFI_COLOR_SCHEME") {
        match value.as_str() {
            "dark" => return "dark",
            "light" => return "light",
            "default" => return "default",
            _ => {
                if let Some(parsed) = parse_scheme_token(&value) {
                    return parsed;
                }
            }
        }
    }

    let mut homes = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        homes.push(std::path::PathBuf::from(home));
    }
    if let Some(user) = original_username() {
        if let Some(home) = user_home(&user) {
            homes.push(home);
        }
    }

    for home in &homes {
        for rel in [
            ".config/gtk-4.0/settings.ini",
            ".config/gtk-3.0/settings.ini",
        ] {
            if let Ok(text) = std::fs::read_to_string(home.join(rel)) {
                if let Some(dark) = ini_prefers_dark(&text) {
                    return if dark { "dark" } else { "light" };
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(home.join(".config/kdeglobals")) {
            if text.to_ascii_lowercase().contains("dark") {
                return "dark";
            }
        }
    }

    if let Some(parsed) = portal_color_scheme() {
        return parsed;
    }

    if let Some(value) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
    {
        if let Some(parsed) = parse_scheme_token(&value) {
            return parsed;
        }
    }

    if let Some(user) = original_username() {
        if let Some(value) = Command::new("runuser")
            .args([
                "-u",
                &user,
                "--",
                "gsettings",
                "get",
                "org.gnome.desktop.interface",
                "color-scheme",
            ])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
        {
            if let Some(parsed) = parse_scheme_token(&value) {
                return parsed;
            }
        }
    }

    "default"
}

fn apply_color_scheme() {
    let scheme = match detect_color_scheme() {
        "dark" => adw::ColorScheme::ForceDark,
        "light" => adw::ColorScheme::ForceLight,
        _ => adw::ColorScheme::Default,
    };
    adw::StyleManager::default().set_color_scheme(scheme);
}

fn iface_sig(ifaces: &[Iface]) -> String {
    ifaces
        .iter()
        .map(|i| {
            format!(
                "{}|{}|{}|{}",
                i.name,
                i.kind,
                i.up,
                i.ipv4.as_deref().unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn toast(overlay: &adw::ToastOverlay, msg: &str) {
    overlay.add_toast(adw::Toast::new(msg));
}

fn selected_iface(model: &Model) -> Option<&Iface> {
    model
        .selected
        .as_ref()
        .and_then(|name| model.ifaces.iter().find(|i| &i.name == name))
}

fn refresh_model(model: &mut Model) {
    if let Ok(ifaces) = share_candidates() {
        let current = model.selected.clone();
        model.ifaces = ifaces;
        if let Some(name) = current {
            if model.ifaces.iter().any(|i| i.name == name) {
                model.selected = Some(name);
            } else {
                model.selected = model.ifaces.first().map(|i| i.name.clone());
            }
        } else if model.selected.is_none() {
            let preferred = model.ifaces.iter().position(|i| {
                !model.config.share_interface.is_empty() && i.name == model.config.share_interface
            });
            model.selected = preferred
                .or(Some(0))
                .and_then(|i| model.ifaces.get(i).map(|iface| iface.name.clone()));
        }
        model.iface_sig = iface_sig(&model.ifaces);
    }
    model.status = hotspot::current_status();
    let selected = selected_iface(model).cloned();
    let preferred_ap = model.config.ap_interface.clone();
    monitor::poll_session(
        &mut model.usage,
        &mut model.clients,
        &model.status,
        selected.as_ref(),
        &preferred_ap,
    );
}

fn clear_list(list: &gtk::ListBox) {
    while let Some(child) = list.last_child() {
        list.remove(&child);
    }
}

fn fill_share_list(list: &gtk::ListBox, model: &Rc<RefCell<Model>>) {
    clear_list(list);
    let snapshot = {
        let m = model.borrow();
        m.ifaces.clone()
    };
    let selected = model.borrow().selected.clone();
    if snapshot.is_empty() {
        let row = adw::ActionRow::builder()
            .title("No shareable connection")
            .subtitle("Plug in Ethernet, connect Wi-Fi, or start a tunnel")
            .build();
        list.append(&row);
        return;
    }
    let mut group_btn: Option<gtk::CheckButton> = None;
    for iface in snapshot {
        let ip = iface.ipv4.clone().unwrap_or_else(|| "no IPv4".into());
        let gw = iface
            .gateway
            .as_ref()
            .map(|g| format!(" · gw {g}"))
            .unwrap_or_default();
        let state = if iface.up { "up" } else { "down" };
        let row = adw::ActionRow::builder()
            .title(&iface.name)
            .subtitle(format!("{} · {state} · {ip}{gw}", iface.label()))
            .activatable(true)
            .build();
        let check = gtk::CheckButton::new();
        if let Some(ref lead) = group_btn {
            check.set_group(Some(lead));
        } else {
            group_btn = Some(check.clone());
        }
        check.set_active(selected.as_deref() == Some(iface.name.as_str()));
        check.set_can_target(false);
        row.add_prefix(&check);
        let name = iface.name.clone();
        let model_sel = Rc::clone(model);
        row.connect_activated(glib::clone!(
            #[strong]
            check,
            move |_| {
                check.set_active(true);
                model_sel.borrow_mut().selected = Some(name.clone());
            }
        ));
        list.append(&row);
    }
}

fn fill_clients(list: &gtk::ListBox, model: &Model) {
    clear_list(list);
    if !model.status.running {
        list.append(
            &adw::ActionRow::builder()
                .title("No clients")
                .subtitle("Start the hotspot to see stations")
                .build(),
        );
        return;
    }
    if model.clients.clients.is_empty() {
        list.append(
            &adw::ActionRow::builder()
                .title("Waiting for clients")
                .subtitle("SSID is broadcasting")
                .build(),
        );
        return;
    }
    for client in &model.clients.clients {
        let signal = client
            .signal
            .map(|s| format!("{s} dBm"))
            .unwrap_or_else(|| "-".into());
        let row = adw::ActionRow::builder()
            .title(client.label())
            .subtitle(format!(
                "{} · {} ↓ {} ↑ {}",
                client.mac,
                fmt_connected(client.connected_secs),
                fmt_bps(client.down_bps),
                fmt_bps(client.up_bps)
            ))
            .build();
        row.add_suffix(&gtk::Label::new(Some(&signal)));
        list.append(&row);
    }
}

fn sync_widgets(widgets: &Widgets, model: &Model) {
    let live = model.status.running;
    widgets.window_title.set_title("Lanwifi");
    widgets.window_title.set_subtitle(&format!(
        "ssid {} · {}",
        model.config.ssid,
        if model.config.hidden {
            "hidden"
        } else {
            "visible"
        }
    ));
    if let Some(busy) = &model.busy {
        widgets.banner.set_title(busy);
        widgets.banner.set_revealed(true);
    } else if live {
        widgets
            .banner
            .set_title(&format!("Broadcasting {}", model.config.ssid));
        widgets.banner.set_revealed(true);
    } else {
        widgets.banner.set_revealed(false);
    }
    widgets
        .start_btn
        .set_sensitive(model.busy.is_none() && !live);
    widgets.stop_btn.set_sensitive(model.busy.is_none() && live);

    let radio = if model.config.ap_interface.is_empty() {
        "auto (first Wi-Fi)".to_string()
    } else {
        model.config.ap_interface.clone()
    };
    widgets.radio.set_subtitle(&radio);
    widgets.band.set_subtitle(&format!(
        "{} · channel {}",
        model.config.band, model.config.channel
    ));
    widgets.share.set_subtitle(
        model.status.share.as_deref().unwrap_or(
            selected_iface(model)
                .map(|i| i.name.as_str())
                .unwrap_or("—"),
        ),
    );
    widgets
        .ap
        .set_subtitle(model.status.ap.as_deref().unwrap_or("—"));
    widgets.pid.set_subtitle(
        &model
            .status
            .pid
            .map(|p| p.to_string())
            .unwrap_or_else(|| "—".into()),
    );

    let traffic = if model.usage.ifaces.is_empty() {
        "—".into()
    } else {
        model
            .usage
            .ifaces
            .iter()
            .map(|u| {
                format!(
                    "{} {} ↓ {} ↑ {}",
                    u.role,
                    u.name,
                    fmt_bps(u.rx_bps),
                    fmt_bps(u.tx_bps)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let session = model
        .usage
        .ifaces
        .iter()
        .map(|u| {
            format!(
                "{} {} / {}",
                u.role,
                fmt_bytes(u.rx_session),
                fmt_bytes(u.tx_session)
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    widgets.traffic.set_title(&traffic.replace('\n', "  ·  "));
    widgets
        .traffic
        .set_subtitle(if session.is_empty() { "—" } else { &session });

    fill_clients(&widgets.clients_list, model);
    widgets.log.set_text(&hotspot::tail_log(80));
}

fn apply_hotspot_settings(model: &Rc<RefCell<Model>>, widgets: &Widgets) -> Result<(), String> {
    let mut m = model.borrow_mut();
    m.config.ssid = widgets.ssid.text().trim().to_string();
    m.config.password = widgets.password.text().to_string();
    m.config.hidden = widgets.hidden.is_active();
    m.config.method = if widgets.method.selected() == 1 {
        "bridge".into()
    } else {
        "nat".into()
    };
    save_config(&m.config).map_err(|e| e.to_string())
}

fn build_ui(app: &adw::Application, tx: Sender<WorkerMsg>, rx: Rc<RefCell<Receiver<WorkerMsg>>>) {
    let mut model = Model {
        config: load_config().unwrap_or_default(),
        ifaces: Vec::new(),
        selected: None,
        status: hotspot::current_status(),
        busy: None,
        usage: UsageTracker::default(),
        clients: ClientTracker::default(),
        iface_sig: String::new(),
    };
    refresh_model(&mut model);
    let model = Rc::new(RefCell::new(model));

    let overlay = adw::ToastOverlay::new();
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let window_title = adw::WindowTitle::new("Lanwifi", "Share a link as a hotspot");
    header.set_title_widget(Some(&window_title));

    let refresh_btn = gtk::Button::from_icon_name("view-refresh-symbolic");
    refresh_btn.set_tooltip_text(Some("Refresh"));
    let start_btn = gtk::Button::builder()
        .label("Start")
        .css_classes(["suggested-action"])
        .build();
    let stop_btn = gtk::Button::builder()
        .label("Stop")
        .css_classes(["destructive-action"])
        .build();
    header.pack_start(&refresh_btn);
    header.pack_end(&start_btn);
    header.pack_end(&stop_btn);

    let banner = adw::Banner::builder().revealed(false).build();
    let page = adw::PreferencesPage::new();

    let share_group = adw::PreferencesGroup::builder()
        .title("Share this connection")
        .description(
            "The Wi-Fi radio only broadcasts the hotspot. Pick the link that has internet.",
        )
        .build();
    let share_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    share_group.add(&share_list);
    page.add(&share_group);

    let hotspot_group = adw::PreferencesGroup::builder().title("Hotspot").build();
    let ssid = adw::EntryRow::builder()
        .title("SSID")
        .show_apply_button(true)
        .text(&model.borrow().config.ssid)
        .build();
    let password = adw::PasswordEntryRow::builder()
        .title("Password")
        .show_apply_button(true)
        .text(&model.borrow().config.password)
        .build();
    let hidden = adw::SwitchRow::builder()
        .title("Hidden network")
        .subtitle("Do not broadcast the SSID")
        .active(model.borrow().config.hidden)
        .build();
    let method_model = gtk::StringList::new(&["NAT", "Bridge"]);
    let method = adw::ComboRow::builder()
        .title("Method")
        .model(&method_model)
        .build();
    method.set_selected(if model.borrow().config.method == "bridge" {
        1
    } else {
        0
    });
    hotspot_group.add(&ssid);
    hotspot_group.add(&password);
    hotspot_group.add(&hidden);
    hotspot_group.add(&method);
    page.add(&hotspot_group);

    let status_group = adw::PreferencesGroup::builder().title("Status").build();
    let radio = adw::ActionRow::builder().title("Radio").build();
    let band = adw::ActionRow::builder().title("Band").build();
    let share = adw::ActionRow::builder().title("Share").build();
    let ap = adw::ActionRow::builder().title("Access point").build();
    let pid = adw::ActionRow::builder().title("PID").build();
    let traffic = adw::ActionRow::builder().title("Traffic").build();
    status_group.add(&radio);
    status_group.add(&band);
    status_group.add(&share);
    status_group.add(&ap);
    status_group.add(&pid);
    status_group.add(&traffic);
    page.add(&status_group);

    let clients = adw::PreferencesGroup::builder().title("Clients").build();
    let clients_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    clients.add(&clients_list);
    page.add(&clients);

    let log_group = adw::PreferencesGroup::builder()
        .title("Log")
        .description("create_ap output")
        .build();
    let log = gtk::TextBuffer::new(None::<&gtk::TextTagTable>);
    let view = gtk::TextView::builder()
        .buffer(&log)
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(8)
        .right_margin(8)
        .build();
    let scrolled = gtk::ScrolledWindow::builder()
        .min_content_height(140)
        .child(&view)
        .css_classes(["card"])
        .build();
    log_group.add(&scrolled);
    page.add(&log_group);

    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_hexpand(true);
    root.set_vexpand(true);
    toolbar.set_vexpand(true);
    root.append(&banner);
    root.append(&toolbar);
    overlay.set_child(Some(&root));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Lanwifi")
        .content(&overlay)
        .default_width(720)
        .default_height(860)
        .build();

    let widgets = Rc::new(Widgets {
        window_title,
        banner,
        start_btn: start_btn.clone(),
        stop_btn: stop_btn.clone(),
        share_list: share_list.clone(),
        ssid: ssid.clone(),
        password: password.clone(),
        hidden: hidden.clone(),
        method: method.clone(),
        radio,
        band,
        share,
        ap,
        pid,
        traffic,
        clients_list: clients_list.clone(),
        log,
        overlay: overlay.clone(),
    });

    fill_share_list(&share_list, &model);
    {
        let m = model.borrow();
        sync_widgets(&widgets, &m);
    }

    let save_and_toast = glib::clone!(
        #[strong]
        model,
        #[strong]
        widgets,
        move || {
            match apply_hotspot_settings(&model, &widgets) {
                Ok(()) => toast(&widgets.overlay, "Settings saved"),
                Err(err) => toast(&widgets.overlay, &err),
            }
        }
    );

    ssid.connect_apply(glib::clone!(
        #[strong]
        save_and_toast,
        move |_| save_and_toast()
    ));
    password.connect_apply(glib::clone!(
        #[strong]
        save_and_toast,
        move |_| save_and_toast()
    ));
    hidden.connect_active_notify(glib::clone!(
        #[strong]
        save_and_toast,
        move |_| save_and_toast()
    ));
    method.connect_selected_notify(glib::clone!(
        #[strong]
        save_and_toast,
        move |_| save_and_toast()
    ));

    refresh_btn.connect_clicked(glib::clone!(
        #[strong]
        model,
        #[strong]
        widgets,
        move |_| {
            {
                let mut m = model.borrow_mut();
                refresh_model(&mut m);
            }
            fill_share_list(&widgets.share_list, &model);
            sync_widgets(&widgets, &model.borrow());
            toast(&widgets.overlay, "Refreshed");
        }
    ));

    start_btn.connect_clicked(glib::clone!(
        #[strong]
        model,
        #[strong]
        widgets,
        #[strong]
        tx,
        move |_| {
            if let Err(err) = apply_hotspot_settings(&model, &widgets) {
                toast(&widgets.overlay, &err);
                return;
            }
            let (name, cfg) = {
                let m = model.borrow();
                if m.status.running {
                    toast(&widgets.overlay, "Already running — press Stop");
                    return;
                }
                let Some(iface) = selected_iface(&m) else {
                    toast(&widgets.overlay, "No interface selected");
                    return;
                };
                if iface.ipv4.is_none() {
                    toast(&widgets.overlay, &format!("{} has no IPv4", iface.name));
                    return;
                }
                (iface.name.clone(), m.config.clone())
            };
            model.borrow_mut().busy = Some(format!("Starting AP from {name}…"));
            sync_widgets(&widgets, &model.borrow());
            let tx = tx.clone();
            thread::spawn(move || {
                let result = hotspot::start(&cfg, &name)
                    .map(|_| ())
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerMsg::StartDone(result));
            });
        }
    ));

    stop_btn.connect_clicked(glib::clone!(
        #[strong]
        model,
        #[strong]
        widgets,
        #[strong]
        tx,
        move |_| {
            model.borrow_mut().busy = Some("Stopping…".into());
            sync_widgets(&widgets, &model.borrow());
            let tx = tx.clone();
            thread::spawn(move || {
                let result = hotspot::stop().map_err(|e| e.to_string());
                let _ = tx.send(WorkerMsg::StopDone(result));
            });
        }
    ));

    glib::timeout_add_local(Duration::from_millis(250), move || {
        let mut dirty_ifaces = false;
        while let Ok(msg) = rx.borrow().try_recv() {
            let mut m = model.borrow_mut();
            m.busy = None;
            match msg {
                WorkerMsg::StartDone(Ok(())) => {
                    m.usage.reset_session();
                    m.clients.reset();
                    refresh_model(&mut m);
                    toast(&widgets.overlay, &format!("Broadcasting {}", m.config.ssid));
                }
                WorkerMsg::StartDone(Err(err)) => {
                    refresh_model(&mut m);
                    toast(&widgets.overlay, &err);
                }
                WorkerMsg::StopDone(Ok(())) => {
                    m.clients.reset();
                    refresh_model(&mut m);
                    toast(&widgets.overlay, "Hotspot stopped");
                }
                WorkerMsg::StopDone(Err(err)) => {
                    refresh_model(&mut m);
                    toast(&widgets.overlay, &err);
                }
            }
            dirty_ifaces = true;
        }
        {
            let mut m = model.borrow_mut();
            if m.busy.is_none() {
                let before = m.iface_sig.clone();
                refresh_model(&mut m);
                if m.iface_sig != before {
                    dirty_ifaces = true;
                }
            }
        }
        if dirty_ifaces {
            fill_share_list(&widgets.share_list, &model);
        }
        sync_widgets(&widgets, &model.borrow());
        glib::ControlFlow::Continue
    });

    window.present();
}

fn main() {
    if let Err(err) = ensure_privileged() {
        eprintln!("{err:#}");
        process::exit(1);
    }

    std::env::remove_var("GTK_THEME");
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| apply_color_scheme());
    let (tx, rx) = mpsc::channel::<WorkerMsg>();
    let rx = Rc::new(RefCell::new(rx));
    app.connect_activate(move |app| {
        apply_color_scheme();
        build_ui(app, tx.clone(), Rc::clone(&rx));
    });
    app.run();
}
