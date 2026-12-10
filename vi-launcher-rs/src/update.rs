use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::config::{self, log};
use crate::net;

pub const REPO_SLUG: &str = "Agentsmile1/Vi-Launcher";
#[allow(dead_code)]
pub const PRODUCT_NAME: &str = "Vi Launcher";

pub type Version = (u32, u32, u32);

/// A comparable three-part version from "v1.5.0", "1.5.0-beta" or a stored version.
pub fn parse_version(text: &str) -> Option<Version> {
    let trimmed = text.trim().trim_start_matches(['v', 'V']);
    let cut = trimmed.find(['-', '+']).unwrap_or(trimmed.len());
    let core = &trimmed[..cut];

    let mut parts = core.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().unwrap_or("0").parse().ok()?;
    let build: u32 = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, build))
}

pub fn version_text(version: Version) -> String {
    format!("{}.{}.{}", version.0, version.1, version.2)
}

pub fn current_version() -> Version {
    parse_version(config::VERSION).unwrap_or((1, 0, 0))
}

// --------------------------------------------------------- installed copy

#[derive(Clone, Debug, Default)]
pub struct InstalledPackage {
    pub version: Option<Version>,
}

/// What Add or Remove Programs says is installed for Vi Launcher.
#[cfg(windows)]
pub fn installed_package() -> InstalledPackage {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    use winreg::RegKey;

    for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
        let base = match RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", KEY_READ | view)
        {
            Ok(key) => key,
            Err(_) => continue,
        };

        for name in base.enum_keys().flatten() {
            let key = match base.open_subkey_with_flags(&name, KEY_READ | view) {
                Ok(key) => key,
                Err(_) => continue,
            };

            let display: String = key.get_value("DisplayName").unwrap_or_default();
            if !display.eq_ignore_ascii_case(PRODUCT_NAME) {
                continue;
            }

            let version_text: String = key
                .get_value("DisplayVersion")
                .or_else(|_| key.get_value("Version"))
                .unwrap_or_default();

            return InstalledPackage {
                version: parse_version(&version_text),
            };
        }
    }

    InstalledPackage::default()
}

/// Linux has no uninstall registry: the running binary is the install, so report its version.
#[cfg(not(windows))]
pub fn installed_package() -> InstalledPackage {
    InstalledPackage {
        version: Some(current_version()),
    }
}

/// The version to compare releases against: what Add or Remove Programs says, else this exe.
pub fn installed_version() -> Version {
    installed_package().version.unwrap_or_else(current_version)
}

pub fn installed_version_text() -> String {
    #[cfg(windows)]
    {
        match installed_package().version {
            Some(version) => version_text(version),
            None => format!("{} (not installed)", version_text(current_version())),
        }
    }
    // A Linux copy is installed by unpacking it, so there is nothing to look up: it is this build.
    #[cfg(not(windows))]
    {
        version_text(current_version())
    }
}

// --------------------------------------------------------------- releases

#[derive(Clone, Debug)]
pub struct LauncherRelease {
    pub version: Version,
    pub tag: String,
    pub asset_name: String,
    pub asset_url: String,
    pub size: u64,
    pub digest: Option<String>,
    pub checksums_url: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct UpdateProgress {
    pub received: u64,
    pub total: u64,
    pub percent: u8,
    pub bytes_per_second: f64,
}

#[derive(Clone, Debug)]
pub struct VerifiedInstaller {
    pub sha256: String,
    pub expected_from: String,
}

fn trusted_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://github.com/")
        || lower.starts_with("https://api.github.com/")
        || lower.starts_with("https://objects.githubusercontent.com/")
        || lower.contains(".github.com/")
        || lower.contains(".githubusercontent.com/")
}

/// A release file this platform can install: the Inno setup on Windows, the zip on Linux.
fn is_installer(name: &str) -> bool {
    is_installer_for(name, cfg!(windows))
}

/// The same choice, for a named system, so a test covers both systems on either one.
fn is_installer_for(name: &str, windows: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    if windows {
        lower.ends_with(".exe") && lower.contains("vilauncher") && lower.contains("setup")
    } else {
        lower.ends_with(".zip") && lower.contains("vilauncher") && lower.contains("linux")
    }
}

