use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// The version this build reports, taken from Cargo.toml so there is nothing to keep in sync.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where the launcher keeps its config, log, sources and downloads.
///
/// Windows: `%LOCALAPPDATA%\ViLauncher`, the same folder 1.x and 2.x always used, so an
/// existing install keeps its settings. Linux: `~/.local/share/vi-launcher` (or
/// `$XDG_DATA_HOME/vi-launcher`).
pub fn root() -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(base).join("ViLauncher")
    }
    #[cfg(not(windows))]
    {
        let base = std::env::var("XDG_DATA_HOME")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
                    .map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("vi-launcher")
    }
}

pub fn config_file() -> PathBuf {
    root().join("config.json")
}

pub fn log_file() -> PathBuf {
    root().join("logs").join("app.log")
}

pub fn updates_dir() -> PathBuf {
    root().join("updates")
}

pub fn avatars_dir() -> PathBuf {
    root().join("cache").join("avatars")
}

pub fn sources_dir() -> PathBuf {
    root().join("sources")
}

/// The runner recipe file, looked for where an install puts it.
///
/// Windows keeps `Data\runners.json` next to the exe, like the .NET build. A Linux install
/// puts it beside the binary or in `share/vi-launcher`. When none is found the app falls back to
/// the copy embedded in the binary, so a fresh unzip still works.
pub fn data_file() -> PathBuf {
    let exe = exe_dir();
    let candidates = [
        exe.join("Data").join("runners.json"),
        exe.join("runners.json"),
        exe.join("..").join("share").join("vi-launcher").join("runners.json"),
        root().join("runners.json"),
    ];

    candidates
        .iter()
        .find(|path| path.is_file())
        .cloned()
        .unwrap_or_else(|| exe.join("Data").join("runners.json"))
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn ensure_root() {
    for dir in [root(), root().join("logs"), sources_dir(), updates_dir(), avatars_dir()] {
        let _ = fs::create_dir_all(dir);
    }
}

/// User settings, stored under the same names the .NET build wrote, so an existing
/// `%LOCALAPPDATA%\ViLauncher\config.json` is picked up without losing anything.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppConfig {
    pub game_folder: String,
    pub game_exe: String,
    pub selected_runner_id: String,
    pub picked_port: String,
    /// The Portwatch build key of the picked port, which survives a rename.
    pub picked_port_key: String,
    pub watch_ports: bool,
    /// Show only the Portwatch builds that somebody has run on Linux. On by default on Linux,
    /// where the other builds have no reports yet.
    pub ports_linux_only: bool,
    pub auto_check_launcher: bool,
    pub watch_minutes: i32,
    pub seen_ports: Vec<String>,
    pub use_recommended: bool,
    /// Show the game name below in Steam instead of the runner name.
    pub steam_name_show: bool,
    /// The name Steam shows for the Vi Launcher shortcut.
    pub steam_game_name: String,
    pub console_mode: HashMap<String, String>,
    pub runner_gpu: HashMap<String, String>,
    pub installed_versions: HashMap<String, String>,
    /// The last name seen for each Portwatch build key, so a rename can be followed to the
    /// folder the port was installed in.
    pub port_names: HashMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            game_folder: String::new(),
            game_exe: String::new(),
            selected_runner_id: String::new(),
            picked_port: String::new(),
            picked_port_key: String::new(),
            watch_ports: true,
            ports_linux_only: !cfg!(windows),
            auto_check_launcher: true,
            watch_minutes: 5,
            seen_ports: Vec::new(),
            use_recommended: true,
            steam_name_show: true,
            steam_game_name: "Grand Theft Auto VI".to_string(),
            console_mode: HashMap::new(),
            runner_gpu: HashMap::new(),
            installed_versions: HashMap::new(),
            port_names: HashMap::new(),
        }
    }
}

impl AppConfig {
    pub fn load() -> AppConfig {
        match fs::read_to_string(config_file()) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
                log(&format!("[!!] config load failed: {err}"));
                AppConfig::default()
            }),
            Err(_) => AppConfig::default(),
        }
    }

    pub fn save(&self) {
        ensure_root();
        match serde_json::to_string_pretty(self) {
            Ok(text) => {
                if let Err(err) = fs::write(config_file(), text) {
                    log(&format!("[!!] config save failed: {err}"));
                }
            }
            Err(err) => log(&format!("[!!] config save failed: {err}")),
        }
    }

    /// 1..=60 minute Portwatch refresh, whatever the file says.
    pub fn watch_minutes(&self) -> u32 {
        self.watch_minutes.clamp(1, 60) as u32
    }
}

static LOG: Mutex<Option<fs::File>> = Mutex::new(None);

/// One append-only log for the whole process; a build can stream thousands of lines.
pub fn log(line: &str) {
    let mut guard = match LOG.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };

    if guard.is_none() {
        ensure_root();
        *guard = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_file())
            .ok();
    }

    if let Some(file) = guard.as_mut() {
        let _ = writeln!(file, "{line}");
        let _ = file.flush();
    }
}
