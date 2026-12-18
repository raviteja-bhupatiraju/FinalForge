; Made by Final Forge (Project > Deployment) from the project's installer settings.
; Changes here are overwritten by the next build: change the settings instead.

[Setup]
AppId={{4403F237-C27F-4A84-A6E2-30D729BB6359}
AppName=Todo App
AppVersion=1.2.0
AppVerName=Todo App 1.2.0
AppPublisher=Example Ltd
AppPublisherURL=https://example.com/todo
AppSupportURL=https://example.com/todo
VersionInfoVersion=1.2.0
VersionInfoDescription=Tasks, done
DefaultDirName={autopf}\Todo App
DefaultGroupName=Todo App
DisableProgramGroupPage=yes
OutputDir=C:\p\target\installer
OutputBaseFilename=todo-app-1.2.0-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\todo-app.exe
UninstallDisplayName=Todo App
SetupIconFile=C:\p\icon.ico
LicenseFile=C:\p\LICENSE
ChangesAssociations=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "C:\p\target\release\todo-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "C:\p\assets\img\logo.png"; DestDir: "{app}\assets\img"; Flags: ignoreversion
Source: "C:\p\assets\readme.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Todo App"; Filename: "{app}\todo-app.exe"
Name: "{autodesktop}\Todo App"; Filename: "{app}\todo-app.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\.todo"; Flags: uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\.todo\OpenWithProgids"; ValueType: string; ValueName: "TodoApp.todo"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\TodoApp.todo"; ValueType: string; ValueName: ""; ValueData: "Todo list"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\TodoApp.todo\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\todo-app.exe,0"
Root: HKA; Subkey: "Software\Classes\TodoApp.todo\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\todo-app.exe"" ""%1"""

[Run]
Filename: "{app}\todo-app.exe"; Description: "{cm:LaunchProgram,Todo App}"; Flags: nowait postinstall skipifsilent
