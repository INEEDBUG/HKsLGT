#Requires -Version 5.1
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$helper = Join-Path $PSScriptRoot 'finish-installer.ps1'
$shell = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$root = git -C $PSScriptRoot rev-parse --show-toplevel
if ($LASTEXITCODE -ne 0) { throw 'The cleanup test needs a Git checkout.' }
# Git resolves the checkout root when the script was launched through a junction.
$parent = Get-Item -LiteralPath (Join-Path $root 'packaging/windows/league-standalone')
$scratchName = '.hkslgt-cleanup-test-' + [Guid]::NewGuid().ToString('n')
$scratch = [IO.Directory]::CreateDirectory((Join-Path $parent.FullName $scratchName)).FullName

function Invoke-CleanupCase {
  param(
    [Parameter(Mandatory)][string]$Label,
    [Parameter(Mandatory)][string]$Fixture,
    [int]$FixtureExit = 0,
    [switch]$ExpectRejection,
    [switch]$BlockDeletion
  )

  $fixtureHash = (Get-FileHash -LiteralPath $Fixture).Hash
  $unrelated = Join-Path (Split-Path -Parent $Fixture) 'unrelated.exe'
  [IO.File]::WriteAllText($unrelated, 'unrelated fixture')
  $unrelatedHash = (Get-FileHash -LiteralPath $unrelated).Hash
  $eventPrefix = 'Local\HKsLGT.CleanupFixture.' + [Guid]::NewGuid().ToString('n')
  $locked = [Threading.EventWaitHandle]::new($false, 'ManualReset', "$eventPrefix.Locked")
  $allowExit = [Threading.EventWaitHandle]::new($false, 'ManualReset', "$eventPrefix.Exit")
  $process = $cleanup = $ready = $blocker = $null
  try {
    $process = Start-Process -FilePath $Fixture -ArgumentList "$eventPrefix $FixtureExit" -PassThru -WindowStyle Hidden
    if (!$locked.WaitOne(5000)) { throw "$Label fixture did not lock its executable." }
    $readyName = "Local\HKsLGT.Cleanup.$($process.Id)"
    $ready = [Threading.EventWaitHandle]::new($false, 'ManualReset', $readyName)
    $arguments = '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{0}" -InstallerPid {1} -ReadyEvent "{2}"' -f
      $helper, $process.Id, $readyName
    $stdout = Join-Path (Split-Path -Parent $Fixture) 'cleanup.out'
    $stderr = Join-Path (Split-Path -Parent $Fixture) 'cleanup.err'
    $options = @{ FilePath = $shell; ArgumentList = "$arguments -Verbose"; PassThru = $true;
      WindowStyle = 'Hidden'; RedirectStandardOutput = $stdout; RedirectStandardError = $stderr }
    $startup = [Diagnostics.Stopwatch]::StartNew()
    $cleanup = Start-Process @options
    # Retain a process handle so Windows PowerShell can read ExitCode after exit.
    $null = $cleanup.Handle

    if ($ExpectRejection) {
      if (!$cleanup.WaitForExit(45000) -or $cleanup.ExitCode -eq 0 -or $ready.WaitOne(0)) {
        throw "$Label cleanup accepted an unrelated executable."
      }
    } else {
      if (!$ready.WaitOne(45000)) {
        $diagnostics = (Get-Content -LiteralPath $stdout, $stderr) -join [Environment]::NewLine
        throw "$Label cleanup did not pin the setup executable. Child exited: $($cleanup.HasExited). $diagnostics"
      }
      "$Label ready after $($startup.ElapsedMilliseconds) ms"
      if (!(Test-Path -LiteralPath $Fixture -PathType Leaf)) { throw "$Label deleted before setup exited." }
      if ($BlockDeletion) {
        $blocker = [IO.File]::Open($Fixture, 'Open', 'Read', 'Read')
      }
    }
    $null = $allowExit.Set()
    if (!$process.WaitForExit(5000) -or $process.ExitCode -ne $FixtureExit) {
      throw "$Label fixture did not return the intended setup exit code."
    }
    if (!$cleanup.WaitForExit(10000)) { throw "$Label cleanup did not exit." }

    if ($FixtureExit -ne 0 -or $ExpectRejection -or $BlockDeletion) {
      if ($cleanup.ExitCode -eq 0 -or (Get-FileHash -LiteralPath $Fixture).Hash -cne $fixtureHash) {
        throw "$Label setup should have been preserved."
      }
    } elseif ($cleanup.ExitCode -ne 0 -or (Test-Path -LiteralPath $Fixture)) {
      $diagnostics = (Get-Content -LiteralPath $stdout, $stderr) -join [Environment]::NewLine
      throw "$Label setup was not deleted after exiting successfully. Helper exit: $($cleanup.ExitCode). Package exists: $(Test-Path -LiteralPath $Fixture). $diagnostics"
    }
    if ((Get-FileHash -LiteralPath $unrelated).Hash -cne $unrelatedHash) {
      throw "$Label affected an unrelated executable."
    }
    "$Label PASS"
  } finally {
    $null = $allowExit.Set()
    if ($blocker) { $blocker.Dispose() }
    foreach ($child in $cleanup, $process) {
      if ($child) {
        if (!$child.WaitForExit(5000)) { $child.Kill(); $child.WaitForExit() }
        $child.Dispose()
      }
    }
    if ($ready) { $ready.Dispose() }
    $allowExit.Dispose()
    $locked.Dispose()
  }
}

