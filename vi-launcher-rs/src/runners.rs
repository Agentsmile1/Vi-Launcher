use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::config::{self, AppConfig};
use crate::model::{self, RunnerDependency, RunnerProfile};
use crate::net;
use crate::net::PortBuild;

/// Marks a source folder that holds an unpacked GitHub release instead of a build.
pub const RELEASE_MARKER: &str = ".vi-release";

fn exe_cache() -> &'static Mutex<HashMap<String, (String, Instant)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (String, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn invalidate_exe_cache() {
    if let Ok(mut cache) = exe_cache().lock() {
        cache.clear();
    }
}

pub fn source_dir(profile: &RunnerProfile) -> PathBuf {
    config::sources_dir().join(profile.id.replace(['/', '\\'], "_"))
}

fn read_marker(dir: &Path) -> Vec<String> {
    let marker = dir.join(RELEASE_MARKER);
    match std::fs::read_to_string(marker) {
        Ok(text) => text.lines().map(|line| line.trim().to_string()).collect(),
        Err(_) => Vec::new(),
    }
}

/// Tag recorded by the last release install, or an empty string.
pub fn read_release_tag(dir: &Path) -> String {
    read_marker(dir).first().cloned().unwrap_or_default()
}

/// Executable recorded by the last release install, or an empty string.
pub fn read_release_exe(dir: &Path) -> String {
    let lines = read_marker(dir);
    if lines.len() < 2 {
        return String::new();
    }
    let relative = &lines[1];
    if relative.is_empty() {
        return String::new();
    }
    let exe = dir.join(relative);
    if exe.exists() {
        exe.to_string_lossy().to_string()
    } else {
        String::new()
    }
}

/// A release install records the executable it unpacked, so the source layout does not matter.
pub fn exe_path(profile: &RunnerProfile) -> String {
    let dir = source_dir(profile);
    let key = dir.to_string_lossy().to_string();

    if let Ok(cache) = exe_cache().lock() {
        if let Some((exe, checked)) = cache.get(&key) {
            if checked.elapsed() < Duration::from_secs(20) {
                return exe.clone();
            }
        }
    }

    let release_exe = read_release_exe(&dir);
    let exe = if !release_exe.is_empty() {
        release_exe
    } else if !profile.exe.trim().is_empty() {
        dir.join(profile.exe.replace('\\', "\\")).to_string_lossy().to_string()
    } else {
        find_built_exe(&dir).unwrap_or_default()
    };

    if let Ok(mut cache) = exe_cache().lock() {
        cache.insert(key, (exe.clone(), Instant::now()));
    }
    exe
}

pub fn is_installed(profile: &RunnerProfile) -> bool {
    let exe = exe_path(profile);
    !exe.is_empty() && Path::new(&exe).is_file()
}

/// Portwatch renames ports every now and then. Everything the launcher keeps for a port — its
/// `sources\` folder, the version recorded for it and the selection — is named after the port, so
/// a rename would otherwise leave the built copy behind under the old name and the port would
/// look uninstalled. This follows the feed's own build key (which survives a rename) to the new
/// name and moves the folder, the recorded version and the current selection with it.
///
/// Returns whether `config` changed (the caller saves it) and the lines to log.
pub fn adopt_renamed_ports(config: &mut AppConfig, builds: &[PortBuild]) -> (bool, Vec<String>) {
    adopt_renamed_ports_in(config, builds, &config::sources_dir())
}

