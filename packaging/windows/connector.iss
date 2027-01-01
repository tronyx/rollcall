; The installer of the Rollcall Connector for Windows, made with Inno Setup
; (https://jrsoftware.org/isinfo.php). tests.yml builds and tries it out:
;
;   iscc /DVersion=0.9.3 /DProgram=<the built rollcall-connector-tray.exe> packaging\windows\connector.iss
;
; makes dist\RollcallConnector-Setup-x86_64.exe. It installs for the user who
; runs it, without an administrator. Neither it nor the app is signed.
;
; Silently: /VERYSILENT /SUPPRESSMSGBOXES. The uninstaller takes the same, and
; with /FORGET it deletes the pairing and settings too.

#ifndef Version
  #error Give the version with /DVersion=
#endif
#ifndef Program
  #error Give the built program with /DProgram=
#endif

#define Name "Rollcall Connector"
; The names below are the app's own: see APP in src/windows/mod.rs in
; backend/connector-tray, whose test keeps them the same.
#define Exe Name + ".exe"
#define Running "Local\Rollcall-Connector-running"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"
#define ApprovedKey "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"

[Setup]
; Never change it: Windows knows the installed app by it.
AppId=RollcallConnector
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher=Rollcall
AppPublisherURL=https://rollcallapp.dev
AppSupportURL=https://docs.rollcallapp.dev/connector/
AppUpdatesURL=https://docs.rollcallapp.dev/connector/
VersionInfoVersion={#Version}
SourceDir=..\..
OutputDir=dist
OutputBaseFilename=RollcallConnector-Setup-x86_64
SetupIconFile=backend\connector-tray\icons\connected.ico
UninstallDisplayIcon={app}\{#Exe}
UninstallDisplayName={#Name}
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; For this user only, so no administrator is asked for.
PrivilegesRequired=lowest
DefaultDirName={userpf}\{#Name}
DisableDirPage=yes
DisableProgramGroupPage=yes
; The code below has the running app quit, and starts it again.
CloseApplications=no
RestartApplications=no

[Messages]
; On the first screen, which an update doesn't show.
SelectTasksLabel2=You need the {#Name} only if your Rollcall runs somewhere else, such as on a rented server. If it runs on the same network as your printers, it reaches them without this app. This app doesn't include Rollcall.

[Tasks]
; Only the first time. Later the app's own menu has it, and an update leaves
; what was chosen there.
Name: startup; Description: "Start when I sign in"; Check: IsNew

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "{#Exe}"; Flags: ignoreversion
Source: "LICENSE.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#Name}"; Filename: "{app}\{#Exe}"

[Registry]
Root: HKCU; Subkey: "{#ApprovedKey}"; ValueType: none; ValueName: "{#Name}"; Flags: deletevalue dontcreatekey; Tasks: startup
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "{#Name}"; ValueData: """{app}\{#Exe}"" --background"; Tasks: startup

[Run]
Filename: "{app}\{#Exe}"; Description: "Open {#Name}"; Flags: postinstall nowait skipifsilent
; A silent update of a running app leaves it running.
Filename: "{app}\{#Exe}"; Parameters: "--background"; Flags: nowait skipifnotsilent; Check: WasRunning

[Code]
var
  New, Ran: Boolean;

function IsNew: Boolean;
begin
  Result := New;
end;

function WasRunning: Boolean;
begin
  Result := Ran;
end;

function InitializeSetup: Boolean;
begin
  New := not RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\RollcallConnector_is1');
  Result := True;
end;

function Ask(Argument: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{app}\{#Exe}'), Argument, '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  Ran := CheckForMutexes('{#Running}');
  if Ran and FileExists(ExpandConstant('{app}\{#Exe}')) and not Ask('--quit') then
    Result := '{#Name} is still running. Choose Quit in the menu of its icon near the clock, then try again.';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Forget: Boolean;
  I: Integer;
begin
  if Step <> usUninstall then
    exit;
  Forget := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/FORGET') = 0 then
      Forget := True;
  if not Forget and not UninstallSilent then
    Forget := MsgBox('Delete its pairing and settings too?' #13#10#13#10
      'Choose No to keep them for when you install {#Name} again.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
  if Forget then begin
    if not Ask('--forget') then
      SuppressibleMsgBox('The pairing or settings couldn''t all be deleted. The key is "{#Name}" in Windows Credential Manager, and the settings are in '
        + ExpandConstant('{localappdata}\{#Name}') + '.', mbError, MB_OK, IDOK);
  end else
    Ask('--quit');
  // The app can have turned it on itself, which Setup doesn't know of.
  RegDeleteValue(HKCU, '{#RunKey}', '{#Name}');
  RegDeleteValue(HKCU, '{#ApprovedKey}', '{#Name}');
  // An app that just quit can take a moment to let go of its file.
  for I := 1 to 20 do begin
    if DeleteFile(ExpandConstant('{app}\{#Exe}')) or not FileExists(ExpandConstant('{app}\{#Exe}')) then
      break;
    Sleep(250);
  end;
end;
