; Optional packaging for a cross-compiled preview. The Windows release uses Inno Setup.
Unicode true
RequestExecutionLevel user
Name "RunPod Tunnel Manager (Remote Preview)"
InstallDir "$LOCALAPPDATA\Programs\RunPod Tunnel Manager Remote Preview"
OutFile "RunPodTunnelManager-Setup.exe"
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!define MUI_ICON "assets\cube.ico"
!define MUI_UNICON "assets\cube.ico"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_LICENSE "LICENSE"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\RunPodTunnelManagerRemotePreview"

Section
    SetOutPath "$INSTDIR"
    File "LICENSE"
    File "THIRD_PARTY_LICENSES.html"
    File "SBOM.cdx.json"
    File "RunPodTunnelManager.exe"
    WriteUninstaller "$INSTDIR\UninstallRemotePreview.exe"
    CreateShortcut "$SMPROGRAMS\RunPod Tunnel Manager Remote Preview.lnk" "$INSTDIR\RunPodTunnelManager.exe"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "RunPod Tunnel Manager (Remote Preview)"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\RunPodTunnelManager.exe"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\UninstallRemotePreview.exe"'
SectionEnd

Section "Uninstall"
    Delete "$SMPROGRAMS\RunPod Tunnel Manager Remote Preview.lnk"
    Delete "$INSTDIR\RunPodTunnelManager.exe"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\SBOM.cdx.json"
    Delete "$INSTDIR\THIRD_PARTY_LICENSES.html"
    Delete "$INSTDIR\UninstallRemotePreview.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
