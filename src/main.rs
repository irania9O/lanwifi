mod app;
mod clients;
mod config;
mod hotspot;
mod net;
mod paths;
mod ui;
mod usage;

use std::io::{self, stdout};
use std::process::{self, Command};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use app::{App, Pending};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

enum WorkerMsg {
    StartDone(Result<(), String>),
    StopDone(Result<(), String>),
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

fn ensure_root() -> Result<()> {
    if is_root() {
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let status = Command::new("sudo")
        .arg("-E")
        .arg(exe)
        .args(args)
        .status()?;
    process::exit(status.code().unwrap_or(1));
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(stdout(), LeaveAlternateScreen);
}

fn main() -> Result<()> {
    ensure_root()?;

    enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;

    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        original_hook(info);
    }));

    let result = run(&mut terminal);
    restore_terminal();
    result
}

fn run(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    let mut app = App::new()?;
    let (tx, rx) = mpsc::channel::<WorkerMsg>();
    app.poll_usage();
    let mut last_usage = Instant::now();

    loop {
        if let Some(pending) = app.pending.take() {
            let tx = tx.clone();
            match pending {
                Pending::Start(name) => {
                    let cfg = app.config.clone();
                    thread::spawn(move || {
                        let result = hotspot::start(&cfg, &name)
                            .map(|_| ())
                            .map_err(|e| e.to_string());
                        let _ = tx.send(WorkerMsg::StartDone(result));
                    });
                }
                Pending::Stop => {
                    thread::spawn(move || {
                        let result = hotspot::stop().map_err(|e| e.to_string());
                        let _ = tx.send(WorkerMsg::StopDone(result));
                    });
                }
            }
        }

        while let Ok(msg) = rx.try_recv() {
            match msg {
                WorkerMsg::StartDone(result) => app.finish_start(result),
                WorkerMsg::StopDone(result) => app.finish_stop(result),
            }
        }

        terminal.draw(|frame| ui::draw(frame, &mut app))?;

        if event::poll(Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    app.on_key(key);
                }
            }
        } else {
            app.on_tick();
        }

        if last_usage.elapsed() >= Duration::from_millis(200) {
            app.poll_usage();
            last_usage = Instant::now();
        }

        if app.should_quit {
            break;
        }
    }
    Ok(())
}
