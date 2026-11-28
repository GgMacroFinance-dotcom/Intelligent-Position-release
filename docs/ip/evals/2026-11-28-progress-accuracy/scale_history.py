"""把按历史估的剩余时间乘一个系数，写成新的结果 JSON，再用 ip eval --rescore 重新打分。
近似模拟“每步用时改用 总用时÷总步数”：剩余时间 = 剩余步数 × 每步用时，换每步用时等于整体乘一个系数。
只改没有计划的记录。用法：python3 scale_history.py 1.30 off-1.json off-1.scaled.json"""
import json
import sys

r = float(sys.argv[1])
d = json.load(open(sys.argv[2]))
for c in d["cases"]:
    p = c.get("progress")
    if not p:
        continue
    for s in p["samples"]:
        if s["plan"]:
            continue
        for k in ("eta", "eta_late"):
            if s[k] is not None:
                s[k] = int(s["t"] + r * (s[k] - s["t"]))
json.dump(d, open(sys.argv[3], "w"), ensure_ascii=False)
