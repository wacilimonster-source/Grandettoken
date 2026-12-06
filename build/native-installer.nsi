; Grandettoken pure-Rust native desktop NSIS installer (Iced + wgpu/tiny-skia).
; Supports interactive wizard, v0.3.89 Tauri passive upgrade (/P /R), and v0.4.0 silent upgrade (/S).
Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !error "VERSION must be defined via /DVERSION=X.Y.Z"
!endif
!ifndef EXE_SRC
  !error "EXE_SRC must be defined via /DEXE_SRC=..."
!endif
!ifndef DLL_SRC
  !error "DLL_SRC must be defined via /DDLL_SRC=..."
!endif
!ifndef ICON_SRC
  !error "ICON_SRC must be defined via /DICON_SRC=..."
!endif
!ifndef OUTFILE
  !error "OUTFILE must be defined via /DOUTFILE=..."
!endif

!define PRODUCTNAME "Grandettoken"
!define MANUFACTURER "wacil"
!define MAINEXE "Grandettoken.exe"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
!define MANUPRODUCTKEY "Software\${MANUFACTURER}\${PRODUCTNAME}"

Name "${PRODUCTNAME} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\${PRODUCTNAME}"
InstallDirRegKey HKCU "${MANUPRODUCTKEY}" ""
RequestExecutionLevel user

!define MUI_ICON "${ICON_SRC}"
!define MUI_UNICON "${ICON_SRC}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${MAINEXE}"
!define MUI_FINISHPAGE_RUN_TEXT "运行 ${PRODUCTNAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ; Compatible with v0.3.89 Tauri updater passive flag (/P) as well as /S.
  ${GetParameters} $R0
  ${GetOptions} $R0 "/P" $R1
  IfErrors +2 0
    SetSilent silent
FunctionEnd

Function .onInstSuccess
  ; Auto-relaunch on silent/passive in-app upgrade.
  IfSilent 0 +2
    Exec '"$INSTDIR\${MAINEXE}"'
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"

  ; Stop running main executable without /T so the installer is never killed when
  ; launched as a child of the running app during in-app self-update.
  nsExec::ExecToLog 'taskkill /IM "${MAINEXE}" /F'
  nsExec::ExecToLog 'taskkill /IM "tokenscope-desktop.exe" /F'
  Sleep 800

  File "/oname=${MAINEXE}" "${EXE_SRC}"
  File "/oname=WebView2Loader.dll" "${DLL_SRC}"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Start Menu shortcuts
  CreateDirectory "$SMPROGRAMS\${PRODUCTNAME}"
  CreateShortCut "$SMPROGRAMS\${PRODUCTNAME}\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINEXE}" "" "$INSTDIR\${MAINEXE}" 0
  CreateShortCut "$SMPROGRAMS\${PRODUCTNAME}\Uninstall.lnk" "$INSTDIR\uninstall.exe"

  ; Registry entries (same keys as Tauri bundle for seamless upgrade)
  WriteRegStr HKCU "${MANUPRODUCTKEY}" "" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\${MAINEXE}"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  ; Stop running instance first so it cannot re-write managed blocks after cleanup.
  nsExec::ExecToLog 'taskkill /IM "${MAINEXE}" /F'
  nsExec::ExecToLog 'taskkill /IM "tokenscope-desktop.exe" /F'
  Sleep 500

  ; Clean managed CLI gateway injections before removing files (AGENTS.md 8.6).
  IfFileExists "$INSTDIR\${MAINEXE}" 0 +2
    nsExec::ExecToLog '"$INSTDIR\${MAINEXE}" --cleanup-inject'

  Delete "$INSTDIR\${MAINEXE}"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${PRODUCTNAME}\${PRODUCTNAME}.lnk"
  Delete "$SMPROGRAMS\${PRODUCTNAME}\Uninstall.lnk"
  RMDir "$SMPROGRAMS\${PRODUCTNAME}"

  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "TokenScope"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKCU "${MANUPRODUCTKEY}"
SectionEnd
