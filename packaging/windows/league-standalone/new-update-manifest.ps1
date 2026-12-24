#Requires -Version 7.0
# Use the locked desktop test binary from this checkout. Do not copy key material into a feed.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Installer,
  [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}\z')][string]$InstallerSha256,
  [Parameter(Mandatory)][string]$DesktopTestBinary,
  [Parameter(Mandatory)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$package = Get-Item -LiteralPath $Installer
$version = $package.VersionInfo.ProductVersion
if ($version -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-beta\.(0|[1-9][0-9]*))?\z' -or
    $package.VersionInfo.ProductName -cne 'MaxGameStudio League' -or
    $package.Name -cne "MaxGameStudioLeague_${version}_x64-setup.exe") {
  throw 'Expected a League installer with matching embedded version and filename.'
}
$beta = $version.Contains('-beta.')
$feed = if ($beta) { 'league-beta.json' } else { 'league-latest.json' }
$channel = if ($beta) { 'beta' } else { 'stable' }
$tag = "league-v$version"
$output = Join-Path (Resolve-Path -LiteralPath $OutputDirectory).Path $feed
$verifier = (Get-Item -LiteralPath $DesktopTestBinary).FullName
$signaturePath = $package.FullName + '.sig'
$signature = (Get-Content -LiteralPath $signaturePath -Raw).Trim()
$hash = (Get-FileHash -LiteralPath $package.FullName).Hash.ToLowerInvariant()
if ($hash -ine $InstallerSha256 -or !$signature -or (Test-Path -LiteralPath $output)) {
  throw 'Check the accepted SHA-256, signature and unused output path.'
}
$oldInstaller = $env:MGS_LEAGUE_SIGNED_UPDATE_INSTALLER
$oldVersion = $env:MGS_LEAGUE_SIGNED_UPDATE_VERSION
try {
  $env:MGS_LEAGUE_SIGNED_UPDATE_INSTALLER = $package.FullName
  $env:MGS_LEAGUE_SIGNED_UPDATE_VERSION = $version
  $results = & $verifier 'signed_release_installer_matches_embedded_league_key' --ignored --test-threads=1
  if ($LASTEXITCODE -ne 0 -or !($results -match '^test result: ok\. 1 passed; 0 failed;')) {
    throw 'The desktop updater did not verify exactly one signed installer.'
  }
} finally {
  $env:MGS_LEAGUE_SIGNED_UPDATE_INSTALLER = $oldInstaller
  $env:MGS_LEAGUE_SIGNED_UPDATE_VERSION = $oldVersion
}
if ((Get-FileHash -LiteralPath $package.FullName).Hash -ine $hash -or
    (Get-Content -LiteralPath $signaturePath -Raw).Trim() -cne $signature) {
  throw 'Installer or signature changed during verification.'
}
$manifest = [ordered]@{
  product='maxgamestudio-league'; channel=$channel; version=$version; tag=$tag
  url="https://github.com/INEEDBUG/HKsLGT/releases/download/$tag/$($package.Name)"
  sha256=$hash; size=$package.Length; signature=$signature
}
$manifest | ConvertTo-Json | Out-File -LiteralPath $output -Encoding utf8NoBOM -NoClobber
"Verified $version and wrote $feed ($hash)"
