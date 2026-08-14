use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Clear, List, ListItem, Padding, Paragraph, Sparkline, Wrap,
};
use ratatui::Frame;

use crate::app::{App, EditField, Mode};
use lanwifi::clients::fmt_connected;
use lanwifi::usage::{fmt_bps, fmt_bytes};

const TEAL: Color = Color::Rgb(64, 210, 180);
const AMBER: Color = Color::Rgb(255, 176, 72);
const LIVE: Color = Color::Rgb(80, 220, 130);
const MUTED: Color = Color::Rgb(130, 138, 150);
const DANGER: Color = Color::Rgb(255, 96, 96);
const PANEL: Color = Color::Rgb(22, 24, 30);

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(7),
            Constraint::Length(8),
            Constraint::Length(6),
            Constraint::Length(4),
            Constraint::Length(1),
        ])
        .split(area);

    draw_header(frame, chunks[0], app);

    let mid = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(chunks[1]);
    draw_ifaces(frame, mid[0], app);
    draw_status(frame, mid[1], app);
    draw_clients(frame, chunks[2], app);
    draw_usage(frame, chunks[3], app);
    draw_log(frame, chunks[4], app);
    draw_footer(frame, chunks[5], app);

    if app.mode == Mode::Edit {
        draw_edit(frame, area, app);
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let live = app.status.running;
    let badge = if live { " LIVE " } else { " OFF  " };
    let badge_style = if live {
        Style::default()
            .fg(Color::Black)
            .bg(LIVE)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(Color::Black)
            .bg(MUTED)
            .add_modifier(Modifier::BOLD)
    };
    let title = Line::from(vec![
        Span::styled(
            "  LANWIFI  ",
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        ),
        Span::styled("share a link as a hotspot", Style::default().fg(MUTED)),
        Span::raw("   "),
        Span::styled(badge, badge_style),
        Span::raw("  "),
        Span::styled(
            format!("ssid {}", app.config.ssid),
            Style::default().fg(if live { LIVE } else { Color::White }),
        ),
        Span::raw("  "),
        Span::styled(
            if app.config.hidden {
                "hidden"
            } else {
                "visible"
            },
            Style::default().fg(if app.config.hidden { AMBER } else { MUTED }),
        ),
    ]);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if live { LIVE } else { TEAL }))
        .style(Style::default().bg(PANEL));
    frame.render_widget(Paragraph::new(title).block(block), area);
}

fn draw_ifaces(frame: &mut Frame, area: Rect, app: &mut App) {
    let items: Vec<ListItem> = app
        .ifaces
        .iter()
        .map(|iface| {
            let ip = iface.ipv4.as_deref().unwrap_or("no ip");
            let state = if iface.up { "up" } else { "down" };
            let gw = iface
                .gateway
                .as_ref()
                .map(|g| format!("  gw {g}"))
                .unwrap_or_default();
            let color = match iface.kind.as_str() {
                "ethernet" => AMBER,
                "wifi" => TEAL,
                _ => Color::Magenta,
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!(" {:<10}", iface.name),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" {:<5}", iface.label()), Style::default().fg(color)),
                Span::styled(
                    format!(" {state:<4} "),
                    Style::default().fg(if iface.up { LIVE } else { MUTED }),
                ),
                Span::styled(format!("{ip}{gw}"), Style::default().fg(MUTED)),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(" source  ↑↓ select  enter start ")
                .title_style(Style::default().fg(TEAL))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED))
                .padding(Padding::new(1, 1, 0, 0)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(32, 64, 58))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(list, area, &mut app.list);
}

