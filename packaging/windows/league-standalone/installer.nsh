!include "nsDialogs.nsh"
!include "LogicLib.nsh"

!define MGS_LEAGUE_GUARD "${__FILEDIR__}\destination-guard.ps1"
!define MGS_LEAGUE_RETIRE "${__FILEDIR__}\retire-user-install.ps1"
!define MGS_LEAGUE_SHORTCUT_TARGET "${__FILEDIR__}\shortcut-target.ps1"
!define MGS_LEAGUE_INVENTORY "${__FILEDIR__}\maxgamestudio-runtime-hashes.json"
!ifdef MGS_LEAGUE_NATIVE_PACKAGE
  !define MGS_LEAGUE_FINISH "${__FILEDIR__}\finish-installer.ps1"
  !define MGS_LEAGUE_PRIOR_INVENTORY "${__FILEDIR__}\prior-program-hashes.json"
  !define MGS_LEAGUE_WEBVIEW2_BOOTSTRAPPER "${__FILEDIR__}\MicrosoftEdgeWebview2Setup.exe"
  !define MGS_LEAGUE_WEBVIEW2_VERIFIER "${__FILEDIR__}\verify-webview2-bootstrapper.ps1"
!endif

!macro leagueRunGuard
  InitPluginsDir
  File "/oname=$PLUGINSDIR\mgs-league-destination.ps1" "${MGS_LEAGUE_GUARD}"
  File "/oname=$PLUGINSDIR\retire-user-install.ps1" "${MGS_LEAGUE_RETIRE}"
  File "/oname=$PLUGINSDIR\shortcut-target.ps1" "${MGS_LEAGUE_SHORTCUT_TARGET}"
  File "/oname=$PLUGINSDIR\maxgamestudio-runtime-hashes.json" "${MGS_LEAGUE_INVENTORY}"
  System::Call 'kernel32::SetEnvironmentVariableW(w "MGS_LEAGUE_INSTALL_PHASE", w "$R0") i.r0'
  System::Call 'kernel32::SetEnvironmentVariableW(w "MGS_LEAGUE_INSTALL_DEST", w "$R1") i.r0'
  System::Call 'kernel32::SetEnvironmentVariableW(w "MGS_LEAGUE_DATA_DEST", w "$R2") i.r0'
  System::Call 'kernel32::SetEnvironmentVariableW(w "MGS_LEAGUE_INSTALL_SCOPE", w "$R3") i.r0'
  StrCpy $0 "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
  IfFileExists "$0" +2 0
  StrCpy $0 "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
  nsExec::ExecToStack '"$0" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\mgs-league-destination.ps1"'
  Pop $R7
  Pop $R6
  StrCpy $R6 $R6 4
!macroend

!ifdef MGS_LEAGUE_NATIVE_PACKAGE
  !ifdef BUILD_UNINSTALLER
    !macro customRemoveFiles
      SetOutPath "$WINDIR"
      StrCpy $R0 "native-uninstall"
      StrCpy $R1 "$INSTDIR"
      StrCpy $R2 ""
      StrCpy $R3 $installMode
      System::Call 'kernel32::SetEnvironmentVariableW(w "MGS_LEAGUE_UNINSTALL_IMAGE", w "$EXEPATH") i.r0'
      !insertmacro leagueRunGuard
      ${If} $R7 != 0
        MessageBox MB_ICONEXCLAMATION "无法安全移除工具箱程序。请关闭工具箱并确认当前安装登记后重试。" /SD IDOK
        SetErrorLevel 2
        Quit
      ${EndIf}
      ${If} $R6 == "LG10"
        Delete "$INSTDIR\${UNINSTALL_FILENAME}"
      ${EndIf}
      RMDir "$INSTDIR"
    !macroend
  !endif
!endif

!ifndef BUILD_UNINSTALLER
Var LeagueDataPath
Var LeagueDataEdit
Var LeagueProgramPath
Var LeagueProgramEdit
Var LeagueMutex
Var LeagueDeferUserData
Var LeagueIncompleteScopes
Var LeagueRepair

