# Changelog

All notable changes to Vi Launcher, newest first. Versions match the release file names
(`ViLauncher-<version>-setup.exe` on Windows, `ViLauncher-<version>-linux-x86_64.zip` on Linux).

## 2.3.6 — 2026-12-13

### Added

- **The Steam shortcut starts the game at once.** The shortcut now passes `--play`, so Steam opens
  Vi Launcher and the picked game together. Steam counts the game it started, so your profile shows
  the shortcut name while you play. Start the game from Steam, not from the launcher window.
- **A Steam-started window always opens.** Steam counts the process it started, so that window is
  never merged into one that is already open.

## 2.3.5 — 2026-12-13

### Fixed

- **The Steam card finds Steam on a PC with no shortcut yet.** Steam keeps its shortcut list in
  `userdata\<account>\config\shortcuts.vdf`, and a new account has no such file. The card looked only for
  that file, so it said "Steam was not found on this PC." It now finds the account used last and creates
  the file when it is missing. If Steam has no account folder at all, the message says that.
- **The success note names the next step.** When Steam is on, the note says to close Steam and start it
  again to see the shortcut.

## 2.3.4 — 2026-12-13

### Added

- **Game files check.** Settings → Game files saves a list of the files in your game folder, with each
  file's name and byte size. A later check names the files that are missing or have a different size.
  Nothing is downloaded.
- **Steam card.** Settings → Steam adds the picked runner to Steam as a non-Steam shortcut, so Steam
  starts Vi Launcher with your runner and game. Steam shows the game name you type (Grand Theft Auto VI
  by default) or the runner name. The name also updates when the game starts and Steam is on. Close Steam
  before you add, then start it again to see the shortcut.

## 2.3.3 — 2026-12-11

### Changed

- **Only Portwatch ports in the sidebar.** The project cards are gone: Darner, VODKA, ReVIctory, Victory -
  SandBar, XCL and Custom Runner. `Data\runners.json` is an empty list now, so the rail lists the
  Portwatch builds and nothing else. Search and the Runners page still work on the ports.

## 2.3.2 — 2026-12-11

### Changed

- **The sidebar is short.** The "All projects" heading is gone. The rail shows the first three projects
  (Darner, VODKA, ReVIctory) and then every Portwatch port. A search still looks through every runner.
- **The old C# app is gone.** The 1.x .NET sources are removed, so the repository holds one launcher. The
  setup build files stay in `Vi Launcher/` (`installer/`, `Data/runners.json`, the app icon), where the
  release workflow uses them.

### Fixed

- **No dead-code warning in the build.** The Portwatch feed's unused report count and status fields are
  removed.

## 2.3.1 — 2026-12-11

### Fixed

- **The window corners are rounded on Windows 11.** The launcher draws its own title bar, so Windows
  took it for a custom window and left the corners square. It now asks the desktop window manager for
  the same 8-pixel round the system uses. A maximized window keeps square corners, as in Windows 11.
  Windows 10 and Linux show no change.

## 2.3.0 — 2026-12-11

### Added

- **VODKA in the runner list.** The Runners page has a VODKA card for `Viztay/vodka-Copia`, the fast
  Windows x64 fork of larp by skuza. **Install** takes the prebuilt `vodka-win64.zip` from the
  `skuza-oss/vodka` releases, so nothing is compiled, and **Play** starts it as
  `vodka.exe run "<your game exe>" --execute` plus the Series X or Series S switch. It needs an NVIDIA
  RTX card and your own copy of the game.
- **A runner can take its download from another repository.** The new `releaseUrl` field in
  `Data\runners.json` names the repository whose GitHub releases hold the prebuilt file, which a fork
  with no releases of its own needs. The Install and update checks read it; the source fallback still
  clones `gitUrl`.

### Fixed

- **A release with two programs starts the runner, not its GUI.** The VODKA zip holds `vodka.exe` and
  `vodka-launcher.exe`. A release install now starts the executable the card names, instead of the
  newest one it finds.

## 2.2.0 — 2026-12-10

### Added

