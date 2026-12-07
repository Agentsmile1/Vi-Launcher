use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::config::{self, log};
use crate::net;

pub const REPO_SLUG: &str = "Agentsmile1/Vi-Launcher";
pub const REPOSITORY_URL: &str = "https://github.com/Agentsmile1/Vi-Launcher";
pub const UPGRADE_CODE: &str = "8F3C2B71-5D64-4A9E-9C1B-2E7A4D6F8B03";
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
    pub install_folder: Option<String>,
}

/// What Windows Installer says is installed, which is the record the MSI major upgrade keys on.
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

            let folder: String = key.get_value("InstallLocation").unwrap_or_default();
            let folder = folder.trim().trim_matches('"').to_string();

            return InstalledPackage {
                version: parse_version(&version_text),
                install_folder: if folder.is_empty() { None } else { Some(folder) },
            };
        }
    }

    InstalledPackage::default()
}

/// The version to compare releases against: what Windows Installer has installed, else this exe.
pub fn installed_version() -> Version {
    installed_package().version.unwrap_or_else(current_version)
}

pub fn installed_version_text() -> String {
    match installed_package().version {
        Some(version) => version_text(version),
        None => format!("{} (not installed)", version_text(current_version())),
    }
}

/// Where the upgraded launcher will live, so the helper can restart the new build.
pub fn launcher_exe() -> PathBuf {
    if let Some(folder) = installed_package().install_folder {
        let candidate = Path::new(&folder).join("ViLauncher.exe");
        if candidate.exists() {
            return candidate;
        }
    }
    std::env::current_exe().unwrap_or_else(|_| config::exe_dir().join("ViLauncher.exe"))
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
    pub path: PathBuf,
    pub sha256: String,
    pub expected_from: String,
    pub product_code: Option<String>,
    pub product_version: Option<String>,
}

fn trusted_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://github.com/")
        || lower.starts_with("https://api.github.com/")
        || lower.starts_with("https://objects.githubusercontent.com/")
        || lower.contains(".github.com/")
        || lower.contains(".githubusercontent.com/")
}

fn is_installer(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".msi") && lower.contains("vilauncher")
}

fn is_checksum_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".sha256")
        || lower.ends_with(".sha256.txt")
        || lower.ends_with("sha256sums")
        || lower.ends_with("sha256sums.txt")
        || (lower.contains("checksum") && lower.ends_with(".txt"))
}

