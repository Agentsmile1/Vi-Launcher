using System.IO;
using System.Text;
using ViWallncher.Models;

namespace ViWallncher.Services;

public sealed class RunnerService
{
    /// <summary>Marks a source folder that holds an unpacked GitHub release instead of a build.</summary>
    public const string ReleaseMarkerName = ".vi-release";

    private static readonly object ExeCacheGate = new();
    private static readonly Dictionary<string, (string Exe, DateTime CheckedUtc)> ExeCache =
        new(StringComparer.OrdinalIgnoreCase);
    private static readonly TimeSpan ExeCacheLifetime = TimeSpan.FromSeconds(20);

    private readonly ReleaseService _releaseService = new();

    public static string SourceDir(RunnerProfile p) => Path.Combine(Paths.Root, "sources", p.Id);

    public static string ReleaseMarkerPath(RunnerProfile p) => Path.Combine(SourceDir(p), ReleaseMarkerName);

    /// <summary>Tag recorded by the last release install, or an empty string.</summary>
    public static string ReadReleaseTag(string dir)
    {
        try
        {
            var marker = Path.Combine(dir, ReleaseMarkerName);
            if (!File.Exists(marker)) return "";

            foreach (var line in File.ReadLines(marker))
                return line.Trim();
        }
        catch
        {
            // A damaged marker simply means "not a release install".
        }

        return "";
    }

    /// <summary>Executable recorded by the last release install, or an empty string.</summary>
    public static string ReadReleaseExe(string dir)
    {
        try
        {
            var marker = Path.Combine(dir, ReleaseMarkerName);
            if (!File.Exists(marker)) return "";

            var lines = File.ReadAllLines(marker);
            if (lines.Length < 2) return "";

            var relative = lines[1].Trim();
            if (relative.Length == 0) return "";

            var exe = Path.Combine(dir, relative);
            return File.Exists(exe) ? exe : "";
        }
        catch
        {
            return "";
        }
    }

    /// <summary>
    /// A release install records the executable it unpacked, so the profile's source layout does
    /// not matter. The result is cached because the UI asks for it several times per refresh.
    /// </summary>
    public static string ExePath(RunnerProfile p)
    {
        var dir = SourceDir(p);

        lock (ExeCacheGate)
        {
            if (ExeCache.TryGetValue(dir, out var cached) &&
                DateTime.UtcNow - cached.CheckedUtc < ExeCacheLifetime)
                return cached.Exe;
        }

        var releaseExe = ReadReleaseExe(dir);
        string exe;
        if (releaseExe.Length > 0)
            exe = releaseExe;
        else if (!string.IsNullOrWhiteSpace(p.Exe))
            exe = Path.Combine(dir, p.Exe.Replace('\\', Path.DirectorySeparatorChar));
        else
            exe = FindBuiltExe(dir);

        lock (ExeCacheGate) ExeCache[dir] = (exe, DateTime.UtcNow);
        return exe;
    }

    /// <summary>Searches a folder for a runnable executable, e.g. a freshly unpacked release.</summary>
    public static string FindExeIn(string dir) => FindBuiltExe(dir);

    /// <summary>True when the runner's package ships its own launch script (CNF/larp does).</summary>
    public static bool HasPackageLaunch(RunnerProfile p)
    {
        var exeDir = Path.GetDirectoryName(ExePath(p));
        return !string.IsNullOrWhiteSpace(exeDir) && File.Exists(Path.Combine(exeDir, "launch.ps1"));
    }

    /// <summary>Removes a runner's downloaded/built folder, so it can be installed again later.</summary>
    public static void DeleteSource(RunnerProfile p)
    {
        var dir = SourceDir(p);
        if (!Directory.Exists(dir)) return;

        // Git and unzipped releases can leave read-only files; those block a recursive delete.
        foreach (var file in Directory.EnumerateFiles(dir, "*", SearchOption.AllDirectories))
        {
            try { File.SetAttributes(file, FileAttributes.Normal); }
            catch { /* a file we cannot touch makes the delete below report it */ }
        }

        Directory.Delete(dir, recursive: true);
        InvalidateExeCache();
    }

