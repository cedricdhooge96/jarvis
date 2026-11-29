# Installs Jarvis on Windows on x64 (board 2.2), for the current user:
#
#   irm <site>/install.ps1 | iex
#
# What it does, in order (plan P5, D8 and D9, the ruling P5-R4; spec 5.2):
# 1. It stops in a window that runs as administrator: the installer is per user.
# 2. It finds this machine. Windows on ARM64 or x86 stops here.
# 3. It reads Smart App Control. On, or in evaluation mode: it stops, because Smart App Control
#    blocks an app without a certificate. A state it cannot read: it says so and goes on.
# 4. It reads the release's SHA256SUMS from `<base>`, takes the one line of the installer's file
#    name (a full match, never a substring), and downloads that file from `<base>` into a new temp
#    folder. `<base>` is https://github.com/<slug>/releases/latest/download: no API and no JSON.
#    The slug is filled in when the release and the install page publish this file.
# 5. It checks the download against that line with Get-FileHash. No SHA256SUMS, no line or a
#    difference: it stops and changes nothing.
# 6. It quits a Jarvis that runs from the install folder (LOCALAPPDATA\Jarvis), then runs the
#    checked installer from the temp folder: `/S` (silent, per user) and `/R` (the installer
#    starts Jarvis when it is done). The data folder is never touched.
#
# Every download goes over HTTPS only (TLS 1.2), and a redirect only to HTTPS. The only other
# address it accepts is plain http on 127.0.0.1 or localhost (the tests). JARVIS_RELEASES (another
# release folder) and JARVIS_INSTALL_BASE (tests only) change `<base>`; the script then says the
# address. The body is functions and one call on the last line, so a cut download runs nothing.
# It changes nothing in the PowerShell window it runs in but the functions it defines; the TLS
# setting and a certificate-check override of the window are cleared for the run and go back at
# the end. This file is ASCII only: Windows PowerShell 5.1 reads a file
# without a BOM as ANSI. Tests: ci/install-ps1.test.ps1.

# A stop: the reason, said to the user as it is.
function New-JarvisStop([string]$Reason) {
  $stop = New-Object System.Exception $Reason
  $stop.Data['JarvisStop'] = $true
  return $stop
}

function Test-JarvisStop($ErrorRecord) {
  return $ErrorRecord.Exception.Data.Contains('JarvisStop')
}

# Whether $Url is an address this script may download from: under the release folder of this
# script's own repository over HTTPS, or plain http on this machine. No user part, query, `..`
# or other character that could point the request at another host. Case-sensitive throughout.
function Test-JarvisAddress([string]$Url, [string]$Slug) {
  if ($Url -cnotmatch '\A[A-Za-z0-9:/._~-]+\z' -or $Url.Contains('..')) { return $false }
  if ($Slug -cmatch '\A[A-Za-z0-9-]+/[A-Za-z0-9_.-]+\z' -and
    $Url.StartsWith("https://github.com/$Slug/releases/", [StringComparison]::Ordinal)) {
    return $true
  }
  return $Url -cmatch '\Ahttp://(127\.0\.0\.1|localhost)(:[0-9]+)?/'
}

# Whether a redirect may be followed to $Url: HTTPS only (GitHub sends a release file from its
# own download host), never back to plain http.
function Test-JarvisRedirect([string]$Url) {
  return $Url.StartsWith('https://', [StringComparison]::Ordinal)
}

