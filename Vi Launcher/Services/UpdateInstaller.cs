using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Security.Principal;
using System.Text.Json;

namespace ViLauncher.Services;

/// <summary>What the elevated helper recorded after msiexec finished.</summary>
public sealed record UpdateResult(
    bool Success,
    int ExitCode,
    string? Message,
    string? PreviousVersion,
    string? InstalledVersion,
    DateTimeOffset? CompletedUtc,
    string? MsiLogPath);

/// <summary>
/// Owns the elevated helper that runs after the launcher exits. The helper waits for this process,
/// waits for any other Windows Installer operation, runs msiexec, records the real exit code and the
/// version that ended up installed, and restarts the launcher. The launcher reads that record on its
/// next start, so a failed upgrade is reported as a failure instead of being guessed at.
/// </summary>
public static class UpdateInstaller
{
    public static string Folder => Path.Combine(Paths.Root, "updates");
    public static string ResultFile => Path.Combine(Folder, "last-update.json");
    public static string LogFile => Path.Combine(Folder, "update.log");
    public static string MsiLogFile => Path.Combine(Folder, "msi-install.log");

    /// <summary>
    /// True when Windows Installer already has an operation running. The MSI service holds the
    /// Global\_MSIExecute mutex for the duration of an install, uninstall or repair.
    /// </summary>
    public static bool IsWindowsInstallerBusy()
    {
        try
        {
            using var mutex = Mutex.OpenExisting(@"Global\_MSIExecute");
            return true;
        }
        catch (WaitHandleCannotBeOpenedException)
        {
            return false;
        }
        catch (UnauthorizedAccessException)
        {
            // Owned by another account's installer: treat it as busy rather than racing it.
            return true;
        }
        catch (Exception ex)
        {
            AppLog.Write("[..] install mutex check: " + ex.Message);
            return false;
        }
    }

    /// <summary>
    /// Writes and starts the helper. It is elevated once (per-machine MSI), waits for this launcher to
    /// close, then installs. Throws when the user declines the elevation prompt, in which case nothing
    /// has been installed and the launcher keeps running.
    /// </summary>
    public static void Start(string msiPath, Version targetVersion, string launcherExe, Version? previous)
    {
        Directory.CreateDirectory(Folder);

        // A result left by an earlier run has already been reported, or belongs to an abandoned attempt.
        try { if (File.Exists(ResultFile)) File.Delete(ResultFile); } catch { }

        var script = Path.Combine(Folder, $"apply-update-{targetVersion.ToString(3)}.ps1");
        File.WriteAllText(script, BuildScript(msiPath, targetVersion, launcherExe, previous));

        var startInfo = new ProcessStartInfo
        {
            FileName = "powershell.exe",
            Arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"" + script + "\"",
            UseShellExecute = true,
            WindowStyle = ProcessWindowStyle.Hidden,
            WorkingDirectory = Folder,
        };

        // Already elevated (an administrator started the launcher): go straight to the helper. Asking
        // for elevation again from an elevated process fails on some setups instead of being a no-op.
        if (!IsElevated()) startInfo.Verb = "runas";

        try
        {
            Process.Start(startInfo);
        }
        catch (Win32Exception ex) when (ex.NativeErrorCode == 1223)
        {
            throw new UpdateException("Administrator rights were declined, so the update was not installed.");
        }
        catch (Win32Exception ex)
        {
            throw new UpdateException("The update could not start: " + ex.Message, ex);
        }
    }

