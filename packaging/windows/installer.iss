#ifndef AppVersion
  #define AppVersion "0.7.1"
#endif

[Setup]
AppId={{8E74A2B1-5F2B-4D43-A4B9-2F6C8A9E0D11}
AppName=Android Desk
AppVersion={#AppVersion}
AppPublisher=Hafij-DEU
AppPublisherURL=https://github.com/Hafij-DEU/android-desk
AppSupportURL=https://github.com/Hafij-DEU/android-desk/issues
DefaultDirName={autopf}\Android Desk
DefaultGroupName=Android Desk
DisableProgramGroupPage=yes
OutputDir=..\..\dist
OutputBaseFilename=AndroidDesk-v{#AppVersion}-win64-setup
SetupIconFile=..\..\assets\android-desk.ico
UninstallDisplayIcon={app}\android-desk.exe
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\dist\win64-bundle\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Android Desk"; Filename: "{app}\android-desk.exe"
Name: "{autodesktop}\Android Desk"; Filename: "{app}\android-desk.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\android-desk.exe"; Description: "{cm:LaunchProgram,Android Desk}"; Flags: nowait postinstall skipifsilent
