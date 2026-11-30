# Shared preflight for the native CDP suite and its standalone launcher.
# ASCII-only for Windows PowerShell 5.1.
$script:NativeDebugBuildDir = Split-Path -Parent $PSScriptRoot

function Assert-CdpPortAvailable([int]$CdpPort) {
  $listener = [Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners() |
    Where-Object { $_.Port -eq $CdpPort } | Select-Object -First 1
  if ($listener) { throw "CDP port $CdpPort is already in use ($listener). Choose a free -Port." }
}

function Assert-NoRunningInstance {
  param([scriptblock]$ProcessProbe = {
    Get-Process -Name @('Grandettoken', 'tokenscope') -ErrorAction SilentlyContinue
  })
  $procs = @(& $ProcessProbe)
  if ($procs.Count -gt 0) {
    $desc = ($procs | ForEach-Object { "$($_.ProcessName)(pid=$($_.Id))" }) -join ', '
    throw "Refusing to start: Grandettoken is already running ($desc). Close it manually first."
  }
}

function Resolve-NativeDebugExe([string]$Exe) {
  if (-not $Exe) {
    $tauriDir = Join-Path (Split-Path -Parent $script:NativeDebugBuildDir) 'app\src-tauri'
    $prevTargetDir = $env:CARGO_TARGET_DIR
    $targetDir = if ($prevTargetDir) { $prevTargetDir } else { 'target' }
    if (-not [IO.Path]::IsPathRooted($targetDir)) { $targetDir = Join-Path $tauriDir $targetDir }
    $targetDir = [IO.Path]::GetFullPath($targetDir)
    $prevEap = $ErrorActionPreference
    try {
      $env:CARGO_TARGET_DIR = $targetDir
      $ErrorActionPreference = 'Continue'
      & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $script:NativeDebugBuildDir 'build.ps1') build | Out-Host
      $buildExit = $LASTEXITCODE
    } finally {
      $ErrorActionPreference = $prevEap
      $env:CARGO_TARGET_DIR = $prevTargetDir
    }
    if ($buildExit -ne 0) { throw "Native debug build failed (exit $buildExit)." }
    if ($env:CARGO_BUILD_TARGET) { $targetDir = Join-Path $targetDir $env:CARGO_BUILD_TARGET }
    # Plain cargo build produces tokenscope.exe. The bundled Grandettoken.exe can be older.
    $Exe = Join-Path $targetDir 'release\tokenscope.exe'
  }
  if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw "App binary not found: $Exe" }
  return (Get-Item -LiteralPath $Exe).FullName
}
