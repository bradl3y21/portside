; Portside Windows installer.
; Build with:
;   & "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\Portside.iss
; The client exe is bundled; engines and the knowledge hub are cloned from the
; private GitHub repositories by install.ps1 after the wizard.

#define AppName "Portside"
#define AppVersion "0.18.0"
#define AppPublisher "Portside contributors"

[Setup]
AppId={{7D4B2E3A-9C1F-4A7E-9B2D-5F6A8C1E3D4B}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={localappdata}\Portside
DefaultGroupName=Portside
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=PortsideSetup
SetupIconFile=..\assets\portside.ico
UninstallDisplayIcon={app}\bin\llm-client.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\LICENSE
ShowLanguageDialog=no
UsePreviousSetupType=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Types]
Name: "full"; Description: "Full installation (client, engines and knowledge hub)"
Name: "client"; Description: "Client only (engines can be added later)"
Name: "custom"; Description: "Custom installation"; Flags: iscustom

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional icons:"
Name: "startermodel"; Description: "Download a starter model (Qwen2.5-Coder 3B, ~2 GB)"; GroupDescription: "Starter content:"

[Components]
Name: "client"; Description: "Portside client (required)"; Types: full client custom; Flags: fixed
Name: "engine_llama"; Description: "llama.cpp MoE-Tier engine - prebuilt CUDA/CPU (source fallback)"; Types: full
Name: "engine_edge0"; Description: "Edge0/Strata engine - clone and build with CUDA when available"; Types: full
Name: "knowledge"; Description: "Knowledge-hub tooling and license audit (no packs published)"; Types: full
Name: "knowledge_packs"; Description: "Starter documentation packs - build the DevDocs core set locally (~100 MB download)"; Types: full

[Files]
Source: "..\target\release\llm-client.exe"; DestDir: "{app}\payload\target\release"; Flags: ignoreversion
Source: "..\install.ps1"; DestDir: "{app}\payload"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\PUBLISHING.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\PACK-LICENSES.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\SCREENSHOTS.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\screenshots\*.png"; DestDir: "{app}\docs\screenshots"; Flags: ignoreversion

[Icons]
Name: "{group}\Portside"; Filename: "{sys}\wscript.exe"; Parameters: """{app}\Portside.vbs"""; WorkingDir: "{app}"; IconFilename: "{app}\bin\llm-client.exe"
Name: "{autodesktop}\Portside"; Filename: "{sys}\wscript.exe"; Parameters: """{app}\Portside.vbs"""; WorkingDir: "{app}"; IconFilename: "{app}\bin\llm-client.exe"; Tasks: desktopicon

[UninstallDelete]
; Files created by install.ps1 after the wizard, not tracked by Inno's log.
Type: filesandordirs; Name: "{app}\bin"
Type: filesandordirs; Name: "{app}\engines"
Type: filesandordirs; Name: "{app}\knowledge-hub"
Type: filesandordirs; Name: "{app}\src"
Type: filesandordirs; Name: "{app}\payload"
Type: filesandordirs; Name: "{app}\docs"
Type: files; Name: "{app}\Portside.vbs"
Type: files; Name: "{app}\portside.cmd"
Type: files; Name: "{app}\uninstall.ps1"

[Code]
function GhReady(): Boolean;
var
  ResultCode: Integer;
