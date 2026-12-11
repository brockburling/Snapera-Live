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
; - Uninstalling checks whether Snapera Create is installed: while it is,
;   nothing the two apps share is touched. When Snapera Live is the last
;   one, it asks once whether to remove their shared look settings too.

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

// The other Snapera app, found by its uninstall entry (its AppId never
// changes). While it's installed, nothing the two share is touched.
const
  OtherApp = 'Snapera Create';
  OtherAppKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8ECD56E5-3FE0-43CB-B127-0B267A6A467B}_is1';

function OtherInstalled: Boolean;
begin
  Result := RegKeyExists(HKLM64, OtherAppKey) or RegKeyExists(HKLM32, OtherAppKey) or RegKeyExists(HKCU, OtherAppKey);
end;

// What the Snapera apps share: their look and the link between them, in
// %APPDATA%\Snapera. Kept while the other app is installed; when this was
// the last one, asked once whether to remove them too ("No" is the
// default). The library (Documents\Snapera) is never removed.
procedure UninstallShared;
var
  Shared: String;
begin
  if OtherInstalled then
  begin
    Log(OtherApp + ' is still installed: what the Snapera apps share is kept.');
    exit;
  end;
  Shared := ExpandConstant('{userappdata}\Snapera');
  if DirExists(Shared) and not UninstallSilent then
    if MsgBox('Snapera Live was the last Snapera app on this PC. Also remove the settings the Snapera apps share (the look you chose)?' + #13#10 + #13#10 +
              'Your avatars, props and scenes in Documents\Snapera are kept either way.',
              mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(Shared, True, True, True);
  // The Snapera folder in Program Files, once it's empty.
  RemoveDir(ExpandConstant('{autopf}\Snapera'));
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usPostUninstall then
    UninstallShared;
end;
