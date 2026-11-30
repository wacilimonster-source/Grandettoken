<#
.SYNOPSIS
  Run native WebView2 CDP verification scripts serially against Grandettoken.

.DESCRIPTION
  Requires a free CDP port and refuses to run alongside an existing app.
  Builds the current source when -Exe is omitted. Creates a SHA-256 verified
  backup of *.db* and *.json files directly under %APPDATA%\com.wacil.tokenscope
  before launching debug CDP, runs the serial suite, restores the files with
  byte-for-byte SHA-256 verification, and writes UTF-8 logs to OutDir.
#>
param(
  [ValidateRange(1, 65535)]
  [int]$Port = 9222,
  [string]$Exe = '',
  # Match a script name or wildcard substring. Use | between alternatives.
  [string]$Filter = '',
  [string]$OutDir = '',
  [switch]$SelfTest
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib\native-debug.ps1')

$repoRoot = Split-Path -Parent $PSScriptRoot
$defaultScripts = @(
  'verify-home-priority.js',
  'verify-settings-entry.js',
  'verify-checkin-center.js',
  'verify-resize.js',
  'verify-qoder-expiry.js',
  'verify-ui-0923.js',
  'verify-focus-ring.js',
  'verify-form.js',
  'verify-gateway-layout.js',
  'verify-services.js'
)

function Write-Utf8NoBom {
  param([string]$Path, [string]$Text)
  $dir = Split-Path -Parent $Path
  if ($dir -and -not (Test-Path -LiteralPath $dir)) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
  }
  $enc = New-Object System.Text.UTF8Encoding($false)
  [System.IO.File]::WriteAllText($Path, $Text, $enc)
}

