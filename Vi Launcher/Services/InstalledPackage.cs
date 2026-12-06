using Microsoft.Win32;

namespace ViLauncher.Services;

/// <summary>What Windows Installer says is installed, which is the record the MSI major upgrade keys on.</summary>
public sealed record InstalledPackage(Version? Version, string? InstallFolder, string? ProductCode)
{
    public bool IsInstalled => Version != null;
}

/// <summary>
/// Reads the Add/Remove Programs entry the MSI writes, instead of trusting the file we happen to be
/// running. The updater compares a GitHub release against this version, so an upgrade is offered only
/// when Windows Installer would actually perform one.
/// </summary>
public static class InstalledPackageInfo
{
    public const string ProductName = "Vi Launcher";

    public static InstalledPackage Read()
    {
        foreach (var view in new[] { RegistryView.Registry64, RegistryView.Registry32 })
        {
            try
            {
                using var baseKey = RegistryKey.OpenBaseKey(RegistryHive.LocalMachine, view);
                using var uninstall = baseKey.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall");
                if (uninstall == null) continue;

                foreach (var keyName in uninstall.GetSubKeyNames())
                {
                    using var key = uninstall.OpenSubKey(keyName);
                    if (key == null) continue;

                    if (!string.Equals(key.GetValue("DisplayName") as string, ProductName,
                            StringComparison.OrdinalIgnoreCase))
                        continue;

                    var version = Parse(key.GetValue("DisplayVersion") as string)
                                  ?? Parse(key.GetValue("Version") as string);

                    var folder = (key.GetValue("InstallLocation") as string)?.Trim().Trim('"');
                    if (string.IsNullOrWhiteSpace(folder)) folder = null;

                    return new InstalledPackage(version, folder, keyName);
                }
            }
            catch (Exception ex)
            {
                AppLog.Write("[..] installed copy lookup: " + ex.Message);
            }
        }

        return new InstalledPackage(null, null, null);
    }

    private static Version? Parse(string? text)
    {
        if (string.IsNullOrWhiteSpace(text)) return null;

        var value = text.Trim();
        var cut = value.IndexOfAny(new[] { '-', '+' });
        if (cut >= 0) value = value[..cut];
        if (!Version.TryParse(value, out var version)) return null;

        return new Version(version.Major, version.Minor, Math.Max(version.Build, 0));
    }
}
