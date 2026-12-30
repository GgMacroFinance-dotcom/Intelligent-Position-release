"""Test the freshly installed runtime in Actions without sending a key to a provider."""

from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess
import threading
import time
import urllib.error
import urllib.request


class ModelList(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/v1/models":
            self.send_error(404)
            return
        if self.headers.get("Authorization") != "Bearer local-smoke-test":
            self.send_error(401)
            return
        body = json.dumps({"data": [{"id": "glm-5.4"}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def smoke():
    # Only edit the disposable install created by the release workflow.
    root = Path(os.environ["RUNNER_TEMP"]).resolve()
    home = Path(os.environ["IP_HOME"]).resolve()
    if home != root / "ip-home":
        raise RuntimeError("expected the temporary CI install")
    ip = home / "app/bin/ip"
    config = home / "ip.yaml"
    secrets = home / "secrets.env"
    with HTTPServer(("127.0.0.1", 0), ModelList) as server:
        url = f"http://127.0.0.1:{server.server_port}/v1"
        for path, old, new in [
            (config, "base_url: https://open.bigmodel.cn/api/paas/v4", f"base_url: {url}"),
            (secrets, "# GLM_API_KEY=", "GLM_API_KEY=local-smoke-test"),
        ]:
            text = path.read_text(encoding="utf-8")
            if text.count(old) != 1:
                raise RuntimeError(f"unexpected template in {path.name}")
            path.write_text(text.replace(old, new), encoding="utf-8")
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            with (root / "run.log").open("w") as log:
                proc = subprocess.Popen([ip, "local", "run"], stdout=log, stderr=log)
                try:
                    for _ in range(60):
                        if proc.poll() is not None:
                            raise RuntimeError(f"supervisor exited: {proc.returncode}")
                        try:
                            for port in (7878, 7341):
                                with urllib.request.urlopen(f"http://127.0.0.1:{port}/healthz", timeout=3) as r:
                                    if r.status != 200:
                                        raise RuntimeError(f"unexpected health status: {r.status}")
                            break
                        except (urllib.error.URLError, TimeoutError):
                            time.sleep(2)
                    else:
                        raise RuntimeError("runtime did not become healthy")
                    subprocess.run([ip, "local", "status"], check=True, timeout=15)
                    result = subprocess.run(
                        [ip, "local", "exec", "ip", "--", "check", "--config", config],
                        stdout=subprocess.PIPE, encoding="utf-8", timeout=120,
                    )
                    print(result.stdout, flush=True)
                    result.check_returncode()
                    for item in ("✓ 端点 glm", "✓ 团队上下文 macro-researcher"):
                        if item not in result.stdout:
                            raise RuntimeError(f"missing check: {item}")
                finally:
                    if proc.poll() is None:
                        proc.terminate()
                    proc.wait(timeout=150)
                if proc.returncode != 0:
                    raise RuntimeError(f"shutdown failed: {proc.returncode}")
        finally:
            server.shutdown()


if __name__ == "__main__":
    smoke()
