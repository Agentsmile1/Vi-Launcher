using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace ViLauncher.Services;

/// <summary>A downloadable installer attached to a GitHub release.</summary>
public sealed record LauncherAsset(string Name, string Url, long Size, string? Digest);

/// <summary>The newest stable Vi Launcher release that ships a Windows x64 MSI.</summary>
public sealed record LauncherRelease(
    Version Version,
    string Tag,
    string AssetName,
    string AssetUrl,
    long Size,
    string? Digest,
    string? ChecksumsUrl);

/// <summary>Download progress in bytes, with the speed over the last reporting window.</summary>
public sealed record UpdateProgress(long Received, long Total, int Percent, double BytesPerSecond);

/// <summary>A downloaded installer whose checksum and MSI identity have been checked.</summary>
public sealed record VerifiedInstaller(
    string Path, string Sha256, string? ExpectedSha256, string ExpectedFrom, MsiPackageInfo Package);

/// <summary>An update problem with a message that can be shown to the user as it is.</summary>
public sealed class UpdateException : Exception
{
    public UpdateException(string message) : base(message) { }
    public UpdateException(string message, Exception inner) : base(message, inner) { }
}

/// <summary>The status lines the update UI shows, in the order an update goes through them.</summary>
public static class UpdateStatus
{
    public const string Checking = "Checking for updates...";
    public const string Available = "A new update is available!";
    public const string Downloading = "Downloading update...";
    public const string Verifying = "Verifying installer...";
    public const string Preparing = "Preparing installation...";
    public const string Closing = "Closing launcher...";
    public const string Installing = "Installing update...";
    public const string Finalizing = "Finalizing installation...";
    public const string Restarting = "Restarting launcher...";
    public const string Succeeded = "Successfully updated!";
}

/// <summary>
/// Updates the launcher itself from the official GitHub releases. A newer release is downloaded into
/// %LOCALAPPDATA%\ViLauncher\updates, checked against the SHA-256 digest GitHub publishes for the asset,
/// opened as an MSI to confirm it is Vi Launcher's own package, and then handed to Windows Installer by
/// an elevated helper that waits for this process to close. The MSI's Major Upgrade replaces the old
/// install in place, so settings and runner builds under %LOCALAPPDATA% are never touched.
/// </summary>
public sealed class LauncherUpdateService
{
    public const string RepoSlug = "Agentsmile1/Vi-Launcher";
    public const string RepositoryUrl = "https://github.com/" + RepoSlug;

    /// <summary>
    /// The installer identity. It must never change: every release is a Major Upgrade of this product.
    /// The ProductCode differs in every build (WiX generates it), which is what lets MSI replace the
    /// previous installation while keeping this UpgradeCode.
    /// </summary>
    public static readonly Guid UpgradeCode = Guid.Parse("8F3C2B71-5D64-4A9E-9C1B-2E7A4D6F8B03");
    public const string UpgradeCodeText = "8F3C2B71-5D64-4A9E-9C1B-2E7A4D6F8B03";

    /// <summary>The version this executable was built as, from the project file.</summary>
    public static Version CurrentVersion { get; } = Normalize(
        Assembly.GetExecutingAssembly().GetName().Version ?? new Version(1, 0, 0));

    public static string CurrentVersionText => CurrentVersion.ToString(3);

    // Declared after CurrentVersion: static fields initialize in order, and the user agent reads it.
    private static readonly HttpClient Http = CreateClient();

    private InstalledPackage? _installed;

