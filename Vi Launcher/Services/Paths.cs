using System.IO;

namespace ViLauncher.Services;

public static class Paths
{
    public static string Root =>
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "ViLauncher");

    public static string ConfigFile => Path.Combine(Root, "config.json");
    public static string LogFile => Path.Combine(Root, "logs", "app.log");

    /// <summary>Downloaded launcher installers and the update helper's logs.</summary>
    public static string Updates => Path.Combine(Root, "updates");

    /// <summary>Project tiles: GitHub owner avatars, cached so they appear instantly next time.</summary>
    public static string Avatars => Path.Combine(Root, "cache", "avatars");

    /// <summary>runners.json shipped next to the executable.</summary>
    public static string DataFile => Path.Combine(AppContext.BaseDirectory, "Data", "runners.json");

    public static void EnsureRoot()
    {
        Directory.CreateDirectory(Root);
        Directory.CreateDirectory(Path.Combine(Root, "logs"));
        Directory.CreateDirectory(Path.Combine(Root, "sources"));
        Directory.CreateDirectory(Updates);
        Directory.CreateDirectory(Avatars);
    }
}
