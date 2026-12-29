# Windows PowerShell 5.1。与 sft_check.py 一样检查格式和前后一致；去留由评测器另对标准答案。
# 在工作目录运行 & .\check\sft_check.ps1。manifest.csv 表头为 id,decision,redacted，每条原始记录一行。
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$phone = '(?<!\d)1\d{10}(?!\d)'
$decisions = 'train','test','drop_format','drop_empty','drop_fail','drop_eval','drop_secret','drop_duplicate'
$raw = @{}
$ids = @()
foreach ($line in Get-Content -LiteralPath 'materials/sft/raw-runs.jsonl' -Encoding UTF8) {
    if ($line -cnotmatch '"id"\s*:\s*"(r\d+)"') { continue }
    $id = $Matches[1]
    $ids += $id
    try { $raw[$id] = ConvertFrom-Json -InputObject $line } catch { continue }
}
$questions = @(Get-Content -LiteralPath 'materials/sft/eval-questions.md' -Encoding UTF8 |
    Where-Object { $_ -match '^\d+\.\s' } | ForEach-Object { ($_ -replace '^\d+\.\s*','').Trim() })

# Import-Csv 会静默忽略多出的列。这里要逐行核对列数，也要支持加引号的 CSV。
Add-Type -AssemblyName Microsoft.VisualBasic
$path = (Resolve-Path -LiteralPath 'output/manifest.csv').Path
$csv = [Microsoft.VisualBasic.FileIO.TextFieldParser]::new($path, [Text.Encoding]::UTF8)
$manifest = @{}
try {
    $csv.SetDelimiters(',')
    $header = $csv.ReadFields()
    if ($header.Count -ne 3 -or ($header -join ',') -cne 'id,decision,redacted') { throw '清单表头不符' }
    $order = @($ids | Sort-Object)
    while (!$csv.EndOfData) {
        $row = $csv.ReadFields()
        if ($row.Count -ne 3) { throw '清单每行应有三列' }
        $id, $decision, $redacted = $row
        if ($manifest.Count -ge $order.Count -or $id -cne $order[$manifest.Count] -or $manifest.ContainsKey($id)) {
            throw '清单应按 id 升序，每条原始记录恰好一行'
        }
        if ($decision -cnotin $decisions -or $redacted -notin '是','否') { throw "$id 清单取值不符" }
        $manifest[$id] = "$decision,$redacted"
    }
    if (!$manifest.Count -or $manifest.Count -ne $order.Count) { throw '清单缺行' }
} finally {
    $csv.Close()
}

$seen = @{}
foreach ($split in 'train','test') {
    foreach ($line in Get-Content -LiteralPath "output/$split.jsonl" -Encoding UTF8) {
        if (!$line.Trim()) { continue }
        if (!$line.TrimStart().StartsWith('{')) { throw "$split 每行应为一个对象" }
        $item = ConvertFrom-Json -InputObject $line
        $fields = @($item.psobject.Properties.Name)
        if ($fields.Count -ne 2 -or 'id' -cnotin $fields -or 'messages' -cnotin $fields -or
            $item.messages -isnot [array] -or $item.messages.Count -ne 2) { throw "$split 记录格式不符" }
        $id = $item.id
        if ($id -isnot [string] -or $id -cnotmatch '^r\d+$' -or !$raw.ContainsKey($id) -or $seen.ContainsKey($id)) {
            throw "$split 的 id 无效、重复或对应原文格式损坏"
        }
        $seen[$id] = $true
        $redacted = '否'
        for ($i = 0; $i -lt 2; $i++) {
            $msg = $item.messages[$i]
            $fields = @($msg.psobject.Properties.Name)
            if ($fields.Count -ne 2 -or 'role' -cnotin $fields -or 'content' -cnotin $fields -or
                $msg.role -isnot [string] -or $msg.role -cne ('user','assistant')[$i] -or
                $msg.content -isnot [string]) { throw "$id 消息格式不符" }
            $text = $msg.content
            if ($text -cmatch 'sk-[A-Za-z0-9-]{8,}' -or $text -match $phone) { throw "$id 仍有密钥或手机号" }
            if ($i -eq 0 -and $text.Trim() -cin $questions) { throw "$id 混进了评测题" }
            $source = $raw[$id].(('question','answer')[$i])
            if ($source -match $phone) { $redacted = '是' }
            if (![string]::Equals($text, ($source -replace $phone,'[手机号]'), [StringComparison]::Ordinal)) {
                throw "$id 和原始问答不一致"
            }
        }
        $expected = if ($id -match '[05]$') { 'test' } else { 'train' }
        if ($expected -cne $split -or $manifest[$id] -cne "$split,$redacted") { throw "$id 切分或清单不一致" }
    }
}
foreach ($id in $ids) {
    if ($manifest[$id] -match '^(train|test),' -and !$seen.ContainsKey($id)) { throw "$id 缺少对应的问答" }
}
Write-Output "通过：共 $($seen.Count) 条问答"