    /// <summary>A launcher that ships inside an unpacked package instead of a bare executable.</summary>
    public sealed record PackageLaunch(string FileName, string Arguments, string WorkingDirectory, string Description);

    /// <summary>
    /// Some ports ship a package with its own launch script. CNF/larp documents configure.cmd and
    /// then series-x.cmd (Series S: series-s.cmd); both run bin\launch.ps1, which reads game-dir.txt,
    /// sets LARP_DATA_DIR/LARP_CACHE_DIR and passes the game path and --execute to the runner.
    /// Starting the bare exe skipped all of that, so those packages are started through their script.
    /// </summary>
    public static PackageLaunch? FindPackageLaunch(
        RunnerProfile p, AppConfig config, string? console = null)
    {
        var exeDir = Path.GetDirectoryName(ExePath(p));
        if (string.IsNullOrWhiteSpace(exeDir)) return null;

        var script = Path.Combine(exeDir, "launch.ps1");
        if (!File.Exists(script)) return null;

        // launch.ps1 resolves its package folder from its own location (bin\..), and series-x.cmd
        // starts it from there; the working directory follows the same layout.
        var packageRoot = Directory.GetParent(exeDir)?.FullName ?? exeDir;
        WriteGameDirFile(script, packageRoot, config);

        var mode = console ?? (config.ConsoleMode.TryGetValue(p.Id, out var saved) ? saved : "");

        // The package README starts series-x.cmd / series-s.cmd, so run those exact files. stdin comes
        // from NUL so the trailing "pause" in the wrapper returns by itself when the game closes.
        var cmdScript = Path.Combine(packageRoot, mode == "s" ? "series-s.cmd" : "series-x.cmd");
        if (File.Exists(cmdScript))
        {
            return new PackageLaunch("cmd.exe", $"/c call \"{cmdScript}\" <nul", packageRoot,
                $"Started with {Path.GetFileName(cmdScript)}.");
        }

        var arguments = $"-NoProfile -ExecutionPolicy Bypass -File \"{script}\"";
        if (mode == "s") arguments += " -SeriesS";

        return new PackageLaunch("powershell.exe", arguments, packageRoot,
            "Started with the package's own launch.ps1 (the script behind series-x.cmd / series-s.cmd).");
    }

    /// <summary>Packages such as CNF read their game folder from game-dir.txt, so keep it in step.</summary>
    private static void WriteGameDirFile(string script, string packageRoot, AppConfig config)
    {
        var gameFolder = (config.GameFolder ?? "").Trim().Trim('"').TrimEnd('\\');
        if (gameFolder.Length == 0 || !Directory.Exists(gameFolder)) return;

        try
        {
            if (!File.ReadAllText(script).Contains("game-dir.txt", StringComparison.OrdinalIgnoreCase))
                return;

            var file = Path.Combine(packageRoot, "game-dir.txt");
            var current = File.Exists(file)
                ? File.ReadLines(file).FirstOrDefault()?.Trim().TrimEnd('\\') ?? ""
                : "";
            if (string.Equals(current, gameFolder, StringComparison.OrdinalIgnoreCase)) return;

            File.WriteAllText(file, gameFolder + Environment.NewLine, new UTF8Encoding(false));
        }
        catch
        {
            // The package script reports its own problems; a read-only package must not break Play.
        }
    }

    /// <summary>Drops cached executable lookups after the source tree or its build output changed.</summary>
    public static void InvalidateExeCache()
    {
        lock (ExeCacheGate) ExeCache.Clear();
    }

    public bool IsInstalled(RunnerProfile p)
    {
        var exe = ExePath(p);
        return !string.IsNullOrWhiteSpace(exe) && File.Exists(exe);
    }

