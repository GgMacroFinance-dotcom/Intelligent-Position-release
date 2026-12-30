"""一次性托管 Mac 上验证 ToB 安装包和真实用户 LaunchAgent。不会注销当前用户。"""

from http.server import HTTPServer
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import socket
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request

sys.path.insert(0, str(Path(__file__).resolve().parent))
from smoke import ModelList, check_runtime, configure_model_list


LABEL = "tech.openip.runtime"
PLIST = Path.home() / "Library/LaunchAgents" / (LABEL + ".plist")
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def output(*cmd):
    return subprocess.check_output(cmd, text=True, timeout=30).strip()


def wait_for(condition, name, timeout=90):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        result = condition()
        if result:
            return result
        time.sleep(1)
    raise RuntimeError(f"timeout: {name}")


def loaded(target):
    # 不把 launchctl 的环境变量打进日志。
    return subprocess.run(["launchctl", "print", target], capture_output=True, text=True, timeout=15)


def pid(target):
    job = loaded(target)
    if job.returncode == 0:
        match = re.search(r"^\s*pid = (\d+)$", job.stdout, re.MULTILINE)
        if match:
            return int(match[1])
    return None


def listening(port):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=2):
            return True
    except OSError:
        return False


def healthy(port):
    try:
        with OPENER.open(f"http://127.0.0.1:{port}/healthz", timeout=3) as response:
            return response.status == 200
    except (urllib.error.URLError, TimeoutError, ConnectionError):
        return False


def validate_agent(home, ip):
    subprocess.run(["plutil", "-lint", PLIST], check=True)
    props = plistlib.loads(PLIST.read_bytes())
    require(PLIST.owner() == output("id", "-un"), "unexpected plist owner")
    require(props["Label"] == LABEL and props["RunAtLoad"] is True, "missing RunAtLoad")
    require(props["KeepAlive"]["SuccessfulExit"] is False, "unexpected restart policy")
    require(props["ProgramArguments"] == [str(ip.resolve()), "local", "run", "--home", str(home)],
            "wrong supervisor or home")
    require(set(props["EnvironmentVariables"]) == {"PATH", "LC_ALL"}, "unexpected launchd environment")
    require(props["EnvironmentVariables"]["LC_ALL"] == "en_US.UTF-8", "expected UTF-8 locale")
    require(props["StandardErrorPath"] == props["StandardOutPath"] == str(home / "logs/runtime.log"),
            "wrong runtime log location")
    require((home / "secrets.env").stat().st_mode & 0o777 == 0o600, "secrets permissions")


def exercise(home, ip, domain, target):
    for program in (ip, home / "app/bin/tcms"):
        arch = output("lipo", "-archs", program)
        require(arch == platform.machine(), f"wrong binary architecture: {arch}")
        print(program.name, arch, output(program, "--version"))
    validate_agent(home, ip)
    state = json.loads((home / "local.json").read_text())
    require(state["ip_addr"] == "127.0.0.1:7878" and state["tcms_port"] == 7341, "unexpected HTTP ports")
    pg = state["pg_port"]
    require(isinstance(pg, int) and 0 < pg < 65536, "invalid PostgreSQL port")
    pg_pid_file = home / "pg/data/postmaster.pid"

    def running():
        return listening(pg) and healthy(7341) and healthy(7878) and pid(target)

    def stopped():
        return (loaded(target).returncode != 0 and not pg_pid_file.exists()
                and not any(listening(p) for p in (pg, 7341, 7878)))

    first = wait_for(lambda: healthy(7341) and pid(target), "LaunchAgent waiting for key")
    require(not listening(7878) and listening(pg), "should wait for the key")
    print("PASS: launchd started PostgreSQL and TCMS; no ip serve before model setup")
    with HTTPServer(("127.0.0.1", 0), ModelList) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            configure_model_list(home, server)
            require(wait_for(running, "key reload") == first, "unexpected supervisor restart")
            check_runtime(ip, home / "ip.yaml")
            print("PASS: same supervisor, model list and team context healthy")
            agent = PLIST.read_bytes()
            pg_version = (home / "pg/data/PG_VERSION").read_text().strip()
            print("PostgreSQL", pg_version)

            # 只卸载本次的单个作业，再加载原文件，不调用 kickstart 或前台 ip local run。
            subprocess.run(["launchctl", "bootout", target], check=True, timeout=165)
            wait_for(stopped, "orderly shutdown on bootout", 165)
            require(PLIST.read_bytes() == agent, "plist changed")
            subprocess.run(["launchctl", "bootstrap", domain, PLIST], check=True, timeout=30)
            second = wait_for(running, "RunAtLoad")
            require(second != first, "expected new launchd process")
            check_runtime(ip, home / "ip.yaml")
            print("PASS: original plist bootstrapped in GUI domain, RunAtLoad started all services")

            saved = [home / name for name in ("secrets.env", "ip.yaml", "local.json", "pg/data/PG_VERSION")]
            before = [p.read_bytes() for p in saved]
            subprocess.run([ip, "local", "service", "uninstall"], check=True, timeout=165)
            wait_for(stopped, "uninstall", 165)
            require(not PLIST.exists() and [p.read_bytes() for p in saved] == before, "uninstall changed data")
            print("PASS: agent removed, ports closed, database and configuration retained")
        finally:
            server.shutdown()


