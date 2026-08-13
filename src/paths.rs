use std::env;
use std::fs;
use std::path::PathBuf;

fn home_dir() -> PathBuf {
    env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/root"))
}

pub fn xdg_config_dir() -> PathBuf {
    env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".config"))
        .join("lanwifi")
}

fn is_dev_tree(dir: &std::path::Path) -> bool {
    dir.join("Cargo.toml").exists() || dir.join("config.example.toml").exists()
}

/// Working tree for `cargo run` / `./run.sh`. Empty for packaged installs.
pub fn project_root() -> Option<PathBuf> {
    if let Ok(root) = env::var("LANWIFI_ROOT") {
        return Some(PathBuf::from(root));
    }
    if let Ok(cwd) = env::current_dir() {
        if is_dev_tree(&cwd) {
            return Some(cwd);
        }
    }
    if let Ok(manifest) = env::var("CARGO_MANIFEST_DIR") {
        return Some(PathBuf::from(manifest));
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            if is_dev_tree(dir) {
                return Some(dir.to_path_buf());
            }
        }
    }
    None
}

pub fn config_path() -> PathBuf {
    if let Some(root) = project_root() {
        return root.join("config.toml");
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let next_to_bin = dir.join("config.toml");
            if next_to_bin.exists() {
                return next_to_bin;
            }
        }
    }
    xdg_config_dir().join("config.toml")
}

pub fn example_config_path() -> Option<PathBuf> {
    if let Ok(appdir) = env::var("APPDIR") {
        let path = PathBuf::from(appdir).join("usr/share/lanwifi/config.example.toml");
        if path.exists() {
            return Some(path);
        }
    }
    let system = PathBuf::from("/usr/share/lanwifi/config.example.toml");
    if system.exists() {
        return Some(system);
    }
    if let Some(root) = project_root() {
        let path = root.join("config.example.toml");
        if path.exists() {
            return Some(path);
        }
    }
    None
}

pub fn run_dir() -> PathBuf {
    if let Some(root) = project_root() {
        let path = root.join("run");
        let _ = fs::create_dir_all(&path);
        return path;
    }
    let path = PathBuf::from("/var/run/lanwifi");
    if fs::create_dir_all(&path).is_ok() {
        return path;
    }
    let path = env::temp_dir().join("lanwifi");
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
