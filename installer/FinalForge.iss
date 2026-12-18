; Final Forge's installer (Inno Setup 6).
;
; Built by scripts\build-installer.ps1, which builds the release, stages
; everything under installer\stage and then runs ISCC on this file:
;
;   powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1
;
; What it installs (all of it under {app}):
;   final-forge.exe   the IDE (the window front ends and the terminal one, --widgetset=tui)
;   final-forge-tui.exe  a tiny launcher for the terminal IDE: starts final-forge.exe with --widgetset=tui
;   ccl_data.dll      the storage engines of the data components (SQLite,
;                     PostgreSQL, MySQL, ODBC, ...); the IDE loads it from here
;   help            the documentation (HTML; Help > Build PDF Manual or Build EPUB Manual makes a book from it)
;   craw\             the Craw tools: craw.exe (the compiler; craw repl, craw lsp and craw dap are its
;                     interpreter, language server and debug adapter), ui.craw and ccl.dll
;   ccl-runtime\      the prebuilt CCL runtime (the C library, its import library and ccl-bindgen)
;   ccl\              CCL's source: every program the IDE builds depends on it
;                     (the IDE finds this copy by itself: no CCL_PATH needed),
;                     with the samples and the data and Python packages
;
; The default is a per-user install (no administrator rights needed); the
; first wizard page offers "for all users" (Program Files) instead.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
; The compression: ultra64 (a 64 MB dictionary) on Windows; the build on a Linux server (Inno under Wine,
; whose 32-bit address space runs out with it) passes /DCompressionLevel=lzma2/ultra.
; A test build names itself: scripts/build-windows-on-dn1.sh --fast passes /DFileSuffix=-fast.
#ifndef FileSuffix
  #define FileSuffix ""
#endif
#ifndef CompressionLevel
  #define CompressionLevel "lzma2/ultra64"
#endif
; LZMA2 block threads: 1 (the default) keeps one stream, the smallest installer; build-installer.ps1 -CompressThreads N (opt-in)
; compresses N blocks at once: faster, a little larger.
#ifndef CompressThreads
  #define CompressThreads "1"
#endif
#define AppName      "Final Forge"
#define AppExe       "final-forge.exe"
#define AppPublisher "Ravi Teja Bhupatiraju"

