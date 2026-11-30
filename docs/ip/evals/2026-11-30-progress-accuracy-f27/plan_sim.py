"""F-27 改完以后再比几种按计划估的算法。用法：python3 plan_sim2.py on-1.json on-2.json"""
import json, statistics, sys
CPS = [0.25, 0.5, 0.75, 0.9]
def active(p, t):
    return t - sum(max(0, min(b, t) - max(a, 0)) for a, b in p["questions"])
def run(paths):
    rows = {}
    for path in paths:
        for c in json.load(open(path))["cases"]:
            p = c.get("progress")
            if not p or p["warmup"] or p["status"] != "done":
                continue
            tot = active(p, p["done"])
            plan_start = None; prior = None; last = None; hist = []
            for s in p["samples"]:
                if not s["plan"]:
                    continue
                d, total = s["plan"]
                a = active(p, s["t"])
                if plan_start is None:
                    plan_start = a
                if d == 0 and s["eta"] is not None:
                    prior = max((s["eta"] - s["t"]) / total, 1.0)
                if d > 0 and (last is None or last[0] != d):
                    last = (d, a)
                if s["phase"] == "working":
                    hist.append((s, last, plan_start, prior))
            for cp in CPS:
                pick = None
                for h in hist:
                    if active(p, h[0]["t"]) <= cp * tot:
                        pick = h
                if not pick or pick[0]["plan"][0] == 0:
                    continue
                s, (d, ac), ps, pr = pick
                total = s["plan"][1]
                a = active(p, s["t"]); cur = a - ac
                actual = tot - a
                def B(pace, floor=0.25):
                    return max((total - d) * pace - cur, floor * pace)
                est = {
                    "现在（B，从任务开始算）": B(ac / d),
                    "B'：从列计划时算": B((ac - ps) / d),
                }
                if pr is not None:
                    for k in (1, 2):
                        est[f"收缩 k={k}：(从任务开始 + k×先验)/(做完+k)"] = B((ac + k * pr) / (d + k))
                        est[f"收缩 k={k}，从列计划时算"] = B((ac - ps + k * pr) / (d + k))
                for n, e in est.items():
                    rows.setdefault(n, {}).setdefault(cp, []).append((e - actual, e / max(actual, 1)))
    for n, by in rows.items():
        print(n)
        for cp in CPS:
            e = by.get(cp, [])
            if e:
                print(f"  {cp*100:>3.0f}% n={len(e):2d} 绝对误差中位数 {statistics.median(abs(x) for x,_ in e)/1000:5.1f}s 偏差 {statistics.median(x for x,_ in e)/1000:+5.1f}s 估÷实 {statistics.median(r for _,r in e):.2f}")
run(sys.argv[1:])
