use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::config::{self, log};
use crate::runners;

// ------------------------------------------------------------------ HTTP

pub fn agent(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(timeout)
        .user_agent(&format!("ViLauncher/{} (rust)", config::VERSION))
        .build()
}

/// GET a JSON document, with the same readable rate-limit message the C# build produced.
pub fn get_json(url: &str, accept: Option<&str>) -> Result<serde_json::Value, String> {
    let agent = agent(Duration::from_secs(20));
    let mut request = agent.get(url);
    if let Some(accept) = accept {
        request = request.set("Accept", accept);
    }

    match request.call() {
        Ok(response) => {
            let text = response
                .into_string()
                .map_err(|err| format!("GitHub's answer could not be read: {err}"))?;
            serde_json::from_str(&text).map_err(|err| format!("GitHub's answer could not be read: {err}"))
        }
        Err(ureq::Error::Status(code, response)) => {
            if code == 403 || code == 429 {
                let remaining = response.header("X-RateLimit-Remaining").unwrap_or("");
                if remaining == "0" || code == 429 {
                    return Err(
                        "GitHub's rate limit was reached, so the update check was skipped. Try again in a few minutes."
                            .to_string(),
                    );
                }
            }
            Err(format!("GitHub returned HTTP {code}."))
        }
        Err(ureq::Error::Transport(err)) => {
            Err(format!("Could not reach GitHub. Check your internet connection and try again. ({err})"))
        }
    }
}