[Setup]
; Keeps upgrades and the uninstaller pointing at the same installation.
AppId={{9DC3B7D1-134F-4C89-8729-BDF697E719CF}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\FinalForge
; REL-20: UsePreviousAppDir stays at its default (yes), so an upgrade keeps a folder the user chose; the one-time move away
; from the old product's folder is done in InitializeWizard below.
; REL-03: installing into an existing folder asks first (the uninstaller removes only what was installed).
DirExistsWarning=yes
; REL-20: Windows 10 1809 or later (the manual's requirement), and a log for failed silent installs.
MinVersion=10.0.17763
SetupLogging=yes
; REL-20: the IDE holds this mutex (crates/final-forge/src/main.rs), so setup AND the uninstaller notice a running instance.
AppMutex=FinalForge.9DC3B7D1-134F-4C89-8729-BDF697E719CF
DefaultGroupName={#AppName}
ChangesAssociations=yes
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
SetupIconFile=..\crates\final-forge\assets\final-forge.ico
WizardStyle=modern
; 64-bit only.
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Per user by default; the dialog lets the user choose all users instead.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
Compression={#CompressionLevel}
; Installed files keep their time stamps in UTC.  The default stores the local time of the machine that builds the
; installer, so that on a machine in another time zone CCL's sources (cargo's inputs) look newer than "now", and
; cargo rebuilds CCL and ccl-macros for every project.
TimeStampsInUTC=yes
SolidCompression=yes
LZMANumBlockThreads={#CompressThreads}
OutputDir=..\dist\installer
OutputBaseFilename=FinalForge-Setup-{#AppVersion}{#FileSuffix}
; The IDE may be running during an upgrade: ask to close it.
CloseApplications=yes
RestartApplications=no
; REL-19: signing is off unless the build script passes /DSignToolCmd=... and /Sffsign=... (a command line with $f); the
; certificate and its password come from the environment, never from this repository.
#ifdef SignToolCmd
SignTool=ffsign
SignedUninstaller=yes
#endif

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop icon"; GroupDescription: "Additional icons:"
Name: "desktopicontui"; Description: "Create a desktop icon for the &terminal IDE"; GroupDescription: "Additional icons:"
; REL-33: file associations through OpenWithProgids (an existing association is not taken over).
Name: "associate"; Description: "Open .rfm and .crawform files with {#AppName}"; GroupDescription: "File types:"; Flags: unchecked
Name: "folderverb"; Description: "Add ""Open with {#AppName}"" to the folder context menu"; GroupDescription: "File types:"; Flags: unchecked
; Shown only when {#AppName} is already installed: uninstall that installation first (a clean install), instead of installing over it.
; Settings and projects are not touched.  Never remembered from an earlier run; silent installs: /TASKS="uninstallprev".
Name: "uninstallprev"; Description: "&Uninstall the previous installation first (a clean install; your settings and projects are kept)"; GroupDescription: "Previous installation:"; Check: PreviousInstallFound; Flags: unchecked dontinheritcheck

[Files]
Source: "stage\final-forge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\final-forge-tui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\ccl_data.dll";    DestDir: "{app}"; Flags: ignoreversion
Source: "stage\ccl_design_ccl_net.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "stage\ccl_design_ccl_charts.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "stage\README.md";       DestDir: "{app}"; Flags: ignoreversion
; REL-01 / REL-02: the product's license texts and the third-party notices (the About box's "Licenses..." button opens the latter).
Source: "stage\LICENSE-MIT";      DestDir: "{app}"; Flags: ignoreversion
Source: "stage\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\help\*";          DestDir: "{app}\help"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist
; The Craw tools (craw.exe, whose modes craw repl, craw lsp and craw dap are the interpreter, the language server and
; the debug adapter; ui.craw; ccl.dll for programs craw build made): Final Forge finds them in {app}\craw.
Source: "stage\craw\*";          DestDir: "{app}\craw"; Flags: ignoreversion skipifsourcedoesntexist
; The prebuilt CCL runtime (ccl.lib, ccl.dll, ccl-bindgen, native-libs.txt): Final Forge copies it into the user's
; cache for a Nim, Zig or Go project without component packages, so no project compiles CCL first.
Source: "stage\ccl-runtime\*";    DestDir: "{app}\ccl-runtime"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist
; CCL's source, the samples and the packages (see the header).
Source: "stage\ccl\*";           DestDir: "{app}\ccl"; Flags: ignoreversion recursesubdirs createallsubdirs

[Registry]
Root: HKA; Subkey: "Software\Classes\.rfm\OpenWithProgids"; ValueType: string; ValueName: "FinalForge.Form"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.crawform\OpenWithProgids"; ValueType: string; ValueName: "FinalForge.Form"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
Root: HKA; Subkey: "Software\Classes\FinalForge.Form"; ValueType: string; ValueName: ""; ValueData: "Final Forge form"; Flags: uninsdeletekey; Tasks: associate
Root: HKA; Subkey: "Software\Classes\FinalForge.Form\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\FinalForge.Form\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Directory\shell\FinalForge"; ValueType: string; ValueName: ""; ValueData: "Open with {#AppName}"; Flags: uninsdeletekey; Tasks: folderverb
Root: HKA; Subkey: "Software\Classes\Directory\shell\FinalForge"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#AppExe},0"; Tasks: folderverb
Root: HKA; Subkey: "Software\Classes\Directory\shell\FinalForge\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%V"""; Tasks: folderverb

[Icons]
Name: "{autoprograms}\{#AppName}\{#AppName}";   Filename: "{app}\{#AppExe}"
; The terminal IDE: final-forge-tui.exe is a console program (it opens a console window, or Windows Terminal when that is
; the default terminal); it has no icon resource of its own, so the shortcut borrows the IDE's.
Name: "{autoprograms}\{#AppName}\{#AppName} (terminal)"; Filename: "{app}\final-forge-tui.exe"; WorkingDir: "{userdocs}"; IconFilename: "{app}\{#AppExe}"; Comment: "Final Forge in a terminal window"
Name: "{autoprograms}\{#AppName}\{#AppName} Help"; Filename: "{app}\help\index.html"; Check: HelpPagesInstalled
Name: "{autoprograms}\{#AppName}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon
Name: "{autodesktop}\{#AppName} (terminal)"; Filename: "{app}\final-forge-tui.exe"; WorkingDir: "{userdocs}"; IconFilename: "{app}\{#AppExe}"; Comment: "Final Forge in a terminal window"; Tasks: desktopicontui

[InstallDelete]
; Rust Studio's shortcuts (its uninstaller removes them too; this covers a per-user and an all-users mix).
Type: filesandordirs; Name: "{autoprograms}\Rust Studio"
Type: files; Name: "{autodesktop}\Rust Studio.lnk"
; The Craw tools before they became one executable (craw.exe runs them as craw repl, craw lsp and craw dap). Only
; when this installer carries the new craw.exe (not built with -NoCraw): else the old craw.exe would stay without them.
#if FileExists(AddBackslash(SourcePath) + "stage\craw\craw.exe")
Type: files; Name: "{app}\craw\crawler.exe"
Type: files; Name: "{app}\craw\craw-lsp.exe"
Type: files; Name: "{app}\craw\craw-dap.exe"
#endif
; Final Forge 0.1.0's files under the library's old name: the CCL files above replace them.  Only what it installed.
Type: filesandordirs; Name: "{app}\rcl"
Type: filesandordirs; Name: "{app}\rcl-runtime"
Type: files; Name: "{app}\rcl_data.dll"
Type: files; Name: "{app}\rcl_design_rcl_net.dll"
Type: files; Name: "{app}\rcl_design_rcl_charts.dll"
Type: files; Name: "{app}\craw\rcl.dll"

[Run]
Filename: "{app}\{#AppExe}"; Description: "Run {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; REL-03 / D11: remove only what the installer put there and what the IDE and cargo generated inside the bundle (its own
; settings and projects are in the user's folders and are not touched).  Never the whole {app} folder: the user may have
; installed into a folder that holds other files, and the samples are opened in place.  Build folders of the samples and
; packages are removed by CurUninstallStepChanged below.
Type: filesandordirs; Name: "{app}\ccl\target"
Type: files; Name: "{app}\ccl\Cargo.lock"
Type: filesandordirs; Name: "{app}\ccl\crates\ccl\target"
Type: filesandordirs; Name: "{app}\ccl\bindings\capi\target"
Type: files; Name: "{app}\ccl\bindings\capi\Cargo.lock"
Type: filesandordirs; Name: "{app}\ccl\packages\data\target"
Type: filesandordirs; Name: "{app}\ccl\packages\python\target"
Type: filesandordirs; Name: "{app}\ccl\packages\net\target"
Type: filesandordirs; Name: "{app}\ccl\packages\charts\target"
Type: filesandordirs; Name: "{app}\ccl\packages\gauges\target"
; The folder itself, only when nothing else is left in it.
Type: dirifempty; Name: "{app}\ccl"
Type: dirifempty; Name: "{app}"

[Code]
function HelpPagesInstalled: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\help\index.html'));
end;

// REL-03: the IDE builds samples in place; delete only the generated folders named here, one and two levels below
// {app}\ccl\samples and {app}\ccl\packages.
procedure DelGenerated(const Dir: String);
var
  Names: array[0..7] of String;
  i: Integer;
begin
  Names[0] := 'target'; Names[1] := 'zig-out'; Names[2] := '.zig-cache'; Names[3] := 'nimcache';
  Names[4] := 'dist-newstyle'; Names[5] := '_build'; Names[6] := '__pycache__'; Names[7] := '.forge';
  for i := 0 to 7 do
    if DirExists(Dir + '\' + Names[i]) then
      DelTree(Dir + '\' + Names[i], True, True, True);
end;

procedure DelGeneratedBelow(const Root: String; Depth: Integer);
var
  FindRec: TFindRec;
begin
  if not DirExists(Root) then Exit;
  DelGenerated(Root);
  if Depth <= 0 then Exit;
  if FindFirst(Root + '\*', FindRec) then
  try
    repeat
      if ((FindRec.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0) and (FindRec.Name <> '.') and (FindRec.Name <> '..') then
        DelGeneratedBelow(Root + '\' + FindRec.Name, Depth - 1);
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    DelGeneratedBelow(ExpandConstant('{app}\ccl\samples'), 2);
    DelGeneratedBelow(ExpandConstant('{app}\ccl\packages'), 1);
  end;
end;

// REL-20: an upgrade from the old product's folder (...\RustStudio) proposes the new default folder once; a folder the
// user chose later is kept by the default UsePreviousAppDir.
procedure InitializeWizard;
var
  Prev: String;
begin
  Prev := WizardForm.PrevAppDir;
  if (Prev <> '') and (Lowercase(ExtractFileName(RemoveBackslash(Prev))) = 'ruststudio') then
    WizardForm.DirEdit.Text := ExpandConstant('{autopf}\FinalForge');
end;

const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{9DC3B7D1-134F-4C89-8729-BDF697E719CF}_is1';

// Whether this AppId is installed (per user or for all users): the "Uninstall the previous installation" task is offered then.
function PreviousInstallFound: Boolean;
var
  Dir: String;
begin
  Result := (RegQueryStringValue(HKEY_CURRENT_USER, UninstallKey, 'Inno Setup: App Path', Dir) and (Dir <> '')) or
            (RegQueryStringValue(HKEY_LOCAL_MACHINE, UninstallKey, 'Inno Setup: App Path', Dir) and (Dir <> ''));
end;

// An older install of this AppId (Rust Studio, in its own folder) is uninstalled first, and so is the one in the same
// folder when the user ticked "Uninstall the previous installation first": its files go, the user's settings and
// projects stay.  The new settings folder is made by the IDE's first start (copied from the old one).
procedure RemoveOlderInstall;
var
  Key, Dir, Uninst: String;
  Code, i: Integer;
  Roots: array[0..1] of Integer;
begin
  Key := UninstallKey;
  Roots[0] := HKEY_CURRENT_USER;
  Roots[1] := HKEY_LOCAL_MACHINE;
  for i := 0 to 1 do
  begin
    if RegQueryStringValue(Roots[i], Key, 'Inno Setup: App Path', Dir) and
       RegQueryStringValue(Roots[i], Key, 'UninstallString', Uninst) then
    begin
      Dir := RemoveBackslash(Dir);
      Uninst := RemoveQuotes(Uninst);
      if (Dir <> '') and
         ((CompareText(Dir, RemoveBackslash(ExpandConstant('{app}'))) <> 0) or WizardIsTaskSelected('uninstallprev')) and
         FileExists(Uninst) then
      begin
        // REL-20: a per-machine install cannot be removed by a per-user setup, and a running old IDE blocks it.
        if (Roots[i] = HKEY_LOCAL_MACHINE) and (not IsAdminInstallMode) then
        begin
          MsgBox('An older installation in ' + Dir + ' could not be removed (it needs administrator rights). ' +
                 'Remove it from Settings > Apps, then run this setup again.', mbError, MB_OK);
          Abort;
        end;
        // _?= runs the uninstaller in place and waits for it; it leaves itself behind, so delete it after.
        if Exec(Uninst, '/VERYSILENT /NORESTART /SUPPRESSMSGBOXES _?=' + Dir, '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0) then
        begin
          DeleteFile(Uninst);
          DeleteFile(ChangeFileExt(Uninst, '.dat'));
          RemoveDir(Dir);
        end
        else
        begin
          MsgBox('An older installation in ' + Dir + ' could not be removed (it may need administrator rights or still be running). ' +
                 'Remove it from Settings > Apps, then run this setup again.', mbError, MB_OK);
          Abort;
        end;
      end;
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    RemoveOlderInstall;
end;
