using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Reflection;
using System.Text;
using System.Text.Json;

namespace ViLauncher.Services;

public sealed record LauncherRelease(
    Version Version, string Tag, string AssetName, string AssetUrl, long Size);

/// <summary>
/// Updates the launcher itself. A newer Vi Launcher release on GitHub is downloaded here and handed to
/// msiexec, so the app replaces itself instead of sending the user to the releases page for the installer.
/// The install is per-machine, so Windows asks for administrator rights once before the MSI runs.
/// </summary>
public sealed class LauncherUpdateService
{
    public const string RepoSlug = "Agentsmile1/Vi-Launcher";

    /// <summary>The version this executable was built as, from the project file.</summary>
    public static Version CurrentVersion { get; } =
        Assembly.GetExecutingAssembly().GetName().Version ?? new Version(1, 0);

    public static string CurrentVersionText => CurrentVersion.ToString(3);

    // Declared after CurrentVersion: static fields initialize in order, and the user agent reads it.
    private static readonly HttpClient Http = CreateClient();

    private static HttpClient CreateClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromMinutes(15) };
        client.DefaultRequestHeaders.UserAgent.ParseAdd($"ViLauncher/{CurrentVersionText} (self update)");
        client.DefaultRequestHeaders.Accept.ParseAdd("application/vnd.github+json");
        return client;
    }

    /// <summary>The newest published release that ships a launcher installer, or null.</summary>
    public async Task<LauncherRelease?> GetLatestAsync(CancellationToken ct)
    {
        var url = $"https://api.github.com/repos/{RepoSlug}/releases?per_page=10";
        using var response = await Http.GetAsync(url, ct);
        response.EnsureSuccessStatusCode();

        using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync(ct));
        if (doc.RootElement.ValueKind != JsonValueKind.Array) return null;

        foreach (var release in doc.RootElement.EnumerateArray())
        {
            if (release.TryGetProperty("draft", out var draft) && draft.ValueKind == JsonValueKind.True) continue;
            if (release.TryGetProperty("prerelease", out var pre) && pre.ValueKind == JsonValueKind.True) continue;

            var version = ParseVersion(Str(release, "tag_name"));
            if (version == null) continue;

            var installer = FindInstaller(release);
            if (installer == null) continue;

            return new LauncherRelease(
                version, Str(release, "tag_name"), installer.Value.Name, installer.Value.Url, installer.Value.Size);
        }

        return null;
    }

    /// <summary>
    /// Streams the installer into the launcher data folder and returns its path. A short download is an
    /// error, so msiexec is never handed a half-written package.
    /// </summary>
    public async Task<string> DownloadAsync(
        LauncherRelease release, IProgress<double>? progress, CancellationToken ct)
    {
        var folder = Path.Combine(Paths.Root, "updates");
        Directory.CreateDirectory(folder);
        var path = Path.Combine(folder, SafeFileName(release.AssetName));

        try { if (File.Exists(path)) File.Delete(path); }
        catch { /* a leftover installer; the new download overwrites it anyway */ }

        using var response = await Http.GetAsync(release.AssetUrl, HttpCompletionOption.ResponseHeadersRead, ct);
        response.EnsureSuccessStatusCode();

        var total = release.Size > 0 ? release.Size : response.Content.Headers.ContentLength ?? 0;

        await using var source = await response.Content.ReadAsStreamAsync(ct);
        await using var target = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None);

        var buffer = new byte[81920];
        long read = 0;
        var lastPercent = -1;
        int count;

        while ((count = await source.ReadAsync(buffer, ct)) > 0)
        {
            await target.WriteAsync(buffer.AsMemory(0, count), ct);
            read += count;

            if (total <= 0) continue;
            var percent = (int)(read * 100 / total);
            if (percent == lastPercent) continue;
            lastPercent = percent;
            progress?.Report(percent);
        }

        if (total > 0 && read < total)
            throw new IOException($"The download stopped early ({read * 100 / total}%).");

        return path;
    }

    /// <summary>
    /// Starts the installer for the downloaded MSI once this process has exited. msiexec cannot replace a
    /// running exe (Windows would defer the swap to the next reboot), so a small elevated script waits for
    /// the launcher to close first. Windows prompts for elevation because the app is installed for all users.
    /// </summary>
    public void Install(string msiPath)
    {
        var folder = Path.GetDirectoryName(msiPath) ?? Paths.Root;
        var script = Path.Combine(folder, "apply-update.cmd");
        var pid = Environment.ProcessId;

        var text = new StringBuilder()
            .AppendLine("@echo off")
            .AppendLine(":wait")
            .AppendLine($"tasklist /fi \"PID eq {pid}\" | find \"{pid}\" >nul")
            .AppendLine("if not errorlevel 1 (")
            .AppendLine("  ping -n 2 127.0.0.1 >nul")
            .AppendLine("  goto wait")
            .AppendLine(")")
            .AppendLine($"start \"\" msiexec.exe /i \"{msiPath}\" /passive /norestart")
            .AppendLine("del \"%~f0\" >nul 2>&1")
            .ToString();

        File.WriteAllText(script, text);

        Process.Start(new ProcessStartInfo(script)
        {
            UseShellExecute = true,
            Verb = "runas",
            WindowStyle = ProcessWindowStyle.Hidden,
            WorkingDirectory = folder,
        });
    }

    /// <summary>"v1.3.0" or "1.3.0-beta" as a comparable version, or null when it cannot be read.</summary>
    private static Version? ParseVersion(string tag)
    {
        var text = tag.Trim().TrimStart('v', 'V');
        var cut = text.IndexOfAny(new[] { '-', '+' });
        if (cut >= 0) text = text[..cut];
        if (!Version.TryParse(text, out var version)) return null;
        return new Version(version.Major, version.Minor, Math.Max(version.Build, 0));
    }

    private static (string Name, string Url, long Size)? FindInstaller(JsonElement release)
    {
        if (!release.TryGetProperty("assets", out var assets) || assets.ValueKind != JsonValueKind.Array)
            return null;

        foreach (var asset in assets.EnumerateArray())
        {
            var name = Str(asset, "name");
            var url = Str(asset, "browser_download_url");

            if (!name.EndsWith(".msi", StringComparison.OrdinalIgnoreCase)) continue;
            if (!name.Contains("vilauncher", StringComparison.OrdinalIgnoreCase)) continue;
            if (string.IsNullOrWhiteSpace(url)) continue;

            long size = 0;
            if (asset.TryGetProperty("size", out var sizeElement) &&
                sizeElement.ValueKind == JsonValueKind.Number)
                size = (long)sizeElement.GetDouble();

            return (name, url, size);
        }

        return null;
    }

    private static string SafeFileName(string name)
    {
        var invalid = Path.GetInvalidFileNameChars();
        var builder = new StringBuilder(name.Length);
        foreach (var c in name) builder.Append(invalid.Contains(c) ? '_' : c);
        return builder.ToString();
    }

    private static string Str(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString() ?? ""
            : "";
}
