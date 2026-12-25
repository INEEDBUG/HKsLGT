[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Installer,
  [Parameter(Mandatory)][ValidatePattern('^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-beta\.(0|[1-9][0-9]*))?\z', Options = 'None')][string]$Version,
  [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExecutableSha256,
  [ValidatePattern('^[a-fA-F0-9]{64}\z')][string]$UninstallerSha256,
  [ValidateSet('MaxGameStudio','HKsLGT')][string]$BaselineRepository = 'MaxGameStudio',
  [ValidatePattern('^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-beta\.(0|[1-9][0-9]*))?\z', Options = 'None')][string]$BaselineVersion = '1.0.0-beta.5',
  [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$BaselineSha256 = 'd34f181569e03f8079e48d9a080706eadd6943205a08f3669d5f1f802ec1c3d4',
  [string]$BaselineInstaller,
  [Alias('SameVersionBaseline')][string]$PriorCandidateInstaller,
  [ValidateSet('currentuser','allusers')][string]$InstallScope = 'currentuser',
  [switch]$UserToMachine,
  [switch]$ElevatedUserToMachine
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$IsWindows -or ![Environment]::Is64BitProcess -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  throw 'League overlay verification requires 64-bit PowerShell on an ephemeral GitHub-hosted Windows runner.'
}
$crossScope = $UserToMachine -or $ElevatedUserToMachine
if ($UserToMachine -and $ElevatedUserToMachine) { throw 'Select one cross-scope test.' }
if ($crossScope -and ($InstallScope -ne 'allusers' -or $PriorCandidateInstaller)) {
  throw 'Use a fresh per-user predecessor for cross-scope verification.'
}
if ($InstallScope -eq 'allusers') {
  $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
  $elevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if ($UserToMachine) {
    if ($elevated -or ![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) {
      throw 'User-to-machine retirement verification requires an unelevated interactive session with the installer UAC handoff.'
    }
  } elseif (!$elevated) {
    throw 'Machine-scope verification requires an elevated runner.'
  }
}

function Run-Installer([string]$File, [string]$Arguments) {
  $result = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru
  if ($result.ExitCode -ne 0) {
    throw "League installer '$([IO.Path]::GetFileName($File))' returned $($result.ExitCode)."
  }
}

function Assert-Install([string]$ExpectedVersion, [string]$RegistryHive = $hive, [string]$Directory = $program) {
  $version = Get-ItemPropertyValue -LiteralPath "$RegistryHive\Software\Microsoft\Windows\CurrentVersion\Uninstall\$identity" -Name DisplayVersion
  $location = (Get-ItemPropertyValue -LiteralPath "$RegistryHive\Software\$identity" -Name InstallLocation).Trim('"')
  if ($version -cne $ExpectedVersion -or $location -ine $Directory -or !(Test-Path -LiteralPath (Join-Path $Directory 'MaxGameStudioLeagueToolbox.exe') -PathType Leaf)) {
    throw 'The installed version or program location did not match.'
  }
}

function Test-ToolboxRegistration([Microsoft.Win32.RegistryHive]$RegistryHive) {
  foreach ($view in [Microsoft.Win32.RegistryView]::Registry64, [Microsoft.Win32.RegistryView]::Registry32) {
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($RegistryHive, $view)
    try {
      foreach ($path in $appRegistration, $arpRegistration) {
        $key = $base.OpenSubKey($path)
        if ($key) { $key.Dispose(); return $true }
      }
    } finally { $base.Dispose() }
  }
  return $false
}

function Find-ToolboxLinks([string]$Target, [string[]]$SpecialFolders) {
  foreach ($special in $SpecialFolders) {
    $folder = [Environment]::GetFolderPath($special)
    if ($folder -and (Test-Path -LiteralPath $folder -PathType Container)) {
      Get-ChildItem -LiteralPath $folder -Filter '*.lnk' -File -Recurse |
        Where-Object { (Get-MgsShortcutTarget $_.FullName) -ieq $Target }
    }
  }
}

function Assert-PerUserPredecessorPreserved {
  Assert-Install $BaselineVersion 'HKCU:' $oldProgram
  foreach ($file in $previousUserFiles) {
    if ((Get-FileHash -LiteralPath $file.Path).Hash -ine $file.Hash) {
      throw 'The pre-elevated machine operation modified a per-user program file or shortcut.'
    }
  }
}

function Assert-Profile {
  $savedLocation = [IO.File]::ReadAllText($locator, [Text.Encoding]::Unicode).Trim()
  if ($savedLocation -ine $profile -or (Get-FileHash -LiteralPath $settings).Hash -ne $settingsHash -or
      (Get-FileHash -LiteralPath $marker).Hash -ne $markerHash) {
    throw 'The existing data directory or settings changed.'
  }
  $check = @'
import json, sqlite3, sys
from pathlib import Path
with sqlite3.connect(Path(sys.argv[1]).as_uri() + "?mode=ro", uri=True) as db:
    assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
    assert db.execute("SELECT id, gameId FROM EncounteredGames").fetchall() == [(27, 132)]
    assert json.loads(db.execute("SELECT value FROM Settings WHERE key='app-common-main/locale'").fetchone()[0]) == "zh-CN"
    assert json.loads(db.execute("SELECT value FROM Settings WHERE key='auto-gameflow-main/autoHonorEnabled'").fetchone()[0]) is True
    version = int(db.execute("SELECT value FROM Metadata WHERE key='version'").fetchone()[0])
    assert version in (10, 15)
'@
  python -c $check $database
}

$package = Get-Item -LiteralPath $Installer
$installer = $package.FullName
if ($package.Name -cne "MaxGameStudioLeague_$($Version)_x64-setup.exe" -or $package.VersionInfo.ProductVersion -cne $Version) {
  throw 'Unexpected League installer name or product version.'
}
$identity = 'b1d9ab62-895c-574e-a779-36d3f2ee3611'
$appRegistration = "Software\$identity"
$arpRegistration = "Software\Microsoft\Windows\CurrentVersion\Uninstall\$identity"
$hive = if ($InstallScope -eq 'allusers') { 'HKLM:' } else { 'HKCU:' }
$control = Join-Path $env:APPDATA 'MaxGameStudioLeague'
$scratch = Join-Path $env:RUNNER_TEMP ('hkslgt-overlay-' + [Guid]::NewGuid().ToString('n'))
$program = if ($InstallScope -eq 'allusers') {
  Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'MaxGameStudioLeagueToolbox'
} else {
  Join-Path $scratch 'Program'
}
$profile = Join-Path $scratch 'Profile'
$executable = Join-Path $program 'MaxGameStudioLeagueToolbox.exe'
$uninstaller = Join-Path $program 'Uninstall MaxGameStudioLeagueToolbox.exe'
$locator = Join-Path $control 'data-location.txt'
$settings = Join-Path $profile 'base-config.json'
$database = Join-Path $profile 'LeagueAkari.db'
$marker = Join-Path $profile 'retention-probe.txt'
if ((Test-ToolboxRegistration CurrentUser) -or (Test-ToolboxRegistration LocalMachine) -or
    (Get-Process -Name MaxGameStudioLeagueToolbox -ErrorAction SilentlyContinue) -or
    @($control, $scratch, $program | Where-Object { Test-Path -LiteralPath $_ }).Count) {
  throw 'Expected a clean disposable fixture.'
}
$null = New-Item -ItemType Directory -Path $scratch, $profile, $control
$oldName = "MaxGameStudioLeague_$($baselineVersion)_x64-setup.exe"
if ($BaselineInstaller) {
  $baseline = (Get-Item -LiteralPath $BaselineInstaller).FullName
  if ((Split-Path -Leaf $baseline) -cne $oldName) { throw 'Earlier candidate filename did not match its embedded version.' }
} else {
  $baseline = Join-Path $scratch $oldName
  $baselineUri = "https://github.com/INEEDBUG/$BaselineRepository/releases/download/league-v$BaselineVersion/$oldName"
  Invoke-WebRequest -Uri $baselineUri -OutFile $baseline -TimeoutSec 100
}
if ((Get-FileHash -LiteralPath $baseline).Hash -ine $BaselineSha256) {
  throw 'The released League baseline installer did not match its pinned SHA-256.'
}
if ($BaselineRepository -eq 'HKsLGT' -and (Get-Item -LiteralPath $baseline).VersionInfo.ProductVersion -cne $BaselineVersion) {
  throw 'The League baseline installer product version did not match.'
}

$installArgs = "/S /$InstallScope /D=$program"
if ($crossScope) {
  . (Join-Path $PSScriptRoot '../league-standalone/shortcut-target.ps1')
  $oldProgram = Join-Path $scratch 'PerUserProgram'
  $oldExecutable = Join-Path $oldProgram 'MaxGameStudioLeagueToolbox.exe'
  $oldUninstaller = Join-Path $oldProgram 'Uninstall MaxGameStudioLeagueToolbox.exe'
  Run-Installer $baseline "/S /currentuser /D=$oldProgram"
  Assert-Install $baselineVersion 'HKCU:' $oldProgram
  $oldStartMenuLinks = @(Find-ToolboxLinks $oldExecutable @('Programs'))
  if (!$oldStartMenuLinks.Count) { throw 'The per-user baseline has no Start Menu shortcut.' }
  if ($ElevatedUserToMachine) {
    $oldDesktopLinks = @(Find-ToolboxLinks $oldExecutable @('DesktopDirectory'))
    $previousUserFiles = Get-FileHash -LiteralPath (@($oldExecutable, $oldUninstaller) + @($oldStartMenuLinks.FullName) + @($oldDesktopLinks.FullName) | Where-Object { $_ })
  }
} else {
  Run-Installer $baseline $installArgs
  Assert-Install $baselineVersion
}
$baselineProgram = if ($crossScope) { $oldProgram } else { $program }
if ($BaselineRepository -eq 'MaxGameStudio' -and !(Test-Path -LiteralPath (Join-Path $baselineProgram 'resources/app.asar') -PathType Leaf)) {
  throw 'The old Electron installation was incomplete.'
}

[IO.File]::WriteAllText($locator, $profile, [Text.Encoding]::Unicode)
'{"locale":"zh-CN"}' | Set-Content -LiteralPath $settings -Encoding utf8
'Synthetic profile retention fixture' | Set-Content -LiteralPath $marker -Encoding utf8
$settingsHash = (Get-FileHash -LiteralPath $settings).Hash
$markerHash = (Get-FileHash -LiteralPath $marker).Hash
# Match the legacy v10 database fixture in rust/league-core/tests/profile_database.rs.
$seed = @'
import json, sqlite3, sys
with sqlite3.connect(sys.argv[1]) as db:
    db.executescript("""
      CREATE TABLE Metadata (key VARCHAR NOT NULL PRIMARY KEY, value JSON NOT NULL);
      CREATE TABLE Settings (key VARCHAR NOT NULL PRIMARY KEY, value JSON NOT NULL);
      CREATE TABLE EncounteredGames (id INTEGER PRIMARY KEY, gameId INTEGER NOT NULL);
      INSERT INTO Metadata VALUES ('version', json('10'));
      INSERT INTO EncounteredGames VALUES (27, 132);
    """)
    db.execute("INSERT INTO Settings VALUES (?, ?)", ("app-common-main/locale", json.dumps("zh-CN")))
    db.execute("INSERT INTO Settings VALUES (?, ?)", ("auto-gameflow-main/autoHonorEnabled", json.dumps(True)))
'@
python -c $seed $database
Assert-Profile

function Assert-CandidateOverlay([string]$ExpectedDbHash) {
  Assert-Install $Version
  if ((Get-FileHash -LiteralPath $database).Hash -ine $ExpectedDbHash) { throw 'The installer changed the existing SQLite database.' }
  Assert-Profile
  if ((Get-Item -LiteralPath $executable).VersionInfo.ProductVersion -cne $Version -or
      (Get-FileHash -LiteralPath $executable).Hash -ine $ExecutableSha256 -or
      (Test-Path -LiteralPath (Join-Path $program 'resources/app.asar'))) {
    throw 'The new binary did not match, or the old Electron payload was left behind.'
  }
  if ($ElevatedUserToMachine) {
    Assert-PerUserPredecessorPreserved
  } else {
    $otherHive = if ($InstallScope -eq 'allusers') { 'CurrentUser' } else { 'LocalMachine' }
    if (Test-ToolboxRegistration $otherHive) { throw 'A toolbox registration remains in the previous or unexpected scope.' }
  }
  if ($UserToMachine) {
    if ((Test-Path -LiteralPath $oldExecutable) -or (Test-Path -LiteralPath $oldUninstaller) -or
        (Find-ToolboxLinks $oldExecutable @('DesktopDirectory','Programs','CommonDesktopDirectory','CommonPrograms'))) {
      throw 'Per-user toolbox executables or shortcuts remain after moving to machine scope.'
    }
  }
  if ($crossScope -and !(Find-ToolboxLinks $executable @('CommonPrograms'))) {
    throw 'The machine installation has no shared Start Menu shortcut.'
  }
}

function Test-CandidateOverlay([string]$FromVersion) {
  $dbHash = (Get-FileHash -LiteralPath $database).Hash
  $upgradeArgs = if ($InstallScope -eq 'allusers') { '/S /allusers' } else { $installArgs }
  Run-Installer $installer $upgradeArgs
  Assert-CandidateOverlay $dbHash
  if ($ElevatedUserToMachine) {
    Run-Installer $installer $upgradeArgs
    Assert-CandidateOverlay $dbHash
    Write-Host 'HKSLGT_ELEVATED_USER_TO_MACHINE: repeated machine installation preserved the per-user registration, executables, shortcuts and data.'
  } elseif ($UserToMachine) {
    Write-Host 'HKSLGT_USER_TO_MACHINE: per-user registration, executables and links removed; shared Start Menu shortcut verified.'
  }

  $stderr = Join-Path $scratch 'startup-stderr.txt'
  $process = Start-Process -FilePath $executable -WorkingDirectory $program -PassThru -RedirectStandardError $stderr
  try {
    $until = [DateTime]::UtcNow.AddSeconds(30)
    do {
      if ($process.HasExited) {
        Get-Content -LiteralPath $stderr -Tail 10 -ErrorAction SilentlyContinue | ForEach-Object {
          $_ -replace '[A-Za-z]:\\[^"\r\n]+', '<runner-path>'
        }
        throw "Installed League exited with $($process.ExitCode)."
      }
      $process.Refresh()
      $rendered = (Test-Path -LiteralPath (Join-Path $profile 'WebView2/EBWebView') -PathType Container) -and
        $process.MainWindowHandle -ne [IntPtr]::Zero
      if ($rendered) { break }
      Start-Sleep -Milliseconds 350
    } while ([DateTime]::UtcNow -lt $until)
    if (!$rendered) { throw 'The upgraded desktop window and WebView2 profile were not observed.' }
    Assert-Profile
    $programBytes = (Get-ChildItem -LiteralPath $program -File -Recurse | Measure-Object -Property Length -Sum).Sum
    Write-Host "HKSLGT_STARTUP_SAMPLE: installedBytes=$programBytes mainProcessWorkingSetBytes=$($process.WorkingSet64)"
    $processes = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR ProcessId=$($process.Id)" -Property ProcessId,ParentProcessId,PrivatePageCount)
    $owned = @($processes | Where-Object ProcessId -EQ $process.Id)
    $children = $owned
    while ($children.Count) {
      $children = @($processes | Where-Object { $_.ParentProcessId -in $children.ProcessId -and $_.ProcessId -notin $owned.ProcessId })
      $owned += $children
    }
    $privateBytes = ($owned | Measure-Object PrivatePageCount -Sum).Sum
    Write-Host "HKSLGT_STARTUP_TREE: processes=$($owned.Count) privateBytes=$privateBytes"
  } finally {
    if (!$process.HasExited) {
      $process.Kill()
      if (!$process.WaitForExit(8000)) { throw 'The owned fixture process did not exit.' }
    }
  }

  Assert-Install $Version
  $uninstallFile = Get-Item -LiteralPath $uninstaller -Force
  if (($uninstallFile.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $uninstallFile.PSIsContainer -or
      ($UninstallerSha256 -and (Get-FileHash -LiteralPath $uninstaller).Hash -ine $UninstallerSha256)) {
    throw 'The registered fixture does not contain the expected uninstaller.'
  }
  Run-Installer $uninstaller "/S /$InstallScope"
  Assert-Profile
  if ((Test-ToolboxRegistration LocalMachine) -or (Test-Path -LiteralPath $executable) -or
      ($crossScope -and (Find-ToolboxLinks $executable @('CommonDesktopDirectory','CommonPrograms')))) {
    throw 'Uninstall did not remove the upgraded program and registration.'
  }
  if ($ElevatedUserToMachine) {
    Assert-PerUserPredecessorPreserved
    Write-Host 'HKSLGT_ELEVATED_USER_TO_MACHINE: only the machine installation was removed.'
  } elseif (Test-ToolboxRegistration CurrentUser) {
    throw 'A per-user registration remains after uninstalling the verified fixture.'
  }
  Write-Host "HKSLGT_OVERLAY_VERIFIED: $FromVersion -> $Version, scope=$InstallScope, registered program location, custom data path, settings and SQLite data preserved, startup and uninstall verified."
}

Test-CandidateOverlay $baselineVersion
if ($PriorCandidateInstaller) {
  $prior = Get-Item -LiteralPath $PriorCandidateInstaller
  $priorVersion = $prior.VersionInfo.ProductVersion
  if ($priorVersion -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-beta\.(0|[1-9][0-9]*))?\z' -or $prior.Name -cne "MaxGameStudioLeague_$($priorVersion)_x64-setup.exe") {
    throw 'Earlier candidate name and embedded League version must match.'
  }
  Run-Installer $prior.FullName $installArgs
  Assert-Install $priorVersion
  Assert-Profile
  if ((Get-FileHash -LiteralPath $executable).Hash -ieq $ExecutableSha256) {
    throw 'The earlier installer must contain a different executable.'
  }
  Test-CandidateOverlay "$priorVersion (previous candidate)"
}
