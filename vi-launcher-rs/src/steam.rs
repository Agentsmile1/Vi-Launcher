//! Adds the picked runner to Steam as a non-Steam shortcut.
//!
//! Steam keeps the list in `userdata\<account>\config\shortcuts.vdf`, a small binary VDF file.
//! The shortcut starts Vi Launcher, which starts the runner, so Steam counts the game and shows
//! its overlay. Nothing here touches the game files.

use std::path::{Path, PathBuf};
use std::process::Command;

/// One value in a binary VDF file.
#[derive(Clone, Debug, PartialEq)]
enum Vdf {
    Object(Vec<(String, Vdf)>),
    Text(String),
    Int(i32),
}

fn read_cstr(bytes: &[u8], at: &mut usize) -> Option<String> {
    let rest = bytes.get(*at..)?;
    let end = *at + rest.iter().position(|byte| *byte == 0)?;
    let text = String::from_utf8_lossy(&bytes[*at..end]).to_string();
    *at = end + 1;
    Some(text)
}

fn parse_object(bytes: &[u8], at: &mut usize, depth: usize) -> Option<Vec<(String, Vdf)>> {
    if depth > 32 {
        return None;
    }

    let mut items = Vec::new();
    loop {
        let kind = *bytes.get(*at)?;
        *at += 1;
        match kind {
            0x08 => return Some(items),
            0x00 => {
                let key = read_cstr(bytes, at)?;
                items.push((key, Vdf::Object(parse_object(bytes, at, depth + 1)?)));
            }
            0x01 => {
                let key = read_cstr(bytes, at)?;
                items.push((key, Vdf::Text(read_cstr(bytes, at)?)));
            }
            0x02 => {
                let key = read_cstr(bytes, at)?;
                let raw = bytes.get(*at..*at + 4)?;
                let value = i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
                *at += 4;
                items.push((key, Vdf::Int(value)));
            }
            _ => return None,
        }
    }
}

fn write_object(items: &[(String, Vdf)], out: &mut Vec<u8>) {
    for (key, value) in items {
        match value {
            Vdf::Object(children) => {
                out.push(0x00);
                out.extend(key.as_bytes());
                out.push(0);
                write_object(children, out);
                out.push(0x08);
            }
            Vdf::Text(text) => {
                out.push(0x01);
                out.extend(key.as_bytes());
                out.push(0);
                out.extend(text.as_bytes());
                out.push(0);
            }
            Vdf::Int(number) => {
                out.push(0x02);
                out.extend(key.as_bytes());
                out.push(0);
                out.extend(number.to_le_bytes());
            }
        }
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let carry = crc & 1 == 1;
            crc >>= 1;
            if carry {
                crc ^= 0xEDB8_8320;
            }
        }
    }
    !crc
}

/// The signed ID Steam gives a shortcut, from its quoted exe path and its name.
fn app_id(quoted_exe: &str, name: &str) -> i32 {
    let mut text = String::from(quoted_exe);
    text.push_str(name);
    (crc32(text.as_bytes()) | 0x8000_0000) as i32
}

fn text_of(value: &Vdf) -> &str {
    match value {
        Vdf::Text(text) => text,
        _ => "",
    }
}

/// True for the entry this launcher made: same name, or the same exe.
fn is_ours(value: &Vdf, name: &str, exe: &str) -> bool {
    let Vdf::Object(fields) = value else {
        return false;
    };
    let field = |key: &str| fields.iter().find(|(name, _)| name == key).map(|(_, value)| value);

    let same_name = field("AppName")
        .map(text_of)
        .is_some_and(|value| value.eq_ignore_ascii_case(name));
    let same_exe = field("Exe")
        .map(text_of)
        .map(|value| value.trim_matches('"'))
        .is_some_and(|value| value.eq_ignore_ascii_case(exe));

    same_name || same_exe
}

fn fields(name: &str, exe: &str, start_dir: &str, launch_options: &str) -> Vec<(String, Vdf)> {
    let quoted_exe = format!("\"{exe}\"");
    let quoted_dir = format!("\"{start_dir}\"");
    let entry = |key: &str, value: Vdf| (key.to_string(), value);

    vec![
        entry("appid", Vdf::Int(app_id(&quoted_exe, name))),
        entry("AppName", Vdf::Text(name.to_string())),
        entry("Exe", Vdf::Text(quoted_exe)),
        entry("StartDir", Vdf::Text(quoted_dir)),
        entry("icon", Vdf::Text(String::new())),
        entry("ShortcutPath", Vdf::Text(String::new())),
        entry("LaunchOptions", Vdf::Text(launch_options.to_string())),
        entry("IsHidden", Vdf::Int(0)),
        entry("AllowDesktopConfig", Vdf::Int(1)),
        entry("AllowOverlay", Vdf::Int(1)),
        entry("OpenVR", Vdf::Int(0)),
        entry("Devkit", Vdf::Int(0)),
        entry("DevkitGameID", Vdf::Text(String::new())),
        entry("LastPlayTime", Vdf::Int(0)),
        entry("tags", Vdf::Object(Vec::new())),
    ]
}

