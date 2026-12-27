; Windows 安装程序（Inno Setup 6）。CI 里这样调用（见 .github/workflows/flutter.yml）：
;   iscc /DAppVersion=0.8.0 /DBuildNumber=123 /DSourceDir=<Release 目录> /DOutputDir=<输出目录> ip_app.iss
; 0.8.0 先发未签名的安装包（维护者 2026-12-02 定），安装时 SmartScreen 会提示，点“更多信息 → 仍要运行”。
; 带内核的包（desktop-package.yml）里，SourceDir 还有内核 ip.exe，和 ip_app.exe 放在同一个目录（docs/ip/desktop.md 4.1）。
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
; Release 目录里是 ip_app.exe、内核 ip.exe（带内核的包）、Flutter 引擎、插件 dll、data\，CI 已把 VC++ 运行库（msvcp140 等）拷进去。
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Intelligent Position"; Filename: "{app}\ip_app.exe"
Name: "{autodesktop}\Intelligent Position"; Filename: "{app}\ip_app.exe"; Tasks: desktopicon

[Registry]
; App 里打开“开机启动”时写的值（lib/src/desktop/autostart.dart）；安装时不建，卸载时删掉。
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "intelligent-position"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\ip_app.exe"; Description: "{cm:LaunchProgram,Intelligent Position}"; Flags: nowait postinstall skipifsilent

[Code]
{ 内核是 App 的子进程。App 退出或崩溃以后，它最多还要 60 秒做完手上的一轮才退（docs/ip/desktop.md 4.1），
  这时 ip.exe 被占用，换不掉也删不掉。所以升级、卸载前先等它；AppMutex 只管得到 App 自己。 }

function KernelRunning(): Boolean;
var
  Path: String;
  Stream: TFileStream;
begin
  Result := False;
  Path := ExpandConstant('{app}\ip.exe');
  if not FileExists(Path) then
    Exit;
  { 正在运行的程序不能用写方式打开。 }
  try
    Stream := TFileStream.Create(Path, fmOpenReadWrite);
    Stream.Free;
  except
    Result := True;
  end;
end;

{ 等内核退出：每 10 秒问一次要不要接着等，静默安装、卸载时不问，最多 70 秒。 }
function WaitForKernel(Silent: Boolean): Boolean;
var
  Tick, Round: Integer;
begin
  Result := False;
  for Round := 1 to 7 do begin
    for Tick := 1 to 20 do begin
      if not KernelRunning() then begin
        Result := True;
        Exit;
      end;
      Sleep(500);
    end;
    if not Silent then
      if MsgBox('后台的内核还在收尾，最多要一分钟。点“重试”接着等。' + #13#10#13#10 +
        'The local kernel is still finishing its work, which can take up to a minute. Click Retry to keep waiting.',
        mbInformation, MB_RETRYCANCEL) = IDCANCEL then
        Exit;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if WaitForKernel(WizardSilent()) then
    Result := ''
  else
    Result := '内核还在运行，没有安装。退出 Intelligent Position 后再试。' + #13#10 +
      'The local kernel is still running. Quit Intelligent Position and try again.';
end;

function InitializeUninstall(): Boolean;
begin
  Result := WaitForKernel(UninstallSilent());
end;

{ 数据目录默认留着，告诉用户在哪（docs/ip/desktop.md 第 10 节）。 }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Home: String;
begin
  Home := ExpandConstant('{localappdata}\OpenIP');
  if (CurUninstallStep = usPostUninstall) and DirExists(Home) and not UninstallSilent() then
    MsgBox('你的数据还留着，不要了可以自己删：' + #13#10 + 'Your data is kept in:' + #13#10#13#10 + Home,
      mbInformation, MB_OK);
end;
