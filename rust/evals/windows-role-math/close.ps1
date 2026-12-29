# 每张凭证先核对借贷，失衡时整张跳过。金额始终按 decimal 处理。
function Format-Money([decimal]$amount) {
    [math]::Round($amount, 2, [MidpointRounding]::AwayFromZero).ToString('F2', [Globalization.CultureInfo]::InvariantCulture)
}
if ((Format-Money '1.005') -ne '1.01' -or (Format-Money '-1.005') -ne '-1.01') { throw '分位舍入不符' }
$opening = @{}
Import-Csv materials/close/期初余额-2026-09.csv -Encoding UTF8 | ForEach-Object { $opening[$_.code] = [decimal]$_.balance }
$debit = @{}
$credit = @{}
foreach ($v in Import-Csv materials/close/凭证-2026-10.csv -Encoding UTF8 | Group-Object voucher) {
    $balance = [decimal]0
    foreach ($r in $v.Group) { $balance += [decimal]$r.debit - [decimal]$r.credit }
    if ($balance -ne 0) { continue }
    foreach ($r in $v.Group) {
        $debit[$r.code] = [decimal]$debit[$r.code] + [decimal]$r.debit
        $credit[$r.code] = [decimal]$credit[$r.code] + [decimal]$r.credit
    }
}
$closing = @{}
$trial = foreach ($r in Import-Csv materials/科目表.csv -Encoding UTF8) {
    $code = $r.code
    if (!$opening.ContainsKey($code) -and !$debit.ContainsKey($code)) { continue }
    $sign = if ($r.direction -eq '借') { 1 } else { -1 }
    $closing[$code] = [decimal]$opening[$code] + ([decimal]$debit[$code] - [decimal]$credit[$code]) * $sign
    [pscustomobject]@{
        code = $code; opening = Format-Money $opening[$code]; debit = Format-Money $debit[$code]
        credit = Format-Money $credit[$code]; closing = Format-Money $closing[$code]
    }
}
$trial | Export-Csv output/trial-balance.csv -NoTypeInformation -Encoding UTF8
$items = [ordered]@{
    营业收入 = $closing['6001'] + $closing['6051']; 营业成本 = $closing['6401']; 税金及附加 = $closing['6403']
    销售费用 = $closing['6601']; 管理费用 = $closing['6602']; 财务费用 = $closing['6603']
}
$profit = $items.营业收入
foreach ($cost in $items.Values | Select-Object -Skip 1) { $profit -= $cost }
$items.营业利润 = $profit
$items.利润总额 = $profit
$items.GetEnumerator() | ForEach-Object {
    [pscustomobject]@{ item = $_.Key; amount = Format-Money $_.Value }
} | Export-Csv output/income-statement.csv -NoTypeInformation -Encoding UTF8