begin
  Result := Exec('cmd.exe', '/c gh auth status >nul 2>nul', '', SW_HIDE,
    ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
end;

function RepoAccessReady(): Boolean;
var
  ResultCode: Integer;
begin
  Result := GhReady();
  if not Result then
    Result := Exec('cmd.exe',
      '/c set GCM_INTERACTIVE=Never&& git -c credential.interactive=false ls-remote --exit-code https://github.com/bradl3y21/portside-knowledge-hub.git HEAD >nul 2>&1',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
  if not Result then
    Result := Exec('powershell.exe',
      '-NoProfile -ExecutionPolicy Bypass -Command "try { $r = Invoke-WebRequest -UseBasicParsing -Method Head https://github.com/bradl3y21/portside-knowledge-hub/archive/refs/heads/main.zip; if ($r.StatusCode -eq 200) { exit 0 } else { exit 1 } } catch { exit 1 }"',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
end;

function CommandExists(const Name: String): Boolean;
var
  ResultCode: Integer;
begin
  Result := Exec('cmd.exe', '/c where ' + Name + ' >nul 2>nul', '', SW_HIDE,
    ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
end;

function VsInstalled(): Boolean;
begin
  Result :=
    DirExists(ExpandConstant('{pf}\Microsoft Visual Studio\2022\Community')) or
    DirExists(ExpandConstant('{pf}\Microsoft Visual Studio\2022\Professional')) or
    DirExists(ExpandConstant('{pf}\Microsoft Visual Studio\2022\Enterprise')) or
    DirExists(ExpandConstant('{pf}\Microsoft Visual Studio\2022\BuildTools')) or
    DirExists(ExpandConstant('{pf}\Microsoft Visual Studio\18\Community')) or
    DirExists(ExpandConstant('{pf}\Microsoft Visual Studio\18\Professional')) or
    DirExists(ExpandConstant('{pf}\Microsoft Visual Studio\18\Enterprise')) or
    DirExists(ExpandConstant('{pf}\Microsoft Visual Studio\18\BuildTools'));
end;

function LlamaToolchainReady(): Boolean;
begin
  Result := CommandExists('cmake') and CommandExists('ninja') and VsInstalled();
end;

function CudaReady(): Boolean;
var
  Base: String;
begin
  Base := ExpandConstant('{pf}\NVIDIA GPU Computing Toolkit\CUDA');
  Result :=
    (GetEnv('CUDA_PATH') <> '') or
    DirExists(GetEnv('USERPROFILE') + '\llama.cpp\cuda\toolkit13') or
    DirExists(Base + '\v13.0') or
    DirExists(Base + '\v13.1') or
    DirExists(Base + '\v13.2') or
    DirExists(Base + '\v13.3') or
    DirExists(Base + '\v13.4') or
    DirExists(Base + '\v13.5');
end;

function Edge0ToolchainReady(): Boolean;
begin
  Result := CommandExists('cmake') and CommandExists('ninja') and VsInstalled() and
    CudaReady() and (CommandExists('uv') or CommandExists('python'));
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = wpSelectComponents then
  begin
    if (WizardIsComponentSelected('engine_llama') or
        WizardIsComponentSelected('engine_edge0') or
        WizardIsComponentSelected('knowledge') or
        WizardIsComponentSelected('knowledge_packs')) and (not RepoAccessReady()) then
    begin
      if MsgBox('The optional engines and knowledge hub are downloaded from GitHub.' + #13#10#13#10 +
        'Git was not found, and GitHub CLI (gh) is not installed or signed in. Install Git, or install gh from https://cli.github.com/ and run "gh auth login", then click Next again.' + #13#10#13#10 +
        'Continue with the client only?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        WizardSelectComponents('client')
      else
        Result := False;
    end;

  end;
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo,
  MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
var
  Notes: String;
begin
  Result := MemoDirInfo + NewLine + NewLine + MemoComponentsInfo;
  Notes := '';
  if WizardIsComponentSelected('engine_llama') then
    Notes := Notes + 'llama.cpp MoE-Tier: download the prebuilt engine (CUDA when an NVIDIA GPU is present, otherwise CPU). If the download fails, build from source when the toolchain is available.' + NewLine;
  if WizardIsComponentSelected('engine_edge0') then
  begin
    if Edge0ToolchainReady() then
      Notes := Notes + 'Edge0/Strata: clone and build with CUDA. This can take a while.' + NewLine
    else
      Notes := Notes + 'Edge0/Strata: clone the source. CUDA 13 and the C++/Python toolchain were not all found; see engines\edge0-strata\edge0-strata\EDGE0.md.' + NewLine;
  end;
  if WizardIsComponentSelected('knowledge') then
    Notes := Notes + 'Knowledge hub: clone the importers and run the license audit. No packs are published.' + NewLine;
  if WizardIsComponentSelected('knowledge_packs') then
    Notes := Notes + 'Starter packs: build the DevDocs core set locally (~100 MB download). Restricted packs are not imported.' + NewLine;
  if WizardIsTaskSelected('startermodel') then
    Notes := Notes + 'Starter model: download Qwen2.5-Coder 3B (~2 GB) after the client install.' + NewLine;
  if Notes <> '' then
    Result := Result + NewLine + 'Optional setup:' + NewLine + Notes;
  if MemoTasksInfo <> '' then
    Result := Result + NewLine + MemoTasksInfo;
end;

function EnginesArg(): String;
begin
  if WizardIsComponentSelected('engine_llama') and WizardIsComponentSelected('engine_edge0') then
    Result := 'all'
  else if WizardIsComponentSelected('engine_llama') then
    Result := 'llama'
  else if WizardIsComponentSelected('engine_edge0') then
    Result := 'edge0'
  else
    Result := 'none';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Params: String;
  ResultCode: Integer;
begin
  if CurStep <> ssPostInstall then
    exit;

  Params := '-NoProfile -ExecutionPolicy Bypass -File "' +
    ExpandConstant('{app}\payload\install.ps1') + '" -Prefix "' +
    ExpandConstant('{app}') + '" -ClientSource "' +
    ExpandConstant('{app}\payload') + '" -SkipBuild -NoRegistry -NoShortcut -Engines ' +
    EnginesArg();

  if WizardIsComponentSelected('engine_llama') and LlamaToolchainReady() then
    Params := Params + ' -BuildEngines';
  if WizardIsComponentSelected('engine_edge0') and Edge0ToolchainReady() then
    Params := Params + ' -BuildEdge0';
  if WizardIsComponentSelected('knowledge') or WizardIsComponentSelected('knowledge_packs') then
    Params := Params + ' -KnowledgeHub';
  if WizardIsComponentSelected('knowledge_packs') then
    Params := Params + ' -BuildPacks';
  if WizardIsTaskSelected('startermodel') then
    Params := Params + ' -StarterModel';

  if not Exec('powershell.exe', Params, '', SW_SHOW, ewWaitUntilTerminated, ResultCode) then
    MsgBox('Could not run the Portside setup helper.', mbError, MB_OK)
  else if ResultCode <> 0 then
    MsgBox('Portside is installed, but optional setup failed with exit code ' +
      IntToStr(ResultCode) + '.' + #13#10 +
      'Run the setup helper from the Start Menu shortcut or see PUBLISHING.md.',
      mbError, MB_OK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if UninstallSilent then
      exit;
    if MsgBox('Also delete your Portside settings, chats and local knowledge packs?' + #13#10#13#10 +
      'They live in %LOCALAPPDATA%\llm-client. Choose No to keep your data.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(ExpandConstant('{localappdata}\llm-client'), True, True, True);
  end;
end;
