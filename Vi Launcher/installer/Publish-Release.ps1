<#
  Builds and publishes a Vi Launcher release whose setup.exe the updater can install.

  Run from the project folder ("Vi Launcher"):

      .\installer\Publish-Release.ps1              # build, checksum, create the GitHub release
      .\installer\Publish-Release.ps1 -Draft       # create it as a draft first
      .\installer\Publish-Release.ps1 -SkipUpload  # build the setup.exe and .sha256 only

      .\installer\Publish-Release.ps1 -Iscc 'C:\Program Files (x86)\Inno Setup 6\ISCC.exe'
                                                 # use an Inno Setup that is already installed

  Needs the Rust toolchain (cargo), the Inno Setup compiler at .tools\InnoSetup6\ISCC.exe
  (installed there automatically when missing), and a signed-in GitHub CLI (`gh`).
#>
param(
    [string]$Version,
    [string]$Iscc,
    [switch]$Draft,
    [switch]$SkipUpload
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
Push-Location $project

try {
    # vi-launcher-rs\Cargo.toml is the single source of truth: the Rust build embeds it as the
    # exe's file version and as the version the app reports.
    $cargoToml = Join-Path (Split-Path -Parent $project) 'vi-launcher-rs\Cargo.toml'
    $cargoVersion = (Select-String -LiteralPath $cargoToml -Pattern '^version\s*=\s*"([^"]+)"' |
        Select-Object -First 1).Matches[0].Groups[1].Value
    if (-not $Version) { $Version = $cargoVersion }
    if ($Version -ne $cargoVersion) {
        throw "Version $Version does not match vi-launcher-rs\Cargo.toml ($cargoVersion)."
    }

    [xml]$csproj = Get-Content -LiteralPath (Join-Path $project 'ViLauncher.csproj')
    $csprojVersion = ($csproj.Project.PropertyGroup.Version | Where-Object { $_ } | Select-Object -First 1)
    if ($csprojVersion -ne $Version) {
        Write-Warning "ViLauncher.csproj says $csprojVersion but Cargo.toml says $Version; the release uses $Version."
    }

    if ($Version -notmatch '^\d+\.\d+\.\d+$') {
        throw "Version must be major.minor.build (got '$Version')."
    }

    Write-Host "Publishing Vi Launcher $Version"

    # 2.0.0 and newer ship the Rust build from vi-launcher-rs instead of the .NET app.
    $rust = Join-Path (Split-Path -Parent $project) 'vi-launcher-rs'
    Push-Location $rust
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed.' }
    } finally {
        Pop-Location
    }

    # The app reports CARGO_PKG_VERSION, so config.rs must not pin the number again.
    $configRs = Join-Path $rust 'src\config.rs'
    if (-not (Select-String -LiteralPath $configRs -Pattern 'pub const VERSION: &str = env!\("CARGO_PKG_VERSION"\);' -Quiet)) {
        throw 'vi-launcher-rs\src\config.rs must derive VERSION from CARGO_PKG_VERSION.'
    }

    # The setup takes publish\ViLauncher.exe and publish\Data\runners.json, so build that layout fresh.
    $publishDir = Join-Path $project 'publish'
    if (Test-Path -LiteralPath $publishDir) { Remove-Item -LiteralPath $publishDir -Recurse -Force }
    New-Item -ItemType Directory -Path (Join-Path $publishDir 'Data') -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $rust 'target\release\ViLauncher.exe') -Destination $publishDir
    Copy-Item -LiteralPath (Join-Path $project 'Data\runners.json') -Destination (Join-Path $publishDir 'Data')

    # -Iscc uses a compiler that is already on the machine (CI installs Inno Setup itself); without it
    # the script keeps a portable copy in .tools, so a normal run never installs anything system-wide.
    if ($Iscc) {
        $iscc = $Iscc
        if (-not (Test-Path -LiteralPath $iscc)) { throw "No Inno Setup compiler at $iscc." }
    } else {
        $iscc = Join-Path $project '.tools\InnoSetup6\ISCC.exe'
        if (-not (Test-Path -LiteralPath $iscc)) {
            Write-Host 'Inno Setup is not in .tools; installing it there without touching the system.'
            $downloaded = Join-Path $env:TEMP 'innosetup-portable.exe'
            Invoke-WebRequest -Uri 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_3/innosetup-6.7.3.exe' -OutFile $downloaded
            Start-Process -FilePath $downloaded -Wait -ArgumentList @(
                '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/PORTABLE=1',
                "/DIR=$(Join-Path $project '.tools\InnoSetup6')"
            )
            if (-not (Test-Path -LiteralPath $iscc)) { throw 'Inno Setup could not be installed.' }
        }
    }

    New-Item -ItemType Directory -Path (Join-Path $project 'dist') -Force | Out-Null

    $setup = Join-Path $project "dist\ViLauncher-$Version-setup.exe"
    if (Test-Path -LiteralPath $setup) { Remove-Item -LiteralPath $setup -Force }

    & $iscc "/DMyAppVersion=$Version" (Join-Path $project 'installer\ViLauncher.iss')
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $setup)) { throw 'The setup.exe was not built.' }

    $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    $checksumPath = "$setup.sha256"
    Set-Content -LiteralPath $checksumPath -Value "$hash  ViLauncher-$Version-setup.exe" -Encoding ASCII

    Write-Host "Setup:   $setup ($([math]::Round((Get-Item -LiteralPath $setup).Length / 1MB, 1)) MB)"
    Write-Host "SHA-256: $hash"

    if ($SkipUpload) { return }

    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
        throw 'GitHub CLI (gh) is not installed. The setup.exe and .sha256 are in dist\; create the release by hand.'
    }

    $tag = "v$Version"
    gh release view $tag --json tagName 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) {
        throw "Release $tag already exists. Bump the version instead of reusing it."
    }

    $arguments = @(
        'release', 'create', $tag, $setup, $checksumPath,
        '--title', "Vi Launcher $Version",
        '--generate-notes', '--latest'
    )
    if ($Draft) { $arguments += '--draft' }

    gh @arguments
    if ($LASTEXITCODE -ne 0) { throw 'gh release create failed.' }

    Write-Host "Published $tag. Installed copies will offer it on their next update check."
} finally {
    Pop-Location
}