function Get-FileSha256 {
  param([string]$Path)
  (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
}

function Get-ProtectedDataFiles {
  param([string]$DataDir)
  if (-not (Test-Path -LiteralPath $DataDir)) {
    return @()
  }
  @(Get-ChildItem -LiteralPath $DataDir -File -ErrorAction Stop | Where-Object {
    $_.Name -like '*.db*' -or $_.Name -like '*.json'
  })
}

function Remove-NativeTempDir([string]$Dir) {
  if (-not (Test-Path -LiteralPath $Dir)) { return }
  $path = (Resolve-Path -LiteralPath $Dir).ProviderPath
  $temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\') + '\'
  if (-not $path.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to remove a directory outside the native check temp root: $path"
  }
  Remove-Item -LiteralPath $path -Recurse -Force
}

function Backup-DataDir {
  param(
    [string]$DataDir,
    [string]$BackupDir
  )
  New-Item -ItemType Directory -Force -Path $BackupDir | Out-Null
  $files = @(Get-ProtectedDataFiles -DataDir $DataDir)
  $entries = @()
  foreach ($f in $files) {
    $origHash = Get-FileSha256 -Path $f.FullName
    $bakPath = Join-Path $BackupDir $f.Name
    Copy-Item -LiteralPath $f.FullName -Destination $bakPath -Force
    $bakHash = Get-FileSha256 -Path $bakPath
    if ($bakHash -ne $origHash) {
      throw "Backup SHA-256 mismatch for $($f.Name): src=$origHash bak=$bakHash"
    }
    $entries += [PSCustomObject]@{
      Name       = $f.Name
      SourcePath = $f.FullName
      BackupPath = $bakPath
      Sha256     = $origHash
    }
  }
  return [PSCustomObject]@{
    DataDir   = $DataDir
    BackupDir = $BackupDir
    Entries   = $entries
  }
}

function Restore-DataDir {
  param([object]$Manifest)
  if ($null -eq $Manifest) { return }
  $dataDir = $Manifest.DataDir
  $backupDir = $Manifest.BackupDir
  $entries = @($Manifest.Entries)

  # Verify backup integrity before modifying DataDir.
  foreach ($e in $entries) {
    if (-not (Test-Path -LiteralPath $e.BackupPath)) {
      throw "Backup file missing during restore: $($e.BackupPath) (backup dir preserved: $backupDir)"
    }
    $bakHash = Get-FileSha256 -Path $e.BackupPath
    if ($bakHash -ne $e.Sha256) {
      throw "Backup SHA-256 mismatch for $($e.Name): want=$($e.Sha256) got=$bakHash (backup dir preserved: $backupDir)"
    }
  }

  if (Test-Path -LiteralPath $dataDir) {
    foreach ($cur in @(Get-ProtectedDataFiles -DataDir $dataDir)) {
      Remove-Item -LiteralPath $cur.FullName -Force
    }
  } elseif ($entries.Count -gt 0) {
    New-Item -ItemType Directory -Force -Path $dataDir | Out-Null
  }

  foreach ($e in $entries) {
    Copy-Item -LiteralPath $e.BackupPath -Destination $e.SourcePath -Force
    $restoredHash = Get-FileSha256 -Path $e.SourcePath
    if ($restoredHash -ne $e.Sha256) {
      throw "Restore SHA-256 mismatch for $($e.Name): want=$($e.Sha256) got=$restoredHash (backup dir preserved: $backupDir)"
    }
  }

  $expectedNames = @{}
  foreach ($e in $entries) { $expectedNames[$e.Name] = $true }
  foreach ($after in @(Get-ProtectedDataFiles -DataDir $dataDir)) {
    if (-not $expectedNames.ContainsKey($after.Name)) {
      throw "Unexpected leftover file after restore: $($after.FullName) (backup dir preserved: $backupDir)"
    }
  }

  Remove-NativeTempDir -Dir $backupDir
}

function Wait-CdpTarget {
  param(
    [int]$CdpPort,
    [int]$TimeoutSec = 20
  )
  $url = "http://127.0.0.1:$CdpPort/json/list"
  $deadline = (Get-Date).AddSeconds($TimeoutSec)
  while ((Get-Date) -lt $deadline) {
    $wc = New-Object System.Net.WebClient
    try {
      $wc.Proxy = $null
      $wc.Encoding = [System.Text.Encoding]::UTF8
      $raw = $wc.DownloadString($url)
      $targets = @($raw | ConvertFrom-Json)
      $appPage = $targets | Where-Object {
        $_.type -eq 'page' -and $_.url -and ($_.url -match 'tauri|localhost|127\.0\.0\.1|index\.html')
      } | Select-Object -First 1
      if ($null -ne $appPage) {
        return $true
      }
    } catch {
      # CDP port not listening yet; retry until deadline.
      $null = $_
    } finally {
      $wc.Dispose()
    }
    Start-Sleep -Milliseconds 300
  }
  return $false
}

function Stop-DebugProcess([int]$ProcessId, [long]$StartTicks) {
  $proc = Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
  if ($null -eq $proc -or $proc.HasExited -or $proc.StartTime.ToUniversalTime().Ticks -ne $StartTicks) { return }
  $proc | Stop-Process -Force
  if (-not $proc.WaitForExit(10000)) {
    throw 'Timed out waiting for debug app process exit before DB restore.'
  }
}

function Test-ScriptFilter([string]$Name, [string]$FilterPattern) {
  if (-not $FilterPattern) { return $true }
  foreach ($part in ($FilterPattern -split '\|')) {
    $pattern = $part.Trim()
    if ($pattern -and $Name -like "*$pattern*") { return $true }
  }
  return $false
}

function Invoke-CheckSuite {
  param(
    [string[]]$ScriptPaths,
    [int]$CdpPort,
    [string]$FilterPattern,
    [string]$OutputDir
  )
  if (-not (Test-Path -LiteralPath $OutputDir)) {
    New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
  }

  $results = @()
  $prevNoProxy = $env:NO_PROXY
  $prevEncoding = [Console]::OutputEncoding
  $env:NO_PROXY = '127.0.0.1,localhost,::1'
  try {
    # PowerShell 5.1 decodes native stdout/stderr with the console encoding.
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    foreach ($sp in $ScriptPaths) {
      $name = Split-Path -Leaf $sp
      if (-not (Test-ScriptFilter -Name $name -FilterPattern $FilterPattern)) {
        $results += [PSCustomObject]@{ Script = $name; Status = 'SKIP'; ExitCode = 0; DurationMs = 0; Log = '-' }
        continue
      }
      if (-not (Test-Path -LiteralPath $sp)) {
        $results += [PSCustomObject]@{ Script = $name; Status = 'FAIL'; ExitCode = 1; DurationMs = 0; Log = 'missing' }
        continue
      }

      $logName = ([System.IO.Path]::GetFileNameWithoutExtension($name)) + '.log'
      $logPath = Join-Path $OutputDir $logName
      $sw = [System.Diagnostics.Stopwatch]::StartNew()
      $prevEap = $ErrorActionPreference
      $ErrorActionPreference = 'Continue'
      try {
        $lines = & node $sp $CdpPort 2>&1
        $code = $LASTEXITCODE
      } finally {
        $ErrorActionPreference = $prevEap
      }
      $sw.Stop()

      $text = ($lines | ForEach-Object { $_.ToString() }) -join "`n"
      if ($text.Length -gt 0 -and -not $text.EndsWith("`n")) { $text += "`n" }
      Write-Utf8NoBom -Path $logPath -Text $text

      $status = if ($code -eq 0) { 'PASS' } else { 'FAIL' }
      $results += [PSCustomObject]@{
        Script     = $name
        Status     = $status
        ExitCode   = $code
        DurationMs = [int]$sw.ElapsedMilliseconds
        Log        = $logName
      }
    }
  } finally {
    [Console]::OutputEncoding = $prevEncoding
    if ($null -eq $prevNoProxy) {
      Remove-Item Env:NO_PROXY -ErrorAction SilentlyContinue
    } else {
      $env:NO_PROXY = $prevNoProxy
    }
  }

  $passCnt = @($results | Where-Object { $_.Status -eq 'PASS' }).Count
  $failCnt = @($results | Where-Object { $_.Status -eq 'FAIL' }).Count
  $skipCnt = @($results | Where-Object { $_.Status -eq 'SKIP' }).Count

  $sb = New-Object System.Text.StringBuilder
  [void]$sb.AppendLine(("Native CDP Check Summary (port={0}, out={1})" -f $CdpPort, $OutputDir))
  [void]$sb.AppendLine(("{0,-30} {1,-6} {2,6} {3,9}  {4}" -f 'Script', 'Status', 'Code', 'Time(ms)', 'Log'))
  [void]$sb.AppendLine(('-' * 72))
  foreach ($r in $results) {
    [void]$sb.AppendLine(("{0,-30} {1,-6} {2,6} {3,9}  {4}" -f $r.Script, $r.Status, $r.ExitCode, $r.DurationMs, $r.Log))
  }
  [void]$sb.AppendLine(('-' * 72))
  [void]$sb.AppendLine(("Totals: PASS={0} FAIL={1} SKIP={2}" -f $passCnt, $failCnt, $skipCnt))

  $summaryText = $sb.ToString()
  Write-Utf8NoBom -Path (Join-Path $OutputDir 'summary.txt') -Text $summaryText
  Write-Host $summaryText

  return [PSCustomObject]@{
    Pass     = $passCnt
    Fail     = $failCnt
    Skip     = $skipCnt
    Results  = $results
    ExitCode = $(if ($failCnt -gt 0 -or $passCnt -eq 0) { 1 } else { 0 })
  }
}

function Invoke-SelfTest {
  Write-Host 'run-native-checks.ps1 SelfTest:'
  $tmpRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("gt-native-selftest-" + $PID + "-" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
  New-Item -ItemType Directory -Force -Path $tmpRoot | Out-Null
  try {
    # 1. Unreachable CDP port must fail cleanly within short timeout.
    $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $unusedPort = ($listener.LocalEndpoint).Port
    try {
      $occupied = $false
      try { Assert-CdpPortAvailable -CdpPort $unusedPort } catch {
        if ($_.Exception.Message -notlike "*$unusedPort is already in use*") { throw }
        $occupied = $true
      }
      if (-not $occupied) { throw 'SelfTest failed: an occupied port must be rejected' }
    } finally {
      $listener.Stop()
    }
    Assert-CdpPortAvailable -CdpPort $unusedPort
    $reachable = Wait-CdpTarget -CdpPort $unusedPort -TimeoutSec 1
    if ($reachable) { throw 'SelfTest failed: Wait-CdpTarget returned true on closed port' }
    Write-Host '  OK occupied port rejected, released port passes preflight, closed CDP endpoint times out'

    # 2. Running-instance guard must refuse an active process and pass when none.
    Assert-NoRunningInstance -ProcessProbe { @() }
    $dummyProc = Start-Process -FilePath 'node' -ArgumentList '-e', 'setTimeout(()=>{},15000)' -PassThru -WindowStyle Hidden
    try {
      $threw = $false
      try {
        Assert-NoRunningInstance -ProcessProbe { @(Get-Process -Id $dummyProc.Id -ErrorAction SilentlyContinue) }
      } catch {
        $threw = $true
      }
      if (-not $threw) { throw 'SelfTest failed: Assert-NoRunningInstance did not refuse active process' }
      $startTicks = $dummyProc.StartTime.ToUniversalTime().Ticks
      Stop-DebugProcess -ProcessId $dummyProc.Id -StartTicks ($startTicks + 1)
      if ($dummyProc.HasExited) { throw 'SelfTest failed: cleanup stopped a process with different start time' }
      Stop-DebugProcess -ProcessId $dummyProc.Id -StartTicks $startTicks
      if (-not $dummyProc.HasExited) { throw 'SelfTest failed: cleanup did not stop its process' }
    } finally {
      Stop-Process -Id $dummyProc.Id -Force -ErrorAction SilentlyContinue
      Wait-Process -Id $dummyProc.Id -Timeout 5 -ErrorAction SilentlyContinue
    }
    Write-Host '  OK running-instance guard and PID/start-time cleanup'

    # 3. Backup & SHA-256 restore handles mutation, deletion, stray files, and tamper detection.
    $simData = Join-Path $tmpRoot 'sim-data'
    $simBak = Join-Path $tmpRoot 'sim-bak'
    New-Item -ItemType Directory -Force -Path $simData | Out-Null
    $dbFile = Join-Path $simData 'tokenscope.db'
    $walFile = Join-Path $simData 'tokenscope.db-wal'
    $jsonFile = Join-Path $simData 'config.json'
    $keepFile = Join-Path $simData 'diag.log'
    [System.IO.File]::WriteAllBytes($dbFile, [byte[]](1..128))
    [System.IO.File]::WriteAllBytes($walFile, [byte[]](10..50))
    Write-Utf8NoBom -Path $jsonFile -Text '{"ok":true}'
    Write-Utf8NoBom -Path $keepFile -Text 'keep-me'
    $origDbHash = Get-FileSha256 -Path $dbFile
    $origWalHash = Get-FileSha256 -Path $walFile
    $origJsonHash = Get-FileSha256 -Path $jsonFile
    $origKeepHash = Get-FileSha256 -Path $keepFile

    $manifest = Backup-DataDir -DataDir $simData -BackupDir $simBak
    [System.IO.File]::WriteAllBytes($dbFile, [byte[]](255, 0, 1))
    Remove-Item -LiteralPath $jsonFile -Force
    Write-Utf8NoBom -Path (Join-Path $simData 'stray.db-wal') -Text 'mutated-wal'
    Write-Utf8NoBom -Path (Join-Path $simData 'stray.json') -Text '{}'
    Restore-DataDir -Manifest $manifest

    if ((Get-FileSha256 -Path $dbFile) -ne $origDbHash) { throw 'SelfTest failed: db hash mismatch' }
    if ((Get-FileSha256 -Path $walFile) -ne $origWalHash) { throw 'SelfTest failed: wal hash mismatch' }
    if ((Get-FileSha256 -Path $jsonFile) -ne $origJsonHash) { throw 'SelfTest failed: json hash mismatch' }
    if ((Get-FileSha256 -Path $keepFile) -ne $origKeepHash) { throw 'SelfTest failed: unrelated file modified' }
    if (Test-Path -LiteralPath (Join-Path $simData 'stray.db-wal')) { throw 'SelfTest failed: stray db-wal left behind' }
    if (Test-Path -LiteralPath (Join-Path $simData 'stray.json')) { throw 'SelfTest failed: stray json left behind' }
    if (Test-Path -LiteralPath $simBak) { throw 'SelfTest failed: backup dir not cleaned after verified restore' }

    # Tampered backup must fail loudly and keep backup dir intact.
    $simBakBad = Join-Path $tmpRoot 'sim-bak-bad'
    $badManifest = Backup-DataDir -DataDir $simData -BackupDir $simBakBad
    Write-Utf8NoBom -Path (Join-Path $simBakBad 'config.json') -Text '{"tampered":true}'
    $tamperThrew = $false
    try {
      Restore-DataDir -Manifest $badManifest
    } catch {
      $tamperThrew = $true
    }
    if (-not $tamperThrew) { throw 'SelfTest failed: tampered backup did not fail' }
    if (-not (Test-Path -LiteralPath $simBakBad)) { throw 'SelfTest failed: backup dir deleted despite mismatch' }
    Write-Host '  OK isolated SHA-256 backup/restore & tamper detection'

    # 4. Simulated serial runner: PASS suite returns 0; suite with FAIL script returns 1.
    $passJs = Join-Path $tmpRoot 'verify-sim-pass.js'
    $failJs = Join-Path $tmpRoot 'verify-sim-fail.js'
    $skipJs = Join-Path $tmpRoot 'verify-sim-skip.js'
    $nonAscii = [string][char]0x65E5 + [char]0x5FD7
    Write-Utf8NoBom -Path $passJs -Text "console.log('$nonAscii-stdout'); console.error('$nonAscii-stderr');"
    Write-Utf8NoBom -Path $failJs -Text "console.error('sim-fail'); process.exit(1);"
    Write-Utf8NoBom -Path $skipJs -Text "process.exit(0);"

    $outPass = Join-Path $tmpRoot 'out-pass'
    $r1 = Invoke-CheckSuite -ScriptPaths @($passJs, $skipJs) -CdpPort 9222 -FilterPattern 'sim-pass' -OutputDir $outPass
    if ($r1.ExitCode -ne 0 -or $r1.Pass -ne 1 -or $r1.Skip -ne 1 -or $r1.Fail -ne 0) {
      throw "SelfTest failed: pass suite returned Pass=$($r1.Pass) Fail=$($r1.Fail) Skip=$($r1.Skip) Exit=$($r1.ExitCode)"
    }
    if (-not (Test-Path -LiteralPath (Join-Path $outPass 'summary.txt'))) { throw 'SelfTest failed: missing summary.txt' }
    $passLog = Get-Content -LiteralPath (Join-Path $outPass 'verify-sim-pass.log') -Raw -Encoding utf8
    if (-not ($passLog.Contains("$nonAscii-stdout") -and $passLog.Contains("$nonAscii-stderr"))) {
      throw 'SelfTest failed: Node stdout or stderr was not decoded as UTF-8'
    }

    $outFail = Join-Path $tmpRoot 'out-fail'
    $r2 = Invoke-CheckSuite -ScriptPaths @($passJs, $failJs, $skipJs) -CdpPort 9222 -FilterPattern 'sim-pass|sim-fail' -OutputDir $outFail
    if ($r2.ExitCode -ne 1 -or $r2.Pass -ne 1 -or $r2.Fail -ne 1 -or $r2.Skip -ne 1) {
      throw "SelfTest failed: fail suite returned Pass=$($r2.Pass) Fail=$($r2.Fail) Exit=$($r2.ExitCode)"
    }
    $r3 = Invoke-CheckSuite -ScriptPaths @($passJs, $skipJs) -CdpPort 9222 -FilterPattern 'no-such-check' -OutputDir (Join-Path $tmpRoot 'out-skip')
    if ($r3.ExitCode -ne 1 -or $r3.Pass -ne 0 -or $r3.Skip -ne 2) {
      throw 'SelfTest failed: an all-skipped suite must fail'
    }
    Write-Host '  OK filters, PASS(0), FAIL(1), all SKIP(1), and UTF-8 stdout/stderr'
    Write-Host 'run-native-checks.ps1 SelfTest PASS'
  } finally {
    Remove-NativeTempDir -Dir $tmpRoot
  }
}

if ($SelfTest) {
  Invoke-SelfTest
  exit 0
}

if (-not ($defaultScripts | Where-Object { Test-ScriptFilter -Name $_ -FilterPattern $Filter })) {
  throw "No native checks match -Filter '$Filter'."
}
Assert-CdpPortAvailable -CdpPort $Port
Assert-NoRunningInstance
$Exe = Resolve-NativeDebugExe -Exe $Exe
Assert-CdpPortAvailable -CdpPort $Port
Assert-NoRunningInstance

if (-not $OutDir) {
  $OutDir = Join-Path $repoRoot ("build\qa\native-" + (Get-Date -Format 'yyyy-MM-dd'))
}

$dataDir = Join-Path $env:APPDATA 'com.wacil.tokenscope'
$backupDir = Join-Path ([System.IO.Path]::GetTempPath()) ("tokenscope-native-bak-" + $PID + "-" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
$manifest = Backup-DataDir -DataDir $dataDir -BackupDir $backupDir
Write-Host ("Backed up {0} file(s) from {1} -> {2}" -f @($manifest.Entries).Count, $dataDir, $backupDir)

$suiteExit = 1
$launchMatch = $null
try {
  $launchArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'launch-debug.ps1'),
    '-Port', $Port, '-Exe', $Exe)
  $prevEap = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  try {
    $launchOutput = & powershell @launchArgs
    $launchExit = $LASTEXITCODE
  } finally {
    $ErrorActionPreference = $prevEap
  }
  $launchOutput | ForEach-Object { Write-Host $_ }
  $launchMatch = [regex]::Match(($launchOutput -join "`n"), '(?m)^STARTED pid=(\d+) ticks=(\d+)\r?$')
  if ($launchExit -ne 0) { throw "launch-debug.ps1 failed with exit code $launchExit" }
  if (-not $launchMatch.Success) {
    throw 'launch-debug.ps1 did not report the debug process.'
  }

  if (-not (Wait-CdpTarget -CdpPort $Port -TimeoutSec 20)) {
    throw "CDP endpoint http://127.0.0.1:$Port/json/list did not expose an app page within 20s"
  }

  $previousAppPid = $env:CDP_APP_PID
  try {
    $env:CDP_APP_PID = $launchMatch.Groups[1].Value
    $scriptPaths = @($defaultScripts | ForEach-Object { Join-Path $PSScriptRoot $_ })
    $run = Invoke-CheckSuite -ScriptPaths $scriptPaths -CdpPort $Port -FilterPattern $Filter -OutputDir $OutDir
    $suiteExit = $run.ExitCode
  } finally {
    $env:CDP_APP_PID = $previousAppPid
  }
} finally {
  if ($launchMatch.Success) {
    Stop-DebugProcess -ProcessId $launchMatch.Groups[1].Value -StartTicks $launchMatch.Groups[2].Value
    Assert-NoRunningInstance
    Restore-DataDir -Manifest $manifest
    Write-Host ("Restored & SHA-256 verified {0} file(s) back to {1}" -f @($manifest.Entries).Count, $dataDir)
  } else {
    Remove-NativeTempDir -Dir $backupDir
  }
}

exit $suiteExit