!ifdef MGS_LEAGUE_NATIVE_PACKAGE
Var LeagueUpdatePackage
Var LeagueInstallComplete

!macro customFinishPage
  !define MUI_PAGE_CUSTOMFUNCTION_PRE LeagueFinishPre
  !define MUI_FINISHPAGE_RUN
  !define MUI_FINISHPAGE_RUN_TEXT "启动英雄联盟工具箱"
  !define MUI_FINISHPAGE_RUN_FUNCTION LeagueStartToolbox
  !define MUI_FINISHPAGE_SHOWREADME
  !define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
  !define MUI_FINISHPAGE_SHOWREADME_TEXT "删除本次安装包（不影响工具箱和数据）"
  !define MUI_FINISHPAGE_SHOWREADME_FUNCTION LeagueCleanup
  !insertmacro MUI_PAGE_FINISH
!macroend
!endif

!macro customPageAfterChangeDir
  Page custom LeagueDataPage LeagueDataLeave
!macroend

!macro customInit
  ${If} ${UAC_IsInnerInstance}
    ; The outer process requested machine scope. The credential account may also have HKCU installs.
    !insertmacro setInstallModePerAllUsers
    StrCpy $hasPerMachineInstallation "1"
    StrCpy $hasPerUserInstallation "0"
  ${Else}
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Global\MaxGameStudio.InstallDirectoryOwnership") p.r0'
    StrCpy $LeagueMutex $0
    StrCpy $1 4294967295
    ${If} $LeagueMutex P<> 0
      System::Call 'kernel32::WaitForSingleObject(p r0, i 0) i.r1'
    ${EndIf}
    ${If} $1 != 0
    ${AndIf} $1 != 128
      MessageBox MB_ICONEXCLAMATION "另一个 MaxGameStudio 安装向导正在运行。" /SD IDOK
      SetErrorLevel 2
      Abort
    ${EndIf}
  ${EndIf}
  StrCpy $LeagueIncompleteScopes 0
  ${If} ${Silent}
    StrCpy $LeagueProgramPath $INSTDIR
    Call LeagueValidateDestination
  ${Else}
    StrCpy $R0 "registrations"
    Call LeagueRunForUser
    ${If} $R7 == 8
    ${OrIf} $R7 == 16
    ${OrIf} $R7 == 24
      StrCpy $LeagueIncompleteScopes $R7
      IntOp $0 $LeagueIncompleteScopes & 8
      ${If} $0 != 0
        StrCpy $hasPerUserInstallation "0"
      ${EndIf}
      IntOp $0 $LeagueIncompleteScopes & 16
      ${If} $0 != 0
        StrCpy $hasPerMachineInstallation "0"
      ${EndIf}
      StrCpy $R7 0
    ${EndIf}
  ${EndIf}
  ${If} $R7 != 0
    ${If} ${Silent}
      Call LeagueShowDestinationError
    ${Else}
      MessageBox MB_ICONEXCLAMATION "无法核对已有工具箱的安装登记或文件。请联系维护者。"
    ${EndIf}
    SetErrorLevel 2
    Abort
  ${EndIf}
!macroend

; Directory validation already checks for running copies. Never kill another account's app.
!macro customCheckAppRunning
!macroend

!macro customUnInstallCheck
  ${If} ${Errors}
  ${OrIf} $R0 != 0
    MessageBox MB_ICONEXCLAMATION "无法卸载旧版工具箱。请检查旧版程序目录后重试安装。" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
!macroend

