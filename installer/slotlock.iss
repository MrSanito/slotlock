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
Name: "desktopicon"; Description: "Create a &desktop shortcut for SlotLock Settings"; GroupDescription: "Additional options:"; Flags: unchecked

[Files]
Source: "..\daemon\target\release\{#MyAppDaemonExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\ui\src-tauri\target\release\{#MyAppUiExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\SlotLock Settings"; Filename: "{app}\{#MyAppUiExe}"
Name: "{group}\SlotLock Daemon (Tray)"; Filename: "{app}\{#MyAppDaemonExe}"; Parameters: "--tray"
Name: "{group}\Uninstall SlotLock"; Filename: "{uninstallexe}"
Name: "{autodesktop}\SlotLock Settings"; Filename: "{app}\{#MyAppUiExe}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "SlotLock"; ValueData: """{app}\{#MyAppDaemonExe}"" --tray"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#MyAppDaemonExe}"; Parameters: "--tray"; Description: "Launch SlotLock in system tray"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "taskkill"; Parameters: "/IM {#MyAppDaemonExe} /F"; Flags: runhidden; RunOnceId: "KillDaemon"
Filename: "taskkill"; Parameters: "/IM {#MyAppUiExe} /F"; Flags: runhidden; RunOnceId: "KillUi"