    private static bool IsElevated()
    {
        try
        {
            using var identity = WindowsIdentity.GetCurrent();
            return new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator);
        }
        catch
        {
            return false;
        }
    }

    /// <summary>Reads and consumes the helper's result, so it is reported exactly once.</summary>
    public static UpdateResult? TakeResult()
    {
        try
        {
            if (!File.Exists(ResultFile)) return null;

            var json = File.ReadAllText(ResultFile);
            File.Delete(ResultFile);

            return JsonSerializer.Deserialize<UpdateResult>(json, new JsonSerializerOptions
            {
                PropertyNameCaseInsensitive = true,
            });
        }
        catch (Exception ex)
        {
            AppLog.Write("[..] update result: " + ex.Message);
            return null;
        }
    }

    private static string BuildScript(string msiPath, Version targetVersion, string launcherExe, Version? previous)
    {
        // Single-quoted PowerShell strings: a path with an apostrophe would otherwise end the literal.
        static string Ps(string value) => value.Replace("'", "''");

        return ScriptTemplate
            .Replace("@@MSI@@", Ps(Path.GetFullPath(msiPath)))
            .Replace("@@PID@@", Environment.ProcessId.ToString())
            .Replace("@@EXE@@", Ps(Path.GetFullPath(launcherExe)))
            .Replace("@@PRODUCT@@", Ps(InstalledPackageInfo.ProductName))
            .Replace("@@EXPECTED@@", Ps(targetVersion.ToString(3)))
            .Replace("@@PREVIOUS@@", Ps(previous?.ToString(3) ?? ""))
            .Replace("@@RESULT@@", Ps(ResultFile))
            .Replace("@@SELFLOG@@", Ps(LogFile))
            .Replace("@@MSILOG@@", Ps(MsiLogFile))
            .Replace("@@UPDATES@@", Ps(Folder));
    }

    /// <summary>
    /// The helper script. It is deliberately dumb and defensive: verify inputs, wait, run msiexec once,
    /// record what really happened, then restart the app through the shell so it is not left elevated.
    /// </summary>
    private const string ScriptTemplate = """
# Vi Launcher update helper. Written by the launcher, runs once and elevated, then removes itself.
$ErrorActionPreference = 'Stop'

$msi         = '@@MSI@@'
$launcherPid = @@PID@@
$exePath     = '@@EXE@@'
$product     = '@@PRODUCT@@'
$expected    = '@@EXPECTED@@'
$previous    = '@@PREVIOUS@@'
$resultFile  = '@@RESULT@@'
$selfLog     = '@@SELFLOG@@'
$msiLog      = '@@MSILOG@@'
$updates     = '@@UPDATES@@'

function Write-Log([string]$text) {
    $stamp = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    try { Add-Content -LiteralPath $selfLog -Value ("$stamp  $text") -Encoding UTF8 } catch { }
}

function Version-Key([string]$value) {
    if (-not $value) { return '' }
    try {
        $v = [version]$value
        $build = 0
        if ($v.Build -ge 0) { $build = $v.Build }
        return ('{0}.{1}.{2}' -f $v.Major, $v.Minor, $build)
    } catch {
        return ([string]$value).Trim()
    }
}

function Get-InstalledVersion {
    foreach ($viewName in @('Registry64', 'Registry32')) {
        $base = $null
        $uninstall = $null
        try {
            $view = [Microsoft.Win32.RegistryView]::$viewName
            $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine, $view)
            $uninstall = $base.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall')
            if ($null -eq $uninstall) { continue }

            foreach ($name in $uninstall.GetSubKeyNames()) {
                $key = $uninstall.OpenSubKey($name)
                if ($null -eq $key) { continue }
                try {
                    if ([string]$key.GetValue('DisplayName') -eq $product) {
                        $value = [string]$key.GetValue('DisplayVersion')
                        if ($value) { return $value.Trim() }
                    }
                } finally { $key.Dispose() }
            }
        } catch { } finally {
            if ($null -ne $uninstall) { $uninstall.Dispose() }
            if ($null -ne $base) { $base.Dispose() }
        }
    }

    if (Test-Path -LiteralPath $exePath) {
        try {
            $file = Get-Item -LiteralPath $exePath
            $value = [string]$file.VersionInfo.ProductVersion
            if ($value) {
                # The .NET SDK appends "+<commit>" to the informational version; MSI compares 1.5.0.
                $clean = ($value.Trim() -split '[+-]')[0]
                if ($clean) { return $clean }
            }
        } catch { }
    }

    return ''
}

function Save-Result([bool]$ok, [int]$code, [string]$message) {
    $data = [ordered]@{
        Success          = $ok
        ExitCode         = $code
        Message          = $message
        PreviousVersion  = $previous
        InstalledVersion = (Get-InstalledVersion)
        CompletedUtc     = (Get-Date).ToUniversalTime().ToString('o')
        MsiLogPath       = $msiLog
    }
    try { $data | ConvertTo-Json | Set-Content -LiteralPath $resultFile -Encoding UTF8 } catch { }
}

function Test-InstallerBusy {
    try {
        $mutex = [System.Threading.Mutex]::OpenExisting('Global\_MSIExecute')
        $mutex.Dispose()
        return $true
    } catch [System.Threading.WaitHandleCannotBeOpenedException] {
        return $false
    } catch {
        return $true
    }
}

try {
    Write-Log "Update to $expected requested (installed: $previous)."

    if (-not (Test-Path -LiteralPath $msi)) {
        Save-Result $false 1603 'The downloaded installer is missing, so nothing was installed.'
        exit 1603
    }

    # Wait for the launcher that started this helper to exit: Windows cannot replace a running exe.
    $deadline = (Get-Date).AddSeconds(120)
    while ((Get-Date) -lt $deadline) {
        if ($null -eq (Get-Process -Id $launcherPid -ErrorAction SilentlyContinue)) { break }
        Start-Sleep -Milliseconds 300
    }

    if ($null -ne (Get-Process -Id $launcherPid -ErrorAction SilentlyContinue)) {
        Write-Log 'Vi Launcher did not close in time.'
        Save-Result $false 1601 'Vi Launcher did not close, so the update was not started. Close it and try again.'
        exit 1601
    }

    # Never start a second Windows Installer operation.
    $waited = 0
    while ((Test-InstallerBusy) -and $waited -lt 120) {
        if ($waited -eq 0) {
            Write-Log 'Another Windows Installer operation is running; waiting for it to finish.'
        }
        Start-Sleep -Seconds 2
        $waited += 2
    }

    if (Test-InstallerBusy) {
        Save-Result $false 1618 'Another installation is still running, so the update was not started.'
        exit 1618
    }

    Write-Log 'Installing update...'
    Write-Log "  msiexec /i `"$msi`" /passive /norestart /l*v `"$msiLog`""

    # /passive shows Windows Installer's own progress; /norestart leaves rebooting to the user.
    $installer = Start-Process -FilePath 'msiexec.exe' `
        -ArgumentList @('/i', ('"' + $msi + '"'), '/passive', '/norestart', '/l*v', ('"' + $msiLog + '"')) `
        -Wait -PassThru

    $code = [int]$installer.ExitCode
    Write-Log 'Finalizing installation...'
    Write-Log "Windows Installer finished with exit code $code."

    $installed = Get-InstalledVersion
    $succeeded = ($code -eq 0 -or $code -eq 3010 -or $code -eq 1641)

    if (-not $succeeded) {
        $message = switch ($code) {
            1602 { 'The installation was cancelled.' }
            1603 { 'Windows Installer could not complete the installation.' }
            1618 { 'Another installation was running, so the update was not applied.' }
            1625 { 'System policy blocked the installation.' }
            1633 { 'This installer does not support this processor architecture.' }
            default { "Windows Installer failed with exit code $code." }
        }
        $still = 'unknown'
        if ($installed) { $still = $installed }
        Write-Log "Update failed: $message Installed version is still $still."
        Save-Result $false $code $message
        exit $code
    }

    if ((Version-Key $installed) -ne (Version-Key $expected)) {
        $message = "Windows Installer finished, but the installed version is $installed instead of $expected."
        Write-Log $message
        Save-Result $false 1603 $message
        exit 1603
    }

    Write-Log "Vi Launcher $installed is installed. Removing the downloaded installer."

    # Only a verified success deletes the installer; a failed attempt keeps it for a retry.
    try { Remove-Item -LiteralPath $msi -Force -ErrorAction SilentlyContinue } catch { }
    try { Remove-Item -LiteralPath ($msi + '.part') -Force -ErrorAction SilentlyContinue } catch { }
    try {
        Get-ChildItem -LiteralPath $updates -Filter '*.msi' -File -ErrorAction SilentlyContinue |
            Remove-Item -Force -ErrorAction SilentlyContinue
    } catch { }

    Save-Result $true $code "Vi Launcher $installed is installed."

    # Restart through the shell: explorer hands the request to the signed-in user, so the new launcher
    # does not inherit this helper's administrator token.
    Write-Log 'Restarting launcher...'
    $launched = $false
    if (Test-Path -LiteralPath $exePath) {
        try {
            Start-Process -FilePath 'explorer.exe' -ArgumentList ('"' + $exePath + '"')
            Start-Sleep -Seconds 2

            $processName = [System.IO.Path]::GetFileNameWithoutExtension($exePath)
            if ($null -eq (Get-Process -Name $processName -ErrorAction SilentlyContinue)) {
                Start-Process -FilePath $exePath -WorkingDirectory (Split-Path -Parent $exePath)
            }

            $launched = $true
            Write-Log "Restarted Vi Launcher from $exePath."
        } catch {
            Write-Log "Restart failed: $($_.Exception.Message)"
        }
    }

    if (-not $launched) {
        Write-Log 'Vi Launcher could not be restarted automatically; the user can open it from the Start Menu.'
        Save-Result $true $code "Vi Launcher $installed is installed, but it could not be reopened automatically. Start it from the Start Menu."
    }
} catch {
    Write-Log "Update helper failed: $($_.Exception.Message)"
    Save-Result $false 1603 ('The update helper failed: ' + $_.Exception.Message)
} finally {
    try { Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue } catch { }
}
""";
}