    /// <summary>Output folders a source build usually lands in, most likely first.</summary>
    private static readonly string[] BuildOutputFolders =
    {
        Path.Combine("target", "release"),
        Path.Combine("target", "debug"),
        Path.Combine("build", "Release"),
        Path.Combine("build", "Release", "bin"),
        "build",
        "out",
        Path.Combine("bin", "Release"),
        Path.Combine("x64", "Release"),
    };

    /// <summary>Newest executable in the usual build folders, for runners without a fixed exe path.</summary>
    private static string FindBuiltExe(string dir)
    {
        if (string.IsNullOrWhiteSpace(dir) || !Directory.Exists(dir)) return "";

        try
        {
            foreach (var relative in BuildOutputFolders)
            {
                var folder = Path.Combine(dir, relative);
                if (!Directory.Exists(folder)) continue;

                var exe = Directory.EnumerateFiles(folder, "*.exe", SearchOption.TopDirectoryOnly)
                    .OrderByDescending(File.GetLastWriteTimeUtc)
                    .FirstOrDefault();
                if (exe != null) return exe;
            }

            var nested = Directory.EnumerateFiles(dir, "*.exe", SearchOption.AllDirectories)
                .Where(file => !IsBuildNoise(Path.GetRelativePath(dir, file)))
                .OrderByDescending(File.GetLastWriteTimeUtc)
                .FirstOrDefault();
            return nested ?? "";
        }
        catch (Exception)
        {
            return "";
        }
    }

    private static bool IsBuildNoise(string relativePath) =>
        relativePath.Split(Path.DirectorySeparatorChar).Any(part =>
            part.Equals("deps", StringComparison.OrdinalIgnoreCase) ||
            part.Equals("build", StringComparison.OrdinalIgnoreCase) ||
            part.Equals("incremental", StringComparison.OrdinalIgnoreCase) ||
            part.Equals("CMakeFiles", StringComparison.OrdinalIgnoreCase));

    /// <summary>Build recipe for a repository that ships none: Rust and CMake are the common ones.</summary>
    private static List<string> DetectBuildCommands(string dir)
    {
        if (File.Exists(Path.Combine(dir, "Cargo.toml")))
            return new List<string> { "cargo build --release --workspace" };

        if (File.Exists(Path.Combine(dir, "CMakeLists.txt")))
            return new List<string>
            {
                "cmake -S . -B build -DCMAKE_BUILD_TYPE=Release",
                "cmake --build build --config Release",
            };

        return new List<string>();
    }

    /// <summary>Downloads/updates the source and builds it. True when the runner can be launched.</summary>
    public async Task<bool> InstallOrUpdateAsync(
        RunnerProfile p, AppConfig config, Action<string> log, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(p.GitUrl))
        {
            log($"[!!] {p.Name}: no repository URL is set in Data\\runners.json.");
            return false;
        }

        var dir = SourceDir(p);
        InvalidateExeCache();

        // A usable GitHub release installs without a clone or a toolchain. A checkout that never
        // produced a runnable build (a failed cargo build, for example) gets the release too,
        // instead of retrying the same build forever.
        var hasSource = Directory.Exists(Path.Combine(dir, ".git"));
        var releaseInstalled = File.Exists(Path.Combine(dir, ReleaseMarkerName));

        if (!hasSource || releaseInstalled || !IsInstalled(p))
        {
            var releaseTag = await _releaseService.InstallAsync(p, dir, log, ct);
            if (releaseTag != null)
            {
                config.InstalledVersions[p.Id] = releaseTag;
                InvalidateExeCache();
                log($"[ok] {p.Name} is ready (GitHub release {releaseTag}).");
                return true;
            }

            if (releaseInstalled && IsInstalled(p))
            {
                log($"[..] {p.Name}: release update failed; keeping the installed release.");
                return true;
            }
        }