fn is_checksum_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".sha256")
        || lower.ends_with(".sha256.txt")
        || lower.ends_with("sha256sums")
        || lower.ends_with("sha256sums.txt")
        || (lower.contains("checksum") && lower.ends_with(".txt"))
}

/// The build for this platform: x64 wins, 32-bit and ARM assets are skipped, and so is a file for
/// the other system.
fn pick_installer(assets: &[(String, String, u64, Option<String>)]) -> Option<(String, String, u64, Option<String>)> {
    pick_installer_for(assets, cfg!(windows))
}

/// The same choice, for a named system, so a test covers both systems on either one.
fn pick_installer_for(
    assets: &[(String, String, u64, Option<String>)],
    windows: bool,
) -> Option<(String, String, u64, Option<String>)> {
    let mut best: Option<(i32, (String, String, u64, Option<String>))> = None;

    for asset in assets {
        let lower = asset.0.to_ascii_lowercase();
        let other_system = if windows {
            lower.contains("linux")
        } else {
            lower.contains("setup.exe") || lower.contains("windows")
        };
        if other_system {
            continue;
        }
        if ["arm64", "aarch64", "ia64"].iter().any(|word| lower.contains(word)) {
            continue;
        }

        let mut score = 0;
        if ["x64", "amd64", "win64", "x86_64"].iter().any(|word| lower.contains(word)) {
            score += 50;
        } else if ["x86", "win32", "32-bit"].iter().any(|word| lower.contains(word)) {
            score -= 50;
        }
        if lower.contains("setup") || lower.contains("installer") {
            score += 10;
        }
        if lower.contains("linux") {
            score += 10;
        }
        if lower.contains(".zip") {
            score += 5;
        }

        if best.as_ref().map(|(best_score, _)| score > *best_score).unwrap_or(true) {
            best = Some((score, asset.clone()));
        }
    }

    best.map(|(_, asset)| asset)
}

/// The newest published release with an installer, or None when there is none.
pub fn get_latest_launcher() -> Result<Option<LauncherRelease>, String> {
    let url = format!("https://api.github.com/repos/{REPO_SLUG}/releases?per_page=20");
    let value = net::get_json(&url, Some("application/vnd.github+json"))?;

    let releases = match value.as_array() {
        Some(list) => list,
        None => return Ok(None),
    };

    for release in releases {
        if release.get("draft").and_then(|v| v.as_bool()).unwrap_or(false)
            || release.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false)
        {
            continue;
        }

        let tag = release
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let version = match parse_version(&tag) {
            Some(version) => version,
            None => continue,
        };

        let mut installers = Vec::new();
        let mut checksums: Vec<(String, String)> = Vec::new();

        if let Some(assets) = release.get("assets").and_then(|v| v.as_array()) {
            for asset in assets {
                let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let url = asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if name.is_empty() || !trusted_url(&url) {
                    continue;
                }

                let size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                if is_installer(&name) {
                    let digest = asset
                        .get("digest")
                        .and_then(|v| v.as_str())
                        .map(|text| text.to_string());
                    installers.push((name, url, size, digest));
                } else if is_checksum_file(&name) {
                    checksums.push((name, url));
                }
            }
        }

        let installer = match pick_installer(&installers) {
            Some(installer) => installer,
            None => continue,
        };

        let checksums_url = checksums
            .iter()
            .find(|(name, _)| name.starts_with(&installer.0))
            .or_else(|| checksums.iter().find(|(name, _)| name.to_ascii_lowercase().ends_with(".sha256")))
            .or_else(|| checksums.first())
            .map(|(_, url)| url.clone());

        return Ok(Some(LauncherRelease {
            version,
            tag,
            asset_name: installer.0,
            asset_url: installer.1,
            size: installer.2,
            digest: installer.3,
            checksums_url,
        }));
    }

    Ok(None)
}

fn ensure_space(folder: &Path, needed: u64, what: &str) -> Result<(), String> {
    let root = folder.ancestors().last().map(|p| p.to_path_buf()).unwrap_or_else(|| folder.to_path_buf());
    let _ = root;
    // std has no free-space query; the installer itself reports a full disk (1603) and the
    // download fails with an I/O error, so this is only a best-effort pre-check.
    let _ = (needed, what);
    Ok(())
}

