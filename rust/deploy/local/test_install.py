"""用真实打包脚本、模拟下载和服务测试 install.sh。不会访问网络或用户的 ~/.ip。"""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
REPO = "GgMacroFinance-dotcom/Intelligent-Position-release"
API = f"https://api.github.com/repos/{REPO}/releases?per_page=100&page="
DOWNLOAD = f"https://github.com/{REPO}/releases/download/"
TARGET = "x86_64-unknown-linux-gnu"
ARCHIVE = f"ip-runtime-{TARGET}.tar.gz"


def asset(name, state="uploaded"):
    return {"name": name, "state": state}


def release(tag, **fields):
    return {"tag_name": tag, "draft": False, "prerelease": False,
            "assets": [asset(ARCHIVE), asset(ARCHIVE + ".sha256")], **fields}


class InstallTest(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.home = self.root / "test home"
        self.log = self.root / "requests"
        self.log.touch()
        self.commands = self.root / "commands"
        self.commands.touch()
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.env = dict(HOME=str(self.root), IP_HOME=str(self.home), IP_PG_BIN="/fake/pg",
                        PATH=f"{self.bin}:/usr/bin:/bin", FIXTURE=str(self.root))
        self.program("uname", 'case "$1" in -s) echo Linux;; -m) echo x86_64;; esac')
        self.program("curl", r'''
while [ "$1" != "-o" ] && [ "$1" != "-O" ]; do shift; done
dest=$2
url=$3
echo "$url" >> "$FIXTURE/requests"
case "$url" in
  *'/releases?per_page=100&page='*) file="page-${url##*=}" ;;
  *) file=${url##*/} ;;
esac
cp "$FIXTURE/$file" "$dest"
''')
        self.program("ip", 'echo "$*" >> "$FIXTURE/commands"')
        subprocess.run(["sh", HERE / "package.sh", TARGET, self.bin / "ip",
                        self.bin / "ip", self.root], check=True, stdout=subprocess.DEVNULL)
        self.page(1, [])

    def program(self, name, code):
        path = self.bin / name
        path.write_text("#!/bin/sh\nset -eu\n" + code + "\n")
        path.chmod(0o755)

    def page(self, number, releases):
        (self.root / f"page-{number}").write_text(json.dumps(releases))

    def install(self, *, ok=True, **env):
        # 从标准输入执行，和 curl ... | sh 一致。
        p = subprocess.run(["/bin/sh"], timeout=30, input=(HERE / "install.sh").read_text(), text=True,
                           capture_output=True, env={**self.env, **env})
        self.assertEqual(p.returncode == 0, ok, p.stdout + p.stderr)
        return self.log.read_text().splitlines(), p.stderr

    def test_shell_variable_boundaries(self):
        # macOS 的 /bin/sh 在某些 locale 下会把紧跟变量的中文标点读成变量名的一部分。
        for line in (HERE / "install.sh").read_text().splitlines():
            if not line.lstrip().startswith("#"):
                self.assertNotRegex(line, r"\$[A-Za-z_0-9]+[^\x00-\x7f]")

    def test_default(self):
        self.page(1, [release("v0.9.9")] + [release("app-v9.0.0")] * 99)
        self.page(2, [release("desktop-v8.0.0"), release("v4.0.0", draft=True),
                      release("v2.0.0", prerelease=True), release("v1.0.0-rc.1"),
                      release("v0.10.3"), release("v0.11.0", assets=[asset(ARCHIVE)]),
                      release("v0.10.2"), release("v3.0.0", assets=[]),
                      release("v1.2.3/other"), release("v1.1.0", assets=[
                          asset(ARCHIVE), asset(ARCHIVE + ".sha256", "starter")])])
        urls, _ = self.install()
        url = DOWNLOAD + "v0.10.3/" + ARCHIVE
        self.assertEqual(urls, [API + "1", API + "2", url, url + ".sha256"])
        self.assertEqual(self.commands.read_text().splitlines(), [
            "--version", f"local init --home {self.home} --pg-bin /fake/pg",
            f"local service install --home {self.home}"])

    def test_first_page_winner_survives_empty_last_page(self):
        self.page(1, [release("v1.0.0")] + [release("v0.99.99")] * 99)
        self.page(2, [])
        urls, _ = self.install()
        self.assertEqual(urls[2], DOWNLOAD + "v1.0.0/" + ARCHIVE)

    def test_macos_arm64(self):
        self.program("uname", 'case "$1" in -s) echo Darwin;; -m) echo arm64;; esac')
        mac = "ip-runtime-aarch64-apple-darwin.tar.gz"
        for suffix in ("", ".sha256"):
            (self.root / (ARCHIVE + suffix)).rename(self.root / (mac + suffix))
        self.page(1, [release("v1.0.0"), release("v0.9.0", assets=[asset(mac), asset(mac + ".sha256")])])
        urls, _ = self.install()
        self.assertEqual(urls[1], DOWNLOAD + "v0.9.0/" + mac)

    def macos_runtime(self):
        # 用模拟的 Intel 安装包核对 0.8.0 兼容路径，绝不调用当前用户的 launchctl。
        self.program("uname", 'case "$1" in -s) echo Darwin;; -m) echo x86_64;; esac')
        self.program("ip", r'''
echo "$*" >> "$FIXTURE/commands"
case "$*" in
  --version) echo "ip 0.8.0" ;;
  *--print) echo "Label=${TEST_LABEL:-tech.openip.runtime}"
            if [ -n "${HAS_LOCALE:-}" ]; then echo "EnvironmentVariables.LC_ALL=en_US.UTF-8"; fi ;;
esac
''')
        self.program("plutil", r'''
case "$1" in
  -lint) test -s "$2" ;;
  -extract) grep "^$2=" "$4" | cut -d= -f2 | grep . ;;
  -insert) echo "$2=$4" >> "$5" ;;
  *) exit 42 ;;
esac
''')
        self.program("launchctl", r'''
echo "launchctl $1" >> "$FIXTURE/commands"
case "$1" in
  print) test -n "${ALREADY_RUNNING:-}" && test ! -e "$FIXTURE/unloaded" ;;
  bootout)
    test -n "${ALREADY_RUNNING:-}"
    touch "$FIXTURE/unloaded"
    mkdir -p "$IP_HOME/pg/data"
    touch "$IP_HOME/pg/data/postmaster.pid"
    ;;
  bootstrap)
    test ! -e "$IP_HOME/pg/data/postmaster.pid"
    grep -qx 'EnvironmentVariables.LC_ALL=en_US.UTF-8' "$3"
    ;;
  *) exit 43 ;;
esac
''')
        self.program("sleep", 'echo "waiting for postgres" >> "$FIXTURE/commands"; rm "$IP_HOME/pg/data/postmaster.pid"')
        subprocess.run(["sh", HERE / "package.sh", "x86_64-apple-darwin", self.bin / "ip",
                        self.bin / "ip", self.root], check=True, stdout=subprocess.DEVNULL)

    def test_legacy_launch_agent_gets_locale_before_first_load_and_upgrade(self):
        self.macos_runtime()
        self.install(IP_VERSION="v0.8.0")
        self.assertIn("launchctl bootstrap", self.commands.read_text())
        self.assertNotIn("launchctl bootout", self.commands.read_text())
        self.commands.write_text("")
        (self.home / "local.json").write_text("keep")
        self.install(IP_VERSION="v0.8.0", ALREADY_RUNNING="yes")
        self.assertEqual(self.commands.read_text().splitlines()[-6:], [
            "launchctl print", "launchctl bootout", "launchctl print", "waiting for postgres",
            "launchctl print", "launchctl bootstrap",
        ])
        self.assertEqual((self.home / "local.json").read_text(), "keep")

    def test_launch_agent_uses_native_installer_when_locale_present(self):
        self.macos_runtime()
        self.install(IP_VERSION="v0.8.0", HAS_LOCALE="yes")
        self.assertIn(f"local service install --home {self.home}", self.commands.read_text().splitlines())
        self.assertNotIn("launchctl", self.commands.read_text())

    def test_macos_no_service_leaves_launchd_alone(self):
        self.macos_runtime()
        self.install(IP_VERSION="v0.8.0", IP_NO_SERVICE="1")
        self.assertNotIn("local service", self.commands.read_text())
        self.assertNotIn("launchctl", self.commands.read_text())

    def test_legacy_unexpected_label_never_replaces_agent(self):
        self.macos_runtime()
        self.install(ok=False, IP_VERSION="v0.8.0", TEST_LABEL="other.app")
        self.assertNotIn("launchctl", self.commands.read_text())

    def test_no_runtime(self):
        self.page(1, [release("app-v0.8.2"), release("desktop-v0.0.1"),
                      release("v1.0.0", assets=[asset(ARCHIVE + ".sha256")])])
        urls, error = self.install(ok=False)
        self.assertEqual(urls, [API + "1"])
        self.assertIn(TARGET, error)
        self.assertFalse(self.home.exists())

    def test_bad_api_does_not_install_partial_result(self):
        self.page(1, [release("v1.0.0")] * 100)
        for invalid in (None, "not json", '{"message":"rate limited"}'):
            with self.subTest(invalid=invalid):
                if invalid is not None:
                    (self.root / "page-2").write_text(invalid)
                _, error = self.install(ok=False)
                self.assertIn("IP_VERSION", error)
                self.assertFalse(self.home.exists())

    def test_wget_and_missing_python(self):
        # 只暴露 wget，不改系统命令。没有 Python 时仍可按指定版本安装。
        checksum = "sha256sum" if shutil.which("sha256sum") else "shasum"
        for tool in ("id", "tar", "gzip", "git", "cut", "tr", "cp", "mkdir",
                     "chmod", "mktemp", "rm", "mv", checksum):
            (self.bin / tool).symlink_to(shutil.which(tool))
        (self.bin / "curl").rename(self.bin / "wget")
        self.env["PATH"] = str(self.bin)
        urls, error = self.install(ok=False)
        self.assertIn("python3", error)
        self.assertEqual(urls, [])
        self.assertFalse(self.home.exists())
        self.install(IP_VERSION="v1.0.0")
        self.log.write_text("")
        (self.bin / "python3").symlink_to(shutil.which("python3"))
        self.page(1, [release("v1.0.0")])
        urls, _ = self.install()
        self.assertEqual(urls[1], DOWNLOAD + "v1.0.0/" + ARCHIVE)

    def test_pin_and_mirror_skip_discovery(self):
        self.program("python3", "exit 1")
        urls, _ = self.install(IP_VERSION="v0.8.0", IP_NO_SERVICE="1")
        url = DOWNLOAD + "v0.8.0/" + ARCHIVE
        self.assertEqual(urls, [url, url + ".sha256"])
        self.assertNotIn("service", self.commands.read_text())
        (self.home / "local.json").write_text("keep")
        self.commands.write_text("")
        self.log.write_text("")
        urls, _ = self.install(IP_VERSION="v0.8.0", IP_DOWNLOAD_BASE="file:///mirror")
        self.assertEqual(urls, ["file:///mirror/" + ARCHIVE, "file:///mirror/" + ARCHIVE + ".sha256"])
        self.assertEqual((self.home / "local.json").read_text(), "keep")
        self.assertEqual(self.commands.read_text().splitlines(), [
            "--version", f"local service install --home {self.home}",
            f"local service restart --home {self.home}"])

    def test_real_file_mirror(self):
        (self.bin / "curl").unlink()
        self.program("python3", "exit 1")
        self.install(IP_DOWNLOAD_BASE=self.root.as_uri(), IP_NO_SERVICE="1")
        self.assertTrue((self.home / "app/bin/tcms").is_file())

    def test_checksum_failure_preserves_existing_app(self):
        self.page(1, [release("v1.2.3")])
        (self.home / "app").mkdir(parents=True)
        old = self.home / "app/ip"
        old.write_text("old")
        (self.root / ARCHIVE).write_text("corrupt")
        _, error = self.install(ok=False)
        self.assertIn("校验和对不上", error)
        self.assertEqual(old.read_text(), "old")
        self.assertEqual(self.commands.read_text(), "")


if __name__ == "__main__":
    unittest.main()
