using System.IO;
using System.Net.Http;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace ViLauncher.Services;

/// <summary>
/// The project tile art. Portwatch lists each project's GitHub repository, so the repository owner's
/// avatar is the project's own icon; it is downloaded once and cached under the launcher data folder.
/// </summary>
public sealed class AvatarService
{
    private const int MaxParallel = 4;

    private static readonly HttpClient Http = CreateClient();
    private static readonly SemaphoreSlim Gate = new(MaxParallel);

    // Owner -> image, or null once a lookup failed, so an offline PC does not retry on every refresh.
    private readonly Dictionary<string, ImageSource?> _memory = new(StringComparer.OrdinalIgnoreCase);

    private static HttpClient CreateClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromSeconds(15) };
        client.DefaultRequestHeaders.UserAgent.ParseAdd("ViLauncher/1.6.2 (project tiles)");
        return client;
    }

    /// <summary>"https://github.com/owner/repo" (or any GitHub URL) -> "owner", else null.</summary>
    public static string? OwnerFromRepo(string? url)
    {
        if (string.IsNullOrWhiteSpace(url)) return null;

        var text = url.Trim();
        var index = text.IndexOf("github.com/", StringComparison.OrdinalIgnoreCase);
        if (index >= 0) text = text[(index + "github.com/".Length)..];

        var owner = text.Split('/', '\\', '?', '#')[0].Trim();
        if (owner.Length == 0) return null;

        // GitHub logins are letters, digits and single hyphens.
        return owner.All(c => char.IsLetterOrDigit(c) || c == '-' || c == '_') ? owner : null;
    }

    public bool TryGetCached(string? repoUrl, out ImageSource image)
    {
        image = null!;
        var owner = OwnerFromRepo(repoUrl);
        if (owner == null) return false;
        if (!_memory.TryGetValue(owner, out var cached) || cached == null) return false;

        image = cached;
        return true;
    }

    /// <summary>The avatar for a GitHub owner, from memory, disk or GitHub; null when unavailable.</summary>
    public async Task<ImageSource?> GetAsync(string owner, CancellationToken ct = default)
    {
        if (_memory.TryGetValue(owner, out var known)) return known;

        await Gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_memory.TryGetValue(owner, out known)) return known;

            var image = await LoadAsync(owner, ct).ConfigureAwait(false);
            _memory[owner] = image;
            return image;
        }
        finally
        {
            Gate.Release();
        }
    }

    private static async Task<ImageSource?> LoadAsync(string owner, CancellationToken ct)
    {
        try
        {
            Directory.CreateDirectory(Paths.Avatars);

            var file = Path.Combine(Paths.Avatars, SafeName(owner) + ".png");
            if (!File.Exists(file) || new FileInfo(file).Length == 0)
            {
                var url = "https://github.com/" + Uri.EscapeDataString(owner) + ".png?size=128";
                using var response = await Http.GetAsync(url, ct).ConfigureAwait(false);
                if (!response.IsSuccessStatusCode) return null;

                var bytes = await response.Content.ReadAsByteArrayAsync(ct).ConfigureAwait(false);
                if (bytes.Length == 0) return null;

                await File.WriteAllBytesAsync(file, bytes, ct).ConfigureAwait(false);
            }

            return Read(file);
        }
        catch
        {
            // No network, a rate limit or an odd image: the tile keeps its initials.
            return null;
        }
    }

    private static ImageSource? Read(string path)
    {
        try
        {
            var bitmap = new BitmapImage();
            bitmap.BeginInit();
            bitmap.CacheOption = BitmapCacheOption.OnLoad;
            bitmap.CreateOptions = BitmapCreateOptions.IgnoreImageCache;
            bitmap.UriSource = new Uri(path, UriKind.Absolute);
            bitmap.EndInit();
            bitmap.Freeze();
            return bitmap;
        }
        catch
        {
            return null;
        }
    }

    private static string SafeName(string owner) =>
        new(owner.Select(c => char.IsLetterOrDigit(c) || c == '-' || c == '_' ? c : '_').ToArray());
}