        log($"=== {p.Name}: requirements ===");
        foreach (var dependency in p.Dependencies)
        {
            if (!await EnsureDependencyAsync(dependency, log, ct)) return false;
        }

        if (Directory.Exists(Path.Combine(dir, ".git")))
        {
            log("=== Source: git pull --ff-only ===");
            if (await ProcessRunner.RunAsync("git", "pull --ff-only", dir, log, ct) != 0)
            {
                log("[!!] git pull failed.");
                return false;
            }
        }
        else
        {
            if (Directory.Exists(dir)) Directory.Delete(dir, recursive: true);
            Directory.CreateDirectory(Path.GetDirectoryName(dir)!);
            log("=== Source: git clone (full repository) ===");
            if (await ProcessRunner.RunAsync("git", $"clone \"{p.GitUrl}\" \"{dir}\"", null, log, ct) != 0)
            {
                log("[!!] git clone failed.");
                return false;
            }
        }

        // The working tree changed, so anything cached about its built output is stale.
        InvalidateExeCache();

        var revision = await GetHeadAsync(dir, ct);
        if (revision.Length > 0) config.InstalledVersions[p.Id] = revision;

        var commands = p.BuildCommands.Count > 0 ? p.BuildCommands : DetectBuildCommands(dir);
        if (commands.Count == 0)
        {
            log($"[ok] {p.Name}: nothing to build (no Cargo.toml or CMakeLists.txt at the repository root).");
            return IsInstalled(p);
        }

        foreach (var command in commands)
        {
            log("> " + command);
            var code = await ProcessRunner.RunAsync("cmd.exe", "/c " + command, dir, log, ct);
            if (code != 0)
            {
                log($"[!!] Build command failed (exit {code}).");
                return false;
            }
        }

        InvalidateExeCache();

        if (!IsInstalled(p))
        {
            log($"[!!] Build finished but no executable was found for {p.Name}. Set 'exe' in Data\\runners.json if it builds elsewhere.");
            return false;
        }

