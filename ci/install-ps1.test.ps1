# Tests of `site/install.ps1` (plan P5, Task 12; D8 and its conditions 1 to 6, D9; spec 5.2).
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File ci/install-ps1.test.ps1
#
# Windows PowerShell 5.1, no Pester. The script runs as `irm <site>/install.ps1 | iex` runs it, in
# a child powershell.exe whose LOCALAPPDATA, APPDATA, TEMP and TMP are folders of the test, against
# a fake release that this file serves on 127.0.0.1. The installer of that release is a stand-in
# compiled here: it logs its arguments and writes a fake Jarvis.exe into LOCALAPPDATA\Jarvis.
# Cases that need another Smart App Control state, another processor or an elevated window load
# the script's functions without its last line, replace the one function that reads the fact, and
# call Install-Jarvis. Nothing here downloads a real release or touches the user's own install.
# This file is ASCII only, as Windows PowerShell 5.1 reads a file without a BOM as ANSI.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Root = Split-Path -Parent $PSScriptRoot
$ScriptPath = Join-Path $Root 'site\install.ps1'
$Slug = 'owner-x/jarvis'
$Placeholder = '__JARVIS_SLUG__'
$Setup = 'Jarvis_0.7.0_x64-setup.exe'
$Dots = [string][char]0x2026
$Sentence = 'Smart App Control blocks apps without a certificate. Turn it off in Windows Security, or install Jarvis in WSL.'
$Shell = Join-Path $PSHOME 'powershell.exe'
$Work = Join-Path ([IO.Path]::GetTempPath()) ('jarvis-ps1-test-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $Work | Out-Null

$Text = ''
if (Test-Path -LiteralPath $ScriptPath) { $Text = [IO.File]::ReadAllText($ScriptPath) }
# The script as the install page serves it: the slug filled in.
$Served = $Text.Replace($Placeholder, $Slug)
$ProcessElevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
  [Security.Principal.WindowsBuiltInRole]::Administrator)

# --- The runner -------------------------------------------------------------------------------

$Results = New-Object System.Collections.Generic.List[object]
$Started = New-Object System.Collections.Generic.List[object]

function Test-It([string]$Name, [scriptblock]$Body) {
  try {
    & $Body
    $Results.Add([pscustomobject]@{ Name = $Name; Ok = $true })
    Write-Host "ok - $Name"
  } catch {
    $Results.Add([pscustomobject]@{ Name = $Name; Ok = $false })
    Write-Host "not ok - $Name" -ForegroundColor Red
    Write-Host ("  " + ($_.Exception.Message -replace "`n", "`n  "))
  }
}

function Assert-True($Condition, [string]$Message) {
  if (-not $Condition) { throw "expected: $Message" }
}

function Assert-Equal($Actual, $Expected, [string]$Message) {
  if ("$Actual" -cne "$Expected") { throw "$Message`nexpected: $Expected`nactual:   $Actual" }
}

function Assert-Has([string]$Text, [string]$Part) {
  if (-not $Text.Contains($Part)) { throw "missing <$Part> in:`n$Text" }
}

function Assert-HasNot([string]$Text, [string]$Part) {
  if ($Text.Contains($Part)) { throw "unexpected <$Part> in:`n$Text" }
}

# --- The fake installer and app ---------------------------------------------------------------

$FakeSource = @'
using System;
using System.Diagnostics;
using System.IO;
using System.Security.Principal;
using System.Threading;

public static class FakeJarvis {
  static void Log(string line) {
    string log = Environment.GetEnvironmentVariable("FAKE_LOG");
    if (!string.IsNullOrEmpty(log)) File.AppendAllText(log, line + "\r\n");
  }

  public static int Main(string[] args) {
    string self = Process.GetCurrentProcess().MainModule.FileName;
    string name = Path.GetFileName(self);
    if (args.Length >= 2 && args[0] == "--sleep") {
      Thread.Sleep(int.Parse(args[1]) * 1000);
      return 0;
    }
    if (!name.EndsWith("-setup.exe")) {
      Log("app " + string.Join(" ", args));
      return 0;
    }
    bool elevated = new WindowsPrincipal(WindowsIdentity.GetCurrent()).IsInRole(WindowsBuiltInRole.Administrator);
    Log("setup " + string.Join(" ", args));
    Log("setup-self " + self);
    Log("setup-cwd " + Environment.CurrentDirectory);
    Log("setup-elevated " + elevated);
    string code = Environment.GetEnvironmentVariable("FAKE_SETUP_EXIT");
    if (!string.IsNullOrEmpty(code)) return int.Parse(code);
    string dir = Path.Combine(Environment.GetEnvironmentVariable("LOCALAPPDATA"), "Jarvis");
    Directory.CreateDirectory(dir);
    try {
      File.Copy(self, Path.Combine(dir, "Jarvis.exe"), true);
    } catch (IOException e) {
      Log("setup-locked " + e.Message);
      return 2;
    }
    File.WriteAllText(Path.Combine(dir, "installed-from.txt"), name);
    return 0;
  }
}
'@
$Fake = Join-Path $Work 'fake.exe'
Add-Type -TypeDefinition $FakeSource -OutputAssembly $Fake -OutputType ConsoleApplication
$FakeBytes = [IO.File]::ReadAllBytes($Fake)

