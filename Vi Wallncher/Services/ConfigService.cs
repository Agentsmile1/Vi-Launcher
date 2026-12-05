using System.IO;
using System.Reflection;
using System.Text.Json;
using ViWallncher.Models;

namespace ViWallncher.Services;

public sealed class ConfigService
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNameCaseInsensitive = true,
        ReadCommentHandling = JsonCommentHandling.Skip,
        AllowTrailingCommas = true,
        WriteIndented = true,
    };

    public AppConfig Load()
    {
        try
        {
            if (File.Exists(Paths.ConfigFile))
            {
                var cfg = JsonSerializer.Deserialize<AppConfig>(File.ReadAllText(Paths.ConfigFile), JsonOptions);
                if (cfg != null) return cfg;
            }
        }
        catch (Exception ex)
        {
            AppLog.Write("[!!] config load failed: " + ex.Message);
        }

        return new AppConfig();
    }

    public void Save(AppConfig config)
    {
        try
        {
            Paths.EnsureRoot();
            File.WriteAllText(Paths.ConfigFile, JsonSerializer.Serialize(config, JsonOptions));
        }
        catch (Exception ex)
        {
            AppLog.Write("[!!] config save failed: " + ex.Message);
        }
    }

    public List<RunnerProfile> LoadRunners()
    {
        string json;
        if (File.Exists(Paths.DataFile))
        {
            json = File.ReadAllText(Paths.DataFile);
        }
        else
        {
            // Single-file exe without a Data folder: use the built-in list and write a copy out.
            json = ReadEmbeddedRunners();
            TryWriteExternalCopy(json);
        }

        var runners = JsonSerializer.Deserialize<List<RunnerProfile>>(json, JsonOptions)
                      ?? new List<RunnerProfile>();

        foreach (var r in runners)
        {
            r.Dependencies ??= new List<RunnerDependency>();
            r.BuildCommands ??= new List<string>();
            r.Recommended ??= new Dictionary<string, RecommendedSet>();
        }

        return runners.Where(r => !string.IsNullOrWhiteSpace(r.Id)).ToList();
    }

    private static string ReadEmbeddedRunners()
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("Data.runners.json")
                           ?? throw new FileNotFoundException($"Runner list not found: {Paths.DataFile}");
        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }

    private static void TryWriteExternalCopy(string json)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(Paths.DataFile)!);
            File.WriteAllText(Paths.DataFile, json);
            AppLog.Write("[..] runners.json created next to the launcher.");
        }
        catch (Exception ex)
        {
            AppLog.Write("[..] using the built-in runner list: " + ex.Message);
        }
    }
}
