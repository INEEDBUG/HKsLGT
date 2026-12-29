; Beta desktop only. Leave the installed product and Start menu identities alone.
Var /GLOBAL LeagueLinkMatches

; Read a local shell link without resolving the target or following a reparse point.
!macro LeagueCheckLink link expected
  StrCpy $LeagueLinkMatches "0"
  System::Store "S"
  System::Call 'kernel32::GetFileAttributesW(w "${link}")i.r3'
  IntOp $3 $3 & 0x410
  ${If} $3 == 0
    !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
    ${If} $0 P<> 0
      ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
      ${If} $1 P<> 0
        ${IPersistFile::Load} $1 '("${link}", ${STGM_READ})i.r3'
        ${If} $3 == 0
          ; SLGP_RAWPATH also works after the uninstaller has removed the executable.
          ${IShellLink::GetPath} $0 '(.r2,${NSIS_MAX_STRLEN},0,4)i.r3'
          ${If} $3 == 0
          ${AndIf} $2 == "${expected}"
            StrCpy $LeagueLinkMatches "1"
          ${EndIf}
        ${EndIf}
        ${IUnknown::Release} $1 ""
      ${EndIf}
      ${IUnknown::Release} $0 ""
    ${EndIf}
  ${EndIf}
  System::Store "L"
!macroend

!macro LeagueBetaDesktop folder exe keep
  StrCpy $oldDesktopLink "${folder}\${SHORTCUT_NAME}.lnk"
  StrCpy $newDesktopLink "${folder}\HKsLGT.lnk"
  ${IfNot} ${FileExists} "$newDesktopLink"
    !insertmacro LeagueCheckLink "$oldDesktopLink" "${exe}"
    ${If} $LeagueLinkMatches == "1"
      ; Rename in place without clobbering a collision or resetting custom arguments.
      ClearErrors
      Rename "$oldDesktopLink" "$newDesktopLink"
    ${ElseIf} "${keep}" == "false"
      ClearErrors
      CreateShortCut "$newDesktopLink" "${exe}" "" "${exe}" 0 "" "" "${APP_DESCRIPTION}"
      ${IfNot} ${Errors}
        !insertmacro MgsLeagueSetLnkAUMI "$newDesktopLink" "${APP_ID}"
      ${EndIf}
    ${EndIf}
    System::Call 'shell32::SHChangeNotify(i 0x08000000,i 0,p 0,p 0)'
  ${EndIf}
!macroend

!macro LeagueRemoveDesktop folder name exe
  StrCpy $oldDesktopLink "${folder}\${name}.lnk"
  !insertmacro LeagueCheckLink "$oldDesktopLink" "${exe}"
  ${If} $LeagueLinkMatches == "1"
    !insertmacro MgsLeagueUninstShortcut "$oldDesktopLink"
    Delete "$oldDesktopLink"
  ${EndIf}
!macroend
