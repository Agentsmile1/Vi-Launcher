# Vi Launcher

A Windows launcher (C# / WPF, .NET 8, no third-party packages) for Xbox Series X|S GDK
compatibility-layer runners. It checks dependencies, clones a runner's source, builds it, and launches it
with your game — and it lists every public Portwatch VI build so any port can be tried from one window.

!\[app icon](Vi%20Launcher/Assets/app.png)

## Repository layout

|Path|What it is|
|-|-|
|`Vi%20Launcher/`|The app: XAML views, services, `Data/runners.json`, and the WiX installer source|
|`Vi%20Launcher/README.md`|Full documentation — every page, the runner JSON format, build and installer steps|
|`Vi%20Launcher/installer/Package.wxs`|WiX 5 MSI definition (per-machine install into `C:\\Program Files\\Vi Launcher`)|
|`.gitignore`|Build output (`bin/`, `obj/`, `publish/`, `dist/`) and built `.exe`/MSI binaries|

Built executables and installers are **not** stored in Git history — attach them to a
[GitHub Release](../../releases) instead.

## Requirements

* Windows 10/11 x64
* [.NET 8 SDK](https://dotnet.microsoft.com/download) to build from source (the published exe is
self-contained and needs no runtime)
* `winget` for the automatic build-tool installs (Git, Visual Studio C++ Build Tools, Rust, CMake — several
GB, installed on first use only when a runner needs them)

## Run from source

```powershell
cd "Vi Launcher"
dotnet run
```

## Build a single exe

```powershell
cd "Vi Launcher"
dotnet publish -c Release -r win-x64 --self-contained true `
  -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true `
  -p:PublishReadyToRun=true -o publish
```

The output in `publish\\` needs `Data\\runners.json` beside `ViLauncher.exe` (copied automatically).

## Build the installer

```powershell
cd "Vi Launcher"
dotnet tool install --tool-path .tools wix --version 5.\*     # once
.tools\\wix build installer\\Package.wxs -arch x64 -o dist\\ViLauncher-1.6.2-x64.msi
```

The MSI installs to `C:\\Program Files\\Vi Launcher`, creates all-users Start Menu and desktop shortcuts
(so the app is findable in Windows Search for every account), and registers in Settings → Apps for
uninstall. Every release is an MSI major upgrade: the `UpgradeCode` stays the same and WiX generates a new
`ProductCode`, so a newer MSI replaces the older install in the same folder instead of sitting beside it.
`installer\\Publish-Release.ps1` builds the MSI, writes its SHA-256 and publishes both for the automatic
updater. The MSI is unsigned, so SmartScreen may warn on other PCs.

## Features at a glance

* **Home** — selected runner, build status, Play (installs the runner first if needed), and your picked port.
* **Runners** — install/update (GitHub release → winget → full clone/pull → build), check for upstream changes, launch, stop,
plus one entry per Portwatch build with automatic `cargo`/`cmake` build detection. **Darner** (formerly
VIctory-NVIDIA) is the first card and is marked `"autoUpdate": true`, so it is installed on first start and
moved to its newest GitHub release every time the launcher opens.
* **PortsWatching** — the full Portwatch VI community feed (score, milestone, testers, frame rate),
refreshed every 5 minutes with new-build badges. Read-only: it never downloads or launches a build.
* **Settings** — game folder/executable, Discord, data folder, runner list reload, and the launcher's own
update: auto-check GitHub at startup, then **Update Now** downloads the official MSI, verifies its
SHA-256 and identity, and lets Windows Installer major-upgrade the install in place while keeping
settings and runner builds.
* **Console** — live command and game output, also logged to `%LOCALAPPDATA%\\ViLauncher\\logs\\app.log`.

State and cloned sources live in `%LOCALAPPDATA%\\ViLauncher\\`.

## Notes

* Runners and ports are third-party projects: read their code before you build them.
* Vi Launcher ships no game files, keys or SDKs, and does not download game builds. Use it only with
content you legally own.

## Credits

Took inspiration of the UI from here [https://github.com/dazacode/vilauncher](https://github.com/dazacode/vilauncher)

