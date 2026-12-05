using System.IO;

namespace ViWallncher.Services;

public static class AppLog
{
    private static readonly object Gate = new();
    private static StreamWriter? _writer;

    public static void Write(string line)
    {
        try
        {
            lock (Gate)
            {
                _writer ??= OpenWriter();
                _writer.WriteLine(line);
            }
        }
        catch
        {
            // Logging must never break the launcher.
            lock (Gate) CloseWriter();
        }
    }

    /// <summary>
    /// Keeps one writer open instead of reopening (and recreating the folders for) the log file
    /// on every line: a build streams thousands of lines, where open/close pairs were pure overhead.
    /// </summary>
    private static StreamWriter OpenWriter()
    {
        Paths.EnsureRoot();
        var stream = new FileStream(
            Paths.LogFile, FileMode.Append, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete);
        return new StreamWriter(stream) { AutoFlush = true };
    }

    private static void CloseWriter()
    {
        try { _writer?.Dispose(); }
        catch { /* nothing left to save */ }
        _writer = null;
    }
}
