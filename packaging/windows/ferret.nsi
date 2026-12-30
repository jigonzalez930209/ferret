; NSIS installer for Ferret. Built as fallback or standalone:
;   makensis /DVERSION=<version> /DSTAGE=<dir with ferret-rs.exe, plugins, themes, licenses>
;            /DOUTFILE=<installer.exe> packaging\windows\ferret.nsi
Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

Name "Ferret ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Ferret"
InstallDirRegKey HKCU "Software\Ferret" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "ferret.ico"
!define MUI_UNICON "ferret.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\ferret-rs.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ferret"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"

Section "Ferret"
  SetOutPath "$INSTDIR"
  File /r "${STAGE}\*.*"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Ferret"
  CreateShortcut "$SMPROGRAMS\Ferret\Ferret.lnk" "$INSTDIR\ferret-rs.exe" "" "$INSTDIR\ferret-rs.exe" 0
  CreateShortcut "$DESKTOP\Ferret.lnk" "$INSTDIR\ferret-rs.exe" "" "$INSTDIR\ferret-rs.exe" 0
  WriteRegStr HKCU "Software\Ferret" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Ferret"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Ferret contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\ferret-rs.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, i 0, i 0)'
SectionEnd

Section "Uninstall"
  ; Folders open again as before, if they opened with this copy.
  ExecWait '"$INSTDIR\ferret-rs.exe" --uninstalling'
  ; Windows may hold a program for a moment after it ends.
  ${For} $R1 1 40
    ClearErrors
    Delete "$INSTDIR\ferret-rs.exe"
    ${IfNot} ${Errors}
      ${ExitFor}
    ${EndIf}
    Sleep 250
  ${Next}
  Delete "$SMPROGRAMS\Ferret\Ferret.lnk"
  RMDir "$SMPROGRAMS\Ferret"
  Delete "$DESKTOP\Ferret.lnk"
  RMDir /r "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\Ferret"
  System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, i 0, i 0)'
SectionEnd
