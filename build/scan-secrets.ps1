# Scan the repo for anything resembling a real credential before pushing.
# ASCII-only, same encoding reason as the other scripts.
param(
  [switch]$SelfTest
)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot

# ---- key material is also recognised by NAME (report P3-25) ----
# Content patterns alone are structurally blind to this project's own updater
# signing key: a private key copied in as `tokenscope.key.bak`, `signing.txt` or
# `secrets.json` contains no token-shaped string at all, so the old scanner called
# the repo CLEAN and exited 0 - even after `git add -f`, which is exactly the case
# .gitignore cannot prevent. The name check also works when the file cannot be
# read as text (a real key is often binary or UTF-16), so it must not depend on
# the reader below.
$keyExt = @('.key', '.pem', '.pfx', '.p12', '.ppk', '.jks', '.keystore', '.minisign', '.secret', '.dpapi')
# A name that mentions credentials can still be legitimate repo source. Exactly two
# files here do, and both sit on the guard side of the fence rather than holding key
# material (relative paths, formatted exactly as the HIT lines below print them):
#   \build\scan-secrets.ps1   this scanner - its own name spells out the word it
#                             looks for, so reporting it would fail every run
#   \app\core\src\secrets.rs  the source module that stores provider keys
# Everything else is reported whatever its extension: key material copied in under
# any name (tokenscope.key.bak, signing.txt, secrets.json, secret.ps1) must not be
# skipped silently, and data-shaped names are where a leak actually ends up.
$nameAllowRel = @('\build\scan-secrets.ps1', '\app\core\src\secrets.rs')

