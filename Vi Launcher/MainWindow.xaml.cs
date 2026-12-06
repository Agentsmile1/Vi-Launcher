using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Microsoft.Win32;
using ViLauncher.Models;
using ViLauncher.Services;

namespace ViLauncher;

public partial class MainWindow : Window
{
    private const string DiscordInviteCode = "Qr6UhhfJp";

    private static readonly Brush CardIdleBrush = new SolidColorBrush(Color.FromRgb(0x14, 0x14, 0x14));
    private static readonly Brush CardSelectedBrush = new SolidColorBrush(Color.FromRgb(0x22, 0x17, 0x22));
    private static readonly Brush OutlineBrush = new SolidColorBrush(Color.FromRgb(0x2A, 0x2A, 0x2A));
    private static readonly Brush AccentBrush2 = new SolidColorBrush(Color.FromRgb(0xFF, 0x5F, 0xB0));
    private static readonly Brush MutedBrush2 = new SolidColorBrush(Color.FromRgb(0x9B, 0x95, 0xA3));
    private static readonly Brush GoodBrush2 = new SolidColorBrush(Color.FromRgb(0x4A, 0xDE, 0x80));
    private static readonly Brush WarnBrush2 = new SolidColorBrush(Color.FromRgb(0xFF, 0xC1, 0x45));
    private static readonly Brush BadBrush2 = new SolidColorBrush(Color.FromRgb(0xFF, 0x60, 0x7D));
    private static readonly Brush PillIdleBrush = new SolidColorBrush(Color.FromRgb(0x20, 0x20, 0x20));
    private static readonly Brush PickPillBrush = new SolidColorBrush(Color.FromRgb(0x3A, 0x12, 0x30));
    private static readonly Brush CyanBrush2 = new SolidColorBrush(Color.FromRgb(0xC0, 0x84, 0xFC));

    private static readonly Brush[] AvatarBrushes =
    {
        Gradient(Color.FromRgb(0xFF, 0x6E, 0xC7), Color.FromRgb(0xA8, 0x2B, 0x8F)),
        Gradient(Color.FromRgb(0xA8, 0x55, 0xF7), Color.FromRgb(0x5B, 0x21, 0xB6)),
        Gradient(Color.FromRgb(0xFF, 0x8A, 0x50), Color.FromRgb(0xC2, 0x3B, 0x2E)),
        Gradient(Color.FromRgb(0x38, 0xBD, 0xF8), Color.FromRgb(0x1D, 0x4E, 0xD8)),
        Gradient(Color.FromRgb(0x34, 0xD3, 0x99), Color.FromRgb(0x0F, 0x76, 0x6E)),
    };
    private static readonly CubicEase EaseOut = new() { EasingMode = EasingMode.EaseOut };

    private readonly ConfigService _configService = new();
    private readonly RunnerService _runnerService = new();
    private readonly PortsService _portsService = new();
    private readonly LauncherUpdateService _launcherUpdates = new();
    private readonly AvatarService _avatars = new();
    private readonly Dictionary<string, Border> _cards = new();
    private readonly List<TextBlock> _runnerHeaders = new();
    private readonly Dictionary<string, TextBlock> _cardStatus = new();
    private readonly Dictionary<string, Border> _portRows = new();
    private readonly Dictionary<string, Border> _portBars = new();
    private readonly Queue<string> _pendingLog = new();
    private bool _logFlushQueued;
    private int _logChars;

    private AppConfig _config = new();
    private List<RunnerProfile> _baseRunners = new();
    private List<RunnerProfile> _runners = new();
    private RunnerProfile? _selected;
    private PortBuild? _selectedPort;
    private Process? _gameProcess;
    private CancellationTokenSource? _taskCts;
    private PortsSnapshot? _ports;
    private bool _portsLoading;
    private readonly DispatcherTimer _watchTimer = new();
    private readonly HashSet<string> _newPorts = new(StringComparer.OrdinalIgnoreCase);
    private HashSet<string> _seenPorts = new(StringComparer.OrdinalIgnoreCase);
    private string _portsSignature = "";
    private int _newBadgeCount;
    private int _watchFailures;
    private LauncherRelease? _launcherUpdate;
    private bool _launcherUpdateBusy;
    private bool _updatePostponed;
    private static readonly TimeSpan LauncherCheckInterval = TimeSpan.FromMinutes(5);
    private readonly DispatcherTimer _updateTimer = new() { Interval = LauncherCheckInterval };
    private string _launcherUpdateNote = "";

    private int WatchMinutes => Math.Clamp(_config.WatchMinutes, 1, 60);

    public MainWindow()
    {
        InitializeComponent();

        _config = _configService.Load();
        _seenPorts = new HashSet<string>(_config.SeenPorts ?? new List<string>(), StringComparer.OrdinalIgnoreCase);
        _watchTimer.Tick += WatchTick;
        _updateTimer.Tick += LauncherUpdateTick;

        AppendLog("Vi Launcher " + LauncherUpdateService.CurrentVersionText);
        LoadRunners();

        ShowPage("home");
        RefreshAll();
        ReportFinishedUpdate();
        _ = LoadPortsAsync(force: false);
        SetupWatch();

        SetupLauncherUpdateWatch();
        if (_config.AutoCheckLauncher) _ = CheckLauncherUpdateAsync(manual: false);
        _ = AutoUpdateRunnersAsync();

        Opacity = 0;
        Loaded += OnWindowLoaded;
    }

    // ---------------------------------------------------------------- motion

    private void OnWindowLoaded(object sender, RoutedEventArgs e)
    {
        BeginAnimation(OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(260)));

