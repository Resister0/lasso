; Lasso installer hooks (Tauri's NSIS bundler, same method as Aimdot's). Lasso is ONE program: lasso.exe also runs
; the Settings / Library windows as extra processes. Ask the running copy to quit (it saves first), then stop whatever
; still runs from THIS install folder (other copies, e.g. a portable one, are left alone).
; The autostart ("Start with your PC") Run key is NOT written here - an installer writing a Run key looks like malware
; persistence to antivirus heuristics; Lasso rewrites it with its own path when it runs.
!macro LassoStop
  ${If} ${FileExists} "$INSTDIR\lasso.exe"
    nsExec::Exec '"$INSTDIR\lasso.exe" --quit'
    Pop $0
  ${EndIf}
  ; the folder reaches PowerShell through the environment, not inside its quotes: C:\Users\O'Brien broke the script and nothing was
  ; stopped, and -like read [ ] as wildcards (31 Dec 2026, Echo's fix)
  System::Call 'Kernel32::SetEnvironmentVariable(t "SONELA_DIR", t "$INSTDIR\")i'
  nsExec::Exec `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$d=$$env:SONELA_DIR; for($$i=0; $$i -lt 10; $$i++){ $$p = Get-Process lasso -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.StartsWith($$d, 'OrdinalIgnoreCase') }; if(-not $$p){ break }; Start-Sleep -Milliseconds 300; $$p | Stop-Process -Force -ErrorAction SilentlyContinue }"`
  Pop $0
!macroend

; An update that looks like a restart (31 Dec 2026, Echo's way). With "/S /UPDATE /SWAP=update-<number> /D=<Lasso's folder>" nothing of
; the installed Lasso is touched and nothing is closed: the new files go into that folder below it, and the Lasso that asked for it stays
; open and exchanges the files itself (updswap.rs). PREINSTALL turns $INSTDIR to the new folder, so the template's own steps mean that
; one, and POSTINSTALL turns it back and puts the registry right. Every other start of this setup goes the ordinary way.
; Raising the Tauri CLI: read that everything the template's "Section Install" writes still goes through $INSTDIR, and that each registry
; value with a path in it is put right in SonelaStageEnd.
; The mark in the version details says that this setup can do it (updswap.rs `knows`).
VIAddVersionKey "Comments" "SonelaSwap1"
!define SONELA_EXE "lasso.exe"
; the new files' folder ("" = an ordinary install), the app's own, and the version Windows' list of programs shows
Var SonelaStage
Var SonelaHome
Var SonelaWas

!macro SonelaStageBegin
  StrCpy $SonelaHome $INSTDIR
  ReadRegStr $SonelaWas SHCTX "${UNINSTKEY}" "DisplayVersion"
  StrCpy $INSTDIR "$SonelaHome\$SonelaStage"
  ; the app took an older one away: one that is still there is held by something, and could be a mix
  ${If} ${FileExists} "$INSTDIR\*.*"
    Abort
  ${EndIf}
  CreateDirectory "$INSTDIR"
  SetOutPath "$INSTDIR"
!macroend

; the last step: "ready.txt" with the number of files says that everything before it was written
!macro SonelaStageEnd
  StrCpy $0 $INSTDIR
  StrCpy $INSTDIR $SonelaHome
  SetOutPath "$INSTDIR"
  WriteRegStr SHCTX "${MANUPRODUCTKEY}" "" $INSTDIR
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayIcon" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "InstallLocation" "$\"$INSTDIR$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  ; the app writes the new version there once it is the one in place
  ${If} $SonelaWas != ""
    WriteRegStr SHCTX "${UNINSTKEY}" "DisplayVersion" $SonelaWas
  ${EndIf}
  ${GetSize} "$0" "/S=0B /G=1" $2 $3 $4
  ClearErrors
  FileOpen $1 "$0\ready.txt" w
  ${IfNot} ${Errors}
    FileWrite $1 "$3"
    FileClose $1
  ${EndIf}
!macroend

; A cut in the setup's last moment (between the template's registry values and SonelaStageEnd) left the new files' folder as the install
; folder: then it's the one above.
!macro SonelaHomeAgain
  ${GetFileName} "$INSTDIR" $0
  StrCpy $0 $0 7
  ${If} $0 == "update-"
    ${GetParent} "$INSTDIR" $0
    ${If} ${FileExists} "$0\uninstall.exe"
    ${OrIf} ${FileExists} "$0\update-swap.txt"
      StrCpy $INSTDIR $0
      SetOutPath "$INSTDIR"
    ${EndIf}
  ${EndIf}
!macroend

; $3 = 1: an update somebody clicked (/P, a small window)
Function SonelaClicked
  StrCpy $3 0
  IfSilent sonela_clicked_done
  Push $0
  Push $1
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/P" $1
  IfErrors +2
    StrCpy $3 1
  ClearErrors
  Pop $1
  Pop $0
  sonela_clicked_done:
FunctionEnd

; An update that stops after Lasso was closed starts the installed one again. Tauri does that only when it went well.
Function SonelaBack
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/R" $1
  IfErrors sonela_back_done
  IfFileExists "$INSTDIR\${SONELA_EXE}" 0 sonela_back_done
  Exec '"$INSTDIR\${SONELA_EXE}"'
  sonela_back_done:
FunctionEnd
Function .onInstFailed
  Call SonelaBack
FunctionEnd

; $0 = a program of Lasso's. A program's file can't be opened for writing while it runs: Lasso may still be closing, or a virus scanner looks
; at it. 20 s at most, then the setup stops before it wrote anything. In a clicked update the window would stay open after an Abort and
; Lasso be gone until somebody closes it: there it starts again and the window goes.
Function SonelaFree
  StrCpy $1 0
  sonela_free_again:
  IfFileExists $0 0 sonela_free_yes
  ClearErrors
  FileOpen $2 $0 a
  IfErrors 0 sonela_free_close
  IntOp $1 $1 + 1
  IntCmp $1 40 sonela_free_no 0 sonela_free_no
  Sleep 500
  Goto sonela_free_again
  sonela_free_no:
  Call SonelaClicked
  ${If} $3 = 1
    Call SonelaBack
    HideWindow
    Quit
  ${EndIf}
  Abort
  sonela_free_close:
  FileClose $2
  sonela_free_yes:
  ClearErrors
FunctionEnd

; a file that can't be written stops the setup instead of being left out: left out, the new version was in Windows' list with the old
; program in the folder, which offered the same update again
AllowSkipFiles off

; what updates left behind: the files of the version before ("lasso.exe.1234.old"), and a new version's folder nobody used. Only what an
; update made: such a folder has the program or ready.txt from its first moment on, or nothing
!macro SonelaLeftovers
  Delete "$INSTDIR\update-swap.txt"
  Delete "$INSTDIR\lasso.exe.*.old"
  Delete "$INSTDIR\uninstall.exe.*.old"
  Delete "$INSTDIR\LICENSE.txt.*.old"
  ClearErrors
  FindFirst $0 $1 "$INSTDIR\update-*"
  ${DoWhile} $1 != ""
    ${If} ${FileExists} "$INSTDIR\$1\lasso.exe"
    ${OrIf} ${FileExists} "$INSTDIR\$1\ready.txt"
      RMDir /r "$INSTDIR\$1"
    ${Else}
      RMDir "$INSTDIR\$1"
    ${EndIf}
    ClearErrors
    FindNext $0 $1
  ${Loop}
  FindClose $0
  ClearErrors
!macroend

; The publisher went from "Resister0" to "Sonela" (24 Nov 2026: only GitHub says Resister0). Tauri remembers the
; install folder in HKCU\Software\<publisher>\<app> and looks only there, so without this an update or a reinstall of
; a copy in a folder the user picked would go to the default folder (a 2nd copy), and the reinstall page would start
; the old uninstaller with an empty folder. So: no new entry yet + an old one whose folder still has the program =
; use that folder and copy it to the new entry. Runs before the first page (MUI's GUI-init) and again at the start of
; the install step (silent installs show no pages). Names written out: this file is read before Tauri's !defines.
!define SONELA_OLD_KEY "Software\Resister0\Lasso"
!define SONELA_NEW_KEY "Software\Sonela\Lasso"
; $R8 = the folder it was going to use (when switched; else ""): the install step has already made it - removed if empty
!macro SonelaOldFolder
  StrCpy $R8 ""
  ReadRegStr $R9 HKCU "${SONELA_NEW_KEY}" ""
  ${If} $R9 == ""
    ReadRegStr $R9 HKCU "${SONELA_OLD_KEY}" ""
    ${If} $R9 != ""
    ${AndIf} ${FileExists} "$R9\${SONELA_EXE}"
      WriteRegStr HKCU "${SONELA_NEW_KEY}" "" $R9
      ${If} $R9 != $INSTDIR
        StrCpy $R8 $INSTDIR
        StrCpy $INSTDIR $R9
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
Function SonelaGuiInit
  !insertmacro SonelaOldFolder
FunctionEnd
!define MUI_CUSTOMFUNCTION_GUIINIT SonelaGuiInit

!macro NSIS_HOOK_PREINSTALL
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/SWAP=" $SonelaStage
  ${If} $SonelaStage != ""
    !insertmacro SonelaStageBegin
  ${Else}
    !insertmacro SonelaHomeAgain
    !insertmacro SonelaOldFolder
    SetOutPath $INSTDIR
    ${If} $R8 != ""
      RMDir $R8
    ${EndIf}
    !insertmacro LassoStop
    StrCpy $0 "$INSTDIR\lasso.exe"
    Call SonelaFree
  ${EndIf}
  ClearErrors
!macroend

; the old entry isn't used any more (Software\Resister0 goes too once Aimdot's is gone)
!macro NSIS_HOOK_POSTINSTALL
  ${If} $SonelaStage != ""
    !insertmacro SonelaStageEnd
  ${Else}
    ; every file was written: an exchange that a power cut ended in the middle is over with it
    !insertmacro SonelaLeftovers
  ${EndIf}
  DeleteRegKey HKCU "${SONELA_OLD_KEY}"
  DeleteRegKey /ifempty HKCU "Software\Resister0"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro LassoStop
!macroend

; "Delete the application data" in the uninstaller: Tauri's script removes the folders named after the identifier
; (app.sonela.lasso), and Lasso keeps nothing there. Its settings and log are in %APPDATA%\Lasso, the pictures handed out by
; dragging and the rclone it downloads in %LOCALAPPDATA%\Lasso (src/paths.rs, src/clouds.rs). Neither folder goes as a whole:
; - "library" is the person's own captures, and the program is there too
; - share-device.json and share-links.json are the only way to stop links that were shared without an account
; - RMDir /r follows a folder link, and somebody can have pictures of their own in there: so by name, then the folder if empty
; Without the tick, and in an update, everything stays.
!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro SonelaLeftovers
  RMDir "$INSTDIR"
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    Delete "$APPDATA\Lasso\*.ini"
    Delete "$APPDATA\Lasso\*.ini.tmp*"
    Delete "$APPDATA\Lasso\lasso.*"
    Delete "$APPDATA\Lasso\kde_keys.txt"
    Delete "$APPDATA\Lasso\echo-copies.txt"
    Delete "$APPDATA\Lasso\echo-relinked"
    Delete "$APPDATA\Lasso\rclone.conf"
    Delete "$APPDATA\Lasso\places.json"
    Delete "$APPDATA\Lasso\backup.json"
    Delete "$APPDATA\Lasso\backup-*.json"
    Delete "$APPDATA\Lasso\backup-*.txt"
    Delete "$APPDATA\Lasso\backup-picture.png"
    Delete "$APPDATA\Lasso\share-account.json"
    RMDir "$APPDATA\Lasso"
    Delete "$LOCALAPPDATA\Lasso\drag\*.*"
    RMDir "$LOCALAPPDATA\Lasso\drag"
    RMDir /r "$LOCALAPPDATA\Lasso\rclone"
    RMDir "$LOCALAPPDATA\Lasso"
  ${EndIf}
!macroend
