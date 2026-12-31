#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{7E8F4B12-9C4D-4F2A-B8E1-6D5A9F3C2B10}
AppName=Bindery
AppVersion={#AppVersion}
AppPublisher=Station88 - Andrew Thomas
AppPublisherURL=https://station88retro.com
AppSupportURL=https://github.com/asteng88/Bindery/issues
AppUpdatesURL=https://github.com/asteng88/Bindery/releases
DefaultDirName={localappdata}\Programs\Bindery
DefaultGroupName=Bindery
AllowNoIcons=yes
OutputDir=..\..\release-artifacts
OutputBaseFilename=Bindery-{#AppVersion}-windows-x86_64-setup
SetupIconFile=..\..\assets\bindery.ico
UninstallDisplayIcon={app}\bindery.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\target\release\bindery.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\bindery.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Bindery"; Filename: "{app}\bindery.exe"; IconFilename: "{app}\bindery.ico"
Name: "{group}\{cm:UninstallProgram,Bindery}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Bindery"; Filename: "{app}\bindery.exe"; IconFilename: "{app}\bindery.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\bindery.exe"; Description: "{cm:LaunchProgram,Bindery}"; Flags: nowait postinstall skipifsilent
