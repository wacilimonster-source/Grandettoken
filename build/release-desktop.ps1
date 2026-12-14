# Local desktop release: gates -> signed NSIS bundle -> NW archive -> GitHub Release -> verify.
# ASCII-only for Windows PowerShell 5.1. Full procedure: RELEASE.md.
#
#   build/release-desktop.ps1 -Stage Preflight   checks + full gates (writes a per-commit pass marker)
#   build/release-desktop.ps1 -Stage Build       bundle + sign + latest.json + archive (needs the marker)
#   build/release-desktop.ps1 -Stage Publish     tag + draft + byte check + publish + verify-release.js
#   build/release-desktop.ps1 -Stage Release     the three stages above in order
#   build/release-desktop.ps1 -Stage Accept      after an old install upgraded itself successfully
#   build/release-desktop.ps1 -Stage Prune       preview history cleanup; -ApplyLocal/-ApplyRemote <plan>
param(
  [ValidateSet('Preflight', 'Build', 'Publish', 'Release', 'Accept', 'Prune')][string]$Stage = 'Preflight',
  [string]$ApplyLocal,
  [string]$ApplyRemote,
  [switch]$WithTags
)

. (Join-Path $PSScriptRoot 'release-common.ps1')
Set-Location $script:Root
$channel = Get-Channel 'desktop'
$desktopDir = Join-Path $script:Root 'app\desktop'

function Get-DesktopVersion {
  $cargo = [regex]::Match((Get-Content -Raw -Encoding utf8 (Join-Path $desktopDir 'Cargo.toml')), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
  $lock = [regex]::Match((Get-Content -Raw -Encoding utf8 (Join-Path $desktopDir 'Cargo.lock')), 'name = "tokenscope-desktop"\r?\nversion = "([^"]+)"').Groups[1].Value
  if ($cargo -ne $lock) {
    throw "version mismatch: desktop/Cargo.toml=$cargo desktop/Cargo.lock=$lock"
  }
  if ($cargo -notmatch '^\d+\.\d+\.\d+$') { throw "invalid version $cargo" }
  return $cargo
}

$version = Get-DesktopVersion
$tag = $channel.tag.Replace('{version}', $version)
$exe = "Grandettoken_${version}_x64-setup.exe"
Write-Host "desktop $tag"

function Invoke-Preflight {
  Write-Step 'preflight'
  $head = Assert-ReleasableHead
  Assert-TagFree $tag $head
  $notes = Join-Path (Get-StageDir "release-$tag") 'release-notes.md'
  Invoke-Store @('notes', $script:Root, 'desktop', $version, '--out', $notes)
  Use-Toolchain $channel.toolchain | Out-Null
  $key = Expand-ConfigPath $channel.signingKey
  if (-not (Test-Path -LiteralPath $key)) { throw "updater signing key missing: $key" }
  # Run all gates before loading GH_TOKEN so child processes do not inherit GitHub credentials (R1-P2-22).
  Write-Step 'gates'
  Invoke-Native 'run-gates' { powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'run-gates.ps1') }
  Invoke-Native 'verify-signature --self-test' { node (Join-Path $PSScriptRoot 'verify-signature.js') --self-test }
  Initialize-GitHubAuth
  $latest = Get-NativeText 'gh latest' { gh api "repos/$($script:Config.distribution)/releases/latest" --jq .tag_name }
  if ($latest -match '^v(\d+\.\d+\.\d+)$' -and [version]$Matches[1] -gt [version]$version) { throw "GitHub Latest $latest is newer than $version" }
  Set-Content -LiteralPath (Get-GateMarker 'desktop' $head) -Value (Get-Date -Format o) -Encoding ascii
  Write-Host "preflight passed for $head"
}

