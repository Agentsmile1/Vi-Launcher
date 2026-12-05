using System.IO;
using System.IO.Compression;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using ViWallncher.Models;

namespace ViWallncher.Services;

public sealed record ReleaseAsset(string Name, string Url, long Size);

public sealed record ReleaseInfo(string Tag, IReadOnlyList<ReleaseAsset> Assets);

/// <summary>
/// Finds the newest GitHub release for a runner and unpacks its Windows build, so a repository
/// that publishes binaries can be installed without cloning or a toolchain. When there is no
/// usable release the caller falls back to the source tree.
/// </summary>
public sealed class ReleaseService
{
    private static readonly object CacheGate = new();
    private static readonly Dictionary<string, (ReleaseInfo? Release, DateTime CheckedUtc)> Cache =
        new(StringComparer.OrdinalIgnoreCase);
    private static readonly TimeSpan CacheLifetime = TimeSpan.FromMinutes(5);

    private static readonly string[] NoiseWords =
    {
        "sha", "checksum", "source", "src", "symbol", "pdb", "setup", "install", "debug",
    };

    private static readonly HttpClient Http = CreateClient();

    private static HttpClient CreateClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromMinutes(10) };
        client.DefaultRequestHeaders.UserAgent.ParseAdd("ViWallncher/1.1.1 (release installer)");
        client.DefaultRequestHeaders.Accept.ParseAdd("application/vnd.github+json");
        return client;
    }

    /// <summary>Downloads and unpacks the newest usable release. Returns its tag, or null to build from source.</summary>
    public async Task<string?> InstallAsync(
        RunnerProfile p, string targetDir, Action<string> log, CancellationToken ct)
    {
        log("=== Source: GitHub releases ===");

        var release = await GetLatestAsync(p, ct);
        var installedTag = RunnerService.ReadReleaseTag(targetDir);
        var installedExe = RunnerService.ReadReleaseExe(targetDir);
        var installedOk = installedTag.Length > 0 && installedExe.Length > 0;

        if (release == null)
        {
            if (installedOk)
            {
                log($"[..] No GitHub release found; keeping release {installedTag}.");
                return installedTag;
            }

            log("[..] No GitHub release with a Windows download; using the repository source.");
            return null;
        }

        if (installedOk && string.Equals(installedTag, release.Tag, StringComparison.OrdinalIgnoreCase))
        {
            log($"[ok] Already on GitHub release {release.Tag}.");
            return release.Tag;
        }

        var asset = PickAsset(release.Assets);
        if (asset == null)
        {
            if (installedOk)
            {
                log($"[..] Release {release.Tag} has no Windows .zip or .exe; keeping release {installedTag}.");
                return installedTag;
            }

            log($"[..] Release {release.Tag} has no Windows .zip or .exe; using the repository source.");
            return null;
        }

        var size = asset.Size > 0 ? $" ({asset.Size / 1024d / 1024d:0.0} MB)" : "";
        log($"[..] Release {release.Tag}: downloading {asset.Name}{size}\u2026");

        var workDir = Path.Combine(Path.GetTempPath(), "ViWallncher", "downloads");
        Directory.CreateDirectory(workDir);
        var downloadPath = Path.Combine(workDir, SafeFileName(asset.Name));
        var stagingDir = Path.Combine(workDir, "staging-" + Guid.NewGuid().ToString("N"));

        try
        {
            await DownloadAsync(asset, downloadPath, log, ct);
            await Task.Run(() => Unpack(downloadPath, stagingDir), ct);

            var stagedExe = RunnerService.FindExeIn(stagingDir);
            if (string.IsNullOrWhiteSpace(stagedExe) || !File.Exists(stagedExe))
            {
                log("[..] The release has no runnable executable; using the repository source.");
                return null;
            }

            var relativeExe = Path.GetRelativePath(stagingDir, stagedExe);

            await Task.Run(() =>
            {
                // A checkout that never built is replaced: a release is a complete, prebuilt folder.
                if (Directory.Exists(targetDir) &&
                    !File.Exists(Path.Combine(targetDir, RunnerService.ReleaseMarkerName)))
                    Directory.Delete(targetDir, recursive: true);

                CopyDirectory(stagingDir, targetDir);

                // Tag on the first line, executable (relative) on the second.
                File.WriteAllText(
                    Path.Combine(targetDir, RunnerService.ReleaseMarkerName),
                    release.Tag + Environment.NewLine + relativeExe + Environment.NewLine);
            }, ct);

            RunnerService.InvalidateExeCache();

            var installedPath = Path.Combine(targetDir, relativeExe);
            if (!File.Exists(installedPath))
            {
                log("[..] The release could not be unpacked into the runner folder.");
                return null;
            }

            log($"[ok] Release {release.Tag} installed: {Path.GetFileName(installedPath)}.");
            return release.Tag;
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (Exception ex)
        {
            log("[..] Release install failed: " + ex.Message);
            return null;
        }
        finally
        {
            try { if (File.Exists(downloadPath)) File.Delete(downloadPath); }
            catch { /* a temp file; safe to leave behind */ }

            try { if (Directory.Exists(stagingDir)) Directory.Delete(stagingDir, recursive: true); }
            catch { /* a temp folder; safe to leave behind */ }
        }
    }

    /// <summary>The newest published release with at least one downloadable file, or null.</summary>
    public async Task<ReleaseInfo?> GetLatestAsync(RunnerProfile p, CancellationToken ct)
    {
        var slug = RepoSlug(p);
        if (slug.Length == 0) return null;

        lock (CacheGate)
        {
            if (Cache.TryGetValue(slug, out var cached) &&
                DateTime.UtcNow - cached.CheckedUtc < CacheLifetime)
                return cached.Release;
        }

        ReleaseInfo? release = null;
        try
        {
            var url = $"https://api.github.com/repos/{slug}/releases?per_page=10";
            using var response = await Http.GetAsync(url, ct);
            if (response.IsSuccessStatusCode)
            {
                using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync(ct));
                if (doc.RootElement.ValueKind == JsonValueKind.Array)
                    release = ParseRelease(doc.RootElement);
            }
            else
            {
                AppLog.Write($"[..] GitHub releases ({slug}): HTTP {(int)response.StatusCode}.");
            }
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Write($"[..] GitHub releases ({slug}): {ex.Message}");
        }

        lock (CacheGate) Cache[slug] = (release, DateTime.UtcNow);
        return release;
    }

    /// <summary>"owner/repo" from an HTTPS or SSH GitHub URL, or an empty string.</summary>
    public static string RepoSlug(RunnerProfile p)
    {
        var url = (p.GitUrl ?? "").Trim();
        var index = url.IndexOf("github.com", StringComparison.OrdinalIgnoreCase);
        if (index < 0) return "";

        var rest = url[(index + "github.com".Length)..].TrimStart(':', '/');
        var parts = rest.Split('/', StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length < 2) return "";

        var repo = parts[1];
        if (repo.EndsWith(".git", StringComparison.OrdinalIgnoreCase)) repo = repo[..^4];
        return parts[0] + "/" + repo;
    }

    private static ReleaseInfo? ParseRelease(JsonElement releases)
    {
        foreach (var element in releases.EnumerateArray())
        {
            if (element.TryGetProperty("draft", out var draft) && draft.ValueKind == JsonValueKind.True)
                continue;

            var assets = ReadAssets(element);
            if (assets.Count == 0) continue;

            var tag = Str(element, "tag_name");
            if (string.IsNullOrWhiteSpace(tag)) tag = Str(element, "name");
            if (string.IsNullOrWhiteSpace(tag)) tag = "latest";
            return new ReleaseInfo(tag, assets);
        }

        return null;
    }

    private static List<ReleaseAsset> ReadAssets(JsonElement release)
    {
        var assets = new List<ReleaseAsset>();
        if (!release.TryGetProperty("assets", out var array) || array.ValueKind != JsonValueKind.Array)
            return assets;

        foreach (var asset in array.EnumerateArray())
        {
            var name = Str(asset, "name");
            var url = Str(asset, "browser_download_url");
            if (string.IsNullOrWhiteSpace(name) || string.IsNullOrWhiteSpace(url)) continue;
            if (!IsUsableAsset(name)) continue;

            long size = 0;
            if (asset.TryGetProperty("size", out var sizeElement) && sizeElement.ValueKind == JsonValueKind.Number)
                size = (long)sizeElement.GetDouble();

            assets.Add(new ReleaseAsset(name, url, size));
        }

        return assets;
    }

    private static bool IsUsableAsset(string name)
    {
        var lower = name.ToLowerInvariant();
        if (!lower.EndsWith(".zip", StringComparison.Ordinal) &&
            !lower.EndsWith(".exe", StringComparison.Ordinal))
            return false;

        return !NoiseWords.Any(word => lower.Contains(word, StringComparison.Ordinal));
    }

    /// <summary>Best Windows download: prefers a named Windows build, ignores Linux/macOS assets.</summary>
    private static ReleaseAsset? PickAsset(IReadOnlyList<ReleaseAsset> assets)
    {
        ReleaseAsset? best = null;
        var bestScore = int.MinValue;

        foreach (var asset in assets)
        {
            var lower = asset.Name.ToLowerInvariant();
            if (lower.Contains("linux", StringComparison.Ordinal) ||
                lower.Contains("darwin", StringComparison.Ordinal) ||
                lower.Contains("macos", StringComparison.Ordinal) ||
                lower.Contains("osx", StringComparison.Ordinal) ||
                lower.Contains("android", StringComparison.Ordinal))
                continue;

            var score = 0;
            if (lower.Contains("win", StringComparison.Ordinal)) score += 100;
            if (lower.Contains("x64", StringComparison.Ordinal) ||
                lower.Contains("x86_64", StringComparison.Ordinal) ||
                lower.Contains("amd64", StringComparison.Ordinal)) score += 50;
            if (lower.EndsWith(".zip", StringComparison.Ordinal)) score += 20;

            if (score > bestScore)
            {
                bestScore = score;
                best = asset;
            }
        }

        return best;
    }

    private static async Task DownloadAsync(
        ReleaseAsset asset, string path, Action<string> log, CancellationToken ct)
    {
        using var response = await Http.GetAsync(asset.Url, HttpCompletionOption.ResponseHeadersRead, ct);
        response.EnsureSuccessStatusCode();

        await using var source = await response.Content.ReadAsStreamAsync(ct);
        await using var target = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None);

        var buffer = new byte[81920];
        long total = 0;
        var nextReport = 50L * 1024 * 1024;
        int read;

        while ((read = await source.ReadAsync(buffer, ct)) > 0)
        {
            await target.WriteAsync(buffer.AsMemory(0, read), ct);
            total += read;

            if (total >= nextReport)
            {
                log($"[..] Downloaded {total / 1024d / 1024d:0} MB…");
                nextReport += 50L * 1024 * 1024;
            }
        }
    }

    private static void Unpack(string archivePath, string targetDir)
    {
        Directory.CreateDirectory(targetDir);

        if (archivePath.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
        {
            // ZipFile rejects entries that would land outside the target folder.
            ZipFile.ExtractToDirectory(archivePath, targetDir, overwriteFiles: true);
            return;
        }

        File.Copy(archivePath, Path.Combine(targetDir, Path.GetFileName(archivePath)), overwrite: true);
    }

    private static void CopyDirectory(string sourceDir, string targetDir)
    {
        Directory.CreateDirectory(targetDir);

        foreach (var file in Directory.EnumerateFiles(sourceDir))
            File.Copy(file, Path.Combine(targetDir, Path.GetFileName(file)), overwrite: true);

        foreach (var dir in Directory.EnumerateDirectories(sourceDir))
            CopyDirectory(dir, Path.Combine(targetDir, Path.GetFileName(dir)));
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
