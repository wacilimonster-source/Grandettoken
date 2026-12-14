# Pre-release gates for the desktop app, run serially (AGENTS.md section 4.1 / 6.7).
# ASCII-only for Windows PowerShell 5.1.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File build/run-gates.ps1
#
# Exit code 0 only when every gate passed. The list mirrors AGENTS.md section 4.1; when a gate
# is added there or in ci.yml, add it here too.
param([switch]$SkipRust)

. (Join-Path $PSScriptRoot 'release-common.ps1')
$started = Get-Date
Set-Location $script:Root
# Loopback fixtures must not go through a configured proxy (AGENTS.md 6.7).
$env:NO_PROXY = '127.0.0.1,localhost,::1'

function Gate([string]$Name, [scriptblock]$Command) {
  Invoke-Native $Name $Command
  Write-Host "  ok $Name"
}

Write-Step 'static gates (zero dependency)'
foreach ($s in @('check-tracked-artifacts', 'check-file-size', 'check-encoding', 'check-lock-unwrap')) {
  $file = "build/$s.js"
  Gate "$s --self-test" { node $file --self-test }
  Gate $s { node $file }
}
Gate 'verify-qoder-expiry --self-test' { node build/verify-qoder-expiry.js --self-test }
Gate 'verify-antigravity-capture' { node build/verify-antigravity-capture.js }

if ($SkipRust) {
  Write-Host 'warn  Rust gates skipped (-SkipRust): not a release-grade run'
} else {
  Write-Step 'rust'
  Use-Toolchain (Get-Channel 'desktop').toolchain | Out-Null
  # Serial execution across all four Rust crates (AGENTS.md 6.7).
  foreach ($crate in @('core', 'runtime', 'webcapture', 'desktop')) {
    Push-Location "app/$crate"
    try {
      Gate "$crate cargo test" { cargo test --locked }
      Gate "$crate cargo check" { cargo check --all-targets --locked }
      Gate "$crate cargo clippy" {
        cargo clippy --all-targets --locked -- -D clippy::correctness -D clippy::suspicious -A clippy::style -A clippy::complexity -A clippy::perf
      }
    } finally { Pop-Location }
  }
}

Write-Step 'secret scan'
Gate 'scan-secrets --self-test' { powershell -NoProfile -ExecutionPolicy Bypass -File build/scan-secrets.ps1 -SelfTest }
Gate 'scan-secrets' { powershell -NoProfile -ExecutionPolicy Bypass -File build/scan-secrets.ps1 }

Write-Host ""
Write-Host ("all gates passed in {0:n1} min" -f ((Get-Date) - $started).TotalMinutes)
