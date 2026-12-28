#!/bin/bash
# 老用户升级测试（docs/ip/desktop.md 4.4）：装旧版（开着 App Sandbox）、配对、挪窗口，再原地换成新版，
# 看新版是不是带着同一个令牌连上同一台主机、窗口还在原处。主机是假的（fake_host.py）。
#
# 用法：upgrade_test.sh <旧版 .app> <新版 .app> <截图目录>
# 会动 /Applications、登录钥匙串和这个 App 的偏好设置，只在 CI 的一次性机器上跑。
# 新版要和旧版用同一个 Developer ID 签名：钥匙串按签名认 App，临时签名的包读不到旧版存的令牌。
set -euo pipefail

[ "${CI:-}" = true ] || { echo "只在 CI 上跑" >&2; exit 2; }
old="$1" new="$2" shots="$3"
here="$(cd "$(dirname "$0")" && pwd)"
id=dev.intelligentposition.ipApp
app=/Applications/intelligent-position.app
port=17878
work="$(mktemp -d)"
mkdir -p "$shots"

shot() { screencapture -x "$shots/$1.png" || true; }
keys() { osascript -e "tell application \"System Events\" to $1"; sleep 1; }
quit_app() { osascript -e "tell application id \"$id\" to quit" || true; for _ in $(seq 20); do pgrep -f "$app/" > /dev/null || return 0; sleep 0.5; done; pkill -f "$app/"; sleep 1; }
start_app() { open "$app"; for _ in $(seq 40); do pgrep -f "$app/" > /dev/null && break; sleep 0.5; done; sleep 8; osascript -e "tell application id \"$id\" to activate"; sleep 1; }
window() { osascript -e 'tell application "System Events" to tell process "intelligent-position" to get {position, size} of window 1'; }
install() { rm -rf "$app"; ditto "$1" "$app"; codesign -dvv "$app" 2>&1 | grep -E 'Identifier|Authority=Dev|Signature' || true; }

python3 "$here/fake_host.py" "$port" "$work/host.log" &
trap 'kill %1' EXIT

echo "== 旧版"
install "$old"
start_app
shot 1-old
test -d "$HOME/Library/Containers/$id" || { echo "旧版没有沙箱容器，测不了"; exit 1; }
# 整条配对链接贴进第一个输入框，App 自己拆成地址和配对码；再到配对码那格按回车，确认对话框里点“连接”。
printf 'http://127.0.0.1:%s/#/pair/123456' "$port" | pbcopy
keys 'key code 48'
keys 'keystroke "v" using command down'
keys 'key code 48'
shot 2-old-filled
keys 'key code 36'
keys 'key code 48'
keys 'key code 48'
shot 3-old-confirm
keys 'key code 36'
sleep 3
shot 4-old-paired
grep -q '^pair$' "$work/host.log" && grep -q '^ws upgrade-test-token$' "$work/host.log" || { echo "旧版没配对上"; cat "$work/host.log"; exit 1; }
osascript -e "tell application \"System Events\" to tell process \"intelligent-position\"
  set position of window 1 to {60, 33}
  set size of window 1 to {950, 640}
end tell"
sleep 1
# 贴着菜单栏放：CI 的屏幕矮，放低了系统恢复窗口时会往上挪，和搬没搬过来无关。
before="$(window)"
quit_app
echo "旧版窗口：$before"

# 新版不在沙箱里，直接读旧容器里的偏好文件；App 退出后系统（cfprefsd）过一会儿才把最后的窗口位置写进去。
# 真人退出旧版、换上新版不会这么快，所以等它写完再换。
prefs="$HOME/Library/Containers/$id/Data/Library/Preferences/$id.plist"
saved() { python3 -c 'import plistlib, sys; print(plistlib.load(open(sys.argv[1], "rb")).get("NSWindow Frame IPMainWindow", ""))' "$prefs" 2>&1 | tail -1; }
for i in $(seq 0 60); do
  frame="$(saved)"
  [ "$i" -gt 0 ] || echo "刚退出时文件里的窗口：$frame"
  [[ "$frame" == "60 "*" 950 640 "* ]] && break
  sleep 0.5
done
echo "等了 $((i / 2)) 秒，文件里的窗口：$frame"

echo "== 新版"
: > "$work/host.log"
install "$new"
start_app
shot 5-new
after="$(window)"
echo "新版窗口：$after"
cat "$work/host.log"
quit_app
grep -q '^ws upgrade-test-token$' "$work/host.log" || { echo "新版没带着旧令牌连上"; exit 1; }
[ "$before" = "$after" ] || { echo "窗口位置没搬过来"; exit 1; }
echo "升级测试通过"