# Downloads $Url to the new file $Path. TLS is what Install-Jarvis set first; each redirect is
# checked before it is followed, at most five.
function Save-JarvisFile([string]$Url, [string]$Path, [string]$Slug) {
  if (-not (Test-JarvisAddress $Url $Slug)) { throw (New-JarvisStop "the address $Url is not a Jarvis release on GitHub.") }
  $address = New-Object System.Uri $Url
  for ($hop = 0; $hop -le 5; $hop++) {
    $request = [System.Net.HttpWebRequest]::Create($address)
    $request.AllowAutoRedirect = $false
    $request.UserAgent = 'jarvis-install'
    $request.Timeout = 60000
    $request.ReadWriteTimeout = 60000
    try {
      $response = $request.GetResponse()
    } catch [System.Net.WebException] {
      if ($null -eq $_.Exception.Response) { throw }
      $response = $_.Exception.Response
    }
    try {
      $code = [int]$response.StatusCode
      if ($code -ge 300 -and $code -lt 400) {
        $location = $response.Headers['Location']
        if (-not $location) { throw "HTTP $code without a Location" }
        $address = New-Object System.Uri ($address, $location)
        if (-not (Test-JarvisRedirect $address.AbsoluteUri)) {
          throw (New-JarvisStop "the release redirected to $($address.AbsoluteUri), which is not HTTPS.")
        }
        continue
      }
      if ($code -ne 200) { throw "HTTP $code" }
      $file = New-Object System.IO.FileStream ($Path, [System.IO.FileMode]::CreateNew)
      try {
        $response.GetResponseStream().CopyTo($file)
        if ($response.ContentLength -ge 0 -and $file.Length -ne $response.ContentLength) {
          throw "$($file.Length) of $($response.ContentLength) bytes"
        }
      } finally {
        $file.Close()
      }
      return
    } finally {
      $response.Close()
    }
  }
  throw 'more than five redirects'
}

# The lines `<sha-256>  <name>` (or ` *<name>`) of SHA256SUMS whose name is the Windows
# installer, in full: lowercase hex, the exact name, nothing before or after (a CR too).
function Find-JarvisLine([string]$Sums) {
  $pattern = New-Object System.Text.RegularExpressions.Regex (
    '\A([0-9a-f]{64}) [ *](Jarvis_[0-9]+\.[0-9]+\.[0-9]+_x64-setup\.exe)\z',
    [System.Text.RegularExpressions.RegexOptions]::CultureInvariant)
  foreach ($line in $Sums.Split("`n")) {
    $match = $pattern.Match($line)
    if ($match.Success) { [pscustomobject]@{ Hash = $match.Groups[1].Value; Name = $match.Groups[2].Value } }
  }
}

# The raw state of Smart App Control: the policy's registry value (0 off, 1 on, 2 evaluation),
# else Defender's SmartAppControlState ("Off", "On", "Eval"). Both read without admin (C6).
function Read-JarvisSmartAppControl {
  $policy = Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy' -Name VerifiedAndReputablePolicyState -ErrorAction SilentlyContinue
  if ($null -ne $policy) { return $policy.VerifiedAndReputablePolicyState }
  if (Get-Command Get-MpComputerStatus -ErrorAction SilentlyContinue) {
    $state = (Get-MpComputerStatus).PSObject.Properties['SmartAppControlState']
    if ($null -ne $state) { return $state.Value }
  }
  return $null
}

# This Windows' build number. Smart App Control came with Windows 11 (build 22000).
function Get-JarvisWindowsBuild {
  return [Environment]::OSVersion.Version.Build
}

# Off, On, Eval, or Unknown when the state cannot be read. A Windows before build 22000 has no
# Smart App Control: it reads as Off, with no read and no warning.
function Get-JarvisSmartAppControl {
  if ((Get-JarvisWindowsBuild) -lt 22000) { return 'Off' }
  try { $raw = Read-JarvisSmartAppControl } catch { return 'Unknown' }
  switch -CaseSensitive ("$raw") {
    { $_ -in '0', 'Off' } { return 'Off' }
    { $_ -in '1', 'On' } { return 'On' }
    { $_ -in '2', 'Eval' } { return 'Eval' }
  }
  return 'Unknown'
}

# This machine's processor as Windows names it (AMD64, ARM64, x86). The system's own value: a
# 32-bit or an emulated PowerShell sees another one in its environment.
function Get-JarvisMachine {
  $system = Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment' -Name PROCESSOR_ARCHITECTURE -ErrorAction SilentlyContinue
  if ($null -ne $system) { return [string]$system.PROCESSOR_ARCHITECTURE }
  if ($env:PROCESSOR_ARCHITEW6432) { return $env:PROCESSOR_ARCHITEW6432 }
  return $env:PROCESSOR_ARCHITECTURE
}

