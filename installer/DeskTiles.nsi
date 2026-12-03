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

Section "Install"
  SetShellVarContext current
  FindWindow $0 "DeskTilesClock"
  StrCmp $0 0 wait_for_exit
  System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r3)'
  System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i r3) p .r4'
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
  MessageBox MB_ICONSTOP "DeskTiles is still running. Close it and try again." /SD IDOK
  SetErrorLevel 1
  Abort

  install_files:
  SetOutPath "$INSTDIR"
  ClearErrors
  File "${DESKTILES_BINARY}"
  IfErrors busy
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\DeskTiles.lnk" "$INSTDIR\desktiles.exe" "" "$INSTDIR\desktiles.exe" 0
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeskTiles" "DisplayName" "DeskTiles"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeskTiles" "DisplayIcon" '"$INSTDIR\desktiles.exe",0'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeskTiles" "InstallLocation" "$INSTDIR"
  !ifdef DESKTILES_VERSION
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeskTiles" "DisplayVersion" "${DESKTILES_VERSION}"
  !endif
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeskTiles" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\desktiles.exe"
  IfErrors uninstall_busy
  Delete "$SMPROGRAMS\DeskTiles.lnk"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeskTiles"
  Goto uninstall_done

  uninstall_busy:
  MessageBox MB_ICONSTOP "Close DeskTiles and run uninstall again." /SD IDOK
  SetErrorLevel 1
  Abort

  uninstall_done:
SectionEnd


Function .onInstSuccess
  Exec '"$INSTDIR\desktiles.exe"'
FunctionEnd
