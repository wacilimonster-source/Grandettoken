<#
.SYNOPSIS
    Build the native desktop exe (Iced + tiny-skia).
#>
[CmdletBinding()]
param(
    [switch]$DebugBuild,
    [switch]$RunTests
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'release-common.ps1')
Use-Toolchain (Get-Channel 'desktop').toolchain | Out-Null

if ($RunTests) {
    foreach ($crate in @('runtime', 'webcapture', 'desktop')) {
        Write-Host "==> cargo test ($crate)" -ForegroundColor Cyan
        Push-Location (Join-Path $repoRoot "app\$crate")
        try {
            cargo test
            if ($LASTEXITCODE -ne 0) { throw "cargo test failed in app\$crate" }
        } finally {
            Pop-Location
        }
    }
}

$desktopDir = Join-Path $repoRoot 'app\desktop'
Push-Location $desktopDir
try {
    if ($DebugBuild) {
        Write-Host "==> cargo build (debug)" -ForegroundColor Cyan
        cargo build
        $exe = Join-Path $desktopDir 'target\debug\tokenscope-desktop.exe'
    } else {
        Write-Host "==> cargo build --release" -ForegroundColor Cyan
        cargo build --release
        $exe = Join-Path $desktopDir 'target\release\tokenscope-desktop.exe'
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    # wry/webview2-com loads WebView2Loader.dll dynamically; it must sit next to the exe
    # or the process exits with 0xC0000135 before any UI appears.
    $buildDir = Join-Path $desktopDir 'target\release\build'
    if ($DebugBuild) { $buildDir = Join-Path $desktopDir 'target\debug\build' }
    $loader = Get-ChildItem $buildDir -Recurse -Filter WebView2Loader.dll -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '[\\/]x64[\\/]' } | Select-Object -First 1
    if (-not $loader) { throw "WebView2Loader.dll not found in webview2-com-sys build output" }
    Copy-Item $loader.FullName (Join-Path (Split-Path -Parent $exe) 'WebView2Loader.dll') -Force
    $mb = [math]::Round((Get-Item $exe).Length / 1MB, 2)
    Write-Host "==> Build OK: $exe ($mb MB)" -ForegroundColor Green
} finally {
    Pop-Location
}