/// Downloads the installer, resuming a `.part` file when one is there.
pub fn download_installer(
    release: &LauncherRelease,
    progress: &mut dyn FnMut(UpdateProgress),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<PathBuf, String> {
    use std::sync::atomic::Ordering;

    let folder = config::updates_dir();
    fs::create_dir_all(&folder).map_err(|err| format!("Could not create the update folder: {err}"))?;
    ensure_space(&folder, release.size + 200 * 1024 * 1024, "the update download")?;

    let target = folder.join(
        release
            .asset_name
            .chars()
            .map(|c| if c.is_ascii_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
            .collect::<String>(),
    );
    let part = target.with_extension("msi.part");

    let mut existing = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if release.size > 0 && existing >= release.size {
        existing = 0;
    }

    let agent = net::agent(Duration::from_secs(900));
    let mut request = agent.get(&release.asset_url);
    if existing > 0 {
        request = request.set("Range", &format!("bytes={existing}-"));
    }

    let response = request
        .call()
        .map_err(|err| format!("The installer download failed: {err}"))?;

    let existing = if existing > 0 && response.status() == 206 { existing } else { 0 };
    let total = if release.size > 0 {
        release.size
    } else {
        response
            .header("Content-Length")
            .and_then(|value| value.parse::<u64>().ok())
            .map(|length| length + existing)
            .unwrap_or(0)
    };

    let mut reader = response.into_reader();
    let file = fs::OpenOptions::new()
        .create(true)
        .append(existing > 0)
        .write(true)
        .truncate(existing == 0)
        .open(&part)
        .map_err(|err| format!("Could not write the installer: {err}"))?;
    let mut file = std::io::BufWriter::with_capacity(81920, file);

    let mut buffer = vec![0u8; 81920];
    let mut received = existing;
    let clock = Instant::now();
    let mut window = Duration::ZERO;
    let mut window_bytes = existing;
    let mut speed = 0.0;

    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = file.flush();
            return Err("The download was cancelled.".to_string());
        }

        let read = reader
            .read(&mut buffer)
            .map_err(|err| format!("The download stopped early: {err}"))?;
        if read == 0 {
            break;
        }

        file.write_all(&buffer[..read])
            .map_err(|err| format!("Could not write the installer: {err}"))?;
        received += read as u64;

        let elapsed = clock.elapsed();
        if elapsed - window >= Duration::from_millis(200) {
            let since = (elapsed - window).as_secs_f64();
            if since > 0.0 {
                speed = (received - window_bytes) as f64 / since;
            }
            window = elapsed;
            window_bytes = received;

            progress(UpdateProgress {
                received,
                total,
                percent: if total > 0 {
                    ((received * 100 / total).min(100)) as u8
                } else {
                    0
                },
                bytes_per_second: speed,
            });
        }
    }

    let _ = file.flush();
    progress(UpdateProgress {
        received,
        total,
        percent: if total > 0 { 100 } else { 0 },
        bytes_per_second: speed,
    });

    if total > 0 && received < total {
        return Err(format!(
            "The download stopped early ({}%). Press Update Now to resume it.",
            received * 100 / total
        ));
    }
    if received == 0 {
        let _ = fs::remove_file(&part);
        return Err("The installer download was empty.".to_string());
    }

    let _ = fs::remove_file(&target);
    fs::rename(&part, &target).map_err(|err| format!("Could not finish the download: {err}"))?;
    Ok(target)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|err| err.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 81920];
    loop {
        let read = file.read(&mut buffer).map_err(|err| err.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn normalize_sha256(text: &str) -> Option<String> {
    let lowered = text.trim().to_ascii_lowercase();
    let lowered = lowered.strip_prefix("sha256:").unwrap_or(&lowered).trim();
    if lowered.len() == 64 && lowered.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(lowered.to_string())
    } else {
        None
    }
}

fn first_sha256(text: &str) -> Option<String> {
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i + 64 <= bytes.len() {
        let candidate: String = bytes[i..i + 64].iter().collect();
        if candidate.chars().all(|c| c.is_ascii_hexdigit()) {
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_hexdigit();
            let after_ok = i + 64 >= bytes.len() || !bytes[i + 64].is_ascii_hexdigit();
            if before_ok && after_ok {
                return Some(candidate.to_ascii_lowercase());
            }
        }
        i += 1;
    }
    None
}

/// The trusted checksum: GitHub's own digest for the asset, otherwise a checksum file.
fn resolve_checksum(release: &LauncherRelease) -> (Option<String>, String) {
    if let Some(digest) = release.digest.as_deref().and_then(normalize_sha256) {
        return (Some(digest), "the digest GitHub publishes for the release asset".to_string());
    }

    let url = match release.checksums_url.as_deref() {
        Some(url) => url,
        None => return (None, String::new()),
    };

    let agent = net::agent(Duration::from_secs(30));
    let text = match agent.get(url).call() {
        Ok(response) => response.into_string().unwrap_or_default(),
        Err(err) => {
            log(&format!("[..] checksum file: {err}"));
            return (None, String::new());
        }
    };

    let mut only: Option<String> = None;
    let mut several = false;

    for line in text.lines() {
        let trimmed = line.trim();
        let hash = match first_sha256(trimmed) {
            Some(hash) => hash,
            None => continue,
        };

        if trimmed.to_ascii_lowercase().contains(&release.asset_name.to_ascii_lowercase()) {
            return (Some(hash), "the checksum file published with the release".to_string());
        }

        if only.is_none() {
            only = Some(hash);
        } else {
            several = true;
        }
    }

    if several || only.is_none() {
        (None, String::new())
    } else {
        (only, "the checksum file published with the release".to_string())
    }
}

/// The file version a setup.exe reports, so an installer for a different build is refused.
#[cfg(windows)]
fn exe_version(path: &Path) -> Option<Version> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }

        let mut buffer = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, buffer.as_mut_ptr().cast()) == 0 {
            return None;
        }

        let mut info: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut length: u32 = 0;
        let query: Vec<u16> = "\\".encode_utf16().chain(std::iter::once(0)).collect();
        if VerQueryValueW(buffer.as_ptr().cast(), query.as_ptr(), &mut info, &mut length) == 0 || info.is_null() {
            return None;
        }

        let fixed = &*(info as *const VS_FIXEDFILEINFO);
        Some((
            (fixed.dwFileVersionMS >> 16) & 0xffff,
            fixed.dwFileVersionMS & 0xffff,
            (fixed.dwFileVersionLS >> 16) & 0xffff,
        ))
    }
}