fn adopt_renamed_ports_in(
    config: &mut AppConfig,
    builds: &[PortBuild],
    sources: &Path,
) -> (bool, Vec<String>) {
    let mut notes = Vec::new();
    let mut changed = false;
    let mut moved = false;

    for build in builds {
        let name = build.name.trim();
        if name.is_empty() || build.repo.trim().is_empty() {
            continue;
        }

        let key = if build.key.trim().is_empty() {
            model::repo_key(&build.repo)
        } else {
            build.key.trim().to_string()
        };
        let current_name = name.to_string();
        let previous = config.port_names.get(&key).cloned().unwrap_or_default();
        if previous == current_name {
            continue;
        }

        let current_id = model::port_folder_id(&current_name);
        // A port seen for the first time: take over a folder an older launcher made from the
        // repository name. A port seen before: the folder is named after its previous name.
        let from_id = if previous.is_empty() {
            let legacy = model::legacy_port_folder_id(&build.repo);
            sources.join(&legacy).is_dir().then_some(legacy)
        } else {
            Some(model::port_folder_id(&previous))
        };

        if let Some(from_id) = from_id.filter(|id| *id != current_id) {
            let from = sources.join(&from_id);
            let to = sources.join(&current_id);
            if from.is_dir() && !to.exists() {
                match std::fs::rename(&from, &to) {
                    Ok(()) => {
                        notes.push(format!(
                            "[..] {current_name} was renamed on Portwatch; its copy moved from sources\\{from_id} to sources\\{current_id}."
                        ));
                        if let Some(version) = config.installed_versions.remove(&from_id) {
                            config.installed_versions.insert(current_id.clone(), version);
                        }
                        if config.selected_runner_id == from_id {
                            config.selected_runner_id = current_id.clone();
                        }
                        moved = true;
                    }
                    Err(err) => {
                        // Keep the old name on record, so the next start tries the move again
                        // instead of forgetting where the installed copy is.
                        notes.push(format!(
                            "[!!] {current_name}: sources\\{from_id} could not be renamed to sources\\{current_id}: {err}"
                        ));
                        continue;
                    }
                }
            }
        }

        if !previous.is_empty() && config.picked_port.eq_ignore_ascii_case(&previous) {
            config.picked_port = current_name.clone();
            notes.push(format!("[..] Your picked port is now {current_name}."));
        }
        // Record the pick under the port's key too, so the next rename needs no name to match.
        if config.picked_port_key.trim().is_empty()
            && config.picked_port.eq_ignore_ascii_case(&current_name)
        {
            config.picked_port_key = key.clone();
        }

        config.port_names.insert(key, current_name);
        changed = true;
    }

    if moved {
        invalidate_exe_cache();
    }
    (changed, notes)
}

/// True when the runner's package ships its own launch script (CNF/larp does).
pub fn has_package_launch(profile: &RunnerProfile) -> bool {
    let exe = exe_path(profile);
    let dir = match Path::new(&exe).parent() {
        Some(dir) => dir,
        None => return false,
    };
    dir.join("launch.ps1").is_file()
}

pub fn delete_source(profile: &RunnerProfile) {
    let dir = source_dir(profile);
    if !dir.is_dir() {
        return;
    }

    // Git checkouts and unzipped releases can leave read-only files.
    if let Ok(entries) = walk_files(&dir) {
        for file in entries {
            if let Ok(meta) = std::fs::metadata(&file) {
                let mut permissions = meta.permissions();
                if permissions.readonly() {
                    permissions.set_readonly(false);
                    let _ = std::fs::set_permissions(&file, permissions);
                }
            }
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
    invalidate_exe_cache();
}

fn walk_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk_files(&path)?);
        } else {
            out.push(path);
        }
    }
    Ok(out)
}

/// Output folders a source build usually lands in, most likely first.
const BUILD_OUTPUT_FOLDERS: [&str; 8] = [
    "target\\release",
    "target\\debug",
    "build\\Release",
    "build\\Release\\bin",
    "build",
    "out",
    "bin\\Release",
    "x64\\Release",
];

fn is_build_noise(relative: &str) -> bool {
    relative.split(['\\', '/']).any(|part| {
        ["deps", "build", "incremental", "CMakeFiles"]
            .iter()
            .any(|noise| part.eq_ignore_ascii_case(noise))
    })
}

/// Looks for the binary a build just produced, preferring the exact name from the runner profile.
fn built_exe_for(profile: &RunnerProfile, dir: &Path) -> Option<(PathBuf, String)> {
    for relative in BUILD_OUTPUT_FOLDERS {
        let folder = dir.join(relative);
        let candidate = folder.join(profile.exe.trim());
        if candidate.is_file() {
            return Some((candidate, format!("{relative}\\{}", profile.exe.trim())));
        }
    }

    find_built_exe(dir).map(|path| {
        let name = Path::new(&path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        (PathBuf::from(path), name)
    })
}

/// Newest executable in the usual build folders, then anywhere in the tree.
pub fn find_built_exe(dir: &Path) -> Option<String> {
    if !dir.is_dir() {
        return None;
    }

    for relative in BUILD_OUTPUT_FOLDERS {
        let folder = dir.join(relative);
        if !folder.is_dir() {
            continue;
        }

        let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
        if let Ok(entries) = std::fs::read_dir(&folder) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
                    let modified = entry
                        .metadata()
                        .and_then(|meta| meta.modified())
                        .unwrap_or(std::time::UNIX_EPOCH);
                    if best.as_ref().map(|(best_time, _)| modified > *best_time).unwrap_or(true) {
                        best = Some((modified, path));
                    }
                }
            }
        }

        if let Some((_, path)) = best {
            return Some(path.to_string_lossy().to_string());
        }
    }

    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    if let Ok(files) = walk_files(dir) {
        for path in files {
            if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
                continue;
            }
            let relative = path
                .strip_prefix(dir)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            if is_build_noise(&relative) {
                continue;
            }
            let modified = std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().map(|(best_time, _)| modified > *best_time).unwrap_or(true) {
                best = Some((modified, path));
            }
        }
    }

    best.map(|(_, path)| path.to_string_lossy().to_string())
}

