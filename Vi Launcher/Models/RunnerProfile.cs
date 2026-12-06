namespace ViLauncher.Models;

public sealed class RunnerDependency
{
    public string Name { get; set; } = "";
    public string WingetId { get; set; } = "";
    /// <summary>"command:git" or "vsbuildtools".</summary>
    public string Check { get; set; } = "";
    public string? WingetOverride { get; set; }
}

public sealed class EnvSetting
{
    public string Name { get; set; } = "";
    public string Value { get; set; } = "";
    public string? Desc { get; set; }
}

public sealed class RecommendedSet
{
    public string? Summary { get; set; }
    public List<EnvSetting> Env { get; set; } = new();
    public string? Args { get; set; }
}

public sealed class ConsoleArgs
{
    public string? X { get; set; }
    public string? S { get; set; }
}

public sealed class RunnerProfile
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string GitUrl { get; set; } = "";
    public List<RunnerDependency> Dependencies { get; set; } = new();
    public List<string> BuildCommands { get; set; } = new();
    public string Exe { get; set; } = "";
    public string LaunchArgs { get; set; } = "";
    public string Notes { get; set; } = "";
    public ConsoleArgs? ConsoleArgs { get; set; }
    /// <summary>Portwatch entry: no fixed build recipe, so Cargo/CMake is detected and the exe is found after building.</summary>
    public bool AutoBuild { get; set; }

    /// <summary>Keep this runner on its newest GitHub release: installed on first start, updated on every start.</summary>
    public bool AutoUpdate { get; set; }
    /// <summary>Keyed by "amd", "nvidia" or "both".</summary>
    public Dictionary<string, RecommendedSet> Recommended { get; set; } = new();
}