        if (RootGrid.RenderTransform is TranslateTransform root)
        {
            root.BeginAnimation(TranslateTransform.YProperty,
                new DoubleAnimation(14, 0, TimeSpan.FromMilliseconds(340)) { EasingFunction = EaseOut });
        }
    }

    private static void AnimateIn(FrameworkElement element, double offsetY = 10)
    {
        if (element.RenderTransform is not TranslateTransform transform)
        {
            transform = new TranslateTransform();
            element.RenderTransform = transform;
        }

        transform.BeginAnimation(TranslateTransform.YProperty,
            new DoubleAnimation(offsetY, 0, TimeSpan.FromMilliseconds(260)) { EasingFunction = EaseOut });
        element.BeginAnimation(OpacityProperty,
            new DoubleAnimation(0.15, 1, TimeSpan.FromMilliseconds(230)) { EasingFunction = EaseOut });
    }

    private static void AttachHover(FrameworkElement element, double dx, double dy)
    {
        var transform = new TranslateTransform();
        element.RenderTransform = transform;

        element.MouseEnter += (_, _) => Glide(transform, dx, dy, 90);
        element.MouseLeave += (_, _) =>
        {
            // MouseLeave also fires when the cursor moves onto a child element.
            if (!element.IsMouseOver) Glide(transform, 0, 0, 140);
        };
    }

    private static void Glide(TranslateTransform transform, double x, double y, int milliseconds)
    {
        var ease = new QuadraticEase { EasingMode = EasingMode.EaseOut };
        transform.BeginAnimation(TranslateTransform.XProperty,
            new DoubleAnimation(x, TimeSpan.FromMilliseconds(milliseconds)) { EasingFunction = ease });
        transform.BeginAnimation(TranslateTransform.YProperty,
            new DoubleAnimation(y, TimeSpan.FromMilliseconds(milliseconds)) { EasingFunction = ease });
    }

    // ---------------------------------------------------------------- data

    private void LoadRunners()
    {
        RunnerService.InvalidateExeCache();

        try
        {
            _baseRunners = _configService.LoadRunners();
        }
        catch (Exception ex)
        {
            _baseRunners = new List<RunnerProfile>();
            AppendLog("[!!] " + ex.Message);
        }

        if (string.IsNullOrWhiteSpace(_config.GameFolder) && !string.IsNullOrWhiteSpace(_config.GameExe))
            _config.GameFolder = Path.GetDirectoryName(_config.GameExe) ?? "";

        MergeTrackerRunners();
        BuildRunnerCards();
    }

    /// <summary>Adds every Portwatch build that is not already one of the curated runners.</summary>
    private bool MergeTrackerRunners()
    {
        var merged = new List<RunnerProfile>(_baseRunners);
        var known = new HashSet<string>(
            _baseRunners.Select(r => RepoKey(r.GitUrl)).Where(k => k.Length > 0),
            StringComparer.OrdinalIgnoreCase);

        if (_ports != null)
        {
            foreach (var build in _ports.Builds)
            {
                if (string.IsNullOrWhiteSpace(build.Repo)) continue;
                if (!known.Add(RepoKey(build.Repo))) continue;
                merged.Add(TrackerRunner(build));
            }
        }

        var changed = merged.Count != _runners.Count ||
                      !merged.Select(r => r.Id).SequenceEqual(_runners.Select(r => r.Id));
        _runners = merged;

        if (changed)
            AppendLog($"[..] Runners: {_baseRunners.Count} set up + {merged.Count - _baseRunners.Count} Portwatch ports.");

        return changed;
    }

    private static RunnerProfile TrackerRunner(PortBuild build)
    {
        var repo = build.Repo.Trim();
        var url = repo.Contains("://", StringComparison.Ordinal) ? repo : "https://github.com/" + repo.Trim('/');

        return new RunnerProfile
        {
            Id = "port-" + Slug(repo),
            Name = build.Name,
            GitUrl = url,
            AutoBuild = true,
            LaunchArgs = "run \"{gameExe}\"",
            Notes = (build.Scored ? $"Portwatch rank #{build.Rank} at {build.Score:0.0}%." : "Portwatch build, still being tested.")
                    + " Builds from source automatically (Cargo or CMake) and launches the newest exe it finds.",
            Dependencies = PortDependencies(),
        };
    }

    /// <summary>Toolchain a source build normally needs, installed on demand with winget.</summary>
    private static List<RunnerDependency> PortDependencies() => new()
    {
        new RunnerDependency { Name = "Git", WingetId = "Git.Git", Check = "command:git" },
        new RunnerDependency
        {
            Name = "Visual Studio Build Tools (C++)",
            WingetId = "Microsoft.VisualStudio.2022.BuildTools",
            Check = "vsbuildtools",
            WingetOverride = "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended",
        },
        new RunnerDependency { Name = "Rust (rustup)", WingetId = "Rustlang.Rustup", Check = "command:cargo" },
    };

    /// <summary>"https://github.com/Owner/Repo.git" and "Owner/Repo" both become "owner/repo".</summary>
    private static string RepoKey(string url)
    {
        if (string.IsNullOrWhiteSpace(url)) return "";
        var value = url.Trim();
        if (value.EndsWith(".git", StringComparison.OrdinalIgnoreCase)) value = value[..^4];
        value = value.TrimEnd('/');
        var index = value.IndexOf("github.com/", StringComparison.OrdinalIgnoreCase);
        return (index >= 0 ? value[(index + "github.com/".Length)..] : value).ToLowerInvariant();
    }

    private static string Slug(string value)
    {
        var builder = new StringBuilder();
        foreach (var c in value.ToLowerInvariant())
        {
            if (char.IsLetterOrDigit(c)) builder.Append(c);
            else if (builder.Length > 0 && builder[^1] != '-') builder.Append('-');
        }

        var slug = builder.ToString().Trim('-');
        return slug.Length <= 60 ? slug : slug[..60].Trim('-');
    }

    private void BuildRunnerCards()
    {
        RunnerList.Children.Clear();
        _cards.Clear();
        _cardStatus.Clear();
        _runnerHeaders.Clear();
        var headerAdded = false;

        foreach (var runner in _runners)
        {
            if (runner.AutoBuild && !headerAdded)
            {
                var header = RunnerSectionHeader($"PORTPWATCH PORTS · {_runners.Count(r => r.AutoBuild)}");
                _runnerHeaders.Add(header);
                RunnerList.Children.Add(header);
                headerAdded = true;
            }

            var card = CreateRunnerCard(runner);
            _cards[runner.Id] = card;
            RunnerList.Children.Add(card);
        }

        var trackerCount = _runners.Count(r => r.AutoBuild);
        RunnerSubtitle.Text = trackerCount > 0
            ? $"{_baseRunners.Count} runners you set up, plus {trackerCount} Portwatch ports. Any of them builds from source on your PC."
            : "Built from source on your PC.";

        // CNF is the default pick; a saved choice always wins. Before the Portwatch feed arrives CNF is
        // not in the list yet, so that provisional first runner is not saved and CNF takes over when it lands.
        var saved = _config.SelectedRunnerId;
        var selectable = (!string.IsNullOrWhiteSpace(saved)
                             ? _runners.FirstOrDefault(r => r.Id == saved)
                             : null)
                         ?? DefaultRunner();
        SelectRunner(selectable, persist: IsCnfRunner(selectable));
        FilterRunnerList();
    }

    private RunnerProfile? DefaultRunner() =>
        _runners.FirstOrDefault(IsCnfRunner) ?? _runners.FirstOrDefault();

    private static bool IsCnfRunner(RunnerProfile? runner) =>
        runner != null &&
        (runner.Id.Equals("port-gamingwithhomie-larp", StringComparison.OrdinalIgnoreCase) ||
         runner.Name.Contains("CNF", StringComparison.OrdinalIgnoreCase));

    private static TextBlock RunnerSectionHeader(string text) => new()
    {
        Text = text,
        FontSize = 9.5,
        FontWeight = FontWeights.SemiBold,
        Foreground = MutedBrush2,
        Margin = new Thickness(12, 14, 8, 6),
    };

    private static Brush Gradient(Color from, Color to) =>
        new LinearGradientBrush(from, to, new Point(0, 0), new Point(1, 1));

    private static string Initials(string name)
    {
        // Names like "Victory - SandBar" must not give "V-".
        var parts = name.Split(' ', StringSplitOptions.RemoveEmptyEntries)
            .Where(part => part.Length > 0 && char.IsLetterOrDigit(part[0]))
            .ToArray();
        if (parts.Length == 0) return "?";

        var first = char.ToUpperInvariant(parts[0][0]).ToString();
        return parts.Length == 1 ? first : first + char.ToUpperInvariant(parts[1][0]);
    }

    private static Brush AvatarBrush(RunnerProfile runner) =>
        AvatarBrushes[Math.Abs(runner.Id.GetHashCode()) % AvatarBrushes.Length];

    /// <summary>Swaps the initials tile for the project avatar once it is in memory or on disk.</summary>
    private async Task LoadAvatarAsync(RunnerProfile runner, string owner, Border tile, TextBlock initials)
    {
        var image = await _avatars.GetAsync(owner);
        if (image == null) return;

        tile.Background = new ImageBrush(image) { Stretch = Stretch.UniformToFill };
        initials.Visibility = Visibility.Collapsed;

        if (ReferenceEquals(_selected, runner)) UpdateHeroAvatar(runner);
    }

    private void UpdateHeroAvatar(RunnerProfile? runner)
    {
        HomeAvatar.Background = runner != null && _avatars.TryGetCached(runner.GitUrl, out var image)
            ? new ImageBrush(image) { Stretch = Stretch.UniformToFill }
            : AppIconBrush;
    }

    private static readonly ImageBrush AppIconBrush = CreateAppIconBrush();

    private static ImageBrush CreateAppIconBrush()
    {
        var bitmap = new BitmapImage(new Uri("pack://application:,,,/Assets/app.png"));
        bitmap.Freeze();
        return new ImageBrush(bitmap) { Stretch = Stretch.UniformToFill };
    }

    private Border CreateRunnerCard(RunnerProfile runner)
    {
        var initials = new TextBlock
        {
            Text = Initials(runner.Name),
            FontFamily = (FontFamily)FindResource("DisplayFont"),
            FontSize = 15,
            FontWeight = FontWeights.Bold,
            Foreground = Brushes.White,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };

        var avatar = new Border
        {
            Width = 40,
            Height = 40,
            CornerRadius = new CornerRadius(12),
            Background = AvatarBrush(runner),
            Child = initials,
        };

        // The project's own icon: the avatar of the GitHub owner Portwatch lists for it.
        if (AvatarService.OwnerFromRepo(runner.GitUrl) is { } owner)
            _ = LoadAvatarAsync(runner, owner, avatar, initials);

        var name = new TextBlock
        {
            Text = runner.Name,
            FontSize = 13,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };

        var status = new TextBlock
        {
            Text = RunnerStatusText(runner),
            FontSize = 11,
            Foreground = MutedBrush2,
            Margin = new Thickness(0, 2, 0, 0),
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        _cardStatus[runner.Id] = status;

        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(name);
        text.Children.Add(status);

        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(48) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(avatar, 0);
        Grid.SetColumn(text, 1);
        grid.Children.Add(avatar);
        grid.Children.Add(text);

        var card = new Border
        {
            Padding = new Thickness(8, 7, 8, 7),
            Margin = new Thickness(0, 0, 0, 2),
            CornerRadius = new CornerRadius(12),
            Cursor = Cursors.Hand,
            Background = Brushes.Transparent,
            Child = grid,
            Tag = runner,
        };

        AttachHover(card, 3, 0);
        card.MouseLeftButtonUp += (_, _) => ShowRunner(runner);
        return card;
    }

    /// <summary>A click in the rail picks the runner; from any other page that means its build page.</summary>
    private void ShowRunner(RunnerProfile runner)
    {
        var staying = RunnersPage.Visibility == Visibility.Visible;
        SelectRunner(runner, persist: true);
        if (!staying) ShowPage("home");
    }

    private string RepoLabel(RunnerProfile runner)
    {
        if (string.IsNullOrWhiteSpace(runner.GitUrl)) return "no repository set";
        try
        {
            var uri = new Uri(runner.GitUrl);
            return uri.Host + uri.AbsolutePath.TrimEnd('/');
        }
        catch
        {
            return runner.GitUrl;
        }
    }

    private string RunnerStatusText(RunnerProfile runner)
    {
        if (!_runnerService.IsInstalled(runner)) return "not installed";
        var version = _config.InstalledVersions.TryGetValue(runner.Id, out var v) ? v : "";
        return string.IsNullOrWhiteSpace(version) ? "built" : "built · " + version;
    }

    private void SelectRunner(RunnerProfile? runner, bool persist)
    {
        _selected = runner;

        if (runner != null && persist)
        {
            _config.SelectedRunnerId = runner.Id;
            _configService.Save(_config);
        }

        foreach (var (id, card) in _cards)
        {
            var selected = runner != null && id == runner.Id;
            card.Background = selected ? CardSelectedBrush : Brushes.Transparent;
        }

        RefreshDetail();
        RefreshHome();
    }

    // -------------------------------------------------------------- refresh

    private void RefreshAll()
    {
        foreach (var runner in _runners)
        {
            if (_cardStatus.TryGetValue(runner.Id, out var text))
                text.Text = RunnerStatusText(runner);
        }

        RefreshDetail();
        RefreshHome();
        RefreshSettings();
        UpdateRunState();
    }

    private void RefreshDetail()
    {
        var runner = _selected;
        if (runner == null)
        {
            DetailName.Text = "No runner";
            DetailRepo.Text = "";
            DetailNotes.Text = "Add entries to Data\\runners.json next to the executable.";
            DetailInstallButton.IsEnabled = false;
            DetailCheckButton.IsEnabled = false;
            DetailDeleteButton.IsEnabled = false;
            SetPill(DetailStatusPill, DetailStatusText, "not installed", PillIdleBrush, MutedBrush2);
            return;
        }

        DetailName.Text = runner.Name;
        DetailRepo.Text = string.IsNullOrWhiteSpace(runner.GitUrl)
            ? "No repository set — add one in Data\\runners.json"
            : runner.GitUrl;
        DetailNotes.Text = runner.Notes;

        var installed = _runnerService.IsInstalled(runner);
        var version = _config.InstalledVersions.TryGetValue(runner.Id, out var v) ? v : "";

        if (installed)
        {
            var label = string.IsNullOrWhiteSpace(version) ? "built" : "built · " + version;
            SetPill(DetailStatusPill, DetailStatusText, label, new SolidColorBrush(Color.FromRgb(0x0E, 0x3A, 0x2E)), GoodBrush2);
        }
        else
        {
            SetPill(DetailStatusPill, DetailStatusText, "not installed", PillIdleBrush, MutedBrush2);
        }

        DetailInstallButton.Content = installed ? "Update / Rebuild" : "Install";
        DetailInstallButton.IsEnabled = _taskCts == null;
        DetailCheckButton.IsEnabled = _taskCts == null && installed;
        DetailDeleteButton.IsEnabled = _taskCts == null && installed &&
                                       !(_gameProcess != null && !_gameProcess.HasExited);

        var hasConsole = runner.ConsoleArgs != null;
        SegConsoleX.IsEnabled = hasConsole;
        SegConsoleS.IsEnabled = hasConsole;
        SegConsoleOff.IsEnabled = hasConsole;
        ConsoleNote.Text = hasConsole
            ? "Passed to the runner as a command-line switch."
            : "This runner has no console switch.";

        var mode = _config.ConsoleMode.TryGetValue(runner.Id, out var m) ? m : (hasConsole ? "x" : "off");
        StyleSegment(SegConsoleX, hasConsole && mode == "x");
        StyleSegment(SegConsoleS, hasConsole && mode == "s");
        StyleSegment(SegConsoleOff, hasConsole && mode == "off");

        var hasRecommended = runner.Recommended.Count > 0;
        GpuAmdButton.IsEnabled = hasRecommended;
        GpuNvidiaButton.IsEnabled = hasRecommended;
        GpuOffButton.IsEnabled = hasRecommended;
        RecButton.IsEnabled = hasRecommended;
        RecButton.Content = "Recommended: " + (_config.UseRecommended ? "ON" : "OFF");

        var gpu = _config.RunnerGpu.TryGetValue(runner.Id, out var g) ? g : "off";
        StyleSegment(GpuAmdButton, hasRecommended && gpu == "amd");
        StyleSegment(GpuNvidiaButton, hasRecommended && gpu == "nvidia");
        StyleSegment(GpuOffButton, !hasRecommended || gpu == "off");

        if (!hasRecommended)
        {
            GpuNote.Text = "This runner does not define recommended settings.";
        }
        else
        {
            var key = gpu == "off" ? "both" : gpu;
            if (!runner.Recommended.TryGetValue(key, out var set)) runner.Recommended.TryGetValue("both", out set);
            GpuNote.Text = (!_config.UseRecommended
                ? "Recommended settings are off. "
                : "") + (string.IsNullOrWhiteSpace(set?.Summary) ? "Uses the runner's own defaults." : set!.Summary);
        }
    }

    private void RefreshHome()
    {
        var runner = _selected;
        HomeRunnerName.Text = runner?.Name ?? "No runner";
        HomeRunnerNote.Text = runner?.Notes ?? "Add a runner in Data\\runners.json.";
        UpdateHeroAvatar(runner);
        HomeHint.Text = runner != null && RunnerService.HasPackageLaunch(runner)
            ? "Series X / Series S start the game through the runner's own launcher; Stop ends the runner and the game."
            : "Play installs the selected runner first when it is missing, then starts it with your game.";

        var installed = _runners.Count(r => _runnerService.IsInstalled(r));
        HomeInstalledValue.Text = $"{installed}/{_runners.Count}";

        var gameExe = string.IsNullOrWhiteSpace(_config.GameExe) ? "not set" : _config.GameExe;
        HomeGameExe.Text = gameExe;
        SideGameExe.Text = gameExe;
        HomeGameFolder.Text = string.IsNullOrWhiteSpace(_config.GameFolder) ? "not set" : _config.GameFolder;
        HomeDataPath.Text = Paths.Root;

        if (runner != null && _runnerService.IsInstalled(runner))
            SetPill(HomeStatusPill, HomeStatusText, RunnerStatusText(runner),
                new SolidColorBrush(Color.FromRgb(0x14, 0x2A, 0x1E)), GoodBrush2);
        else
            SetPill(HomeStatusPill, HomeStatusText, "not installed", PillIdleBrush, MutedBrush2);

        var picked = _ports?.Builds.FirstOrDefault(b =>
            !string.IsNullOrWhiteSpace(_config.PickedPort) &&
            string.Equals(b.Name, _config.PickedPort, StringComparison.OrdinalIgnoreCase));

        if (picked != null)
        {
            HomePickName.Text = picked.Name;
            SetPill(HomePickPill, HomePickScore, picked.Scored ? picked.Score.ToString("0.0") + "%" : "unranked",
                PickPillBrush, Brushes.White);

            var milestone = string.IsNullOrWhiteSpace(picked.Reached)
                ? "chosen by you"
                : char.ToUpperInvariant(picked.Reached[0]) + picked.Reached[1..] + " · chosen by you";
            HomePickDetail.Text = milestone;
        }
        else
        {
            HomePickName.Text = "not picked yet";
            SetPill(HomePickPill, HomePickScore, "—", PillIdleBrush, MutedBrush2);

            var leader = _ports?.Builds.FirstOrDefault(b => b.Scored && b.Rank == 1);
            HomePickDetail.Text = leader != null
                ? $"Leading build right now: {leader.Name} ({leader.Score:0.0}%). Open PortsWatching to pick yours."
                : "Open PortsWatching to compare every build and pick the one you want.";
        }
    }

    private void RefreshSettings()
    {
        SettingsGameFolderBox.Text = string.IsNullOrWhiteSpace(_config.GameFolder) ? "" : _config.GameFolder;
        SettingsGameExeBox.Text = string.IsNullOrWhiteSpace(_config.GameExe) ? "" : _config.GameExe;
        SettingsDataPath.Text = Paths.Root;
        UpdateWatchUi();
        RefreshUpdateUi();
    }

    // ------------------------------------------------------------ runner updates

    /// <summary>
    /// Runners flagged autoUpdate (Darner) are installed on first start and moved to their newest
    /// GitHub release on every start, so the port in the launcher is never an old build.
    /// </summary>
    private async Task AutoUpdateRunnersAsync()
    {
        var watched = _runners.Where(r => r.AutoUpdate).ToList();
        if (watched.Count == 0) return;

        // Let the window and the Portwatch feed settle before a download starts.
        await Task.Delay(TimeSpan.FromSeconds(4));

        foreach (var runner in watched)
        {
            // A task the user started, or a running game, takes priority over the automatic update.
            if (_taskCts != null) return;
            if (_gameProcess != null && !_gameProcess.HasExited) return;

            try
            {
                if (!_runnerService.IsInstalled(runner))
                {
                    AppendLog($"[..] {runner.Name} is not installed yet \u2014 installing it now.");
                    await InstallRunnerAsync(runner);
                    continue;
                }

                var (message, available) = await _runnerService.CheckForUpdateAsync(runner, CancellationToken.None);
                if (!available)
                {
                    AppLog.Write($"[..] {runner.Name}: {message}");
                    continue;
                }

                AppendLog($"[..] {runner.Name}: {message} Updating it now.");
                await InstallRunnerAsync(runner);
            }
            catch (Exception ex)
            {
                AppLog.Write($"[!!] {runner.Name} auto-update: {ex.Message}");
            }
        }
    }

    // ------------------------------------------------------------- self update

    private enum UpdateStage { Idle, Checking, Available, Downloading, Verifying, Preparing, Closing, Failed, Succeeded }

    private UpdateStage _updateStage = UpdateStage.Idle;
    private UpdateProgress? _updateProgress;
    private Version? _updateLatestVersion;

    private async void LauncherCheck_Click(object sender, RoutedEventArgs e) =>
        await CheckLauncherUpdateAsync(manual: true);

    private void LauncherRemind_Click(object sender, RoutedEventArgs e)
    {
        var release = _launcherUpdate;
        if (release == null) return;

        // Hidden until the next start or a manual check; the auto-check setting is unchanged.
        _launcherUpdate = null;
        _updatePostponed = true;
        _updateStage = UpdateStage.Idle;
        _launcherUpdateNote =
            $"Vi Launcher {release.Version.ToString(3)} is available. Check for updates when you are ready.";

        AppendLog("[..] Update postponed: Vi Launcher " + release.Version.ToString(3) + ".");
        RefreshUpdateUi();
    }

    private void AutoUpdateToggle_Click(object sender, RoutedEventArgs e)
    {
        _config.AutoCheckLauncher = !_config.AutoCheckLauncher;
        _configService.Save(_config);
        RefreshUpdateUi();

        SetupLauncherUpdateWatch();

        if (_config.AutoCheckLauncher)
        {
            _updatePostponed = false;
            if (_launcherUpdate == null) _ = CheckLauncherUpdateAsync(manual: false);
        }
    }

    /// <summary>Starts or stops the five-minute launcher check that runs while the setting is on.</summary>
    private void SetupLauncherUpdateWatch()
    {
        _updateTimer.Stop();

        if (!_config.AutoCheckLauncher)
        {
            _updatePostponed = false;
            return;
        }

        _updateTimer.Interval = LauncherCheckInterval;
        _updateTimer.Start();
        AppendLog("[..] Auto-update: checking for a new Vi Launcher at start and every 5 min.");
    }

    private void LauncherUpdateTick(object? sender, EventArgs e)
    {
        if (!_config.AutoCheckLauncher)
        {
            _updateTimer.Stop();
            return;
        }

        // Nothing to re-check while a check or download runs, an update is already offered, or the
        // user asked to be reminded on the next start instead.
        if (_launcherUpdateBusy || _updatePostponed || _launcherUpdate != null) return;
        if (_updateStage is not (UpdateStage.Idle or UpdateStage.Failed or UpdateStage.Succeeded)) return;

        _ = CheckLauncherUpdateAsync(manual: false);
    }

    /// <summary>Asks GitHub for the newest stable launcher release; silent at startup unless one exists.</summary>
    private async Task CheckLauncherUpdateAsync(bool manual)
    {
        if (_launcherUpdateBusy) return;
        _launcherUpdateBusy = true;
        if (manual) _updatePostponed = false;
        _updateStage = UpdateStage.Checking;
        _updateProgress = null;

        var justUpdated = _launcherUpdateNote.StartsWith(UpdateStatus.Succeeded, StringComparison.Ordinal);

        if (manual)
        {
            _launcherUpdateNote =
                $"{UpdateStatus.Checking} Installed version: {_launcherUpdates.InstalledVersionText}.";
            AppendLog($"[..] {UpdateStatus.Checking} Installed version: {_launcherUpdates.InstalledVersionText}.");
        }

        RefreshUpdateUi();

        try
        {
            var release = await _launcherUpdates.GetLatestAsync(CancellationToken.None);
            var installed = _launcherUpdates.InstalledVersion;
            var newer = release != null && release.Version > installed;

            _launcherUpdate = newer ? release : null;
            _updateLatestVersion = release?.Version;

            if (newer)
            {
                _updateStage = UpdateStage.Available;
                _launcherUpdateNote =
                    $"{UpdateStatus.Available} Vi Launcher {release!.Version.ToString(3)} is newer than the installed {installed.ToString(3)}.";
            }
            else if (justUpdated && !manual)
            {
                // The startup check right after an upgrade must not hide the confirmation.
                _updateStage = UpdateStage.Succeeded;
                _launcherUpdateNote =
                    $"{UpdateStatus.Succeeded} Vi Launcher {_launcherUpdates.InstalledVersionText} is installed.";
            }
            else
            {
                _updateStage = UpdateStage.Idle;
                _launcherUpdateNote = release == null
                    ? "No Vi Launcher release with a Windows x64 installer was found on GitHub."
                    : $"You are up to date — Vi Launcher {release.Version.ToString(3)} is the newest release.";
            }

            if (manual || newer) AppendLog("[..] " + _launcherUpdateNote);
            else AppLog.Write("[..] " + _launcherUpdateNote);
        }
        catch (Exception ex)
        {
            _updateStage = UpdateStage.Failed;
            _launcherUpdateNote = "Could not check for updates: " + ex.Message;

            if (manual) AppendLog("[!!] " + _launcherUpdateNote);
            else AppLog.Write("[..] launcher update check: " + ex.Message);
        }
        finally
        {
            _launcherUpdateBusy = false;
            RefreshUpdateUi();
        }
    }

    private async void LauncherUpdate_Click(object sender, RoutedEventArgs e) => await RunLauncherUpdateAsync();

    /// <summary>
    /// Download → verify → MSI major upgrade. The launcher closes only once the elevated helper has
    /// started, because Windows Installer cannot replace a running executable.
    /// </summary>
    private async Task RunLauncherUpdateAsync()
    {
        var release = _launcherUpdate;
        if (release == null || _launcherUpdateBusy) return;

        if (_gameProcess != null && !_gameProcess.HasExited || _taskCts != null)
        {
            _updateStage = UpdateStage.Failed;
            _launcherUpdateNote = "Close the game and let any runner install finish before updating the launcher.";
            RefreshUpdateUi();
            return;
        }

        var answer = MessageBox.Show(this,
            $"Update Vi Launcher to {release.Version.ToString(3)}?\n\n" +
            "The official installer is downloaded from GitHub and its SHA-256 checksum is verified. " +
            "Vi Launcher then closes and Windows Installer upgrades the installed version in place. " +
            "Settings, runners and builds in your launcher data folder are kept.\n\n" +
            "Windows asks for administrator rights once. Vi Launcher reopens when the upgrade finishes.",
            "Update Vi Launcher", MessageBoxButton.OKCancel, MessageBoxImage.Question);

        if (answer != MessageBoxResult.OK) return;

        _launcherUpdateBusy = true;
        _updateStage = UpdateStage.Downloading;
        _updateProgress = new UpdateProgress(0, release.Size, 0, 0);
        _launcherUpdateNote = $"{UpdateStatus.Downloading} Vi Launcher {release.Version.ToString(3)}.";
        RefreshUpdateUi();

        AppendLog($"[..] {UpdateStatus.Downloading} {release.AssetName}" +
                  (release.Size > 0 ? $" ({release.Size / 1024d / 1024d:0.0} MB)" : "") +
                  $" from release {release.Tag}.");

        var closing = false;
        try
        {
            if (UpdateInstaller.IsWindowsInstallerBusy())
                throw new UpdateException(
                    "Another Windows Installer operation is running. Let it finish, then try again.");

            var progress = new Progress<UpdateProgress>(value =>
            {
                _updateProgress = value;
                RefreshUpdateUi();
            });

            var msi = await _launcherUpdates.DownloadAsync(release, progress, CancellationToken.None);
            AppendLog($"[ok] Downloaded {release.AssetName}.");

            _updateStage = UpdateStage.Verifying;
            _launcherUpdateNote =
                $"{UpdateStatus.Verifying} Checking the SHA-256 checksum and the package identity.";
            RefreshUpdateUi();

            var verified = await _launcherUpdates.VerifyAsync(msi, release, CancellationToken.None);
            AppendLog($"[ok] Installer verified: SHA-256 {verified.Sha256[..16]}… ({verified.ExpectedFrom}), " +
                      $"product {verified.Package.ProductCode}, version {verified.Package.ProductVersion}.");

            _updateStage = UpdateStage.Preparing;
            _launcherUpdateNote = UpdateStatus.Preparing;
            RefreshUpdateUi();

            _updateStage = UpdateStage.Closing;
            _launcherUpdateNote = UpdateStatus.Closing;
            RefreshUpdateUi();
            AppendLog("[..] " + UpdateStatus.Closing);

            // Let the status paint before the window goes away.
            await Task.Delay(500);

            _launcherUpdates.Install(msi, release, verified);
            closing = true;

            AppendLog("[..] The installer is running. Vi Launcher reopens on the new version when it finishes.");
            Close();
        }
        catch (Exception ex)
        {
            _updateStage = UpdateStage.Failed;
            _launcherUpdateNote = "Update failed: " + ex.Message +
                                  $" Vi Launcher {_launcherUpdates.InstalledVersionText} is unchanged.";
            AppendLog("[!!] " + _launcherUpdateNote);
            RefreshUpdateUi();
        }
        finally
        {
            if (!closing)
            {
                _launcherUpdateBusy = false;
                RefreshUpdateUi();
            }
        }
    }

    private void RefreshUpdateUi()
    {
        var release = _launcherUpdate;
        var available = release != null;
        var busy = _launcherUpdateBusy;

        UpdateInstalledVersion.Text = _launcherUpdates.InstalledVersionText;
        UpdateLatestVersion.Text = _updateLatestVersion?.ToString(3)
                                   ?? (available ? release!.Version.ToString(3) : "—");

        SideUpdateButton.Visibility = available && !busy ? Visibility.Visible : Visibility.Collapsed;
        SideUpdateButton.IsEnabled = available && !busy;
        if (available) SideUpdateButton.Content = "Update to " + release!.Version.ToString(3);

        UpdateInstallButton.Visibility = available ? Visibility.Visible : Visibility.Collapsed;
        UpdateInstallButton.IsEnabled = available && !busy;
        UpdateInstallButton.Content =
            busy && _updateStage == UpdateStage.Downloading ? "Downloading…" : "Update Now";

        UpdateCheckButton.IsEnabled = !busy;
        UpdateCheckButton.Content =
            busy && _updateStage == UpdateStage.Checking ? "Checking…" : "Check for Updates";

        UpdateLaterButton.Visibility = available && !busy ? Visibility.Visible : Visibility.Collapsed;

        var downloading = busy && _updateStage == UpdateStage.Downloading;
        UpdateProgressBar.Visibility = downloading ? Visibility.Visible : Visibility.Collapsed;
        UpdateProgressText.Visibility = downloading ? Visibility.Visible : Visibility.Collapsed;

        if (downloading && _updateProgress is { } progress)
        {
            UpdateProgressBar.Value = progress.Percent;

            var received = $"{progress.Received / 1024d / 1024d:0.0} MB";
            var total = progress.Total > 0 ? $" of {progress.Total / 1024d / 1024d:0.0} MB" : "";
            var speed = FormatSpeed(progress.BytesPerSecond);

            UpdateProgressText.Text = $"{progress.Percent}% · {received}{total}" +
                                      (speed.Length > 0 ? " · " + speed : "");
        }

        AutoUpdateButton.Content = "Auto-update: " + (_config.AutoCheckLauncher ? "ON" : "OFF");

        var note = _launcherUpdateNote;
        if (note.Length == 0)
        {
            note = available
                ? UpdateStatus.Available
                : $"You are running Vi Launcher {LauncherUpdateService.CurrentVersionText}.";
        }

        UpdateStatusText.Text = note;
        UpdateStatusText.Foreground = _updateStage switch
        {
            UpdateStage.Failed => BadBrush2,
            UpdateStage.Succeeded => GoodBrush2,
            UpdateStage.Available => CyanBrush2,
            _ => MutedBrush2,
        };
    }

    private static string FormatSpeed(double bytesPerSecond) =>
        bytesPerSecond <= 0
            ? ""
            : bytesPerSecond >= 1024 * 1024
                ? $"{bytesPerSecond / 1024d / 1024d:0.0} MB/s"
                : $"{bytesPerSecond / 1024d:0} KB/s";

    /// <summary>Shows what the elevated helper recorded, so a failed upgrade is never claimed as success.</summary>
    private void ReportFinishedUpdate()
    {
        var result = _launcherUpdates.TakeLastResult();
        if (result == null) return;

        if (result.Success)
        {
            _updateStage = UpdateStage.Succeeded;
            _launcherUpdateNote =
                $"{UpdateStatus.Succeeded} Vi Launcher {_launcherUpdates.InstalledVersionText} is installed.";
            AppendLog($"[ok] {_launcherUpdateNote}");

            if (!string.IsNullOrWhiteSpace(result.InstalledVersion) &&
                !string.Equals(result.InstalledVersion, _launcherUpdates.InstalledVersionText,
                    StringComparison.OrdinalIgnoreCase))
                AppendLog($"[..] The installer reported {result.InstalledVersion}; Windows now lists " +
                          $"{_launcherUpdates.InstalledVersionText}.");

            return;
        }

        _updateStage = UpdateStage.Failed;

        var still = string.IsNullOrWhiteSpace(result.InstalledVersion)
            ? _launcherUpdates.InstalledVersionText
            : result.InstalledVersion;

        _launcherUpdateNote = "Update failed: " + (result.Message ?? "the installer did not finish.") +
                              (still.Length > 0 ? $" Vi Launcher {still} is still installed." : "");

        AppendLog("[!!] " + _launcherUpdateNote);
        if (!string.IsNullOrWhiteSpace(result.MsiLogPath))
            AppendLog("[..] Windows Installer log: " + result.MsiLogPath);
    }

    private void UpdateRunState()
    {
        var running = _gameProcess != null && !_gameProcess.HasExited;
        var busy = _taskCts != null;

        // A package runner (CNF) ships a Series X and a Series S script, so it gets one button each
        // instead of the single Launch button that follows the console-mode setting.
        var package = _selected != null && RunnerService.HasPackageLaunch(_selected);
        DetailLaunchButton.Visibility = running || package ? Visibility.Collapsed : Visibility.Visible;
        DetailSeriesXButton.Visibility = !running && package ? Visibility.Visible : Visibility.Collapsed;
        DetailSeriesSButton.Visibility = !running && package ? Visibility.Visible : Visibility.Collapsed;
        DetailStopButton.Visibility = running ? Visibility.Visible : Visibility.Collapsed;
        HomePlayButton.Visibility = running || package ? Visibility.Collapsed : Visibility.Visible;
        HomeSeriesXButton.Visibility = !running && package ? Visibility.Visible : Visibility.Collapsed;
        HomeSeriesSButton.Visibility = !running && package ? Visibility.Visible : Visibility.Collapsed;
        HomeStopButton.Visibility = running ? Visibility.Visible : Visibility.Collapsed;

        DetailCancelButton.Visibility = busy ? Visibility.Visible : Visibility.Collapsed;
        DetailInstallButton.IsEnabled = !busy;
        DetailCheckButton.IsEnabled = !busy && _selected != null && _runnerService.IsInstalled(_selected);
        DetailDeleteButton.IsEnabled = !busy && !running && _selected != null && _runnerService.IsInstalled(_selected);
    }

    private static void SetPill(Border pill, TextBlock text, string label, Brush background, Brush foreground)
    {
        pill.Background = background;
        text.Text = label;
        text.Foreground = foreground;
    }

    private void StyleSegment(Button button, bool on)
    {
        button.Background = on ? AccentBrush2 : Brushes.Transparent;
        button.BorderBrush = on ? AccentBrush2 : OutlineBrush;
        button.Foreground = on ? Brushes.White : MutedBrush2;
        button.FontWeight = on ? FontWeights.SemiBold : FontWeights.Normal;
    }

    // ----------------------------------------------------------- navigation

    private void Nav_Click(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string page }) ShowPage(page);
    }

    private void ShowPage(string page)
    {
        HomePage.Visibility = page == "home" ? Visibility.Visible : Visibility.Collapsed;
        RunnersPage.Visibility = page == "runners" ? Visibility.Visible : Visibility.Collapsed;
        PortsPage.Visibility = page == "ports" ? Visibility.Visible : Visibility.Collapsed;
        SettingsPage.Visibility = page == "settings" ? Visibility.Visible : Visibility.Collapsed;

        if (page == "ports" && _ports == null) _ = LoadPortsAsync(force: false);

        if (page == "ports")
        {
            _newBadgeCount = 0;
            UpdateNavBadge();
        }

        foreach (var (button, key, bar) in new[]
                 {
                     (NavHome, "home", NavHomeBar),
                     (NavRunners, "runners", NavRunnersBar),
                     (NavPorts, "ports", NavPortsBar),
                     (NavSettings, "settings", NavSettingsBar),
                 })
        {
            var on = key == page;
            button.Background = Brushes.Transparent;
            button.Foreground = on ? Brushes.White : MutedBrush2;
            bar.Opacity = on ? 1 : 0;
        }

        FrameworkElement shown = page switch
        {
            "runners" => RunnersPage,
            "ports" => PortsPage,
            "settings" => SettingsPage,
            _ => HomePage,
        };
        AnimateIn(shown, 12);
    }

    private void BrowsePorts_Click(object sender, RoutedEventArgs e) => ShowPage("ports");

    // --------------------------------------------------------------- window

    private void TitleBar_MouseDown(object sender, MouseButtonEventArgs e)
    {
        if (e.LeftButton != MouseButtonState.Pressed) return;
        try { DragMove(); }
        catch { /* released before the drag started */ }
    }

    private void Min_Click(object sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;

    private void Close_Click(object sender, RoutedEventArgs e) => Close();

    protected override void OnClosing(System.ComponentModel.CancelEventArgs e)
    {
        _watchTimer.Stop();
        _configService.Save(_config);
        _taskCts?.Cancel();
        AppLog.Write("[..] Vi Launcher closed.");
        base.OnClosing(e);
    }

    private void Discord_Click(object sender, RoutedEventArgs e)
    {
        AppendLog("[..] Opening the Discord invite…");

        // Always the browser: https://discord.gg is opened by the default browser, so the invite never
        // hijacks the Discord app or stalls on a machine where it is not installed.
        try
        {
            Process.Start(new ProcessStartInfo($"https://discord.gg/{DiscordInviteCode}") { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            AppendLog("[!!] Could not open Discord: " + ex.Message);
        }
    }

    private void Max_Click(object sender, RoutedEventArgs e)
    {
        WindowState = WindowState == System.Windows.WindowState.Maximized
            ? System.Windows.WindowState.Normal
            : System.Windows.WindowState.Maximized;

        if (MaxButton.Content is TextBlock glyph)
            glyph.Text = WindowState == System.Windows.WindowState.Maximized ? "\uE923" : "\uE922";
    }

    private void OpenSettings_Click(object sender, RoutedEventArgs e) => ShowPage("settings");

    private void AddBuild_Click(object sender, RoutedEventArgs e)
    {
        AppendLog("[..] Add a build: edit Data\\runners.json in the launcher data folder, then reload it from Settings.");

        try
        {
            Process.Start(new ProcessStartInfo("explorer.exe", Paths.Root) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            AppendLog("[!!] " + ex.Message);
        }
    }

    private void LibrarySearch_TextChanged(object sender, TextChangedEventArgs e)
    {
        LibrarySearchPlaceholder.Visibility = string.IsNullOrWhiteSpace(LibrarySearchBox.Text)
            ? Visibility.Visible
            : Visibility.Collapsed;

        FilterRunnerList();
    }

    /// <summary>Narrows the project rail while keeping the runner the user is on selected.</summary>
    private void FilterRunnerList()
    {
        if (LibrarySearchBox == null) return;

        var query = LibrarySearchBox.Text.Trim();

        foreach (var child in RunnerList.Children)
        {
            if (child is not FrameworkElement element || element.Tag is not RunnerProfile runner) continue;

            var match = query.Length == 0 ||
                        runner.Name.Contains(query, StringComparison.OrdinalIgnoreCase) ||
                        RepoLabel(runner).Contains(query, StringComparison.OrdinalIgnoreCase);
            element.Visibility = match ? Visibility.Visible : Visibility.Collapsed;
        }

        foreach (var header in _runnerHeaders)
            header.Visibility = query.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    // --------------------------------------------------------------- actions

    private async void DetailInstall_Click(object sender, RoutedEventArgs e)
    {
        var runner = _selected;
        if (runner == null || _taskCts != null) return;

        await InstallRunnerAsync(runner);
    }

    /// <summary>One install/update run, shared by the Install button and the Play button.</summary>
    private async Task<bool> InstallRunnerAsync(RunnerProfile runner)
    {
        _taskCts = new CancellationTokenSource();
        UpdateRunState();
        DetailInstallButton.Content = "Working\u2026";

        try
        {
            var ok = await _runnerService.InstallOrUpdateAsync(runner, _config, AppendLog, _taskCts.Token);
            _configService.Save(_config);
            AppendLog(ok ? $"[ok] {runner.Name} is ready to launch." : $"[!!] {runner.Name} is not ready.");
            return ok;
        }
        catch (OperationCanceledException)
        {
            AppendLog("[..] Cancelled.");
            return false;
        }
        catch (Exception ex)
        {
            AppendLog("[!!] " + ex.Message);
            return false;
        }
        finally
        {
            _taskCts.Dispose();
            _taskCts = null;
            RefreshAll();
        }
    }

    /// <summary>Play installs the runner first when it has never been installed.</summary>
    private async Task<bool> EnsureInstalledAsync(RunnerProfile runner)
    {
        if (_taskCts != null)
        {
            AppendLog("[..] Another install or update is still running.");
            return false;
        }

        AppendLog($"[..] {runner.Name} is not installed yet \u2014 installing it now.");
        var ok = await InstallRunnerAsync(runner);
        return ok && _runnerService.IsInstalled(runner);
    }

    private void DetailCancel_Click(object sender, RoutedEventArgs e)
    {
        _taskCts?.Cancel();
    }

    private async void DetailCheck_Click(object sender, RoutedEventArgs e)
    {
        var runner = _selected;
        if (runner == null) return;

        DetailCheckButton.IsEnabled = false;
        AppendLog($"[..] {runner.Name}: checking the repository…");
        try
        {
            var (message, _) = await _runnerService.CheckForUpdateAsync(runner, CancellationToken.None);
            AppendLog($"[..] {runner.Name}: {message}");
        }
        catch (Exception ex)
        {
            AppendLog("[!!] " + ex.Message);
        }
        finally
        {
            UpdateRunState();
        }
    }

    private void DetailLaunch_Click(object sender, RoutedEventArgs e) => LaunchSelected();

    private void DetailSeriesX_Click(object sender, RoutedEventArgs e) => LaunchSelected("x");

    private void DetailSeriesS_Click(object sender, RoutedEventArgs e) => LaunchSelected("s");

    private void HomePlay_Click(object sender, RoutedEventArgs e) => LaunchSelected();

    private void HomeSeriesX_Click(object sender, RoutedEventArgs e) => LaunchSelected("x");

    private void HomeSeriesS_Click(object sender, RoutedEventArgs e) => LaunchSelected("s");

    private async void LaunchSelected(string? console = null)
    {
        try
        {
            await LaunchSelectedAsync(console);
        }
        catch (Exception ex)
        {
            AppendLog("[!!] " + ex.Message);
        }
    }

    private async Task LaunchSelectedAsync(string? console = null)
    {
        var runner = _selected;
        if (runner == null) return;

        if (_gameProcess != null && !_gameProcess.HasExited)
        {
            AppendLog("[..] The game is already running.");
            return;
        }

        if (!_runnerService.IsInstalled(runner) && !await EnsureInstalledAsync(runner))
        {
            AppendLog($"[!!] {runner.Name} could not be installed, so Play cannot start it.");
            return;
        }

        if (string.IsNullOrWhiteSpace(_config.GameExe) || !File.Exists(_config.GameExe))
        {
            AppendLog("[..] Choose the game executable to launch with.");
            BrowseGameExe();
            if (string.IsNullOrWhiteSpace(_config.GameExe) || !File.Exists(_config.GameExe))
            {
                AppendLog("[!!] No game executable chosen.");
                return;
            }
        }

        var exe = RunnerService.ExePath(runner);
        if (!File.Exists(exe))
        {
            AppendLog($"[!!] {runner.Name} is not installed. Press Install to try again.");
            return;
        }

        var (args, env, summary) = _runnerService.BuildLaunch(runner, _config);
        var package = RunnerService.FindPackageLaunch(runner, _config, console);
        var exeDir = Path.GetDirectoryName(exe) ?? Paths.Root;

        ProcessStartInfo psi;
        string workingDirectory;

        if (package != null)
        {
            // CNF-style ports need their own launcher: it writes game-dir.txt, points the runner at
            // its data and cache folders, and passes the game path and --execute. A hidden console is
            // given to it, because the script starts the game with Start-Process -NoNewWindow.
            workingDirectory = package.WorkingDirectory;
            psi = new ProcessStartInfo(package.FileName, package.Arguments)
            {
                UseShellExecute = true,
                WindowStyle = ProcessWindowStyle.Hidden,
                WorkingDirectory = workingDirectory,
            };

            AppendLog($"> \"{package.FileName}\" {package.Arguments}");
            summary = string.IsNullOrWhiteSpace(summary)
                ? package.Description
                : summary + " " + package.Description;
        }
        else
        {
            workingDirectory = Directory.Exists(_config.GameFolder) ? _config.GameFolder : exeDir;
            psi = new ProcessStartInfo(exe, args)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                WorkingDirectory = workingDirectory,
            };

            foreach (var (key, value) in env) psi.Environment[key] = value;
            AppendLog($"> \"{exe}\" {args}");
        }

        if (!string.IsNullOrWhiteSpace(summary)) AppendLog("[..] " + summary);

        try
        {
            var process = new Process { StartInfo = psi, EnableRaisingEvents = true };
            process.OutputDataReceived += (_, ev) => { if (ev.Data != null) AppendLog(ev.Data); };
            process.ErrorDataReceived += (_, ev) => { if (ev.Data != null) AppendLog(ev.Data); };
            process.Exited += (_, _) => Dispatcher.BeginInvoke(new Action(() =>
            {
                if (Dispatcher.HasShutdownStarted) return;

                try
                {
                    var exitCode = -1;
                    try { exitCode = process.ExitCode; }
                    catch { /* already disposed */ }

                    AppendLog(exitCode == 0
                        ? $"[ok] {runner.Name} closed."
                        : $"[!!] {runner.Name} exited with code {exitCode}.");

                    if (exitCode != 0 && package != null) AppendPackageLogTail(package.WorkingDirectory);

                    _gameProcess = null;
                    UpdateRunState();
                    RefreshAll();
                }
                catch (Exception ex)
                {
                    AppendLog("[!!] " + ex.Message);
                }
            }));

            process.Start();

            // Stop has to work even when the launcher exits immediately, so track the process first.
            _gameProcess = process;

            // A package launcher runs through the shell (UseShellExecute), where output cannot be
            // redirected. Calling BeginOutputReadLine there throws, and the exception made Play report
            // "Could not start the runner" after the game had already started, with no Stop button.
            if (psi.RedirectStandardOutput) process.BeginOutputReadLine();
            if (psi.RedirectStandardError) process.BeginErrorReadLine();
            AppendLog($"[ok] {runner.Name} started.");
        }
        catch (Exception ex)
        {
            AppendLog("[!!] Could not start the runner: " + ex.Message);
        }

        UpdateRunState();
    }

    private void DetailStop_Click(object sender, RoutedEventArgs e) => StopGame();
    private void HomeStop_Click(object sender, RoutedEventArgs e) => StopGame();

    /// <summary>Removes the selected runner's installed files; the card stays for a fresh install.</summary>
    private void DetailDelete_Click(object sender, RoutedEventArgs e)
    {
        var runner = _selected;
        if (runner == null || _taskCts != null) return;

        if (_gameProcess != null && !_gameProcess.HasExited)
        {
            AppendLog("[..] Stop the game before deleting its runner.");
            return;
        }

        var dir = RunnerService.SourceDir(runner);
        if (!Directory.Exists(dir))
        {
            AppendLog($"[..] {runner.Name} has nothing installed to delete.");
            return;
        }

        var answer = MessageBox.Show(
            $"Delete {runner.Name}?\n\nThis removes the installed files:\n{dir}\n\nYou can install the runner again at any time.",
            "Delete runner", MessageBoxButton.YesNo, MessageBoxImage.Warning, MessageBoxResult.No);
        if (answer != MessageBoxResult.Yes) return;

        try
        {
            RunnerService.DeleteSource(runner);
            _config.InstalledVersions.Remove(runner.Id);
            _configService.Save(_config);
            AppendLog($"[ok] Deleted {runner.Name}.");
        }
        catch (Exception ex)
        {
            AppendLog($"[!!] Could not delete {runner.Name}: {ex.Message}");
        }

        RefreshAll();
    }

    /// <summary>
    /// A package launcher writes the game's output to logs\play.log instead of a pipe (CNF does), so
    /// show the end of it when the script exits with an error.
    /// </summary>
    private void AppendPackageLogTail(string packageRoot)
    {
        try
        {
            var log = Path.Combine(packageRoot, "logs", "play.log");
            if (!File.Exists(log)) return;

            var lines = File.ReadLines(log).TakeLast(15).ToList();
            if (lines.Count == 0) return;

            AppendLog($"[..] {log}:");
            foreach (var line in lines) AppendLog("   " + line);
        }
        catch
        {
            // Diagnostics only.
        }
    }

    private void StopGame()
    {
        var process = _gameProcess;
        if (process == null) return;

        try
        {
            if (!process.HasExited) process.Kill(entireProcessTree: true);
            AppendLog("[..] Game stopped.");
        }
        catch (Exception ex)
        {
            AppendLog("[!!] " + ex.Message);
        }

        _gameProcess = null;
        UpdateRunState();
        RefreshAll();
    }

    // -------------------------------------------------------------- settings

    private void HomeChooseGame_Click(object sender, RoutedEventArgs e) => BrowseGameExe();

    private void BrowseGameExe_Click(object sender, RoutedEventArgs e) => BrowseGameExe();

    private void BrowseGameExe()
    {
        var dialog = new OpenFileDialog
        {
            Title = "Select the game executable",
            Filter = "Executables (*.exe)|*.exe|All files (*.*)|*.*",
        };

        if (dialog.ShowDialog() != true) return;

        _config.GameExe = dialog.FileName;

        // Keep the game folder in step with the exe. A package runner (CNF) writes game-dir.txt from
        // GameFolder, so picking another game used to leave the launcher pointing at the old one.
        var folder = (_config.GameFolder ?? "").TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        var insideChosenFolder = folder.Length > 0 &&
            dialog.FileName.StartsWith(folder + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);
        if (!insideChosenFolder)
            _config.GameFolder = Path.GetDirectoryName(dialog.FileName) ?? "";

        _configService.Save(_config);
        AppendLog("[..] Game exe: " + _config.GameExe);
        RefreshAll();
    }

    private void BrowseGameFolder_Click(object sender, RoutedEventArgs e)
    {
        var dialog = new OpenFolderDialog { Title = "Select the game folder" };
        if (dialog.ShowDialog() != true) return;

        _config.GameFolder = dialog.FolderName;
        _configService.Save(_config);
        AppendLog("[..] Game folder: " + _config.GameFolder);
        RefreshAll();
    }

    private void OpenDataFolder_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            Paths.EnsureRoot();
            Process.Start(new ProcessStartInfo("explorer.exe", Paths.Root) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            AppendLog("[!!] " + ex.Message);
        }
    }

    private void ReloadRunners_Click(object sender, RoutedEventArgs e)
    {
        LoadRunners();
        RefreshAll();
        AppendLog("[ok] runners.json reloaded.");
    }

    // ---------------------------------------------------------- detail toggles

    private void SegConsole_Click(object sender, RoutedEventArgs e)
    {
        if (_selected == null || sender is not Button { Tag: string mode }) return;
        _config.ConsoleMode[_selected.Id] = mode;
        _configService.Save(_config);
        RefreshDetail();
    }

    private void SegGpu_Click(object sender, RoutedEventArgs e)
    {
        if (_selected == null || sender is not Button { Tag: string gpu }) return;
        _config.RunnerGpu[_selected.Id] = gpu;
        _configService.Save(_config);
        RefreshDetail();
    }

    private void Rec_Click(object sender, RoutedEventArgs e)
    {
        _config.UseRecommended = !_config.UseRecommended;
        _configService.Save(_config);
        RefreshDetail();
    }

    // ---------------------------------------------------------- PortsWatching

    private async Task LoadPortsAsync(bool force, bool silent = false)
    {
        if (_portsLoading) return;
        if (_ports != null && !force) return;

        _portsLoading = true;
        if (!silent)
        {
            PortsRefreshButton.IsEnabled = false;
            PortsStatusText.Text = "Loading…";
        }

        try
        {
            var snapshot = await _portsService.FetchAsync();
            _ports = snapshot;
            if (MergeTrackerRunners()) BuildRunnerCards();

            var fresh = ApplyPortsSnapshot(snapshot);
            var signature = $"{snapshot.Updated}|{snapshot.Builds.Count}|{snapshot.Ranked}";

            if (signature != _portsSignature || fresh > 0)
            {
                _portsSignature = signature;
                RenderPorts();
            }
            else
            {
                UpdatePortsHeader();
                RefreshHome();
                RenderHomePorts();
            }

            _watchFailures = 0;
            if (!silent || fresh > 0)
                AppendLog($"[ok] PortsWatching: {snapshot.Ranked} ranked of {snapshot.Builds.Count} builds, updated {snapshot.Updated}.");
        }
        catch (Exception ex)
        {
            PortsStatusText.Text = "Could not load the tracker";
            _watchFailures++;

            // A background check that keeps failing should not flood the console.
            if (!silent || _watchFailures == 1)
                AppendLog("[!!] PortsWatching: " + ex.Message);
        }
        finally
        {
            _portsLoading = false;
            PortsRefreshButton.IsEnabled = true;
        }
    }

    /// <summary>Compares the feed with what was already seen and flags genuinely new builds.</summary>
    private int ApplyPortsSnapshot(PortsSnapshot snapshot)
    {
        var firstLoad = _seenPorts.Count == 0;
        var fresh = snapshot.Builds
            .Where(b => !_seenPorts.Contains(b.Name))
            .ToList();

        var added = false;
        foreach (var build in snapshot.Builds) added |= _seenPorts.Add(build.Name);

        if (added)
        {
            _config.SeenPorts = _seenPorts.ToList();
            _configService.Save(_config);
        }

        // On the very first run everything is new; treat it as the baseline instead.
        if (firstLoad || fresh.Count == 0) return 0;

        foreach (var build in fresh) _newPorts.Add(build.Name);
        _newBadgeCount += fresh.Count;

        var top = fresh.OrderByDescending(b => b.Score).First();
        PortsNewBannerText.Text = fresh.Count == 1
            ? $"{top.Name} just appeared" +
              (top.Scored ? $" at {top.Score:0.0}%" : " and is still being tested") +
              ". It is in the list below."
            : $"{fresh.Count} new builds — the best of them is {top.Name}" +
              (top.Scored ? $" ({top.Score:0.0}%)" : "") +
              ". They are in the list below.";

        PortsNewBanner.Visibility = Visibility.Visible;
        UpdateNavBadge();

        AppendLog($"[new] Portwatch VI: {fresh.Count} new build(s) — {string.Join(", ", fresh.Select(b => b.Name))}");
        return fresh.Count;
    }

    private void UpdatePortsHeader()
    {
        var snapshot = _ports;
        if (snapshot == null) return;

        PortsUpdatedText.Text = "Updated " + snapshot.Updated;
        PortsTotalsText.Text = $"{snapshot.Ranked} ranked · {snapshot.Builds.Count} builds · {snapshot.Testers:N0} testers";
        PortsStatusText.Text = _config.WatchPorts
            ? $"{snapshot.Builds.Count} builds · watching every {WatchMinutes} min"
            : $"{snapshot.Builds.Count} builds · automatic checks off";
    }

    // -------------------------------------------------------- background watch

    private void SetupWatch()
    {
        _watchTimer.Stop();
        UpdateWatchUi();

        if (!_config.WatchPorts)
        {
            UpdatePortsHeader();
            return;
        }

        _watchTimer.Interval = TimeSpan.FromMinutes(WatchMinutes);
        _watchTimer.Start();
        UpdatePortsHeader();
        AppendLog($"[..] Watching Portwatch VI every {WatchMinutes} min.");
    }

    private void WatchTick(object? sender, EventArgs e)
    {
        if (!_config.WatchPorts)
        {
            _watchTimer.Stop();
            return;
        }

        if (_portsLoading) return;
        _ = LoadPortsAsync(force: true, silent: true);
    }

    private void UpdateWatchUi()
    {
        WatchButton.Content = "Watch for new builds: " + (_config.WatchPorts ? "ON" : "OFF");
        WatchNote.Text = _config.WatchPorts
            ? $"Checks the tracker every {WatchMinutes} minutes while Vi Launcher is open. New builds get a badge on the board."
            : "Automatic checks are off. You can still refresh the board yourself.";
    }

    private void UpdateNavBadge()
    {
        // The nav item's content is the icon/label grid: replacing Content with a string here threw the
        // icon and the active marker away, so only the badge itself is toggled.
        NavPortsBadge.Visibility = _newBadgeCount > 0 ? Visibility.Visible : Visibility.Collapsed;
        NavPortsBadgeText.Text = _newBadgeCount > 99 ? "99+" : _newBadgeCount.ToString();
    }

    private void WatchToggle_Click(object sender, RoutedEventArgs e)
    {
        _config.WatchPorts = !_config.WatchPorts;
        _configService.Save(_config);
        SetupWatch();
        AppendLog(_config.WatchPorts
            ? $"[..] Automatic Portwatch checks on, every {WatchMinutes} min."
            : "[..] Automatic Portwatch checks off.");
    }

    private void PortsDismissBanner_Click(object sender, RoutedEventArgs e)
    {
        PortsNewBanner.Visibility = Visibility.Collapsed;
    }

    private void RenderPorts()
    {
        var snapshot = _ports;
        if (snapshot == null) return;

        UpdatePortsHeader();

        _portRows.Clear();
        _portBars.Clear();
        PortsList.Children.Clear();

        foreach (var build in snapshot.Builds)
        {
            var (row, bar) = CreatePortRow(build);
            _portRows[build.Name] = row;
            _portBars[build.Name] = bar;
            PortsList.Children.Add(row);
        }

        // Keep the row the user is looking at when the feed refreshes in the background.
        var previous = _selectedPort?.Name;
        var pick = (previous != null
                       ? snapshot.Builds.FirstOrDefault(b => string.Equals(b.Name, previous, StringComparison.OrdinalIgnoreCase))
                       : null)
                   ?? snapshot.Builds.FirstOrDefault(b =>
                       !string.IsNullOrWhiteSpace(_config.PickedPort) &&
                       string.Equals(b.Name, _config.PickedPort, StringComparison.OrdinalIgnoreCase))
                   ?? snapshot.Builds.FirstOrDefault();

        SelectPort(pick, animate: false);
        RefreshHome();
        RenderHomePorts();
    }

    // ----------------------------------------------------------- home picker

    private void RenderHomePorts()
    {
        HomePortList.Children.Clear();

        var snapshot = _ports;
        if (snapshot == null || snapshot.Builds.Count == 0)
        {
            HomePortList.Children.Add(new TextBlock
            {
                Text = "Waiting for the Portwatch VI feed…",
                FontSize = 11.5,
                Foreground = MutedBrush2,
                Margin = new Thickness(2, 6, 0, 6),
            });
            HomePortsUpdated.Text = "not loaded";
            HomePortChoice.Text = "No port picked yet.";
            HomePortRepo.Text = "";
            HomePortRepoButton.IsEnabled = false;
            return;
        }

        HomePortsUpdated.Text = "Updated " + snapshot.Updated;

        foreach (var build in snapshot.Builds)
            HomePortList.Children.Add(CreateHomePortRow(build));

        var picked = FindPickedPort();

        HomePortChoice.Text = picked == null
            ? "No port picked yet — click one above."
            : $"Your port: {picked.Name}" + (picked.Scored ? $" · {picked.Score:0.0}%" : " · under test");
        HomePortRepo.Text = picked == null || string.IsNullOrWhiteSpace(picked.Repo)
            ? ""
            : "github.com/" + picked.Repo.Trim('/');
        HomePortRepoButton.IsEnabled = picked != null && !string.IsNullOrWhiteSpace(picked.Repo);
    }

    private PortBuild? FindPickedPort() => _ports?.Builds.FirstOrDefault(b =>
        !string.IsNullOrWhiteSpace(_config.PickedPort) &&
        string.Equals(b.Name, _config.PickedPort, StringComparison.OrdinalIgnoreCase));

    private Border CreateHomePortRow(PortBuild build)
    {
        var picked = string.Equals(build.Name, _config.PickedPort, StringComparison.OrdinalIgnoreCase);

        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(26) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(70) });

        var bar = new Border
        {
            Width = 3,
            Height = 18,
            CornerRadius = new CornerRadius(2),
            Background = AccentBrush2,
            Opacity = picked ? 1 : 0,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(bar, 0);
        grid.Children.Add(bar);

        var rank = new TextBlock
        {
            Text = build.Scored ? build.Rank.ToString() : "–",
            FontSize = 11.5,
            FontWeight = FontWeights.SemiBold,
            Foreground = build.Scored && build.Rank == 1 ? GoodBrush2 : MutedBrush2,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(rank, 1);
        grid.Children.Add(rank);

        var nameRow = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        nameRow.Children.Add(new TextBlock
        {
            Text = build.Name,
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis,
        });
        if (build.Scored && build.Rank == 1)
            nameRow.Children.Add(MiniBadge("best", new SolidColorBrush(Color.FromRgb(0x0E, 0x3A, 0x2E)), GoodBrush2));
        if (picked)
            nameRow.Children.Add(MiniBadge("your pick", PickPillBrush, Brushes.White));
        Grid.SetColumn(nameRow, 2);
        grid.Children.Add(nameRow);

        var score = new TextBlock
        {
            Text = build.Scored ? build.Score.ToString("0.0") + "%" : "testing",
            FontSize = 11.5,
            FontWeight = FontWeights.SemiBold,
            Foreground = build.Scored ? Brushes.White : MutedBrush2,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Right,
            Margin = new Thickness(0, 0, 10, 0),
        };
        Grid.SetColumn(score, 3);
        grid.Children.Add(score);

        var row = new Border
        {
            Background = picked ? CardSelectedBrush : Brushes.Transparent,
            BorderBrush = OutlineBrush,
            BorderThickness = new Thickness(0, 0, 0, 1),
            CornerRadius = new CornerRadius(7),
            Padding = new Thickness(8, 6, 2, 6),
            Margin = new Thickness(0, 1, 0, 1),
            Cursor = Cursors.Hand,
            Child = grid,
        };

        AttachHover(row, 3, 0);
        row.MouseLeftButtonUp += (_, _) => ApplyPick(build);
        return row;
    }

    private void ApplyPick(PortBuild build)
    {
        if (string.Equals(_config.PickedPort, build.Name, StringComparison.OrdinalIgnoreCase)) return;

        _config.PickedPort = build.Name;
        _configService.Save(_config);

        AppendLog("[ok] Your port: " + build.Name +
                  (build.Scored ? $" ({build.Score:0.0}% on the board)" : " (still being tested)"));

        RenderPorts();
    }

    private void HomePortsRefresh_Click(object sender, RoutedEventArgs e) => _ = LoadPortsAsync(force: true);

    private void HomePortOpenRepo_Click(object sender, RoutedEventArgs e) => OpenRepo(FindPickedPort());

    private (Border Row, Border Bar) CreatePortRow(PortBuild build)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(10) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(28) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(70) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(94) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(72) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(64) });

        var bar = new Border
        {
            Width = 3,
            Height = 20,
            CornerRadius = new CornerRadius(2),
            Background = AccentBrush2,
            Opacity = 0,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(bar, 0);
        grid.Children.Add(bar);

        var rank = new TextBlock
        {
            Text = build.Scored ? build.Rank.ToString() : "–",
            FontSize = 12,
            FontWeight = FontWeights.SemiBold,
            Foreground = build.Scored && build.Rank == 1 ? GoodBrush2 : MutedBrush2,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(rank, 1);
        grid.Children.Add(rank);

        var namePanel = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 8, 0) };
        var nameRow = new StackPanel { Orientation = Orientation.Horizontal };
        nameRow.Children.Add(new TextBlock
        {
            Text = build.Name,
            FontSize = 13,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis,
        });

        if (build.Scored && build.Rank == 1)
            nameRow.Children.Add(MiniBadge("best", new SolidColorBrush(Color.FromRgb(0x0E, 0x3A, 0x2E)), GoodBrush2));

        var picked = !string.IsNullOrWhiteSpace(_config.PickedPort) &&
                     string.Equals(build.Name, _config.PickedPort, StringComparison.OrdinalIgnoreCase);
        if (picked)
            nameRow.Children.Add(MiniBadge("your pick", PickPillBrush, Brushes.White));

        if (_newPorts.Contains(build.Name))
            nameRow.Children.Add(MiniBadge("new", new SolidColorBrush(Color.FromRgb(0x0E, 0x2F, 0x3A)), CyanBrush2));

        namePanel.Children.Add(nameRow);
        namePanel.Children.Add(new TextBlock
        {
            Text = string.IsNullOrWhiteSpace(build.Repo) ? "repository undisclosed" : build.Repo,
            FontSize = 10.5,
            Foreground = MutedBrush2,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Margin = new Thickness(0, 2, 0, 0),
        });
        Grid.SetColumn(namePanel, 2);
        grid.Children.Add(namePanel);

        var score = new TextBlock
        {
            Text = build.Scored ? build.Score.ToString("0.0") + "%" : "testing",
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            Foreground = build.Scored ? Brushes.White : MutedBrush2,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(score, 3);
        grid.Children.Add(score);

        var milestone = new TextBlock
        {
            Text = string.IsNullOrWhiteSpace(build.Reached)
                ? "—"
                : char.ToUpperInvariant(build.Reached[0]) + build.Reached[1..],
            FontSize = 11.5,
            Foreground = MutedBrush2,
            VerticalAlignment = VerticalAlignment.Center,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        Grid.SetColumn(milestone, 4);
        grid.Children.Add(milestone);

        var testers = new TextBlock
        {
            Text = build.Testers == 1 ? "1 tester" : $"{build.Testers} testers",
            FontSize = 11.5,
            Foreground = MutedBrush2,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Right,
        };
        Grid.SetColumn(testers, 5);
        grid.Children.Add(testers);

        var fps = new TextBlock
        {
            Text = build.Fps > 0 ? build.Fps.ToString("0.0") + " fps" : "—",
            FontSize = 11.5,
            Foreground = MutedBrush2,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Right,
            Margin = new Thickness(0, 0, 10, 0),
        };
        Grid.SetColumn(fps, 6);
        grid.Children.Add(fps);

        var row = new Border
        {
            Background = Brushes.Transparent,
            BorderBrush = OutlineBrush,
            BorderThickness = new Thickness(0, 0, 0, 1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(8, 9, 4, 9),
            Margin = new Thickness(0, 1, 0, 1),
            Cursor = Cursors.Hand,
            Child = grid,
        };

        AttachHover(row, 4, 0);
        row.MouseLeftButtonUp += (_, _) => SelectPort(build, animate: true);
        return (row, bar);
    }

    private static Border MiniBadge(string label, Brush background, Brush foreground) => new()
    {
        Background = background,
        CornerRadius = new CornerRadius(999),
        Padding = new Thickness(7, 2, 7, 2),
        Margin = new Thickness(8, 0, 0, 0),
        VerticalAlignment = VerticalAlignment.Center,
        Child = new TextBlock { Text = label, FontSize = 10, Foreground = foreground },
    };

    private void SelectPort(PortBuild? build, bool animate)
    {
        _selectedPort = build;

        foreach (var (name, row) in _portRows)
        {
            var on = build != null && name == build.Name;
            row.Background = on ? CardSelectedBrush : Brushes.Transparent;
            row.BorderBrush = on ? AccentBrush2 : OutlineBrush;
            if (_portBars.TryGetValue(name, out var bar)) bar.Opacity = on ? 1 : 0;
        }

        if (build == null)
        {
            PortDetailName.Text = "—";
            PortDetailScore.Text = "—";
            PortDetailRank.Text = "";
            PortDetailRepo.Text = "";
            PortDetailStatus.Text = "No builds loaded yet.";
            PortStatReached.Text = PortStatTesters.Text = PortStatReports.Text = PortStatFps.Text = "—";
            SetPill(PortDetailPill, PortDetailScore, "—", PillIdleBrush, MutedBrush2);
            PortPickButton.IsEnabled = false;
            PortRepoButton.IsEnabled = false;
            PortCopyButton.IsEnabled = false;
            return;
        }

        var picked = !string.IsNullOrWhiteSpace(_config.PickedPort) &&
                     string.Equals(build.Name, _config.PickedPort, StringComparison.OrdinalIgnoreCase);
        var best = build.Scored && build.Rank == 1;

        PortDetailName.Text = build.Name;
        SetPill(PortDetailPill, PortDetailScore,
            build.Scored ? build.Score.ToString("0.0") + "%" : "unranked",
            best ? new SolidColorBrush(Color.FromRgb(0x0E, 0x3A, 0x2E)) : picked ? PickPillBrush : PillIdleBrush,
            best ? GoodBrush2 : picked ? Brushes.White : MutedBrush2);

        PortDetailRank.Text = build.Scored ? $"#{build.Rank} on the board" : "still being tested";
        PortDetailRepo.Text = string.IsNullOrWhiteSpace(build.Repo)
            ? "repository undisclosed"
            : "github.com/" + build.Repo.Trim('/');
        PortDetailStatus.Text = string.IsNullOrWhiteSpace(build.Status)
            ? ""
            : char.ToUpperInvariant(build.Status[0]) + build.Status[1..];

        PortStatReached.Text = string.IsNullOrWhiteSpace(build.Reached)
            ? "—"
            : char.ToUpperInvariant(build.Reached[0]) + build.Reached[1..];
        PortStatTesters.Text = build.Testers.ToString("N0");
        PortStatReports.Text = build.Reports.ToString("N0");
        PortStatFps.Text = build.Fps > 0 ? build.Fps.ToString("0.0") : "—";

        PortPickButton.Content = picked ? "Your pick ✓" : "Set as my pick";
        PortPickButton.IsEnabled = !picked;
        PortRepoButton.IsEnabled = !string.IsNullOrWhiteSpace(build.Repo);
        PortCopyButton.IsEnabled = !string.IsNullOrWhiteSpace(build.Repo);

        if (animate) AnimateIn(PortDetailPanel, 10);
    }

    private void PortPick_Click(object sender, RoutedEventArgs e)
    {
        var build = _selectedPort;
        if (build == null) return;
        ApplyPick(build);
    }

    private void PortOpenRepo_Click(object sender, RoutedEventArgs e) => OpenRepo(_selectedPort);

    private void OpenRepo(PortBuild? build)
    {
        var repo = build?.Repo.Trim().Trim('/') ?? "";
        if (string.IsNullOrWhiteSpace(repo)) return;

        var url = repo.StartsWith("http", StringComparison.OrdinalIgnoreCase)
            ? repo
            : "https://github.com/" + repo;

        try
        {
            Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            AppendLog("[!!] " + ex.Message);
        }
    }

    private void PortCopyRepo_Click(object sender, RoutedEventArgs e)
    {
        var repo = _selectedPort?.Repo.Trim().Trim('/') ?? "";
        if (string.IsNullOrWhiteSpace(repo)) return;

        var url = repo.StartsWith("http", StringComparison.OrdinalIgnoreCase)
            ? repo
            : "https://github.com/" + repo;

        try
        {
            Clipboard.SetText(url);
            AppendLog("[..] Copied " + url);
        }
        catch (Exception ex)
        {
            AppendLog("[!!] Clipboard: " + ex.Message);
        }
    }

    private void PortsRefresh_Click(object sender, RoutedEventArgs e) => _ = LoadPortsAsync(force: true);

    private void PortsOpen_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            Process.Start(new ProcessStartInfo("https://portwatch-vi.xyz/") { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            AppendLog("[!!] " + ex.Message);
        }
    }

    // ------------------------------------------------------------------ log

    private void AppendLog(string line)
    {
        AppLog.Write(line);

        lock (_pendingLog)
        {
            _pendingLog.Enqueue(line);
            if (_logFlushQueued) return;
            _logFlushQueued = true;
        }

        if (Dispatcher.HasShutdownStarted) return;

        try
        {
            Dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(FlushLog));
        }
        catch (InvalidOperationException)
        {
            lock (_pendingLog) _logFlushQueued = false;
        }
    }

    /// <summary>
    /// Paints everything buffered in a single pass. A build emits thousands of lines, and doing
    /// one layout pass per line (plus a full TextBox.Text copy just to measure its length, and one
    /// append per line) made the window crawl while a runner built.
    /// </summary>
    private void FlushLog()
    {
        var batch = new StringBuilder();
        lock (_pendingLog)
        {
            if (_pendingLog.Count == 0)
            {
                _logFlushQueued = false;
                return;
            }

            while (_pendingLog.Count > 0) batch.AppendLine(_pendingLog.Dequeue());
            _logFlushQueued = false;
        }

        if (_logChars > 250_000)
        {
            LogBox.Clear();
            _logChars = 0;
        }

        var text = batch.ToString();
        LogBox.AppendText(text);
        _logChars += text.Length;
        LogBox.ScrollToEnd();
    }

    private void LogClear_Click(object sender, RoutedEventArgs e)
    {
        lock (_pendingLog) _pendingLog.Clear();
        LogBox.Clear();
        _logChars = 0;
    }

    private void LogCopy_Click(object sender, RoutedEventArgs e)
    {
        try { Clipboard.SetText(LogBox.Text); }
        catch { /* clipboard busy */ }
    }
}