- **A Linux build.** The same launcher now compiles and runs on 64-bit Linux from one binary, with its own
  release zip, `ViLauncher-<version>-linux-x86_64.zip`, built by the release workflow next to the Windows
  setup. The release is one version, so both systems get the same update.
- **Ports that work on Linux, kept apart.** The Portwatch feed already splits its reports by system. The
  Ports page has a **Linux builds only** button that keeps just the builds somebody has run on Linux and
  shows their Linux report count and frame rate instead of the mixed numbers. It is on by default on Linux.
- **A port starts through Wine on Linux.** Every Portwatch build is a Windows program, so the launcher
  starts it with `wine` and says so when Wine is missing instead of failing silently.
- **The launcher updates itself on Linux.** The update check reads the Linux zip, verifies its SHA-256,
  unpacks the new binary beside the old one, swaps it in and starts it again. The previous file is kept as
  `ViLauncher.old` until the swap is done.

### Changed

- **Linux keeps its files where Linux expects them.** State, sources and downloads live in
  `~/.local/share/vi-launcher/` (`$XDG_DATA_HOME/vi-launcher` when set). Windows still uses
  `%LOCALAPPDATA%\ViLauncher`, so an existing install keeps its settings.
- **Missing build tools report the package to install.** On Linux there is no `winget`, so a missing
  `git`, `cmake`, Rust or compiler now logs the `apt`, `pacman`, `dnf` or `zypper` command to run instead.

## 2.1.0 — 2026-12-08

### Fixed

- **A port keeps its place when Portwatch renames it.** An installed port lived in a folder named after
  its repository, and the picked port was matched by its name, so a rename on Portwatch — or the
  repository moving — left the launcher looking in the wrong folder: the port you had already built showed
  as **not installed**, and your picked port disappeared from Home and Ports. A port now lives in
  `sources\port-<its name>`, and the feed's own build key, which survives a rename, moves the folder, its
  recorded version, the current selection and your pick over to the new name. Each move is written to the
  console and `app.log`.
- **Installs from earlier builds are taken over.** Folders an older launcher named after the repository
  (`sources\port-owner-repo`) are moved to the port's current name on the first start after updating, so a
  port that is already built does not have to be built again.

## 2.0.9 — 2026-12-08

### Changed

- **Releases are built and published by GitHub Actions.** Pushing a `v<version>` tag now runs the launcher's
  tests on a Windows runner, builds `ViLauncher-<version>-setup.exe` with Inno Setup, and attaches the setup
  and its SHA-256 to the GitHub release, so a release no longer has to be built and uploaded by hand. The
  asset names and the updater are unchanged.

## 2.0.8 — 2026-12-08

### Added

- **Only one launcher at a time.** Opening Vi Launcher while it is already running now brings the existing
  window forward and closes the new copy instead of starting a second one, so two processes can no longer
  fight over the same config file. A minimised launcher is restored to the front.

### Changed

- **The hero's Discord button shows the Discord logo.** The round community button in the bottom-right of the
  hero used to draw a plain "D"; it now draws the Discord mark, cropped to a circle and loaded once at
  startup, with the same hover brightening and the letter kept only as a fallback.

## 2.0.7 — 2026-12-08

### Fixed

- **The window always comes up.** A launch that arrives with a minimised or hidden show state — the
  updater relaunching the app, or Inno Setup's post-install run — could leave the launcher sitting in the
  taskbar instead of on screen. The first frame now restores and focuses the window.
- **A crisper taskbar icon.** The window icon is handed to Windows at full size instead of a 64 px
  thumbnail, so the taskbar, Alt-Tab and the titlebar draw the real artwork rather than a washed-out copy.

### Changed

- **One place to bump the version.** The app reports `CARGO_PKG_VERSION`, so `Cargo.toml` is the only
  version to edit; the publish script reads it from there and refuses a `-Version` that disagrees.
- **Tests for the updater.** Thirteen unit tests now cover version parsing, installer and checksum asset
  choice, digest normalisation and the GitHub-only download trust check.

## 2.0.6 — 2026-12-08

### Changed

