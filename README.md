# Vi Launcher
We have aren't associated with rockstar games!!!

A Windows and Linux launcher for Xbox Series X|S GDK compatibility-layer runners, written in **Rust** with an egui UI
(no .NET runtime, no WebView). It checks dependencies, clones a runner's source, builds it, and launches it
with your game — and it lists every public Portwatch VI build so any port can be tried from one window.
The 1.x C#/WPF app is gone; this repository holds the Rust launcher and the files that build its setup.

!\[app icon](Vi%Launcher/Assets/app.png)

## Repository layout

|Path|What it is|
|-|-|
|`vi-launcher-rs/`|The app: Rust/egui sources, `assets/` art, and the embedded `runners.json` fallback|
|`Vi%20Launcher/`|The setup build: `installer/`, `Data/runners.json` and the app icon|
|`Vi%20Launcher/installer/Publish-Release.ps1`|Builds the Rust exe and the setup, writes the SHA-256 and publishes the release|
|`Vi%20Launcher/installer/ViLauncher.iss`|Inno Setup script that builds `ViLauncher-<version>-setup.exe` (per-machine install into `C:\\Program Files\\Vi Launcher`)|
|`.gitignore`|Build output (`bin/`, `obj/`, `publish/`, `dist/`) and built `.exe`/installer binaries|

Built executables and installers are **not** stored in Git history — attach them to a
[GitHub Release](../../releases) instead.

## Requirements

* Windows 10/11 x64, or a 64-bit Linux desktop (X11 or Wayland)
* A [Rust toolchain](https://rustup.rs) (`cargo`) to build from source — the result is one native binary
* On Linux: Wine (`wine`) to run a port, because every Portwatch build is a Windows program, and the
  build packages below when compiling from source

```bash
sudo apt install pkg-config libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
  libxkbcommon-dev libwayland-dev libgl1-mesa-dev libegl1-mesa-dev
```
* `winget` for the automatic build-tool installs (Git, Visual Studio C++ Build Tools, Rust, CMake — several
GB, installed on first use only when a runner needs them)

## Run from source

```powershell
cd vi-launcher-rs
cargo run --release
```

## Build a single exe

```powershell
cd vi-launcher-rs
cargo build --release
```

The output is `vi-launcher-rs\target\release\ViLauncher.exe` (about 6 MB). Running it outside an install
needs `Data\runners.json` beside it; the setup installs both into `C:\Program Files\Vi Launcher`.

## Build on Linux

```bash
cd vi-launcher-rs
cargo build --release
```

The output is `vi-launcher-rs/target/release/ViLauncher`, built for the machine it runs on. A release zip
(`ViLauncher-<version>-linux-x86_64.zip`) holds that binary and `runners.json`; unpack it into any folder
and run `./ViLauncher`. The updater then replaces that same file in place and starts it again. State and
cloned sources live in `~/.local/share/vi-launcher/` (`$XDG_DATA_HOME/vi-launcher` when set), with the log
in `logs/app.log`.

## Build the installer

```powershell
cd "Vi Launcher"
.\installer\Publish-Release.ps1 -SkipUpload    # builds dist\ViLauncher-<version>-setup.exe
```

The setup installs to `C:\Program Files\Vi Launcher`, creates all-users Start Menu and desktop shortcuts
(so the app is findable in Windows Search for every account), and registers in Settings → Apps for
uninstall. Every release shares one `AppId`, so running a newer setup replaces the older install in the
same folder. `installer\Publish-Release.ps1` builds the setup with Inno Setup (kept in `.tools\InnoSetup6`,
so nothing is installed system-wide), writes its SHA-256 and publishes both for the automatic updater. The
setup is unsigned, so SmartScreen may warn on other PCs.

## Features at a glance

* **Home** — selected runner, build status, Play (installs the runner first if needed), and your picked port.
* **Runners** — install/update (GitHub release → winget → full clone/pull → build), check for upstream changes, launch, stop,
plus one entry per Portwatch build with automatic `cargo`/`cmake` build detection. Nothing is downloaded
until you ask: press **Install** (or **Check for updates** to see whether a newer release exists) on the card.
* **PortsWatching** — the full Portwatch VI community feed (score, milestone, testers, frame rate),
refreshed every 5 minutes with new-build badges. Read-only: it never downloads or launches a build. The
**Linux builds only** filter keeps just the builds somebody has run on Linux (with their Linux report count
and frame rate); it is on by default on Linux. On Linux a port starts through Wine.
* **Settings** — game folder/executable, **Game files** (save a list of the game folder, then check it
later to see which file is missing or has a different size), **Steam** (add the picked runner to Steam as a
non-Steam shortcut, named after the runner or after a game name you type), Discord, data folder, runner list
reload, and the launcher's own
update: auto-check GitHub at startup, then **Update Now** downloads the official
`setup.exe`, verifies its SHA-256 and version, and lets it upgrade the install in place while keeping
settings and runner builds.
* **Console** — live command and game output, also logged to `%LOCALAPPDATA%\\ViLauncher\\logs\\app.log`.

State and cloned sources live in `%LOCALAPPDATA%\\ViLauncher\\` on Windows and
`~/.local/share/vi-launcher/` on Linux.

## Runner list

`Data\runners.json` (next to the launcher; the setup installs it) is a plain list. Each entry:

```json
{
  "id": "myrunner",
  "name": "My Runner",
  "gitUrl": "https://github.com/owner/repo.git",
  "releaseUrl": "https://github.com/other/repo.git",
  "buildCommands": ["cargo build --release"],
  "exe": "target\\release\\myrunner.exe",
  "launchArgs": "run \"{gameExe}\" --execute",
  "consoleArgs": { "x": "--console series-x", "s": "--console series-s" },
  "notes": "Shown in the runner details."
}
```

* `releaseUrl` takes the prebuilt download from another repository, for a fork with no releases of its own. Leave it out to use `gitUrl`.
* `{gameExe}` and `{gameFolder}` in `launchArgs` are replaced at launch.
* Install tries the newest GitHub release first (a Windows `.zip` or `.exe`), then builds from source.
* The sidebar shows only the Portwatch ports. Search still finds every runner.

## Notes

* Runners and ports are third-party projects: read their code before you build them.
* Vi Launcher ships no game files, keys or SDKs, and does not download game builds. Use it only with
content you legally own.

## Credits

Took inspiration of the UI from here [https://github.com/dazacode/vilauncher](https://github.com/dazacode/vilauncher)
Took logic from [https://github.com/isaac-btw/AmericasLauncher](https://github.com/isaac-btw/AmericasLauncher)

Some of the photos are from rockstar games!

