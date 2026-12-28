# 装好、打开、查内核、内核还在跑时升级和卸载。会装到当前用户名下，只在一次性的机器上跑。
# 给了 -Other（ToB 的 App 的安装程序）时先装它并让它开着：两个要能同时装、同时开，卸掉桌面版不影响它（docs/ip/desktop.md 4.5）。
param([Parameter(Mandatory)][string]$Installer, [string]$Other)
$ErrorActionPreference = "Stop"

. "$PSScriptRoot/product.ps1"
$version = $product.IP_VERSION
$name = $product.IP_FILE_NAME
$dir = "$env:LOCALAPPDATA\Programs\$name"
$data = "$env:LOCALAPPDATA\$name"
$uninstall = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall"
$otherDir = "$env:LOCALAPPDATA\Programs\Intelligent Position"
$otherKey = "$uninstall\{6F1C2B7E-4A3D-4C59-9E2B-8D1F0A6C3E51}_is1"
$silent = "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"

function Assert([bool]$Ok, [string]$What) {
  if (-not $Ok) { throw "不对：$What" }
}

# 内核占着自己的文件时跑一个安装或卸载程序，8 秒后内核才退：它要等到内核退了再动手，并且成功。
function Invoke-WhileKernelRuns([string]$Program, [string[]]$Arguments) {
  $kernel = Start-Process "$dir\ip.exe" -ArgumentList "serve", "--addr", "127.0.0.1:0" -PassThru -WindowStyle Hidden
  Start-Sleep 2
  Assert (-not $kernel.HasExited) "内核在跑"
  $process = Start-Process $Program -ArgumentList $Arguments -PassThru
  Start-Sleep 8
  Assert (-not $kernel.HasExited) "没有强行结束内核"
  Assert (-not $process.HasExited) "$Program 在等内核退出"
  Stop-Process -Id $kernel.Id -Force
  Assert ($process.WaitForExit(90000)) "$Program 90 秒内做完"
  Assert ($process.ExitCode -eq 0) "$Program 退出码是 $($process.ExitCode)"
}

Assert (-not (Test-Path $dir)) "原来没装"
if ($Other) {
  Assert (-not (Test-Path $otherDir)) "原来没装 ToB 的 App"
  $setup = Start-Process $Other -ArgumentList $silent -PassThru -Wait
  Assert ($setup.ExitCode -eq 0) "ToB 的安装程序退出码是 $($setup.ExitCode)"
  $otherApp = Start-Process "$otherDir\ip_app.exe" -PassThru
  Start-Sleep 5
}
$setup = Start-Process $Installer -ArgumentList $silent -PassThru -Wait
Assert ($setup.ExitCode -eq 0) "安装程序退出码是 $($setup.ExitCode)"
Assert (Test-Path "$dir\$name.exe") "有 App"
Assert (-not (Test-Path "$dir\ip_app.exe")) "没有多带一份改名前的 App"
Assert ((Get-Item "$dir\$name.exe").VersionInfo.FileDescription -eq $product.IP_NAME) "程序上写的名字"
$entry = Get-ItemProperty "$uninstall\{$($product.IP_WINDOWS_APP_GUID)}_is1"
Assert ($entry.DisplayName -like "$($product.IP_NAME)*") "“应用”列表里的名字是 $($entry.DisplayName)"
Assert (Test-Path "$dir\ip.exe") "有内核"
python "$PSScriptRoot/check_kernel.py" "$dir\ip.exe" $version
Assert ($LASTEXITCODE -eq 0) "内核"

$app = Start-Process "$dir\$name.exe" -PassThru
Start-Sleep 15
Assert (-not $app.HasExited) "App 打开 15 秒还在"
if ($Other) { Assert (-not $otherApp.HasExited) "ToB 的 App 同时开着" }
Stop-Process -Id $app.Id -Force
$app.WaitForExit()

New-Item -ItemType Directory -Force $data | Out-Null
"keep" | Out-File "$data\marker"

Invoke-WhileKernelRuns $Installer $silent
Assert (Test-Path "$dir\ip.exe") "升级后内核还在"
Invoke-WhileKernelRuns "$dir\unins000.exe" $silent
# 卸载程序把自己拷到临时目录再删，原来那个进程退出后还要一小会儿才删完。
for ($i = 0; $i -lt 30 -and (Test-Path $dir); $i++) { Start-Sleep 1 }
Assert (-not (Test-Path $dir)) "安装目录删干净了"
Assert (Test-Path "$data\marker") "数据目录还在"
if ($Other) {
  Assert (-not $otherApp.HasExited) "卸了桌面版，ToB 的 App 还开着"
  Assert ((Test-Path "$otherDir\ip_app.exe") -and (Test-Path $otherKey)) "ToB 的 App 还装着"
  Stop-Process -Id $otherApp.Id -Force
  Write-Output "和 ToB 的 App 同时装、同时开，互不影响"
}
Write-Output "装、打开、查内核、升级、卸载都对，数据目录还在"
