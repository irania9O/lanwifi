use std::env;
use std::fs;
use std::path::PathBuf;

pub fn project_root() -> PathBuf {
    if let Ok(root) = env::var("LANWIFI_ROOT") {
        return PathBuf::from(root);
    }

    if let Ok(manifest) = env::var("CARGO_MANIFEST_DIR") {
        return PathBuf::from(manifest);
    }

    if let Ok(exe) = env::current_exe() {
        let mut dir = exe;
        dir.pop();
        for _ in 0..6 {
            if dir.join("config.toml").exists()
                || dir.join("config.example.toml").exists()
                || dir.join("Cargo.toml").exists()
            {
                return dir;
            }
            if !dir.pop() {
                break;
            }
        }
        if let Some(parent) = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        {
            return parent;
        }
    }

    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    project_root().join("config.toml")
}

pub fn run_dir() -> PathBuf {
    let path = project_root().join("run");
    let _ = fs::create_dir_all(&path);
    path
}

pub fn pid_path() -> PathBuf {
    run_dir().join("create_ap.pid")
}

pub fn log_path() -> PathBuf {
    run_dir().join("create_ap.log")
}

pub fn state_path() -> PathBuf {
    run_dir().join("state.json")
}