try {
  $source = Join-Path $scratch 'fixture.cs'
  $fixtureSource = @'
using System;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Threading;

[assembly: AssemblyCompany("MaxGameStudio")]
[assembly: AssemblyTitle("MaxGameStudio League")]
#if WRONG_PRODUCT
[assembly: AssemblyProduct("Unrelated Product")]
#else
[assembly: AssemblyProduct("MaxGameStudio League")]
#endif
[assembly: AssemblyFileVersion("1.0.1")]
[assembly: AssemblyInformationalVersion("1.0.1")]

internal static class Fixture
{
    private static int Main(string[] args)
    {
        using (EventWaitHandle locked = EventWaitHandle.OpenExisting(args[0] + ".Locked"))
        using (EventWaitHandle allowExit = EventWaitHandle.OpenExisting(args[0] + ".Exit"))
        using (FileStream image = File.Open(Assembly.GetExecutingAssembly().Location, FileMode.Open,
            FileAccess.Read, FileShare.Read))
        {
            locked.Set();
            if (!allowExit.WaitOne(60000))
                return 125;
            return int.Parse(args[1], CultureInfo.InvariantCulture);
        }
    }
}
'@
  [IO.File]::WriteAllText($source, $fixtureSource)
  $good = Join-Path $scratch 'Fixture.exe'
  $wrong = Join-Path $scratch 'Wrong.exe'
  & $compiler /nologo /target:winexe "/out:$good" $source
  if ($LASTEXITCODE -ne 0) { throw 'Valid setup fixture did not compile.' }
  & $compiler /nologo /target:winexe /define:WRONG_PRODUCT "/out:$wrong" $source
  if ($LASTEXITCODE -ne 0) { throw 'Unrelated executable fixture did not compile.' }

  foreach ($case in @(
      @{ Label = 'Successful renamed setup'; Source = $good; ExitCode = 0 },
      @{ Label = 'Failed setup'; Source = $good; ExitCode = 17 },
      @{ Label = 'Unrelated executable'; Source = $wrong; ExitCode = 0; Reject = $true },
      @{ Label = 'File sharing conflict'; Source = $good; ExitCode = 0; Block = $true }
    )) {
    $directory = Join-Path $scratch ([Guid]::NewGuid().ToString('n'))
    $null = [IO.Directory]::CreateDirectory($directory)
    $fixtureName = (-join ([char[]](0x5b89, 0x88c5))) + ' renamed setup.exe'
    $fixture = Join-Path $directory $fixtureName
    [IO.File]::Copy($case.Source, $fixture)
    $options = @{ Label = $case.Label; Fixture = $fixture; FixtureExit = $case.ExitCode;
      ExpectRejection = [bool]$case.Reject; BlockDeletion = [bool]$case.Block }
    Invoke-CleanupCase @options
  }
} finally {
  $target = Get-Item -LiteralPath $scratch -Force
  if ($target.Parent.FullName -cne $parent.FullName -or $target.Name -cne $scratchName -or
      ($target.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Unexpected cleanup test directory.'
  }
  Remove-Item -LiteralPath $target.FullName -Recurse -Force
}