    private static HttpClient CreateClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromMinutes(15) };
        client.DefaultRequestHeaders.UserAgent.ParseAdd($"ViLauncher/{CurrentVersionText} (self update)");
        client.DefaultRequestHeaders.Accept.ParseAdd("application/vnd.github+json");
        return client;
    }

    /// <summary>The MSI-installed copy, or an empty record when the app runs from a build folder.</summary>
    public InstalledPackage Installed => _installed ??= InstalledPackageInfo.Read();

    /// <summary>
    /// The version to compare releases against: what Windows Installer has installed, falling back to
    /// this executable when the app is not installed.
    /// </summary>
    public Version InstalledVersion => Installed.Version ?? CurrentVersion;

    public string InstalledVersionText =>
        Installed.Version != null ? Installed.Version.ToString(3) : CurrentVersionText + " (not installed)";

    /// <summary>Where the upgraded launcher will live, so the helper can restart the new build.</summary>
    public string LauncherExe
    {
        get
        {
            var installed = Installed.InstallFolder;
            if (!string.IsNullOrWhiteSpace(installed))
            {
                var candidate = Path.Combine(installed, "ViLauncher.exe");
                if (File.Exists(candidate)) return candidate;
            }

            return Environment.ProcessPath ?? Path.Combine(AppContext.BaseDirectory, "ViLauncher.exe");
        }
    }

    /// <summary>The newest published release with an installer, or null when there is none.</summary>
    public async Task<LauncherRelease?> GetLatestAsync(CancellationToken ct)
    {
        var url = $"https://api.github.com/repos/{RepoSlug}/releases?per_page=20";

        HttpResponseMessage response;
        try
        {
            response = await Http.GetAsync(url, ct);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (HttpRequestException ex)
        {
            throw new UpdateException("Could not reach GitHub. Check your internet connection and try again.", ex);
        }

        using (response)
        {
            if (response.StatusCode is HttpStatusCode.Forbidden or (HttpStatusCode)429)
            {
                var remaining = response.Headers.TryGetValues("X-RateLimit-Remaining", out var values)
                    ? values.FirstOrDefault()
                    : null;

                if (remaining == "0" || response.StatusCode == (HttpStatusCode)429)
                    throw new UpdateException(
                        "GitHub's rate limit was reached, so the update check was skipped. Try again in a few minutes.");
            }

            if (!response.IsSuccessStatusCode)
                throw new UpdateException($"GitHub returned HTTP {(int)response.StatusCode} for the release list.");

            JsonDocument document;
            try
            {
                document = JsonDocument.Parse(await response.Content.ReadAsStringAsync(ct));
            }
            catch (JsonException ex)
            {
                throw new UpdateException("GitHub's answer could not be read.", ex);
            }

            using (document)
            {
                if (document.RootElement.ValueKind != JsonValueKind.Array) return null;

                foreach (var release in document.RootElement.EnumerateArray())
                {
                    // Stable releases only: a draft or prerelease is never offered as an update.
                    if (release.TryGetProperty("draft", out var draft) && draft.ValueKind == JsonValueKind.True)
                        continue;
                    if (release.TryGetProperty("prerelease", out var prerelease) &&
                        prerelease.ValueKind == JsonValueKind.True)
                        continue;

                    var parsed = ParseRelease(release);
                    if (parsed != null) return parsed;
                }
            }
        }

        return null;
    }

    /// <summary>
    /// Downloads the installer into the launcher data folder. A partial download is kept as .part and
    /// resumed on the next attempt, so an interrupted download is not a dead end.
    /// </summary>
    public async Task<string> DownloadAsync(
        LauncherRelease release, IProgress<UpdateProgress>? progress, CancellationToken ct)
    {
        var folder = UpdateInstaller.Folder;
        Directory.CreateDirectory(folder);

        var target = EnsureInside(folder, Path.Combine(folder, SafeFileName(release.AssetName)));
        var part = target + ".part";
        var total = release.Size;

        var existing = 0L;
        try
        {
            if (File.Exists(part)) existing = new FileInfo(part).Length;
        }
        catch
        {
            existing = 0;
        }

        // A leftover that is already complete cannot be trusted (it may be a different build).
        if (total > 0 && existing >= total) existing = 0;

        EnsureSpace(folder, Math.Max(total - existing, 0) + 200L * 1024 * 1024, "the update download");

        var request = new HttpRequestMessage(HttpMethod.Get, release.AssetUrl);
        if (existing > 0) request.Headers.Range = new System.Net.Http.Headers.RangeHeaderValue(existing, null);

        HttpResponseMessage response;
        try
        {
            response = await Http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, ct);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (HttpRequestException ex)
        {
            throw new UpdateException("The installer download failed. Check your connection and try again.", ex);
        }

        using (response)
        {
            if (!response.IsSuccessStatusCode)
                throw new UpdateException($"GitHub returned HTTP {(int)response.StatusCode} for the installer.");

            // The server may ignore the range and send the whole file again.
            if (existing > 0 && response.StatusCode != HttpStatusCode.PartialContent) existing = 0;

            if (total <= 0)
                total = existing + (response.Content.Headers.ContentLength ?? 0);

            await using var source = await response.Content.ReadAsStreamAsync(ct);
            await using (var sink = new FileStream(
                             part, existing > 0 ? FileMode.Append : FileMode.Create,
                             FileAccess.Write, FileShare.None, 81920, useAsync: true))
            {
                var buffer = new byte[81920];
                var clock = Stopwatch.StartNew();
                var window = TimeSpan.Zero;
                var windowBytes = existing;
                var speed = 0d;
                long received = existing;
                int count;

                while ((count = await source.ReadAsync(buffer, ct)) > 0)
                {
                    await sink.WriteAsync(buffer.AsMemory(0, count), ct);
                    received += count;

                    var elapsed = clock.Elapsed;
                    var since = elapsed - window;
                    if (since >= TimeSpan.FromMilliseconds(200))
                    {
                        speed = (received - windowBytes) / since.TotalSeconds;
                        window = elapsed;
                        windowBytes = received;

                        var percent = total > 0 ? (int)Math.Min(100, received * 100 / total) : 0;
                        progress?.Report(new UpdateProgress(received, total, percent, speed));
                    }
                }

                progress?.Report(new UpdateProgress(
                    received, total, total > 0 ? 100 : 0, speed));

                if (total > 0 && received < total)
                {
                    // Keep the .part file: the next click resumes from here.
                    throw new UpdateException(
                        $"The download stopped early ({received * 100 / total}%). Press Update Now to resume it.");
                }

                if (received == 0) throw new UpdateException("The installer download was empty.");
                if (total <= 0) total = received;
            }
        }

        try { if (File.Exists(target)) File.Delete(target); }
        catch (Exception ex) { AppLog.Write("[..] old installer: " + ex.Message); }

        File.Move(part, target);
        return target;
    }

    /// <summary>
    /// Verifies the download: its SHA-256 checksum against the digest the release publishes, its size,
    /// and its MSI identity (a real package, for this UpgradeCode, for the version being installed).
    /// Any failure throws, so the installer is never run when verification does not pass.
    /// </summary>
    public async Task<VerifiedInstaller> VerifyAsync(
        string path, LauncherRelease release, CancellationToken ct)
    {
        var file = new FileInfo(path);
        if (!file.Exists || file.Length == 0)
            throw new UpdateException("The downloaded installer is missing.");

        if (release.Size > 0 && file.Length != release.Size)
            throw new UpdateException(
                $"The downloaded installer is {file.Length} bytes, not the {release.Size} bytes GitHub published.");

        string sha256;
        await using (var stream = File.OpenRead(path))
            sha256 = Convert.ToHexString(await SHA256.HashDataAsync(stream, ct)).ToLowerInvariant();

        var (expected, source) = await ResolveChecksumAsync(release, ct);

        if (expected == null)
            throw new UpdateException(
                "No SHA-256 checksum is published for this release, so the installer was not run. " +
                "Download it from the releases page and install it yourself.");

        if (!string.Equals(expected, sha256, StringComparison.OrdinalIgnoreCase))
            throw new UpdateException(
                "The downloaded installer does not match its published SHA-256 checksum, so it was not run.");

        var package = MsiPackage.Read(path)
                      ?? throw new UpdateException(
                          "The downloaded file is not a valid Windows Installer package, so it was not run.");

        if (!Guid.TryParse(package.UpgradeCode, out var upgradeCode) || upgradeCode != UpgradeCode)
            throw new UpdateException(
                "The downloaded installer is for a different product, so it was not run.");

        if (package.Version == null || package.Version != release.Version)
            throw new UpdateException(
                $"The installer reports version {package.ProductVersion ?? "unknown"} instead of " +
                $"{release.Version.ToString(3)}.");

        return new VerifiedInstaller(path, sha256, expected, source, package);
    }

    /// <summary>
    /// Hands the verified installer to the elevated helper and returns immediately: the helper waits for
    /// this process to exit, so the MSI can replace the exe. Throws (without installing anything) when
    /// another install is running, there is not enough space, or the elevation prompt is declined.
    /// </summary>
    public void Install(string msiPath, LauncherRelease release, VerifiedInstaller verified)
    {
        if (UpdateInstaller.IsWindowsInstallerBusy())
            throw new UpdateException(
                "Another Windows Installer operation is running. Let it finish, then try again.");

        var full = EnsureInside(UpdateInstaller.Folder, msiPath);
        if (!File.Exists(full)) throw new UpdateException("The downloaded installer disappeared. Download it again.");

        if (!string.Equals(ComputeSha256(full), verified.Sha256, StringComparison.OrdinalIgnoreCase))
            throw new UpdateException("The downloaded installer changed on disk, so it was not run.");

        var targetFolder = Installed.InstallFolder
                           ?? Path.GetDirectoryName(LauncherExe)
                           ?? AppContext.BaseDirectory;

        EnsureSpace(UpdateInstaller.Folder, 200L * 1024 * 1024, "the installer log");
        EnsureSpace(targetFolder, 700L * 1024 * 1024, "the new installation");

        UpdateInstaller.Start(full, release.Version, LauncherExe, Installed.Version);
    }

    /// <summary>The result of the last elevated attempt, reported once on the next start.</summary>
    public UpdateResult? TakeLastResult() => UpdateInstaller.TakeResult();

    // ---------------------------------------------------------------- helpers

    private static LauncherRelease? ParseRelease(JsonElement release)
    {
        var tag = Str(release, "tag_name");
        var version = ParseVersion(tag);
        if (version == null) return null;

        var installers = new List<LauncherAsset>();
        var checksums = new List<LauncherAsset>();

        if (release.TryGetProperty("assets", out var assets) && assets.ValueKind == JsonValueKind.Array)
        {
            foreach (var asset in assets.EnumerateArray())
            {
                var name = Str(asset, "name");
                var url = Str(asset, "browser_download_url");
                if (name.Length == 0 || !IsTrustedUrl(url)) continue;

                var size = 0L;
                if (asset.TryGetProperty("size", out var sizeElement) &&
                    sizeElement.ValueKind == JsonValueKind.Number)
                    size = (long)sizeElement.GetDouble();

                if (IsInstaller(name))
                {
                    var digest = Str(asset, "digest");
                    installers.Add(new LauncherAsset(name, url, size, digest.Length > 0 ? digest : null));
                }
                else if (IsChecksumFile(name))
                {
                    checksums.Add(new LauncherAsset(name, url, size, null));
                }
            }
        }

        var installer = PickInstaller(installers);
        if (installer == null) return null;

        return new LauncherRelease(
            version, tag, installer.Name, installer.Url, installer.Size, installer.Digest,
            PickChecksum(checksums, installer.Name)?.Url);
    }

    /// <summary>Only the official repository's own HTTPS download URLs are accepted.</summary>
    private static bool IsTrustedUrl(string url) =>
        Uri.TryCreate(url, UriKind.Absolute, out var uri) &&
        uri.Scheme == Uri.UriSchemeHttps &&
        (uri.Host.Equals("github.com", StringComparison.OrdinalIgnoreCase) ||
         uri.Host.EndsWith(".github.com", StringComparison.OrdinalIgnoreCase) ||
         uri.Host.EndsWith(".githubusercontent.com", StringComparison.OrdinalIgnoreCase));

    private static bool IsInstaller(string name)
    {
        var lower = name.ToLowerInvariant();
        return lower.EndsWith(".msi", StringComparison.Ordinal) &&
               lower.Contains("vilauncher", StringComparison.Ordinal);
    }

    private static bool IsChecksumFile(string name)
    {
        var lower = name.ToLowerInvariant();
        return lower.EndsWith(".sha256", StringComparison.Ordinal) ||
               lower.EndsWith(".sha256.txt", StringComparison.Ordinal) ||
               lower.EndsWith("sha256sums", StringComparison.Ordinal) ||
               lower.EndsWith("sha256sums.txt", StringComparison.Ordinal) ||
               (lower.Contains("checksum", StringComparison.Ordinal) && lower.EndsWith(".txt", StringComparison.Ordinal));
    }

    /// <summary>The Windows x64 installer: named builds win, 32-bit and ARM assets are skipped.</summary>
    private static LauncherAsset? PickInstaller(IReadOnlyList<LauncherAsset> installers)
    {
        LauncherAsset? best = null;
        var bestScore = int.MinValue;

        foreach (var installer in installers)
        {
            var lower = installer.Name.ToLowerInvariant();
            if (lower.Contains("arm64", StringComparison.Ordinal) ||
                lower.Contains("aarch64", StringComparison.Ordinal) ||
                lower.Contains("ia64", StringComparison.Ordinal))
                continue;

            var score = 0;
            if (lower.Contains("x64", StringComparison.Ordinal) ||
                lower.Contains("amd64", StringComparison.Ordinal) ||
                lower.Contains("win64", StringComparison.Ordinal) ||
                lower.Contains("x86_64", StringComparison.Ordinal))
                score += 50;
            else if (lower.Contains("x86", StringComparison.Ordinal) ||
                     lower.Contains("win32", StringComparison.Ordinal) ||
                     lower.Contains("32-bit", StringComparison.Ordinal))
                score -= 50;

            if (lower.Contains("setup", StringComparison.Ordinal) ||
                lower.Contains("installer", StringComparison.Ordinal))
                score += 10;

            if (score > bestScore)
            {
                bestScore = score;
                best = installer;
            }
        }

        return best;
    }

    private static LauncherAsset? PickChecksum(IReadOnlyList<LauncherAsset> checksums, string installerName)
    {
        foreach (var checksum in checksums)
        {
            if (checksum.Name.StartsWith(installerName, StringComparison.OrdinalIgnoreCase)) return checksum;
        }

        foreach (var checksum in checksums)
        {
            if (checksum.Name.EndsWith(".sha256", StringComparison.OrdinalIgnoreCase)) return checksum;
        }

        return checksums.FirstOrDefault();
    }

    /// <summary>
    /// The trusted checksum: GitHub's own digest for the uploaded asset when present, otherwise a
    /// checksum file published in the same release.
    /// </summary>
    private async Task<(string? Hash, string Source)> ResolveChecksumAsync(
        LauncherRelease release, CancellationToken ct)
    {
        if (NormalizeSha256(release.Digest) is { } digest)
            return (digest, "the digest GitHub publishes for the release asset");

        if (string.IsNullOrWhiteSpace(release.ChecksumsUrl)) return (null, "");

        string text;
        try
        {
            using var response = await Http.GetAsync(release.ChecksumsUrl, ct);
            if (!response.IsSuccessStatusCode) return (null, "");
            text = await response.Content.ReadAsStringAsync(ct);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Write("[..] checksum file: " + ex.Message);
            return (null, "");
        }

        string? only = null;
        var several = false;

        foreach (var line in text.Split('\n'))
        {
            var trimmed = line.Trim();
            var hash = FirstSha256(trimmed);
            if (hash == null) continue;

            if (trimmed.Contains(release.AssetName, StringComparison.OrdinalIgnoreCase))
                return (hash, "the checksum file published with the release");

            if (only == null) only = hash;
            else several = true;
        }

        return several || only == null
            ? (null, "")
            : (only, "the checksum file published with the release");
    }

    private static string? NormalizeSha256(string? digest)
    {
        if (string.IsNullOrWhiteSpace(digest)) return null;

        var text = digest.Trim();
        if (text.StartsWith("sha256:", StringComparison.OrdinalIgnoreCase)) text = text[7..];
        text = text.Trim().ToLowerInvariant();

        return text.Length == 64 && text.All(char.IsAsciiHexDigit) ? text : null;
    }

    private static string? FirstSha256(string text)
    {
        for (var i = 0; i + 64 <= text.Length; i++)
        {
            var candidate = text.AsSpan(i, 64);
            if (!IsHex(candidate)) continue;

            if (i > 0 && char.IsAsciiHexDigit(text[i - 1])) continue;
            if (i + 64 < text.Length && char.IsAsciiHexDigit(text[i + 64])) continue;

            return candidate.ToString().ToLowerInvariant();
        }

        return null;
    }

    private static bool IsHex(ReadOnlySpan<char> text)
    {
        foreach (var c in text)
        {
            if (!char.IsAsciiHexDigit(c)) return false;
        }

        return true;
    }

    private static string ComputeSha256(string path)
    {
        using var stream = File.OpenRead(path);
        return Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
    }

    /// <summary>"v1.5.0" or "1.5.0-beta" as a comparable three-part version, or null.</summary>
    private static Version? ParseVersion(string tag)
    {
        var text = tag.Trim().TrimStart('v', 'V');
        var cut = text.IndexOfAny(new[] { '-', '+' });
        if (cut >= 0) text = text[..cut];
        return Version.TryParse(text, out var version) ? Normalize(version) : null;
    }

    private static Version Normalize(Version version) =>
        new(version.Major, version.Minor, Math.Max(version.Build, 0));

    private static string SafeFileName(string name)
    {
        var invalid = Path.GetInvalidFileNameChars();
        var builder = new StringBuilder(name.Length);
        foreach (var c in name) builder.Append(invalid.Contains(c) ? '_' : c);
        return builder.ToString();
    }

    /// <summary>Rejects any path that would resolve outside the update folder.</summary>
    private static string EnsureInside(string folder, string path)
    {
        var root = Path.GetFullPath(folder).TrimEnd(Path.DirectorySeparatorChar) +
                   Path.DirectorySeparatorChar;
        var full = Path.GetFullPath(path);

        if (!full.StartsWith(root, StringComparison.OrdinalIgnoreCase) &&
            !string.Equals(full, root.TrimEnd(Path.DirectorySeparatorChar), StringComparison.OrdinalIgnoreCase))
            throw new UpdateException("The update path was rejected for safety.");

        return full;
    }

    private static void EnsureSpace(string folder, long needed, string what)
    {
        try
        {
            var root = Path.GetPathRoot(Path.GetFullPath(folder));
            if (string.IsNullOrWhiteSpace(root)) return;

            var drive = new DriveInfo(root);
            if (drive.AvailableFreeSpace < needed)
                throw new UpdateException(
                    $"Not enough free disk space for {what}: {needed / 1024d / 1024d:0} MB needed, " +
                    $"{drive.AvailableFreeSpace / 1024d / 1024d:0} MB free on {drive.Name}.");
        }
        catch (UpdateException)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Write("[..] disk space check: " + ex.Message);
        }
    }

    private static string Str(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString() ?? ""
            : "";
}
