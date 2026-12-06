# Vi Launcher

A small Windows launcher (C# / WPF, .NET 8) for Xbox Series X|S GDK compatibility-layer runners:
it installs a runner from its newest GitHub release when the repository publishes a Windows build,
otherwise it checks dependencies, clones the whole source and builds it — then launches it with your game.

## Run it

```powershell
cd "Vi Launcher"
dotnet run
```

Release build with a single exe (self-contained, no .NET install needed):

```powershell
dotnet publish -c Release -r win-x64 --self-contained true `
  -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true `
  -p:PublishReadyToRun=true -o publish
```

The published folder needs `Data\runners.json` next to `ViLauncher.exe` (it is copied automatically).

## Install for all users (Windows Search)

`dist\ViLauncher-1.4.1-x64.msi` installs the app to `C:\Program Files\Vi Launcher` and creates a
shortcut in the all-users Start Menu, which is what makes it show up in Windows Search for every account
on the PC, plus a desktop shortcut and an entry in Settings → Apps (uninstall from there).

Rebuild the setup after a new `dotnet publish`:

```powershell
# one-time: WiX CLI as a project-local tool (no system install)
dotnet tool install --tool-path .tools wix --version 5.*

# build the MSI (run from the project folder)
.tools\wix build installer\Package.wxs -arch x64 -o dist\ViLauncher-1.4.1-x64.msi
```

Install silently with `msiexec /i dist\ViLauncher-1.4.1-x64.msi` (elevates), or just double-click it.
Bump `Version` in `installer\Package.wxs` and the csproj for a new release; the `UpgradeCode` stays the
same so a newer MSI replaces the old install. The MSI is unsigned, so SmartScreen may warn on other PCs.

## What it does

- **Home** — the selected runner, its build status, the big Play button (it installs the runner first when it is missing), and the port you picked
  (with a shortcut to the port board).
- **Runners** — one card per runner: install/update (GitHub release → winget → full git clone/pull → build), check for upstream changes, launch, stop, and delete the installed copy (the card stays so it can be installed again).
  Below the runners from `Data\runners.json` it lists **every Portwatch build** as its own runner, so any port can be
  cloned and built from here; those entries have no fixed recipe, so the launcher detects `Cargo.toml` (cargo build)
  or `CMakeLists.txt` (cmake build) and launches the newest exe the build produced.
  Per-runner console mode (Series X / Series S / Off) and graphics card profile (AMD / Nvidia / Off) when the runner defines recommended settings.
  **Darner** (formerly VIctory-NVIDIA) is the recommended first card: it installs the newest `darner.exe` from
  its GitHub mirror and is marked `"autoUpdate": true`, so it is installed on first start and updated on every
  start without pressing Update.
- **PortsWatching** — the full public community feed from Portwatch VI (`portwatch-vi.xyz/data/community.json`):
  every build, ranked ones first with score, milestone, testers and frame rate, then the builds still under test.
  Click a build to inspect it, then **Set as my pick** to remember it; open or copy its repository from the detail card.
  While the app is open it re-checks the feed every 5 minutes on its own, flags anything new with a
  **new** badge and a banner, and puts the count on the PortsWatching sidebar entry.
  Read-only — this page never downloads or launches a build.
- **Settings** — game folder and executable, community Discord, launcher data folder, reload the runner list, and **Launcher update**: the app asks GitHub for the newest Vi Launcher release at startup, shows **Update to <version>** when one is newer, and installs it for you (download → `msiexec` → relaunch) instead of sending you to the releases page.
- **Console** — every command and the game's own output, streamed live; it is also written to `%LOCALAPPDATA%\ViLauncher\logs\app.log`.

The window opens with a fade, pages slide in, cards and port rows glide on hover, and buttons animate
their hover state. The app icon is `Assets\app.ico` (also used for the taskbar and the exe).

State lives in `%LOCALAPPDATA%\ViLauncher\` (`config.json`, `sources\<id>\`, `logs\`).
The chosen port is stored as `PickedPort`; `WatchPorts`, `WatchMinutes` and `SeenPorts` control the
automatic checks, and `SeenPorts` is what keeps old builds from being flagged again after a restart.

## Watching for new builds

The launcher polls the public Portwatch VI feed on a timer while it is running (5 minutes by default):
new builds appear in the console log, get a `new` badge on the board, raise a banner on the
PortsWatching page and a counter next to the sidebar entry. Settings → **Watching** turns the automatic
checks on or off; **Refresh** always forces an immediate check.

## Discord

`MainWindow.DiscordInviteCode` holds the invite code. The buttons in the sidebar and Settings open the
Discord app directly through `discord://-/invite/<code>`, and fall back to `https://discord.gg/<code>`
when the app is not installed.

## Runners

`Data\runners.json` is a plain list. Each entry:

```json
{
  "id": "myrunner",
  "name": "My Runner",
  "gitUrl": "https://github.com/owner/repo.git",
  "dependencies": [
    { "name": "Git", "wingetId": "Git.Git", "check": "command:git" },
    {
      "name": "Visual Studio Build Tools (C++)",
      "wingetId": "Microsoft.VisualStudio.2022.BuildTools",
      "check": "vsbuildtools",
      "wingetOverride": "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
    },
    { "name": "Rust (rustup)", "wingetId": "Rustlang.Rustup", "check": "command:cargo" }
  ],
  "buildCommands": ["cargo build --release"],
  "exe": "target\\release\\victory.exe",
  "launchArgs": "run \"{gameExe}\" --execute",
  "notes": "Shown in the runner details.",
  "consoleArgs": { "x": "--console series-x", "s": "--console series-s" },
  "recommended": {
    "nvidia": {
      "summary": "What these settings do, in one line.",
      "env": [{ "name": "VICTORY_LOG", "value": "warn", "desc": "Only warnings in the log." }],
      "args": "--optional-extra-args"
    },
    "amd": { "summary": "", "env": [] }
  }
}
```

- `check` is either `command:<exe>` (looked up with `where`) or `vsbuildtools` (vswhere).
- `{gameExe}` and `{gameFolder}` in `launchArgs` are replaced at launch.
- `consoleArgs` and `recommended` are optional; add them only from the runner's own documentation.
- Sources are cloned (the whole repository) to `%LOCALAPPDATA%\ViLauncher\sources\<id>` and built there with `cmd.exe`. A release install is unpacked into the same folder and its tag is kept in `.vi-release`.
- Install tries the newest GitHub release first: it picks a Windows `.zip` or `.exe` asset, skips checksums and symbols, and only builds from source when no such asset exists.
- `"autoUpdate": true` keeps a runner current: on every start the launcher installs it when it is missing and
  replaces it when a newer release exists, logging each step to the console. Darner uses it, because the project
  ships several builds a day. Anything you start yourself, or a running game, takes priority over the automatic
  update.

## Notes

- Build tools (~several GB) are installed on first use through winget, only if missing.
- Runners are third-party projects: read their code before you build them.
- Vi Launcher ships no game files, keys or SDKs. Use it only with content you legally own.
