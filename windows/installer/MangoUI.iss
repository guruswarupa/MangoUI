; Mango UI installer (Inno Setup 6). Built by installer\build-installer.ps1 / the GitHub release workflow.
;   ISCC.exe /DAppVersion=1.0.0 /DSourceDir=..\dist\publish MangoUI.iss

#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef AppVersionNumeric
  ; The numeric part only (1.6.7 for 1.6.7-rc1): Windows file versions cannot carry a suffix.
  #define AppVersionNumeric AppVersion
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\publish"
#endif

[Setup]
AppId={{7B1F6D2E-4C1A-4E7B-9A63-5E0C2D4F8A11}
AppName=Mango UI
AppVersion={#AppVersion}
AppVerName=Mango UI {#AppVersion}
AppPublisher=Guru Swarupa
VersionInfoVersion={#AppVersionNumeric}
VersionInfoCompany=Guru Swarupa
VersionInfoDescription=Mango UI Setup
VersionInfoProductName=Mango UI
; Per-user install: no administrator rights needed for Mango UI itself.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\MangoUI\app
; The folder was renamed with the app: do not reuse the old PearUI one.
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
DefaultGroupName=Mango UI
UninstallDisplayName=Mango UI
UninstallDisplayIcon={app}\MangoUI.exe
SetupIconFile=..\src\MangoUI\MangoUI.ico
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=MangoUI-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=no
MinVersion=10.0.19041

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "startup";    Description: "Start Mango UI as soon as I sign in (highest priority)"; GroupDescription: "Startup:"
Name: "terminal";   Description: "macOS-style Terminal: Windows Terminal with Command Prompt as the default, translucent look"; GroupDescription: "Terminal and Linux commands:"
Name: "linuxtools"; Description: "Linux commands in Command Prompt (ls, grep, cat, touch, sed, awk, ...) - installs Git for Windows if needed"; GroupDescription: "Terminal and Linux commands:"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "configure.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\src\MangoUI\MangoUI.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\MangoUI"; Filename: "{app}\MangoUI.exe"; WorkingDir: "{app}"; IconFilename: "{app}\MangoUI.ico"; Comment: "macOS-style menu bar, Dock, search and Control Center"

[Run]
Filename: "powershell.exe"; \
  Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\configure.ps1"" -InstallDir ""{app}""{code:ConfigureArgs}"; \
  StatusMsg: "Setting up Terminal, Linux commands and start-up..."; Flags: runhidden waituntilterminated
; An automatic update (Mango UI itself starts the installer with /restart=1) brings Mango UI back up when it is done.
Filename: "{app}\MangoUI.exe"; Flags: nowait; Check: RestartAfterUpdate
Filename: "{app}\MangoUI.exe"; Description: "Start Mango UI now"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "powershell.exe"; \
  Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\configure.ps1"" -InstallDir ""{app}"" -Uninstall"; \
  RunOnceId: "MangoUIConfigureUninstall"; Flags: runhidden waituntilterminated

[Code]
function RestartAfterUpdate: Boolean;
begin
  Result := ExpandConstant('{param:restart|0}') = '1';
end;

function ConfigureArgs(Param: String): String;
begin
  Result := '';
  if not WizardIsTaskSelected('startup')    then Result := Result + ' -NoAutoStart';
  if not WizardIsTaskSelected('terminal')   then Result := Result + ' -SkipTerminal';
  if not WizardIsTaskSelected('linuxtools') then Result := Result + ' -SkipLinuxTools';
end;

// Upgrading: stop the running Mango UI so its files can be replaced (this also gives the taskbar back).
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Result := '';
  // A copy under the old name: stop it so configure.ps1 can carry it over and remove it.
  if FileExists(ExpandConstant('{localappdata}\PearUI\app\PearUI.exe')) then
  begin
    Exec(ExpandConstant('{localappdata}\PearUI\app\PearUI.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Sleep(2500);
  end;
  if FileExists(ExpandConstant('{app}\MangoUI.exe')) then
  begin
    Exec(ExpandConstant('{app}\MangoUI.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Sleep(2500);
  end;
end;