; The custom include is prepended before electron-builder loads MUI2.
!macro customHeader
!ifdef MGS_LEAGUE_NATIVE_PACKAGE
; Only a live one-click request may skip directory selection. This process never
; terminates the toolbox or a game. Signal readiness and wait for normal exit.
Function LeagueUpdateHandoff
  ${GetParameters} $0
  ${GetOptions} "$0" "/HKsLGTUpdate=" $1
  ${If} ${Errors}
    Return
  ${EndIf}
  ${GetOptions} "$0" "/HKsLGTPackage=" $LeagueUpdatePackage
  ${If} $LeagueUpdatePackage != "keep"
  ${AndIf} $LeagueUpdatePackage != "delete"
    Goto handoffFailed
  ${EndIf}
  ${StdUtils.TestParameter} $2 "updated"
  ${If} $2 != "true"
  ${OrIf} $LeagueIncompleteScopes != 0
    Goto handoffFailed
  ${EndIf}
  ReadRegStr $2 SHCTX "${INSTALL_REGISTRY_KEY}" "InstallLocation"
  ${If} $2 == ""
  ${OrIf} $2 != $INSTDIR
    Goto handoffFailed
  ${EndIf}
  IfFileExists "$INSTDIR\MaxGameStudioLeagueToolbox.exe" 0 handoffFailed
  ; Synchronize only. Never request process termination rights.
  System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i r1) p.r2'
  ${If} $2 P= 0
    Goto handoffFailed
  ${EndIf}
  System::Call 'kernel32::OpenEventW(i 2, i 0, w "Local\HKsLGT.Update.$1") p.r3'
  StrCpy $4 -1
  ${If} $3 P<> 0
    System::Call 'kernel32::SetEvent(p r3) i.r5'
    System::Call 'kernel32::CloseHandle(p r3)'
    ${If} $5 != 0
      System::Call 'kernel32::WaitForSingleObject(p r2, i 30000) i.r4'
    ${EndIf}
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r2)'
  ${If} $4 == 0
    Return
  ${EndIf}
  handoffFailed:
    MessageBox MB_ICONEXCLAMATION "无法完成一键更新。安装包已保留，请退出工具箱后手动打开安装包。"
    SetErrorLevel 2
    Quit
FunctionEnd

Function LeagueStartToolbox
  ${If} $LeagueInstallComplete == "1"
    StrCpy $1 ""
    ${If} $LeagueUpdatePackage != ""
      StrCpy $1 "--updated"
    ${EndIf}
    ${StdUtils.ExecShellAsUser} $0 "$INSTDIR\MaxGameStudioLeagueToolbox.exe" "open" "$1"
  ${EndIf}
FunctionEnd

Function LeagueFinishPre
  ${If} $LeagueUpdatePackage != ""
    ${If} $LeagueInstallComplete == "1"
      ${If} $LeagueUpdatePackage == "delete"
        Call LeagueCleanup
      ${EndIf}
      Call LeagueStartToolbox
    ${EndIf}
    Abort
  ${EndIf}
FunctionEnd

Function LeagueCleanup
  ${If} $LeagueInstallComplete != "1"
    Return
  ${EndIf}
  ${If} ${UAC_IsInnerInstance}
    !insertmacro UAC_AsUser_Call Function LeagueCleanupAsUser ${UAC_SYNCREGISTERS}
  ${Else}
    Call LeagueCleanupAsUser
  ${EndIf}
  ${If} $R7 != 0
    MessageBox MB_ICONINFORMATION "工具箱已安装，无法自动清理本次安装包。请在向导退出后手动删除。"
  ${EndIf}
FunctionEnd

; NSIS holds the running setup open until exit. Keep the original user's helper
; alive only long enough to dispose of the file it opened before we exited.
Function LeagueCleanupAsUser
  StrCpy $R7 -1
  InitPluginsDir
  File "/oname=$PLUGINSDIR\finish-installer.ps1" "${MGS_LEAGUE_FINISH}"
  System::Call 'kernel32::GetCurrentProcessId() i.r2'
  System::Call 'kernel32::CreateEventW(p 0, i 0, i 0, w "Local\HKsLGT.Cleanup.$2") p.r3'
  ${If} $3 P= 0
    Return
  ${EndIf}
  StrCpy $0 "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
  IfFileExists "$0" +2 0
  StrCpy $0 "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
  ClearErrors
  Exec '"$0" -WindowStyle Hidden -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\finish-installer.ps1" -InstallerPid $2 -ReadyEvent "Local\HKsLGT.Cleanup.$2"'
  ${IfNot} ${Errors}
    System::Call 'kernel32::WaitForSingleObject(p r3, i 45000) i.R7'
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r3)'
FunctionEnd
!endif

