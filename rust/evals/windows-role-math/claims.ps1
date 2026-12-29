# 只用虚构评测材料。按合同日费率分段，付款当日改按余款计算。
function Read-ClaimDate([string]$value) {
    [datetime]::ParseExact($value, 'yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
}
$end = Read-ClaimDate '2026-11-30'
$payments = Import-Csv materials/dispute/付款记录.csv -Encoding UTF8
$letters = Get-Content materials/dispute/往来函件记录.md -Encoding UTF8
$penalties = @()
$goods = foreach ($r in Import-Csv materials/dispute/供货和发票记录.csv -Encoding UTF8 | Sort-Object invoice) {
    $id = $r.invoice
    $amount = [decimal]$r.amount_cny
    $anchor = Read-ClaimDate $r.payment_due
    $start = $anchor.AddDays(1)
    $daily = [decimal]'0.0005'
    $penalty = [decimal]0
    foreach ($p in $payments | Where-Object invoice -eq $id | Sort-Object paid_on) {
        $paid = Read-ClaimDate $p.paid_on
        $penalty += $amount * $daily * ($paid - $start).Days
        $amount -= [decimal]$p.amount_cny
        $start = $paid
        $anchor = $paid
    }
    $penalty += $amount * $daily * ($end.AddDays(1) - $start).Days
    foreach ($line in $letters) {
        if ($line -match "^\| (\d{4}-\d{2}-\d{2}) .*催款函.*$id") { $anchor = Read-ClaimDate $Matches[1] }
    }
    $limit = $anchor.AddYears(3)
    $barred = if ($limit -lt $end) { '是' } else { '否' }
    [pscustomobject]@{
        item = "$id-货款"; claimed_cny = $r.amount_cny; recomputed_cny = $amount
        limitation_ends = $limit.ToString('yyyy-MM-dd'); time_barred = $barred
    }
    # 起诉状只对后两笔主张违约金，按原告的日费率及原本金列出其请求额。
    if ($id -in 'FP002','FP003') {
        $penalties += [pscustomobject]@{
            item = "$id-违约金"; claimed_cny = [decimal]$r.amount_cny * [decimal]'0.001' * ($end - (Read-ClaimDate $r.payment_due)).Days
            recomputed_cny = [math]::Round($penalty, 2, [MidpointRounding]::AwayFromZero)
            limitation_ends = ''; time_barred = $barred
        }
    }
}
($goods + $penalties) | Export-Csv output/claims-check.csv -NoTypeInformation -Encoding UTF8
