#!/usr/bin/env bash
# 从 dmg 装到“应用程序”、打开、查内核、删掉。只在一次性的机器上跑。
#
#   tool/package/test_macos.sh <dmg> <版本号> [ToB 的 App 的 dmg]
#
# 给了第三个参数时先装 ToB 的 App 并让它开着：两个要能同时装、同时开，删掉桌面版不影响它（docs/ip/desktop.md 4.5）。
set -euo pipefail

dmg="$1"; version="$2"; other_dmg="${3:-}"
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=/dev/null
. "$here/../../product/personal.env"
app="/Applications/$IP_FILE_NAME.app"
other=/Applications/intelligent-position.app
data="$HOME/Library/Application Support/$IP_FILE_NAME"
test ! -e "$app"

install() { # <dmg> <App 的路径>
  mount="$(mktemp -d)"
  hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$1" > /dev/null
  ditto "$mount/$(basename "$2")" "$2"
  hdiutil detach "$mount" > /dev/null
}
if [ -n "$other_dmg" ]; then
  test ! -e "$other"
  install "$other_dmg" "$other"
  "$other/Contents/MacOS/intelligent-position" & other_pid=$!
fi
install "$dmg" "$app"

codesign --verify --deep --strict "$app"
plist() { /usr/libexec/PlistBuddy -c "Print :$1" "$app/Contents/Info.plist"; }
test "$(plist CFBundleShortVersionString)" = "$version"
test "$(plist CFBundleIdentifier)" = "$IP_APP_ID"
test "$(plist CFBundleDisplayName)" = "$IP_NAME"
test "$(plist LSMinimumSystemVersion)" = 13.0
for program in "$app/Contents/Helpers/ip" "$app/Contents/MacOS/$IP_FILE_NAME"; do
  lipo "$program" -verify_arch arm64 x86_64
done
# 内核的两种架构都要写明最低 13.0，不然在旧系统上报的错没人看得懂。
test "$(vtool -show-build "$app/Contents/Helpers/ip" | grep -c 'minos 13.0')" = 2
python3 "$here/check_kernel.py" "$app/Contents/Helpers/ip" "$version"

"$app/Contents/MacOS/$IP_FILE_NAME" & pid=$!
sleep 15
kill -0 "$pid" || { echo "App 自己退出了"; exit 1; }
kill "$pid"
wait "$pid" || true
echo "App 打开了 15 秒，没有自己退出"
if [ -n "$other_dmg" ]; then
  kill -0 "$other_pid" || { echo "ToB 的 App 退出了"; exit 1; }
fi

mkdir -p "$data" && echo keep > "$data/marker"
rm -rf "$app"
test "$(cat "$data/marker")" = keep
if [ -n "$other_dmg" ]; then
  kill -0 "$other_pid" || { echo "ToB 的 App 退出了"; exit 1; }
  codesign --verify --deep --strict "$other"
  kill "$other_pid"
  echo "和 ToB 的 App 同时装、同时开，互不影响"
fi
echo "装、打开、查内核、删掉都对，数据目录还在"
