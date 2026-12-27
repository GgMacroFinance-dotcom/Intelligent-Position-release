"""升级测试用的假主机：认一个配对码，记下 /ws 连接带来的令牌。只用标准库。

用法：fake_host.py <端口> <日志文件>。日志一行一件事：`pair`、`ws <令牌>`。
"""

import base64
import hashlib
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

CODE = "123456"
TOKEN = "upgrade-test-token"
log = open(sys.argv[2], "a", buffering=1)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_POST(self):
        # Dart 的 HttpClient 没给长度时按分块发。
        raw = b""
        if self.headers.get("Transfer-Encoding") == "chunked":
            while size := int(self.rfile.readline(), 16):
                raw += self.rfile.read(size)
                self.rfile.readline()
            self.rfile.readline()
        else:
            raw = self.rfile.read(int(self.headers["Content-Length"]))
        body = json.loads(raw)
        ok = self.path == "/pair" and body.get("code") == CODE
        device = {"id": "d1", "name": "upgrade-test", "scope": "daily", "paired_at_ms": 1, "last_seen_ms": 1, "online": True}
        data = json.dumps({"device": device, "token": TOKEN} if ok else {"error": "bad code"}).encode()
        self.send_response(200 if ok else 400)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        if ok:
            log.write("pair\n")

    def do_GET(self):
        if not self.path.startswith("/ws"):
            self.send_error(404)
            return
        log.write("ws " + self.headers.get("Authorization", "").removeprefix("Bearer ") + "\n")
        accept = hashlib.sha1((self.headers["Sec-WebSocket-Key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode())
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", base64.b64encode(accept.digest()).decode())
        self.end_headers()
        # 只打个招呼，请求一概不回；App 照样算连上。
        hello = json.dumps({"type": "hello", "protocol": 1, "epoch": "e1", "seq": 0, "resumed": False}).encode()
        self.wfile.write(bytes([0x81, len(hello)]) + hello)
        self.wfile.flush()
        while self.rfile.read(1):
            pass
        self.close_connection = True

    def log_message(self, *args):
        pass


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