function Invoke-Build {
  Write-Step 'build'
  $head = Assert-ReleasableHead
  Assert-TagFree $tag $head
  if (-not (Test-Path -LiteralPath (Get-GateMarker 'desktop' $head))) { throw "gates have not passed for ${head}; run -Stage Preflight first" }
  Use-Toolchain $channel.toolchain | Out-Null
  $keyPath = Expand-ConfigPath $channel.signingKey
  if (-not (Test-Path -LiteralPath $keyPath)) { throw "updater signing key missing: $keyPath" }
  # cargo-tauri signer sign maps TAURI_SIGNING_PRIVATE_KEY to --private-key, which conflicts with -f.
  Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
  $env:CI = 'true'

  # Build pure-Rust native desktop binary + adjacent WebView2Loader.dll.
  Invoke-Native 'build-native' { powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'build-native.ps1') }
  $targetRoot = if ($env:CARGO_TARGET_DIR) {
    if ([IO.Path]::IsPathRooted($env:CARGO_TARGET_DIR)) { $env:CARGO_TARGET_DIR } else { Join-Path $desktopDir $env:CARGO_TARGET_DIR }
  } else {
    Join-Path $desktopDir 'target'
  }
  $targetRoot = [IO.Path]::GetFullPath($targetRoot)
  if ($env:CARGO_BUILD_TARGET) { $targetRoot = Join-Path $targetRoot $env:CARGO_BUILD_TARGET }
  $desktopRel = Join-Path $targetRoot 'release'
  $nativeExe = Join-Path $desktopRel 'tokenscope-desktop.exe'
  $nativeDll = Join-Path $desktopRel 'WebView2Loader.dll'
  $iconSrc = Join-Path $desktopDir 'icons\icon.ico'
  foreach ($p in @($nativeExe, $nativeDll, $iconSrc)) {
    if (-not (Test-Path -LiteralPath $p)) { throw "missing native bundle input: $p" }
  }

  # Package NSIS installer into the standard bundle/nsis output directory.
  $makensis = @(
    (Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe'),
    'C:\Program Files (x86)\NSIS\makensis.exe',
    'C:\Program Files\NSIS\makensis.exe'
  ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
  if (-not $makensis) {
    $cmd = Get-Command makensis -ErrorAction SilentlyContinue
    if ($cmd) { $makensis = $cmd.Source }
  }
  if (-not $makensis) { throw 'makensis.exe not found (install NSIS or Tauri NSIS cache)' }

  $nsis = Join-Path $desktopRel 'bundle\nsis'
  New-Item -ItemType Directory -Force -Path $nsis | Out-Null
  $exePath = Join-Path $nsis $exe
  Remove-Item -LiteralPath $exePath, "$exePath.sig" -Force -ErrorAction SilentlyContinue

  $nsiScript = Join-Path $PSScriptRoot 'native-installer.nsi'
  Invoke-Native 'makensis' {
    & $makensis "/DVERSION=$version" "/DEXE_SRC=$nativeExe" "/DDLL_SRC=$nativeDll" "/DICON_SRC=$iconSrc" "/DOUTFILE=$exePath" $nsiScript
  }
  if (-not (Test-Path -LiteralPath $exePath)) { throw "NSIS did not produce $exePath" }

  # Sign with the existing Tauri minisign key so v0.3.x and v0.4.x updaters both verify it.
  # Use cmd /c with -p "" < NUL so PowerShell 5.1 preserves the empty password argument without hanging.
  Invoke-Native 'tauri-sign' { cmd /c "cargo-tauri.exe tauri signer sign -f `"$keyPath`" -p `"`" `"$exePath`" < NUL" }
  if (-not (Test-Path -LiteralPath "$exePath.sig")) { throw "signer did not produce $exePath.sig" }

  if (-not (Get-NativeText 'git tag' { git tag --list $tag })) { Invoke-Native 'git tag' { git tag $tag $head } }
  $stage = Get-StageDir "release-$tag"
  $notes = Join-Path $stage 'release-notes.md'
  Invoke-Store @('notes', $script:Root, 'desktop', $version, '--out', $notes)
  Invoke-Native 'make-latest-json' { node build/make-latest-json.js --notes-file $notes }
  Invoke-Native 'verify-signature' { node build/verify-signature.js --local $exePath --sig "$exePath.sig" }
  $manifest = Get-Content -Raw -Encoding utf8 (Join-Path $nsis 'latest.json') | ConvertFrom-Json
  if ($manifest.platforms.'windows-x86_64'.signature -cne (Get-Content -Raw -Encoding utf8 "$exePath.sig").Trim()) {
    throw 'latest.json does not carry the verified installer signature'
  }
  Invoke-Store @('archive', $script:Root, 'desktop', $version, '--commit', $head,
    '--file', $exePath, '--file', "$exePath.sig", '--file', (Join-Path $nsis 'latest.json'), '--file', $notes)
}

function Invoke-Publish {
  Write-Step 'publish'
  Assert-ReleasableHead | Out-Null
  Initialize-GitHubAuth
  Invoke-Store @('publish', $script:Root, 'desktop', $version)
  Write-Step 'verify-release.js'
  Invoke-Native 'verify-release' { node --use-env-proxy build/verify-release.js }
  Write-Host "next: install $version over an older build, confirm the in-app update, then -Stage Accept"
}

switch ($Stage) {
  'Preflight' { Invoke-Preflight }
  'Build' { Invoke-Build }
  'Publish' { Invoke-Publish }
  'Release' { Invoke-Preflight; Invoke-Build; Invoke-Publish }
  'Accept' { Invoke-Store @('accept', $script:Root, 'desktop', $version); Invoke-Prune }
  'Prune' { Invoke-Prune -ApplyLocal $ApplyLocal -ApplyRemote $ApplyRemote -WithTags:$WithTags }
}