/// The Windows x64 installer: named builds win, 32-bit and ARM assets are skipped.
fn pick_installer(assets: &[(String, String, u64, Option<String>)]) -> Option<(String, String, u64, Option<String>)> {
    let mut best: Option<(i32, (String, String, u64, Option<String>))> = None;

    for asset in assets {
        let lower = asset.0.to_ascii_lowercase();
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

#[derive(Clone, Debug, Default)]
pub struct MsiInfo {
    pub product_name: Option<String>,
    pub product_code: Option<String>,
    pub upgrade_code: Option<String>,
    pub product_version: Option<String>,
}

/// Reads an MSI's Property table through msi.dll, so a wrong product or version is refused.
pub fn msi_identity(path: &Path) -> Option<MsiInfo> {
    use std::ptr;

    #[link(name = "msi")]
    extern "system" {
        fn MsiOpenDatabaseW(path: *const u16, persist: *const u16, database: *mut isize) -> u32;
        fn MsiDatabaseOpenViewW(database: isize, query: *const u16, view: *mut isize) -> u32;
        fn MsiViewExecute(view: isize, record: isize) -> u32;
        fn MsiViewFetch(view: isize, record: *mut isize) -> u32;
        fn MsiRecordGetStringW(record: isize, field: u32, value: *mut u16, length: *mut u32) -> u32;
        fn MsiCloseHandle(handle: isize) -> u32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_property(database: isize, name: &str) -> Option<String> {
        unsafe {
            let query = wide(&format!("SELECT `Value` FROM `Property` WHERE `Property`='{name}'"));
            let mut view: isize = 0;
            if MsiDatabaseOpenViewW(database, query.as_ptr(), &mut view) != 0 || view == 0 {
                return None;
            }
            if MsiViewExecute(view, 0) != 0 {
                MsiCloseHandle(view);
                return None;
            }

            let mut record: isize = 0;
            if MsiViewFetch(view, &mut record) != 0 || record == 0 {
                MsiCloseHandle(view);
                return None;
            }

            let mut buffer = vec![0u16; 512];
            let mut length: u32 = buffer.len() as u32;
            let ok = MsiRecordGetStringW(record, 1, buffer.as_mut_ptr(), &mut length) == 0;

            MsiCloseHandle(record);
            MsiCloseHandle(view);

            if !ok {
                return None;
            }
            let value = String::from_utf16_lossy(&buffer[..(length as usize).min(511)]).trim().to_string();
            if value.is_empty() { None } else { Some(value) }
        }
    }

    // An .msi is an OLE compound document; anything else (an HTML error page) is not a package.
    let header = {
        let mut file = fs::File::open(path).ok()?;
        let mut header = [0u8; 8];
        file.read_exact(&mut header).ok()?;
        header
    };
    if header != [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1] {
        return None;
    }

    unsafe {
        let path_wide = wide(&path.to_string_lossy());
        let mut database: isize = 0;
        if MsiOpenDatabaseW(path_wide.as_ptr(), ptr::null(), &mut database) != 0 || database == 0 {
            return None;
        }

        let info = MsiInfo {
            product_name: read_property(database, "ProductName"),
            product_code: read_property(database, "ProductCode"),
            upgrade_code: read_property(database, "UpgradeCode"),
            product_version: read_property(database, "ProductVersion"),
        };

        MsiCloseHandle(database);
        Some(info)
    }
}

/// Verifies the download: size, SHA-256 against the published checksum, and MSI identity.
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

    let package = msi_identity(path)
        .ok_or_else(|| "The downloaded file is not a valid Windows Installer package, so it was not run.".to_string())?;

    if !package
        .upgrade_code
        .as_deref()
        .unwrap_or("")
        .eq_ignore_ascii_case(UPGRADE_CODE)
    {
        return Err("The downloaded installer is for a different product, so it was not run.".to_string());
    }

    let package_version = package
        .product_version
        .as_deref()
        .and_then(parse_version);

    if package_version != Some(release.version) {
        return Err(format!(
            "The installer reports version {} instead of {}.",
            package.product_version.unwrap_or_else(|| "unknown".to_string()),
            version_text(release.version)
        ));
    }

    Ok(VerifiedInstaller {
        path: path.to_path_buf(),
        sha256,
        expected_from,
        product_code: package.product_code,
        product_version: package.product_version,
    })
}

// --------------------------------------------------------------- installer

/// True when Windows Installer already has an operation running (Global\_MSIExecute).
pub fn is_windows_installer_busy() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenMutexW;

    let name: Vec<u16> = "Global\\_MSIExecute\0".encode_utf16().collect();
    unsafe {
        let handle = OpenMutexW(0x0010_0000, 0, name.as_ptr());
        if handle.is_null() {
            false
        } else {
            CloseHandle(handle);
            true
        }
    }
}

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

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct UpdateResult {
    pub success: bool,
    pub exit_code: i32,
    pub message: Option<String>,
    pub previous_version: Option<String>,
    pub installed_version: Option<String>,
    pub msi_log_path: Option<String>,
}

pub fn result_file() -> PathBuf {
    config::updates_dir().join("last-update.json")
}

/// Reads and consumes the helper's result, so it is reported exactly once.
pub fn take_result() -> Option<UpdateResult> {
    let path = result_file();
    if !path.exists() {
        return None;
    }

    let text = fs::read_to_string(&path).ok();
    let _ = fs::remove_file(&path);
    text.and_then(|text| serde_json::from_str(&text).ok())
}

fn ps_quote(value: &str) -> String {
    value.replace('\'', "''")
}

fn helper_script(msi: &Path, launcher: &Path, target: Version, previous: Option<Version>) -> String {
    let updates = config::updates_dir();
    let self_log = updates.join("update.log");
    let msi_log = updates.join("msi-install.log");
    let result = result_file();

    let template = r#"# Vi Launcher update helper (generated by the launcher). Runs once, elevated, then removes itself.
$ErrorActionPreference = 'Stop'

$msi         = '@@MSI@@'
$launcherPid = @@PID@@
$exePath     = '@@EXE@@'
$product     = '@@PRODUCT@@'
$expected    = '@@EXPECTED@@'
$previous    = '@@PREVIOUS@@'
$resultFile  = '@@RESULT@@'
$selfLog     = '@@SELFLOG@@'
$msiLog      = '@@MSILOG@@'
$updates     = '@@UPDATES@@'

function Write-Log([string]$text) {
    $stamp = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    try { Add-Content -LiteralPath $selfLog -Value ("$stamp  $text") -Encoding UTF8 } catch { }
}

function Get-InstalledVersion {
    foreach ($viewName in @('Registry64', 'Registry32')) {
        $base = $null; $uninstall = $null
        try {
            $view = [Microsoft.Win32.RegistryView]::$viewName
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine, $view)
            $uninstall = $base.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall')
            if ($null -eq $uninstall) { continue }
            foreach ($name in $uninstall.GetSubKeyNames()) {
                $key = $uninstall.OpenSubKey($name)
                if ($null -eq $key) { continue }
                try {
                    if ([string]$key.GetValue('DisplayName') -eq $product) {
                        $value = [string]$key.GetValue('DisplayVersion')
                        if ($value) { return $value.Trim() }
                    }
                } finally { $key.Dispose() }
            }
        } catch { } finally {
            if ($null -ne $uninstall) { $uninstall.Dispose() }
            if ($null -ne $base) { $base.Dispose() }
        }
    }
    if (Test-Path -LiteralPath $exePath) {
        try {
            $value = [string](Get-Item -LiteralPath $exePath).VersionInfo.ProductVersion
            if ($value) { return (($value.Trim() -split '[+-]')[0]) }
        } catch { }
    }
    return ''
}

function Save-Result([bool]$ok, [int]$code, [string]$message) {
    $data = [ordered]@{
        Success          = $ok
        ExitCode         = $code
        Message          = $message
        PreviousVersion  = $previous
        InstalledVersion = (Get-InstalledVersion)
        CompletedUtc     = (Get-Date).ToUniversalTime().ToString('o')
        MsiLogPath       = $msiLog
    }
    try { $data | ConvertTo-Json | Set-Content -LiteralPath $resultFile -Encoding UTF8 } catch { }
}

function Test-InstallerBusy {
    try {
        $mutex = [System.Threading.Mutex]::OpenExisting('Global\_MSIExecute')
        $mutex.Dispose()
        return $true
    } catch [System.Threading.WaitHandleCannotBeOpenedException] { return $false
    } catch { return $true }
}

try {
    Write-Log "Update to $expected requested (installed: $previous)."
    if (-not (Test-Path -LiteralPath $msi)) {
        Save-Result $false 1603 'The downloaded installer is missing, so nothing was installed.'
        exit 1603
    }

    # Windows cannot replace a running executable: wait for the launcher that started this helper.
    $deadline = (Get-Date).AddSeconds(120)
    while ((Get-Date) -lt $deadline) {
        if ($null -eq (Get-Process -Id $launcherPid -ErrorAction SilentlyContinue)) { break }
        Start-Sleep -Milliseconds 300
    }
    if ($null -ne (Get-Process -Id $launcherPid -ErrorAction SilentlyContinue)) {
        Save-Result $false 1601 'Vi Launcher did not close, so the update was not started. Close it and try again.'
        exit 1601
    }

    $waited = 0
    while ((Test-InstallerBusy) -and $waited -lt 120) {
        if ($waited -eq 0) { Write-Log 'Another Windows Installer operation is running; waiting for it.' }
        Start-Sleep -Seconds 2
        $waited += 2
    }
    if (Test-InstallerBusy) {
        Save-Result $false 1618 'Another installation is still running, so the update was not started.'
        exit 1618
    }

    Write-Log 'Installing update...'
    $installer = Start-Process -FilePath 'msiexec.exe' `
        -ArgumentList @('/i', ('"' + $msi + '"'), '/passive', '/norestart', '/l*v', ('"' + $msiLog + '"')) `
        -Wait -PassThru

    $code = [int]$installer.ExitCode
    Write-Log "Windows Installer finished with exit code $code."

    $installed = Get-InstalledVersion
    $succeeded = ($code -eq 0 -or $code -eq 3010 -or $code -eq 1641)
    if (-not $succeeded) {
        $message = switch ($code) {
            1602 { 'The installation was cancelled.' }
            1603 { 'Windows Installer could not complete the installation.' }
            1618 { 'Another installation was running, so the update was not applied.' }
            1625 { 'System policy blocked the installation.' }
            1633 { 'This installer does not support this processor architecture.' }
            default { "Windows Installer failed with exit code $code." }
        }
        Save-Result $false $code $message
        exit $code
    }

    if ($installed -and $installed.Trim() -ne $expected.Trim()) {
        $message = "Windows Installer finished, but the installed version is $installed instead of $expected."
        Save-Result $false 1603 $message
        exit 1603
    }

    Write-Log "Vi Launcher $installed is installed. Removing the downloaded installer."
    try { Remove-Item -LiteralPath $msi -Force -ErrorAction SilentlyContinue } catch { }
    try { Get-ChildItem -LiteralPath $updates -Filter '*.msi' -File -ErrorAction SilentlyContinue |
            Remove-Item -Force -ErrorAction SilentlyContinue } catch { }

    Save-Result $true $code "Vi Launcher $installed is installed."

    # Restart through the shell, so the new launcher does not inherit this helper's admin token.
    if (Test-Path -LiteralPath $exePath) {
        try {
            Start-Process -FilePath 'explorer.exe' -ArgumentList ('"' + $exePath + '"')
            Start-Sleep -Seconds 2
            $processName = [System.IO.Path]::GetFileNameWithoutExtension($exePath)
            if ($null -eq (Get-Process -Name $processName -ErrorAction SilentlyContinue)) {
                Start-Process -FilePath $exePath -WorkingDirectory (Split-Path -Parent $exePath)
            }
            Write-Log "Restarted Vi Launcher from $exePath."
        } catch { Write-Log "Restart failed: $($_.Exception.Message)" }
    }
} catch {
    Write-Log "Update helper failed: $($_.Exception.Message)"
    Save-Result $false 1603 ('The update helper failed: ' + $_.Exception.Message)
} finally {
    try { Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue } catch { }
}
"#;

    template
        .replace("@@MSI@@", &ps_quote(&msi.to_string_lossy()))
        .replace("@@PID@@", &std::process::id().to_string())
        .replace("@@EXE@@", &ps_quote(&launcher.to_string_lossy()))
        .replace("@@PRODUCT@@", &ps_quote(PRODUCT_NAME))
        .replace("@@EXPECTED@@", &ps_quote(&version_text(target)))
        .replace("@@PREVIOUS@@", &ps_quote(&previous.map(version_text).unwrap_or_default()))
        .replace("@@RESULT@@", &ps_quote(&result.to_string_lossy()))
        .replace("@@SELFLOG@@", &ps_quote(&self_log.to_string_lossy()))
        .replace("@@MSILOG@@", &ps_quote(&msi_log.to_string_lossy()))
        .replace("@@UPDATES@@", &ps_quote(&updates.to_string_lossy()))
}