function Get-Sha256([byte[]]$Bytes) {
  $sha = [Security.Cryptography.SHA256]::Create()
  try { return (-join ($sha.ComputeHash($Bytes) | ForEach-Object { $_.ToString('x2') })) } finally { $sha.Dispose() }
}

# --- The fake release, served on 127.0.0.1 ----------------------------------------------------

$Routes = [hashtable]::Synchronized(@{})
$Requests = [Collections.ArrayList]::Synchronized((New-Object Collections.ArrayList))
$Listener = New-Object Net.Sockets.TcpListener ([Net.IPAddress]::Loopback, 0)
$Listener.Start()
$Port = $Listener.LocalEndpoint.Port
$Server = [powershell]::Create()
[void]$Server.AddScript({
  param($Listener, $Routes, $Requests)
  while ($true) {
    try { $client = $Listener.AcceptTcpClient() } catch { break }
    try {
      $stream = $client.GetStream()
      $reader = New-Object IO.StreamReader ($stream, [Text.Encoding]::ASCII)
      $first = $reader.ReadLine()
      while ($reader.ReadLine()) { }
      $path = ($first -split ' ')[1]
      [void]$Requests.Add($path)
      $route = $Routes[$path]
      $code = 200
      $extra = ''
      $body = [byte[]]@()
      $length = 0
      if ($null -eq $route) {
        $code = 404
        $body = [Text.Encoding]::ASCII.GetBytes('not found')
        $length = $body.Length
      } elseif ($route.ContainsKey('Location')) {
        $code = 302
        $extra = "Location: $($route.Location)`r`n"
      } else {
        $body = [byte[]]$route.Body
        $length = $body.Length
        # A cut connection: the length says the whole file, half of it comes.
        if ($route.ContainsKey('Cut')) { $body = [byte[]]$body[0..([int]($body.Length / 2))] }
      }
      $head = "HTTP/1.1 $code X`r`nContent-Type: text/plain; charset=utf-8`r`nContent-Length: $length`r`n$extra" + "Connection: close`r`n`r`n"
      $bytes = [Text.Encoding]::ASCII.GetBytes($head)
      $stream.Write($bytes, 0, $bytes.Length)
      if ($body.Length -gt 0) { $stream.Write($body, 0, $body.Length) }
      $stream.Flush()
    } catch {
    } finally {
      $client.Close()
    }
  }
}).AddArgument($Listener).AddArgument($Routes).AddArgument($Requests)
$ServerRun = $Server.BeginInvoke()
$Address = "http://127.0.0.1:$Port"
$Routes['/install.ps1'] = @{ Body = [Text.Encoding]::UTF8.GetBytes($Served) }

# The release of a case under /<case>/: the installer stand-in and SHA256SUMS with a line for
# each bundle. `Sums` replaces SHA256SUMS' text; `NoSums` serves none; `Cut` cuts the installer.
function Set-Release {
  param([string]$Case, [string]$Version = '0.7.0', [string]$Sums, [switch]$NoSums, [switch]$Cut)
  $name = "Jarvis_${Version}_x64-setup.exe"
  $hash = Get-Sha256 $FakeBytes
  $route = @{ Body = $FakeBytes }
  if ($Cut) { $route.Cut = $true }
  $Routes["/$Case/$name"] = $route
  if (-not $PSBoundParameters.ContainsKey('Sums')) {
    $other = '1' * 64
    $Sums = "$other  Jarvis_${Version}_aarch64.app.tar.gz`n$other  Jarvis_${Version}_amd64.AppImage`n" +
      "$hash  $name`n$other  Jarvis_${Version}_x64_en-US.msi`n"
  }
  if (-not $NoSums) { $Routes["/$Case/SHA256SUMS"] = @{ Body = [Text.Encoding]::UTF8.GetBytes($Sums) } }
  return $hash
}

function Get-CaseRequests([string]$Case) {
  return @($Requests.ToArray() | Where-Object { $_.StartsWith("/$Case/") })
}

# --- A run of the script ----------------------------------------------------------------------