- **A new app icon.** `assets\app.ico` is rebuilt from the new Vi Launcher artwork as a proper 7-size icon
  (16, 24, 32, 48, 64, 128 and 256 px), so Explorer, the taskbar, shortcuts and the setup all draw it
  crisply. The in-app icon and fallback artwork use the new `app.png`.
- **New hero art on the build page.** The hero is the GTA VI key art, converted to a 1920×1080 JPEG and
  embedded in the exe.

### Fixed

- **No more banding over the hero and the backdrop.** The background and overlay gradients were painted as
  48 solid strips, which read as vertical stripes across the hero. They are single GPU-interpolated quads
  now, and the primary-action gradient is a true horizontal pink-to-violet sweep with rounded ends.

## 2.0.5 — 2026-12-08

### Changed

- **A Vice City night theme.** The app moves from neutral black and grey to deep indigo and violet: a
  sunset backdrop with a pink bloom along the bottom, violet cards, borders and inputs, rounded navigation
  with a gradient pill for the current page, and a pink-to-violet gradient on primary actions that lights a
  thin neon ring on hover. Text and status colours were retuned to sit on the new background.

## 2.0.4 — 2026-12-08

### Changed

- **The launcher exe carries the Vi Launcher icon.** `build.rs` embeds `assets\app.ico` and the product
  and version information into `ViLauncher.exe`, so Explorer, the taskbar, a pinned shortcut and the setup
  show the app icon instead of the generic Windows executable icon.

## 2.0.3 — 2026-12-08

### Changed

- **Installs are a `setup.exe` now, not an `.msi`.** The installer is built with Inno Setup from
  `installer\ViLauncher.iss` as `dist\ViLauncher-<version>-setup.exe`. It installs to the same
  `C:\Program Files\Vi Launcher` folder with the same Start Menu, desktop and Settings → Apps entries, and
  upgrades an existing install in place. Run over an older MSI install it removes that MSI product first, so
  the old entry does not linger next to the new one.
- **The updater installs the setup directly.** The download is still checked against its published SHA-256
  and against the version the installer itself reports, then run elevated and silent. The setup closes the
  launcher, installs, and reopens it with `/updated=<version>`, which shows as **Successfully updated!**

### Note

- Builds 2.0.1 and older look for an `.msi` asset, so they cannot update themselves to this release. Install
  `ViLauncher-2.0.3-setup.exe` once by hand; releases after it update normally.

## 2.0.1 — 2026-12-07

### Fixed

- **The launcher no longer downloads runners on its own.** A runner marked `"autoUpdate": true` (Darner) was
  installed on startup when it was missing and replaced with its newest GitHub release on every launch, with no
  question asked. With that release lookup rate-limited it fell into a loop that rebuilt the runner from source
  every time the launcher opened. Automatic install and update are gone; a runner is only fetched when you press
  **Install**, **Check for updates** (which checks and never downloads), or **Play** on a runner that is not
  installed yet.
- **A runner built from source now counts as installed.** The build left its binary in `target\release` while the
  launcher looked for it beside the source root, so a repository build was reported as "no executable found" and
  started over on the next attempt. The built exe is now copied into place, and a unit test covers it.

### Changed

- **Lower memory.** A different allocator for the per-frame UI churn, textures sized to what is drawn (96 px
  avatars, 64 px window icon), the Portwatch banner art decoded only when that page is opened, and a smaller
  console buffer. Measured against 2.0.0 on the same PC: **61 MB instead of 82 MB** in Task Manager's Memory
  column and **95 MB instead of 125 MB** total working set, with startup unchanged at about 150 ms.
- The graphics renderer and driver are written to the log once at startup, so a slow or heavy PC can be
  diagnosed from `app.log`.

### Install

`ViLauncher-2.0.1-x64.msi`, or let an installed 2.0.0 copy update itself from Settings → Launcher update.

## 2.0.0 — 2026-12-07

### Changed