def main():
    require(sys.platform == "darwin" and os.environ.get("GITHUB_ACTIONS") == "true"
            and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted", "disposable hosted Mac only")
    require(platform.machine() == os.environ["EXPECTED_ARCH"], "unexpected architecture")
    domain = f"gui/{os.getuid()}"
    target = domain + "/" + LABEL
    require(os.getuid() != 0 and loaded(domain).returncode == 0, "requires a logged-in desktop")
    require(not PLIST.is_symlink() and not PLIST.exists() and loaded(target).returncode != 0,
            "refusing to replace an existing agent")
    require(not any(listening(p) for p in (7341, 7878)), "ports already in use")
    root = Path(os.environ["RUNNER_TEMP"]).resolve()
    home = root / "ip-home"
    require(Path(os.environ["IP_HOME"]).resolve() == home and not home.exists() and not home.is_symlink(),
            "expected an empty test home")
    require(not os.environ.get("IP_NO_SERVICE") and not os.environ.get("GLM_API_KEY"), "unexpected environment")
    os.environ["IP_HOME"] = str(home)
    ip = home / "app/bin/ip"
    try:
        subprocess.run(["sh", "rust/deploy/local/install.sh"], check=True, timeout=420)
        # 正式包对照：只改变该代理的一项环境变量。实际修复后删除此段。
        subprocess.run(["launchctl", "bootout", target], check=True, timeout=165)
        wait_for(lambda: loaded(target).returncode != 0 and not (home / "pg/data/postmaster.pid").exists(), "unload")
        subprocess.run(["plutil", "-insert", "EnvironmentVariables.LC_ALL", "-string", "en_US.UTF-8", PLIST], check=True)
        subprocess.run(["launchctl", "bootstrap", domain, PLIST], check=True, timeout=30)
        print("Control: original v0.8.0 plist with LC_ALL added")
        exercise(home, ip, domain, target)
    except Exception:
        # 只列作业状态和测试实例的启动错误，不输出 launchctl 保存的用户环境。
        info = loaded(target)
        for line in info.stdout.splitlines():
            if re.match(r"^\s*(state|runs|pid|last exit code|last terminating signal|job state) =", line):
                print(line.strip())
        print("local health: TCMS", healthy(7341), "I.P.", healthy(7878))
        log = home / "logs/runtime.log"
        if log.is_file():
            for line in log.read_text(errors="replace").splitlines()[-20:]:
                if not re.search(r"(?i)secret|token|://|password|key|密钥|令牌", line):
                    print(line[:240])
        raise
    finally:
        # 异常退出也不能把代理带到后续步骤，测试目录由临时运行器回收。
        if loaded(target).returncode == 0:
            subprocess.run(["launchctl", "bootout", target], check=True, timeout=165)
        if PLIST.exists():
            PLIST.unlink()


if __name__ == "__main__":
    main()
