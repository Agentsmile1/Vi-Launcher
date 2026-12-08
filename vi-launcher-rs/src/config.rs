use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// The version this build reports, taken from Cargo.toml so there is nothing to keep in sync.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn root() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("ViLauncher")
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

/// `Data\runners.json` next to the executable, like the .NET build.
pub fn data_file() -> PathBuf {
    exe_dir().join("Data").join("runners.json")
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
    pub auto_check_launcher: bool,
    pub watch_minutes: i32,
    pub seen_ports: Vec<String>,
    pub use_recommended: bool,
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
            auto_check_launcher: true,
            watch_minutes: 5,
            seen_ports: Vec::new(),
            use_recommended: true,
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
