; Inno Setup script: iscc /DVersion=3.0.0 packaging\windows\dropfold.iss
[Setup]
AppId={{5B0B6E4C-3C0E-4C0A-9C38-3C9E0E7D41F2}
AppName=Dropfold
AppVersion={#Version}
AppPublisher=Najathi
AppPublisherURL=https://github.com/najathi/airdrop-compress
DefaultDirName={autopf}\Dropfold
DisableProgramGroupPage=yes
; Installs for this user only, so no administrator is needed.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=..\..\dist
OutputBaseFilename=Dropfold-Windows-x64-Setup
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\dropfold.exe
LicenseFile=..\..\LICENSE
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=force

[Files]
Source: "..\..\target\release\dropfold.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Dropfold"; Filename: "{app}\dropfold.exe"

[Run]
Filename: "{app}\dropfold.exe"; Description: "Open Dropfold"; Flags: nowait postinstall skipifsilent

[Registry]
; The app adds this entry itself; it has to go when the app does.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Dropfold"; Flags: deletevalue uninsdeletevalue
