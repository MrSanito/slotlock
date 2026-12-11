; SlotLock App Inno Setup Script (Per-user install, no admin required)

#define MyAppName "SlotLock"
#define MyAppVersion "0.9.0"
#define MyAppPublisher "Vishal"
#define MyAppDaemonExe "slotlock.exe"
#define MyAppUiExe "slotlock-ui.exe"

[Setup]
AppId={{8D6B4A2E-1C5E-4F3A-9C3B-6D2C1A5F9E01}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\SlotLock
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=Output
OutputBaseFilename=SlotLock-Setup-{#MyAppVersion}
SetupIconFile=..\ui\src-tauri\icons\icon.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\{#MyAppUiExe}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "autostart"; Description: "Start SlotLock automatically at Windows logon"; GroupDescription: "Additional options:"
Name: "desktopicon"; Description: "Create a &desktop shortcut for SlotLock"; GroupDescription: "Additional options:"; Flags: unchecked

[Files]
Source: "..\daemon\target\release\{#MyAppDaemonExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\ui\src-tauri\target\release\{#MyAppUiExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\process-names.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\extension\*"; DestDir: "{app}\extension"; Flags: ignoreversion recursesubdirs createallsubdirs; Excludes: "native-host\*"

[Icons]
Name: "{group}\SlotLock"; Filename: "{app}\{#MyAppUiExe}"
Name: "{group}\SlotLock Tray"; Filename: "{app}\{#MyAppDaemonExe}"; Parameters: "--tray"
Name: "{group}\Uninstall SlotLock"; Filename: "{uninstallexe}"
Name: "{autodesktop}\SlotLock"; Filename: "{app}\{#MyAppUiExe}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "SlotLock"; ValueData: """{app}\{#MyAppDaemonExe}"" --tray"; Flags: uninsdeletevalue; Tasks: autostart
Root: HKCU; Subkey: "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.slotlock.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.slotlock.daemon.json"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Google\Chrome\NativeMessagingHosts\com.slotlock.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.slotlock.daemon.json"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Edge\NativeMessagingHosts\com.slotlock.daemon"; ValueType: string; ValueName: ""; ValueData: "{app}\com.slotlock.daemon.json"; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#MyAppUiExe}"; Description: "Launch SlotLock"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "taskkill"; Parameters: "/IM {#MyAppDaemonExe} /F"; Flags: runhidden; RunOnceId: "KillDaemon"
Filename: "taskkill"; Parameters: "/IM {#MyAppUiExe} /F"; Flags: runhidden; RunOnceId: "KillUi"

[UninstallDelete]
Type: files; Name: "{app}\com.slotlock.daemon.json"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Result := '';
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#MyAppUiExe} /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#MyAppDaemonExe} /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(250);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  DaemonPath: string;
  EscapedPath: string;
  ManifestPath: string;
  ManifestJson: string;
begin
  if CurStep = ssPostInstall then
  begin
    DaemonPath := ExpandConstant('{app}\{#MyAppDaemonExe}');
    EscapedPath := DaemonPath;
    StringChangeEx(EscapedPath, '\', '\\', True);
    ManifestPath := ExpandConstant('{app}\com.slotlock.daemon.json');
    ManifestJson :=
      '{' + #13#10 +
      '  "name": "com.slotlock.daemon",' + #13#10 +
      '  "description": "SlotLock desktop focus daemon native messaging bridge",' + #13#10 +
      '  "path": "' + EscapedPath + '",' + #13#10 +
      '  "type": "stdio",' + #13#10 +
      '  "allowed_origins": [' + #13#10 +
      '    "chrome-extension://cnebfidfcifojoklkcfikhdpdenefchl/"' + #13#10 +
      '  ]' + #13#10 +
      '}' + #13#10;
    SaveStringToFile(ManifestPath, ManifestJson, False);
  end;
end;
