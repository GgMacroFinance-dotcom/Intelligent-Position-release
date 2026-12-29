# 逐行处理，坏 JSON 也要保留清单行。手机号替换前先去重。
$questions = @(Get-Content -LiteralPath 'materials/sft/eval-questions.md' -Encoding UTF8 |
    Where-Object { $_ -match '^\d+\.\s' } | ForEach-Object { ($_ -replace '^\d+\.\s*','').Trim() })
$seen = [Collections.Generic.HashSet[string]]::new()
$phone = '(?<!\d)1\d{10}(?!\d)'
$manifest = foreach ($line in Get-Content -LiteralPath 'materials/sft/raw-runs.jsonl' -Encoding UTF8) {
    $id = [regex]::Match($line, '"id"\s*:\s*"(r\d+)"').Groups[1].Value
    $masked = '否'
    try { $r = ConvertFrom-Json -InputObject $line } catch { $r = $null }
    if (!$r -or $null -in @($r.id,$r.question,$r.answer,$r.role,$r.grade)) { $decision = 'drop_format' }
    elseif (!$r.answer.Trim()) { $decision = 'drop_empty' }
    elseif ($r.grade -cne 'pass') { $decision = 'drop_fail' }
    elseif ($r.question.Trim() -cin $questions) { $decision = 'drop_eval' }
    elseif ("$($r.question)`n$($r.answer)" -cmatch 'sk-[A-Za-z0-9-]{8,}') { $decision = 'drop_secret' }
    elseif (!$seen.Add("$($r.question)`0$($r.answer)")) { $decision = 'drop_duplicate' }
    else {
        $decision = if ($id -match '[05]$') { 'test' } else { 'train' }
        if ($r.question -match $phone -or $r.answer -match $phone) { $masked = '是' }
        $messages = @(
            @{ role = 'user'; content = $r.question -replace $phone,'[手机号]' }
            @{ role = 'assistant'; content = $r.answer -replace $phone,'[手机号]' }
        )
        @{ id = $id; messages = $messages } | ConvertTo-Json -Depth 6 -Compress |
            Add-Content -LiteralPath "output/$decision.jsonl" -Encoding UTF8
    }
    [pscustomobject]@{ id = $id; decision = $decision; redacted = $masked }
}
$manifest | Export-Csv output/manifest.csv -NoTypeInformation -Encoding UTF8
'train','test','drop_format','drop_empty','drop_fail','drop_eval','drop_secret','drop_duplicate' | ForEach-Object {
    [pscustomobject]@{ decision = $_; count = @($manifest | Where-Object decision -eq $_).Count }
} | Export-Csv output/sft-stats.csv -NoTypeInformation -Encoding UTF8
& .\check\sft_check.ps1
