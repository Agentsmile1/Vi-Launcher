<#
  Builds and publishes a Vi Launcher release that the automatic updater can install.

  Run from the project folder ("Vi Launcher"):

      .\installer\Publish-Release.ps1              # build, checksum, create the GitHub release
      .\installer\Publish-Release.ps1 -Draft       # create it as a draft first
      .\installer\Publish-Release.ps1 -SkipUpload  # build the MSI and .sha256 only

  Needs the .NET 8 SDK, the WiX CLI at .tools\wix.exe, and a signed-in GitHub CLI (`gh`).
#>
param(
    [string]$Version,
    [switch]$Draft,
    [switch]$SkipUpload
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
Push-Location $project

try {
    if (-not $Version) {
        [xml]$csproj = Get-Content -LiteralPath (Join-Path $project 'ViLauncher.csproj')
        $Version = ($csproj.Project.PropertyGroup.Version | Where-Object { $_ } | Select-Object -First 1)
    }

    if ($Version -notmatch '^\d+\.\d+\.\d+$') {
        throw "Version must be major.minor.build (got '$Version')."
    }

    # The MSI's ProductVersion is what Windows Installer compares, so it must match the app build.
    $wxsPath = Join-Path $project 'installer\Package.wxs'
    $wxs = Get-Content -LiteralPath $wxsPath -Raw
    if ($wxs -notmatch ('Version="' + [regex]::Escape($Version) + '"')) {
        throw "installer\Package.wxs does not declare Version=`"$Version`". Bump it and ViLauncher.csproj together."
    }

    Write-Host "Publishing Vi Launcher $Version"

    dotnet publish ViLauncher.csproj -c Release -r win-x64 --self-contained true `
        -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true `
        -p:PublishReadyToRun=true -o publish
    if ($LASTEXITCODE -ne 0) { throw 'dotnet publish failed.' }

    New-Item -ItemType Directory -Path (Join-Path $project 'dist') -Force | Out-Null

    $msi = Join-Path $project "dist\ViLauncher-$Version-x64.msi"
    & (Join-Path $project '.tools\wix.exe') build (Join-Path $project 'installer\Package.wxs') -arch x64 -o $msi
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $msi)) { throw 'The MSI was not built.' }

    $hash = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLowerInvariant()
    $checksumPath = "$msi.sha256"
    Set-Content -LiteralPath $checksumPath -Value "$hash  ViLauncher-$Version-x64.msi" -Encoding ASCII

    Write-Host "MSI:     $msi ($([math]::Round((Get-Item -LiteralPath $msi).Length / 1MB, 1)) MB)"
    Write-Host "SHA-256: $hash"

    if ($SkipUpload) { return }

    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
        throw 'GitHub CLI (gh) is not installed. The MSI and .sha256 are in dist\; create the release by hand.'
    }

    $tag = "v$Version"
    gh release view $tag --json tagName 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0) {
        throw "Release $tag already exists. Bump the version instead of reusing it (the MSI refuses same-version upgrades)."
    }

    $arguments = @(
        'release', 'create', $tag, $msi, $checksumPath,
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
