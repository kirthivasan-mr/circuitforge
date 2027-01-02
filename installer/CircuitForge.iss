; CircuitForge Windows installer (Inno Setup 6).
; Build: python tests/installer.py   (or: ISCC installer\CircuitForge.iss)
; MCP tasks always target the original Windows user, including all-users installs.

#define AppName "CircuitForge"
#define AppVersion "0.4.13"
#define AppExe "CircuitForge.exe"
; Pass /DExeSource=<path> to package a build without replacing the root executable.
#ifndef ExeSource
#define ExeSource "..\CircuitForge.exe"
#endif

[Setup]
SetupIconFile=..\assets\icon.ico
#ifdef SmokeTest
AppId=CircuitForgeIsolatedTest
CreateUninstallRegKey=no
UsePreviousAppDir=no
#else
AppId={{8E1C5A3F-4C1B-4E7D-9B6A-CF0300000001}
#endif
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=CircuitForge contributors
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..
OutputBaseFilename=CircuitForge-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
; Black theme with CircuitForge's own pictures. installer\art\render.py draws them.
WizardStyle=modern dark hidebevels
WizardBackColor=#0a0a0a
WizardImageBackColor=#0a0a0a
WizardSmallImageBackColor=none
WizardImageFile=art\side-*.png
WizardSmallImageFile=art\mark-*.png
DisableWelcomePage=no
UninstallDisplayName={#AppName} {#AppVersion}
UninstallDisplayIcon={app}\{#AppExe}
CloseApplications=yes

; The Windows 11 interface font. Windows 10 falls back to Segoe UI by itself.
[LangOptions]
DialogFontName=Segoe UI Variable Text
DialogFontSize=10
DialogFontBaseScaleWidth=7
DialogFontBaseScaleHeight=17
WelcomeFontName=Segoe UI Variable Display Semib
WelcomeFontSize=18

[Messages]
SetupWindowTitle=%1 Setup
WelcomeLabel1=Design boards with your AI agent
WizardSelectDir=Where to install
SelectDirDesc=Choose a folder for [name].
SelectDirLabel3=[name] will be installed in this folder:
SelectDirBrowseLabel=Click Browse to choose another one.
WizardSelectTasks=Connect your agents
SelectTasksDesc=Choose which coding agents may use [name].
SelectTasksLabel2=Setup adds one CircuitForge entry to the settings of each ticked agent and keeps a backup of the old file. You can change this later in CircuitForge.
WizardReady=Ready to install
ReadyLabel1=Check your choices, then click Install.
WizardInstalling=Installing
InstallingLabel=This takes a few seconds.
FinishedHeadingLabel=CircuitForge is ready
FinishedLabelNoIcons=The first time you open it, a short introduction shows how it works with your agent.
FinishedLabel=The first time you open it, a short introduction shows how it works with your agent.
ClickFinish=

[Tasks]
; Agents found on this computer. Same names as src/agents.rs.
Name: "antigravity"; Description: "Antigravity"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('antigravity')
Name: "claude"; Description: "Claude Desktop"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('claude')
Name: "claudecode"; Description: "Claude Code"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('claudecode')
Name: "codex"; Description: "Codex"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('codex')
Name: "copilot"; Description: "GitHub Copilot in VS Code"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('copilot')
Name: "cursor"; Description: "Cursor"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('cursor')
Name: "gemini"; Description: "Gemini CLI"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('gemini')
Name: "kiro"; Description: "Kiro"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('kiro')
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
; Pictures for the Ready page. First, so that setup finds them quickly.
Source: "art\ready-*.png"; Flags: dontcopy
Source: "{#ExeSource}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion; BeforeInstall: CloseAgentCopies
Source: "..\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\WORKSPACE.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\TUTORIAL.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\PHASE2.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\PRIVACY.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\CODE-SIGNING.md"; DestDir: "{app}\docs"; Flags: ignoreversion
; Samples only: never test stores, locks, editor state or exported copies.
Source: "..\samples\Blank\*"; DestDir: "{app}\samples\Blank"; Excludes: "*.lck,*.kicad_prl,.circuitforge,.history,*-backups"; Flags: recursesubdirs ignoreversion
Source: "..\samples\Examples\*"; DestDir: "{app}\samples\Examples"; Excludes: "*.lck,*.kicad_prl,.circuitforge,.history,*-backups"; Flags: recursesubdirs ignoreversion
Source: "..\target\installer-samples\Divider\*"; DestDir: "{app}\samples\Divider"; Excludes: "*.lck,*.kicad_prl,.circuitforge,.history,*-backups"; Flags: recursesubdirs ignoreversion
Source: "..\target\installer-samples\Probe\*"; DestDir: "{app}\samples\Probe"; Excludes: "*.lck,*.kicad_prl,.circuitforge,.history,*-backups"; Flags: recursesubdirs ignoreversion
Source: "..\target\installer-samples\TinyTapeout\*"; DestDir: "{app}\samples\TinyTapeout"; Excludes: "*.lck,*.kicad_prl,.circuitforge,.history,*-backups"; Flags: recursesubdirs ignoreversion

; The desktop is a real folder even with a test profile, so test builds add no shortcuts.
#ifndef SmokeTest
[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"
Name: "{group}\Workspace guide"; Filename: "{app}\docs\WORKSPACE.md"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon
#endif

[Run]
Filename: "{app}\{#AppExe}"; Description: "Open {#AppName}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[Code]
function AgentFound(Id: String): Boolean;
var
  Home, Roaming: String;
begin
  Home := GetEnv('USERPROFILE');
  Roaming := GetEnv('APPDATA');
  Result := False;
  if Id = 'antigravity' then
    Result := DirExists(Roaming + '\Antigravity') or DirExists(Home + '\.gemini\antigravity')
  else if Id = 'claude' then
    Result := DirExists(Roaming + '\Claude')
  else if Id = 'claudecode' then
    Result := DirExists(Home + '\.claude') or FileExists(Home + '\.claude.json')
  else if Id = 'codex' then
    Result := DirExists(Home + '\.codex')
  else if Id = 'copilot' then
    Result := DirExists(Home + '\.copilot') or DirExists(Roaming + '\Code\User')
  else if Id = 'cursor' then
    Result := DirExists(Home + '\.cursor')
  else if Id = 'gemini' then
    Result := FileExists(Home + '\.gemini\settings.json')
  else if Id = 'kiro' then
    Result := DirExists(Home + '\.kiro');
end;

function KiCadFound(): Boolean;
begin
  Result :=
    FileExists(ExpandConstant('{localappdata}\Programs\KiCad\10.0\bin\kicad-cli.exe')) or
    FileExists(ExpandConstant('{commonpf64}\KiCad\10.0\bin\kicad-cli.exe')) or
    (GetEnv('CIRCUITFORGE_KICAD') <> '');
end;

function KiCadNote(): String;
begin
  if KiCadFound() then
    Result := 'KiCad 10 was found on this computer.'
  else
    Result := 'KiCad 10 was not found. CircuitForge opens without it, but design checks, layout, ' +
      '3D and manufacturing files need KiCad 10.0.8 or a later 10.0 version from kicad.org.';
end;

const
  { Distance between the rows, also in art\ready.svg. }
  RowHeight = 62;

var
  AgentIds, AgentNames: TArrayOfString;
  ReadyText: array[0..3] of TNewStaticText;

{ Folder, agents, shortcuts and KiCad on one track, in place of the standard text box. }
procedure BuildReadyPage();
var
  Track: TBitmapImage;
  Titles, Sizes: TArrayOfString;
  Title: TNewStaticText;
  I, Best: Integer;
begin
  Sizes := ['16', '21', '27', '32', '43'];
  Best := 0;
  for I := 1 to GetArrayLength(Sizes) - 1 do
    if StrToInt(Sizes[I]) <= ScaleX(16) then Best := I;
  ExtractTemporaryFile('ready-' + Sizes[Best] + '.png');
  Track := TBitmapImage.Create(WizardForm);
  Track.Parent := WizardForm.ReadyPage;
  Track.Stretch := True;
  Track.SetBounds(WizardForm.ReadyLabel.Left, ScaleY(6), ScaleX(16), ScaleY(3 * RowHeight + 16));
  Track.PngImage.LoadFromFile(ExpandConstant('{tmp}\ready-' + Sizes[Best] + '.png'));
  Track.Visible := not HighContrastActive;
  Titles := ['Folder', 'Agents', 'Shortcuts', 'KiCad'];
  for I := 0 to 3 do
  begin
    Title := TNewStaticText.Create(WizardForm);
    Title.Parent := WizardForm.ReadyPage;
    Title.Caption := Titles[I];
    if FontExists('Segoe UI Variable Text Semibold') then
      Title.Font.Name := 'Segoe UI Variable Text Semibold'
    else
      Title.Font.Style := [fsBold];
    Title.Font.Size := 11;
    Title.SetBounds(Track.Left + ScaleX(32), Track.Top + ScaleY(I * RowHeight - 2), ScaleX(200), ScaleY(20));
    ReadyText[I] := TNewStaticText.Create(WizardForm);
    ReadyText[I].Parent := WizardForm.ReadyPage;
    ReadyText[I].AutoSize := False;
    ReadyText[I].WordWrap := True;
    ReadyText[I].SetBounds(Title.Left, Title.Top + ScaleY(19),
      WizardForm.ReadyPage.Width - Title.Left - WizardForm.ReadyLabel.Left, ScaleY(RowHeight - 24));
    { The theme sets every text to white unless a control opts out. }
    if not HighContrastActive then
    begin
      ReadyText[I].StyleElements := ReadyText[I].StyleElements - [seFont];
      ReadyText[I].Font.Color := $B8B8B8;
    end;
  end;
end;

procedure FillReadyPage();
var
  Agents: String;
  I: Integer;
begin
  { Setup shows these again each time the page opens. }
  WizardForm.ReadyMemo.Visible := False;
  WizardForm.ReadyLabel.Visible := False;
  ReadyText[0].Caption := MinimizePathName(WizardDirValue(), ReadyText[0].Font, ReadyText[0].Width);
  for I := 0 to GetArrayLength(AgentIds) - 1 do
    if WizardIsTaskSelected(AgentIds[I]) then
    begin
      if Agents <> '' then Agents := Agents + ', ';
      Agents := Agents + AgentNames[I];
    end;
  if Agents = '' then Agents := 'None. You can connect them later in CircuitForge.';
  ReadyText[1].Caption := Agents;
  if WizardIsTaskSelected('desktopicon') then
    ReadyText[2].Caption := 'Start menu and desktop'
  else
    ReadyText[2].Caption := 'Start menu';
  if KiCadFound() then
    ReadyText[3].Caption := 'KiCad 10 was found on this computer.'
  else
  begin
    ReadyText[3].Caption := 'Not found. Get KiCad 10 from kicad.org for checks, layout and 3D.';
    if not HighContrastActive then ReadyText[3].Font.Color := $4BC2FF;
  end;
end;

function DwmSetWindowAttribute(Wnd: HWND; Attribute: DWORD; var Value: DWORD; Size: DWORD): Longint;
  external 'DwmSetWindowAttribute@dwmapi.dll stdcall delayload';

procedure InitializeWizard();
var
  Black: DWORD;
#ifdef SmokeTest
  I: Integer;
#endif
begin
  AgentIds := ['antigravity', 'claude', 'claudecode', 'codex', 'copilot', 'cursor', 'gemini', 'kiro'];
  AgentNames := ['Antigravity', 'Claude Desktop', 'Claude Code', 'Codex', 'GitHub Copilot in VS Code',
    'Cursor', 'Gemini CLI', 'Kiro'];
  BuildReadyPage();
  WizardForm.WelcomeLabel2.Caption :=
    'A PCB and schematic editor where you and your coding agents work on the same KiCad project.' + #13#10#13#10 +
    'Setup installs {#AppName} {#AppVersion} and connects the agents you choose, ' +
    'such as Claude, Codex or Cursor.' + #13#10#13#10 + KiCadNote();
  { A larger title on the inner pages, on the same left edge as the text below it. }
  if FontExists('Segoe UI Variable Display Semib') then
    WizardForm.PageNameLabel.Font.Name := 'Segoe UI Variable Display Semib';
  WizardForm.PageNameLabel.Font.Style := [];
  WizardForm.PageNameLabel.Font.Size := 16;
  WizardForm.PageNameLabel.Left := WizardForm.PageDescriptionLabel.Left;
  WizardForm.PageNameLabel.Top := ScaleY(6);
  WizardForm.PageNameLabel.Height := ScaleY(28);
  WizardForm.PageDescriptionLabel.Top := WizardForm.PageNameLabel.Top + WizardForm.PageNameLabel.Height;
  { Windows 11 can colour the title bar like the page. Windows 10 keeps its dark one. }
  Black := $0A0A0A;
  try
    DwmSetWindowAttribute(WizardForm.Handle, 35, Black, 4);
  except
    Log('Title bar colour not set: ' + GetExceptionMessage);
  end;
#ifdef SmokeTest
  for I := 0 to GetArrayLength(AgentIds) - 1 do
    if AgentFound(AgentIds[I]) then Log('Agent found: ' + AgentIds[I]);
#endif
end;

{ A silent install connects only the agents named in /TASKS. }
function OfferAgent(Id: String): Boolean;
begin
  if WizardSilent() then
    Result := ExpandConstant('{param:TASKS}') <> ''
  else
    Result := AgentFound(Id);
end;

var
  AnyConnected: Boolean;
  { The program to open again when setup ends. Empty unless CircuitForge started an update. }
  Reopen: String;

{ The Update button starts setup with /SILENT /UPDATE=<its process id>, see src/update.rs. }
function UpdatingCopy(): Integer;
begin
  Result := StrToIntDef(ExpandConstant('{param:UPDATE|0}'), 0);
end;

{ Agents keep a windowless "CircuitForge.exe mcp" running, which locks the program file.
  Close those from this folder only, and the window that started this update: it has made sure
  that nothing is unsaved. Other windows with a project open are left to the user. }
procedure CloseAgentCopies();
var
  Locator, Service, Found, Process: Variant;
  Exe, Path, Line: String;
  I, Id: Integer;
begin
  Exe := Lowercase(ExpandConstant('{app}\{#AppExe}'));
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\cimv2');
    Found := Service.ExecQuery('SELECT * FROM Win32_Process WHERE Name = "{#AppExe}"');
    for I := 0 to Found.Count - 1 do
    begin
      Process := Found.ItemIndex(I);
      if VarIsNull(Process.ExecutablePath) or VarIsNull(Process.CommandLine) then Continue;
      Path := Process.ExecutablePath;
      Line := Process.CommandLine;
      Line := Lowercase(Trim(Line));
      Id := Process.ProcessId;
      if (Lowercase(Path) = Exe) and ((Id = UpdatingCopy()) or (Copy(Line, Length(Line) - 3, 4) = ' mcp')) then
      begin
        if Id = UpdatingCopy() then
          Log('Closing the window that started the update')
        else
        begin
          Log('Closing agent copy: ' + Line);
          AnyConnected := True;
        end;
        Process.Terminate(0);
        { Windows releases the file shortly after the program ends. }
        Sleep(500);
      end;
    end;
  except
    Log('Agent copies not checked: ' + GetExceptionMessage);
  end;
end;

{ Before setup looks for programs that use its files. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if UpdatingCopy() <> 0 then Reopen := ExpandConstant('{app}\{#AppExe}');
  CloseAgentCopies();
  Result := '';
end;

{ Not elevated, also after an install for all users. }
procedure OpenAgain(Options: String);
var
  ExitCode: Integer;
begin
  if Reopen = '' then Exit;
  Log('Opening CircuitForge again: ' + Options);
  if not ExecAsOriginalUser(Reopen, Options, ExtractFileDir(Reopen), SW_SHOWNORMAL, ewNoWait, ExitCode) then
    Log('CircuitForge was not opened: ' + SysErrorMessage(ExitCode));
  Reopen := '';
end;

{ After an update that failed, the old version comes back. }
procedure DeinitializeSetup();
begin
  OpenAgain('--gui');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then CloseAgentCopies();
end;

procedure ConfigureClient(Task, DisplayName: String);
var
  ExitCode: Integer;
  MessageText: String;
begin
  if not WizardIsTaskSelected(Task) then Exit;
  if ExecAsOriginalUser(ExpandConstant('{app}\{#AppExe}'), '--configure-mcp ' + Task,
       ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ExitCode) and (ExitCode = 0) then
  begin
    AnyConnected := True;
    Log('Configured CircuitForge MCP for ' + DisplayName);
  end
  else
  begin
    MessageText := 'Could not configure ' + DisplayName + ' (code ' + IntToStr(ExitCode) + '). ' +
      'Check that the client configuration is valid and writable. Retry from Connect agents in CircuitForge.';
    Log(MessageText);
    SuppressibleMsgBox(MessageText, mbError, MB_OK, IDOK);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  I: Integer;
begin
  if CurStep = ssPostInstall then
    for I := 0 to GetArrayLength(AgentIds) - 1 do
      ConfigureClient(AgentIds[I], AgentNames[I]);
  if CurStep = ssDone then
    if AnyConnected then
      OpenAgain('--gui --updated --agents-closed')
    else
      OpenAgain('--gui --updated');
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpReady then FillReadyPage();
  if (CurPageID = wpInstalling) and (UpdatingCopy() <> 0) then
  begin
    WizardForm.PageNameLabel.Caption := 'Updating CircuitForge';
    WizardForm.PageDescriptionLabel.Caption := 'It opens again by itself in a few seconds.';
  end;
  if CurPageID <> wpFinished then Exit;
  if AnyConnected then
    WizardForm.FinishedLabel.Caption :=
      'Restart the agents you connected so that they load CircuitForge.' + #13#10#13#10 +
      WizardForm.FinishedLabel.Caption;
  WizardForm.FinishedLabel.AdjustHeight();
  WizardForm.RunList.Top := WizardForm.FinishedLabel.Top + WizardForm.FinishedLabel.Height + ScaleY(12);
end;

#ifndef SmokeTest
[UninstallDelete]
; Workspace window data: WebView2 profile, its loader, and the browser fallback profile
Type: filesandordirs; Name: "{localappdata}\CircuitForge\WebView2"
Type: files; Name: "{localappdata}\CircuitForge\WebView2Loader*.dll"
Type: filesandordirs; Name: "{localappdata}\CircuitForge\Browser"
; Marks that the introduction was shown
Type: files; Name: "{localappdata}\CircuitForge\welcome-seen"

#endif