/// Adds the shortcut to a `shortcuts.vdf` document and gives back the new file contents.
/// An older entry with the same name or the same exe is replaced, not copied.
fn with_shortcut(
    document: &[u8],
    name: &str,
    exe: &str,
    start_dir: &str,
    launch_options: &str,
) -> Result<Vec<u8>, String> {
    let mut root = if document.is_empty() {
        Vec::new()
    } else {
        let mut at = 0;
        parse_object(document, &mut at, 0)
            .ok_or_else(|| "Steam's shortcut file could not be read.".to_string())?
    };

    let mut entries = match root
        .iter()
        .find(|(key, value)| key == "shortcuts" && matches!(value, Vdf::Object(_)))
    {
        Some((_, Vdf::Object(items))) => items.clone(),
        _ => Vec::new(),
    };

    entries.retain(|(_, value)| !is_ours(value, name, exe));

    let slot = entries
        .iter()
        .filter_map(|(key, _)| key.parse::<usize>().ok())
        .max()
        .map(|highest| highest + 1)
        .unwrap_or(entries.len());

    entries.push((
        slot.to_string(),
        Vdf::Object(fields(name, exe, start_dir, launch_options)),
    ));

    let list = Vdf::Object(entries);
    match root.iter_mut().find(|(key, _)| key == "shortcuts") {
        Some((_, value)) => *value = list,
        None => root.push(("shortcuts".to_string(), list)),
    }

    let mut out = Vec::new();
    write_object(&root, &mut out);
    out.push(0x08);
    Ok(out)
}

/// The Steam install folder, if Steam is installed for this user.
fn steam_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam") {
            if let Ok(value) = key.get_value::<String, _>("SteamPath") {
                let path = PathBuf::from(value);
                if path.is_dir() {
                    return Some(path);
                }
            }
        }

        for base in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Ok(dir) = std::env::var(base) {
                let path = PathBuf::from(dir).join("Steam");
                if path.is_dir() {
                    return Some(path);
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var("HOME").ok()?;
        for rel in [".local/share/Steam", ".steam/steam"] {
            let path = PathBuf::from(&home).join(rel);
            if path.is_dir() {
                return Some(path);
            }
        }
        None
    }
}

/// The `shortcuts.vdf` of the account used last, which is the one Steam is showing.
///
/// The file itself may not be there yet: Steam makes it when the first shortcut is added. The
/// account folder is enough to know where it belongs.
fn newest_shortcuts(userdata: &Path) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;

    for entry in std::fs::read_dir(userdata).ok()?.flatten() {
        let account = entry.path();
        // "0" is Steam's anonymous folder, not a signed-in account.
        if !account.is_dir() || entry.file_name() == "0" {
            continue;
        }

        let config = account.join("config");
        if !config.is_dir() {
            continue;
        }

        // Steam writes localconfig.vdf while the account is in use, so it dates the account.
        let stamp = std::fs::metadata(config.join("localconfig.vdf"))
            .or_else(|_| std::fs::metadata(&config))
            .and_then(|meta| meta.modified())
            .ok();
        let Some(stamp) = stamp else {
            continue;
        };

        if best.as_ref().map_or(true, |(newest, _)| stamp > *newest) {
            best = Some((stamp, config.join("shortcuts.vdf")));
        }
    }

    best.map(|(_, file)| file)
}

fn shortcuts_file() -> Option<PathBuf> {
    newest_shortcuts(&steam_dir()?.join("userdata"))
}

