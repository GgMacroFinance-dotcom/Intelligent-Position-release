#!/usr/bin/env python3
"""装好以后查安装目录里的内核：起得来、`/healthz` 正常、版本对、停得掉。三个系统的 CI 都用它。

    check_kernel.py <装好的 ip 或 ip.exe> <版本号>

照 docs/ip/desktop.md 4.1 的约定走一遍 `ip desktop`：就绪那一行、`/healthz`、关标准输入后自己退出。
"""

import json
import os
import queue
import subprocess
import sys
import tempfile
import threading
import urllib.request

READY_TIMEOUT = 60
STOP_TIMEOUT = 65


def first_line(process):
    """标准输出的第一行；太久没有就失败。Windows 上管道不能 select，所以用线程读。"""
    lines = queue.Queue()
    threading.Thread(target=lambda: lines.put(process.stdout.readline()), daemon=True).start()
    return lines.get(timeout=READY_TIMEOUT).strip()


def health(address, version):
    # 本机地址不走代理。
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(f"http://{address}/healthz", timeout=10) as reply:
        body = json.load(reply)
    assert body == {"status": "ok", "version": version}, f"/healthz 回的是 {body}，应该是版本 {version}"


def start(args, **env):
    return subprocess.Popen(
        args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8", env={**os.environ, **env}
    )


def check_desktop(kernel, version):
    # 不用 key 的端点；没有岗位时不调模型，地址通不通都行。
    model = {"endpoint": "check", "base_url": "http://127.0.0.1:9/v1", "api": "chat_completions", "model": "none"}
    with tempfile.TemporaryDirectory() as home:
        process = start([kernel, "desktop", "--home", os.path.join(home, "数据")], OPENIP_MODEL=json.dumps(model))
        try:
            ready = json.loads(first_line(process))
            assert ready.get("ready") == 1, f"内核没就绪：{ready.get('error')} {ready.get('message')}"
            assert ready["version"] == version, f"内核版本是 {ready['version']}，应该是 {version}"
            health(f"127.0.0.1:{ready['port']}", version)
            process.stdin.close()
            code = process.wait(timeout=STOP_TIMEOUT)
            assert code == 0, f"关了标准输入以后退出码是 {code}"
        finally:
            process.kill()
            process.wait()
    print("ip desktop：就绪、/healthz、关标准输入后退出，都对")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    kernel, version = sys.argv[1:]
    check_desktop(kernel, version)


if __name__ == "__main__":
    main()
