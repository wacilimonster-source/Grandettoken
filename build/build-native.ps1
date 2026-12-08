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
$targetRoot = if ($env:CARGO_TARGET_DIR) {
    if ([IO.Path]::IsPathRooted($env:CARGO_TARGET_DIR)) { $env:CARGO_TARGET_DIR } else { Join-Path $desktopDir $env:CARGO_TARGET_DIR }
} else {
    Join-Path $desktopDir 'target'
}
$targetRoot = [IO.Path]::GetFullPath($targetRoot)
if ($env:CARGO_BUILD_TARGET) { $targetRoot = Join-Path $targetRoot $env:CARGO_BUILD_TARGET }
Push-Location $desktopDir
try {
    $profileDir = if ($DebugBuild) { 'debug' } else { 'release' }
    if ($DebugBuild) {
        Write-Host "==> cargo build (debug)" -ForegroundColor Cyan
        cargo build
    } else {
        Write-Host "==> cargo build --release" -ForegroundColor Cyan
        cargo build --release
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    $outDir = Join-Path $targetRoot $profileDir
    $exe = Join-Path $outDir 'tokenscope-desktop.exe'
    # wry/webview2-com loads WebView2Loader.dll dynamically; it must sit next to the exe
    # or the process exits with 0xC0000135 before any UI appears.
    $buildDir = Join-Path $outDir 'build'
    $loader = Get-ChildItem $buildDir -Recurse -Filter WebView2Loader.dll -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '[\\/]x64[\\/]' } | Select-Object -First 1
    if (-not $loader) { throw "WebView2Loader.dll not found in webview2-com-sys build output" }
    Copy-Item $loader.FullName (Join-Path (Split-Path -Parent $exe) 'WebView2Loader.dll') -Force
    $mb = [math]::Round((Get-Item $exe).Length / 1MB, 2)
    Write-Host "==> Build OK: $exe ($mb MB)" -ForegroundColor Green
} finally {
    Pop-Location
}
