using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace ViLauncher.Services;

/// <summary>The identity Windows Installer records inside an .msi package.</summary>
public sealed record MsiPackageInfo(
    string? ProductName, string? ProductCode, string? UpgradeCode, string? ProductVersion)
{
    /// <summary>The package version as a comparable three-part version, or null.</summary>
    public Version? Version
    {
        get
        {
            if (string.IsNullOrWhiteSpace(ProductVersion)) return null;

            var text = ProductVersion.Trim();
            var cut = text.IndexOfAny(new[] { '-', '+' });
            if (cut >= 0) text = text[..cut];
            if (!Version.TryParse(text, out var version)) return null;

            return new Version(version.Major, version.Minor, Math.Max(version.Build, 0));
        }
    }
}

/// <summary>
/// Reads an MSI's Property table through msi.dll. The updater uses this before handing a downloaded
/// file to msiexec: an HTML error page or a truncated download is not a compound document, and a real
/// package that belongs to another product (or another version) is refused as well.
/// </summary>
public static class MsiPackage
{
    private const uint ErrorSuccess = 0;

    /// <summary>The package identity, or null when the file is not a readable Windows Installer package.</summary>
    public static MsiPackageInfo? Read(string path)
    {
        try
        {
            if (!File.Exists(path)) return null;
            if (!HasCompoundFileSignature(path)) return null;

            IntPtr database = IntPtr.Zero;
            try
            {
                if (MsiOpenDatabaseW(path, IntPtr.Zero, out database) != ErrorSuccess || database == IntPtr.Zero)
                    return null;

                return new MsiPackageInfo(
                    ReadProperty(database, "ProductName"),
                    ReadProperty(database, "ProductCode"),
                    ReadProperty(database, "UpgradeCode"),
                    ReadProperty(database, "ProductVersion"));
            }
            finally
            {
                if (database != IntPtr.Zero) MsiCloseHandle(database);
            }
        }
        catch (DllNotFoundException)
        {
            return null;
        }
        catch (EntryPointNotFoundException)
        {
            return null;
        }
        catch (Exception ex)
        {
            AppLog.Write("[..] MSI read: " + ex.Message);
            return null;
        }
    }

    /// <summary>An .msi is an OLE compound document; anything else is not a package at all.</summary>
    private static bool HasCompoundFileSignature(string path)
    {
        try
        {
            using var stream = File.OpenRead(path);
            var header = new byte[8];
            if (stream.Read(header, 0, header.Length) < header.Length) return false;

            return header[0] == 0xD0 && header[1] == 0xCF && header[2] == 0x11 && header[3] == 0xE0 &&
                   header[4] == 0xA1 && header[5] == 0xB1 && header[6] == 0x1A && header[7] == 0xE1;
        }
        catch
        {
            return false;
        }
    }

    private static string? ReadProperty(IntPtr database, string name)
    {
        IntPtr view = IntPtr.Zero;
        IntPtr record = IntPtr.Zero;

        try
        {
            // The name is one of our own constants, never user input.
            var query = $"SELECT `Value` FROM `Property` WHERE `Property`='{name}'";
            if (MsiDatabaseOpenViewW(database, query, out view) != ErrorSuccess) return null;
            if (MsiViewExecute(view, IntPtr.Zero) != ErrorSuccess) return null;
            if (MsiViewFetch(view, out record) != ErrorSuccess) return null;

            uint length = 512;
            var buffer = new StringBuilder((int)length);
            if (MsiRecordGetStringW(record, 1, buffer, ref length) != ErrorSuccess) return null;

            var value = buffer.ToString().Trim();
            return value.Length == 0 ? null : value;
        }
        finally
        {
            if (record != IntPtr.Zero) MsiCloseHandle(record);
            if (view != IntPtr.Zero) MsiCloseHandle(view);
        }
    }

    // MSIDBOPEN_READONLY is a null persist pointer.

    [DllImport("msi.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern uint MsiOpenDatabaseW(string path, IntPtr persist, out IntPtr database);

    [DllImport("msi.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern uint MsiDatabaseOpenViewW(IntPtr database, string query, out IntPtr view);

    [DllImport("msi.dll", ExactSpelling = true)]
    private static extern uint MsiViewExecute(IntPtr view, IntPtr record);

    [DllImport("msi.dll", ExactSpelling = true)]
    private static extern uint MsiViewFetch(IntPtr view, out IntPtr record);

    [DllImport("msi.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern uint MsiRecordGetStringW(IntPtr record, int field, StringBuilder value, ref uint length);

    [DllImport("msi.dll", ExactSpelling = true)]
    private static extern uint MsiCloseHandle(IntPtr handle);
}