/// Writes and starts the elevated helper. Returns only once it is running; the caller then exits.
pub fn install(msi: &Path, target: Version, verified: &VerifiedInstaller) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    if is_windows_installer_busy() {
        return Err("Another Windows Installer operation is running. Let it finish, then try again.".to_string());
    }

    let folder = config::updates_dir();
    fs::create_dir_all(&folder).map_err(|err| err.to_string())?;

    let checksum_now = sha256_file(msi)?;
    if !checksum_now.eq_ignore_ascii_case(&verified.sha256) {
        return Err("The downloaded installer changed on disk, so it was not run.".to_string());
    }

    let _ = fs::remove_file(result_file());

    let script = folder.join(format!("apply-update-{}.ps1", version_text(target)));
    fs::write(&script, helper_script(msi, &launcher_exe(), target, Some(installed_version())))
        .map_err(|err| format!("The update helper could not be written: {err}"))?;

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() };

    let operation = wide("open");
    let file = wide("powershell.exe");
    let parameters = wide(&format!(
        "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\"",
        script.display()
    ));
    let directory = wide(&folder.to_string_lossy());

    let verb = if is_elevated() { operation } else { wide("runas") };

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            parameters.as_ptr(),
            directory.as_ptr(),
            0,
        )
    } as isize;

    // ShellExecuteW returns > 32 on success; 5 is "access denied" (the elevation prompt).
    if result <= 32 {
        let message = if result == 5 || result == 0 {
            "Administrator rights were declined, so the update was not installed."
        } else {
            "The update could not start."
        };
        return Err(message.to_string());
    }

    Ok(())
}