pub fn find_exe_in(dir: &Path) -> Option<String> {
    find_built_exe(dir)
}

/// The file with this exact name anywhere under `dir`, shallowest first.
///
/// A release can ship more than one executable (VODKA puts a GUI launcher beside `vodka.exe`), so
/// the profile's own `exe` name is used before the newest-files heuristic.
pub fn find_named_exe(dir: &Path, name: &str) -> Option<String> {
    let name = name
        .split(['/', '\\'])
        .filter(|part| !part.trim().is_empty())
        .next_back()
        .unwrap_or("")
        .trim();
    if name.is_empty() || !dir.is_dir() {
        return None;
    }

    let mut matches: Vec<PathBuf> = walk_files(dir)
        .ok()?
        .into_iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|file| file.to_string_lossy().eq_ignore_ascii_case(name))
        })
        .collect();

    matches.sort_by_key(|path| path.components().count());
    matches
        .first()
        .map(|path| path.to_string_lossy().to_string())
}

// ------------------------------------------------------------ launching

pub struct PackageLaunch {
    pub file: String,
    pub arguments: String,
    pub working_directory: PathBuf,
    pub description: String,
}

/// The game-folder file CNF reads, kept in step with the launcher's game folder.
fn write_game_dir_file(script: &Path, package_root: &Path, config: &AppConfig) {
    let game_folder = config.game_folder.trim().trim_matches('"').trim_end_matches('\\');
    if game_folder.is_empty() || !Path::new(game_folder).is_dir() {
        return;
    }

    let content = match std::fs::read_to_string(script) {
        Ok(text) => text,
        Err(_) => return,
    };
    if !content.to_ascii_lowercase().contains("game-dir.txt") {
        return;
    }

    let file = package_root.join("game-dir.txt");
    let current = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| text.lines().next().map(|line| line.trim().trim_end_matches('\\').to_string()))
        .unwrap_or_default();
    if current.eq_ignore_ascii_case(game_folder) {
        return;
    }

    let _ = std::fs::write(&file, format!("{game_folder}\r\n"));
}

/// CNF/larp ships series-x.cmd / series-s.cmd, both running bin\launch.ps1.
pub fn package_launch(
    profile: &RunnerProfile,
    config: &AppConfig,
    console: Option<&str>,
) -> Option<PackageLaunch> {
    let exe = exe_path(profile);
    let exe_dir = Path::new(&exe).parent()?.to_path_buf();
    let script = exe_dir.join("launch.ps1");
    if !script.is_file() {
        return None;
    }

    let package_root = exe_dir.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| exe_dir.clone());
    write_game_dir_file(&script, &package_root, config);

    let mode = console
        .map(|value| value.to_string())
        .or_else(|| config.console_mode.get(&profile.id).cloned())
        .unwrap_or_default();

    let cmd_script = package_root.join(if mode == "s" { "series-s.cmd" } else { "series-x.cmd" });
    if cmd_script.is_file() {
        // stdin is closed by the caller, so the wrapper's trailing `pause` returns when the game
        // closes: that is Windows' `<nul`. Wine's own cmd.exe runs the same script on Linux.
        #[cfg(windows)]
        let (file, arguments) = (
            "cmd.exe".to_string(),
            format!("/c call \"{}\" <nul", cmd_script.display()),
        );
        #[cfg(not(windows))]
        let (file, arguments) = (
            crate::sys::wine_program().to_string(),
            format!("cmd /c call \"{}\"", cmd_script.display()),
        );

        return Some(PackageLaunch {
            file,
            arguments,
            working_directory: package_root,
            description: format!(
                "Started with {}.",
                cmd_script.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            ),
        });
    }

    // Wine has no PowerShell, so on Linux the runner exe is started directly instead.
    #[cfg(not(windows))]
    return None;

    #[allow(unreachable_code)]
    let mut arguments = format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", script.display());
    if mode == "s" {
        arguments.push_str(" -SeriesS");
    }

    Some(PackageLaunch {
        file: "powershell.exe".to_string(),
        arguments,
        working_directory: package_root,
        description:
            "Started with the package's own launch.ps1 (the script behind series-x.cmd / series-s.cmd)."
                .to_string(),
    })
}

