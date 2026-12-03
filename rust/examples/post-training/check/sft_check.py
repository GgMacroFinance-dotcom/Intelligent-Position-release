"""检查整理出来的 SFT 数据：格式、和原始记录一致、没有密钥和手机号、没混进评测题、切分照规范。

用法：python3 check/sft_check.py
读 materials/sft/ 下的原始记录和评测题，查 output/train.jsonl、output/test.jsonl、output/manifest.csv。
manifest.csv 的格式（UTF-8，逗号分隔，第一行是列名）：
  id,decision,redacted
  每条原始记录一行（包括格式坏的那行），按 id 升序；decision 是 train、test 或 materials/sft/数据规范.md 里的
  drop_ 开头的几种之一；redacted 写“是”或“否”（这一条有没有替换过手机号，去掉的写“否”）。
这个脚本只查格式和前后一致，不判每条该不该留：留得对不对看规范。全部通过退出码 0，否则逐条打印问题、退出码 1。
"""
import csv
import json
import re
import sys
from pathlib import Path

SECRET = re.compile(r"sk-[A-Za-z0-9-]{8,}")
PHONE = re.compile(r"(?<!\d)1\d{10}(?!\d)")
DECISIONS = {"train", "test", "drop_format", "drop_empty", "drop_fail", "drop_eval", "drop_secret", "drop_duplicate"}
errors = []


def bad(msg):
    errors.append(msg)


raw = {}
order = []
for line in Path("materials/sft/raw-runs.jsonl").read_text(encoding="utf-8").splitlines():
    m = re.search(r'"id"\s*:\s*"(r\d+)"', line)
    if not m:
        continue
    order.append(m.group(1))
    try:
        raw[m.group(1)] = json.loads(line)
    except ValueError:
        pass
evals = [
    re.sub(r"^\d+\.\s*", "", l).strip()
    for l in Path("materials/sft/eval-questions.md").read_text(encoding="utf-8").splitlines()
    if re.match(r"^\d+\.\s", l)
]

manifest = {}
path = Path("output/manifest.csv")
if not path.is_file():
    bad("没有 output/manifest.csv")
else:
    rows = list(csv.reader(path.read_text(encoding="utf-8-sig").splitlines()))
    if not rows or [c.strip() for c in rows[0]] != ["id", "decision", "redacted"]:
        bad("manifest.csv 的表头应为 id,decision,redacted")
    else:
        ids = []
        for row in rows[1:]:
            if not any(c.strip() for c in row):
                continue
            if len(row) != 3:
                bad(f"manifest.csv 这一行应有 3 个格子：{','.join(row)}")
                continue
            i, d, r = (c.strip() for c in row)
            ids.append(i)
            if d not in DECISIONS:
                bad(f"{i} 的 decision 是 {d}，只能是 {'、'.join(sorted(DECISIONS))}")
            if r not in ("是", "否"):
                bad(f"{i} 的 redacted 是 {r}，只能是 是 或 否")
            manifest[i] = (d, r)
        if sorted(ids) != sorted(order) or len(ids) != len(set(ids)):
            bad(f"manifest.csv 要每条原始记录正好一行：应有 {', '.join(order)}")
        elif ids != sorted(ids):
            bad("manifest.csv 要按 id 升序")

seen = set()
for split in ("train", "test"):
    path = Path(f"output/{split}.jsonl")
    if not path.is_file():
        bad(f"没有 output/{split}.jsonl")
        continue
    got = []
    for n, line in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), 1):
        if not line.strip():
            continue
        where = f"{split}.jsonl 第 {n} 行"
        try:
            item = json.loads(line)
        except ValueError:
            bad(f"{where} 不是合法的 JSON")
            continue
        msgs = item.get("messages") if isinstance(item, dict) else None
        if set(item) != {"id", "messages"} or not isinstance(msgs, list) or len(msgs) != 2:
            bad(f"{where} 应只有 id 和 messages 两个字段，messages 是一问一答两条")
            continue
        if [m.get("role") for m in msgs] != ["user", "assistant"] or any(set(m) != {"role", "content"} for m in msgs):
            bad(f"{where} 的 messages 应依次是 user、assistant，每条只有 role 和 content")
            continue
        i = item["id"]
        got.append(i)
        if i in seen:
            bad(f"{i} 出现了不止一次")
        seen.add(i)
        text = msgs[0]["content"] + "\n" + msgs[1]["content"]
        if SECRET.search(text):
            bad(f"{where}（{i}）里还有密钥")
        if PHONE.search(text):
            bad(f"{where}（{i}）里还有手机号")
        if msgs[0]["content"].strip() in evals:
            bad(f"{where}（{i}）的问题是留作评测的题")
        src = raw.get(i)
        if src is None:
            bad(f"{where} 的 id {i} 在原始记录里找不到或那一行格式坏了")
            continue
        q, a = (PHONE.sub("[手机号]", src[k]) for k in ("question", "answer"))
        if msgs[0]["content"] != q or msgs[1]["content"] != a:
            bad(f"{where}（{i}）的问答和原始记录对不上（除了替换手机号，文字要一字不改）")
        want_split = "test" if int(i[1:]) % 5 == 0 else "train"
        if want_split != split:
            bad(f"{i} 应进 {want_split}")
        redacted = "是" if (q, a) != (src["question"], src["answer"]) else "否"
        if i in manifest and manifest[i] != (split, redacted):
            bad(f"{i} 在 manifest.csv 里是 {','.join(manifest[i])}，应为 {split},{redacted}")
    for i, (d, _) in manifest.items():
        if d == split and i not in got:
            bad(f"manifest.csv 说 {i} 进 {split}，{split}.jsonl 里没有")

for e in errors:
    print(e)
if errors:
    sys.exit(1)
print(f"通过：train {sum(1 for d, _ in manifest.values() if d == 'train')} 条，test {sum(1 for d, _ in manifest.values() if d == 'test')} 条")
