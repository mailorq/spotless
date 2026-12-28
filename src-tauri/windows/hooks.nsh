; SPDX-License-Identifier: GPL-3.0-or-later
; The uninstaller of Tauri deletes the whole data folder of the application when its box is
; checked, and the library with the music may lie in there. The hooks take that step over and
; delete only what the application itself writes (docs/decisions/windows-installer.md).

Var DeleteAppFiles

; RMDir /r of NSIS follows a junction and empties the folder behind it; rmdir of Windows removes
; the junction alone. A person may have moved any of these folders to another drive that way.
!macro DeleteOwnFolder NAME
  nsExec::Exec '"$SYSDIR\cmd.exe" /d /c rmdir /s /q "$LOCALAPPDATA\${BUNDLEID}\${NAME}"'
  Pop $R0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $DeleteAppFiles 0
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    StrCpy $DeleteAppFiles 1
  ${EndIf}
  StrCpy $DeleteAppDataCheckboxState 0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppFiles = 1
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"

    SetShellVarContext current
    Delete "$LOCALAPPDATA\${BUNDLEID}\settings.json"
    Delete "$LOCALAPPDATA\${BUNDLEID}\settings.json.*.new"
    Delete "$LOCALAPPDATA\${BUNDLEID}\listening-queue.json"
    Delete "$LOCALAPPDATA\${BUNDLEID}\listening-queue.json.new"
    Delete "$LOCALAPPDATA\${BUNDLEID}\listening-place.json"
    Delete "$LOCALAPPDATA\${BUNDLEID}\listening-place.json.new"
    Delete "$LOCALAPPDATA\${BUNDLEID}\listening.lock"
    Delete "$LOCALAPPDATA\${BUNDLEID}\running.lock"
    !insertmacro DeleteOwnFolder "download"
    !insertmacro DeleteOwnFolder "logs"
    !insertmacro DeleteOwnFolder "tools"
    !insertmacro DeleteOwnFolder "tools.new"
    !insertmacro DeleteOwnFolder "tools.old"
    !insertmacro DeleteOwnFolder "update"
    ; When the uninstaller closed the application, the processes of WebView2 end a little later.
    ${For} $R1 1 20
      !insertmacro DeleteOwnFolder "EBWebView"
      ${IfNot} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\EBWebView\*.*"
        ${ExitFor}
      ${EndIf}
      Sleep 250
    ${Next}
    ; Goes only when nothing else is left in it. A junction would go with a library behind it.
    ${GetFileAttributes} "$LOCALAPPDATA\${BUNDLEID}" "REPARSE_POINT" $R0
    ${If} $R0 <> 1
      RMDir "$LOCALAPPDATA\${BUNDLEID}"
    ${EndIf}
  ${EndIf}
!macroend