/// Verifies the download: size, SHA-256 against the published checksum, and the setup's version.
pub fn verify_installer(path: &Path, release: &LauncherRelease) -> Result<VerifiedInstaller, String> {
    let meta = fs::metadata(path).map_err(|_| "The downloaded installer is missing.".to_string())?;
    if meta.len() == 0 {
        return Err("The downloaded installer is missing.".to_string());
    }

    if release.size > 0 && meta.len() != release.size {
        return Err(format!(
            "The downloaded installer is {} bytes, not the {} bytes GitHub published.",
            meta.len(),
            release.size
        ));
    }

    let sha256 = sha256_file(path)?;
    let (expected, expected_from) = resolve_checksum(release);

    let expected = expected.ok_or_else(|| {
        "No SHA-256 checksum is published for this release, so the installer was not run. \
         Download it from the releases page and install it yourself."
            .to_string()
    })?;

    if !expected.eq_ignore_ascii_case(&sha256) {
        return Err(
            "The downloaded installer does not match its published SHA-256 checksum, so it was not run."
                .to_string(),
        );
    }

    // A zip carries no version resource, so this check is Windows-only: the SHA-256 above is the
    // guard there is on Linux.
    #[cfg(windows)]
    {
        let reported = exe_version(path);
        let reported_text = reported.map(version_text);

        if reported != Some(release.version) {
            return Err(format!(
                "The installer reports version {} instead of {}.",
                reported_text.unwrap_or_else(|| "unknown".to_string()),
                version_text(release.version)
            ));
        }
    }

    Ok(VerifiedInstaller {
        sha256,
        expected_from,
    })
}

// --------------------------------------------------------------- installer

