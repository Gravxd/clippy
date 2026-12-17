; Clippy Windows 11 Per-User Installer (no UAC admin prompt required)
#ifndef AppVersion
  #define AppVersion "0.1.12"
#endif

[Setup]
AppId={{8F9E2B6C-5E4A-4A92-A3E1-9C4B5C2F1E01}
AppName=Clippy
AppVersion={#AppVersion}
AppVerName=Clippy {#AppVersion}
AppPublisher=Grav
AppPublisherURL=https://github.com/Gravxd/clippy
AppSupportURL=https://github.com/Gravxd/clippy/issues
AppUpdatesURL=https://github.com/Gravxd/clippy/releases
DefaultDirName={localappdata}\Programs\Clippy
DefaultGroupName=Clippy
DisableWelcomePage=no
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
OutputDir=..\release-out
OutputBaseFilename=Clippy-Setup
SetupIconFile=..\apps\ui\src-tauri\icons\icon.ico
UninstallDisplayIcon={app}\icon.ico
UninstallDisplayName=Clippy
Compression=lzma2/fast
SolidCompression=no
WizardStyle=modern
WizardImageFile=wizard-banner.bmp
WizardSmallImageFile=wizard-small.bmp
WizardImageStretch=yes
WizardResizable=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Messages]
SetupWindowTitle=Install Clippy
WelcomeLabel1=Welcome to Clippy
WelcomeLabel2=Fast, lightweight game clipping for Windows 11 — no admin rights or extra tools required.%n%nHardware-accelerated capture, separate audio tracks, and built-in clip editing will be ready in seconds.%n%nClick Next to choose your shortcuts and install Clippy.
SelectTasksLabel2=Choose how you'd like Clippy to start, then click Install.
FinishedHeadingLabel=Clippy is ready
FinishedLabel=Clippy has been installed and is ready to capture your best moments.%n%nClick Finish to open Clippy.

[Tasks]
Name: "desktopicon"; Description: "Create a Desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "startup"; Description: "Start Clippy automatically when Windows starts"; GroupDescription: "Startup:"

[Files]
Source: "..\release-stage\clippy-ui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\release-stage\clippy-background.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\release-stage\ffmpeg.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\release-stage\icon.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Clippy"; Filename: "{app}\clippy-ui.exe"; IconFilename: "{app}\icon.ico"
Name: "{group}\Uninstall Clippy"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Clippy"; Filename: "{app}\clippy-ui.exe"; IconFilename: "{app}\icon.ico"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Clippy"; ValueData: """{app}\clippy-background.exe"""; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\clippy-background.exe"; Flags: nowait runhidden
Filename: "{app}\clippy-ui.exe"; Description: "Launch Clippy"; Flags: nowait postinstall skipifsilent

[Code]
function InitializeSetup(): Boolean;
var
  ResultCode: Integer;
begin
  // Gracefully close any running Clippy processes before upgrading files
  Exec('taskkill.exe', '/F /IM clippy-ui.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM clippy-background.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ResultCode: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    Exec('taskkill.exe', '/F /IM clippy-ui.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Exec('taskkill.exe', '/F /IM clippy-background.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
end;