function Get-KeyNameReason([string]$name, [string]$rel) {
  if (-not $name) { return $null }
  $normRel = if ($rel) { $rel.Replace('/', '\') } else { '' }
  if ($nameAllowRel -contains $normRel) { return $null }
  # *.pub carries public material only (id_ed25519.pub, minisign.pub): never a leak
  if ($name -match '(?i)\.pub$') { return $null }
  $ext = [System.IO.Path]::GetExtension($name).ToLowerInvariant()
  if ($keyExt -contains $ext) { return "extension $ext is key material" }
  if ($name -match '(?i)\.key(\.[^.]*)?$') { return 'name ends in .key (also covers .key.bak / .key.old)' }
  if ($name -match '(?i)^id_(rsa|dsa|ecdsa|ed25519)$') { return 'OpenSSH private key file name' }
  if ($name -match '(?i)(^|[._-])minisign([._-]|$)') { return 'minisign key file name' }
  if ($name -match '(?i)(secret|signing|private[._-]?key|credential)') { return 'credential-ish file name' }
  return $null
}

# Scan what would actually be pushed (git ls-files), not "text-looking files":
# an extension whitelist is blind to exactly the case that matters - a committed
# .key/.pem that got past .gitignore with `git add -f` (report P3-25). The name
# check above closes that hole on both paths below; a name hit is reported even
# when the file cannot be read (binary/UTF-16 key material).
$files = @()
try {
  $tracked = & git -C $root ls-files 2>$null
  if ($LASTEXITCODE -eq 0 -and $tracked) {
    $files = $tracked | ForEach-Object { Join-Path $root $_ } | Where-Object { Test-Path $_ }
  }
} catch {
  $files = @()
}
if (-not $files) {
  Write-Host 'warn  git ls-files unavailable - falling back to a recursive walk'
  $files = Get-ChildItem $root -Recurse -File -EA SilentlyContinue |
    Where-Object {
      $normFull = $_.FullName.Replace('/', '\')
      $rel = $normFull.Replace($root.Replace('/', '\'), '')
      $normFull -notmatch '\\target\\' -and
      $normFull -notmatch '\\dl\\' -and
      $normFull -notmatch '\\mingw64\\' -and
      $normFull -notmatch '\\node_modules\\' -and
      $normFull -notmatch '\\\.git\\' -and
      ((Get-KeyNameReason $_.Name $rel) -or
       $_.Extension -in @('.rs', '.js', '.json', '.toml', '.html', '.css', '.ps1', '.md', '.txt', '.yml', '.yaml'))
    }
}

Write-Host ("scanning {0} files" -f $files.Count)

# Patterns that would indicate a REAL credential rather than a placeholder.
$patterns = @(
  'sk-[A-Za-z0-9_-]{20,}',
  'sk-ant-[A-Za-z0-9_-]{20,}',
  'Bearer\s+[A-Za-z0-9_.-]{24,}',
  '(?i)api[_-]?key\s*[:=]\s*["'']?[A-Za-z0-9_-]{20,}',
  '(?i)secret\s*[:=]\s*["''][A-Za-z0-9_-]{16,}',
  '(?i)password\s*[:=]\s*["''][^"'']{8,}',
  '(?i)token\s*[:=]\s*["''][A-Za-z0-9_-]{24,}',
  # Gaps listed in report P3-25: none of the above matched a GitHub PAT, an AWS
  # key, a JWT, an unquoted `password: P@ss1234`, or a base64 minisign private key
  # (the updater key starts with the base64 of "untrusted comment:").
  'ghp_[A-Za-z0-9]{36}',
  'gh[os]_[A-Za-z0-9]{36}',
  'github_pat_[A-Za-z0-9_]{20,}',
  'AKIA[0-9A-Z]{16}',
  'AIza[0-9A-Za-z_-]{35}',
  '-----BEGIN\s+(?:[A-Z0-9]+\s+)*PRIVATE\s+KEY-----',
  'eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}',
  # A bare minisign private-key marker: the words "secret" and "key" separated by
  # whitespace. Written as \s+ rather than a literal space on purpose - this file
  # has to name the phrase somewhere, and the escaped form keeps the scanner from
  # flagging its own source text when it scans itself.
  '(?i)secret\s+key',
  '(?i)password\s*[:=]\s*["'']?[A-Za-z0-9_@#$%.\-]{12,}'
)

# A raw minisign key file is "untrusted comment: <what it is>" on the first line
# and a base64 body on the second.
$miniShape = '(?m)^untrusted comment:([^\r\n]*)\r?\n([A-Za-z0-9+/=]{40,})'

# ---- known public test fixtures -------------------------------------------
#
# The scanner cannot tell a FIXTURE from a real leak, and this repo deliberately
# contains a few strings shaped exactly like credentials - their whole point is
# to prove the redaction actually works. Without an allowlist every run reports
# them, and a check that always fails is a check nobody reads (alert fatigue is
# worse than no alert).
#
# Allowlist by EXACT STRING, never by file or directory - a file-level skip would
# also hide the real leak sitting next to the fixture. Every entry must say where
# it comes from; adding one means answering "whose is it, and why is it safe".
#
# ASCII-only on purpose: PowerShell 5.1 reads .ps1 as GBK on zh-CN Windows, so a
# UTF-8 Chinese comment here corrupts the parse (hit 2026-10-20 - the script died
# with "unexpected token" and the scan silently stopped checking anything).
$knownFixtures = @(
  # The public example from the jwt.io home page: header {"alg":"HS256"},
  # payload {"sub":"1234567890"}. diaglog.rs uses it to assert the raw token
  # never reaches the digest.
  'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U',
  # A synthetic "very long access token" in diaglog.rs: right shape, invented value.
  'eyJhbGciOiJIUzI1NiJ9.very-long-access-token-value-0123456789',
  # A synthetic query-string secret in fetch.rs (the redaction test): invented value,
  # never sent anywhere. It has to be >= 32 chars to be caught by the length-based
  # redaction rule, so it looks like a credential to the scanner - hence this entry.
  'SUPERSECRETVALUE1234567890ABCDEFGH',
  # Kotlin: `storePassword = System.getenv("GRANDETTOKEN_ANDROID_STORE_PASSWORD")`.
  # The unquoted-password rule captures `System.getenv` and mistakes the env lookup
  # for a literal value. Nothing secret is stored in the file.
  'System.getenv',
  # magpie_tests.rs MASK_SECRET: invented masking-test secret, never sent anywhere.
  'sk-proj-secret1234567890abcdef',
  # masking.rs test prompt: invented password assignment used to assert masking.
  'password=mysecretpass'
)

# Skip a hit ONLY when the EXACT full fixture string appears at the match site.
# Never match on a short prefix (e.g. 24 chars of a HS256 JWT header), which would
# silently allow every real HS256 JWT through.
function Test-KnownFixture([string]$value, [string]$content, [int]$index) {
  $v = $value.Trim()
  foreach ($f in $knownFixtures) {
    if ($v -eq $f -or $v.Contains($f)) { return $true }
    if ($content) {
      $start = [Math]::Max(0, $index - 32)
      $end = [Math]::Min($content.Length, $index + $value.Length + $f.Length + 8)
      $window = $content.Substring($start, $end - $start)
      if ($window.Contains($f)) { return $true }
    }
  }
  return $false
}

if ($SelfTest) {
  $realLikeJwt = 'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9' + '.eyJzdWIiOiJyZWFsX3VzZXIifQ.' + 'realLikeSignature0123456789ABCDEF'
  $jwtLine = 'token = "' + $realLikeJwt + '"'
  $jwtCaught = $false
  foreach ($p in $patterns) {
    foreach ($m in [regex]::Matches($jwtLine, $p)) {
      if (-not (Test-KnownFixture $m.Value $jwtLine $m.Index)) {
        $jwtCaught = $true
      }
    }
  }
  if (-not $jwtCaught) {
    Write-Host 'FAIL self-test: real-shaped HS256 JWT was not flagged'
    exit 1
  }
  $fixtureLine = 'token = "' + $knownFixtures[0] + '"'
  foreach ($p in $patterns) {
    foreach ($m in [regex]::Matches($fixtureLine, $p)) {
      if (-not (Test-KnownFixture $m.Value $fixtureLine $m.Index)) {
        Write-Host 'FAIL self-test: known JWT fixture was not allowed'
        exit 1
      }
    }
  }
  if (-not (Get-KeyNameReason 'release-password.dpapi' '\release-password.dpapi')) {
    Write-Host 'FAIL self-test: .dpapi file was not flagged'
    exit 1
  }
  if (Get-KeyNameReason 'scan-secrets.ps1' '/build/scan-secrets.ps1') {
    Write-Host 'FAIL self-test: POSIX relative path allowlist failed'
    exit 1
  }
  # Verify PEM private key, Google API key, and gho_ OAuth token are caught (R1-P3-02).
  $extraSamples = @(
    ('-----BEGIN ' + 'PRIVATE' + ' KEY-----'),
    ('AIza' + '0123456789abcdefghijklmnopqrstuvwxyzABC'),
    ('gho_' + '0123456789abcdefghijklmnopqrstuvwxyz')
  )
  foreach ($sample in $extraSamples) {
    $hit = $false
    foreach ($p in $patterns) {
      if ([regex]::IsMatch($sample, $p)) { $hit = $true; break }
    }
    if (-not $hit) {
      Write-Host "FAIL self-test: extra secret pattern missed sample"
      exit 1
    }
  }
  # Verify explicit UTF-8 file read catches an sk- token adjacent to multibyte CJK text (R1-P2-24).
  $tmpUtf8 = Join-Path ([System.IO.Path]::GetTempPath()) ("scan-secrets-utf8-{0}.txt" -f [guid]::NewGuid().ToString('N'))
  try {
    $cjk = ([char]0x4E2D) + ([char]0x6587) + ([char]0x5BC6) + ([char]0x94A5)
    $fakeSk = 'sk-' + 'AbCdEfGhIjKlMnOpQrStUvWxYz0123456789'
    [System.IO.File]::WriteAllText($tmpUtf8, ($cjk + ' ' + $fakeSk), [System.Text.UTF8Encoding]::new($false))
    $readBack = [System.IO.File]::ReadAllText($tmpUtf8, [System.Text.UTF8Encoding]::new($false))
    $skCaught = $false
    foreach ($p in $patterns) {
      foreach ($m in [regex]::Matches($readBack, $p)) {
        if (-not (Test-KnownFixture $m.Value $readBack $m.Index)) { $skCaught = $true }
      }
    }
    if (-not $skCaught) {
      Write-Host 'FAIL self-test: UTF-8 multibyte + sk- token was not flagged'
      exit 1
    }
  } finally {
    Remove-Item -LiteralPath $tmpUtf8 -Force -ErrorAction SilentlyContinue
  }
  Write-Host 'PASS scan-secrets self-test'
  exit 0
}

# The same key as Tauri takes it (TAURI_SIGNING_PRIVATE_KEY): base64 of the WHOLE
# file. Public and private keys share the base64 of "untrusted comment: minisign"
# - which is why an earlier version of this script refused to match that prefix at
# all - so match the rest of the comment, where the two differ:
#   ...IHB1YmxpYyBrZXk6             -> public key; this one IS committed on
#                                      purpose, inside app/src-tauri/tauri.conf.json
#   ...IHNlY3JldCBrZXk              -> minisign private key, unencrypted
#   ...IGVuY3J5cHRlZCBzZWNyZXQga2V5 -> minisign private key, encrypted
# The prefix is assembled from two pieces so this file's own text never contains a
# complete pattern (the scanner would otherwise flag itself).
$miniB64 = 'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWdu'
$miniB64Keys = @(
  ($miniB64 + 'IGVuY3J5cHRlZCBzZWNyZXQga2V5'),
  ($miniB64 + 'IHNlY3JldCBrZXk')
)

# The scan output must stay identifiable without becoming a second usable copy:
# the old code echoed the whole match (capped at 70 chars - still longer than a
# GitHub PAT, whose pattern is exactly 40), so whatever captured this stdout (CI
# log, terminal scrollback, a pasted bug report) held a cleartext credential.
# Show a 6-character prefix plus the length, and say the value was withheld.
function Get-Preview([string]$value) {
  if (-not $value) { return '<empty>' }
  if ($value.Length -le 8) { return ('<{0} chars, value withheld>' -f $value.Length) }
  return ('{0}... [{1} chars total, value withheld]' -f $value.Substring(0, 6), $value.Length)
}

# Keep the historical "HIT  <path>  ::  <detail>" output format.
function Show-Hit([string]$rel, [string]$detail) {
  Write-Host ("HIT  {0}  ::  {1}" -f $rel, $detail)
}

$hits = 0
$skipped = 0
foreach ($f in $files) {
  # $files may hold FileInfo (whitelist path) or plain strings (git ls-files path)
  $full = if ($f -is [string]) { $f } else { $f.FullName }
  $rel = $full.Replace($root, '')

  # (a) filename/shape check first: it must not depend on readable content.
  $why = Get-KeyNameReason ([System.IO.Path]::GetFileName($full)) $rel
  if ($why) {
    Show-Hit $rel ("file name looks like key material ({0})" -f $why)
    $hits++
  }

  # (b) content checks (explicit UTF-8 read so PS 5.1 does not corrupt multibyte chars into ANSI and miss sk- tokens; R1-P2-24)
  $c = try { [System.IO.File]::ReadAllText($full, [System.Text.UTF8Encoding]::new($false)) } catch { $null }
  if (-not $c) { continue }
  foreach ($p in $patterns) {
    foreach ($m in [regex]::Matches($c, $p)) {
      if (Test-KnownFixture $m.Value $c $m.Index) {
        $skipped++
        continue
      }
      Show-Hit $rel (Get-Preview $m.Value)
      $hits++
    }
  }

  # (c) minisign key material in text form. A minisign PUBLIC key box decodes to
  # 42 bytes; every private-key box is at least 100 (106 unencrypted, more when
  # encrypted). That shape test, plus the comment wording, is what separates a
  # leaked private key from the public key that legitimately lives in
  # tauri.conf.json - and that public key is a base64 blob inside JSON, so it has
  # no "untrusted comment:" LINE for this check to match in the first place.
  foreach ($m in [regex]::Matches($c, $miniShape)) {
    $comment = $m.Groups[1].Value
    $decoded = -1
    try { $decoded = [Convert]::FromBase64String($m.Groups[2].Value).Length } catch { $decoded = -1 }
    if ($decoded -ge 100 -or $comment -match '(?i)secret' -or $comment -match '(?i)private') {
      Show-Hit $rel ("minisign key file (comment '{0}', body {1} bytes decoded)" -f $comment, $decoded)
      $hits++
    }
  }
  foreach ($p in $miniB64Keys) {
    if ($c.Contains($p)) {
      Show-Hit $rel "base64 minisign private key (TAURI_SIGNING_PRIVATE_KEY form, value withheld)"
      $hits++
    }
  }
}

Write-Host ""
# Report skipped fixtures too - never silently. Otherwise the allowlist becomes an
# invisible hole: if someone ever adds a real token to that list, the output looks
# exactly the same.
if ($skipped -gt 0) {
  Write-Host ("skipped {0} known test fixture(s) (see `$knownFixtures in this script)" -f $skipped)
}
if ($files.Count -eq 0) {
  Write-Host 'FAIL no files scanned - refusing to report CLEAN.'
  exit 2
}
if ($hits -eq 0) {
  Write-Host "CLEAN - no credential-like strings found."
} else {
  Write-Host ("FOUND {0} potential credential(s). Review before pushing." -f $hits)
  exit 1
}