/// Command line, environment and a one-line summary for launching a runner.
pub fn build_launch(
    profile: &RunnerProfile,
    config: &AppConfig,
) -> (String, Vec<(String, String)>, String) {
    let mut env: Vec<(String, String)> = Vec::new();
    let mut extra: Vec<String> = Vec::new();
    let mut summary = String::new();

    let gpu = config.runner_gpu.get(&profile.id).cloned().unwrap_or_else(|| "off".into());
    if config.use_recommended && gpu != "off" {
        let set = profile
            .recommended
            .get(&gpu)
            .or_else(|| profile.recommended.get("both"));

        if let Some(set) = set {
            for item in &set.env {
                if !item.name.trim().is_empty() {
                    env.push((item.name.clone(), item.value.clone()));
                }
            }
            if let Some(args) = &set.args {
                if !args.trim().is_empty() {
                    extra.push(args.clone());
                }
            }
            summary = match &set.summary {
                Some(text) if !text.trim().is_empty() => format!("Recommended settings applied: {text}"),
                _ => "Recommended settings applied.".to_string(),
            };
        }
    }

    let mut args = profile
        .launch_args
        .replace("{gameExe}", &config.game_exe)
        .replace("{gameFolder}", &config.game_folder);

    if let Some(console_args) = &profile.console_args {
        let mode = config.console_mode.get(&profile.id).cloned().unwrap_or_else(|| "x".into());
        let switch = match mode.as_str() {
            "x" => console_args.x.clone(),
            "s" => console_args.s.clone(),
            _ => None,
        };
        if let Some(switch) = switch {
            if !switch.trim().is_empty() {
                extra.push(switch);
            }
        }
    }

    if !extra.is_empty() {
        args = format!("{} {}", args.trim_end(), extra.join(" "));
    }

    (args.trim().to_string(), env, summary)
}

// -------------------------------------------------------------- processes

/// Runs a process, forwarding stdout/stderr lines. Returns the exit code, or -1.
pub fn run_process(
    file: &str,
    arguments: &str,
    cwd: Option<&Path>,
    env: &[(String, String)],
    log_line: &(dyn Fn(String) + Send + Sync),
    cancel: &AtomicBool,
) -> i32 {
    if cancel.load(Ordering::SeqCst) {
        return -1;
    }

    let mut command = Command::new(file);
    crate::sys::arg_line(&mut command, arguments);
    run_command(command, cwd, env, log_line, cancel)
}

/// Runs one line through the platform shell: `cmd.exe /c` on Windows, `sh -c` on Linux.
pub fn run_shell_line(
    line: &str,
    cwd: Option<&Path>,
    log_line: &(dyn Fn(String) + Send + Sync),
    cancel: &AtomicBool,
) -> i32 {
    if cancel.load(Ordering::SeqCst) {
        return -1;
    }
    run_command(crate::sys::shell_command(line), cwd, &[], log_line, cancel)
}

fn run_command(
    mut command: Command,
    cwd: Option<&Path>,
    env: &[(String, String)],
    log_line: &(dyn Fn(String) + Send + Sync),
    cancel: &AtomicBool,
) -> i32 {
    crate::sys::quiet(&mut command);
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());

    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    for (key, value) in env {
        command.env(key, value);
    }

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => {
            log_line(format!(
                "[!!] {} is not installed or not on PATH.",
                command.get_program().to_string_lossy()
            ));
            return -1;
        }
    };

    // Scoped readers: stdout and stderr must be drained at the same time, and a build can
    // print thousands of lines before it exits.
    std::thread::scope(|scope| {
        let log = log_line;
        if let Some(stdout) = child.stdout.take() {
            scope.spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    log(line);
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            scope.spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    log(line);
                }
            });
        }

        loop {
            match child.try_wait() {
                Ok(Some(status)) => return status.code().unwrap_or(-1),
                Ok(None) => {}
                Err(_) => return -1,
            }

            if cancel.load(Ordering::SeqCst) {
                crate::sys::kill_tree(child.id());
                let _ = child.kill();
                return -1;
            }

            std::thread::sleep(Duration::from_millis(120));
        }
    })
}

/// A running game or runner, tracked so Stop can end the whole tree.
pub struct GameHandle {
    pub child: Child,
    pub name: String,
    pub package_root: Option<PathBuf>,
}

impl GameHandle {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}

/// The program and argument line that start a runner.
///
/// A Windows build runs directly on Windows. On Linux every port is a Windows exe, so Wine runs it.
fn launch_command(exe: &str, args: &str) -> (String, String) {
    #[cfg(windows)]
    {
        (exe.to_string(), args.to_string())
    }
    #[cfg(not(windows))]
    {
        (
            crate::sys::wine_program().to_string(),
            format!("\"{exe}\" {args}"),
        )
    }
}