# Whether this window runs as administrator (elevated).
function Test-JarvisElevated {
  $identity = [System.Security.Principal.WindowsIdentity]::GetCurrent()
  return (New-Object System.Security.Principal.WindowsPrincipal $identity).IsInRole([System.Security.Principal.WindowsBuiltInRole]::Administrator)
}

# The processes whose program is in the install folder $Folder: Jarvis and its engine. A program
# elsewhere, or one that only names the folder in its arguments, is not Jarvis.
function Get-JarvisRunning([string]$Folder) {
  $prefix = $Folder.TrimEnd('\') + '\'
  Get-Process | Where-Object {
    $program = [string]$_.Path
    $program -and $program.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)
  }
}

# Stops each Jarvis process of $Folder and waits up to $Seconds until none is left.
function Stop-JarvisRunning([string]$Folder, [int]$Seconds = 15) {
  for ($try = 0; $try -le $Seconds; $try++) {
    $running = @(Get-JarvisRunning $Folder)
    if ($running.Count -eq 0) { return }
    foreach ($process in $running) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Seconds 1
  }
  throw (New-JarvisStop 'Jarvis may have quit in part. Quit Jarvis, then run the command again.')
}

# Runs the installer $Path from the folder $Folder, silent and per user, and gives its exit code.
function Invoke-JarvisSetup([string]$Path, [string]$Folder) {
  $setup = Start-Process -FilePath $Path -ArgumentList '/S', '/R' -WorkingDirectory $Folder -PassThru
  # Windows PowerShell gives no exit code for a process whose handle was never read.
  $null = $setup.Handle
  if (-not $setup.WaitForExit(600000)) { throw (New-JarvisStop 'the installer did not finish in 10 minutes.') }
  return $setup.ExitCode
}

