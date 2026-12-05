using System.Net.Http;
using System.Text.Json;

namespace ViWallncher.Services;

public sealed record PortBuild(
    int Rank,
    string Name,
    string Repo,
    double Score,
    bool Scored,
    string Reached,
    int Testers,
    int Reports,
    double Fps,
    string Status);

public sealed record PortsSnapshot(
    string Updated,
    int Testers,
    int Reports,
    int Ranked,
    List<PortBuild> Builds);

/// <summary>
/// Fetches the public community score feed from portwatch-vi.xyz.
/// Read-only: nothing here downloads or launches a build.
/// </summary>
public sealed class PortsService
{
    private const string TrackerUrl = "https://portwatch-vi.xyz/data/community.json";

    private static readonly HttpClient Http = CreateClient();

    private static HttpClient CreateClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromSeconds(20) };
        client.DefaultRequestHeaders.UserAgent.ParseAdd("ViWallncher/1.1.1 (tracker board)");
        return client;
    }

    public async Task<PortsSnapshot> FetchAsync(CancellationToken ct = default)
    {
        using var response = await Http.GetAsync(TrackerUrl, ct);
        response.EnsureSuccessStatusCode();

        using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync(ct));
        var root = doc.RootElement;

        var updatedRaw = Str(root, "updated");
        var updated = DateTimeOffset.TryParse(updatedRaw, out var when)
            ? when.ToLocalTime().ToString("yyyy-MM-dd HH:mm")
            : updatedRaw;

        int testers = 0, reports = 0;
        if (root.TryGetProperty("totals", out var totals) && totals.ValueKind == JsonValueKind.Object)
        {
            testers = Int(totals, "testers");
            reports = Int(totals, "reports");
        }

        var builds = new List<PortBuild>();
        if (root.TryGetProperty("builds", out var buildsElement) && buildsElement.ValueKind == JsonValueKind.Object)
        {
            foreach (var entry in buildsElement.EnumerateObject())
            {
                var element = entry.Value;
                if (element.ValueKind != JsonValueKind.Object) continue;

                var name = Str(element, "name");
                if (string.IsNullOrWhiteSpace(name)) name = entry.Name;
                if (string.IsNullOrWhiteSpace(name)) continue;

                double score = 0;
                var reached = "";
                if (element.TryGetProperty("lab", out var lab) && lab.ValueKind == JsonValueKind.Object)
                {
                    if (lab.TryGetProperty("score", out var scoreElement) && scoreElement.ValueKind == JsonValueKind.Number)
                        score = scoreElement.GetDouble();
                    reached = Str(lab, "reached");
                }

                var fps = 0.0;
                if (element.TryGetProperty("gta", out var gta) && gta.ValueKind == JsonValueKind.Object)
                    fps = Num(gta, "fps");

                // Every build is listed; only the ones on the ranked bar carry a score.
                builds.Add(new PortBuild(
                    Rank: 0,
                    Name: name,
                    Repo: Str(element, "repo"),
                    Score: score,
                    Scored: score > 0,
                    Reached: reached,
                    Testers: Int(element, "testers"),
                    Reports: Int(element, "reports"),
                    Fps: fps,
                    Status: Str(element, "status")));
            }
        }

        // Ranked builds first (best score on top), then everything still under test.
        builds = builds
            .OrderByDescending(b => b.Scored)
            .ThenByDescending(b => b.Score)
            .ThenBy(b => b.Name, StringComparer.OrdinalIgnoreCase)
            .ToList();

        var rank = 0;
        builds = builds.Select(b => b.Scored ? b with { Rank = ++rank } : b with { Rank = 0 }).ToList();
        var ranked = builds.Count(b => b.Scored);

        return new PortsSnapshot(updated, testers, reports, ranked, builds);
    }

    private static string Str(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString() ?? ""
            : "";

    private static int Int(JsonElement element, string name)
    {
        if (!element.TryGetProperty(name, out var value) || value.ValueKind != JsonValueKind.Number)
            return 0;

        // One fractional or oversized number in the feed must not throw and blank the whole board.
        if (value.TryGetInt32(out var exact)) return exact;
        return value.TryGetDouble(out var approximate) ? (int)Math.Round(approximate) : 0;
    }

    private static double Num(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.Number
            ? value.GetDouble()
            : 0;
}