- **Vi Launcher is now a native Rust app.** The whole launcher — runner install/update/build/launch, the
  Portwatch feed, avatars, settings, console, and the MSI self-update — has been rewritten from C#/WPF to
  Rust on an [egui](https://github.com/emilk/egui) renderer. There is no .NET runtime and no WebView inside
  the app any more, and the window, layout and behaviour are the same, page for page.
- **It starts faster and uses less memory.** Measured on the same PC, back to back: the window appears in
  **~140 ms** instead of ~580 ms (15 s on a first run that unpacks the single-file .NET exe), working set is
  **~124 MB** instead of ~174 MB, and the process runs 14 threads instead of 33. The executable is **6.2 MB**
  instead of 162.7 MB.
- **The window is per-monitor DPI aware and fits the display.** The window is sized from the real screen DPI
  and work area instead of fixed pixels, so on a 150%-scaled screen the right edge of the nav bar and the
  console panel are no longer drawn outside the window.
- **Upgrading keeps everything.** The MSI keeps the same `UpgradeCode`, so 2.0.0 replaces 1.x in place.
  Settings, cached avatars, logs and built runner sources live in `%LOCALAPPDATA%\ViLauncher` exactly as
  before, and `Data\runners.json`, `config.json` and `logs\app.log` keep their formats — an existing 1.6.x
  install upgrades without losing anything.

### Install

`ViLauncher-2.0.0-x64.msi`, or let an installed 1.6.x copy update itself from Settings → Launcher update.

## 1.6.2 — 2026-12-06

### Fixed

- **Auto-update keeps checking while the launcher is open.** With auto-update on, Vi Launcher checked
  GitHub once when it started and then stayed silent until the next launch, so a release published during a
  session was never noticed. It now checks at startup and again every five minutes, starts the timer the
  moment you switch the setting on (with an immediate check), and stops it when you switch it off. An update
  that is already offered is not re-checked, and **Remind Me Later** still means next start: the five-minute
  check leaves a postponed update alone. Checks only happen while nothing else is running, so they cannot
  interrupt a download or the elevated install. The setting's tooltip and note now say what it does.

### Install

`ViLauncher-1.6.2-x64.msi`, or let an installed 1.6.x copy update itself from Settings → Launcher update.

## 1.6.1 — 2026-12-06

### Changed

- **Project tiles show the real project icon.** Portwatch links a GitHub repository for every build, so the
  sidebar tile now uses that repository owner's avatar instead of the coloured initials: each project is
  recognisable at a glance, and the build page shows the selected project's icon too. Avatars are downloaded
  once (four at a time) and cached in `%LOCALAPPDATA%\ViLauncher\cache\avatars`, so they load instantly
  afterwards. A project without a repository, an account without an uploaded avatar, or an offline PC falls
  back to the initials tile instead of failing.

### Install

`ViLauncher-1.6.1-x64.msi`, or let an installed 1.6.0 copy update itself from Settings → Launcher update.

## 1.6.0 — 2026-12-06

### Changed

- **New shell: the launcher is a library.** The left rail lists every runner as a project row — avatar,
  name and install state — under a search box, with **Add a build**, the game executable and the version
  underneath. Build, Runner, Portwatch and Settings moved into a top bar beside the window controls, with a
  pink underline on the page you are on. Every control from the old layout is still there, so installing,
  launching, picking ports and updating behave exactly as before.
- **The build page is a hero.** The selected runner's artwork fills the page with its title,
  description, a pink **Play** pill, Series X/S and Stop, the install state, runners-installed and
  your-port stats, the launcher data path with **Change** / **Open folder**, and the Discord invite as a
  round floating button.
- **Portwatch opens with a banner** above the ranked table and the build detail panel.
- **One palette everywhere.** Black panels, hot-pink accents and violet highlights across cards, inputs,
  the console and the scrollbars — the stock grey scrollbars are gone.

### Added

- **Search** in the rail filters the project list while you type, by runner name or repository.
- **Per-runner avatars** — a colour tile with the runner's initials, so the rail is scannable at a glance.
- **Add a build** opens the launcher data folder with `Data\runners.json`.
- **Maximize** next to minimize and close.

### Install

`ViLauncher-1.6.0-x64.msi`, or let an installed 1.5.x copy update itself from Settings → Launcher update.

## 1.5.1 — 2026-12-06

### Fixed

- **The Discord buttons open the invite in the browser.** "Join our Discord" in the sidebar and in Settings
  first asked Windows to launch `discord://-/invite/<code>`, which handed the invite to the installed
  Discord app and failed outright on a PC without it. Both buttons now open
  `https://discord.gg/Qr6UhhfJp` in the default browser and never try the app, and the invite itself was
  updated.

### Install

`ViLauncher-1.5.1-x64.msi`, or let an installed 1.5.0 copy update itself from Settings → Launcher update.

## 1.5.0 — 2026-12-06

### Changed

- **The launcher updates itself through a real MSI major upgrade.** The old updater downloaded the MSI and
  let a generated `cmd` file wait for the window; the new one runs the whole Windows Installer cycle. It
  reads the version Windows Installer has installed (not the file that happens to be running), asks the
  official `Vi-Launcher` repository for the newest stable release, and offers it only when its
  `major.minor.build` is newer. The download resumes after an interruption and shows percentage, size and
  speed. The file is checked twice: its SHA-256 against the digest GitHub publishes for the asset (or a
  checksum file in the release), then opened as an MSI to confirm it is a real package for Vi Launcher's
  `UpgradeCode` and the expected version. Nothing is run when a check fails.
- **The upgrade is Windows Installer's own Major Upgrade.** The installer keeps
  `UpgradeCode 8F3C2B71-5D64-4A9E-9C1B-2E7A4D6F8B03` forever and gets a new `ProductCode` in every build,
  so the new MSI replaces the old product in `C:\Program Files\Vi Launcher` instead of sitting beside it.
  Same-version and older packages are refused by the MSI itself. Nothing in the package owns
  `%LOCALAPPDATA%\ViLauncher`, so settings, chosen runners and installed builds are untouched.
- **Settings → Launcher update shows the whole update:** installed and latest version side by side, the
  status line (Checking for updates..., A new update is available!, Downloading update..., Verifying
  installer..., Preparing installation..., Closing launcher..., Installing update..., Finalizing
  installation..., Restarting launcher..., Successfully updated!), a progress bar with percentage and
  speed, and **Update Now** / **Check for Updates** / **Remind Me Later**. The buttons lock while an update
  runs, so a double click cannot start two downloads or two installs.

### Added

- **Failure reporting after the restart.** The elevated helper waits for the launcher to exit, refuses to
  start while another Windows Installer operation holds `Global\_MSIExecute`, runs
  `msiexec /i ... /passive /norestart` with a verbose log, records the real exit code and the version that
  ended up installed in `%LOCALAPPDATA%\ViLauncher\updates\last-update.json`, and restarts the launcher
  through the shell so it does not inherit administrator rights. The next start shows "Successfully
  updated!" — or names the failure and the version still installed, keeps the installer and the log for a
  retry, and never claims success. Offline or rate-limited GitHub, a missing asset, an interrupted or
  corrupted download, a checksum mismatch, a wrong-product installer, low disk space, a declined elevation
  prompt and Windows Installer errors (1602, 1603, 1618, 1620, 1625, 1633) each produce a readable message.
- **`installer/Publish-Release.ps1`** builds the single-file exe and the MSI, writes
  `ViLauncher-<version>-x64.msi.sha256`, and creates the GitHub release with both files, so every release
  the updater can find also carries a verifiable checksum.

### Fixed

- **A successful upgrade could be reported as a failure.** When the helper could not read the installed
  version from Add/Remove Programs, it fell back to the executable's informational version, which .NET
  builds as `1.5.0+<commit>`. That string never matched the release version, so the post-install check could
  report an error after a clean install. The suffix is now stripped and only `major.minor.build` is
  compared.
- **No redundant elevation prompt.** The helper asked Windows for administrator rights even when the
  launcher was already running elevated; on some systems that second hop fails instead of being a no-op.
  It now starts directly when the process already has administrator rights and asks only when it does not.

### Verified

- Installed the per-machine MSI, launched it, and upgraded it in place to a 1.5.1 build through the real
  update helper: one Add/Remove Programs entry before and after, new `ProductCode`, replaced executable,
  user data in `%LOCALAPPDATA%\ViLauncher` untouched, launcher restarted itself, and the restarted app
  logged "Successfully updated!". Uninstalling afterwards kept the same user data.
- Downloading, checksum verification and installer validation were exercised against the published 1.4.1
  release asset; a modified copy was refused before it could run.

### Install

`ViLauncher-1.5.0-x64.msi`, or let a 1.4.x install update itself from Settings → Launcher update.

## 1.4.1 — 2026-12-06

### Fixed

- **Sidebar buttons no longer stay lit after the pointer leaves them.** Home, Runners, PortsWatching and
  Settings drew their hover tint with a short animation, and a fast pass over several entries could leave
  that tint frozen on buttons you were not on, so more than one looked selected. Hover and press highlights
  are now plain template states: only the page you are on keeps the highlight and the sunset bar, every other
  entry looks normal until you point at it. Every other button in the app (cards, Settings controls, runner
  actions) uses the same template, so they are fixed too.

## 1.4.0 — 2026-12-06

### Added

- **Darner is a first-class runner.** The renamed VIctory-NVIDIA now sits at the top of the Runners page.
  Install/Update downloads the newest `darner.exe` from the `tyr0nsur/Darner` GitHub mirror into
  `%LOCALAPPDATA%\ViLauncher\sources\darner` (no clone, no toolchain), and it starts as
  `darner.exe play "<your game_scarlett_master.exe>"`, the launch form its README documents. An Nvidia
  graphics profile pins DLSS Quality, which is Darner's own default; Off leaves every setting to its F1 menu.
  Darner ships no game files — point the launcher at your own dump.
- **Runners marked `"autoUpdate": true` keep themselves current.** At every start, after the window settles,
  the launcher installs such a runner when it is missing and moves it to its newest GitHub release when one
  exists, logging each step in the console. A task you started or a running game takes priority, and a failed
  check only writes a line to the log. Darner is the first runner using it.

## 1.3.0 — 2026-12-06

### Added

- **The launcher updates itself from GitHub.** At startup Vi Launcher asks the `Vi-Launcher` GitHub
  releases for the newest `ViLauncher-<version>-x64.msi`. When it is newer than the running build, an
  **Update to <version>** button appears under the sidebar and in Settings → Launcher update; one click
  downloads the installer into `%LOCALAPPDATA%\ViLauncher\updates\`, hands it to `msiexec`, closes the
  launcher and lets the per-machine install replace it in place. Windows asks for administrator rights once;
  game paths, runners and installed builds are untouched.
- **Auto-update switch.** Settings → Launcher update turns the startup check on or off, and **Check for
  updates** looks immediately. A failed check (offline, GitHub rate-limited) only writes a line to the log and
  leaves the app running.

## 1.2.0 — 2026-12-06

### Renamed

- **Vi Launcher.** The app, project file, assembly, window title, install folder (`C:\Program Files\Vi Launcher`),
  Start Menu and desktop shortcuts, registry key, settings folder (`%LOCALAPPDATA%\ViLauncher`) and installer
  (`ViLauncher-<version>-x64.msi`) are all branded Vi Launcher, and the repository is now `Vi-Launcher`.

### Changed

- **Vice City restyle.** Condensed 80s display type for page headings, section labels and the menu, a neon
gradient wordmark in the title bar, icon navigation with a sunset marker on the active page, a gradient-outlined
"current runner" card with a sunset stripe, and softly graded card panels so the pink/cyan palette reads
without the flat purple slabs.
- **Clearer UI.** Home now says what Play does (and switches its hint to Series X / Series S for package
  runners), the launch buttons are labelled "Play · Series X" / "Play · Series S", key buttons carry
  tooltips explaining install, update check, delete, stop and the console/GPU choices, the runner detail
  names the console and graphics sections by what they change, PortsWatching has column headers (rank, build,
  score, milestone, testers, FPS), and the console header says it shows commands and game output.
- **Series X / Series S run the package's cmd files.** The two launch buttons now start `series-x.cmd` and
  `series-s.cmd` themselves instead of calling `bin\launch.ps1` directly. Standard input is redirected from
  NUL, so the wrapper's final `pause` returns on its own when the game closes, and Stop still ends the whole
  tree (cmd, PowerShell, runner, game). A package without those scripts keeps the `launch.ps1` fallback.

### Fixed

- **Play through a package runner no longer reports a false failure.** The CNF/larp launcher runs through
  the shell, where output cannot be redirected; the launcher called the output readers anyway, so it logged
  "Could not start the runner" after the game had started and never offered Stop. The process is now tracked
  before its readers, and only redirected streams are read.
- **Cancel really cancels.** A cancelled install/update used to surface as "git clone failed" (or another
  command's error), because cancellation was swallowed and treated as a non-zero exit. It now logs
  "Cancelled." and stops the command tree.
- **The PortsWatching badge sits next to the menu label** instead of replacing the item's icon and label, and
  the active-page marker keeps working.
- **Picking another game executable updates the game folder** when the exe lives outside the current folder,
  so a package runner is pointed at the game you actually selected.
- **A hand-edited config with `null` maps no longer crashes the runner detail panel.** Fractional numbers in
  the Portwatch feed no longer blank the board, and a background refresh keeps the build row you were
  reading selected.

### Install

Same as 1.1.0, using `ViLauncher-1.2.0-x64.msi`: double-click it or run `msiexec /i` and let it replace the
older install. It is still self-contained and unsigned (SmartScreen may warn), and app data stays in
`%LOCALAPPDATA%\ViLauncher\`.

## 1.1.0 — 2026-12-05

The first 1.x build. It keeps the 0.4.0 installer identity (`UpgradeCode` unchanged), so it upgrades an
existing 0.4.0 or older install in place.

### Added

- **Delete button for a runner.** The runner detail card can remove the installed copy in
  `%LOCALAPPDATA%\ViLauncher\sources\<id>`. It asks for confirmation first, clears read-only files left by
  Git checkouts or unzipped releases, forgets the recorded version, and refreshes the card to "not installed".
  It is disabled while an install/update or the game is running. The card stays in the list, so the runner can
  be installed again at any time.
- **Series X and Series S launch buttons for CNF.** A runner whose package ships `bin\launch.ps1` (CNF/larp)
  gets two launch buttons instead of one Play/Launch, both on Home and in the runner detail: **Series X** runs
  the script as-is, **Series S** adds `-SeriesS`. They install the runner first when it is missing, and Stop
  kills the whole process tree (PowerShell, `larp.exe` and the game).
- **Package log on failure.** When a package launcher exits with a non-zero code, the console shows the end of
  the package's own `logs\play.log`, so a failed start is visible without opening the folder.

### Changed

- **CNF is the default runner.** A fresh launcher selects CNF (`gamingwithhomie/larp` from the Portwatch feed)
  as soon as the board loads it. A runner you picked yourself still wins on later starts. The provisional first
  runner shown while the feed is still loading is no longer saved, which is what previously made ReVIctory
  stick instead of CNF.
- **Play starts a package through its own script.** When `launch.ps1` sits next to a runner's executable, the
  launcher runs it in the package folder instead of starting the bare executable, and keeps the package's
  `game-dir.txt` in step with the game folder set in the launcher.
- **Version 1.1.0** in the window, console banner, assembly, MSI and both HTTP user agents.

### Fixed

- **CNF/larp was launched without its setup.** Starting `larp.exe` directly skipped `game-dir.txt`, the
  `LARP_DATA_DIR` / `LARP_CACHE_DIR` / `LARP_DLSS_PATH` / `LARP_FSR_PATH` variables, `--execute` and the
  console switch, so the package could not run the way its README describes. The launcher now uses the
  package's own launch path.
- **Failures during installs and launches could go unlogged.** Process-exit handlers are guarded, command
  failures are reported instead of escaping, background task faults are written to the log, and the window no
  longer depends on a clean `ExitCode` read to finish its bookkeeping.
- **No trace of a session end.** The log records when the window closes normally, which tells a clean exit
  apart from a crash; launch lines name the exact executable and arguments used.

### Install

1. Download `ViLauncher-1.1.0-x64.msi` from the release (for a test build it is in `Vi Launcher\dist\`).
2. Double-click it, or run `msiexec /i ViLauncher-1.1.0-x64.msi` from a terminal; Windows asks for elevation.
3. It installs for all users in `C:\Program Files\Vi Launcher` and adds Start Menu and desktop shortcuts,
   so Windows Search finds it, plus an entry in Settings → Apps for uninstall.
4. The app is self-contained — no .NET runtime or SDK is needed on the PC. The MSI is unsigned, so SmartScreen
   may warn; choose **More info → Run anyway**.
5. Settings and runner files live in `%LOCALAPPDATA%\ViLauncher\` and are kept across upgrades and uninstalls.
   Delete that folder to start completely clean.

## 0.4.0 — 2026-12-05

### Added

- **Install from GitHub releases.** Install/Update asks the GitHub API for the newest non-draft release and
  picks a usable Windows asset: `.zip` or `.exe`, skipping checksums, symbols, `.pdb`, source and debug
  archives, installers, and Linux/macOS assets. It streams the download to a temp folder, unpacks into a
  staging folder, finds the executable, copies the result into `sources\<id>` and records the tag and
  relative exe path in a `.vi-release` marker. Those runners need no Git, Rust or C++ toolchain.
- **Real release updates.** Check for updates compares the installed release tag with the newest release and
  reports either "Up to date (release …)" or "Update available: GitHub release …". A failed release update
  keeps the working installed release instead of breaking it.
- **Play installs and runs.** Play installs the selected runner first when it is missing, opens the game-exe
  picker when none is set, and logs the exit code when the runner closes.

### Changed

- **Full source fallback.** Repositories without a usable release are cloned in full (no shallow copy, so the
  build has the files it needs) and built with the existing recipe. A checkout that never produced an
  executable is replaced by the release instead of retrying the same failing build forever.
- **Faster console and UI.** Console output is buffered and painted in one pass instead of one layout pass per
  line, the log file stays open instead of being reopened (with folder checks) for every line, executable
  lookups are cached for 20 seconds, and idle animations are capped at 30 fps.

## 0.3.3 — 2026-12-05

- Rebuilt the app icon from a high-resolution render: a new multi-size `.ico` (16–256 px, 32-bit) replaces the
  upscaled screenshot, so the palms and play glyph are sharp in the taskbar, Start Menu and exe.
- Removed the stale `americas` duplicate from the repository and added a root README describing the layout,
  requirements, build and installer steps.
- Published as `ViLauncher-0.3.3-x64.msi`; the `UpgradeCode` and per-machine install location were unchanged.

## Before 0.3.3 — initial builds

The features the launcher shipped with, present in the 0.3.3 source:

- **Home** — selected runner, build status, one big Play button, chosen game exe/folder and the picked port.
- **Runners** — one card per entry in `Data\runners.json`: install/update (winget dependencies → `git clone` /
  `git pull --ff-only` → build), check for upstream changes, launch, stop. Every Portwatch VI build is listed
  as its own runner too, with automatic `cargo build --release --workspace` or CMake detection and the newest
  built exe used as the launch target.
- **Per-runner options** — console mode (Series X / Series S / Off) and graphics-card profile
  (AMD / Nvidia / Off) when the runner definition supplies the switches or recommended settings.
- **PortsWatching** — the public Portwatch VI community feed (`portwatch-vi.xyz/data/community.json`): every
  build, ranked ones with score, milestone, testers and frame rate, the rest as "testing"; inspect a build,
  set it as your pick, open or copy its repository, and automatic 5-minute checks with new-build badges and a
  sidebar counter. Read-only — that page never downloads or launches anything.
- **Settings** — game folder and executable, Discord invite, launcher data folder, runner-list reload.
- **Console** — live command and game output, duplicated to `%LOCALAPPDATA%\ViLauncher\logs\app.log`.
- **WPF shell** — custom title bar, fade/slide page transitions, hover glides, self-contained single-exe
  publish, and the per-machine WiX MSI with Start Menu, desktop shortcut and Settings → Apps uninstall entry.

Versioning note: the app went 0.x through 0.4.0 and jumps to 1.1.0 because this build bundles the
package-launcher support, runner management and reliability work rather than a single small fix.
