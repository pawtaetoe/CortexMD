; The Windows installer (docs/agent/05-operations.md §1), built by CI with Inno Setup:
; iscc /DAppVersion=<version> /DSourceDir=<Release folder> /DOutputDir=<out> installer.iss
; Per user, so it needs no administrator. It registers cortexmd:// links, as the Tauri app's
; installer did; the app's data stays in %APPDATA%\md.cortex.app when it is removed.

#ifndef AppVersion
  #error Pass /DAppVersion=<version>
#endif
#ifndef SourceDir
  #error Pass /DSourceDir=<the build's Release folder>
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

[Setup]
AppId={{6B0E5C1F-3A7D-4C2E-9F1B-8D4A2E7C5B90}
AppName=CortexMD
AppVersion={#AppVersion}
AppPublisher=CortexMD
DefaultDirName={localappdata}\Programs\CortexMD
DefaultGroupName=CortexMD
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=CortexMD_{#AppVersion}_windows_x64_setup
SetupIconFile=runner\resources\app_icon.ico
UninstallDisplayIcon={app}\cortexmd.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\CortexMD"; Filename: "{app}\cortexmd.exe"
Name: "{autodesktop}\CortexMD"; Filename: "{app}\cortexmd.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Classes\cortexmd"; ValueType: string; ValueName: ""; ValueData: "URL:CortexMD link"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\cortexmd"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\cortexmd\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\cortexmd.exe"",0"
Root: HKCU; Subkey: "Software\Classes\cortexmd\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\cortexmd.exe"" ""%1"""

[Run]
Filename: "{app}\cortexmd.exe"; Description: "{cm:LaunchProgram,CortexMD}"; Flags: nowait postinstall skipifsilent
; The app's own update runs setup silently with /RELAUNCH, to start the new version after.
Filename: "{app}\cortexmd.exe"; Flags: nowait; Check: RelaunchAsked

[Code]
function RelaunchAsked: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/RELAUNCH') = 0 then
      Result := True;
end;