Function LeagueRunForUser
  StrCpy $R1 $LeagueProgramPath
  StrCpy $R2 $LeagueDataPath
  StrCpy $R3 $installMode
  StrCpy $R6 ""
  StrCpy $R7 "error"
  ${If} ${UAC_IsInnerInstance}
    !insertmacro UAC_AsUser_Call Function LeagueUserAction ${UAC_SYNCREGISTERS}
  ${Else}
    Call LeagueUserAction
  ${EndIf}
FunctionEnd

Function LeagueCheckMachineDestination
  ; Validate Program Files and HKLM independently in the process that writes machine files.
  StrCpy $R0 "machine"
  StrCpy $R1 $LeagueProgramPath
  StrCpy $R2 ""
  StrCpy $R3 "all"
  Call LeagueUserAction
FunctionEnd

Function LeagueValidateDestination
  StrCpy $LeagueRepair "0"
  StrCpy $R0 "selection"
  Call LeagueRunForUser
  ${If} $R7 == 5
    StrCpy $LeagueRepair "1"
    StrCpy $R7 0
  ${EndIf}
  ${If} $R7 == 0
  ${AndIf} $installMode == "all"
    Call LeagueCheckMachineDestination
    ${If} $R7 == 5
      StrCpy $LeagueRepair "1"
      StrCpy $R7 0
    ${ElseIf} $R7 != 0
      StrCpy $R7 6
    ${EndIf}
  ${EndIf}
FunctionEnd

Function LeagueShowDestinationError
  ${If} $R7 == 3
    MessageBox MB_ICONEXCLAMATION "请先关闭英雄联盟工具箱，再继续安装。" /SD IDOK
  ${ElseIf} $R7 == 6
    MessageBox MB_ICONEXCLAMATION "无法验证 Program Files 中的共用程序目录。请检查现有安装，或选择仅为我安装。" /SD IDOK
  ${Else}
    StrCpy $0 "LG00"
    ${If} $R6 == "LG01"
    ${OrIf} $R6 == "LG02"
    ${OrIf} $R6 == "LG03"
    ${OrIf} $R6 == "LG04"
    ${OrIf} $R6 == "LG05"
      StrCpy $0 $R6
    ${ElseIf} $R7 == "error"
      StrCpy $0 "LGPS"
    ${EndIf}
    MessageBox MB_ICONEXCLAMATION "无法验证工具箱安装（$0）。请选择独立的空目录，或确认当前安装的登记和文件完整。" /SD IDOK
  ${EndIf}
FunctionEnd

Function LeagueUserAction
  ; Private data phases use the original user's token. The machine phase reads only HKLM.
  ${If} $R0 == "default"
    SetShellVarContext current
    StrCpy $R4 "$APPDATA\MaxGameStudioLeague\Profile"
    ClearErrors
    FileOpen $0 "$APPDATA\MaxGameStudioLeague\data-location.txt" r
    ${IfNot} ${Errors}
      FileReadUTF16LE $0 $R4
      FileClose $0
    ${EndIf}
    ${If} $installMode == "all"
      SetShellVarContext all
    ${EndIf}
    StrCpy $R7 0
    Return
  ${EndIf}

  !ifdef MGS_LEAGUE_NATIVE_PACKAGE
    Push $OUTDIR
    SetOutPath "$WINDIR"
    File "/oname=$PLUGINSDIR\prior-program-hashes.json" "${MGS_LEAGUE_PRIOR_INVENTORY}"
  !endif
  !insertmacro leagueRunGuard
  !ifdef MGS_LEAGUE_NATIVE_PACKAGE
    Pop $0
    SetOutPath "$0"
  !endif