fn str_of(value: &serde_json::Value, key: &str) -> String {
    value.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn num_of(value: &serde_json::Value, key: &str) -> f64 {
    value.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

// --------------------------------------------------------------- Portwatch

#[derive(Clone, Debug, Default)]
pub struct PortBuild {
    /// The feed's own key for this build. It stays the same when the port is renamed, which is
    /// what lets a rename be told apart from a different port.
    pub key: String,
    pub rank: i32,
    pub name: String,
    pub repo: String,
    pub score: f64,
    pub scored: bool,
    pub reached: String,
    pub testers: i64,
    pub reports: i64,
    pub fps: f64,
    pub status: String,
    /// Reports from people who ran this build on Linux. A port with none is untested there.
    pub linux_reports: i64,
    /// The average frame rate those Linux reports measured.
    pub linux_fps: f64,
}

#[derive(Clone, Debug, Default)]
pub struct PortsSnapshot {
    pub updated: String,
    pub testers: i64,
    pub reports: i64,
    pub ranked: i32,
    pub builds: Vec<PortBuild>,
}

impl PortsSnapshot {
    pub fn signature(&self) -> String {
        self.builds
            .iter()
            .map(|build| build.name.as_str())
            .collect::<Vec<_>>()
            .join("|")
    }
}

/// The public community score feed. Read-only: nothing here downloads or launches a build.
pub fn fetch_ports() -> Result<PortsSnapshot, String> {
    let agent = agent(Duration::from_secs(20));
    let response = agent
        .get("https://portwatch-vi.xyz/data/community.json")
        .call()
        .map_err(|err| err.to_string())?;

    let text = response.into_string().map_err(|err| err.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|err| err.to_string())?;

    let updated_raw = str_of(&value, "updated");
    let updated = chrono_like(&updated_raw);

    let mut testers = 0;
    let mut reports = 0;
    if let Some(totals) = value.get("totals") {
        testers = num_of(totals, "testers") as i64;
        reports = num_of(totals, "reports") as i64;
    }

    let mut builds = Vec::new();
    if let Some(map) = value.get("builds").and_then(|v| v.as_object()) {
        for (key, entry) in map {
            if !entry.is_object() {
                continue;
            }

            let mut name = str_of(entry, "name");
            if name.trim().is_empty() {
                name = key.clone();
            }
            if name.trim().is_empty() {
                continue;
            }

            let mut score = 0.0;
            let mut reached = String::new();
            if let Some(lab) = entry.get("lab") {
                score = num_of(lab, "score");
                reached = str_of(lab, "reached");
            }

            let mut fps = 0.0;
            if let Some(gta) = entry.get("gta") {
                fps = num_of(gta, "fps");
            }

            // The feed splits the reports by OS: Linux is the field the Linux board filters on.
            let mut linux_reports = 0;
            let mut linux_fps = 0.0;
            if let Some(linux) = entry.get("byOs").and_then(|os| os.get("Linux")) {
                linux_reports = num_of(linux, "reports") as i64;
                linux_fps = num_of(linux, "fps");
            }

            builds.push(PortBuild {
                key: key.clone(),
                rank: 0,
                name,
                repo: str_of(entry, "repo"),
                score,
                scored: score > 0.0,
                reached,
                testers: num_of(entry, "testers") as i64,
                reports: num_of(entry, "reports") as i64,
                fps,
                status: str_of(entry, "status"),
                linux_reports,
                linux_fps,
            });
        }
    }

    // Ranked builds first (best score on top), then everything still under test.
    builds.sort_by(|a, b| {
        b.scored
            .cmp(&a.scored)
            .then(b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    let mut rank = 0;
    for build in builds.iter_mut() {
        if build.scored {
            rank += 1;
            build.rank = rank;
        }
    }

    Ok(PortsSnapshot {
        updated,
        testers,
        reports,
        ranked: rank,
        builds,
    })
}

/// The feed is ISO-8601; show it as `yyyy-MM-dd HH:mm` in local time when it parses.
fn chrono_like(raw: &str) -> String {
    match time::parse_iso_local(raw) {
        Some(text) => text,
        None => raw.to_string(),
    }
}

/// Tiny ISO-8601 → local-time formatter, enough for the feed's `updated` field.
mod time {
    use std::time::{SystemTime, UNIX_EPOCH};

    pub fn parse_iso_local(raw: &str) -> Option<String> {
        let text = raw.trim();
        if text.len() < 16 {
            return None;
        }
        let year: i64 = text.get(0..4)?.parse().ok()?;
        let month: i64 = text.get(5..7)?.parse().ok()?;
        let day: i64 = text.get(8..10)?.parse().ok()?;
        let hour: i64 = text.get(11..13)?.parse().ok()?;
        let minute: i64 = text.get(14..16)?.parse().ok()?;

        // Unix time from the civil date (days-from-civil algorithm).
        let y = if month <= 2 { year - 1 } else { year };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (month + 9) % 12;
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146097 + doe - 719468;

        let utc_seconds = days * 86400 + hour * 3600 + minute * 60;
        let offset = local_offset_seconds();
        let local = utc_seconds + offset as i64;

        let stamp = local.rem_euclid(86400);
        let _ = stamp;
        let now_bias = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        // Re-derive the local date after shifting (rather than trusting the UTC fields).
        let shifted_days = (local).div_euclid(86400);
        let (ly, lm, ld) = civil_from_days(shifted_days);
        let local_hour = (local.rem_euclid(86400)) / 3600;
        let local_minute = (local.rem_euclid(3600)) / 60;
        let _ = now_bias;

        Some(format!(
            "{ly:04}-{lm:02}-{ld:02} {local_hour:02}:{local_minute:02}"
        ))
    }

    fn civil_from_days(z: i64) -> (i64, i64, i64) {
        let z = z + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (if m <= 2 { y + 1 } else { y }, m, d)
    }

    /// The local offset from UTC for "now".
    #[cfg(unix)]
    fn local_offset_seconds() -> i32 {
        unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut local: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&now, &mut local).is_null() {
                return 0;
            }
            local.tm_gmtoff as i32
        }
    }

    /// Windows' local offset for "now", via the Win32 time-zone API.
    #[cfg(windows)]
    fn local_offset_seconds() -> i32 {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }

        #[repr(C)]
        struct TimeZoneInformation {
            bias: i32,
            standard_name: [u16; 32],
            standard_date: SystemTime,
            standard_bias: i32,
            daylight_name: [u16; 32],
            daylight_date: SystemTime,
            daylight_bias: i32,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn GetTimeZoneInformation(info: *mut TimeZoneInformation) -> u32;
        }

        unsafe {
            let mut info: TimeZoneInformation = std::mem::zeroed();
            let result = GetTimeZoneInformation(&mut info);
            // 0 = unknown, 1 = standard, 2 = daylight: both are offset from UTC in minutes west.
            let bias = info.bias + if result == 2 { info.daylight_bias } else { info.standard_bias };
            -bias * 60
        }
    }
}

// ---------------------------------------------------------------- Avatars

/// "https://github.com/owner/repo" (or any GitHub URL) -> "owner".
pub fn owner_from_repo(url: &str) -> Option<String> {
    let text = url.trim();
    if text.is_empty() {
        return None;
    }

    let lower = text.to_ascii_lowercase();
    let rest = match lower.find("github.com/") {
        Some(index) => &text[index + "github.com/".len()..],
        None => text,
    };

    let owner = rest
        .split(['/', '\\', '?', '#'])
        .next()
        .unwrap_or("")
        .trim();

    if owner.is_empty() {
        return None;
    }

    let valid = owner
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    if valid { Some(owner.to_string()) } else { None }
}

fn safe_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

pub fn avatar_file(owner: &str) -> PathBuf {
    config::avatars_dir().join(format!("{}.png", safe_name(owner)))
}

/// The avatar PNG for a GitHub owner, from the disk cache or GitHub; None when unavailable.
pub fn load_avatar(owner: &str) -> Option<Vec<u8>> {
    let _ = fs::create_dir_all(config::avatars_dir());
    let file = avatar_file(owner);

    let on_disk = fs::metadata(&file).map(|m| m.len() > 0).unwrap_or(false);
    if !on_disk {
        let url = format!("https://github.com/{}.png?size=128", owner);
        let agent = agent(Duration::from_secs(15));
        let response = agent.get(&url).call().ok()?;
        let mut bytes = Vec::new();
        response.into_reader().read_to_end(&mut bytes).ok()?;
        if bytes.is_empty() {
            return None;
        }
        fs::write(&file, &bytes).ok()?;
        return Some(bytes);
    }

    fs::read(&file).ok()
}

// -------------------------------------------------- Runner GitHub releases

#[derive(Clone, Debug)]
pub struct RunnerAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct RunnerRelease {
    pub tag: String,
    pub assets: Vec<RunnerAsset>,
}

const NOISE_WORDS: [&str; 9] = [
    "sha", "checksum", "source", "src", "symbol", "pdb", "setup", "install", "debug",
];

/// "owner/repo" from an HTTPS or SSH GitHub URL, or an empty string.
pub fn repo_slug(git_url: &str) -> String {
    let url = git_url.trim();
    let lower = url.to_ascii_lowercase();
    let index = match lower.find("github.com") {
        Some(index) => index,
        None => return String::new(),
    };

    let rest = url[index + "github.com".len()..].trim_start_matches([':', '/']);
    let parts: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() < 2 {
        return String::new();
    }

    let repo = parts[1].trim_end_matches(".git");
    format!("{}/{}", parts[0], repo)
}

fn usable_asset(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let archive = lower.ends_with(".zip") || lower.ends_with(".exe");
    archive && !NOISE_WORDS.iter().any(|word| lower.contains(word))
}

/// Best Windows download: prefers a named Windows build, ignores Linux/macOS assets.
fn pick_asset(assets: &[RunnerAsset]) -> Option<RunnerAsset> {
    let mut best: Option<(i32, RunnerAsset)> = None;

    for asset in assets {
        if !usable_asset(&asset.name) {
            continue;
        }

        let lower = asset.name.to_ascii_lowercase();
        if ["linux", "darwin", "macos", "osx", "android"]
            .iter()
            .any(|word| lower.contains(word))
        {
            continue;
        }

        let mut score = 0;
        if lower.contains("win") {
            score += 100;
        }
        if lower.contains("x64") || lower.contains("x86_64") || lower.contains("amd64") {
            score += 50;
        }
        if lower.ends_with(".zip") {
            score += 20;
        }

        if best.as_ref().map(|(best_score, _)| score > *best_score).unwrap_or(true) {
            best = Some((score, asset.clone()));
        }
    }

    best.map(|(_, asset)| asset)
}

pub fn latest_runner_release(git_url: &str) -> Option<RunnerRelease> {
    let slug = repo_slug(git_url);
    if slug.is_empty() {
        return None;
    }

    let url = format!("https://api.github.com/repos/{slug}/releases?per_page=10");
    let value = match get_json(&url, Some("application/vnd.github+json")) {
        Ok(value) => value,
        Err(err) => {
            log(&format!("[..] GitHub releases ({slug}): {err}"));
            return None;
        }
    };

    let releases = value.as_array()?;
    for release in releases {
        if release.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }

        let mut assets = Vec::new();
        if let Some(list) = release.get("assets").and_then(|v| v.as_array()) {
            for asset in list {
                let name = str_of(asset, "name");
                let url = str_of(asset, "browser_download_url");
                if name.is_empty() || url.is_empty() {
                    continue;
                }
                assets.push(RunnerAsset {
                    name,
                    url,
                    size: num_of(asset, "size") as u64,
                });
            }
        }

        if assets.is_empty() || pick_asset(&assets).is_none() {
            continue;
        }

        let mut tag = str_of(release, "tag_name");
        if tag.is_empty() {
            tag = str_of(release, "name");
        }
        if tag.is_empty() {
            tag = "latest".to_string();
        }

        return Some(RunnerRelease { tag, assets });
    }

    None
}

fn safe_file_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect()
}

