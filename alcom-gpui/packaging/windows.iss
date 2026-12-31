; SPDX-License-Identifier: MPL-2.0
[Setup]
AppId={#Identifier}
AppName={#Name}
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\ALCOM GPUI dev
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed={#Arch}
ArchitecturesInstallIn64BitMode={#Arch}
SetupIconFile=..\..\vrc-get-gui\icons\icon.ico
UninstallDisplayIcon={app}\alcom-gpui.exe
Compression=lzma2
SolidCompression=yes

[Files]
Source: "{#Source}\alcom-gpui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\*.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#Name}"; Filename: "{app}\alcom-gpui.exe"