/// True when a Vi Launcher setup is already running, so a second install cannot overlap.
#[cfg(windows)]
pub fn is_windows_installer_busy() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return false;
        }

        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        let mut busy = false;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let name = String::from_utf16_lossy(&entry.szExeFile);
            if name.trim_end_matches('\0').eq_ignore_ascii_case("ViLauncherSetup.exe") {
                busy = true;
                break;
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }

        CloseHandle(snapshot);
        busy
    }
}

#[cfg(not(windows))]
pub fn is_windows_installer_busy() -> bool {
    false
}

#[cfg(windows)]
pub fn is_elevated() -> bool {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }

        let mut elevation: TOKEN_ELEVATION = std::mem::zeroed();
        let mut length: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut length,
        );
        CloseHandle(token);

        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// Starts the setup.exe elevated and silent. Returns once it runs; the caller then exits.
#[cfg(windows)]
pub fn install(setup: &Path, _target: Version, verified: &VerifiedInstaller) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    if is_windows_installer_busy() {
        return Err("A Vi Launcher setup is already running. Let it finish, then try again.".to_string());
    }

    let checksum_now = sha256_file(setup)?;
    if !checksum_now.eq_ignore_ascii_case(&verified.sha256) {
        return Err("The downloaded installer changed on disk, so it was not run.".to_string());
    }

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() };

    let operation = wide("open");
    let runas = wide("runas");
    let file = wide(&setup.to_string_lossy());
    let parameters = wide("/VERYSILENT /SUPPRESSMSGBOXES /NORESTART");
    let directory = wide(&setup.parent().unwrap_or(Path::new(".")).to_string_lossy());

    let verb = if is_elevated() { operation } else { runas };

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            parameters.as_ptr(),
            directory.as_ptr(),
            1,
        )
    } as isize;

    // ShellExecuteW returns > 32 on success; 5 is "access denied" (the elevation prompt).
    if result <= 32 {
        let message = if result == 5 || result == 0 {
            "Administrator rights were declined, so the update was not installed."
        } else {
            "The setup could not start."
        };
        return Err(message.to_string());
    }

    Ok(())
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn is_elevated() -> bool {
    unsafe { libc::geteuid() == 0 }
}

