[Setup]
AppId={{BF3D1D92-3256-4E36-B542-AFEA3C89A447}
AppName=Vesper
AppVersion={#VesperVersion}
AppPublisher=cnxiaoy
DefaultDirName={localappdata}\Programs\Vesper
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.17763
OutputDir={#VesperOutput}
OutputBaseFilename=Vesper-Setup-{#VesperVersion}-x64
SetupIconFile={#VesperPayload}\vesper.ico
UninstallDisplayIcon={app}\Vesper.exe
VersionInfoVersion={#VesperVersion}
VersionInfoProductName=Vesper
VersionInfoDescription=Vesper Setup
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"

[CustomMessages]
english.LaunchVesper=Launch Vesper
chinesesimplified.LaunchVesper=打开 Vesper
english.WebView2Error=Vesper needs Microsoft Edge WebView2 Runtime. Check your internet connection and try Setup again.
chinesesimplified.WebView2Error=Vesper 需要 Microsoft Edge WebView2 Runtime。请检查网络连接，再运行安装程序。

[Files]
Source: "{#VesperPayload}\Vesper.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#VesperPayload}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#VesperPayload}\vesper.installed"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#VesperPayload}\LICENSE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#VesperPayload}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion
#if FileExists(VesperPayload + "\plugin-runtime\vesper-python-guest.exe")
Source: "{#VesperPayload}\plugin-runtime\*"; DestDir: "{app}\plugin-runtime"; Flags: ignoreversion recursesubdirs
#endif
Source: "{#VesperPayload}\MicrosoftEdgeWebview2Setup.exe"; Flags: dontcopy

[Icons]
Name: "{autoprograms}\Vesper"; Filename: "{app}\Vesper.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\Vesper.exe"; Description: "{cm:LaunchVesper}"; Flags: postinstall nowait skipifsilent

[Code]
const
  WebView2Key = 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  Bootstrapper = 'MicrosoftEdgeWebview2Setup.exe';

function HasWebView2Version(RootKey: Integer): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(RootKey, WebView2Key, 'pv', Version) and
    (Version <> '') and (Version <> '0.0.0.0');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExitCode: Integer;
begin
  Result := '';
  if HasWebView2Version(HKLM32) or HasWebView2Version(HKCU) then
  begin
    Log('WebView2 Runtime already available');
    Exit;
  end;

  ExtractTemporaryFile(Bootstrapper);
  if Exec(ExpandConstant('{tmp}\') + Bootstrapper, '/silent /install', '',
    SW_HIDE, ewWaitUntilTerminated, ExitCode) then
    Log(Format('WebView2 bootstrapper exited with %d', [ExitCode]))
  else
    Log(Format('Could not start the WebView2 bootstrapper, error %d', [ExitCode]));

  if not (HasWebView2Version(HKLM32) or HasWebView2Version(HKCU)) then
  begin
    NeedsRestart := ExitCode = 3010;
    Result := CustomMessage('WebView2Error');
  end;
end;
