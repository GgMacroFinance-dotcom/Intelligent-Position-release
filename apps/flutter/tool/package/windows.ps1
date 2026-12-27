# 把 App 和内核打成 Windows 安装程序（docs/ip/desktop.md 第 10 节），没有代码签名。先编好两样：
#
#   cd rust; cargo build --release --locked -p ip-cli
#   cd apps/flutter; flutter build windows --release
#   apps/flutter/tool/package/windows.ps1 -Kernel <ip.exe> -Build <构建号> -Out <输出目录>
param(
  [Parameter(Mandatory)][string]$Kernel,
  [Parameter(Mandatory)][string]$Build,
  [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = "Stop"

$app = Resolve-Path "$PSScriptRoot/../.."
$version = (Select-String -Path "$app/pubspec.yaml" -Pattern '^version:\s*([0-9.]+)').Matches[0].Groups[1].Value
$release = "$app\build\windows\x64\runner\Release"
Copy-Item $Kernel "$release\ip.exe"
if ((& "$release\ip.exe" --version) -ne "ip $version") { throw "内核不是 $version：重新编一遍" }
Copy-Item "$app/../../LICENSE" "$release\LICENSE.txt"
python -X utf8 "$PSScriptRoot/kernel_licenses.py" x86_64-pc-windows-msvc "$release\LICENSES-kernel.txt"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
# VC++ 运行库按微软的可再发行条款随 App 放在同一目录，别人电脑上没装也能打开；内核也用它。
foreach ($dll in "msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll") {
  Copy-Item "$env:WINDIR\System32\$dll" $release
}

$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) { choco install innosetup -y --no-progress | Out-Null }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = Resolve-Path $Out
& $iscc /Qp "/DAppVersion=$version" "/DBuildNumber=$Build" "/DSourceDir=$release" "/DOutputDir=$Out" "$app\windows\installer\ip_app.iss"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Get-ChildItem $Out -Filter *.exe | ForEach-Object {
  "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" | Out-File -Encoding ascii "$($_.FullName).sha256"
}
Get-ChildItem $Out