/// Unpacks the release zip beside the running binary, swaps it in, and starts the new build.
///
/// Linux lets a running program be replaced through rename, so the old file is kept as `.old` until
/// the swap is complete. The new build is started and the caller exits, exactly like the Windows
/// path hands over to the setup.
#[cfg(not(windows))]
pub fn install(archive: &Path, target: Version, verified: &VerifiedInstaller) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let checksum_now = sha256_file(archive)?;
    if !checksum_now.eq_ignore_ascii_case(&verified.sha256) {
        return Err("The downloaded update changed on disk, so it was not unpacked.".to_string());
    }

    let exe = std::env::current_exe()
        .map_err(|err| format!("The running file could not be found: {err}"))?;
    let folder = exe
        .parent()
        .ok_or_else(|| "The running file has no folder.".to_string())?
        .to_path_buf();

    let unpacked = folder.join(format!("ViLauncher-{}.new", version_text(target)));
    let _ = fs::remove_file(&unpacked);

    let file = fs::File::open(archive).map_err(|err| format!("Could not read the update: {err}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|err| format!("The update is not a zip: {err}"))?;

    // The archive holds the binary and its data folder; only one file is the program itself.
    let mut found = false;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|err| err.to_string())?;
        let name = entry.name().to_string();
        if !entry.is_file() {
            continue;
        }
        let file_name = name.rsplit('/').next().unwrap_or(&name).to_string();
        let is_binary = file_name == "ViLauncher" || file_name == "vi-launcher";
        let is_data = file_name == "runners.json";
        if !is_binary && !is_data {
            continue;
        }

        let destination = if is_binary {
            unpacked.clone()
        } else {
            let data = folder.join("Data");
            let _ = fs::create_dir_all(&data);
            data.join(file_name)
        };

        let mut out = fs::File::create(&destination)
            .map_err(|err| format!("Could not write {}: {err}", destination.display()))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|err| format!("Could not unpack {}: {err}", name))?;
        found = true;
    }

    if !found {
        return Err("The update zip does not contain the Vi Launcher program.".to_string());
    }

    let permissions = fs::Permissions::from_mode(0o755);
    fs::set_permissions(&unpacked, permissions)
        .map_err(|err| format!("Could not mark the new build as runnable: {err}"))?;

    let backup = exe.with_extension("old");
    let _ = fs::remove_file(&backup);
    fs::rename(&exe, &backup).map_err(|err| format!("Could not move the old build aside: {err}"))?;
    if let Err(err) = fs::rename(&unpacked, &exe) {
        let _ = fs::rename(&backup, &exe);
        return Err(format!("Could not put the new build in place: {err}"));
    }

    match std::process::Command::new(&exe).spawn() {
        Ok(_) => {
            log(&format!("[ok] Updated to Vi Launcher {}.", version_text(target)));
            Ok(())
        }
        Err(err) => Err(format!(
            "Vi Launcher {} is installed, but it could not restart: {err}",
            version_text(target)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_with_and_without_a_v_prefix() {
        assert_eq!(parse_version("2.0.6"), Some((2, 0, 6)));
        assert_eq!(parse_version("v2.0.6"), Some((2, 0, 6)));
        assert_eq!(parse_version("V1.5.0"), Some((1, 5, 0)));
        assert_eq!(parse_version(" 3.2.1 "), Some((3, 2, 1)));
    }

    #[test]
    fn versions_tolerate_short_and_suffixed_forms() {
        assert_eq!(parse_version("1.5"), Some((1, 5, 0)));
        assert_eq!(parse_version("4"), Some((4, 0, 0)));
        assert_eq!(parse_version("2.0.6-beta.2"), Some((2, 0, 6)));
        assert_eq!(parse_version("2.0.6+build.9"), Some((2, 0, 6)));
        assert_eq!(parse_version("2.0.6.7"), Some((2, 0, 6)));
    }

    #[test]
    fn junk_is_not_a_version() {
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("latest"), None);
        assert_eq!(parse_version("v"), None);
        assert_eq!(parse_version("-1.0.0"), None);
    }

    #[test]
    fn version_text_round_trips() {
        assert_eq!(version_text((2, 0, 6)), "2.0.6");
        assert_eq!(parse_version(&version_text((10, 20, 30))), Some((10, 20, 30)));
    }

    #[test]
    fn the_reported_version_is_the_crate_version() {
        assert_eq!(config::VERSION, env!("CARGO_PKG_VERSION"));
        assert_eq!(current_version(), parse_version(env!("CARGO_PKG_VERSION")).unwrap());
    }

    #[test]
    fn only_setup_executables_count_as_installers() {
        assert!(is_installer_for("ViLauncher-2.0.6-setup.exe", true));
        assert!(is_installer_for("vilauncher-2.0.6-SETUP.EXE", true));
        assert!(!is_installer_for("ViLauncher.exe", true));
        assert!(!is_installer_for("ViLauncher-2.0.6-setup.msi", true));
        assert!(!is_installer_for("other-2.0.6-setup.exe", true));
    }

    #[test]
    fn only_linux_zips_count_as_installers_on_linux() {
        assert!(is_installer_for(
            "ViLauncher-2.2.0-linux-x86_64.zip",
            false
        ));
        assert!(is_installer_for("vilauncher-2.2.0-LINUX-x86_64.ZIP", false));
        assert!(!is_installer_for("ViLauncher-2.2.0-setup.exe", false));
        assert!(!is_installer_for(
            "ViLauncher-2.2.0-linux-x86_64.zip.sha256",
            false
        ));
        assert!(!is_installer_for("ViLauncher-2.2.0-windows-x86_64.zip", false));
    }

    #[test]
    fn each_system_accepts_its_own_release_file() {
        assert_eq!(
            is_installer("ViLauncher-2.2.0-setup.exe"),
            cfg!(windows),
            "the setup is a Windows install and nothing else"
        );
        assert_eq!(
            is_installer("ViLauncher-2.2.0-linux-x86_64.zip"),
            !cfg!(windows),
            "the zip is a Linux install and nothing else"
        );
    }

    #[test]
    fn checksum_assets_are_recognised() {
        for name in [
            "ViLauncher-2.0.6-setup.exe.sha256",
            "ViLauncher-2.0.6-setup.exe.sha256.txt",
            "SHA256SUMS",
            "sha256sums.txt",
            "checksums.txt",
        ] {
            assert!(is_checksum_file(name), "{name} should be a checksum file");
        }
        assert!(!is_checksum_file("ViLauncher-2.0.6-setup.exe"));
    }

    #[test]
    fn the_x64_setup_wins_over_other_assets() {
        let assets = vec![
            ("ViLauncher-2.0.6-arm64-setup.exe".to_string(), "u1".to_string(), 1, None),
            ("ViLauncher-2.0.6-x86-setup.exe".to_string(), "u2".to_string(), 2, None),
            ("ViLauncher-2.0.6-x64-setup.exe".to_string(), "u3".to_string(), 3, None),
        ];
        assert_eq!(pick_installer_for(&assets, true).unwrap().0, "ViLauncher-2.0.6-x64-setup.exe");
    }

    #[test]
    fn the_x86_64_linux_zip_wins_over_other_assets() {
        let assets = vec![
            ("ViLauncher-2.2.0-setup.exe".to_string(), "u1".to_string(), 1, None),
            (
                "ViLauncher-2.2.0-linux-aarch64.zip".to_string(),
                "u2".to_string(),
                2,
                None,
            ),
            (
                "ViLauncher-2.2.0-linux-x86_64.zip".to_string(),
                "u3".to_string(),
                3,
                None,
            ),
        ];
        assert_eq!(
            pick_installer_for(&assets, false).unwrap().0,
            "ViLauncher-2.2.0-linux-x86_64.zip"
        );
    }

    #[test]
    fn arm_assets_are_skipped_entirely() {
        let assets = vec![(
            "ViLauncher-2.0.6-arm64-setup.exe".to_string(),
            "u1".to_string(),
            1,
            None,
        )];
        assert!(pick_installer_for(&assets, true).is_none());
        assert!(pick_installer_for(&[], true).is_none());
        let assets = vec![(
            "ViLauncher-2.2.0-linux-aarch64.zip".to_string(),
            "u1".to_string(),
            1,
            None,
        )];
        assert!(pick_installer_for(&assets, false).is_none());
    }

    #[test]
    fn a_plain_setup_beats_a_non_installer_exe() {
        let assets = vec![
            ("ViLauncher.exe".to_string(), "u1".to_string(), 1, None),
            ("ViLauncher-2.0.6-setup.exe".to_string(), "u2".to_string(), 2, None),
        ];
        assert_eq!(pick_installer_for(&assets, true).unwrap().0, "ViLauncher-2.0.6-setup.exe");
    }

    #[test]
    fn sha256_digests_are_normalised() {
        let hash = "5F9D1F2764FCA64953B2B321A5FB105FE8EA27A17FE2E662ECABB693FE8E0762";
        assert_eq!(normalize_sha256(hash).unwrap(), hash.to_ascii_lowercase());
        assert_eq!(
            normalize_sha256(&format!("sha256:{hash}")).unwrap(),
            hash.to_ascii_lowercase()
        );
        assert_eq!(normalize_sha256("abc"), None);
        assert_eq!(normalize_sha256(&"z".repeat(64)), None);
    }

    #[test]
    fn a_checksum_line_yields_its_hash() {
        let hash = "5f9d1f2764fca64953b2b321a5fb105fe8ea27a17fe2e662ecabb693fe8e0762";
        let line = format!("{hash}  ViLauncher-2.0.6-setup.exe");
        assert_eq!(first_sha256(&line).unwrap(), hash);
        // A hash glued to other hex characters is not a hash on its own.
        assert!(first_sha256(&format!("f{hash}")).is_none());
        assert!(first_sha256("no digest here").is_none());
    }

    #[test]
    fn only_github_hosts_are_trusted() {
        assert!(trusted_url("https://github.com/Agentsmile1/Vi-Launcher/releases"));
        assert!(trusted_url("https://api.github.com/repos/x/y/releases"));
        assert!(trusted_url(
            "https://objects.githubusercontent.com/github-production-release-asset/x"
        ));
        assert!(!trusted_url("http://github.com/Agentsmile1/Vi-Launcher"));
        assert!(!trusted_url("https://example.com/ViLauncher-setup.exe"));
        assert!(!trusted_url("https://github.com.evil.test/setup.exe"));
    }
}
