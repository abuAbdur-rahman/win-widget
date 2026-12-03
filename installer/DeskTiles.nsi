Unicode true
!include "WinMessages.nsh"
!ifndef DESKTILES_BINARY
  !define DESKTILES_BINARY "..\target\release\desktiles.exe"
!endif
!ifndef DESKTILES_OUTPUT
  !define DESKTILES_OUTPUT "DeskTiles-Windows-x64-Setup.exe"
!endif
Name "DeskTiles"
OutFile "${DESKTILES_OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\DeskTiles"
RequestExecutionLevel user
AutoCloseWindow true
SetCompressor /SOLID lzma
Icon "..\assets\desktiles.ico"
UninstallIcon "..\assets\desktiles.ico"
Page instfiles

Var Stage
Var PreviousExe
Var PreviousUninstaller
Var PreviousMcp
Var PreviousProcess
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeskTiles"

!macro LockSetup
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\DeskTiles.Setup") p.r0 ?e'
  Pop $1
  StrCmp $0 0 setup_locked
  StrCmp $1 183 setup_locked
  Return

  setup_locked:
  SetErrorLevel 1
  MessageBox MB_ICONSTOP "Another DeskTiles setup is running." /SD IDOK
  Abort
!macroend

Function .onInit
  !insertmacro LockSetup
FunctionEnd

Function un.onInit
  !insertmacro LockSetup
FunctionEnd

Section "Install"
  SetShellVarContext current
  ClearErrors
  CreateDirectory "$INSTDIR"
  IfErrors failed
  GetTempFileName $Stage "$INSTDIR"
  IfErrors failed
  Delete "$Stage"
  IfErrors failed
  SetOutPath "$Stage"
  IfErrors failed
  SetOverwrite try
  File /oname=desktiles.exe "${DESKTILES_BINARY}"
  IfErrors failed
  File "..\scripts\desktiles-mcp.py"
  IfErrors failed
  WriteUninstaller "$Stage\Uninstall.exe"
  IfErrors failed
  SetOutPath "$INSTDIR"
  IfErrors failed

  FindWindow $0 "DeskTilesClock"
  StrCmp $0 0 wait_for_exit
  System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r3)'
  System::Call 'kernel32::OpenProcess(i 0x101000, i 0, i r3) p .r4'
  StrCpy $PreviousProcess "$INSTDIR\desktiles.exe"
  StrCmp $4 0 close_widget
  System::Call 'kernel32::QueryFullProcessImageNameW(p r4, i 0, w .r5, *i ${NSIS_MAX_STRLEN}) i .r6'
  StrCmp $6 0 close_widget
  StrCpy $PreviousProcess $5

  close_widget:
  SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=2000
  StrCmp $4 0 wait_for_exit
  System::Call 'kernel32::WaitForSingleObject(p r4, i 10000) i .r3'
  System::Call 'kernel32::CloseHandle(p r4)'
  StrCmp $3 0 wait_for_exit busy

  wait_for_exit:
  StrCpy $2 0
  wait_loop:
  System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "Local\DeskTiles.Clock") p .r1'
  StrCmp $1 0 install_files
  System::Call 'kernel32::CloseHandle(p r1)'
  IntOp $2 $2 + 1
  StrCmp $2 40 busy
  Sleep 250
  Goto wait_loop

  busy:
  StrCpy $3 "DeskTiles is still running. Close it and try again."
  Goto finish_failure

  install_files:
  ClearErrors
  IfFileExists "$INSTDIR\desktiles.exe" 0 backup_uninstaller
  Rename "$INSTDIR\desktiles.exe" "$Stage\previous.exe"
  IfErrors failed
  StrCpy $PreviousExe 1

  backup_uninstaller:
  IfFileExists "$INSTDIR\Uninstall.exe" 0 backup_mcp
  Rename "$INSTDIR\Uninstall.exe" "$Stage\previous-uninstaller.exe"
  IfErrors restore_exe
  StrCpy $PreviousUninstaller 1

  backup_mcp:
  IfFileExists "$INSTDIR\desktiles-mcp.py" 0 register_install
  Rename "$INSTDIR\desktiles-mcp.py" "$Stage\previous-mcp.py"
  IfErrors restore_uninstaller
  StrCpy $PreviousMcp 1

  register_install:
  Rename "$Stage\Uninstall.exe" "$INSTDIR\Uninstall.exe"
  IfErrors restore_mcp
  Rename "$Stage\desktiles.exe" "$INSTDIR\desktiles.exe"
  IfErrors remove_uninstaller
  Rename "$Stage\desktiles-mcp.py" "$INSTDIR\desktiles-mcp.py"
  IfErrors remove_exe
  CreateShortcut "$SMPROGRAMS\DeskTiles.lnk" "$INSTDIR\desktiles.exe" "" "$INSTDIR\desktiles.exe" 0
  IfErrors rollback_install
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "DeskTiles"
  IfErrors rollback_install
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  IfErrors rollback_install
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  IfErrors rollback_install
  !ifdef DESKTILES_VERSION
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${DESKTILES_VERSION}"
    IfErrors rollback_install
  !endif
  Call RemoveStage
  Goto done

  rollback_install:
  ClearErrors
  Delete "$INSTDIR\desktiles-mcp.py"
  IfErrors restore_failed
  StrCmp $PreviousExe 1 remove_exe
  Delete "$SMPROGRAMS\DeskTiles.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  remove_exe:
  ClearErrors
  Delete "$INSTDIR\desktiles.exe"
  IfErrors restore_failed

  remove_uninstaller:
  ClearErrors
  Delete "$INSTDIR\Uninstall.exe"
  IfErrors restore_failed

  restore_mcp:
  ClearErrors
  StrCmp $PreviousMcp 1 0 restore_uninstaller
  Rename "$Stage\previous-mcp.py" "$INSTDIR\desktiles-mcp.py"
  IfErrors restore_failed

  restore_uninstaller:
  ClearErrors
  StrCmp $PreviousUninstaller 1 0 restore_exe
  Rename "$Stage\previous-uninstaller.exe" "$INSTDIR\Uninstall.exe"
  IfErrors restore_failed

  restore_exe:
  ClearErrors
  StrCmp $PreviousExe 1 0 failed
  Rename "$Stage\previous.exe" "$INSTDIR\desktiles.exe"
  IfErrors restore_failed

  failed:
  StrCpy $3 "Setup could not install DeskTiles. Check that you can write to the install folder and try again."

  finish_failure:
  Call RemoveStage
  StrCmp $PreviousProcess "" show_failure
  IfFileExists "$PreviousProcess" 0 show_failure
  Exec '"$PreviousProcess"'
  Goto show_failure

  restore_failed:
  StrCpy $3 "Setup failed and could not restore all files. Backup folder: $Stage"

  show_failure:
  SetErrorLevel 1
  System::Call 'user32::MessageBoxW(p 0, w r3, w "DeskTiles Setup", i 0x10)'
  Abort

  done:
