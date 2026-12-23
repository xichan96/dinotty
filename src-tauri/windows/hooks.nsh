; Make the bundled `dinotty` command available in new terminals by adding the
; install directory to the current user's PATH. A user PATH can be far longer
; than NSIS_MAX_STRLEN, so it is read and written with Win32 registry APIs and
; large buffers instead of ReadRegStr/WriteRegExpandStr or WordFunc's WordAdd
; (both truncate or fail above NSIS_MAX_STRLEN).

; Open HKCU\Environment and read "Path" into a buffer holding the maximum
; environment value (32767 WCHARs plus terminator, with one spare WCHAR so an
; unterminated malformed value is still bounded).
; Leaves:
;   $0 = open key handle (0 when unavailable)
;   $1 = 0 when present, 2 (ERROR_FILE_NOT_FOUND) when missing, other = failure
;   $2 = registry type (REG_SZ = 1, REG_EXPAND_SZ = 2)
;   $3 = allocated buffer pointer (0 when not allocated; free with System::Free)
;   $4 = value length in WCHARs
; Any non-zero status other than ERROR_FILE_NOT_FOUND (2), including
; ERROR_MORE_DATA (234), makes callers leave PATH untouched.
!macro DinottyReadUserPath
  StrCpy $0 0
  StrCpy $1 0
  StrCpy $2 0
  StrCpy $3 0
  StrCpy $4 0
  System::Call 'advapi32::RegOpenKeyExW(p 0x80000001, w "Environment", i 0, i 0x2001B, *p .r0) i .r1'
  ${If} $1 = 0
    System::Alloc 65538
    Pop $3
    ${If} $3 = 0
      StrCpy $1 1
    ${Else}
      StrCpy $4 65538
      System::Call 'advapi32::RegQueryValueExW(p r0, w "Path", p 0, *i .r2, p r3, *i r4 r4) i .r1'
      ${If} $1 = 0
        ${If} $2 <> 1
        ${AndIf} $2 <> 2
          StrCpy $1 1
        ${ElseIf} $4 > 65536
          StrCpy $1 1
        ${Else}
          System::Call 'kernel32::lstrlenW(p r3) i .r4'
          ${If} $4 > 32767
            StrCpy $1 1
          ${EndIf}
        ${EndIf}
      ${ElseIf} $1 = 2
        ; Missing value: harmless; install may create it, uninstall must not.
        StrCpy $4 0
      ${EndIf}
    ${EndIf}
    ${If} $1 <> 0
    ${AndIf} $1 <> 2
      System::Call 'advapi32::RegCloseKey(p r0)'
      StrCpy $0 0
      ${If} $3 <> 0
        System::Free $3
        StrCpy $3 0
      ${EndIf}
      StrCpy $4 0
    ${EndIf}
  ${EndIf}
!macroend

; Compare the WCHAR slice [$R0, $R0 + $R2) with $INSTDIR, case-insensitively.
; Sets $R8 to 1 on an exact entry match, otherwise 0. Clobbers $6, $8, $9, $R7.
!macro DinottyTokenIsInstDir
  StrCpy $R8 0
  StrLen $R7 "$INSTDIR"
  ${If} $R2 = $R7
  ${AndIf} $R2 > 0
    IntOp $8 $R2 + 1
    System::Call 'kernel32::lstrcpynW(w .r9, p R0, i r8) p .r6'
    ${If} $9 == $INSTDIR
      StrCpy $R8 1
    ${EndIf}
  ${EndIf}
!macroend

; Scan the current user PATH ($3 = buffer, $4 = length) for an exact entry.
; Sets $R8 to 1 if found, otherwise 0. Clobbers $R0-$R2, $6, $8, $9, $R7.
!macro DinottyPathHasInstDir
  StrCpy $R8 0
  ${If} $4 > 0
    StrCpy $R0 $3
    ${Do}
      System::Call 'shlwapi::StrChrIW(p R0, i 59) p .R1'
      ${If} $R1 = 0
        System::Call 'kernel32::lstrlenW(p R0) i .R2'
      ${Else}
        IntOp $R2 $R1 - $R0
        IntOp $R2 $R2 / 2
      ${EndIf}
      !insertmacro DinottyTokenIsInstDir
      ${If} $R8 = 1
        ${Break}
      ${EndIf}
      ${If} $R1 = 0
        ${Break}
      ${EndIf}
      IntOp $R0 $R1 + 2
    ${Loop}
  ${EndIf}
!macroend

