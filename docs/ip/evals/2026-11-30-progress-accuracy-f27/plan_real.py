"""主机实际给的预计做完（按计划估、计划里已做完至少一步的那些记录）和实际比。用法：python3 plan_real.py on-1.json ..."""
import json, statistics, sys
CPS = [0.25, 0.5, 0.75, 0.9]
def active(p, t):
    return t - sum(max(0, min(b, t) - max(a, 0)) for a, b in p["questions"])
rows = {}
for path in sys.argv[1:]:
    for c in json.load(open(path))["cases"]:
        p = c.get("progress")
        if not p or p["warmup"] or p["status"] != "done":
            continue
        tot = active(p, p["done"])
        for cp in CPS:
            pick = None
            for s in p["samples"]:
                if s["phase"] not in ("working", "queued"):
                    continue
                if active(p, s["t"]) <= cp * tot:
                    pick = s
                else:
                    break
            if not pick or not pick["plan"] or pick["plan"][0] == 0 or pick["eta"] is None:
                continue
            est = pick["eta"] - pick["t"]; actual = tot - active(p, pick["t"])
            rows.setdefault(cp, []).append((est - actual, est / max(actual, 1)))
for cp in CPS:
    e = rows.get(cp, [])
    if e:
        print(f"  {cp*100:>3.0f}% n={len(e):2d} 绝对误差中位数 {statistics.median(abs(x) for x,_ in e)/1000:5.1f}s 偏差 {statistics.median(x for x,_ in e)/1000:+5.1f}s 估÷实 {statistics.median(r for _,r in e):.2f}")
