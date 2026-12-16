#define Package "..\RallyCut-windows-x64"
[Setup]
AppId=wahyubrr.RallyCut
AppName=RallyCut
AppPublisher=Wahyu Berlianto
AppPublisherURL=https://github.com/wahyubrr/rallycut
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\RallyCut
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
WizardStyle=modern
OutputDir=..
OutputBaseFilename=RallyCut-v{#Version}-windows-x64-setup
UninstallDisplayIcon={app}\RallyCut-Desktop.exe
Compression=lzma2
SolidCompression=yes

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#Package}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\RallyCut"; Filename: "{app}\RallyCut-Desktop.exe"
Name: "{userdesktop}\RallyCut"; Filename: "{app}\RallyCut-Desktop.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\RallyCut-Desktop.exe"; Description: "Launch RallyCut"; Flags: postinstall nowait skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\.rallycut-updater.exe"
