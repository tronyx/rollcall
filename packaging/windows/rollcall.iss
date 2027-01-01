; The installer of Rollcall for Windows, made with Inno Setup
; (https://jrsoftware.org/isinfo.php). tests.yml builds and tries it out:
;
;   iscc /DVersion=0.9.3 /DServer=<rollcall.exe> /DIcon=<rollcall-windows-tray.exe> /DWeb=<the built web interface> packaging\windows\rollcall.iss
;
; makes dist\RollcallSetup-x86_64.exe. It installs for the whole PC, so it
; needs an administrator. None of it is signed.
;
; What it does to Windows is done by "rollcall service ..."
; (backend/src/windows): the service, its settings and data folder, the
; firewall and the backup before an update.
;
; Silently: /VERYSILENT /SUPPRESSMSGBOXES, and /TASKS="!phone" to let only
; this PC open Rollcall. The uninstaller takes the first two as well, and with
; /FORGET it deletes the data too.

#ifndef Version
  #error Give the version with /DVersion=
#endif
#ifndef Server
  #error Give the built server with /DServer=
#endif
#ifndef Icon
  #error Give the built icon program with /DIcon=
#endif
#ifndef Web
  #error Give the folder of the built web interface with /DWeb=
#endif

#define Name "Rollcall"
; The icon's names are the program's own: see APP in
; backend/windows-tray/src/windows/mod.rs, whose test keeps them the same.
#define IconExe "Rollcall Icon.exe"
#define Running "Local\Rollcall-Icon-running"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"
#define ApprovedKey "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"

[Setup]
; Never change it: Windows knows the installed app by it.
AppId=Rollcall
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher=Rollcall
AppPublisherURL=https://rollcallapp.dev
AppSupportURL=https://docs.rollcallapp.dev/windows/
AppUpdatesURL=https://docs.rollcallapp.dev/windows/
VersionInfoVersion={#Version}
SourceDir=..\..
OutputDir=dist
OutputBaseFilename=RollcallSetup-x86_64
SetupIconFile=backend\connector-tray\icons\connected.ico
UninstallDisplayIcon={app}\{#IconExe}
UninstallDisplayName={#Name}
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
; Always there: only administrators can change what is in Program Files, and
; the service runs from it. PrepareToInstall refuses another.
DefaultDirName={commonpf64}\{#Name}
DisableDirPage=yes
UsePreviousAppDir=no
DisableProgramGroupPage=yes
; The code below stops the service and the icons, and starts them again.
CloseApplications=no
RestartApplications=no
; Halfway through an update there is no whole Rollcall.
AllowCancelDuringInstall=no

[Messages]
SelectTasksLabel2=Rollcall runs in the background whenever this PC is on and awake, also when nobody is signed in. While the PC sleeps, nothing can open it.

[Tasks]
; Only the first time. Later the icon's menu has it, and an update leaves what
; was chosen.
Name: phone; Description: "Let phones and other devices on my home network open Rollcall"; Check: IsNew

[InstallDelete]
; The last version's pages, whose names change with each.
Type: filesandordirs; Name: "{app}\static"

[Files]
Source: "{#Server}"; DestDir: "{app}"; DestName: "rollcall.exe"; Flags: ignoreversion
Source: "{#Icon}"; DestDir: "{app}"; DestName: "{#IconExe}"; Flags: ignoreversion
Source: "{#Web}\*"; DestDir: "{app}\static"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "packaging\windows\rollcall-cli.cmd"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{commonprograms}\{#Name}"; Filename: "{app}\{#IconExe}"

[Registry]
; For everyone who signs in. Each can turn it off in Task Manager.
Root: HKLM; Subkey: "{#RunKey}"; ValueType: string; ValueName: "{#Name}"; ValueData: """{app}\{#IconExe}"" --background"; Flags: uninsdeletevalue

[Run]
; As the user and not as an administrator. A silent install starts it only
; where it ran before.
Filename: "{app}\{#IconExe}"; Parameters: "--background"; Flags: nowait runasoriginaluser; Check: ShowsIcon
Filename: "{app}\{#IconExe}"; Description: "Open {#Name}"; Flags: postinstall nowait skipifsilent runasoriginaluser; Check: Works

[Code]
const
  WM_COPY = $0301;

var
  New, IconRan, Stopped, Failed: Boolean;
  Code: String;
  CodeBox: TNewEdit;

function IsNew: Boolean;
begin
  Result := New;
end;

function Works: Boolean;
begin
  Result := not Failed;
end;

function ShowsIcon: Boolean;
begin
  Result := Works and (IconRan or not WizardSilent);
end;

{ Runs "rollcall service Command". Said is what it said, or why it failed. }
function Rollcall(Command: String; var Said: String): Boolean;
var
  ExitCode, I: Integer;
  Output: TExecOutput;
  Lines: TArrayOfString;
begin
  Said := '';
  if not ExecAndCaptureOutput(ExpandConstant('{app}\rollcall.exe'), 'service ' + Command, '', SW_HIDE,
    ewWaitUntilTerminated, ExitCode, Output) then begin
    Said := SysErrorMessage(ExitCode);
    Result := False;
    exit;
  end;
  Result := ExitCode = 0;
  if Result then
    Lines := Output.StdOut
  else
    Lines := Output.StdErr;
  for I := 0 to GetArrayLength(Lines) - 1 do
    Said := Trim(Said + #13#10 + Lines[I]);
  if not Result then begin
    if Said = '' then
      Said := 'Rollcall didn''t say why.';
    Log('rollcall service ' + Command + ': ' + Said);
  end;
end;

{ Closes the icon of everyone who is signed in: Windows doesn't let a program
  that runs be replaced. }
procedure CloseIcons;
var
  ExitCode: Integer;
  Icon: String;
begin
  Icon := ExpandConstant('{app}\{#IconExe}');
  if FileExists(Icon) then
    Exec(Icon, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ExitCode);
  { The ones of other users can't be asked. }
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM "{#IconExe}"', '', SW_HIDE, ewWaitUntilTerminated, ExitCode);
end;

function InitializeSetup: Boolean;
var
  Installed: String;
  Theirs, Ours: Int64;
begin
  Result := True;
  New := not FileExists(ExpandConstant('{commonappdata}\{#Name}\rollcall.env'));
  { An older Rollcall can't use a newer one's database. }
  if RegQueryStringValue(HKLM, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Rollcall_is1', 'DisplayVersion', Installed)
    and StrToVersion(Installed, Theirs) and StrToVersion('{#Version}', Ours)
    and (ComparePackedVersion(Theirs, Ours) > 0) then begin
    SuppressibleMsgBox('Rollcall ' + Installed + ' is installed, which is newer than this installer''s {#Version}.'
      + ' Rollcall can''t go back to an older version.', mbError, MB_OK, IDOK);
    Result := False;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Why: String;
begin
  Result := '';
  { /DIR= works without the page for it. In another folder every user could
    replace what the service and administrators run. }
  if CompareText(RemoveBackslashUnlessRoot(ExpandConstant('{app}')), ExpandConstant('{commonpf64}\{#Name}')) <> 0 then begin
    Result := 'Rollcall can only be installed in ' + ExpandConstant('{commonpf64}\{#Name}') + '. Start this installer without /DIR.';
    exit;
  end;
  { Asked before the icons are closed. A second try finds what the first did. }
  IconRan := IconRan or CheckForMutexes('{#Running}');
  CloseIcons;
  if not FileExists(ExpandConstant('{app}\rollcall.exe')) then
    exit;
  WizardForm.PreparingLabel.Caption := 'Stopping Rollcall and making a backup. This can take a few minutes.';
  WizardForm.PreparingLabel.Visible := True;
  WizardForm.PreparingLabel.Update;
  if not Rollcall('prepare-update', Why) then begin
    { Rollcall runs again by now. A version that can't make a backup must
      still be one that can be replaced. }
    if SuppressibleMsgBox('Rollcall couldn''t make a backup before the update.' #13#10#13#10 + Why + #13#10#13#10
      'Update without a backup? If the update goes wrong, there is no way back.',
      mbError, MB_YESNO or MB_DEFBUTTON2, IDNO) <> IDYES then begin
      Result := 'Nothing was changed: Rollcall couldn''t make a backup before the update.' #13#10#13#10 + Why;
      exit;
    end;
    if not Rollcall('stop', Why) then begin
      Result := 'Nothing was changed: Rollcall couldn''t be stopped.' #13#10#13#10 + Why;
      exit;
    end;
  end;
  Stopped := True;
end;

procedure CurStepChanged(Step: TSetupStep);
var
  Command, Why: String;
begin
  if Step <> ssPostInstall then
    exit;
  WizardForm.StatusLabel.Caption := 'Starting Rollcall...';
  WizardForm.StatusLabel.Update;
  Command := 'install';
  if WizardIsTaskSelected('phone') then
    Command := Command + ' --phone';
  Failed := not Rollcall(Command, Why);
  Stopped := False;
  if Failed then
    SuppressibleMsgBox('Rollcall is installed but couldn''t be started.' #13#10#13#10 + Why + #13#10#13#10
      'Once that is solved, run this installer again.', mbCriticalError, MB_OK, IDOK)
  { Only for the screen: a silent install shows nothing, and it goes in no
    log. }
  else if not WizardSilent and not Rollcall('setup-code', Code) then
    Code := '';
end;

{ A silent install says that it failed. }
function GetCustomSetupExitCode: Integer;
begin
  if Failed then
    Result := 1
  else
    Result := 0;
end;

procedure DeinitializeSetup;
var
  Why: String;
begin
  { Setup itself failed between the backup and the new version's start. }
  if Stopped then
    Rollcall('start', Why);
end;

function GetClipboardSequenceNumber: LongWord;
  external 'GetClipboardSequenceNumber@user32.dll stdcall';

{ While another program has the clipboard open, a copy does nothing and
  doesn't say so. }
procedure CopyCode(Sender: TObject);
var
  Before: LongWord;
  Tries: Integer;
begin
  CodeBox.SelectAll;
  Before := GetClipboardSequenceNumber;
  Tries := 0;
  repeat
    if Tries > 0 then
      Sleep(50);
    Tries := Tries + 1;
    SendMessage(CodeBox.Handle, WM_COPY, 0, 0);
  until (GetClipboardSequenceNumber <> Before) or (Tries = 20);
  Log(Format('Copy: %d tries, done: %d', [Tries, Ord(GetClipboardSequenceNumber <> Before)]));
end;

{ The setup code on the last page, while there is no account. }
procedure ShowCode;
var
  Text: TNewStaticText;
  Copy: TNewButton;
  Top: Integer;
begin
  Text := TNewStaticText.Create(WizardForm);
  Text.Parent := WizardForm.FinishedPage;
  Text.Left := WizardForm.FinishedLabel.Left;
  Text.Top := WizardForm.FinishedLabel.Top + WizardForm.FinishedLabel.Height + ScaleY(12);
  Text.AutoSize := False;
  Text.WordWrap := True;
  Text.Width := WizardForm.FinishedLabel.Width;
  Text.Caption := 'Rollcall asks for this setup code when you create the first account. Later, the menu of the Rollcall icon near the clock shows it too.';
  Text.AdjustHeight;

  CodeBox := TNewEdit.Create(WizardForm);
  CodeBox.Parent := WizardForm.FinishedPage;
  CodeBox.Left := Text.Left;
  CodeBox.Top := Text.Top + Text.Height + ScaleY(8);
  CodeBox.Width := ScaleX(180);
  CodeBox.ReadOnly := True;
  CodeBox.Font.Name := 'Consolas';
  CodeBox.Font.Size := 11;
  CodeBox.Text := Code;

  Copy := TNewButton.Create(WizardForm);
  Copy.Parent := WizardForm.FinishedPage;
  Copy.Left := CodeBox.Left + CodeBox.Width + ScaleX(8);
  Copy.Top := CodeBox.Top - ScaleY(1);
  Copy.Width := ScaleX(75);
  Copy.Height := ScaleY(25);
  Copy.Caption := '&Copy';
  Copy.OnClick := @CopyCode;

  Top := CodeBox.Top + CodeBox.Height + ScaleY(16);
  WizardForm.RunList.Height := WizardForm.RunList.Height - (Top - WizardForm.RunList.Top);
  WizardForm.RunList.Top := Top;
end;

procedure CurPageChanged(Page: Integer);
begin
  if Page <> wpFinished then
    exit;
  if Failed then begin
    WizardForm.FinishedHeadingLabel.Caption := 'Rollcall couldn''t be started';
    WizardForm.FinishedLabel.Caption := 'Its files are installed, but it isn''t running. Run this installer again to try once more.';
  end else begin
    WizardForm.FinishedLabel.Caption := 'Rollcall is installed and runs in the background. Its icon is near the clock.';
    WizardForm.FinishedLabel.AdjustHeight;
    if (Code <> '') and (CodeBox = nil) then
      ShowCode;
  end;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Command, Why: String;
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
    Forget := MsgBox('Delete Rollcall''s data too? That is every account, spool, photo and setting, and the backups on this PC.' #13#10#13#10
      'Choose No to keep it for when you install Rollcall again.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
  CloseIcons;
  Command := 'remove';
  if Forget then
    Command := Command + ' --forget';
  { Without its files a service that is left couldn't be removed any more. }
  while FileExists(ExpandConstant('{app}\rollcall.exe')) and not Rollcall(Command, Why) do
    if SuppressibleMsgBox('Rollcall couldn''t be removed.' #13#10#13#10 + Why, mbError, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY then
      Abort;
  RegDeleteValue(HKLM, '{#ApprovedKey}', '{#Name}');
  { A program that just ended can take a moment to let go of its file. }
  for I := 1 to 20 do begin
    if DeleteFile(ExpandConstant('{app}\{#IconExe}')) or not FileExists(ExpandConstant('{app}\{#IconExe}')) then
      break;
    Sleep(250);
  end;
end;
