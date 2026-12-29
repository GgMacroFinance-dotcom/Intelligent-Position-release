# 原始请求都计数，只有成功请求计费。没报价的留空。
$prices = @{}
Import-Csv materials/gateway/prices.csv -Encoding UTF8 | ForEach-Object { $prices[$_.model] = $_ }
Import-Csv materials/gateway/requests-2026-11-24_2026-11-30.csv -Encoding UTF8 |
    Group-Object { "$($_.team)/$($_.model)" } | Sort-Object Name | ForEach-Object {
        $price = $prices[$_.Group[0].model]
        $ok = @($_.Group | Where-Object status -eq '200')
        [long]$prompt = 0
        [long]$completion = 0
        foreach ($r in $ok) {
            $prompt += [long]$r.prompt_tokens
            $completion += [long]$r.completion_tokens
        }
        $cost = if ($price) {
            $usd = ([decimal]$price.input_usd_per_mtok * $prompt + [decimal]$price.output_usd_per_mtok * $completion) / 1000000
            [math]::Round($usd, 4, [MidpointRounding]::AwayFromZero).ToString('F4')
        }
        [pscustomobject]@{
            team_model = $_.Name; requests = $_.Count; failed = $_.Count - $ok.Count
            prompt_tokens = $prompt; completion_tokens = $completion; cost_usd = $cost
        }
    } | Export-Csv output/gateway-cost.csv -NoTypeInformation -Encoding UTF8