FunctionEnd

Function LeagueDataPage
  StrCpy $LeagueProgramPath $INSTDIR
  !ifdef MGS_LEAGUE_NATIVE_PACKAGE
    Call LeagueUpdateHandoff
    ${If} $LeagueUpdatePackage != ""
      ; Keep the registered program and existing data locator. The install
      ; section still validates ownership and the complete payload.
      Abort
    ${EndIf}
  !endif
  StrCpy $LeagueDeferUserData "0"
  ${If} $installMode == "all"
  ${AndIfNot} ${UAC_IsInnerInstance}
  ${AndIf} ${UAC_IsAdmin}
    StrCpy $LeagueDeferUserData "1"
    StrCpy $LeagueDataPath ""
  ${ElseIf} $LeagueDataPath == ""
    StrCpy $R0 "default"
    Call LeagueRunForUser
    ${If} $R7 != 0
    ${OrIf} $R4 == ""
      MessageBox MB_ICONEXCLAMATION "无法读取启动安装的 Windows 用户的数据目录。"
      SetErrorLevel 2
      Quit
    ${EndIf}
    StrCpy $LeagueDataPath $R4
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "选择工具箱安装和数据目录" "程序与数据使用不同的目录，卸载时保留数据。"
  nsDialogs::Create 1018
  Pop $0
  ${if} $0 == error
    SetErrorLevel 2
    Quit
  ${endif}
  ${If} $installMode == "all"
    StrCpy $LeagueProgramPath "$PROGRAMFILES64\MaxGameStudioLeagueToolbox"
    StrCpy $1 "所有用户版的程序目录固定在 Program Files。个人数据单独保存。"
    IntOp $0 $LeagueIncompleteScopes & 16
    ${If} $0 != 0
      StrCpy $1 "旧版安装不完整。若共用程序目录仍有文件，请选择仅为我安装。"
    ${EndIf}
  ${Else}
    StrCpy $1 "程序安装目录。全新安装请使用空文件夹。"
    IntOp $0 $LeagueIncompleteScopes & 8
    ${If} $0 != 0
      StrCpy $LeagueProgramPath "$LOCALAPPDATA\Programs\MaxGameStudioLeagueToolbox"
      IfFileExists "$LeagueProgramPath\*.*" 0 +2
        StrCpy $LeagueProgramPath ""
      StrCpy $1 "旧版安装不完整。请选择独立的空文件夹，旧文件和数据会保留。"
    ${EndIf}
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 22u "$1"
  Pop $0
  ${NSD_CreateDirRequest} 0 22u 76% 13u "$LeagueProgramPath"
  Pop $LeagueProgramEdit
  ${If} $installMode == "all"
    EnableWindow $LeagueProgramEdit 0
  ${Else}
    ${NSD_CreateBrowseButton} 79% 21u 21% 15u "浏览..."
    Pop $0
    ${NSD_OnClick} $0 LeagueProgramBrowse
  ${EndIf}
  ${If} $LeagueDeferUserData == "1"
    ${NSD_CreateLabel} 0 48u 100% 40u "当前管理员会话仅安装共用程序。请使用自己的 Windows 帐户正常启动，工具箱会继续使用该帐户的数据。"
    Pop $0
  ${Else}
    ${NSD_CreateLabel} 0 48u 100% 24u "工具箱数据目录。首次启动会迁移旧版设置和数据库，原数据仍保留。"
    Pop $0
    ${NSD_CreateDirRequest} 0 73u 76% 13u "$LeagueDataPath"
    Pop $LeagueDataEdit
    ${NSD_CreateBrowseButton} 79% 72u 21% 15u "浏览..."
    Pop $0
    ${NSD_OnClick} $0 LeagueDataBrowse
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function LeagueProgramBrowse
  Pop $0
  ${NSD_GetText} $LeagueProgramEdit $LeagueProgramPath
  nsDialogs::SelectFolderDialog "选择工具箱程序文件夹" "$LeagueProgramPath"
  Pop $0
  ${If} $0 != error
    ${NSD_SetText} $LeagueProgramEdit $0
  ${EndIf}
