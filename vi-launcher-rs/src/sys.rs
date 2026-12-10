//! The small differences between Windows and Linux, in one place.
//!
//! Everything here has the same signature on both systems, so the rest of the launcher does not
//! need to know which one it runs on. Windows behaviour is unchanged from 2.1.0.

use std::path::Path;
use std::process::Command;

pub const IS_WINDOWS: bool = cfg!(windows);

/// Keeps a helper process from flashing a console window on Windows. Nothing to do elsewhere.
pub fn quiet(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

/// A command that runs one shell line: `cmd.exe /c` on Windows, `sh -c` on Linux.
pub fn shell_command(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("cmd.exe");
        command.raw_arg(format!("/c {line}"));
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("sh");
        command.arg("-c").arg(line);
        command
    }
}

/// Hands a whole argument line to a program.
///
/// Windows keeps the line as one raw argument, which is how the .NET build passed
/// `<game exe>` through. On Linux the line is split into arguments the way a shell would, so
/// quotes around a path with spaces still mean one argument.
pub fn arg_line(command: &mut Command, line: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.raw_arg(line);
    }
    #[cfg(not(windows))]
    {
        for arg in split_args(line) {
            command.arg(arg);
        }
    }
}

/// Splits an argument line on spaces, honouring double quotes.
#[allow(dead_code)]
pub fn split_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;

    for ch in line.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }

    if started {
        args.push(current);
    }
    args
}

/// True when a program can be found on the PATH.
pub fn has_program(exe: &str) -> bool {
    if exe.trim().is_empty() {
        return false;
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        Command::new("cmd.exe")
            .raw_arg(format!("/c where {exe} >nul 2>nul"))
            .creation_flags(0x0800_0000)
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        Command::new("sh")
            .arg("-c")
            .arg(format!("command -v {exe} >/dev/null 2>&1"))
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
}

/// Stops a process and everything it started.
pub fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .raw_arg(format!("/F /T /PID {pid}"))
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .arg("-9")
            .arg(pid.to_string())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// The folders a system keeps its fonts in.
fn font_dirs() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &[r"C:\Windows\Fonts"]
    }
    #[cfg(not(windows))]
    {
        &[
            "/usr/share/fonts/truetype/dejavu",
            "/usr/share/fonts/truetype/liberation",
            "/usr/share/fonts/TTF",
            "/usr/share/fonts/truetype/noto",
            "/usr/local/share/fonts",
        ]
    }
}

/// Reads the first of these font files the system has. egui's own font stays the fallback.
pub fn read_font(files: &[&str]) -> Option<Vec<u8>> {
    for folder in font_dirs() {
        for file in files {
            if let Ok(bytes) = std::fs::read(Path::new(folder).join(file)) {
                return Some(bytes);
            }
        }
    }
    None
}

/// A short name for the system in messages: \"Windows\" or \"Linux\".
#[allow(dead_code)]
pub fn platform_name() -> &'static str {
    #[cfg(windows)]
    {
        "Windows"
    }
    #[cfg(not(windows))]
    {
        "Linux"
    }
}

/// True when Wine is installed, which is how a Windows port runs on Linux.
pub fn has_wine() -> bool {
    if IS_WINDOWS {
        return false;
    }
    has_program("wine") || has_program("wine64") || Path::new("/usr/bin/wine").is_file()
}

/// The Wine program to start: `wine` when it is there, else the `wine64` name some distros use.
#[allow(dead_code)]
pub fn wine_program() -> &'static str {
    if has_program("wine") {
        "wine"
    } else {
        "wine64"
    }
}

/// The package a missing build tool comes from, per distro, for the message the user sees.
pub fn package_hint(tool: &str) -> String {
    let lowered = tool.to_ascii_lowercase();
    let name = match lowered.as_str() {
        "git" => "git",
        "cmake" => "cmake",
        "cargo" | "rustc" => "rust",
        "gcc" | "g++" | "cc" => "build-essential",
        "wine" | "wine64" => "wine",
        other => other,
    };

    if Path::new("/usr/bin/pacman").is_file() {
        format!("sudo pacman -S {name}")
    } else if Path::new("/usr/bin/dnf").is_file() {
        format!("sudo dnf install {name}")
    } else if Path::new("/usr/bin/zypper").is_file() {
        format!("sudo zypper install {name}")
    } else {
        format!("sudo apt install {name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_argument_line_splits_on_spaces() {
        assert_eq!(split_args("play game.exe"), vec!["play", "game.exe"]);
    }

    #[test]
    fn quotes_keep_a_path_together() {
        assert_eq!(
            split_args(r#"play "C:\Games\GTA VI\GTA5.exe""#),
            vec!["play", r"C:\Games\GTA VI\GTA5.exe"]
        );
        assert_eq!(
            split_args(r#"--dir "/home/me/My Game" -v"#),
            vec!["--dir", "/home/me/My Game", "-v"]
        );
    }

    #[test]
    fn empty_lines_have_no_arguments() {
        assert!(split_args("   ").is_empty());
        assert!(split_args("").is_empty());
    }

    #[test]
    fn a_known_program_is_found() {
        assert!(has_program(if cfg!(windows) { "cmd" } else { "sh" }));
        assert!(!has_program("vi-launcher-no-such-program"));
    }
}