SectionEnd

Function RemoveStage
  StrCmp $Stage "" done
  SetOutPath "$TEMP"
  Delete "$Stage\desktiles.exe"
  Delete "$Stage\Uninstall.exe"
  Delete "$Stage\desktiles-mcp.py"
  Delete "$Stage\previous-mcp.py"
  Delete "$Stage\previous.exe"
  Delete "$Stage\previous-uninstaller.exe"
  RMDir "$Stage"
  done:
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\desktiles.exe"
  IfErrors uninstall_busy
  IfFileExists "$INSTDIR\desktiles-mcp.py" 0 uninstall_shortcut
  Delete "$INSTDIR\desktiles-mcp.py"
  IfErrors uninstall_failed
  uninstall_shortcut:
  Delete "$SMPROGRAMS\DeskTiles.lnk"
  IfErrors uninstall_failed
  ; Remove the Installed Apps entry first. If that fails, keep the uninstaller
  ; so the user can retry instead of leaving a dead entry behind.
  ClearErrors
  EnumRegKey $0 HKCU "${UNINSTALL_KEY}" 0
  IfErrors no_registration
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  IfErrors uninstall_registration
  no_registration:
  ClearErrors
  Delete /REBOOTOK "$INSTDIR\Uninstall.exe"
  IfErrors uninstall_failed
  RMDir /REBOOTOK "$INSTDIR"
  Goto uninstall_done

  uninstall_busy:
  MessageBox MB_ICONSTOP "Close DeskTiles and run uninstall again." /SD IDOK
  SetErrorLevel 1
  Abort

  uninstall_failed:
  MessageBox MB_ICONSTOP "DeskTiles could not remove all installation entries. Run uninstall again." /SD IDOK
  SetErrorLevel 1
  Abort

  uninstall_registration:
  MessageBox MB_ICONSTOP "DeskTiles could not remove its Installed Apps entry. Run uninstall again." /SD IDOK
  SetErrorLevel 1
  Abort

  uninstall_done:
SectionEnd


Function .onInstSuccess
  ClearErrors
  Exec '"$INSTDIR\desktiles.exe"'
  IfErrors 0 done
  SetErrorLevel 1
  MessageBox MB_ICONSTOP "DeskTiles was installed, but Windows could not start it. Open DeskTiles from the Start menu to try again." /SD IDOK
  done:
FunctionEnd
