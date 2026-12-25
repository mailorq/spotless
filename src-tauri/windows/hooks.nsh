; SPDX-License-Identifier: GPL-3.0-or-later
; The uninstaller of Tauri deletes the whole data folder of the application when its box is
; checked, and the library with the music may lie in there. The hooks take that step over and
; delete only what the application itself writes (decision 0025).

Var DeleteAppFiles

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
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}\download"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}\logs"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}\tools"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}\tools.new"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}\tools.old"
    ; When the uninstaller closed the application, the processes of WebView2 end a little later.
    ${For} $R0 1 20
      RMDir /r "$LOCALAPPDATA\${BUNDLEID}\EBWebView"
      ${IfNot} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\EBWebView\*.*"
        ${ExitFor}
      ${EndIf}
      Sleep 250
    ${Next}
    ; Goes only when nothing else is left in it.
    RMDir "$LOCALAPPDATA\${BUNDLEID}"
  ${EndIf}
!macroend
