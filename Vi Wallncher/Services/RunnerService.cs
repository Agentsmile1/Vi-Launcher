using System.IO;
using ViWallncher.Models;

namespace ViWallncher.Services;

public sealed class RunnerService
{
    public static string SourceDir(RunnerProfile p) => Path.Combine(Paths.Root, "sources", p.Id);

    public static string ExePath(RunnerProfile p)
    {
        var dir = SourceDir(p);
        if (!string.IsNullOrWhiteSpace(p.Exe))
            return Path.Combine(dir, p.Exe.Replace('\\', Path.DirectorySeparatorChar));

        return FindBuiltExe(dir);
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

        log($"=== {p.Name}: requirements ===");
        foreach (var dependency in p.Dependencies)
        {
            if (!await EnsureDependencyAsync(dependency, log, ct)) return false;
        }

        var dir = SourceDir(p);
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
            log("=== Source: git clone --depth 1 ===");
            if (await ProcessRunner.RunAsync("git", $"clone --depth 1 \"{p.GitUrl}\" \"{dir}\"", null, log, ct) != 0)
            {
                log("[!!] git clone failed.");
                return false;
            }
        }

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
        if (!Directory.Exists(Path.Combine(SourceDir(p), ".git")))
            return ("Install the runner first.", false);

        var local = await GetHeadAsync(SourceDir(p), ct, full: true);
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