FunctionEnd

Function LeagueDataBrowse
  Pop $0
  ${NSD_GetText} $LeagueDataEdit $LeagueDataPath
  nsDialogs::SelectFolderDialog "选择工具箱数据文件夹" "$LeagueDataPath"
  Pop $0
  ${if} $0 != error
    ${NSD_SetText} $LeagueDataEdit $0
  ${endif}
FunctionEnd

Function LeagueSetProgramDirectory
  ; NSIS GetFullPathName clears its output if the selected directory does not exist yet.
  ; Keep the validated absolute path without creating it before the final check.
  System::Call 'kernel32::GetFullPathNameW(w "$LeagueProgramPath", i ${NSIS_MAX_STRLEN}, w .r0, p 0) i.r1'
  ${If} $1 == 0
  ${OrIf} $1 >= ${NSIS_MAX_STRLEN}
    StrCpy $R7 2
    Return
  ${EndIf}
  StrCpy $INSTDIR $0
  StrCpy $R7 0
FunctionEnd

Function LeagueDataLeave
  ${If} $installMode == "all"
    StrCpy $LeagueProgramPath "$PROGRAMFILES64\MaxGameStudioLeagueToolbox"
  ${Else}
    ${NSD_GetText} $LeagueProgramEdit $LeagueProgramPath
  ${EndIf}
  ${If} $LeagueDeferUserData == "0"
    ${NSD_GetText} $LeagueDataEdit $LeagueDataPath
    ${If} $LeagueDataPath == ""
      MessageBox MB_ICONEXCLAMATION "请选择工具箱的数据文件夹。"
      Abort
    ${EndIf}
  ${EndIf}
  Call LeagueValidateDestination
  ${If} $R7 != 0
    Call LeagueShowDestinationError
    Abort
  ${EndIf}
  Call LeagueSetProgramDirectory
  ${If} $R7 != 0
    MessageBox MB_ICONEXCLAMATION "无法确定程序安装目录。请检查路径，或选择一个较短的本机目录。"
    Abort
  ${EndIf}
FunctionEnd
!macroend

!macro leagueBeforeInstall
  ; Recheck at the point where the stock installer can run an old uninstaller.
  StrCpy $LeagueProgramPath $INSTDIR
  Call LeagueValidateDestination
  ${If} $R7 != 0
    Call LeagueShowDestinationError
    SetErrorLevel 2
    Quit
  ${EndIf}
  ${If} $LeagueRepair == "1"
    ${If} ${Silent}
      !insertmacro GetDParameter $0
    ${Else}
      StrCpy $0 "interactive"
    ${EndIf}
    ${If} ${isUpdated}
    ${OrIf} $0 == ""
      MessageBox MB_ICONEXCLAMATION "旧版安装不完整。请打开安装向导，选择独立的空文件夹继续。" /SD IDOK
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${EndIf}
!macroend

