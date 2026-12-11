use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::net::PortBuild;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RunnerDependency {
    pub name: String,
    pub winget_id: String,
    /// `command:git` or `vsbuildtools`.
    pub check: String,
    pub winget_override: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct EnvSetting {
    pub name: String,
    pub value: String,
    pub desc: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RecommendedSet {
    pub summary: Option<String>,
    pub env: Vec<EnvSetting>,
    pub args: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ConsoleArgs {
    pub x: Option<String>,
    pub s: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RunnerProfile {
    pub id: String,
    pub name: String,
    #[serde(alias = "GitUrl")]
    pub git_url: String,
    /// The repository whose GitHub releases hold the prebuilt download, when that is not the
    /// source repository (a fork keeps no releases of its own). Empty means `git_url`.
    pub release_url: String,
    pub dependencies: Vec<RunnerDependency>,
    #[serde(alias = "BuildCommands")]
    pub build_commands: Vec<String>,
    #[serde(alias = "Exe")]
    pub exe: String,
    #[serde(alias = "LaunchArgs")]
    pub launch_args: String,
    pub notes: String,
    pub console_args: Option<ConsoleArgs>,
    /// Portwatch entry: no fixed recipe, so Cargo/CMake is detected and the exe found after building.
    pub auto_build: bool,
    /// Keep this runner on its newest GitHub release: installed on first start, updated on every start.
    pub auto_update: bool,
    pub recommended: HashMap<String, RecommendedSet>,
}

impl RunnerProfile {
    /// Runners are parsed from a hand-editable JSON file, so repair the two maps the UI reads.
    pub fn normalized(mut self) -> RunnerProfile {
        for set in self.recommended.values_mut() {
            set.env.retain(|item| !item.name.trim().is_empty());
        }
        self
    }
}

/// `https://github.com/Owner/Repo.git` and `Owner/Repo` both become `owner/repo`.
pub fn repo_key(url: &str) -> String {
    let mut value = url.trim();
    if value.is_empty() {
        return String::new();
    }
    if value.to_ascii_lowercase().ends_with(".git") {
        value = &value[..value.len() - 4];
    }
    value = value.trim_end_matches('/');
    let lower = value.to_ascii_lowercase();
    match lower.find("github.com/") {
        Some(index) => value[index + "github.com/".len()..].to_ascii_lowercase(),
        None => value.to_ascii_lowercase(),
    }
}

pub fn slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    let capped = if trimmed.len() > 60 { &trimmed[..60] } else { trimmed };
    capped.trim_matches('-').to_string()
}

/// "Victory - SandBar" must not give "V-".
pub fn initials(name: &str) -> String {
    let parts: Vec<&str> = name
        .split_whitespace()
        .filter(|part| part.chars().next().is_some_and(|c| c.is_alphanumeric()))
        .collect();

    match parts.len() {
        0 => "?".to_string(),
        1 => parts[0].chars().next().unwrap().to_uppercase().to_string(),
        _ => {
            let first = parts[0].chars().next().unwrap().to_uppercase();
            let second = parts[1].chars().next().unwrap().to_uppercase();
            format!("{first}{second}")
        }
    }
}

/// Toolchain a source build normally needs, installed on demand with winget.
pub fn port_dependencies() -> Vec<RunnerDependency> {
    vec![
        RunnerDependency {
            name: "Git".into(),
            winget_id: "Git.Git".into(),
            check: "command:git".into(),
            winget_override: None,
        },
        RunnerDependency {
            name: "Visual Studio Build Tools (C++)".into(),
            winget_id: "Microsoft.VisualStudio.2022.BuildTools".into(),
            check: "vsbuildtools".into(),
            winget_override: Some(
                "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
                    .into(),
            ),
        },
        RunnerDependency {
            name: "Rust (rustup)".into(),
            winget_id: "Rustlang.Rustup".into(),
            check: "command:cargo".into(),
            winget_override: None,
        },
    ]
}

/// The `sources\` folder a Portwatch port is installed in, named after the port.
///
pub fn port_folder_id(name: &str) -> String {
    format!("port-{}", slug(name))
}

/// The folder name builds before 2.1.0 used, taken from the repository, so an install made by an
/// older launcher is still found and moved to the port's current name.
pub fn legacy_port_folder_id(repo: &str) -> String {
    format!("port-{}", slug(repo.trim()))
}

/// A Portwatch build as a runner: clone, auto-detect the build and launch the newest exe.
pub fn tracker_runner(build: &PortBuild) -> RunnerProfile {
    let repo = build.repo.trim();
    let url = if repo.contains("://") {
        repo.to_string()
    } else {
        format!("https://github.com/{}", repo.trim_matches('/'))
    };

    let rank_note = if build.scored {
        format!("Portwatch rank #{} at {:.1}%.", build.rank, build.score)
    } else {
        "Portwatch build, still being tested.".to_string()
    };

    // The folder follows the port's name; `runners::adopt_renamed_ports` moves the installed copy
    // when Portwatch renames the port, so nothing has to be built again.
    let folder = port_folder_id(&build.name);

    RunnerProfile {
        id: if folder == "port-" {
            legacy_port_folder_id(repo)
        } else {
            folder
        },
        name: build.name.clone(),
        git_url: url,
        dependencies: port_dependencies(),
        auto_build: true,
        launch_args: "run \"{gameExe}\"".into(),
        notes: format!(
            "{rank_note} Builds from source automatically (Cargo or CMake) and launches the newest exe it finds."
        ),
        ..Default::default()
    }
}

pub fn is_cnf_runner(runner: Option<&RunnerProfile>) -> bool {
    runner.is_some_and(|runner| {
        runner.id.eq_ignore_ascii_case("port-gamingwithhomie-larp")
            || runner.git_url.to_ascii_lowercase().contains("gamingwithhomie/larp")
            || runner.name.to_ascii_lowercase().contains("cnf")
    })
}