# Runs the script in a child powershell.exe with a home of its own. `Before` is PowerShell that
# runs after the functions are loaded and before Install-Jarvis (a replaced function), `After`
# after it. `Plain`
# runs `irm | iex` as a user does. By default the window reads as not elevated and Smart App
# Control as off, so the runner's own state does not decide a case.
function Invoke-Install {
  param([string]$Case, [hashtable]$Env = @{}, [string]$Before = '', [string]$After = '', [switch]$Plain, [switch]$Keep)
  $caseDir = Join-Path $Work $Case
  $local = Join-Path $caseDir 'local'
  $roaming = Join-Path $caseDir 'roaming'
  $temp = Join-Path $caseDir 'temp'
  foreach ($dir in $local, $roaming, $temp) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
  $log = Join-Path $caseDir 'fake.log'
  if (-not $Keep) { Set-Content -LiteralPath $log -Value $null }
  $defaults = "function Test-JarvisElevated { `$false }`nfunction Read-JarvisSmartAppControl { 0 }`n"
  if ($Plain) {
    $body = 'irm $env:FAKE_SCRIPT | iex'
  } else {
    $body = @"
`$text = irm `$env:FAKE_SCRIPT
`$cut = `$text.TrimEnd().LastIndexOf("``n")
. ([scriptblock]::Create(`$text.Substring(0, `$cut)))
$defaults
$Before
Install-Jarvis
`$code = `$LASTEXITCODE
$After
`$global:LASTEXITCODE = `$code
"@
  }
  $harness = Join-Path $caseDir 'harness.ps1'
  [IO.File]::WriteAllText($harness, "[Console]::OutputEncoding = [Text.Encoding]::UTF8`n`$global:LASTEXITCODE = 99`n$body`nexit `$LASTEXITCODE`n")
  $info = New-Object Diagnostics.ProcessStartInfo
  $info.FileName = $Shell
  $info.Arguments = "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$harness`""
  $info.UseShellExecute = $false
  $info.RedirectStandardOutput = $true
  $info.RedirectStandardError = $true
  $info.StandardOutputEncoding = [Text.Encoding]::UTF8
  $info.StandardErrorEncoding = [Text.Encoding]::UTF8
  $vars = @{
    LOCALAPPDATA = $local; APPDATA = $roaming; TEMP = $temp; TMP = $temp; FAKE_LOG = $log
    FAKE_SCRIPT = "$Address/install.ps1"; JARVIS_INSTALL_BASE = "$Address/$Case"; JARVIS_RELEASES = $null
  }
  foreach ($key in $Env.Keys) { $vars[$key] = $Env[$key] }
  foreach ($key in $vars.Keys) {
    if ($info.EnvironmentVariables.ContainsKey($key)) { $info.EnvironmentVariables.Remove($key) }
    if ($null -ne $vars[$key]) { $info.EnvironmentVariables[$key] = $vars[$key] }
  }
  $process = [Diagnostics.Process]::Start($info)
  $out = $process.StandardOutput.ReadToEndAsync()
  $err = $process.StandardError.ReadToEndAsync()
  if (-not $process.WaitForExit(180000)) { $process.Kill(); throw "the script did not end in 180 s" }
  $process.WaitForExit()
  return [pscustomobject]@{
    Code = $process.ExitCode
    Out = ($out.Result + $err.Result) -replace "`r", ''
    Log = (Get-Content -LiteralPath $log -ErrorAction SilentlyContinue) -join "`n"
    Requests = Get-CaseRequests $Case
    Local = $local
    Roaming = $roaming
    Temp = $temp
  }
}

