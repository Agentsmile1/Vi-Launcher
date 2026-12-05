using System.ComponentModel;
using System.Diagnostics;

namespace ViWallncher.Services;

public static class ProcessRunner
{
    /// <summary>
    /// Runs a process, forwarding stdout/stderr lines to <paramref name="log"/>.
    /// Returns the exit code, or -1 when the process could not be started.
    /// </summary>
    public static async Task<int> RunAsync(
        string fileName,
        string arguments,
        string? workingDirectory,
        Action<string> log,
        CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();

        var psi = new ProcessStartInfo(fileName, arguments)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };

        if (!string.IsNullOrWhiteSpace(workingDirectory))
            psi.WorkingDirectory = workingDirectory;

        try
        {
            using var process = new Process { StartInfo = psi, EnableRaisingEvents = true };
            var exit = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);

            process.OutputDataReceived += (_, e) => { if (e.Data != null) log(e.Data); };
            process.ErrorDataReceived += (_, e) => { if (e.Data != null) log(e.Data); };
            process.Exited += (_, _) => exit.TrySetResult(process.ExitCode);

            if (!process.Start())
            {
                log($"[!!] Could not start {fileName}.");
                return -1;
            }

            process.BeginOutputReadLine();
            process.BeginErrorReadLine();

            using var registration = ct.Register(() =>
            {
                try { process.Kill(entireProcessTree: true); }
                catch { /* already gone */ }
            });

            var code = await exit.Task;

            // Flush any buffered output before returning.
            process.WaitForExit();
            ct.ThrowIfCancellationRequested();
            return code;
        }
        catch (Win32Exception)
        {
            log($"[!!] {fileName} is not installed or not on PATH.");
            return -1;
        }
    }
}
