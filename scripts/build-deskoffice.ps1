param(
    [string]$EngineVersion = "latest",
    [string]$EngineZipPath = "",
    [switch]$SkipEngineDownload,
    [switch]$CreateZip
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
$RustDir = Join-Path $RootDir "rust"
$CacheDir = Join-Path $RootDir ".cache"
$OutDir = Join-Path $RootDir "release\DeskOffice"
$EngineDir = Join-Path $OutDir "engine"

Write-Host "==> [1/4] Building DeskOffice native Rust binaries (release)..." -ForegroundColor Cyan
Push-Location $RustDir
try {
    cargo build --release --bins
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

New-Item -ItemType Directory -Force -Path $CacheDir, $OutDir | Out-Null

Copy-Item (Join-Path $RustDir "target\release\deskoffice.exe") (Join-Path $OutDir "DeskOffice.exe") -Force
Copy-Item (Join-Path $RustDir "target\release\deskoffice-daemon.exe") (Join-Path $OutDir "deskoffice-daemon.exe") -Force
Copy-Item (Join-Path $RustDir "target\release\deskoffice-mcp.exe") (Join-Path $OutDir "deskoffice-mcp.exe") -Force

Write-Host "==> [2/4] Preparing bundled native C++ Office engine (AGPL-3.0)..." -ForegroundColor Cyan
if (-not $SkipEngineDownload) {
    $CachedZip = if ($EngineZipPath -and (Test-Path $EngineZipPath)) {
        $EngineZipPath
    } else {
        Join-Path $CacheDir "DesktopEditors_x64.zip"
    }
    if (-not (Test-Path $CachedZip)) {
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $PartFile = "$CachedZip.part"
        $DownloadUrls = @(
            "https://download.onlyoffice.com/install/desktop/editors/windows/distrib/onlyoffice/DesktopEditors_x64.zip"
        )
        try {
            $ReleaseApi = if ($EngineVersion -eq "latest") {
                "https://api.github.com/repos/ONLYOFFICE/DesktopEditors/releases/latest"
            } else {
                "https://api.github.com/repos/ONLYOFFICE/DesktopEditors/releases/tags/$EngineVersion"
            }
            $Release = Invoke-RestMethod -Uri $ReleaseApi -Headers @{ "User-Agent" = "DeskOffice-Builder" } -TimeoutSec 10
            $Asset = $Release.assets | Where-Object { $_.name -match "DesktopEditors_x64\.zip$" } | Select-Object -First 1
            if ($Asset) { $DownloadUrls += $Asset.browser_download_url }
        } catch {
            # 若 GitHub API 不可达则直接使用官方 CDN
        }

        $Downloaded = $false
        foreach ($Url in $DownloadUrls) {
            Write-Host "    Downloading native engine from $Url ..."
            & curl.exe -fL --ssl-no-revoke --retry 5 --retry-all-errors --retry-delay 2 -C - -o $PartFile $Url
            if ($LASTEXITCODE -eq 0 -and (Test-Path $PartFile)) {
                Move-Item -Path $PartFile -Destination $CachedZip -Force
                $Downloaded = $true
                break
            }
            if (Test-Path $PartFile) { Remove-Item $PartFile -Force -ErrorAction SilentlyContinue }
        }
        if (-not $Downloaded) {
            throw "Failed to download DesktopEditors_x64.zip from all mirrors. You can download it manually and pass -EngineZipPath <path>."
        }
    } else {
        Write-Host "    Using cached engine archive: $CachedZip"
    }

    if (Test-Path $EngineDir) {
        Remove-Item $EngineDir -Recurse -Force
    }
    New-Item -ItemType Directory -Force -Path $EngineDir | Out-Null
    Write-Host "    Extracting native C++ engine into $EngineDir ..."
    Expand-Archive -Path $CachedZip -DestinationPath $EngineDir -Force

    # 若压缩包内含顶层子目录，将其扁平化到 $EngineDir
    if (-not (Test-Path (Join-Path $EngineDir "DesktopEditors.exe"))) {
        $NestedExe = Get-ChildItem -Path $EngineDir -Filter "DesktopEditors.exe" -Recurse | Select-Object -First 1
        if ($NestedExe) {
            $NestedRoot = $NestedExe.DirectoryName
            Get-ChildItem -Path $NestedRoot | Move-Item -Destination $EngineDir -Force
            Remove-Item -Path $NestedRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Write-Host "==> [3/4] Injecting DeskOffice white-label Cloud Provider & MCP Bridge plugin..." -ForegroundColor Cyan
$ProviderDest = Join-Path $EngineDir "providers\cizhenyu-office"
New-Item -ItemType Directory -Force -Path $ProviderDest | Out-Null
Copy-Item (Join-Path $RootDir "branding\providers\cizhenyu-office\*") $ProviderDest -Recurse -Force

$PluginDest = Join-Path $EngineDir "sdkjs-plugins\{A9E4D2C1-7B3F-4E8A-9C12-5D6E7F8A9B0C}"
New-Item -ItemType Directory -Force -Path $PluginDest | Out-Null
Copy-Item (Join-Path $RootDir "plugins\deskoffice-mcp-bridge\*") $PluginDest -Recurse -Force

# 同步写入用户级 sdkjs-plugins 目录确保任意启动路径都能加载 MCP 插件
$UserPluginDest = Join-Path $env:LOCALAPPDATA "ONLYOFFICE\DesktopEditors\data\sdkjs-plugins\{A9E4D2C1-7B3F-4E8A-9C12-5D6E7F8A9B0C}"
New-Item -ItemType Directory -Force -Path $UserPluginDest | Out-Null
Copy-Item (Join-Path $RootDir "plugins\deskoffice-mcp-bridge\*") $UserPluginDest -Recurse -Force

Write-Host "==> [4/4] Finalizing standalone DeskOffice bundle..." -ForegroundColor Cyan
if ($CreateZip) {
    $ZipOut = Join-Path $RootDir "release\DeskOffice-win64.zip"
    if (Test-Path $ZipOut) { Remove-Item $ZipOut -Force }
    Compress-Archive -Path "$OutDir\*" -DestinationPath $ZipOut -Force
    Write-Host "    Portable archive created: $ZipOut" -ForegroundColor Green
}

Write-Host ""
Write-Host "DeskOffice standalone build ready at:" -ForegroundColor Green
Write-Host "  $(Join-Path $OutDir 'DeskOffice.exe')" -ForegroundColor White
