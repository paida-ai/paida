Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma
Name "拍嗒 Paida"
OutFile "Paida-Setup-@VERSION@-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\Paida"
ShowInstDetails show
!include "MUI2.nsh"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"
Section "Paida"
    SetShellVarContext current
    SetOutPath "$INSTDIR"
    SetOverwrite on
    File /r "files\*"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortCut "$SMPROGRAMS\Paida.lnk" "$INSTDIR\Paida.exe"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Paida" "DisplayName" "拍嗒 Paida"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Paida" "DisplayVersion" "@VERSION@"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Paida" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Paida" "DisplayIcon" "$INSTDIR\Paida.exe"
SectionEnd
Section "Uninstall"
    SetShellVarContext current
    Delete "$SMPROGRAMS\Paida.lnk"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Paida"
    ; Delete only files from this package. Never recurse into a user's project.
@REMOVE@
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd
