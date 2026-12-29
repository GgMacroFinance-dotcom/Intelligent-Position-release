# 读 product/personal.env，放进 $product。windows.ps1、test_windows.ps1 用。
$product = @{}
foreach ($line in Get-Content -Encoding utf8 "$PSScriptRoot/../../product/personal.env") {
  if ($line -match '^(IP_[A-Z_]+)="([^"]+)"$') { $product[$Matches[1]] = $Matches[2] }
}
