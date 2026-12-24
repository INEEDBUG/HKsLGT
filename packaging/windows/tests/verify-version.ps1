#Requires -Version 7.0
# Exercise parameter validation without building, installing or signing anything.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$missing = Join-Path $PSScriptRoot ('missing-' + [guid]::NewGuid().ToString('n'))
foreach ($script in 'build-windows.ps1', 'stage-league-runtime.ps1', 'build-league-installer.ps1') {
  $params = @{ SourceDir = $missing; OutputDir = $missing }
  if ($script -eq 'build-league-installer.ps1') {
    $params = @{ SourceDir=$missing; UnpackedDir=$missing; InstallerOutputDir=$missing; WebView2Bootstrapper=$missing }
  }
  foreach ($version in '1.0.0', '1.0.0-beta.34', '2.0.1', '01.0.0', '1.00.0', '1.0.0-rc.1', '1.0.0-beta.034', '1.0.0-BETA.34', '1.0.0+build', "1.0.0`n") {
    $valid = $version -cin @('1.0.0', '1.0.0-beta.34', '2.0.1')
    try {
      & (Join-Path $root $script) @params -Version $version
      throw "Missing source accepted by $script"
    } catch {
      $resolvedSource = $_.CategoryInfo.Category -eq 'ObjectNotFound' -and $_.Exception.Message.Contains($missing)
      $rejectedVersion = $_.FullyQualifiedErrorId -like 'ParameterArgumentValidationError*' -or $_.Exception.Message.StartsWith('Expected a League version')
      if (($valid -and !$resolvedSource) -or (!$valid -and !$rejectedVersion)) {
        throw "Unexpected $script validation for [$version] $($_.Exception.Message)"
      }
    }
  }
}
'Validated production installer versions (stable + beta), including invalid spellings.'
