"""读 ip eval --out 的 JSON，按题列出进度估计和实际，供结果文档用。用法：python3 analyze.py off-1.json on-1.json"""
import json
import sys


def active(p, t):
    w = sum(max(0, min(a2, t) - max(a1, 0)) for a1, a2 in p["questions"])
    return t - w


def at_cp(p, frac):
    tot = active(p, p["done"])
    best = None
    for s in p["samples"]:
        if s["phase"] not in ("working", "queued"):
            continue
        if active(p, s["t"]) <= frac * tot:
            best = s
        else:
            break
    return best


def fmt(x, unit="", nd=1):
    return "—" if x is None else f"{x:.{nd}f}{unit}"


for path in sys.argv[1:]:
    d = json.load(open(path))
    print(f"\n## {path}  cost={d['cost_usd']:.4f} usage={d['usage']}")
    print("| 题 | 步数 | 干活秒 | 问人 | 计划步数(首/末) | 25%:进度/估剩/实剩 | 50%:进度/估剩/实剩 | 75%:进度/估剩/实剩 | 花费 |")
    print("|---|---|---|---|---|---|---|---|---|")
    for c in d["cases"]:
        p = c.get("progress")
        if not p:
            continue
        tot = active(p, p["done"])
        plans = [s["plan"] for s in p["samples"] if s["plan"]]
        plan = f"{plans[0][1]}/{plans[-1][1]}" if plans else "—"
        cells = []
        for f in (0.25, 0.5, 0.75):
            s = at_cp(p, f)
            if not s:
                cells.append("—")
                continue
            left = (tot - active(p, s["t"])) / 1000
            est = None if s["eta"] is None else (s["eta"] - s["t"]) / 1000
            fr = None if s["fraction"] is None else s["fraction"] * 100
            cells.append(f"{fmt(fr, '%', 0)}/{fmt(est, 's')}/{left:.1f}s")
        tag = "（热身）" if p["warmup"] else ""
        asked = len(p["questions"])
        closed = "" if p["closed_by_agent"] else "，没关"
        print(
            f"| {c['id']}{tag} | {c['steps']} | {tot/1000:.1f} | {asked}{closed} | {plan} | "
            + " | ".join(cells)
            + f" | {c['cost_usd']:.4f} |"
        )
    acc = d.get("progress")
    if acc:
        print("\n| 走到 | 有进度/有时间/有最晚/按计划 | 进度误差 MAE（偏差） | 剩余时间误差中位数（偏差） | 估÷实 | 最晚时刻兜住 |")
        print("|---|---|---|---|---|---|")
        for cp in acc["checkpoints"]:
            print(
                f"| {cp['at']*100:.0f}% | {cp['with_fraction']}/{cp['with_eta']}/{cp['with_late']}/{cp['by_plan']} 共 {cp['tasks']} | "
                f"{fmt(cp['fraction_mae'], ' 个百分点')}（{fmt(cp['fraction_bias'])}） | "
                f"{fmt(cp['eta_abs_p50_s'], ' 秒')}（{fmt(cp['eta_err_p50_s'])}） | {fmt(cp['remaining_ratio_p50'], '', 2)} | "
                f"{fmt(None if cp['late_coverage'] is None else cp['late_coverage']*100, '%', 0)} |"
            )
        print("\n问人：", json.dumps(acc["questions"], ensure_ascii=False))