        log($"[ok] {p.Name} is ready.");
        return true;
    }

    /// <summary>Compares the installed revision with the repository HEAD.</summary>
    public async Task<(string Message, bool UpdateAvailable)> CheckForUpdateAsync(
        RunnerProfile p, CancellationToken ct)
    {
        var dir = SourceDir(p);

        if (!Directory.Exists(Path.Combine(dir, ".git")))
        {
            if (!Directory.Exists(dir)) return ("Install the runner first.", false);

            var installed = ReadReleaseTag(dir);
            if (installed.Length == 0) return ("Install the runner first.", false);

            var release = await _releaseService.GetLatestAsync(p, ct);
            if (release == null) return ("No GitHub releases found.", false);

            return string.Equals(installed, release.Tag, StringComparison.OrdinalIgnoreCase)
                ? ($"Up to date (release {release.Tag}).", false)
                : ($"Update available: GitHub release {release.Tag}.", true);
        }

        var local = await GetHeadAsync(dir, ct, full: true);
        if (local.Length == 0) return ("Unknown revision.", false);

        var lines = new List<string>();
        var code = await ProcessRunner.RunAsync(
            "git", $"ls-remote \"{p.GitUrl}\" HEAD", null,
            s => { lock (lines) lines.Add(s); }, ct);

        if (code != 0) return ("Could not reach the repository.", false);

        string remote;
        lock (lines)
        {
            remote = lines.Select(l => l.Trim())
                .FirstOrDefault(l => l.Length >= 40 && l[..40].All(Uri.IsHexDigit))?[..40] ?? "";
        }

        if (remote.Length == 0) return ("Unknown remote revision.", false);

        return string.Equals(local, remote, StringComparison.OrdinalIgnoreCase)
            ? ("Up to date.", false)
            : ("Update available: the source changed upstream.", true);
    }

    /// <summary>Command line, environment and a one-line summary for launching a runner.</summary>
    public (string Args, Dictionary<string, string> Env, string Summary) BuildLaunch(
        RunnerProfile p, AppConfig config)
    {
        var env = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var extra = new List<string>();
        var summary = "";

        var gpu = config.RunnerGpu.TryGetValue(p.Id, out var g) ? g : "off";
        if (config.UseRecommended && gpu != "off" && p.Recommended.Count > 0)
        {
            RecommendedSet? set = null;
            if (!p.Recommended.TryGetValue(gpu, out set))
                p.Recommended.TryGetValue("both", out set);

            if (set != null)
            {
                foreach (var item in set.Env.Where(e => !string.IsNullOrWhiteSpace(e.Name)))
                    env[item.Name] = item.Value;
                if (!string.IsNullOrWhiteSpace(set.Args)) extra.Add(set.Args!);
                summary = "Recommended settings applied"
                          + (string.IsNullOrWhiteSpace(set.Summary) ? "." : ": " + set.Summary);
            }
        }

        var args = (p.LaunchArgs ?? "")
            .Replace("{gameExe}", config.GameExe)
            .Replace("{gameFolder}", config.GameFolder);

        if (p.ConsoleArgs != null)
        {
            var mode = config.ConsoleMode.TryGetValue(p.Id, out var m) ? m : "x";
            var consoleArg = mode switch
            {
                "x" => p.ConsoleArgs.X,
                "s" => p.ConsoleArgs.S,
                _ => null,
            };
            if (!string.IsNullOrWhiteSpace(consoleArg)) extra.Add(consoleArg!);
        }

        if (extra.Count > 0) args = args.TrimEnd() + " " + string.Join(" ", extra);

        return (args.Trim(), env, summary);
    }

    private static async Task<bool> EnsureDependencyAsync(
        RunnerDependency dependency, Action<string> log, CancellationToken ct)
    {
        if (await IsPresentAsync(dependency, ct))
        {
            log($"[ok] {dependency.Name}");
            return true;
        }

        if (string.IsNullOrWhiteSpace(dependency.WingetId))
        {
            log($"[!!] {dependency.Name} is missing and has no winget id.");
            return false;
        }

        log($"[..] {dependency.Name}: installing with winget");
        var args = $"install --id {dependency.WingetId} -e --silent --accept-package-agreements --accept-source-agreements {dependency.WingetOverride}".Trim();
        var code = await ProcessRunner.RunAsync("winget", args, null, log, ct);
        if (code != 0)
        {
            log($"[!!] winget could not install {dependency.Name} (exit {code}).");
            return false;
        }

        if (!await IsPresentAsync(dependency, ct))
            log($"[..] {dependency.Name} was installed; you may need to restart the launcher.");

        return true;
    }

    private static async Task<bool> IsPresentAsync(RunnerDependency dependency, CancellationToken ct)
    {
        var check = dependency.Check ?? "";

        if (check.StartsWith("command:", StringComparison.OrdinalIgnoreCase))
        {
            var exe = check["command:".Length..].Trim();
            if (exe.Length == 0) return true;
            return await ProcessRunner.RunAsync(
                "cmd.exe", $"/c where {exe} >nul 2>nul", null, _ => { }, ct) == 0;
        }

        if (string.Equals(check, "vsbuildtools", StringComparison.OrdinalIgnoreCase))
        {
            var vswhere = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
                "Microsoft Visual Studio", "Installer", "vswhere.exe");
            return File.Exists(vswhere);
        }

        return true;
    }

    private static async Task<string> GetHeadAsync(string dir, CancellationToken ct, bool full = false)
    {
        if (!Directory.Exists(dir)) return "";
        var lines = new List<string>();
        var code = await ProcessRunner.RunAsync(
            "git", full ? "rev-parse HEAD" : "rev-parse --short HEAD", dir,
            s => { lock (lines) lines.Add(s); }, ct);
        lock (lines)
            return code == 0 ? lines.FirstOrDefault()?.Trim() ?? "" : "";
    }
}