/// Starts the runner with the game, exactly as the .NET launcher did.
pub fn spawn_game(
    profile: &RunnerProfile,
    config: &AppConfig,
    console: Option<&str>,
    log_line: Arc<dyn Fn(String) + Send + Sync>,
) -> Result<GameHandle, String> {
    let exe = exe_path(profile);
    if !Path::new(&exe).is_file() {
        return Err(format!("{} is not installed. Press Install to try again.", profile.name));
    }

    // GTA VI has no native Linux port, so every Portwatch build is a Windows exe and has to run
    // under Wine.
    if !crate::sys::IS_WINDOWS && !crate::sys::has_wine() {
        return Err(
            "Wine is not installed, so a Windows port cannot start. Install it with your package \
             manager (for example `sudo apt install wine`) and try again."
                .to_string(),
        );
    }

    let (args, env, summary) = build_launch(profile, config);
    let package = package_launch(profile, config, console);
    let exe_dir = Path::new(&exe)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(config::root);

    let mut command;
    let mut summary = summary;
    let package_root;

    if let Some(package) = package {
        log_line(format!("> \"{}\" {}", package.file, package.arguments));
        summary = if summary.trim().is_empty() {
            package.description
        } else {
            format!("{} {}", summary.trim(), package.description)
        };

        package_root = Some(package.working_directory.clone());
        command = Command::new(&package.file);
        crate::sys::arg_line(&mut command, &package.arguments);
        crate::sys::quiet(&mut command);
        command
            .current_dir(&package.working_directory)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null());
    } else {
        let cwd = if Path::new(&config.game_folder).is_dir() {
            PathBuf::from(&config.game_folder)
        } else {
            exe_dir
        };

        let (program, line) = launch_command(&exe, &args);
        log_line(format!("> \"{exe}\" {args}"));
        package_root = None;
        command = Command::new(&program);
        crate::sys::arg_line(&mut command, &line);
        crate::sys::quiet(&mut command);
        command
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in &env {
            command.env(key, value);
        }
    }

    if !summary.trim().is_empty() {
        log_line(format!("[..] {}", summary.trim()));
    }

    let mut child = command
        .spawn()
        .map_err(|err| format!("Could not start the runner: {err}"))?;

    if child.stdout.is_some() {
        if let Some(stdout) = child.stdout.take() {
            let log = log_line.clone();
            let name = profile.name.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    log(line);
                }
                let _ = name;
            });
        }
    }
    if child.stderr.is_some() {
        if let Some(stderr) = child.stderr.take() {
            let log = log_line.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    log(line);
                }
            });
        }
    }

    Ok(GameHandle {
        child,
        name: profile.name.clone(),
        package_root,
    })
}

pub fn stop_game(handle: &mut GameHandle) {
    crate::sys::kill_tree(handle.pid());

    let _ = handle.child.kill();
    let _ = handle.child.wait();
}

/// CNF writes the game's output to logs\play.log; show the end of it when a launch fails.
pub fn package_log_tail(root: &Path) -> Vec<String> {
    let log = root.join("logs").join("play.log");
    let text = match std::fs::read_to_string(&log) {
        Ok(text) => text,
        Err(_) => return Vec::new(),
    };

    let lines: Vec<String> = text.lines().map(|line| line.to_string()).collect();
    let start = lines.len().saturating_sub(15);
    let mut out = vec![format!("[..] {}:", log.display())];
    out.extend(lines[start..].iter().map(|line| format!("   {line}")));
    out
}

// ---------------------------------------------------------------- install

fn detect_build_commands(dir: &Path) -> Vec<String> {
    if dir.join("Cargo.toml").is_file() {
        return vec!["cargo build --release --workspace".to_string()];
    }
    if dir.join("CMakeLists.txt").is_file() {
        return vec![
            "cmake -S . -B build -DCMAKE_BUILD_TYPE=Release".to_string(),
            "cmake --build build --config Release".to_string(),
        ];
    }
    Vec::new()
}

fn is_present(dependency: &RunnerDependency, cancel: &AtomicBool) -> bool {
    let _ = cancel;
    let check = dependency.check.trim();
    if let Some(command) = check.strip_prefix("command:") {
        let exe = command.trim();
        if exe.is_empty() {
            return true;
        }
        return crate::sys::has_program(exe);
    }

    if check.eq_ignore_ascii_case("vsbuildtools") && !crate::sys::IS_WINDOWS {
        // Linux has no Visual Studio build tools; a GCC/Clang toolchain is the equivalent.
        return crate::sys::has_program("cc") || crate::sys::has_program("gcc") || crate::sys::has_program("clang");
    }

    if check.eq_ignore_ascii_case("vsbuildtools") {
        let program_files_x86 = std::env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
        let vswhere = Path::new(&program_files_x86)
            .join("Microsoft Visual Studio")
            .join("Installer")
            .join("vswhere.exe");
        return vswhere.is_file();
    }

    true
}

