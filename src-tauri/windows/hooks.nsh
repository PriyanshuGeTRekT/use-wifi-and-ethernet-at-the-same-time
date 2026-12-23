; Updating and uninstalling end LaneFuse by force. Put the system proxy back first, or the computer would
; keep pointing at a LaneFuse that is gone.
!macro NSIS_HOOK_PREINSTALL
  IfFileExists "$INSTDIR\lanefuse.exe" 0 +2
    ExecWait '"$INSTDIR\lanefuse.exe" --restore-proxy-now'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\lanefuse.exe" --restore-proxy-now'
!macroend
