"""按 rust/CONTRIBUTING.md 标出本次改动需要独立复核的类别。只读取 Git 文件名。"""

import os
import subprocess
import sys
import unittest
from collections import Counter
from pathlib import Path


def under(root, *paths):
    return tuple(root + p for p in paths)


SERVER = "rust/crates/ip-server/src/"
RUNTIME = "rust/crates/ip-runtime/src/"
APP = "apps/flutter/lib/src/"
# 末尾的 / 表示整个目录。同一文件可能涉及多种职责。
RULES = {
    "工具和沙箱": (
        "rust/crates/ip-tools/",
        *under(RUNTIME, "shell_guard.rs", "action_approval.rs", "attachment_files.rs"),
        *under(SERVER, "attachments.rs", "attachment_text.rs", "sandbox_setup.rs"),
    ),
    "令牌与鉴权": (
        *under(SERVER, "ws.rs", "devices.rs", "events.rs", "origin.rs", "mcp.rs",
               "hub/", "node_link.rs", "node_wire.rs", "app.rs", "config.rs"),
        RUNTIME + "gateway.rs",
        *under(APP, "pairing.dart", "storage.dart", "host.dart", "protocol/client.dart",
               "desktop/kernel.dart", "desktop/model_setup.dart", "ui/model_form.dart"),
    ),
    "MCP": ("rust/crates/ip-mcp/",),
    "本机运行环境": ("rust/crates/ip-cli/src/local/", "rust/deploy/local/",
                      ".github/workflows/runtime-release.yml", ".github/workflows/runtime-macos.yml"),
    "桌面版内核": (SERVER + "desktop/", "rust/crates/ip-cli/src/desktop.rs",
                    *under(APP, "local_tools.dart", "tool_client.dart", "host_http.dart", "ui/tools_page.dart")),
    "I.P. 包（不可信的输入）": ("rust/crates/ip-pack/", SERVER + "pack/", APP + "pack_client.dart"),
    "外部渠道": ("rust/crates/ip-connectors/", SERVER + "channels.rs", SERVER + "channels/"),
    "外部引擎": ("rust/crates/ip-engines/", RUNTIME + "engine.rs"),
    "推送": (
        SERVER + "notify.rs", SERVER + "webpush.rs", "rust/crates/ip-relay/",
        "apps/flutter/android/app/src/main/kotlin/dev/intelligent_position/ip_app/",
        *under("apps/flutter/ios/", "Shared/", "NotificationService/", "Runner/IpPush.swift",
               "Runner/Runner.entitlements"),
        *under(APP, "push/", "notification_session.dart", "notifications.dart"),
    ),
}


def categories(path):
    for name, rules in RULES.items():
        if any(path.startswith(rule) if rule.endswith("/") else path == rule for rule in rules):
            yield name


def summarize(names):
    # 文件名来自提交，可能包含换行或 Markdown，只输出固定类别和数量。
    counts = Counter(category for path in names for category in categories(path))
    print("## 独立复核范围\n")
    if counts:
        print("以下类别需要工程师核对。请在 Review 中记录所读提交、检查的边界、结果和未覆盖的环境。\n")
        for name, count in sorted(counts.items()):
            print(f"- {name}（{count} 个路径）")
    else:
        print("本次未匹配已登记路径。文件拆分、改名或新增职责时仍需人工判断。")
    print("\n这里仅列复核范围，尚未核验人工审批。详见 rust/CONTRIBUTING.md 和 docs/ip/review-settings.md。")


class ScopeTests(unittest.TestCase):
    def test_categories_match_contribution_guide(self):
        lines = Path("rust/CONTRIBUTING.md").read_text(encoding="utf-8").splitlines()
        self.assertEqual(set(RULES), {line.split("|")[1].strip() for line in lines
                                      if line.startswith("| ") and "`" in line})

    def test_exact_files_and_directories(self):
        self.assertEqual(list(categories(SERVER + "ws.rs")), ["令牌与鉴权"])
        self.assertEqual(list(categories(SERVER + "ws.rs.md")), [])
        self.assertEqual(list(categories(SERVER + "hub/session.rs")), ["令牌与鉴权"])
        self.assertEqual(list(categories(SERVER + "hub-old/session.rs")), [])
        self.assertEqual(list(categories(APP + "push/lock_push.dart")), ["推送"])
        self.assertEqual(list(categories("docs/ip/review-140.md")), [])
        self.assertEqual(list(categories(".github/workflows/runtime-macos.yml")), ["本机运行环境"])
        self.assertEqual(list(categories("rust/deploy/local/test_launchd.py")), ["本机运行环境"])


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        unittest.main(argv=[sys.argv[0]])
    else:
        # pull_request 默认检出合并提交。比较第一父提交与合并结果，重命名同时检查旧路径和新路径。
        diff = subprocess.check_output([
            "git", "diff", "--name-only", "-z", "--no-renames", os.environ["BASE_SHA"], "HEAD", "--",
        ])
        summarize(os.fsdecode(name) for name in diff.split(b"\0") if name)
