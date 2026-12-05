using System.IO;

namespace ViWallncher.Services;

public static class AppLog
{
    private static readonly object Gate = new();

    public static void Write(string line)
    {
        try
        {
            Paths.EnsureRoot();
            lock (Gate)
            {
                File.AppendAllText(Paths.LogFile, line + Environment.NewLine);
            }
        }
        catch
        {
            // Logging must never break the launcher.
        }
    }
}
