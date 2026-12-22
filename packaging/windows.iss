; Inno Setup script. Build: iscc /DVersion=0.2.0 /DSource=path\to\bridge-browser.exe /DOut=dist windows.iss
#ifndef Version
  #define Version "0.0.0"
#endif
[Setup]
AppId={{6F1C0B7E-2B7A-4C7E-9D7B-B21D5E0C0A11}
AppName=Bridge Browser
AppVersion={#Version}
DefaultDirName={autopf}\Bridge Browser
DefaultGroupName=Bridge Browser
OutputDir={#Out}
OutputBaseFilename=BridgeBrowser-{#Version}-windows-x64-setup
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\bridge-browser.exe
Compression=lzma2
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin

[Files]
Source: "{#Source}"; DestDir: "{app}"; Flags: ignoreversion
; Microsoft Edge WebView2 runtime (the page engine). Bundled, installed only when missing.
Source: "webview2\MicrosoftEdgeWebview2Setup.exe"; DestDir: "{tmp}"; Flags: deleteafterinstall; Check: not WebView2Installed

[Icons]
Name: "{group}\Bridge Browser"; Filename: "{app}\bridge-browser.exe"
Name: "{autodesktop}\Bridge Browser"; Filename: "{app}\bridge-browser.exe"

[Run]
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; StatusMsg: "Installing Microsoft Edge WebView2 Runtime..."; Flags: waituntilterminated; Check: not WebView2Installed
Filename: "{app}\bridge-browser.exe"; Description: "Launch Bridge Browser"; Flags: nowait postinstall skipifsilent

[Code]
function WebView2Installed: Boolean;
var pv: String;
begin
  Result := (RegQueryStringValue(HKLM32, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', pv) or
             RegQueryStringValue(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', pv))
            and (pv <> '') and (pv <> '0.0.0.0');
end;
