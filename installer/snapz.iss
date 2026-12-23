; Builds the single-file Windows installer. Run installer\build.ps1, which passes AppVersion.
#ifndef AppVersion
  #error Run installer\build.ps1 instead of compiling this file directly
#endif

[Setup]
AppId={{C0C448E7-4D86-4520-B242-3375142AAF0F}
AppName=Snapz
AppVersion={#AppVersion}
AppPublisherURL=https://github.com/anplusdre/snapz
AppPublisher=Andre Ramadhan
VersionInfoVersion={#AppVersion}
; Program Files, not the user's folder: the logon task runs elevated, so the exe must not be
; replaceable without admin rights.
DefaultDirName={autopf}\Snapz
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\LICENSE
OutputDir=..\target\installer
OutputBaseFilename=Snapz-{#AppVersion}-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\snapz.exe
; StopSnapz below does this: the watcher has no window for Setup to close
CloseApplications=no
; [InstallDelete] looks in the user's folders on purpose
UsedUserAreasWarning=no

[Files]
Source: "..\target\release\snapz.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\vendor\grail\THIRD_PARTY_NOTICES.md"; DestDir: "{app}\licenses"; DestName: "grail.txt"; Flags: ignoreversion
Source: "..\vendor\grail\assets\fonts\LICENSE-*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "register-task.ps1"; Flags: dontcopy

; What install.ps1 put in the user's folders
[InstallDelete]
Type: files; Name: "{localappdata}\Programs\Snapz\snapz.exe"
Type: dirifempty; Name: "{localappdata}\Programs\Snapz"
Type: files; Name: "{userprograms}\Snapz.lnk"

[Icons]
Name: "{commonprograms}\Snapz"; Filename: "{app}\snapz.exe"; WorkingDir: "{app}"; Comment: "Snapz: PrtSc to snip"

[UninstallRun]
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn Snapz /f"; Flags: runhidden; RunOnceId: "DeleteTask"

[Code]
procedure StopSnapz;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM snapz.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(500); { the exe stays locked until the process is gone }
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopSnapz;
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
begin
  if CurStep <> ssPostInstall then
    exit;
  ExtractTemporaryFile('register-task.ps1');
  if not Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
      ExpandConstant('-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{tmp}\register-task.ps1" -Exe "{app}\snapz.exe"'),
      '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    SuppressibleMsgBox('Snapz was installed, but it could not be set to start at logon.' + #13#10 +
      'You can still start it from the Start menu.', mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    StopSnapz;
end;
