; The Snapera Live installer (Inno Setup 6). package.cmd builds it after it
; has put the program folder together:  ISCC /DAppVersion=<version> installer.iss
;
; - Installs to Program Files\Snapera\Snapera Live (other Snapera apps go
;   beside it, in the same Snapera folder and Start menu group).
; - AppId never changes: a newer setup installs over the older version, and
;   Windows lists one "Snapera Live" to uninstall.
; - People's own files aren't here and aren't touched, by installing or by
;   uninstalling: settings are in %APPDATA%\Snapera Live, the library in
;   Documents\Snapera.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
; The put-together program folder (package.ps1 says where it is).
#ifndef SourceDir
  #define SourceDir "..\target\package\stage\Snapera Live"
#endif

[Setup]
AppId={{FC6498DC-D247-4693-A9EF-2BF87D8C4A6C}
AppName=Snapera Live
AppVersion={#AppVersion}
AppVerName=Snapera Live {#AppVersion}
AppPublisher=Snapera
AppPublisherURL=https://brockburling.github.io/Snapera-Live/
AppSupportURL=https://github.com/brockburling/Snapera-Live/issues
AppUpdatesURL=https://brockzilla.itch.io/snaperalive
DefaultDirName={autopf}\Snapera\Snapera Live
DefaultGroupName=Snapera
DisableProgramGroupPage=yes
DisableDirPage=auto
UninstallDisplayIcon={app}\Snapera Live.exe
UninstallDisplayName=Snapera Live
SetupIconFile=..\assets\icon\snapera.ico
WizardStyle=modern
OutputDir=..\dist
OutputBaseFilename=Snapera-Live-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
MinVersion=10.0
; Snapera Live is closed first if it's running (its files are in use).
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Put a Snapera Live icon on the desktop"
Name: "camera"; Description: "Install the Snapera Camera (shows your avatar as a webcam in Discord, Zoom and Teams)"; Check: IsWindows11

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Excludes: ".itch.toml"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{group}\Snapera Live"; Filename: "{app}\Snapera Live.exe"
Name: "{autodesktop}\Snapera Live"; Filename: "{app}\Snapera Live.exe"; Tasks: desktopicon

[Run]
; The same thing the app's own "Install Snapera Camera" button does.
Filename: "{app}\Snapera Live.exe"; Parameters: "--install-camera"; StatusMsg: "Installing the Snapera Camera..."; Tasks: camera; Flags: runhidden waituntilterminated
; Started as the person, not as administrator.
Filename: "{app}\Snapera Live.exe"; Description: "Start Snapera Live"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{app}\Snapera Live.exe"; Parameters: "--uninstall-camera"; RunOnceId: "SnaperaCamera"; Flags: runhidden waituntilterminated

[Code]
// The Snapera Camera is a Windows 11 feature (build 22000 and later).
function IsWindows11: Boolean;
var
  Version: TWindowsVersion;
begin
  GetWindowsVersionEx(Version);
  Result := (Version.Major > 10) or ((Version.Major = 10) and (Version.Build >= 22000));
end;
