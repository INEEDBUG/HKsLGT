#Requires -Version 7.1
[CmdletBinding()]
param(
  [Parameter(Mandatory)][ValidateSet('stable', 'beta', IgnoreCase = $false)][string]$Channel,
  [Parameter(Mandatory)][string]$InputPath,
  [Parameter(Mandatory)][string]$OutputPath
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

$inputFile = (Get-Item -LiteralPath $InputPath).FullName
$outputFile = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
$outputDirectory = [IO.Path]::GetDirectoryName($outputFile)
if (Test-Path -LiteralPath $outputFile) {
  throw 'The output path already exists.'
}
if (![IO.Directory]::Exists($outputDirectory)) {
  throw 'The output directory must already exist.'
}

$helper = Join-Path $PSScriptRoot 'sign-notices.mjs'
$canonical = & node $helper prepare $Channel $inputFile
if ($LASTEXITCODE -ne 0 -or !$canonical) {
  throw 'Notice payload validation failed.'
}
$data = [Convert]::FromBase64String($canonical)

$publicKeyPath = Join-Path $PSScriptRoot '../../../rust/league-desktop/notice.pub'
$publicKey = [IO.File]::ReadAllText($publicKeyPath).Trim()
$publicKeyBytes = [Convert]::FromBase64String($publicKey)
if ($publicKeyBytes.Length -ne 65 -or $publicKeyBytes[0] -ne 4 -or
    [Convert]::ToBase64String($publicKeyBytes) -cne $publicKey) {
  throw 'Expected the uncompressed P-256 public key in standard base64.'
}

$provider = [System.Security.Cryptography.CngProvider]::MicrosoftSoftwareKeyStorageProvider
$key = [System.Security.Cryptography.CngKey]::Open('HKsLGT.Notices.v1', $provider)
$signer = $null
try {
  $signer = [System.Security.Cryptography.ECDsaCng]::new($key)
  $parameters = $signer.ExportParameters($false)
  if ($parameters.Curve.Oid.Value -ne '1.2.840.10045.3.1.7') {
    throw 'The Windows notice signing key must use P-256.'
  }
  $actualKey = [byte[]](@(4) + $parameters.Q.X + $parameters.Q.Y)
  if ([Convert]::ToBase64String($actualKey) -cne $publicKey) {
    throw 'The Windows notice signing key does not match notice.pub.'
  }
  $hash = [System.Security.Cryptography.HashAlgorithmName]::SHA256
  $format = [System.Security.Cryptography.DSASignatureFormat]::IeeeP1363FixedFieldConcatenation
  $signature = $signer.SignData($data, $hash, $format)
  if ($signature.Length -ne 64 -or !$signer.VerifyData($data, $signature, $hash, $format)) {
    throw 'The generated notice signature failed verification.'
  }
} finally {
  if ($null -ne $signer) { $signer.Dispose() }
  $key.Dispose()
}

$signatureText = [Convert]::ToBase64String($signature)
$encodedFeed = $canonical | & node $helper format $signatureText
if ($LASTEXITCODE -ne 0 -or !$encodedFeed) {
  throw 'Notice feed formatting failed.'
}
$feed = [Convert]::FromBase64String($encodedFeed)

# Stage beside the destination so the final move is on the same volume.
$tempPath = Join-Path $outputDirectory ([IO.Path]::GetRandomFileName())
$tempFile = [IO.File]::Open($tempPath, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
try {
  try {
    $tempFile.Write($feed, 0, $feed.Length)
  } finally {
    $tempFile.Dispose()
  }
  [IO.File]::Move($tempPath, $outputFile)
  $tempPath = $null
} finally {
  if ($null -ne $tempPath) { [IO.File]::Delete($tempPath) }
}

Write-Output $outputFile
