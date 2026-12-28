; Windows 安装程序（Inno Setup 6）。CI 里这样调用（见 .github/workflows/flutter.yml）：
;   iscc /DAppVersion=0.8.0 /DBuildNumber=123 /DSourceDir=<Release 目录> /DOutputDir=<输出目录> ip_app.iss
; 0.8.0 先发未签名的安装包（维护者 2026-12-02 定），安装时 SmartScreen 会提示，点“更多信息 → 仍要运行”。
; 默认装给当前用户（不用管理员），装到 %LOCALAPPDATA%\Programs；安装时也可以选装给所有用户。

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef BuildNumber
  #define BuildNumber "0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\build\windows\x64\runner\Release"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\build\windows\installer"
#endif

[Setup]
; AppId 定下来就不要改：升级、卸载都靠它认出是同一个 App。
AppId={{6F1C2B7E-4A3D-4C59-9E2B-8D1F0A6C3E51}
AppName=Intelligent Position
AppVersion={#AppVersion}
AppVerName=Intelligent Position {#AppVersion}
VersionInfoVersion={#AppVersion}.{#BuildNumber}
AppPublisher=Intelligent Position
AppPublisherURL=https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release
AppSupportURL=https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues
DefaultDirName={autopf}\Intelligent Position
DefaultGroupName=Intelligent Position
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; App 自己用这个互斥量保证只开一个（windows/runner/main.cpp）；安装、卸载时 App 开着就提示先关掉。
AppMutex=IntelligentPosition.IpApp
CloseApplications=yes
SetupIconFile=..\runner\resources\app_icon.ico
UninstallDisplayIcon={app}\ip_app.exe
OutputDir={#OutputDir}
OutputBaseFilename=IntelligentPosition-Setup-{#AppVersion}-{#BuildNumber}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; Release 目录里是 ip_app.exe、Flutter 引擎、插件 dll、data\，CI 已把 VC++ 运行库（msvcp140 等）拷进去。
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Intelligent Position"; Filename: "{app}\ip_app.exe"
Name: "{autodesktop}\Intelligent Position"; Filename: "{app}\ip_app.exe"; Tasks: desktopicon

[Registry]
; App 里打开“开机启动”时写的值（lib/src/desktop/autostart.dart）；安装时不建，卸载时删掉。
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "intelligent-position"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\ip_app.exe"; Description: "{cm:LaunchProgram,Intelligent Position}"; Flags: nowait postinstall skipifsilent