/// Changes the name of the shortcut that the launcher already made, and nothing else.
///
/// No entry means no shortcut yet: the name of a game that is not in Steam cannot be set.
fn with_renamed(document: &[u8], name: &str, exe: &str) -> Result<Option<Vec<u8>>, String> {
    if document.is_empty() {
        return Ok(None);
    }

    let mut at = 0;
    let mut root = parse_object(document, &mut at, 0)
        .ok_or_else(|| "Steam's shortcut file could not be read.".to_string())?;
    let quoted_exe = format!("\"{exe}\"");
    let mut found = false;

    if let Some((_, Vdf::Object(entries))) = root.iter_mut().find(|(key, _)| key == "shortcuts") {
        for (_, value) in entries.iter_mut() {
            let Vdf::Object(fields) = value else {
                continue;
            };
            let same_exe = fields
                .iter()
                .find(|(key, _)| key == "Exe")
                .map(|(_, value)| text_of(value).eq_ignore_ascii_case(&quoted_exe))
                .unwrap_or(false);
            if !same_exe {
                continue;
            }

            found = true;
            for (key, value) in fields.iter_mut() {
                if key == "AppName" {
                    *value = Vdf::Text(name.to_string());
                } else if key == "appid" {
                    *value = Vdf::Int(app_id(&quoted_exe, name));
                }
            }
        }
    }

    if !found {
        return Ok(None);
    }

    let mut out = Vec::new();
    write_object(&root, &mut out);
    out.push(0x08);
    Ok(Some(out))
}