fn draw_status(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines = Vec::new();
    if let Some(busy) = &app.busy {
        lines.push(Line::from(Span::styled(
            busy,
            Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(""));
    }
    let kv = |k: &str, v: String, color: Color| {
        Line::from(vec![
            Span::styled(format!("{k:<10}"), Style::default().fg(MUTED)),
            Span::styled(v, Style::default().fg(color)),
        ])
    };
    lines.push(kv(
        "radio",
        app.config
            .ap_interface
            .clone()
            .if_empty("auto (first WiFi)"),
        TEAL,
    ));
    lines.push(kv("method", app.config.method.clone(), AMBER));
    lines.push(kv(
        "band",
        format!("{}  ch {}", app.config.band, app.config.channel),
        Color::White,
    ));
    lines.push(kv(
        "hidden",
        if app.config.hidden { "yes" } else { "no" }.into(),
        if app.config.hidden { AMBER } else { MUTED },
    ));
    if app.status.running {
        lines.push(kv(
            "share",
            app.status.share.clone().unwrap_or_else(|| "-".into()),
            LIVE,
        ));
        lines.push(kv(
            "ap",
            app.status.ap.clone().unwrap_or_else(|| "-".into()),
            TEAL,
        ));
        lines.push(kv(
            "pid",
            app.status
                .pid
                .map(|p| p.to_string())
                .unwrap_or_else(|| "-".into()),
            MUTED,
        ));
    } else {
        if let Some(sel) = app.selected_iface() {
            lines.push(kv(
                "will use",
                format!("{} ({})", sel.name, sel.label()),
                AMBER,
            ));
        }
    }
    if let Some((msg, err)) = &app.message {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            msg.lines().next().unwrap_or_default(),
            Style::default()
                .fg(if *err { DANGER } else { LIVE })
                .add_modifier(Modifier::BOLD),
        )));
    }

    let widget = Paragraph::new(lines)
        .block(
            Block::default()
                .title(" status ")
                .title_style(Style::default().fg(TEAL))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED))
                .padding(Padding::new(1, 1, 0, 0)),
        )
        .wrap(Wrap { trim: true });
    frame.render_widget(widget, area);
}

fn draw_clients(frame: &mut Frame, area: Rect, app: &App) {
    let count = app.clients.clients.len();
    let title = if app.status.running {
        format!(" clients  {count}  ↓ to device  ↑ from device ")
    } else {
        " clients ".into()
    };
    let mut lines = Vec::new();
    if !app.status.running {
        lines.push(Line::from(Span::styled(
            " start the hotspot to see per-client usage",
            Style::default().fg(MUTED),
        )));
    } else if count == 0 {
        lines.push(Line::from(Span::styled(
            " no clients connected",
            Style::default().fg(MUTED),
        )));
    } else {
        for client in app
            .clients
            .clients
            .iter()
            .take(area.height.saturating_sub(2) as usize)
        {
            let signal = client
                .signal
                .map(|s| format!("{s:>4} dBm"))
                .unwrap_or_else(|| "   -    ".into());
            let sig_color = match client.signal {
                Some(s) if s >= -55 => LIVE,
                Some(s) if s >= -70 => AMBER,
                Some(_) => DANGER,
                None => MUTED,
            };
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {:<14}", truncate(&client.label(), 14)),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {:<15}", truncate(&client.ip, 15)),
                    Style::default().fg(MUTED),
                ),
                Span::styled(" ↓ ", Style::default().fg(LIVE)),
                Span::styled(
                    format!("{:<10}", fmt_bps(client.down_bps)),
                    Style::default().fg(LIVE).add_modifier(Modifier::BOLD),
                ),
                Span::styled(" ↑ ", Style::default().fg(AMBER)),
                Span::styled(
                    format!("{:<10}", fmt_bps(client.up_bps)),
                    Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(
                        "  {} / {}",
                        fmt_bytes(client.down_total),
                        fmt_bytes(client.up_total)
                    ),
                    Style::default().fg(MUTED),
                ),
                Span::styled(format!("  {signal}"), Style::default().fg(sig_color)),
                Span::styled(
                    format!("  {}", fmt_connected(client.connected_secs)),
                    Style::default().fg(MUTED),
                ),
            ]));
        }
    }

    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .title(title)
                .title_style(Style::default().fg(TEAL))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED)),
        ),
        area,
    );
}

fn truncate(value: &str, max: usize) -> String {
    let count = value.chars().count();
    if count <= max {
        value.to_string()
    } else {
        format!(
            "{}…",
            value
                .chars()
                .take(max.saturating_sub(1))
                .collect::<String>()
        )
    }
}

