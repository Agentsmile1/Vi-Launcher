; Vi Launcher setup (Inno Setup 6). Build with installer\Publish-Release.ps1.

#define MyAppName "Vi Launcher"
#define MyAppExeName "ViLauncher.exe"
#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif

[Setup]
AppId={{8F3C2B71-5D64-4A9E-9C1B-2E7A4D6F8B03}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppName}
AppPublisherURL=https://github.com/Agentsmile1/Vi-Launcher
AppSupportURL=https://github.com/Agentsmile1/Vi-Launcher
AppUpdatesURL=https://github.com/Agentsmile1/Vi-Launcher/releases
DefaultDirName={autopf}\Vi Launcher
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=ViLauncher-{#MyAppVersion}-setup
SetupIconFile=..\Assets\app.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
VersionInfoVersion={#MyAppVersion}.0
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}
VersionInfoDescription={#MyAppName} setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
CloseApplications=force
RestartApplications=no
AllowNoIcons=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\publish\ViLauncher.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\publish\Data\runners.json"; DestDir: "{app}\Data"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#MyAppExeName}"; Parameters: "/updated={#MyAppVersion}"; Flags: nowait runasoriginaluser; Check: WizardSilent

[Code]
{ The old Windows Installer package, if one is still installed, so it does not stay behind
  next to the setup.exe install and later remove shared files when it is uninstalled. }
function OldMsiProductCode: String;
var
  Names: TArrayOfString;
  I: Integer;
  Name, Display, Uninstall: String;
begin
  Result := '';
  if not RegGetSubkeyNames(HKLM64, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall', Names) then
    exit;

  for I := 0 to GetArrayLength(Names) - 1 do
  begin
    Name := Names[I];
    if RegQueryStringValue(HKLM64, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\' + Name, 'DisplayName', Display)
       and (CompareText(Trim(Display), '{#MyAppName}') = 0)
       and RegQueryStringValue(HKLM64, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\' + Name, 'UninstallString', Uninstall)
       and (Pos('msiexec', Lowercase(Uninstall)) > 0) then
    begin
      Result := Trim(Name);
      exit;
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: String;
  ResultCode: Integer;
begin
  { The launcher holds its own exe open while it runs, so close it before replacing files. }
  Exec('taskkill.exe', '/F /IM {#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);

  Code := OldMsiProductCode;
  if Code <> '' then
    Exec('msiexec.exe', '/x ' + Code + ' /qn /norestart', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);

  Result := '';
end;