function Install-Jarvis {
  $tls = [System.Net.ServicePointManager]::SecurityProtocol
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  # A certificate-check override that this window set before (`{ $true }`) does not apply here.
  $certificates = [System.Net.ServicePointManager]::ServerCertificateValidationCallback
  [System.Net.ServicePointManager]::ServerCertificateValidationCallback = $null
  Set-StrictMode -Version Latest
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'
  $dots = [string][char]0x2026
  # What has changed so far, for the line after a stop: nothing, Jarvis asked to quit, Jarvis
  # quit, or the installer ran.
  $phase = 'none'
  $open = $false
  $tmp = $null
  try {
    if (Test-JarvisElevated) {
      throw (New-JarvisStop 'do not run this as administrator. Run it in a PowerShell window that is not elevated. With UAC off, every window is elevated: install from a standard account.')
    }

    # Filled in when the release and the install page publish this file (plan P5, D21).
    $slug = '__JARVIS_SLUG__'
    $base = "https://github.com/$slug/releases/latest/download"
    if ($env:JARVIS_RELEASES) { $base = $env:JARVIS_RELEASES }
    if ($env:JARVIS_INSTALL_BASE) { $base = $env:JARVIS_INSTALL_BASE }
    $base = $base.TrimEnd('/')
    if ($env:JARVIS_INSTALL_BASE -or $env:JARVIS_RELEASES) { Write-Host "Installing from $base" }
    if (-not (Test-JarvisAddress "$base/SHA256SUMS" $slug)) {
      throw (New-JarvisStop "the address $base is not a Jarvis release on GitHub.")
    }

    $machine = Get-JarvisMachine
    if ($machine -ne 'AMD64') {
      Write-Host "Jarvis does not run on this machine (Windows $machine)."
      throw (New-JarvisStop 'Jarvis needs Windows on x64. On a Mac or Linux, use install.sh.')
    }
    $blocks = 'Smart App Control blocks apps without a certificate. Turn it off in Windows Security, or install Jarvis in WSL.'
    switch (Get-JarvisSmartAppControl) {
      'On' { throw (New-JarvisStop $blocks) }
      'Eval' { throw (New-JarvisStop "Smart App Control is in evaluation mode, and it can turn on at any time. $blocks") }
      'Unknown' {
        Write-Host 'Jarvis could not read whether Smart App Control is on. If it is on, it blocks Jarvis: turn it off in Windows Security, or install Jarvis in WSL.' -ForegroundColor Yellow
      }
    }
    if (-not (Get-Command Get-FileHash -ErrorAction SilentlyContinue)) {
      throw (New-JarvisStop 'this PowerShell has no Get-FileHash to check the download.')
    }

    # A new folder of this user's own temp folder, which only this user can read.
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ('jarvis-install-' + [guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $tmp
    $sumsPath = Join-Path $tmp 'SHA256SUMS'
    try {
      Save-JarvisFile -Url "$base/SHA256SUMS" -Path $sumsPath -Slug $slug
    } catch {
      if (Test-JarvisStop $_) { throw }
      throw (New-JarvisStop "the release's checksums could not be read from $base/SHA256SUMS.")
    }
    $lines = @(Find-JarvisLine ([System.IO.File]::ReadAllText($sumsPath)))
    if ($lines.Count -ne 1) {
      throw (New-JarvisStop "the release's checksums have $($lines.Count) lines for this machine's file, not one.")
    }
    $name = $lines[0].Name
    $version = $name.Split('_')[1]

    Write-Host "Jarvis v$version for Windows (x64)"
    Write-Host "Downloading$dots " -NoNewline
    $open = $true
    $setupPath = Join-Path $tmp $name
    try {
      Save-JarvisFile -Url "$base/$name" -Path $setupPath -Slug $slug
    } catch {
      if (Test-JarvisStop $_) { throw }
      throw (New-JarvisStop "the download of $name did not finish.")
    }
    Write-Host 'done'
    Write-Host "Checking the download$dots " -NoNewline
    $got = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($got -cne $lines[0].Hash) { throw (New-JarvisStop "the download does not match the release's checksum.") }
    Write-Host 'ok'
    $open = $false

    # The per-user install folder of the installer (NSIS, installMode currentUser).
    $folder = Join-Path $env:LOCALAPPDATA 'Jarvis'
    if (@(Get-JarvisRunning $folder).Count -gt 0) {
      Write-Host "Quitting the running Jarvis$dots"
      $phase = 'quitting'
      Stop-JarvisRunning $folder
      $phase = 'quit'
    }
    Write-Host "Installing for this user$dots " -NoNewline
    $open = $true
    $phase = 'install'
    $code = Invoke-JarvisSetup $setupPath $tmp
    if ($code -ne 0) { throw (New-JarvisStop "the installer ended with code $code.") }
    Write-Host 'done'
    $open = $false
    Write-Host "Starting Jarvis$dots"
    Write-Host 'Done. Jarvis updates itself from now on.'
    $global:LASTEXITCODE = 0
  } catch {
    if ($open) { Write-Host 'failed' }
    $reason = $_.Exception.Message
    if (-not (Test-JarvisStop $_)) { $reason = "an error: $reason" }
    Write-Host "Stopped: $reason" -ForegroundColor Red
    switch ($phase) {
      'none' { Write-Host 'Nothing was changed.' }
      'quitting' { Write-Host 'The installed Jarvis was not changed.' }
      'quit' { Write-Host 'The installed Jarvis was not changed. Start Jarvis from the Start menu.' }
      'install' { Write-Host 'The installer may have changed the installed Jarvis. Run the command again.' }
    }
    $global:LASTEXITCODE = 1
  } finally {
    if ($tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue }
    [System.Net.ServicePointManager]::SecurityProtocol = $tls
    [System.Net.ServicePointManager]::ServerCertificateValidationCallback = $certificates
  }
}

Install-Jarvis