# What changed in a run's home: every path in LOCALAPPDATA but PowerShell's own cache folder
# (`Microsoft\`), and every item in TEMP whose name starts with "jarvis".
function Get-Changes($Run) {
  $local = @(Get-ChildItem -LiteralPath $Run.Local -Recurse -Force | ForEach-Object { $_.FullName.Substring($Run.Local.Length + 1) } |
    Where-Object { -not $_.StartsWith('Microsoft') } | Sort-Object)
  $temp = @(Get-ChildItem -LiteralPath $Run.Temp -Force | Where-Object { $_.Name -like 'jarvis*' } | ForEach-Object { 'temp\' + $_.Name })
  return @($local + $temp)
}

function Assert-NothingChanged($Run) {
  $changes = @(Get-Changes $Run)
  Assert-Equal ($changes -join ', ') '' 'no file installed and no temp folder left'
  Assert-HasNot $Run.Log 'setup '
  Assert-Has $Run.Out 'Nothing was changed.'
  Assert-True ($Run.Code -ne 0) "a stop ends with a code that is not 0 (got $($Run.Code))"
}

function Assert-Installed($Run, [string]$Name = $Setup) {
  Assert-Equal $Run.Code 0 "the exit code (output:`n$($Run.Out))"
  Assert-Equal (Get-Content -LiteralPath (Join-Path $Run.Local 'Jarvis\installed-from.txt')) $Name 'the installer that ran'
  Assert-Has $Run.Out 'Done. Jarvis updates itself from now on.'
}

# Starts the fake exe at `Path` (copied there) with `Arguments`, and remembers it for the end.
function Start-Fake([string]$Path, [string[]]$Arguments) {
  New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Path) | Out-Null
  Copy-Item -LiteralPath $Fake -Destination $Path -Force
  $quoted = $Arguments | ForEach-Object { '"' + $_ + '"' }
  $process = Start-Process -FilePath $Path -ArgumentList $quoted -PassThru -WindowStyle Hidden
  $Started.Add($process)
  return $process
}

# The script's functions, loaded into this test (the last line, the call, left out).
$Loaded = $false
if ($Served) {
  $cut = $Served.TrimEnd().LastIndexOf("`n")
  . ([scriptblock]::Create($Served.Substring(0, $cut)))
  $Loaded = $true
}

function Assert-Stops([scriptblock]$Body, [string]$Part) {
  $caught = $null
  try { & $Body } catch { $caught = $_.Exception }
  Assert-True ($null -ne $caught) "a stop with <$Part>"
  Assert-Has $caught.Message $Part
}

# --- The cases --------------------------------------------------------------------------------

try {
  Test-It 'the_script_is_ascii_and_loads' {
    Assert-True $Loaded 'site/install.ps1 exists'
    Assert-True ($Text -cmatch '^[\x09\x0a\x20-\x7e]*$') 'ASCII only (Windows PowerShell 5.1 reads a file without a BOM as ANSI)'
  }

  Test-It 'an_irm_iex_run_installs_per_user_and_says_the_board_lines' {
    $hash = Set-Release -Case plain
    $run = Invoke-Install -Case plain -Plain
    if ($ProcessElevated) {
      Assert-Has $run.Out 'do not run this as administrator'
      Assert-NothingChanged $run
      return
    }
    Assert-Installed $run
    Assert-Has $run.Out "Installing from $Address/plain"
    Assert-Has $run.Out "Jarvis v0.7.0 for Windows (x64)"
    Assert-Has $run.Out "Downloading$Dots done"
    Assert-Has $run.Out "Checking the download$Dots ok"
    Assert-Equal ((Get-Changes $run) -join ', ') 'Jarvis, Jarvis\installed-from.txt, Jarvis\Jarvis.exe' 'only what the installer wrote'
    Assert-True ($hash.Length -eq 64) 'a hash'
  }

  Test-It 'smart_app_control_on_stops_with_the_sentence' {
    $null = Set-Release -Case sacon
    $run = Invoke-Install -Case sacon -Before 'function Read-JarvisSmartAppControl { 1 }'
    Assert-Has $run.Out "Stopped: $Sentence"
    Assert-NothingChanged $run
    Assert-Equal ($run.Requests -join ', ') '' 'no download'
    # The value of Defender's own status reads the same.
    $run = Invoke-Install -Case sacon -Before "function Read-JarvisSmartAppControl { 'On' }"
    Assert-Has $run.Out "Stopped: $Sentence"
    Assert-NothingChanged $run
  }

  Test-It 'smart_app_control_in_evaluation_stops_too' {
    $null = Set-Release -Case saceval
    foreach ($value in '2', "'Eval'") {
      $run = Invoke-Install -Case saceval -Before "function Read-JarvisSmartAppControl { $value }"
      Assert-Has $run.Out 'Smart App Control is in evaluation mode'
      Assert-Has $run.Out $Sentence
      Assert-NothingChanged $run
      Assert-Equal ($run.Requests -join ', ') '' 'no download'
    }
  }

  Test-It 'an_unreadable_state_goes_on_and_says_so' {
    # This machine's own read works without admin (C6) and gives a state.
    Assert-True ((Get-JarvisSmartAppControl) -in 'Off', 'On', 'Eval', 'Unknown') 'a state from the real read'
    $null = Set-Release -Case sacunknown
    $run = Invoke-Install -Case sacunknown -Before "function Read-JarvisSmartAppControl { throw 'no access' }"
    Assert-Has $run.Out 'Jarvis could not read whether Smart App Control is on.'
    Assert-Installed $run
    foreach ($raw in @($null, 3, 'Strange')) {
      function Read-JarvisSmartAppControl { $raw }
      Assert-Equal (Get-JarvisSmartAppControl) 'Unknown' "the state of <$raw>"
    }
    $pairs = @{ '0' = 'Off'; 'Off' = 'Off'; '1' = 'On'; 'On' = 'On'; '2' = 'Eval'; 'Eval' = 'Eval' }
    foreach ($raw in $pairs.Keys) {
      function Read-JarvisSmartAppControl { $raw }
      Assert-Equal (Get-JarvisSmartAppControl) $pairs[$raw] "the state of <$raw>"
    }
  }

  Test-It 'arm64_windows_says_not_supported' {
    $null = Set-Release -Case arm
    foreach ($machine in 'ARM64', 'x86') {
      $run = Invoke-Install -Case arm -Before "function Get-JarvisMachine { '$machine' }"
      Assert-Has $run.Out "Jarvis does not run on this machine (Windows $machine)."
      Assert-Has $run.Out 'Stopped: Jarvis needs Windows on x64.'
      Assert-NothingChanged $run
      Assert-Equal ($run.Requests -join ', ') '' 'no download'
    }
    Assert-Equal (Get-JarvisMachine) 'AMD64' "this machine's processor, read from the system, not this process"
  }

  Test-It 'a_checksum_that_differs_changes_nothing' {
    $null = Set-Release -Case badsum -Sums ("$('0' * 64)  $Setup`n")
    $run = Invoke-Install -Case badsum
    Assert-Has $run.Out "Checking the download$Dots failed"
    Assert-Has $run.Out "Stopped: the download does not match the release's checksum."
    Assert-NothingChanged $run
  }

  Test-It 'no_sha256sums_or_no_line_stops_and_changes_nothing' {
    $null = Set-Release -Case nosums -NoSums
    $run = Invoke-Install -Case nosums
    Assert-Has $run.Out "Stopped: the release's checksums could not be read from $Address/nosums/SHA256SUMS."
    Assert-NothingChanged $run
    Assert-Equal ($run.Requests -join ', ') '/nosums/SHA256SUMS' 'no installer download'
    $other = '1' * 64
    $null = Set-Release -Case noline -Sums "$other  Jarvis_0.7.0_amd64.AppImage`n"
    $run = Invoke-Install -Case noline
    Assert-Has $run.Out "Stopped: the release's checksums have 0 lines for this machine's file, not one."
    Assert-NothingChanged $run
    $null = Set-Release -Case twolines -Sums "$other  $Setup`n$other  Jarvis_0.7.1_x64-setup.exe`n"
    $run = Invoke-Install -Case twolines
    Assert-Has $run.Out "Stopped: the release's checksums have 2 lines for this machine's file, not one."
    Assert-NothingChanged $run
  }

  Test-It 'a_line_that_only_contains_the_file_name_does_not_match' {
    $hash = 'a' * 64
    $misses = @(
      "$hash  $Setup.bak", "$hash  x$Setup", "$hash  dir/$Setup", "$hash  dir\$Setup", "$hash $Setup",
      "$('A' * 64)  $Setup", "$('a' * 63)  $Setup", "$('a' * 65)  $Setup", $Setup, "$Setup  $hash",
      "$hash  Jarvis_0.7.0_X64-SETUP.EXE", "$hash  Jarvis_0.7.0_x64_en-US.msi", "$hash  Jarvis_0.7_x64-setup.exe",
      "$hash  Jarvis_0.7.0-beta.1_x64-setup.exe", "$hash  $Setup`r", " $hash  $Setup", "$hash  $Setup "
    )
    foreach ($line in $misses) {
      Assert-Equal (@(Find-JarvisLine "$line`n").Count) 0 "no match for <$line>"
    }
    $found = @(Find-JarvisLine "$hash  $Setup`n")
    Assert-Equal $found.Count 1 'the exact line'
    Assert-Equal $found[0].Hash $hash 'its hash'
    Assert-Equal $found[0].Name $Setup 'its name'
    Assert-Equal (@(Find-JarvisLine "$hash *$Setup").Count) 1 'the binary form'
    $null = Set-Release -Case nearmiss -Sums ("$hash  x$Setup`n$hash  $Setup.bak`n")
    $run = Invoke-Install -Case nearmiss
    Assert-Has $run.Out "have 0 lines for this machine's file"
    Assert-NothingChanged $run
  }

  Test-It 'tls_1_2_is_set_before_the_first_download' {
    $null = Set-Release -Case tls
    $before = @'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls
$real = ${function:Save-JarvisFile}
function Save-JarvisFile { param($Url, $Path, $Slug) Add-Content -LiteralPath $env:FAKE_LOG -Value "tls $([Net.ServicePointManager]::SecurityProtocol)"; & $real -Url $Url -Path $Path -Slug $Slug }
'@
    $run = Invoke-Install -Case tls -Before $before
    Assert-Installed $run
    Assert-Equal (($run.Log -split "`n") | Where-Object { $_.StartsWith('tls ') } | Select-Object -First 1) 'tls Tls12' 'TLS 1.2 at the first download'
    # In the text: the first statement of Install-Jarvis sets it; nothing sets an older protocol
    # or turns off the certificate check.
    $ast = [Management.Automation.Language.Parser]::ParseInput($Text, [ref]$null, [ref]$null)
    $main = $ast.Find({ param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Install-Jarvis' }, $false)
    $first = $main.Body.EndBlock.Statements | Select-Object -First 2 | ForEach-Object { $_.Extent.Text }
    Assert-True (($first -join "`n") -cmatch '\[Net\.ServicePointManager\]::SecurityProtocol = \[Net\.SecurityProtocolType\]::Tls12') 'Tls12 set in the first two statements'
    foreach ($bad in 'Ssl3', 'Tls11', '::Tls ', 'SkipCertificateCheck', 'CheckCertificateRevocationList') {
      Assert-HasNot $Text $bad
    }
  }

  Test-It 'a_download_url_outside_github_releases_is_refused' {
    $good = "https://github.com/$Slug/releases/latest/download/SHA256SUMS"
    Assert-True (Test-JarvisAddress $good $Slug) 'the release folder'
    Assert-True (Test-JarvisAddress "https://github.com/$Slug/releases/download/v0.7.0/$Setup" $Slug) 'a tagged release'
    $bad = @(
      "https://github.com/other/jarvis/releases/latest/download/SHA256SUMS",
      "https://github.com/$Slug/archive/main.zip", "https://github.com/$Slug/releasesX/a",
      "https://github.com.example.com/$Slug/releases/a", "https://user@github.com/$Slug/releases/a",
      "https://github.com/$Slug/releases/a?x=1", "https://github.com/$Slug/releases/a#x",
      "https://github.com/$Slug/releases/%2e%2e/a", "https://github.com/$Slug/releases/../../a",
      "https://github.com/$Slug/releases/a b", "https://github.com/$Slug/releases/a\b",
      "HTTPS://github.com/$Slug/releases/a", "ftp://github.com/$Slug/releases/a",
      "https://github.com/$Slug/releases/a`n"
    )
    foreach ($url in $bad) { Assert-True (-not (Test-JarvisAddress $url $Slug)) "refused: <$url>" }
    # With the slug not filled in, no https address passes.
    Assert-True (-not (Test-JarvisAddress "https://github.com/$Placeholder/releases/a" $Placeholder)) 'the placeholder'
    $run = Invoke-Install -Case outside -Env @{ JARVIS_INSTALL_BASE = $null; JARVIS_RELEASES = 'https://example.com/x' }
    Assert-Has $run.Out 'Stopped: the address https://example.com/x is not a Jarvis release on GitHub.'
    Assert-NothingChanged $run
    # A redirect is followed to https only.
    $Routes['/redirect/SHA256SUMS'] = @{ Location = "$Address/elsewhere/SHA256SUMS" }
    $run = Invoke-Install -Case redirect
    Assert-Has $run.Out "Stopped: the release redirected to $Address/elsewhere/SHA256SUMS, which is not HTTPS."
    Assert-NothingChanged $run
    Assert-Equal ((Get-CaseRequests elsewhere) -join ', ') '' 'the http redirect not followed'
    Assert-True (Test-JarvisRedirect 'https://release-assets.githubusercontent.com/x') 'https anywhere'
    Assert-True (-not (Test-JarvisRedirect 'http://github.com/x')) 'never http'
    Assert-True (-not (Test-JarvisRedirect 'file:///C:/x')) 'never file'
  }

  Test-It 'plain_http_is_refused_except_on_localhost' {
    foreach ($url in "http://127.0.0.1:8080/r/SHA256SUMS", "http://localhost:8080/r/SHA256SUMS", "http://127.0.0.1/r/a") {
      Assert-True (Test-JarvisAddress $url $Slug) "allowed: <$url>"
    }
    $bad = @(
      "http://127.0.0.2/r/a", "http://localhost.example.com/r/a", "http://127.0.0.1:p@example.com/r/a",
      "http://127.0.0.1.example.com/r/a", "http://[::1]/r/a", "http://github.com/$Slug/releases/a",
      "http://127.0.0.1", "http://LOCALHOST/r/a"
    )
    foreach ($url in $bad) { Assert-True (-not (Test-JarvisAddress $url $Slug)) "refused: <$url>" }
    $run = Invoke-Install -Case http -Env @{ JARVIS_INSTALL_BASE = 'http://127.0.0.2:9/x' }
    Assert-Has $run.Out 'Stopped: the address http://127.0.0.2:9/x is not a Jarvis release on GitHub.'
    Assert-NothingChanged $run
  }

  Test-It 'an_override_prints_the_address_it_installs_from' {
    $null = Set-Release -Case override
    $run = Invoke-Install -Case override -Env @{ JARVIS_INSTALL_BASE = $null; JARVIS_RELEASES = "$Address/override/" }
    Assert-Has $run.Out "Installing from $Address/override`n"
    Assert-Installed $run
  }

  Test-It 'a_cut_script_runs_nothing' {
    # The text: only function definitions, then the call alone on the last line.
    $ast = [Management.Automation.Language.Parser]::ParseInput($Text, [ref]$null, [ref]$null)
    $top = @($ast.EndBlock.Statements)
    $calls = @($top | Where-Object { $_ -isnot [Management.Automation.Language.FunctionDefinitionAst] })
    Assert-Equal (($calls | ForEach-Object { $_.Extent.Text }) -join ', ') 'Install-Jarvis' 'one statement that is not a function'
    Assert-True ($null -eq $ast.ParamBlock -and $null -eq $ast.BeginBlock -and $null -eq $ast.ProcessBlock) 'no other block'
    $lines = $Served.TrimEnd() -split "`n"
    Assert-Equal $lines[-1] 'Install-Jarvis' 'the last line'
    # Each cut (after each line, inside each line, inside the last line) in a new runspace whose
    # commands that act are fakes that log: none of them runs, and no download is asked for.
    $fakes = 'New-Item', 'Remove-Item', 'Start-Process', 'Stop-Process', 'Get-Process', 'Get-FileHash', 'Get-ItemProperty',
      'Get-MpComputerStatus', 'Write-Host', 'Invoke-WebRequest', 'Invoke-RestMethod', 'Copy-Item', 'Move-Item', 'Set-Content', 'Start-Sleep'
    $stubs = ($fakes | ForEach-Object { "function $_ { [void]`$global:Calls.Add('$_') }" }) -join "`n"
    $cuts = New-Object System.Collections.Generic.List[string]
    $done = ''
    foreach ($line in $lines) {
      $cuts.Add($done + $line.Substring(0, [int][Math]::Floor($line.Length / 2)))
      $done = $done + $line + "`n"
      $cuts.Add($done)
    }
    $body = $lines[0..($lines.Count - 2)] -join "`n"
    for ($k = 1; $k -lt 'Install-Jarvis'.Length; $k++) { $cuts.Add($body + "`n" + 'Install-Jarvis'.Substring(0, $k)) }
    $saved = $env:JARVIS_INSTALL_BASE
    $env:JARVIS_INSTALL_BASE = "$Address/cut"
    try {
      $runCut = {
        param([string]$Part)
        $shell = [powershell]::Create()
        try {
          [void]$shell.AddScript("`$global:Calls = New-Object Collections.ArrayList`n$stubs`n").AddScript({ param($t) try { Invoke-Expression $t } catch { } }).AddArgument($Part)
          [void]$shell.Invoke()
          return @($shell.Runspace.SessionStateProxy.GetVariable('Calls'))
        } finally { $shell.Dispose() }
      }
      foreach ($part in $cuts) {
        if ($part.TrimEnd() -ceq $Served.TrimEnd()) { continue }
        $ran = @(& $runCut $part)
        if ($ran.Count -gt 0) { throw "a cut ran $($ran -join ', '):`n...$($part.Substring([Math]::Max(0, $part.Length - 200)))" }
      }
      Assert-Equal ((Get-CaseRequests cut) -join ', ') '' 'no download from a cut script'
      # The whole text, run the same way, does call them: the check sees a run.
      Assert-True (@(& $runCut $Served).Count -gt 0) 'the whole script runs commands'
    } finally { $env:JARVIS_INSTALL_BASE = $saved }
  }

  Test-It 'the_installer_runs_from_a_new_temp_folder_after_the_check' {
    $null = Set-Release -Case temp
    $before = @'
function Get-FileHash { param($LiteralPath, $Algorithm) Add-Content -LiteralPath $env:FAKE_LOG -Value 'check'; Microsoft.PowerShell.Utility\Get-FileHash -LiteralPath $LiteralPath -Algorithm $Algorithm }
'@
    $run = Invoke-Install -Case temp -Before $before
    Assert-Installed $run
    $log = $run.Log -split "`n"
    $check = [array]::IndexOf($log, 'check')
    $setupAt = [array]::IndexOf($log, "setup /S /R")
    Assert-True ($check -ge 0 -and $setupAt -gt $check) "the check, then the installer:`n$($run.Log)"
    $self = ($log | Where-Object { $_.StartsWith('setup-self ') }) -replace '^setup-self ', ''
    $folder = Split-Path -Parent $self
    Assert-True ($folder.StartsWith($run.Temp + '\jarvis-install-')) "a new folder under TEMP: $folder"
    Assert-Equal (Split-Path -Leaf $self) $Setup 'the checked file'
    Assert-Equal (($log | Where-Object { $_.StartsWith('setup-cwd ') }) -replace '^setup-cwd ', '') $folder 'run in that folder'
    Assert-True (-not (Test-Path -LiteralPath $folder)) 'the folder is gone after'
    # A cut download changes nothing either.
    $null = Set-Release -Case cut -Cut
    $run = Invoke-Install -Case cut
    Assert-Has $run.Out "Downloading$Dots failed"
    Assert-Has $run.Out "Stopped: the download of $Setup did not finish."
    Assert-NothingChanged $run
  }

  Test-It 'the_script_reads_no_api_and_parses_no_json' {
    foreach ($bad in 'api.github.com', 'ConvertFrom-Json', 'JavaScriptSerializer', 'Invoke-RestMethod', '/repos/', 'Invoke-Expression') {
      Assert-HasNot $Text $bad
    }
    Assert-Has $Text "https://github.com/`$slug/releases/latest/download"
    Assert-Has $Text "`$slug = '$Placeholder'"
    Assert-HasNot $Text 'owner-x'
    $null = Set-Release -Case reads
    $run = Invoke-Install -Case reads
    Assert-Installed $run
    Assert-Equal ($run.Requests -join ', ') "/reads/SHA256SUMS, /reads/$Setup" 'two reads, SHA256SUMS first'
  }

  Test-It 'the_installer_runs_per_user_and_silent' {
    $null = Set-Release -Case peruser
    $run = Invoke-Install -Case peruser
    Assert-Installed $run
    $log = $run.Log -split "`n"
    Assert-Equal ($log | Where-Object { $_.StartsWith('setup ') }) 'setup /S /R' 'silent, and the installer starts Jarvis'
    if (-not $ProcessElevated) { Assert-True ($log -contains 'setup-elevated False') 'not elevated' }
    foreach ($bad in 'RunAs', '-Verb', 'Set-ExecutionPolicy', '/D=', 'HKCU:', 'Program Files', 'perMachine') { Assert-HasNot $Text $bad }
    $null = Set-Release -Case elevated
    $run = Invoke-Install -Case elevated -Before 'function Test-JarvisElevated { $true }'
    Assert-Has $run.Out 'Stopped: do not run this as administrator. Run it in a PowerShell window that is not elevated. With UAC off, every window is elevated: install from a standard account.'
    Assert-NothingChanged $run
    Assert-Equal ((Get-CaseRequests elevated) -join ', ') '' 'no download when elevated'
    Assert-Equal (Test-JarvisElevated) $ProcessElevated "this window's own state"
    # An installer that fails says so.
    $run = Invoke-Install -Case peruser -Env @{ FAKE_SETUP_EXIT = '2' }
    Assert-Has $run.Out 'Stopped: the installer ended with code 2.'
    Assert-Has $run.Out 'Run the command again.'
    Assert-HasNot $run.Out 'Nothing was changed.'
    Assert-True ($run.Code -ne 0) 'a code that is not 0'
  }

  Test-It 'the_nsis_install_is_per_user_in_the_shell_config' {
    # The script stops Jarvis in LOCALAPPDATA\Jarvis and expects no UAC prompt: both hold only for
    # the NSIS default installMode currentUser and the product name Jarvis.
    $conf = [IO.File]::ReadAllText((Join-Path $Root 'shell\tauri.conf.json')) | ConvertFrom-Json
    Assert-Equal $conf.productName 'Jarvis' 'the product name (the install folder)'
    $mode = $null
    $bundle = $conf.bundle
    if ($bundle.PSObject.Properties['windows'] -and $bundle.windows.PSObject.Properties['nsis'] -and
      $bundle.windows.nsis.PSObject.Properties['installMode']) { $mode = $bundle.windows.nsis.installMode }
    Assert-True ($null -eq $mode -or $mode -ceq 'currentUser') "installMode absent or currentUser, not <$mode>"
  }

  Test-It 'a_jarvis_that_does_not_quit_gives_one_next_step' {
    $null = Set-Release -Case stuck
    $before = @'
function Get-JarvisRunning { [pscustomobject]@{ Id = 2147480000 } }
function Start-Sleep { }
'@
    $run = Invoke-Install -Case stuck -Before $before
    Assert-Has $run.Out 'Stopped: Jarvis may have quit in part. Quit Jarvis, then run the command again.'
    Assert-Has $run.Out 'The installed Jarvis was not changed.'
    Assert-HasNot $run.Out 'Start menu'
    Assert-HasNot $run.Out 'Nothing was changed.'
    Assert-HasNot $run.Log 'setup '
    Assert-True ($run.Code -ne 0) 'a code that is not 0'
  }

  Test-It 'an_inherited_certificate_override_is_cleared_and_put_back' {
    $null = Set-Release -Case cert
    $before = @'
[Net.ServicePointManager]::ServerCertificateValidationCallback = { $true }
$real = ${function:Save-JarvisFile}
function Save-JarvisFile { param($Url, $Path, $Slug) Add-Content -LiteralPath $env:FAKE_LOG -Value "callback $($null -eq [Net.ServicePointManager]::ServerCertificateValidationCallback)"; & $real -Url $Url -Path $Path -Slug $Slug }
'@
    $after = 'Add-Content -LiteralPath $env:FAKE_LOG -Value "after $($null -eq [Net.ServicePointManager]::ServerCertificateValidationCallback)"'
    $run = Invoke-Install -Case cert -Before $before -After $after
    Assert-Installed $run
    $log = $run.Log -split "`n"
    Assert-Equal (@($log | Where-Object { $_.StartsWith('callback ') }) -join ', ') 'callback True, callback True' 'no certificate override at each download'
    Assert-True ($log -contains 'after False') "the session's own callback is back after the run"
  }

  Test-It 'windows_before_build_22000_has_no_smart_app_control_and_no_warning' {
    $null = Set-Release -Case win10
    $run = Invoke-Install -Case win10 -Before "function Get-JarvisWindowsBuild { 19045 }`nfunction Read-JarvisSmartAppControl { throw 'no value' }"
    Assert-HasNot $run.Out 'Smart App Control'
    Assert-Installed $run
    function Get-JarvisWindowsBuild { 19045 }
    function Read-JarvisSmartAppControl { 1 }
    Assert-Equal (Get-JarvisSmartAppControl) 'Off' 'Windows 10 reads as off, before any read'
    function Get-JarvisWindowsBuild { 22000 }
    Assert-Equal (Get-JarvisSmartAppControl) 'On' 'Windows 11 reads the state'
    Remove-Item function:Get-JarvisWindowsBuild
    Assert-True ((Get-JarvisWindowsBuild) -gt 0) "this machine's build"
  }

  Test-It 'a_running_jarvis_is_stopped_first' {
    $null = Set-Release -Case running
    $caseDir = Join-Path $Work 'running'
    $installed = Join-Path $caseDir 'local\Jarvis'
    $app = Start-Fake (Join-Path $installed 'Jarvis.exe') @('--sleep', '120')
    $engine = Start-Fake (Join-Path $installed 'jarvis-engine.exe') @('--sleep', '120')
    # Not Jarvis: the same program elsewhere, and a program that names the installed path.
    $other = Start-Fake (Join-Path $caseDir 'other\Jarvis.exe') @('--sleep', '120')
    $names = Start-Fake (Join-Path $caseDir 'other\viewer.exe') @('--sleep', '120', (Join-Path $installed 'Jarvis.exe'))
    $data = Join-Path $caseDir 'roaming\dev.jarvis.hud'
    New-Item -ItemType Directory -Force -Path $data | Out-Null
    Set-Content -LiteralPath (Join-Path $data 'store.json') -Value 'kept'
    $run = Invoke-Install -Case running -Keep
    Assert-Has $run.Out "Quitting the running Jarvis$Dots"
    Assert-HasNot $run.Log 'setup-locked'
    Assert-Installed $run
    Assert-True ($app.HasExited -and $engine.HasExited) 'the installed Jarvis and its engine quit'
    Assert-True (-not $other.HasExited -and -not $names.HasExited) 'no other process is touched'
    Assert-Equal (Get-Content -LiteralPath (Join-Path $data 'store.json')) 'kept' 'the data folder is kept'
    # A second run upgrades in place.
    $null = Set-Release -Case running -Version '0.7.1'
    $run = Invoke-Install -Case running -Keep
    Assert-Installed $run 'Jarvis_0.7.1_x64-setup.exe'
    Assert-Equal (Get-Content -LiteralPath (Join-Path $data 'store.json')) 'kept' 'the data folder is kept'
    # A Jarvis that does not quit stops the script and says so.
    function Get-JarvisRunning { [pscustomobject]@{ Id = 2147480000 } }
    Assert-Stops { Stop-JarvisRunning -Folder $installed -Seconds 1 } 'Jarvis may have quit in part. Quit Jarvis, then run the command again.'
  }
} finally {
  foreach ($process in $Started) { if (-not $process.HasExited) { $process.Kill() } }
  $Listener.Stop()
  [void]$Server.EndInvoke($ServerRun)
  $Server.Dispose()
  Start-Sleep -Milliseconds 300
  Remove-Item -LiteralPath $Work -Recurse -Force -ErrorAction SilentlyContinue
}

$failed = @($Results | Where-Object { -not $_.Ok })
Write-Host "$($Results.Count - $failed.Count) passed, $($failed.Count) failed"
if ($failed.Count -gt 0) { exit 1 }
exit 0
