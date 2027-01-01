#Requires -Version 7.0
param(
  [Parameter(Mandatory)][ValidatePattern('(?-i)^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-beta\.(0|[1-9][0-9]*))?\z')][string]$Version,
  [Parameter(Mandatory)][string]$SourceDir,
  [Parameter(Mandatory)][string]$OutputDir,
  [string]$PredecessorCatalog,
  [string]$WebView2Bootstrapper,
  [switch]$VerifyCompanionWindows
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
  throw 'Use a Windows x64 PowerShell process.'
}
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$source = (Resolve-Path -LiteralPath $SourceDir).Path
$output = [IO.Path]::GetFullPath($OutputDir)
if (Test-Path -LiteralPath $output) { throw 'Choose a fresh artifact directory.' }
$leaguePin = '14557723706ccc0e0a9d62c470141d4cb7190fcd'
if ((git -C $source rev-parse HEAD).Trim() -cne $leaguePin) { throw 'Unexpected LeagueAkari checkout.' }
$revision = (git -C $root rev-parse HEAD).Trim()
if ($env:GITHUB_SHA -and $revision -cne $env:GITHUB_SHA) { throw 'Unexpected workflow checkout.' }

$known = [ordered]@{
  # Published 1.0.1-beta.9.
  'trusted-1.0.1-beta.9.json' = 'e99ab19f30af59fcffc3495c5b437758ff9a44555b88e4f3f3b05206a8fa1ca3'
  # Published 1.0.1-beta.8.
  'trusted-1.0.1-beta.8.json' = '9fad6e089840826dc9dab7c696d74e610b878839bb0c7e7f47cd17ff737788d1'
  # Published 1.0.1-beta.7.
  'trusted-1.0.1-beta.7.json' = '7be96fdffa0005f9d25b77f2eb13809b860404ad6887e575ecf5fb81ce2dad95'
  # Published 1.0.1-beta.6.
  'trusted-1.0.1-beta.6.json' = '7f24f5ded8a2f7d2e97ebad8aa32ef589d88305f97b18acf216475de18e52b56'
  # Published 1.0.1-beta.5.
  'trusted-1.0.1-beta.5.json' = '112a44d641c7404278cb862cd4af866d1fdd793b5f90eff21e2386c6509df537'
  # Published 1.0.1-beta.4.
  'trusted-1.0.1-beta.4.json' = '4414016136af38f7671ec40612adc18ef633abacee314c94cffe92b66da6c274'
  # Published 1.0.1-beta.3.
  'trusted-1.0.1-beta.3.json' = '58e456af2b6d62c86d8b11d16b83e79a543a285d5eff90e60daa2c0b170a0efc'
  # Published 1.0.1-beta.2.
  'trusted-1.0.1-beta.2.json' = '89390e3069d099191346deb9a4fcb38d8cc51c98b036928d2dc69e89e822132b'
  # Published 1.0.1-beta.1.
  'trusted-1.0.1-beta.1.json' = 'e554daecf2ff2137cab6a4e50ad3183fc013449d6a1b0cd10852237f17a521ed'
  # Published 1.0.0 from the Windows release workflow.
  'trusted-1.0.0.json' = 'f648e88e7bf86681fc5209c7369745c0ca9cc38b5e27681a90f9ced3df8e993a'
  # Exact native inventories from the delivered beta.21 through beta.34 installers.
  'trusted-1.0.0-beta.34.json' = '88ddd3ac97e5978d34bdc2faa8c9bdcd321aec3d1fc1357f7e2fc5da542ccd75'
  'trusted-1.0.0-beta.33.json' = '8337830437964e75e80b9a325017faee154a7ad8edcf853c2c04df126d8db2f8'
  'trusted-1.0.0-beta.32.json' = 'b9292fcd2b8a69c067a6301a381739ec1b2e141732f21c24b601eec0d89fd512'
  'trusted-1.0.0-beta.31.json' = '7be958abf4b942b410a389d883c9af367630a6eed20a8a8e95147e2cf94e2222'
  'trusted-1.0.0-beta.30.json' = '32552cc4e432ad9dc8983d2df9d1e2862fe7aee42cf92e31331bf82bb89f7181'
  'trusted-1.0.0-beta.29.json' = 'cfb45e58556743d2a904b60ae0fcf9e687cc2daf4d4d20cf60a768c9249b17e9'
  'trusted-1.0.0-beta.28.json' = '051c88e2abaa5fe6e15ed00d72fced1bb679014e43b5259bfcb959268069278c'
  'trusted-1.0.0-beta.27.json' = '7d2b2e891b62fe7046ecfba12872d25f76358e5b18d3924cc1fc23dd4520bbe8'
  'trusted-1.0.0-beta.26.json' = '3311bf19e4f46edf48bebe2e169cc9c896822f9fe211fdb7273385304cf93fbb'
  'trusted-1.0.0-beta.25.json' = '9290489ee21c1a71efb57e11f0db42f7b39a9afdd65ea4ddabbee3a66f2878f2'
  'trusted-1.0.0-beta.24.json' = '63317725552ed4409f5baf2261e083a86c91f6ef13fccc8bf0b71fefbf8b2768'
  'trusted-1.0.0-beta.23.json' = '630857e3d2ae2066097f9be9aa668e67f8f4e139518e16a9d61e07ead766b431'
  'trusted-1.0.0-beta.22.json' = 'b8760be16fde0df55f7b3875fe112adac4aaca1483f3daa8c0ce2531238e3e3d'
  'trusted-1.0.0-beta.21.json' = 'f60e980b84886ff93006bc0b5802ccc3277441ff1a5b02e7576ebed603ca33aa'
  # Exact native inventory from the beta.20 candidate delivered from run 46084352923.
  'trusted-1.0.0-beta.20.json' = '0309d12529d55b2d3e47c95591534f8e5c19d65b0bb026e33d0e280a963936af'
  # Exact native inventory from the beta.19 candidate delivered from run 46046497678.
  'trusted-1.0.0-beta.19.json' = '15c88c593a44207f3e4e3e5c80421c62a7fb71d4b184e37340f1f0a9bfec1a13'
  # Exact native inventory from the beta.18 candidate delivered from run 46030344287.
  'trusted-1.0.0-beta.18.json' = 'ca932a4f841a8c68f9a0f4757921596904c63f9bb13c56008580e6530dbdd7b8'
  # Pin the released beta.17 inventory even after the live test baseline moves.
  'trusted-1.0.0-beta.17.json' = '97e7eda4366823d93e0a2cd5ffce97ddde179eeb51c2bc180a32768c8ad600de'
  'trusted-1.0.0-beta.13.json' = '3f46a024b631c0b615fe7ea2610818e512892cfbfa94168e92cf7287286e3ac1'
  'trusted-1.0.0-beta.14.json' = '68304581334ce96a441d6140e13cfec18ea32f878660d76fdd12d4a2afa1c923'
  'trusted-1.0.0-beta.15.json' = 'df7e870ab9de3ebb6f03b78d7ec524883cebd6ffb676127b224c98b7df7976b0'
  'trusted-1.0.0-beta.16-final.json' = '9a5698c4fcabb73375a3a06f4889b6971ffbd4fbaf8c14917e0cf93b45b1216f'
  'trusted-1.0.0-beta.16-interactive.json' = '08abc5eb5cf0d473a3e1c8305a2abef710faf066a72951bbd112e92216eff1ea'
  'trusted-1.0.0-beta.16-preview.json' = 'dc5d1b5b204c7115d21fda8d6b9203f95d2cc4ac04f1bf6f080b8536876bc08c'
  'trusted-1.0.0-beta.5.json' = '85c33b257b4bcb4faa77ea8bbe947cd69deadbffdda0618711e0cc5177d50bc9'
  'trusted-1.0.0-beta.8.json' = '358d78e5417cadeff0153539e2f99cbe8b0be5a6123c0b58e1182005334aac7b'
}
$catalogRoot = Join-Path $PSScriptRoot 'native-legacy'
if (Test-Path -LiteralPath (Join-Path $catalogRoot 'trusted-1.0.0-beta.12.json') -PathType Leaf) {
  $known['trusted-1.0.0-beta.12.json'] = '2c982b25c841bc21c28fe305cdc6fe191e1c4b51c51aa50c745db592e7c2825b'
}
$catalogPaths = @($known.Keys | ForEach-Object { Join-Path $catalogRoot $_ })
$catalogHashes = @($known.Values)
if ($PredecessorCatalog) {
  $extra = Get-Item -LiteralPath $PredecessorCatalog
  $extraHash = (Get-FileHash -LiteralPath $extra.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($extraHash -notin $catalogHashes) {
    $catalogPaths += $extra.FullName
    $catalogHashes += $extraHash
  }
}

$bootstrapUrl = 'https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/cc1101bc-3d8a-4c67-8678-b753ccdc08ad/MicrosoftEdgeWebview2Setup.exe'
$bootstrapHash = 'fc2972da71d43e0c57b8d85a5cb9b200ed221f723cf43052d08ca722eb0bb22e'
$desktop = Join-Path $root 'rust/league-desktop'
$cargoTarget = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) } else { Join-Path $desktop 'target' }
$target = 'x86_64-pc-windows-msvc'
$scratchName = 'hkslgt-build-' + [Guid]::NewGuid().ToString('n')
$scratch = [IO.Directory]::CreateDirectory((Join-Path $desktop $scratchName)).FullName
$oldConfig = $env:TAURI_CONFIG
$oldEncodedRustFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
  if (!$WebView2Bootstrapper) {
    $WebView2Bootstrapper = Join-Path $scratch 'MicrosoftEdgeWebview2Setup.exe'
    Invoke-WebRequest -Uri $bootstrapUrl -OutFile $WebView2Bootstrapper -TimeoutSec 90
  }
  if ((Get-FileHash -LiteralPath $WebView2Bootstrapper -Algorithm SHA256).Hash -ine $bootstrapHash) {
    throw 'The WebView2 bootstrapper differs from the pinned Microsoft download.'
  }
  $renderer = Join-Path $scratch 'renderer'
  & (Join-Path $PSScriptRoot 'stage-league-runtime.ps1') -SourceDir $source -OutputDir $renderer -Version $Version
  $env:TAURI_CONFIG = @{
    version = $Version
    build = @{ frontendDist = "$scratchName/renderer" }
    bundle = @{ icon = @("$scratchName/renderer/league.ico") }
  } | ConvertTo-Json -Depth 4 -Compress
  $cargoHome = if ($env:CARGO_HOME) { [IO.Path]::GetFullPath($env:CARGO_HOME) } else { Join-Path $env:USERPROFILE '.cargo' }
  $buildRoots = [ordered]@{ cargo = $cargoHome; target = $cargoTarget; source = $root }
  $remapFlags = foreach ($name in $buildRoots.Keys) {
    $directory = $buildRoots[$name].TrimEnd('\', '/')
    $prefix = "W:/hkslgt/$name"
    "--remap-path-prefix=$directory=$prefix"
    "--remap-path-prefix=$($directory.Replace('\', '/'))=$prefix"
  }
  $separator = [char]31
  $priorFlags = $oldEncodedRustFlags
  if ($null -eq $priorFlags -and $env:RUSTFLAGS) {
    $priorFlags = ($env:RUSTFLAGS.Split(' ', [StringSplitOptions]::RemoveEmptyEntries) -join $separator)
  }
  $env:CARGO_ENCODED_RUSTFLAGS = (@($priorFlags) + $remapFlags | Where-Object { $_ }) -join $separator

  $cargoArgs = @('--release', '--locked', '--target', $target, '--target-dir', $cargoTarget)
  $desktopManifest = Join-Path $desktop 'Cargo.toml'
  # Cargo is invoked directly here, so enable the feature that Tauri's build CLI sets.
  $desktopCargoArgs = $cargoArgs + @('--manifest-path', $desktopManifest, '--features', 'tauri/custom-protocol')
  cargo test @cargoArgs --manifest-path (Join-Path $root 'rust/Cargo.toml') -p maxgamestudio-league-core
  cargo test @desktopCargoArgs -- --test-threads=1
  if ($VerifyCompanionWindows) {
    $companionTest = 'desktop::companion_window_smoke::champ_select_opens_real_windows'
    cargo test @desktopCargoArgs $companionTest -- --ignored --exact --nocapture
    # The full match flow reuses the room window. Exercise its first creation during a history read as well.
    $scenarios = [ordered]@{
      # A second cold run also covers the intermittent room-open timing regression.
      HKSLGT_HISTORY_ONLY = @('1', '1')
      HKSLGT_HISTORY_CDN_ONLY = '1'
      HKSLGT_CONSECUTIVE_KIWI_ONLY = '1'
      HKSLGT_PARTIAL_KIWI_ONLY = '1'
      HKSLGT_CHAMPION_PICKER_ONLY = '1'
      HKSLGT_POST_GAME_ONLY = '1'
      HKSLGT_SELECTION_EVENT_ONLY = '1'
      HKSLGT_SELECTION_START_ORDER = @(
        'toolbox-first', 'lobby-first', 'lcu-draft', 'http-404',
        'fresh-toolbox-next-draft', 'fresh-toolbox-next-draft-opening'
      )
    }
    foreach ($scenario in $scenarios.Keys) {
      $previousScenario = [Environment]::GetEnvironmentVariable($scenario)
      try {
        foreach ($value in $scenarios[$scenario]) {
          [Environment]::SetEnvironmentVariable($scenario, $value)
          cargo test @desktopCargoArgs $companionTest -- --ignored --exact --nocapture
        }
      } finally {
        if ($null -eq $previousScenario) {
          Remove-Item -LiteralPath "Env:$scenario"
        } else {
          [Environment]::SetEnvironmentVariable($scenario, $previousScenario)
        }
      }
    }
    foreach ($case in @(
      'lobby_and_chat_automations_use_verified_routes_and_claim_writes_once',
      'rematch_and_reconnect_wait_for_their_deadlines_and_send_once',
      'ready_check_event_wakes_monitor_and_accepts_once_with_slow_lcu_reads',
      'second_ready_check_after_accept_is_accepted_again_without_intermediate_champ_select',
      'an_answered_ready_check_can_be_reused_after_a_teammate_times_out',
      'second_ready_check_retries_when_the_requeue_event_beats_http_gameflow',
      'new_pending_ready_check_restarts_accept_delay_after_delete_create',
      'missing_direct_ready_check_never_accepts_stale_search_pending',
      'polling_baseline_accept_waits_for_next_two_second_monitor_tick',
      'monitor_falls_back_to_normal_polling_after_event_socket_closes',
      'ready_check_event_does_not_accept_non_aram_queue',
      'ready_check_rejects_conflicting_flow_and_lobby_queue_numbers',
      'post_game_ballot_event_wakes_fast_and_return_observes_upstream_deadline',
      'post_game_ballot_event_is_not_lost_during_slow_optional_sequence_read',
      'post_game_incomplete_successful_revalidation_requires_a_verified_ballot'
    )) {
      cargo test @desktopCargoArgs "client_runtime::ready_accept_smoke::$case" -- --ignored --exact --nocapture
    }
  }
  cargo build @desktopCargoArgs

  $release = Join-Path $cargoTarget "$target/release"
  $payload = [IO.Directory]::CreateDirectory((Join-Path $scratch 'payload')).FullName
  $runtime = Join-Path $payload 'MaxGameStudioLeagueToolbox.exe'
  Copy-Item -LiteralPath (Join-Path $release 'maxgamestudio-league-desktop.exe') -Destination $runtime
  $loader = Join-Path $release 'WebView2Loader.dll'
  if (Test-Path -LiteralPath $loader -PathType Leaf) { Copy-Item -LiteralPath $loader -Destination $payload }
  $options = @{
    SourceDir = $source; UnpackedDir = $payload; InstallerOutputDir = $output; Version = $Version
    WebView2Bootstrapper = $WebView2Bootstrapper; LegacyInventory = $catalogPaths; LegacyInventorySHA256 = $catalogHashes
  }
  & (Join-Path $PSScriptRoot 'build-league-installer.ps1') @options
  $setup = Get-Item -LiteralPath (Join-Path $output "MaxGameStudioLeague_$($Version)_x64-setup.exe")
  $hash = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
  "$hash *$($setup.Name)" | Set-Content -LiteralPath "$($setup.FullName).sha256" -Encoding ascii
  [ordered]@{
    version = $Version; sourceCommit = $revision; leagueAkariCommit = $leaguePin
    installer = $setup.Name; installerSha256 = $hash; installerBytes = $setup.Length
    executableSha256 = (Get-FileHash -LiteralPath $runtime -Algorithm SHA256).Hash.ToLowerInvariant()
    webView2BootstrapperSha256 = $bootstrapHash; priorCatalogSha256 = $catalogHashes
    node = (node --version).Trim(); rustc = (rustc --version).Trim(); target = $target
    runnerImage = $env:ImageOS; imageVersion = $env:ImageVersion; workflowRunId = $env:GITHUB_RUN_ID
  } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $output 'provenance.json') -Encoding utf8NoBOM
} finally {
  $env:TAURI_CONFIG = $oldConfig
  $env:CARGO_ENCODED_RUSTFLAGS = $oldEncodedRustFlags
  $temporary = Get-Item -LiteralPath $scratch -Force
  if ($temporary.Parent.FullName -ine $desktop -or $temporary.Name -cne $scratchName -or
      ($temporary.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Unexpected temporary build directory.'
  }
  Remove-Item -LiteralPath $temporary.FullName -Recurse -Force
}
