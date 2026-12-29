; Compile with makensis /DOUTPUT=<scratch exe> test-beta-desktop.nsi.
; No registry or real desktop. The temporary directory and all links belong to this fixture.
Unicode true
RequestExecutionLevel user
SilentInstall silent
Name "HKsLGT desktop link test"
OutFile "${OUTPUT}"
!include "native-shell-links.nsh"
!include "beta-desktop.nsh"
!define SHORTCUT_NAME "Toolbox"
!define APP_DESCRIPTION "Fixture"
!define APP_ID "org.example.HKsLGT.LinkFixture"
Var oldDesktopLink
Var newDesktopLink
Section
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"

  ; Fresh install and repeat upgrade.
  !insertmacro LeagueBetaDesktop "$PLUGINSDIR" "$EXEPATH" "false"
  !insertmacro LeagueCheckLink "$PLUGINSDIR\HKsLGT.lnk" "$EXEPATH"
  ${If} $LeagueLinkMatches != "1"
    SetErrorLevel 11
    Quit
  ${EndIf}
  !insertmacro LeagueBetaDesktop "$PLUGINSDIR" "$EXEPATH" "true"
  !insertmacro LeagueRemoveDesktop "$PLUGINSDIR" "HKsLGT" "$EXEPATH"
  ; User-deleted shortcuts stay absent when keepShortcuts is set.
  !insertmacro LeagueBetaDesktop "$PLUGINSDIR" "$EXEPATH" "true"
  ${If} ${FileExists} "$PLUGINSDIR\HKsLGT.lnk"
    SetErrorLevel 12
    Quit
  ${EndIf}

  ; Upgrade an old name, preserving the exact shell link.
  CreateShortCut "$PLUGINSDIR\Toolbox.lnk" "$EXEPATH" "--sample"
  !insertmacro LeagueBetaDesktop "$PLUGINSDIR" "$EXEPATH" "true"
  !insertmacro LeagueCheckLink "$PLUGINSDIR\HKsLGT.lnk" "$EXEPATH"
  ${If} $LeagueLinkMatches != "1"
  ${OrIf} ${FileExists} "$PLUGINSDIR\Toolbox.lnk"
    SetErrorLevel 13
    Quit
  ${EndIf}

  ; A collision must survive creation, upgrade and uninstall.
  Rename "$PLUGINSDIR\HKsLGT.lnk" "$PLUGINSDIR\Toolbox.lnk"
  CreateShortCut "$PLUGINSDIR\HKsLGT.lnk" "$SYSDIR\notepad.exe"
  !insertmacro LeagueBetaDesktop "$PLUGINSDIR" "$EXEPATH" "true"
  !insertmacro LeagueBetaDesktop "$PLUGINSDIR" "$EXEPATH" "false"
  !insertmacro LeagueRemoveDesktop "$PLUGINSDIR" "HKsLGT" "$EXEPATH"
  !insertmacro LeagueCheckLink "$PLUGINSDIR\HKsLGT.lnk" "$SYSDIR\notepad.exe"
  ${If} $LeagueLinkMatches != "1"
  ${OrIfNot} ${FileExists} "$PLUGINSDIR\Toolbox.lnk"
    SetErrorLevel 14
    Quit
  ${EndIf}
  !insertmacro LeagueRemoveDesktop "$PLUGINSDIR" "Toolbox" "$EXEPATH"
  ${If} ${FileExists} "$PLUGINSDIR\Toolbox.lnk"
    SetErrorLevel 15
    Quit
  ${EndIf}
  ; A different application with the legacy name must never be renamed.
  Delete "$PLUGINSDIR\HKsLGT.lnk"
  CreateShortCut "$PLUGINSDIR\Toolbox.lnk" "$SYSDIR\notepad.exe"
  !insertmacro LeagueBetaDesktop "$PLUGINSDIR" "$EXEPATH" "true"
  ${If} ${FileExists} "$PLUGINSDIR\HKsLGT.lnk"
  ${OrIfNot} ${FileExists} "$PLUGINSDIR\Toolbox.lnk"
    SetErrorLevel 16
    Quit
  ${EndIf}
  ; Uninstall may already have removed the target before removing its link.
  FileOpen $0 "$PLUGINSDIR\removed.exe" w
  FileClose $0
  ${IfNot} ${FileExists} "$PLUGINSDIR\removed.exe"
    SetErrorLevel 17
    Quit
  ${EndIf}
  CreateShortCut "$PLUGINSDIR\HKsLGT.lnk" "$PLUGINSDIR\removed.exe"
  Delete "$PLUGINSDIR\removed.exe"
  ${IfNot} ${FileExists} "$PLUGINSDIR\HKsLGT.lnk"
  ${OrIf} ${FileExists} "$PLUGINSDIR\removed.exe"
    SetErrorLevel 17
    Quit
  ${EndIf}
  !insertmacro LeagueRemoveDesktop "$PLUGINSDIR" "HKsLGT" "$PLUGINSDIR\removed.exe"
  ${If} ${FileExists} "$PLUGINSDIR\HKsLGT.lnk"
    SetErrorLevel 18
    Quit
  ${EndIf}
  SetErrorLevel 0
SectionEnd