!macro DinottyAddToUserPath
  !insertmacro DinottyReadUserPath
  ${If} $1 = 0
  ${OrIf} $1 = 2
    StrCpy $R8 0
    ${If} $1 = 0
      !insertmacro DinottyPathHasInstDir
    ${EndIf}
    ${If} $R8 = 0
      StrLen $R6 "$INSTDIR"
      StrCpy $R5 1
      ${If} $4 = 0
        StrCpy $R5 0
      ${Else}
        IntOp $7 $4 - 1
        IntOp $7 $7 * 2
        IntOp $7 $3 + $7
        System::Call 'kernel32::lstrcpynW(w .r9, p r7, i 2) p .r8'
        ${If} $9 == ";"
          StrCpy $R5 0
        ${EndIf}
      ${EndIf}
      IntOp $R4 $4 + $R6
      IntOp $R4 $R4 + $R5
      ; Leave PATH untouched if appending would exceed the environment limit.
      ${If} $R4 < 32768
        System::Alloc 65536
        Pop $5
        ${If} $5 <> 0
          ${If} $4 > 0
            IntOp $8 $4 + 1
            System::Call 'kernel32::lstrcpynW(p r5, p r3, i r8) p .r7'
          ${EndIf}
          IntOp $7 $4 * 2
          IntOp $R3 $5 + $7
          ${If} $R5 = 1
            System::Call 'kernel32::lstrcpynW(p R3, w ";", i 2) p .r7'
            IntOp $R3 $R3 + 2
          ${EndIf}
          IntOp $8 $R6 + 1
          System::Call 'kernel32::lstrcpynW(p R3, w "$INSTDIR", i r8) p .r7'
          ${If} $1 = 2
            StrCpy $2 2 ; REG_EXPAND_SZ for a newly created PATH
          ${EndIf}
          IntOp $8 $R4 + 1
          IntOp $8 $8 * 2
          System::Call 'advapi32::RegSetValueExW(p r0, w "Path", i 0, i r2, p r5, i r8) i .r9'
          System::Free $5
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $0 <> 0
    System::Call 'advapi32::RegCloseKey(p r0)'
  ${EndIf}
  ${If} $3 <> 0
    System::Free $3
  ${EndIf}
!macroend

!macro DinottyRemoveFromUserPath
  !insertmacro DinottyReadUserPath
  ${If} $1 = 0
  ${AndIf} $4 > 0
    System::Alloc 65536
    Pop $5
    ${If} $5 <> 0
      StrCpy $R0 $3
      StrCpy $R3 0 ; output length in WCHARs
      StrCpy $R4 $5 ; output write pointer
      StrCpy $R5 0 ; whether a prior token was kept
      StrCpy $R6 0 ; whether any token was removed
      ${Do}
        System::Call 'shlwapi::StrChrIW(p R0, i 59) p .R1'
        ${If} $R1 = 0
          System::Call 'kernel32::lstrlenW(p R0) i .R2'
        ${Else}
          IntOp $R2 $R1 - $R0
          IntOp $R2 $R2 / 2
        ${EndIf}
        !insertmacro DinottyTokenIsInstDir
        ${If} $R8 = 1
          StrCpy $R6 1
        ${Else}
          ${If} $R5 <> 0
            System::Call 'kernel32::lstrcpynW(p R4, w ";", i 2) p .r9'
            IntOp $R4 $R4 + 2
            IntOp $R3 $R3 + 1
          ${EndIf}
          ${If} $R2 > 0
            IntOp $8 $R2 + 1
            System::Call 'kernel32::lstrcpynW(p R4, p R0, i r8) p .r9'
            IntOp $8 $R2 * 2
            IntOp $R4 $R4 + $8
            IntOp $R3 $R3 + $R2
          ${EndIf}
          StrCpy $R5 1
        ${EndIf}
        ${If} $R1 = 0
          ${Break}
        ${EndIf}
        IntOp $R0 $R1 + 2
      ${Loop}
      ${If} $R6 = 1
        ${If} $R3 = 0
          System::Call 'advapi32::RegDeleteValueW(p r0, w "Path") i .r9'
        ${Else}
          IntOp $8 $R3 + 1
          IntOp $8 $8 * 2
          System::Call 'advapi32::RegSetValueExW(p r0, w "Path", i 0, i r2, p r5, i r8) i .r9'
        ${EndIf}
      ${EndIf}
      System::Free $5
    ${EndIf}
  ${EndIf}
  ${If} $0 <> 0
    System::Call 'advapi32::RegCloseKey(p r0)'
  ${EndIf}
  ${If} $3 <> 0
    System::Free $3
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
