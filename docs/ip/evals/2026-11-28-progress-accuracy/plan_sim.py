"""离线比较按计划估剩余时间的几种算法。用记下的计划进度（做完几步/一共几步）和干活时间重算，不调模型。
用法：python3 plan_sim.py on-1.json on-2.json"""
import json
import statistics
import sys

CPS = [0.1, 0.25, 0.5, 0.75, 0.9]


def active(p, t):
    return t - sum(max(0, min(b, t) - max(a, 0)) for a, b in p["questions"])


def methods(p, s, last_done):
    """各算法估的剩余干活时间（毫秒）。last_done 是 (这次做完的步数, 第一次看到它时的干活时间)。"""
    done, total = s["plan"]
    act = active(p, s["t"])
    # 和主机现在一样：正在做的算半步（这里看不到 in_progress，计划没做完就当有一步在做）。
    half = 0.5 if done < total else 0.0
    left = total - done - half
    out = {}
    if done == 0:
        return out
    out["现在：干活时间÷做完步数"] = left * act / done
    out["A：干活时间÷(做完+半步)"] = left * act / (done + half)
    d, act_c = last_done
    pace_c = act_c / d
    # B：速度按做完最后一步那一刻算；正在做的那步已经花的时间从剩下里扣掉，扣过头了至少留半步。
    out["B：速度定在做完那一刻"] = max((total - done) * pace_c - (act - act_c), 0.5 * pace_c if done < total else 0)
    return out


def main(paths):
    rows = {}
    for path in paths:
        for c in json.load(open(path))["cases"]:
            p = c.get("progress")
            if not p or p["warmup"] or p["status"] != "done":
                continue
            tot = active(p, p["done"])
            last_done = None
            hist = []
            for s in p["samples"]:
                if not s["plan"]:
                    continue
                d = s["plan"][0]
                if d > 0 and (last_done is None or last_done[0] != d):
                    last_done = (d, active(p, s["t"]))
                if s["phase"] == "working":
                    hist.append((s, last_done))
            if not hist:
                continue
            for cp in CPS:
                pick = None
                for s, ld in hist:
                    if active(p, s["t"]) <= cp * tot:
                        pick = (s, ld)
                if not pick or pick[0]["plan"][0] == 0:
                    continue
                s, ld = pick
                actual = tot - active(p, s["t"])
                for name, est in methods(p, s, ld).items():
                    rows.setdefault(name, {}).setdefault(cp, []).append((est - actual) / 1000)
    for name, by_cp in rows.items():
        print(name)
        for cp in CPS:
            e = by_cp.get(cp, [])
            if not e:
                continue
            print(
                f"  {cp*100:>3.0f}%  n={len(e):2d}  绝对误差中位数 {statistics.median(abs(x) for x in e):5.1f}s  "
                f"偏差中位数 {statistics.median(e):+5.1f}s"
            )


main(sys.argv[1:])