fn copy_dir(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let path = entry.path();
        let destination = target.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &destination)?;
        } else {
            fs::copy(&path, &destination)?;
        }
    }
    Ok(())
}

/// The repository whose releases hold the prebuilt download: `releaseUrl` when set, else the
/// source repository.
pub fn release_url(profile: &crate::model::RunnerProfile) -> &str {
    if profile.release_url.trim().is_empty() {
        profile.git_url.trim()
    } else {
        profile.release_url.trim()
    }
}

/// Downloads and unpacks the newest usable release. Returns its tag, or None to build from source.
pub fn install_runner_release(
    profile: &crate::model::RunnerProfile,
    target_dir: &Path,
    log_line: &dyn Fn(String),
    cancel: &AtomicBool,
) -> Option<String> {
    log_line("=== Source: GitHub releases ===".to_string());

    let release = latest_runner_release(release_url(profile));
    let installed_tag = runners::read_release_tag(target_dir);
    let installed_ok = !installed_tag.is_empty() && !runners::read_release_exe(target_dir).is_empty();

    let release = match release {
        Some(release) => release,
        None => {
            if installed_ok {
                log_line(format!("[..] No GitHub release found; keeping release {installed_tag}."));
                return Some(installed_tag);
            }
            log_line("[..] No GitHub release with a Windows download; using the repository source.".to_string());
            return None;
        }
    };

    if installed_ok && installed_tag.eq_ignore_ascii_case(&release.tag) {
        log_line(format!("[ok] Already on GitHub release {}.", release.tag));
        return Some(release.tag);
    }

    let asset = match pick_asset(&release.assets) {
        Some(asset) => asset,
        None => {
            if installed_ok {
                log_line(format!(
                    "[..] Release {} has no Windows .zip or .exe; keeping release {installed_tag}.",
                    release.tag
                ));
                return Some(installed_tag);
            }
            log_line(format!(
                "[..] Release {} has no Windows .zip or .exe; using the repository source.",
                release.tag
            ));
            return None;
        }
    };

    let size = if asset.size > 0 {
        format!(" ({:.1} MB)", asset.size as f64 / 1024.0 / 1024.0)
    } else {
        String::new()
    };
    log_line(format!("[..] Release {}: downloading {}{size}\u{2026}", release.tag, asset.name));

    let work_dir = std::env::temp_dir().join("ViLauncher").join("downloads");
    let _ = fs::create_dir_all(&work_dir);
    let download_path = work_dir.join(safe_file_name(&asset.name));
    let staging = work_dir.join(format!("staging-{}", std::process::id()));

    let result = (|| -> Option<String> {
        let agent = agent(Duration::from_secs(600));
        let response = agent.get(&asset.url).call().ok()?;
        let mut reader = response.into_reader();
        let mut file = fs::File::create(&download_path).ok()?;

        let mut buffer = vec![0u8; 81920];
        let mut total = 0u64;
        let mut next_report = 50u64 * 1024 * 1024;

        loop {
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            let read = reader.read(&mut buffer).ok()?;
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read]).ok()?;
            total += read as u64;

            if total >= next_report {
                log_line(format!("[..] Downloaded {:.0} MB\u{2026}", total as f64 / 1024.0 / 1024.0));
                next_report += 50 * 1024 * 1024;
            }
        }
        drop(file);

        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging).ok()?;

        if asset.name.to_ascii_lowercase().ends_with(".zip") {
            let file = fs::File::open(&download_path).ok()?;
            let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
            // extract() refuses entries that would land outside the target folder.
            archive.extract(&staging).ok()?;
        } else {
            fs::copy(&download_path, staging.join(safe_file_name(&asset.name))).ok()?;
        }

        // The profile's own exe name wins, so a release that also ships a GUI launcher still starts
        // the runner itself.
        let staged_exe = runners::find_named_exe(&staging, &profile.exe)
            .or_else(|| runners::find_exe_in(&staging))?;
        let relative = std::path::Path::new(&staged_exe)
            .strip_prefix(&staging)
            .ok()?
            .to_path_buf();

        // A checkout that never built is replaced: a release is a complete, prebuilt folder.
        if target_dir.is_dir() && !target_dir.join(runners::RELEASE_MARKER).exists() {
            let _ = fs::remove_dir_all(target_dir);
        }
        copy_dir(&staging, target_dir).ok()?;

        fs::write(
            target_dir.join(runners::RELEASE_MARKER),
            format!("{}\r\n{}\r\n", release.tag, relative.display()),
        )
        .ok()?;

        runners::invalidate_exe_cache();

        if !target_dir.join(&relative).exists() {
            log_line("[..] The release could not be unpacked into the runner folder.".to_string());
            return None;
        }

        log_line(format!(
            "[ok] Release {} installed: {}.",
            release.tag,
            relative
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default()
        ));
        Some(release.tag.clone())
    })();

    let _ = fs::remove_file(&download_path);
    let _ = fs::remove_dir_all(&staging);

    if result.is_none() && !cancel.load(Ordering::SeqCst) {
        log_line("[..] The release has no runnable executable; using the repository source.".to_string());
    }

    result
}
