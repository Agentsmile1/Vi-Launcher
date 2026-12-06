namespace ViLauncher.Models;

public sealed class AppConfig
{
    public string GameFolder { get; set; } = "";
    public string GameExe { get; set; } = "";
    public string SelectedRunnerId { get; set; } = "";

    /// <summary>Portwatch build the user chose to follow on the PortsWatching board.</summary>
    public string PickedPort { get; set; } = "";

    /// <summary>Check the Portwatch feed in the background while the app is open.</summary>
    public bool WatchPorts { get; set; } = true;

    /// <summary>Ask GitHub for a newer Vi Launcher release when the launcher starts.</summary>
    public bool AutoCheckLauncher { get; set; } = true;

    /// <summary>Minutes between automatic Portwatch checks.</summary>
    public int WatchMinutes { get; set; } = 5;

    /// <summary>Build names already seen, so only genuinely new ones are flagged.</summary>
    public List<string> SeenPorts { get; set; } = new();

    /// <summary>Apply the runner's recommended environment/arguments at launch.</summary>
    public bool UseRecommended { get; set; } = true;

    /// <summary>Runner id -> "x", "s" or "off".</summary>
    public Dictionary<string, string> ConsoleMode { get; set; } = new();

    /// <summary>Runner id -> "amd", "nvidia" or "off".</summary>
    public Dictionary<string, string> RunnerGpu { get; set; } = new();

    /// <summary>Runner id -> short git revision of the installed source.</summary>
    public Dictionary<string, string> InstalledVersions { get; set; } = new();
}
