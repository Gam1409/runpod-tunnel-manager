[Setup]
AppId=RunPodTunnelManager
AppName=RunPod Tunnel Manager
AppVersion=0.5.11
LicenseFile=..\LICENSE
SetupIconFile=..\assets\cube.ico
DefaultDirName={localappdata}\Programs\RunPod Tunnel Manager
DefaultGroupName=RunPod Tunnel Manager
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=RunPodTunnelManager-Setup
Compression=lzma2
SolidCompression=yes
UninstallDisplayIcon={app}\runpod-tunnel-manager.exe
[Files]
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\runpod-tunnel-manager.exe"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{group}\RunPod Tunnel Manager"; Filename: "{app}\runpod-tunnel-manager.exe"
