"""C9 在一次性的 Mac 图形会话中运行下载的 App。仅供空白 GitHub 托管机器使用。"""
import json
import os
from pathlib import Path
import sqlite3
import subprocess as sp
import time

APP = Path("/Applications/OpenIP-Partner.app/Contents")
HOME = Path.home() / "Library/Application Support/OpenIP-Partner"
ROOT = Path(os.environ["RUNNER_TEMP"]) / "C9"
SHOTS = ROOT / "shots"
PACK = ROOT / "packs/math.ipctx"
CASE = json.loads((ROOT / "case.json").read_text())
MODEL = "qwen3.5-4b"
pid = None


def launch():
    global pid
    with (ROOT / "partner.log").open("ab") as fp:
        proc = sp.Popen([APP / "MacOS/OpenIP-Partner"], stdout=fp, stderr=sp.STDOUT)
    pid = proc.pid
    time.sleep(6)
    assert proc.poll() is None, "Partner did not stay open"
    sp.run(["osascript", "-e", 'tell application id "online.openip.partner" to activate'], check=True)
    time.sleep(1)
    return proc


def window(*args):
    return sp.check_output([ROOT / "window", str(pid), *map(str, args)], text=True, timeout=18)


def key(code, modifiers=""):
    window("front")
    suffix = f" using {{{modifiers}}}" if modifiers else ""
    sp.run(["osascript", "-e", f'tell application "System Events" to key code {code}{suffix}'], check=True, timeout=10)
    time.sleep(0.5)


def paste(text):
    sp.run(["pbcopy"], input=text.encode(), check=True)
    key(9, "command down")


def click(x, y):
    window("click", round(x), round(y))
    time.sleep(0.9)


def screen(stage):
    return json.loads(window("scan", SHOTS / (stage + ".png")))


def find(stage, *words, last=False, tries=5):
    # 识别原生窗口的内容。视觉取证只限干净测试账号中的公开测试题。
    for _ in range(tries):
        win = screen(stage)
        hits = [r for r in win["rows"] if any(w.lower() in r["text"].lower().replace(" ", "") for w in words)]
        if hits:
            return max(hits, key=lambda r: r["y"]) if last else min(hits, key=lambda r: r["y"])
        time.sleep(1)
    print("Visible controls:", [(r["text"][:28],round(r["x"]),round(r["y"])) for r in win["rows"][:24]])
    raise RuntimeError(f"{stage}: missing {words}")


def press(stage, *words, **kwargs):
    row = find(stage, *words, **kwargs)
    click(row["x"], row["y"])


def wait(check, what, seconds=45):
    end = time.monotonic()+seconds
    while time.monotonic() < end:
        result = check()
        if result:
            return result
        time.sleep(0.4)
    raise RuntimeError("Timed out: " + what)


def kernel():
    procs = sp.run(["pgrep", "-P", str(pid), "-x", "ip"], capture_output=True, text=True)
    return procs.stdout.strip()


def db(sql, file="ip.db"):
    with sqlite3.connect((HOME / file).as_uri()+"?mode=ro", uri=True) as conn:
        return conn.execute(sql).fetchall()


def stop(proc):
    child = kernel()
    key(12, "command down")
    proc.wait(timeout=65)
    assert child and proc.returncode == 0, "Partner did not close normally"
    wait(lambda: sp.run(["ps", "-p", child], capture_output=True).returncode != 0, "kernel exit", 65)


def verify():
    rows = db("select text from messages order by pos")
    assert len(rows) == 2 and rows[0][0] == CASE["question"], "unexpected conversation"
    info = db("select agent_id,steps,ok,finished_ms-started_ms from turns")
    assert len(info)==1 and info[0][:3]==(CASE["agent"],1,1), info
    answer = rows[-1][0]
    assert answer.strip()
    groups = [any(term in answer for term in group) for group in CASE["must_contain"]]
    forbidden = [term for term in CASE["must_not_contain"] if term in answer]
    print("answer:", json.dumps(answer,ensure_ascii=False)[:2200])
    print("elapsed ms",info[0][3],"required",groups,"forbidden",forbidden)
    return rows, all(groups) and not forbidden


def main():
    assert os.environ.get("GITHUB_ACTIONS")=="true" and os.environ.get("RUNNER_ENVIRONMENT")=="github-hosted"
    assert not HOME.exists(), "requires a new macOS profile"
    SHOTS.mkdir()
    app = launch()
    press("01-home", "电脑上用", "这台电脑", "thiscomputer", last=True)
    press("02-providers", "Ollama")
    # 空输入框未聚焦时只有“模型”标签；以其下方的操作行为基准。
    button = find("03-model", "下一步", "Next", last=True)
    click(button["x"], button["y"] - 58)
    paste(MODEL)
    screen("04-configured")
    click(button["x"], button["y"])
    row = find("05-empty", "选文件", "choosefile", "pickfile", tries=18)
    first = wait(kernel, "initial kernel")
    assert db("select count(*) from messages")==[(0,)]
    assert db("select count(*) from items","tcms.db")==[(0,)]
    click(row["x"], row["y"])
    time.sleep(1)
    key(5, "command down, shift down")
    paste(str(PACK))
    time.sleep(1)
    key(36)
    time.sleep(1)
    key(36)
    row=find("06-preview","导入并重启","重启内核","importand",last=True,tries=12)
    assert not db("select 1 from settings where key='org.console'")
    assert db("select count(*) from items","tcms.db")==[(0,)]
    click(row["x"],row["y"])
    row=find("07-imported","开始用","Getstarted",tries=18)
    wait(lambda: kernel() and kernel()!=first, "kernel restart")
    org=json.loads(db("select json from settings where key='org.console'")[0][0])
    assert len(org["roles"])==len(org["agents"])==2
    assert db("select count(*) from items","tcms.db")==[(5,)]
    assert len(list((HOME/"backups").glob("import-*")))==1
    print("empty -> preview unchanged -> import: 2 roles, 2 agents, 5 items, 1 backup. New kernel.")
    click(row["x"],row["y"])
    time.sleep(3)
    select_math("08-choose")
    row=find("09-chat","写给","Message","小算…",last=True)
    click(row["x"],row["y"])
    paste(CASE["question"])
    screen("10-question")
    key(36)
    wait(lambda:db("select count(*) from turns where finished_ms is not null")[0][0],"reply",810)
    time.sleep(2)
    screen("11-reply")
    before, passed = verify()
    stop(app)
    app=launch()
    wait(kernel,"cold launch")
    time.sleep(4)
    win=screen("12-reopen")
    click(win["x"]+win["w"]/2,win["y"]+win["h"]/2)
    time.sleep(2)
    select_math("13-agents")
    time.sleep(3)
    screen("14-history")
    assert db("select text from messages order by pos")==before
    assert db("select count(*) from items","tcms.db")==[(5,)]
    assert db("select count(*) from turns")==[(1,)]
    stop(app)
    print("cold restart retained one conversation; both client and kernel stopped")
    assert passed, "answer did not pass unchanged smoke criteria"
    print("PASS: original question and grading criteria")


def select_math(stage):
    row=find(stage,"小算","小類","小笄")
    click(row["x"],row["y"]-49)
    time.sleep(2)


if __name__=="__main__":
    try:
        main()
    except Exception:
        if pid:
            try: screen("failure")
            except Exception: pass
        raise
