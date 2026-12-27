; GitHub Store — Pure Rust Edition
; Windows NSIS Installer (per-user, no admin elevation required, silent /S supported)
; Switches working directory to repository root so all File/Icon paths are root-relative.

!include "MUI2.nsh"
!cd "${__FILEDIR__}\..\.."

Unicode true
!ifndef APPVER
  !define APPVER "1.1.0"
!endif
!ifndef APP_EXE
  !define APP_EXE "target\x86_64-pc-windows-msvc\release\github-store.exe"
!endif
!ifndef OUTFILE
  !define OUTFILE "dist-out\github-store-setup-windows-x86_64.exe"
!endif

Name "GitHub Store"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\GitHubStore"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 64
BrandingText "GitHub Store Rust Edition  |  Apache-2.0"

!define MUI_ICON "installer\windows\icon.ico"
!define MUI_UNICON "installer\windows\icon.ico"
!define MUI_ABORTWARNING

!define MUI_FINISHPAGE_RUN "$INSTDIR\github-store.exe"
!define MUI_FINISHPAGE_RUN_TEXT "立即启动 GitHub Store"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "Install" SEC01
  SetOutPath "$INSTDIR"
  SetOverwrite on

  File "${APP_EXE}"
  File /oname=README.md "README.md"
  File /oname=LICENSE "LICENSE"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Start Menu shortcuts
  CreateDirectory "$SMPROGRAMS\GitHub Store"
  CreateShortcut "$SMPROGRAMS\GitHub Store\GitHub Store.lnk" "$INSTDIR\github-store.exe" "" "$INSTDIR\github-store.exe" 0
  CreateShortcut "$SMPROGRAMS\GitHub Store\卸载 GitHub Store.lnk" "$INSTDIR\uninstall.exe" "" "$INSTDIR\uninstall.exe" 0

  ; Desktop shortcut
  CreateShortcut "$DESKTOP\GitHub Store.lnk" "$INSTDIR\github-store.exe" "" "$INSTDIR\github-store.exe" 0

  ; OAuth githubstore:// protocol handler (HKCU = per-user, no admin needed)
  WriteRegStr HKCU "Software\Classes\githubstore" "" "URL:GitHubStore Protocol"
  WriteRegStr HKCU "Software\Classes\githubstore" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\githubstore\DefaultIcon" "" '"$INSTDIR\github-store.exe",0'
  WriteRegStr HKCU "Software\Classes\githubstore\shell\open\command" "" '"$INSTDIR\github-store.exe" --auth-callback "%1"'

  ; Windows Settings / Control Panel "Installed apps" entry
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "DisplayName" "GitHub Store (Pure Rust)"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "DisplayVersion" "${APPVER}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "Publisher" "tanle-mtr"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "DisplayIcon" "$INSTDIR\github-store.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "InstallLocation" "$INSTDIR"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust" "NoRepair" 1
SectionEnd

Section "Uninstall"
  ; Clean shortcuts
  Delete "$DESKTOP\GitHub Store.lnk"
  Delete "$SMPROGRAMS\GitHub Store\GitHub Store.lnk"
  Delete "$SMPROGRAMS\GitHub Store\卸载 GitHub Store.lnk"
  RMDir "$SMPROGRAMS\GitHub Store"

  ; Clean registry entries (per-user only)
  DeleteRegKey HKCU "Software\Classes\githubstore"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitHubStoreRust"

  ; Remove only files installed by this installer (never touch user data or download directories)
  Delete "$INSTDIR\github-store.exe"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  RMDir "$INSTDIR"
SectionEnd