fn draw_usage(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .title(" network usage   ↓ rx   ↑ tx   session totals ")
        .title_style(Style::default().fg(TEAL))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height == 0 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(2), Constraint::Length(1)])
        .split(inner);

    let mut lines = Vec::new();
    if app.usage.ifaces.is_empty() {
        lines.push(Line::from(Span::styled(
            " waiting for counters…",
            Style::default().fg(MUTED),
        )));
    } else {
        for iface in &app.usage.ifaces {
            let role_color = if iface.role == "AP" { TEAL } else { AMBER };
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {:<4}", iface.role),
                    Style::default().fg(role_color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" {:<10}", iface.name),
                    Style::default().fg(Color::White),
                ),
                Span::styled(" ↓ ", Style::default().fg(LIVE)),
                Span::styled(
                    format!("{:<11}", fmt_bps(iface.rx_bps)),
                    Style::default().fg(LIVE).add_modifier(Modifier::BOLD),
                ),
                Span::styled(" ↑ ", Style::default().fg(AMBER)),
                Span::styled(
                    format!("{:<11}", fmt_bps(iface.tx_bps)),
                    Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(
                        "  {} / {}",
                        fmt_bytes(iface.rx_session),
                        fmt_bytes(iface.tx_session)
                    ),
                    Style::default().fg(MUTED),
                ),
            ]));
        }
    }
    frame.render_widget(Paragraph::new(lines), chunks[0]);

    if chunks.len() > 1 && chunks[1].height > 0 && !app.usage.spark.is_empty() {
        let data: Vec<u64> = app.usage.spark.iter().copied().collect();
        let spark = Sparkline::default()
            .data(&data)
            .style(Style::default().fg(TEAL));
        frame.render_widget(spark, chunks[1]);
    }
}

fn draw_log(frame: &mut Frame, area: Rect, app: &App) {
    let text = if app.log.is_empty() {
        "no create_ap log yet".into()
    } else {
        app.log.clone()
    };
    let widget = Paragraph::new(text)
        .style(Style::default().fg(MUTED))
        .block(
            Block::default()
                .title(" log ")
                .title_style(Style::default().fg(TEAL))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED)),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(widget, area);
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let text = if app.mode == Mode::Edit {
        " tab field   space toggle hidden   enter save   esc cancel"
    } else {
        " ↑↓ select   enter/s start   x stop   e edit   m nat/bridge   r refresh   q quit"
    };
    frame.render_widget(
        Paragraph::new(text)
            .style(Style::default().fg(MUTED))
            .alignment(Alignment::Left),
        area,
    );
}

fn draw_edit(frame: &mut Frame, area: Rect, app: &App) {
    let popup = centered(area, 62, 13);
    frame.render_widget(Clear, popup);
    let ssid_mark = if app.edit_field == EditField::Ssid {
        "▶"
    } else {
        " "
    };
    let pass_mark = if app.edit_field == EditField::Password {
        "▶"
    } else {
        " "
    };
    let hidden_mark = if app.edit_field == EditField::Hidden {
        "▶"
    } else {
        " "
    };
    let hidden_label = if app.edit_hidden { "on" } else { "off" };
    let hidden_style = if app.edit_hidden {
        Style::default().fg(AMBER).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(MUTED)
    };
    let lines = vec![
        Line::from(Span::styled(
            "edit hotspot",
            Style::default().fg(TEAL).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::raw(format!("{ssid_mark} ssid     ")),
            Span::styled(&app.edit_ssid, Style::default().fg(Color::White)),
            Span::styled(
                "▌",
                if app.edit_field == EditField::Ssid {
                    Style::default().fg(TEAL)
                } else {
                    Style::default().fg(PANEL)
                },
            ),
        ]),
        Line::from(vec![
            Span::raw(format!("{pass_mark} password ")),
            Span::styled(&app.edit_password, Style::default().fg(Color::White)),
            Span::styled(
                "▌",
                if app.edit_field == EditField::Password {
                    Style::default().fg(TEAL)
                } else {
                    Style::default().fg(PANEL)
                },
            ),
        ]),
        Line::from(vec![
            Span::raw(format!("{hidden_mark} hidden   ")),
            Span::styled(hidden_label, hidden_style),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "tab cycles fields   space toggles hidden   enter saves",
            Style::default().fg(MUTED),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(TEAL))
                .style(Style::default().bg(PANEL))
                .padding(Padding::new(2, 2, 1, 1)),
        ),
        popup,
    );
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

trait IfEmpty {
    fn if_empty(self, fallback: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.to_string()
        } else {
            self
        }
    }
}
