; The installer of Windows. `cargo xtask package` compiles it, with Version, Files (the folder of the
; archive) and Dist.

#define Live "{commonpf64}\DimmGlow\live"

[Setup]
AppId={{03639CB9-FD42-44D8-9DED-6CD4658E7098}
AppName=DimmGlow
AppVersion={#Version}
AppVerName=DimmGlow {#Version}
AppPublisher=DimmGlow contributors
AppPublisherURL=https://github.com/quentingimenez/dimmglow
AppSupportURL=https://github.com/quentingimenez/dimmglow/issues
AppUpdatesURL=https://github.com/quentingimenez/dimmglow/releases
VersionInfoVersion={#Version}
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0
; Some programs run with administrator rights, so only an administrator may change this folder.
PrivilegesRequired=admin
DefaultDirName={commonpf64}\DimmGlow
DisableDirPage=yes
DisableProgramGroupPage=yes
CloseApplications=yes
RestartApplications=no
ChangesEnvironment=yes
WizardStyle=modern
SetupIconFile=dimmglow.ico
UninstallDisplayIcon={app}\dimmglow-ui.exe
Compression=lzma2
SolidCompression=yes
OutputDir={#Dist}
OutputBaseFilename=dimmglow-{#Version}-windows-x86_64-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[CustomMessages]
en.Path=Add the "dimmglow" command to the terminal
fr.Path=Ajouter la commande « dimmglow » au terminal
en.Helper=Open DimmGlow without the question of Windows about administrator rights
fr.Helper=Ouvrir DimmGlow sans que Windows demande les droits administrateur

[Tasks]
Name: "helper"; Description: "{cm:Helper}"
Name: "path"; Description: "{cm:Path}"; Flags: unchecked
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Files}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs
; The copy that starts at login, when there is one, gets the new version too.
Source: "{#Files}\dimmglow-live.exe"; DestDir: "{#Live}"; Flags: ignoreversion onlyifdestfileexists uninsneveruninstall

[Icons]
Name: "{commonprograms}\DimmGlow"; Filename: "{app}\dimmglow-ui.exe"
Name: "{commondesktop}\DimmGlow"; Filename: "{app}\dimmglow-ui.exe"; Tasks: desktop

[Run]
; The task that starts the helper of the window, for the user who installs. The program has its name.
Filename: "{app}\dimmglow-ui.exe"; Parameters: "--allow-helper"; Flags: runhidden; Tasks: helper
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn ""DimmGlow window"" /f"; Flags: runhidden; Tasks: not helper
; An update stops the effect that starts at login. Its task starts the new version.
Filename: "{sys}\schtasks.exe"; Parameters: "/run /tn DimmGlow"; Flags: runhidden; Check: FileExists(ExpandConstant('{#Live}\dimmglow-live.exe'))
Filename: "{app}\dimmglow-ui.exe"; Description: "{cm:LaunchProgram,DimmGlow}"; Flags: postinstall nowait skipifsilent

[UninstallRun]
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn ""DimmGlow window"" /f"; Flags: runhidden; RunOnceId: "helper"
; Also takes away the scheduled task.
Filename: "{app}\dimmglow.exe"; Parameters: "live stop"; Flags: runhidden; RunOnceId: "live"

[UninstallDelete]
Type: filesandordirs; Name: "{#Live}"
Type: dirifempty; Name: "{app}"

[Code]
const
  Environment = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

{ Takes a folder out of a list such as PATH, and leaves the rest as it is. }
function Without(List, Folder: String): String;
var
  At: Integer;
begin
  Result := ';' + List + ';';
  At := Pos(';' + Uppercase(Folder) + ';', Uppercase(Result));
  if At = 0 then
    Result := List
  else begin
    Delete(Result, At, Length(Folder) + 1);
    Result := Copy(Result, 2, Length(Result) - 2);
  end;
end;

procedure SetPath(Add: Boolean);
var
  Before, After: String;
begin
  { Without the old value, nothing can be written back. }
  if not RegQueryStringValue(HKLM64, Environment, 'Path', Before) or (Before = '') then
    exit;
  After := Without(Before, ExpandConstant('{app}'));
  if Add then begin
    if (After <> '') and (After[Length(After)] <> ';') then
      After := After + ';';
    After := After + ExpandConstant('{app}');
  end;
  if After <> Before then
    RegWriteExpandStringValue(HKLM64, Environment, 'Path', After);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    SetPath(WizardIsTaskSelected('path'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    SetPath(False);
end;
