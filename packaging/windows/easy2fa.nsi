; NSIS installer script for easy2fa on Windows.
; Build from the repository root with:
;   makensis /DVERSION=0.1.0 /DOUTDIR=dist packaging\windows\easy2fa.nsi
!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef OUTDIR
  !define OUTDIR "dist"
!endif
!ifndef TARGET
  !define TARGET "x86_64-pc-windows-msvc"
!endif
; NSIS resolves relative paths against the script directory (packaging/windows).
!ifndef ROOT
  !define ROOT "..\.."
!endif

!define APP_NAME "easy2fa"
!define APP_EXE "easy2fa-desktop.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\easy2fa"

Name "easy2fa ${VERSION}"
Caption "easy2fa ${VERSION} Setup"
OutFile "${OUTDIR}\easy2fa-${VERSION}-windows-x64-setup.exe"
InstallDir "$PROGRAMFILES64\easy2fa"
InstallDirRegKey HKLM "${UNINST_KEY}" "InstallLocation"
RequestExecutionLevel admin
Unicode true
SetCompressor /SOLID lzma

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section "easy2fa (CLI + GUI)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${ROOT}\target\${TARGET}\release\easy2fa.exe"
  File "${ROOT}\target\${TARGET}\release\easy2fa-desktop.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\easy2fa"
  CreateShortcut "$SMPROGRAMS\easy2fa\easy2fa.lnk" "$INSTDIR\${APP_EXE}"
  CreateShortcut "$SMPROGRAMS\easy2fa\Uninstall easy2fa.lnk" "$INSTDIR\uninstall.exe"
  CreateShortcut "$DESKTOP\easy2fa.lnk" "$INSTDIR\${APP_EXE}"

  WriteRegStr HKLM "${UNINST_KEY}" "DisplayName" "easy2fa"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINST_KEY}" "Publisher" "easy2fa contributors"
  WriteRegStr HKLM "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKLM "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\easy2fa.exe"
  Delete "$INSTDIR\easy2fa-desktop.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\easy2fa\easy2fa.lnk"
  Delete "$SMPROGRAMS\easy2fa\Uninstall easy2fa.lnk"
  RMDir "$SMPROGRAMS\easy2fa"
  Delete "$DESKTOP\easy2fa.lnk"

  DeleteRegKey HKLM "${UNINST_KEY}"
SectionEnd
