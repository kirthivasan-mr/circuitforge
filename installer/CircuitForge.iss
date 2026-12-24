; CircuitForge Windows installer (Inno Setup 6).
; Build: python tests/installer.py   (or: ISCC installer\CircuitForge.iss)
; MCP tasks always target the original Windows user, including all-users installs.

#define AppName "CircuitForge"
#define AppVersion "0.4.3"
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
WizardStyle=modern
UninstallDisplayName={#AppName} {#AppVersion}
UninstallDisplayIcon={app}\{#AppExe}
CloseApplications=yes
InfoBeforeFile=setup-info.txt

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

; Agents found on this computer. Same names as src/agents.rs.
Name: "antigravity"; Description: "Antigravity"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('antigravity')
Name: "claude"; Description: "Claude Desktop"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('claude')
Name: "claudecode"; Description: "Claude Code"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('claudecode')
Name: "codex"; Description: "Codex"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('codex')
Name: "copilot"; Description: "GitHub Copilot in VS Code"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('copilot')
Name: "cursor"; Description: "Cursor"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('cursor')
Name: "gemini"; Description: "Gemini CLI"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('gemini')
Name: "kiro"; Description: "Kiro"; GroupDescription: "Let these coding agents use CircuitForge:"; Check: OfferAgent('kiro')

[Files]
Source: "{#ExeSource}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "..\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\WORKSPACE.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\PHASE2.md"; DestDir: "{app}\docs"; Flags: ignoreversion
; Samples only: never test stores, locks, editor state or exported copies.
Source: "..\samples\Blank\*"; DestDir: "{app}\samples\Blank"; Excludes: "*.lck,*.kicad_prl,.circuitforge"; Flags: recursesubdirs ignoreversion
Source: "..\target\installer-samples\Divider\*"; DestDir: "{app}\samples\Divider"; Excludes: "*.lck,*.kicad_prl,.circuitforge"; Flags: recursesubdirs ignoreversion
Source: "..\target\installer-samples\Probe\*"; DestDir: "{app}\samples\Probe"; Excludes: "*.lck,*.kicad_prl,.circuitforge"; Flags: recursesubdirs ignoreversion
Source: "..\target\installer-samples\TinyTapeout\*"; DestDir: "{app}\samples\TinyTapeout"; Excludes: "*.lck,*.kicad_prl,.circuitforge"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"
Name: "{group}\Workspace guide"; Filename: "{app}\docs\WORKSPACE.md"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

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

#ifdef SmokeTest
procedure InitializeWizard();
var
  Ids: TArrayOfString;
  I: Integer;
begin
  Ids := ['antigravity', 'claude', 'claudecode', 'codex', 'copilot', 'cursor', 'gemini', 'kiro'];
  for I := 0 to GetArrayLength(Ids) - 1 do
    if AgentFound(Ids[I]) then Log('Agent found: ' + Ids[I]);
end;
#endif

{ A silent install connects only the agents named in /TASKS. }
function OfferAgent(Id: String): Boolean;
begin
  if WizardSilent() then
    Result := ExpandConstant('{param:TASKS}') <> ''
  else
    Result := AgentFound(Id);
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
begin
  if CurStep = ssPostInstall then
  begin
    ConfigureClient('antigravity', 'Antigravity');
    ConfigureClient('claude', 'Claude Desktop');
    ConfigureClient('claudecode', 'Claude Code');
    ConfigureClient('codex', 'Codex');
    ConfigureClient('copilot', 'GitHub Copilot in VS Code');
    ConfigureClient('cursor', 'Cursor');
    ConfigureClient('gemini', 'Gemini CLI');
    ConfigureClient('kiro', 'Kiro');
  end;
end;

function KiCadFound(): Boolean;
begin
  Result :=
    FileExists(ExpandConstant('{localappdata}\Programs\KiCad\10.0\bin\kicad-cli.exe')) or
    FileExists(ExpandConstant('{commonpf64}\KiCad\10.0\bin\kicad-cli.exe')) or
    (GetEnv('CIRCUITFORGE_KICAD') <> '');
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpReady) and not KiCadFound() and not WizardSilent() then
    MsgBox('KiCad 10.0 was not found in its standard locations.' + #13#10 + #13#10 +
      'CircuitForge installs and opens, but design checks, layout, 3D and ' +
      'manufacturing output need KiCad 10.0.8 or 10.0.9. Install KiCad from ' +
      'kicad.org, or set CIRCUITFORGE_KICAD to kicad-cli.exe.',
      mbInformation, MB_OK);
end;

#ifndef SmokeTest
[UninstallDelete]
; Workspace window data: WebView2 profile, its loader, and the browser fallback profile
Type: filesandordirs; Name: "{localappdata}\CircuitForge\WebView2"
Type: files; Name: "{localappdata}\CircuitForge\WebView2Loader*.dll"
Type: filesandordirs; Name: "{localappdata}\CircuitForge\Browser"

#endif