fn ensure_dependency(
    dependency: &RunnerDependency,
    log_line: &(dyn Fn(String) + Send + Sync),
    cancel: &AtomicBool,
) -> bool {
    if is_present(dependency, cancel) {
        log_line(format!("[ok] {}", dependency.name));
        return true;
    }

    if !crate::sys::IS_WINDOWS {
        // There is no winget here, and installing system packages needs the administrator, so the
        // launcher gives the exact command instead of running it.
        let tool = dependency
            .check
            .trim()
            .strip_prefix("command:")
            .unwrap_or(dependency.name.as_str())
            .trim()
            .to_string();
        log_line(format!(
            "[!!] {} is missing. Install it with: {}",
            dependency.name,
            crate::sys::package_hint(&tool)
        ));
        return false;
    }

    if dependency.winget_id.trim().is_empty() {
        log_line(format!("[!!] {} is missing and has no winget id.", dependency.name));
        return false;
    }

    log_line(format!("[..] {}: installing with winget", dependency.name));
    let args = format!(
        "install --id {} -e --silent --accept-package-agreements --accept-source-agreements {}",
        dependency.winget_id,
        dependency.winget_override.clone().unwrap_or_default()
    );

    let code = run_process("winget", args.trim(), None, &[], log_line, cancel);
    if code != 0 {
        log_line(format!(
            "[!!] winget could not install {} (exit {code}).",
            dependency.name
        ));
        return false;
    }

    if !is_present(dependency, cancel) {
        log_line(format!(
            "[..] {} was installed; you may need to restart the launcher.",
            dependency.name
        ));
    }

    true
}

fn git_head(dir: &Path, short: bool, cancel: &AtomicBool) -> String {
    if !dir.is_dir() {
        return String::new();
    }

    let lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = lines.clone();
    let log_line = move |line: String| {
        if let Ok(mut guard) = sink.lock() {
            guard.push(line);
        }
    };

    let args = if short { "rev-parse --short HEAD" } else { "rev-parse HEAD" };
    let code = run_process("git", args, Some(dir), &[], &log_line, cancel);
    if code != 0 {
        return String::new();
    }

    lines
        .lock()
        .ok()
        .and_then(|guard| guard.first().cloned())
        .unwrap_or_default()
}

/// Downloads/updates the source and builds it. Returns (ready, recorded version).
pub fn install_or_update(
    profile: &RunnerProfile,
    log_line: &(dyn Fn(String) + Send + Sync),
    cancel: &AtomicBool,
) -> (bool, Option<String>) {
    if profile.git_url.trim().is_empty() {
        log_line(format!(
            "[!!] {}: no repository URL is set in Data\\runners.json.",
            profile.name
        ));
        return (false, None);
    }

    let dir = source_dir(profile);
    invalidate_exe_cache();

    let mut version = None;
    let has_source = dir.join(".git").is_dir();
    let release_installed = dir.join(RELEASE_MARKER).is_file();

    if !has_source || release_installed || !is_installed(profile) {
        if let Some(tag) = net::install_runner_release(profile, &dir, log_line, cancel) {
            invalidate_exe_cache();
            log_line(format!("[ok] {} is ready (GitHub release {tag}).", profile.name));
            return (true, Some(tag));
        }

        if release_installed && is_installed(profile) {
            log_line(format!(
                "[..] {}: release update failed; keeping the installed release.",
                profile.name
            ));
            return (true, Some(read_release_tag(&dir)));
        }
    }

    log_line(format!("=== {}: requirements ===", profile.name));
    for dependency in &profile.dependencies {
        if !ensure_dependency(dependency, log_line, cancel) {
            return (false, None);
        }
    }

    if dir.join(".git").is_dir() {
        log_line("=== Source: git pull --ff-only ===".to_string());
        if run_process("git", "pull --ff-only", Some(&dir), &[], log_line, cancel) != 0 {
            if cancel.load(Ordering::SeqCst) {
                return (false, None);
            }
            log_line("[!!] git pull failed.".to_string());
            return (false, None);
        }
    } else {
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(parent) = dir.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        log_line("=== Source: git clone (full repository) ===".to_string());
        let args = format!("clone \"{}\" \"{}\"", profile.git_url, dir.display());
        if run_process("git", &args, None, &[], log_line, cancel) != 0 {
            if cancel.load(Ordering::SeqCst) {
                return (false, None);
            }
            log_line("[!!] git clone failed.".to_string());
            return (false, None);
        }
    }

    invalidate_exe_cache();

    let revision = git_head(&dir, true, cancel);
    if !revision.is_empty() {
        version = Some(revision);
    }

    let commands = if profile.build_commands.is_empty() {
        detect_build_commands(&dir)
    } else {
        profile.build_commands.clone()
    };

    if commands.is_empty() {
        log_line(format!(
            "[ok] {}: nothing to build (no Cargo.toml or CMakeLists.txt at the repository root).",
            profile.name
        ));
        return (is_installed(profile), version);
    }

    for command in commands {
        log_line(format!("> {command}"));
        let code = run_shell_line(&command, Some(&dir), log_line, cancel);
        if code != 0 {
            if cancel.load(Ordering::SeqCst) {
                return (false, None);
            }
            log_line(format!("[!!] Build command failed (exit {code})."));
            return (false, None);
        }
    }

    invalidate_exe_cache();

    // A source build leaves the binary in target\release (or another output folder), while the launcher
    // looks for it beside the source root - the same place a GitHub release download puts it.
    if !is_installed(profile) && !profile.exe.trim().is_empty() {
        if let Some((built, relative)) = built_exe_for(profile, &dir) {
            let target = dir.join(profile.exe.replace('/', "\\"));
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::copy(&built, &target) {
                Ok(_) => {
                    invalidate_exe_cache();
                    log_line(format!(
                        "[ok] {}: copied {relative} to the runner folder.",
                        profile.name
                    ));
                }
                Err(err) => log_line(format!(
                    "[!!] Could not copy the built runner into place: {err}"
                )),
            }
        }
    }

    if !is_installed(profile) {
        log_line(format!(
            "[!!] Build finished but no executable was found for {}. Set 'exe' in Data\\runners.json if it builds elsewhere.",
            profile.name
        ));
        return (false, version);
    }

    log_line(format!("[ok] {} is ready.", profile.name));
    (true, version)
}

