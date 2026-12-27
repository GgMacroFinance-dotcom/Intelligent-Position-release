# 装好、打开、查内核、内核还在跑时升级和卸载。会装到当前用户名下，只在一次性的机器上跑。
param([Parameter(Mandatory)][string]$Installer)
$ErrorActionPreference = "Stop"

$version = (Select-String -Path "$PSScriptRoot/../../pubspec.yaml" -Pattern '^version:\s*([0-9.]+)').Matches[0].Groups[1].Value
$dir = "$env:LOCALAPPDATA\Programs\Intelligent Position"
$data = "$env:LOCALAPPDATA\OpenIP"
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
$setup = Start-Process $Installer -ArgumentList $silent -PassThru -Wait
Assert ($setup.ExitCode -eq 0) "安装程序退出码是 $($setup.ExitCode)"
Assert (Test-Path "$dir\ip_app.exe") "有 App"
Assert (Test-Path "$dir\ip.exe") "有内核"
python "$PSScriptRoot/check_kernel.py" "$dir\ip.exe" $version
Assert ($LASTEXITCODE -eq 0) "内核"

$app = Start-Process "$dir\ip_app.exe" -PassThru
Start-Sleep 15
Assert (-not $app.HasExited) "App 打开 15 秒还在"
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
Write-Output "装、打开、查内核、升级、卸载都对，数据目录还在"
