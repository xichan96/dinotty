; Make the bundled `dinotty` command available in new terminals by adding the
; install directory to the current user's PATH. `WordFunc.nsh` is included by
; the installer template before this file.
!macro DinottyAddToUserPath
  ReadRegStr $0 HKCU "Environment" "Path"
  ${WordAdd} "$0" ";" "+$INSTDIR" $0
  WriteRegExpandStr HKCU "Environment" "Path" "$0"
!macroend

; Remove only this installation's entry. `WordAdd` with a `-` prefix deletes
; the matching word (case-insensitively) and leaves the rest of PATH intact.
!macro DinottyRemoveFromUserPath
  ReadRegStr $0 HKCU "Environment" "Path"
  ${un.WordAdd} "$0" ";" "-$INSTDIR" $0
  ${If} $0 == ""
    DeleteRegValue HKCU "Environment" "Path"
  ${Else}
    WriteRegExpandStr HKCU "Environment" "Path" "$0"
  ${EndIf}
!macroend

; Let already-running Explorer/shell processes pick up the new PATH without a
; sign-out. Best effort: a hung window must not stall the installer.
!macro DinottyBroadcastEnvironment
  System::Call 'user32::SendMessageTimeoutW(p 0xffff, i 0x001A, p 0, w "Environment", i 0x0002, i 5000, *p .r0)'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro DinottyAddToUserPath
  !insertmacro DinottyBroadcastEnvironment
!macroend

; Preserve autostart across updates. A normal uninstall removes only the exact
; REG_SZ command owned by the Dinotty executable in this installation.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    StrCpy $0 0
    StrCpy $1 0
    StrCpy $2 0
    StrCpy $3 0
    StrCpy $4 ""
    System::Call 'advapi32::RegOpenKeyExW(p 0x80000001, w "Software\Microsoft\Windows\CurrentVersion\Run", i 0, i 0x20019, *p .r0) i .r1'
    ${If} $1 = 0
      IntOp $2 ${NSIS_MAX_STRLEN} * 2
      System::Call 'advapi32::RegQueryValueExW(p r0, w "Dinotty", p 0, *i .r3, w .r4, *i r2) i .r1'
      System::Call 'advapi32::RegCloseKey(p r0)'
      ; REG_SZ is type 1. REG_EXPAND_SZ and every other type remain untouched.
      ${If} $1 = 0
      ${AndIf} $3 = 1 ; REG_SZ
      ${AndIf} $4 == "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" --background"
        DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Dinotty"
      ${EndIf}
    ${EndIf}

    !insertmacro DinottyRemoveFromUserPath
    !insertmacro DinottyBroadcastEnvironment
  ${EndIf}
!macroend