!ifdef MGS_LEAGUE_NATIVE_PACKAGE
  !define MGS_LEAGUE_WEBVIEW2_GUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
  !macro leagueReadWebView2
    ReadRegStr $4 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${MGS_LEAGUE_WEBVIEW2_GUID}" "pv"
    ${If} $installMode == "CurrentUser"
    ${AndIf} $4 == ""
      ReadRegStr $4 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\${MGS_LEAGUE_WEBVIEW2_GUID}" "pv"
    ${EndIf}
    ${If} $4 == "0.0.0.0"
      StrCpy $4 ""
    ${EndIf}
  !macroend

  !macro leagueInstallNativeFiles
    SetOutPath "$WINDIR"
    !insertmacro leagueReadWebView2
    ${If} $4 == ""
      InitPluginsDir
      File "/oname=$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" "${MGS_LEAGUE_WEBVIEW2_BOOTSTRAPPER}"
      File "/oname=$PLUGINSDIR\verify-webview2-bootstrapper.ps1" "${MGS_LEAGUE_WEBVIEW2_VERIFIER}"
      StrCpy $0 "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
      IfFileExists "$0" +2 0
      StrCpy $0 "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
      nsExec::ExecToStack /TIMEOUT=20000 '"$0" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\verify-webview2-bootstrapper.ps1" -Bootstrapper "$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe"'
      Pop $0
      Pop $1
      ${If} $0 != 0
        MessageBox MB_ICONEXCLAMATION "无法验证内置的 Microsoft WebView2 安装程序，已停止安装。" /SD IDOK
        SetErrorLevel 2
        Quit
      ${EndIf}
      DetailPrint "正在安装 Microsoft WebView2 运行时。"
      ClearErrors
      ExecWait '"$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" /silent /install' $1
      !insertmacro leagueReadWebView2
      ${If} ${Errors}
      ${OrIf} $1 != 0
      ${OrIf} $4 == ""
        MessageBox MB_ICONEXCLAMATION "未能安装 Microsoft WebView2 运行时。请检查网络或系统设置后重试。" /SD IDOK
        SetErrorLevel 2
        Quit
      ${EndIf}
    ${EndIf}
    SetOutPath "$PLUGINSDIR\native-files"
    !insertmacro installApplicationFiles
    SetOutPath "$WINDIR"
    StrCpy $R0 "native-install"
    StrCpy $R1 "$INSTDIR"
    StrCpy $R2 ""
    StrCpy $R3 $installMode
    Call LeagueUserAction
    ${If} $R7 != 0
      ${If} $R6 == "LG06"
      ${OrIf} $R6 == "LG08"
        MessageBox MB_ICONEXCLAMATION "无法验证旧版程序或安装目录包含同名文件（$R6）。原文件已保留，请选择独立的安装目录。" /SD IDOK
      ${ElseIf} $R7 == 3
        MessageBox MB_ICONEXCLAMATION "请先关闭英雄联盟工具箱，再继续安装。" /SD IDOK
      ${Else}
        MessageBox MB_ICONEXCLAMATION "无法验证或写入工具箱程序。请检查安装目录和磁盘空间后重试。" /SD IDOK
      ${EndIf}
      SetErrorLevel 2
      Quit
    ${EndIf}
    ${If} $R6 == "LG07"
      DetailPrint "部分旧版文件无法清理，已保留。"
    ${EndIf}
    SetOutPath "$INSTDIR"
  !macroend
!endif

!macro leagueBeforeRegistration
  ; Validate the files as the account that wrote the program, before exposing an entry point.
  StrCpy $R0 "payload"
  StrCpy $R1 $INSTDIR
  StrCpy $R2 ""
  StrCpy $R3 $installMode
  Push $OUTDIR
  SetOutPath $WINDIR
  Call LeagueUserAction
  Pop $0
  ${If} $R7 != 0
    MessageBox MB_ICONEXCLAMATION "工具箱程序文件不完整，安装已停止。请检查安装目录并重新运行安装包。" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  SetOutPath $0
!macroend

!macro customInstall
  StrCpy $LeagueProgramPath $INSTDIR
  StrCpy $R0 "complete"
  Call LeagueRunForUser
  ${If} $R7 == 4
    DetailPrint "所有用户版已安装。管理员会话未修改个人数据设置或移除旧个人版。"
  ${ElseIf} $R7 == 9
    DetailPrint "无法验证旧个人版的程序文件，已保留该安装。"
  ${ElseIf} $R7 != 0
    MessageBox MB_ICONEXCLAMATION "工具箱已写入，无法完成启动用户的数据设置或个人版清理。请检查该用户的数据目录权限后重试。" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  !ifdef MGS_LEAGUE_NATIVE_PACKAGE
    StrCpy $LeagueInstallComplete "1"
  !endif
!macroend
!endif