/// True while Steam itself is running.
pub fn is_running() -> bool {
    #[cfg(windows)]
    {
        let mut command = Command::new("tasklist");
        let output = crate::sys::quiet(&mut command)
            .args(["/FI", "IMAGENAME eq steam.exe", "/NH"])
            .output();
        match output {
            Ok(output) => String::from_utf8_lossy(&output.stdout)
                .to_ascii_lowercase()
                .contains("steam.exe"),
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        Command::new("sh")
            .arg("-c")
            .arg("pgrep -x steam >/dev/null 2>&1")
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
}

/// Renames the shortcut the launcher made, when it is there. Gives back the file it changed.
pub fn rename(name: &str, exe: &Path) -> Result<Option<PathBuf>, String> {
    let Some(file) = shortcuts_file().filter(|file| file.is_file()) else {
        return Ok(None);
    };
    let exe_text = exe.to_string_lossy().to_string();
    let existing = std::fs::read(&file).unwrap_or_default();
    let Some(bytes) = with_renamed(&existing, name, &exe_text)? else {
        return Ok(None);
    };

    std::fs::write(&file, bytes)
        .map_err(|err| format!("Could not write {}: {err}", file.display()))?;
    Ok(Some(file))
}

/// What Steam passes to Vi Launcher: start the picked game at once, so Steam shows it as played.
pub const PLAY_OPTION: &str = "--play";

/// Adds Vi Launcher to Steam under this name. Gives back the file that was changed.
pub fn add(name: &str, exe: &Path) -> Result<PathBuf, String> {
    let file = shortcuts_file().ok_or_else(|| {
        if steam_dir().is_some() {
            "Steam has no account folder yet. Start Steam and sign in once.".to_string()
        } else {
            "Steam was not found on this PC.".to_string()
        }
    })?;
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let exe_text = exe.to_string_lossy().to_string();
    let start_dir = exe
        .parent()
        .map(|dir| dir.to_string_lossy().to_string())
        .unwrap_or_default();

    let existing = std::fs::read(&file).unwrap_or_default();
    let bytes = with_shortcut(&existing, name, &exe_text, &start_dir, PLAY_OPTION)?;
    std::fs::write(&file, bytes)
        .map_err(|err| format!("Could not write {}: {err}", file.display()))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(document: &[u8]) -> Vec<String> {
        let mut at = 0;
        let root = parse_object(document, &mut at, 0).expect("a readable document");
        root.iter()
            .find(|(key, _)| key == "shortcuts")
            .and_then(|(_, value)| match value {
                Vdf::Object(items) => Some(
                    items
                        .iter()
                        .filter_map(|(_, value)| match value {
                            Vdf::Object(fields) => fields
                                .iter()
                                .find(|(name, _)| name == "AppName")
                                .map(|(_, name)| text_of(name).to_string()),
                            _ => None,
                        })
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .unwrap_or_default()
    }

    #[test]
    fn the_checksum_matches_the_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn the_first_shortcut_is_written_for_an_empty_file() {
        let document = with_shortcut(&[], "Grand Theft Auto 6", r"C:\Games\Vi\ViLauncher.exe", r"C:\Games\Vi", PLAY_OPTION)
            .expect("a new document");
        assert_eq!(names(&document), vec!["Grand Theft Auto 6"]);
        assert_eq!(document.last(), Some(&0x08));

        let mut at = 0;
        let root = parse_object(&document, &mut at, 0).expect("a readable document");
        let (_, Vdf::Object(items)) = root[0].clone() else {
            panic!("shortcuts is an object");
        };
        let (_, Vdf::Object(fields)) = &items[0] else {
            panic!("the shortcut is an object");
        };
        let exe = fields.iter().find(|(key, _)| key == "Exe").map(|(_, value)| value);
        assert_eq!(exe, Some(&Vdf::Text(r#""C:\Games\Vi\ViLauncher.exe""#.to_string())));
    }

    #[test]
    fn the_shortcut_starts_the_game_at_once() {
        let document = with_shortcut(&[], "Grand Theft Auto VI", r"C:\Vi\ViLauncher.exe", r"C:\Vi", PLAY_OPTION)
            .expect("a new document");
        let mut at = 0;
        let root = parse_object(&document, &mut at, 0).expect("a readable document");
        let (_, Vdf::Object(items)) = root[0].clone() else {
            panic!("shortcuts is an object");
        };
        let (_, Vdf::Object(fields)) = &items[0] else {
            panic!("the shortcut is an object");
        };
        let options = fields
            .iter()
            .find(|(key, _)| key == "LaunchOptions")
            .map(|(_, value)| value);
        assert_eq!(options, Some(&Vdf::Text("--play".to_string())));
    }

    #[test]
    fn an_existing_shortcut_is_kept_and_the_new_one_added() {
        let first = with_shortcut(&[], "SandBar", r"C:\Games\SandBar.exe", r"C:\Games", "").expect("a document");
        let second = with_shortcut(&first, "Grand Theft Auto 6", r"C:\Games\Vi\ViLauncher.exe", r"C:\Games\Vi", PLAY_OPTION)
            .expect("a document");
        assert_eq!(names(&second), vec!["SandBar", "Grand Theft Auto 6"]);
    }

    #[test]
    fn adding_again_with_a_new_name_replaces_the_old_entry() {
        let first = with_shortcut(&[], "Americas Launcher", r"C:\Games\Vi\ViLauncher.exe", r"C:\Games\Vi", PLAY_OPTION)
            .expect("a document");
        let second = with_shortcut(&first, "Grand Theft Auto 6", r"C:\Games\Vi\ViLauncher.exe", r"C:\Games\Vi", PLAY_OPTION)
            .expect("a document");
        assert_eq!(names(&second), vec!["Grand Theft Auto 6"]);
    }

    #[test]
    fn a_rename_changes_only_the_launcher_entry() {
        let first = with_shortcut(&[], "SandBar", r"C:\Games\SandBar.exe", r"C:\Games", "").expect("a document");
        let second = with_shortcut(&first, "Americas Launcher", r"C:\Games\Vi\ViLauncher.exe", r"C:\Games\Vi", PLAY_OPTION)
            .expect("a document");

        let renamed = with_renamed(&second, "Grand Theft Auto VI", r"C:\Games\Vi\ViLauncher.exe")
            .expect("a document")
            .expect("a change");
        assert_eq!(names(&renamed), vec!["SandBar", "Grand Theft Auto VI"]);
    }

    #[test]
    fn a_rename_without_a_shortcut_changes_nothing() {
        let document = with_shortcut(&[], "SandBar", r"C:\Games\SandBar.exe", r"C:\Games", "").expect("a document");
        let renamed = with_renamed(&document, "Grand Theft Auto VI", r"C:\Games\Vi\ViLauncher.exe")
            .expect("no error");
        assert!(renamed.is_none());
        assert!(with_renamed(&[], "Grand Theft Auto VI", r"C:\Vi.exe").expect("no error").is_none());
    }

    #[test]
    fn the_account_used_last_is_picked_without_a_shortcut_file() {
        let root = std::env::temp_dir().join(format!("vi-steam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("0")).expect("anonymous folder");
        std::fs::create_dir_all(root.join("111").join("config")).expect("old account");
        std::fs::create_dir_all(root.join("222").join("config")).expect("new account");
        std::fs::write(root.join("111").join("config").join("localconfig.vdf"), b"x")
            .expect("old file");
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(root.join("222").join("config").join("localconfig.vdf"), b"x")
            .expect("new file");

        let file = newest_shortcuts(&root).expect("an account");
        assert_eq!(file, root.join("222").join("config").join("shortcuts.vdf"));
        assert!(!file.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_damaged_file_is_refused() {
        assert!(with_shortcut(&[0x01, b'x'], "Game", r"C:\Vi\ViLauncher.exe", r"C:\Vi", PLAY_OPTION).is_err());
    }
}