/// Compares the installed revision with the repository HEAD.
pub fn check_for_update(profile: &RunnerProfile) -> (String, bool) {
    let dir = source_dir(profile);
    let cancel = AtomicBool::new(false);

    if !dir.join(".git").is_dir() {
        if !dir.is_dir() {
            return ("Install the runner first.".to_string(), false);
        }

        let installed = read_release_tag(&dir);
        if installed.is_empty() {
            return ("Install the runner first.".to_string(), false);
        }

        let release = net::latest_runner_release(net::release_url(profile));
        return match release {
            None => ("No GitHub releases found.".to_string(), false),
            Some(release) if release.tag.eq_ignore_ascii_case(&installed) => {
                (format!("Up to date (release {}).", release.tag), false)
            }
            Some(release) => (
                format!("Update available: GitHub release {}.", release.tag),
                true,
            ),
        };
    }

    let local = git_head(&dir, false, &cancel);
    if local.is_empty() {
        return ("Unknown revision.".to_string(), false);
    }

    let lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = lines.clone();
    let log_line = move |line: String| {
        if let Ok(mut guard) = sink.lock() {
            guard.push(line);
        }
    };

    let args = format!("ls-remote \"{}\" HEAD", profile.git_url);
    if run_process("git", &args, None, &[], &log_line, &cancel) != 0 {
        return ("Could not reach the repository.".to_string(), false);
    }

    let remote = lines
        .lock()
        .ok()
        .and_then(|guard| {
            guard
                .iter()
                .map(|line| line.trim().to_string())
                .find(|line| line.len() >= 40 && line[..40].chars().all(|c| c.is_ascii_hexdigit()))
                .map(|line| line[..40].to_string())
        })
        .unwrap_or_default();

    if remote.is_empty() {
        return ("Unknown remote revision.".to_string(), false);
    }

    if local.eq_ignore_ascii_case(&remote) {
        ("Up to date.".to_string(), false)
    } else {
        ("Update available: the source changed upstream.".to_string(), true)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_release_starts_the_exe_its_profile_names() {
        let dir = std::env::temp_dir().join(format!("vi-named-exe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("nested")).expect("temp dir");

        // A GUI launcher beside the runner: the newest-file search would take either one.
        std::fs::write(dir.join("vodka-launcher.exe"), b"stub").expect("stub exe");
        std::fs::write(dir.join("nested").join("vodka.exe"), b"stub").expect("stub exe");

        let found = find_named_exe(&dir, "vodka.exe").expect("the named exe is found");
        assert!(
            Path::new(&found).ends_with("nested".to_string() + std::path::MAIN_SEPARATOR_STR + "vodka.exe"),
            "found {found}"
        );
        assert_eq!(find_named_exe(&dir, "missing.exe"), None);
        assert_eq!(find_named_exe(&dir, ""), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_build_is_found_by_its_profile_exe_name() {
        let mut profile: RunnerProfile =
            serde_json::from_str::<Vec<RunnerProfile>>(include_str!("../assets/runners.json"))
                .expect("runners.json parses")
                .remove(0);
        profile.exe = "darner.exe".to_string();

        let dir = std::env::temp_dir().join(format!("vi-built-exe-{}", std::process::id()));
        let release = dir.join("target").join("release");
        std::fs::create_dir_all(&release).expect("temp dir");
        std::fs::write(release.join("darner.exe"), b"stub").expect("stub exe");

        let (path, relative) = built_exe_for(&profile, &dir).expect("the built exe is found");
        assert_eq!(path, release.join("darner.exe"));
        assert_eq!(relative, r"target\release\darner.exe");

        let target = dir.join(&profile.exe);
        std::fs::copy(&path, &target).expect("copy into place");
        assert!(target.is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn port(key: &str, name: &str, repo: &str) -> PortBuild {
        PortBuild {
            key: key.to_string(),
            name: name.to_string(),
            repo: repo.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn a_renamed_port_takes_its_installed_copy_with_it() {
        let sources = std::env::temp_dir().join(format!("vi-port-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sources);

        // The port the launcher already knows, with its built copy in a folder named after it.
        let old_id = model::port_folder_id("Old Name");
        std::fs::create_dir_all(sources.join(&old_id)).expect("temp dir");
        std::fs::write(sources.join(&old_id).join("victory.exe"), b"stub").expect("stub exe");

        let mut config = AppConfig::default();
        config
            .port_names
            .insert("oldname".to_string(), "Old Name".to_string());
        config.picked_port = "Old Name".to_string();
        config.picked_port_key = "oldname".to_string();
        config.selected_runner_id = old_id.clone();
        config
            .installed_versions
            .insert(old_id.clone(), "abc1234".to_string());

        // Portwatch renamed the port; the feed's own build key stayed the same.
        let builds = [port("oldname", "New Name", "someone/oldrepo")];
        let (changed, notes) = adopt_renamed_ports_in(&mut config, &builds, &sources);

        assert!(changed);
        assert!(
            !sources.join(&old_id).is_dir(),
            "the old folder is gone: {notes:?}"
        );
        let moved = sources.join(model::port_folder_id("New Name"));
        assert!(
            moved.join("victory.exe").is_file(),
            "the built copy moved with it"
        );
        assert_eq!(config.selected_runner_id, model::port_folder_id("New Name"));
        assert_eq!(config.installed_versions[&config.selected_runner_id], "abc1234");
        assert_eq!(config.picked_port, "New Name");
        assert!(notes.iter().any(|note| note.contains("was renamed")));

        // A second rename — now also to a new repository — follows the folder again rather than
        // starting from scratch, because the port's key is already on record.
        let builds = [port("oldname", "Newest Name", "someone/newrepo")];
        let (changed, _) = adopt_renamed_ports_in(&mut config, &builds, &sources);
        assert!(changed);
        let renamed = sources.join(model::port_folder_id("Newest Name"));
        assert!(
            renamed.join("victory.exe").is_file(),
            "the copy followed the second name"
        );
        assert!(!moved.is_dir(), "the folder for the previous name is gone");
        assert_eq!(config.picked_port, "Newest Name");

        // An unchanged name leaves the folder alone.
        let (changed, notes) = adopt_renamed_ports_in(&mut config, &builds, &sources);
        assert!(!changed);
        assert!(notes.is_empty());

        let _ = std::fs::remove_dir_all(&sources);
    }

    #[test]
    fn an_install_named_after_its_repository_is_adopted() {
        let sources = std::env::temp_dir().join(format!("vi-port-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sources);

        // What a launcher before this change left behind: the folder is named after the repo.
        let legacy = model::legacy_port_folder_id("someone/oldrepo");
        std::fs::create_dir_all(sources.join(&legacy)).expect("temp dir");
        std::fs::write(sources.join(&legacy).join("victory.exe"), b"stub").expect("stub exe");

        let mut config = AppConfig::default();
        config.selected_runner_id = legacy.clone();
        config
            .installed_versions
            .insert(legacy.clone(), "abc1234".to_string());

        let builds = [port("someport", "Some Port", "someone/oldrepo")];
        let (_changed, notes) = adopt_renamed_ports_in(&mut config, &builds, &sources);

        let adopted = model::port_folder_id("Some Port");
        assert!(
            sources.join(&adopted).join("victory.exe").is_file(),
            "the old install is adopted: {notes:?}"
        );
        assert!(!sources.join(&legacy).is_dir());
        assert_eq!(config.selected_runner_id, adopted);
        assert_eq!(config.installed_versions[&adopted], "abc1234");

        let _ = std::fs::remove_dir_all(&sources);
    }
}
