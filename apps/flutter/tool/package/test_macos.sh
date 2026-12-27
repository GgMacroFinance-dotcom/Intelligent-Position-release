#!/usr/bin/env bash
# 从 dmg 装到“应用程序”、打开、查内核、删掉。只在一次性的机器上跑。
#
#   tool/package/test_macos.sh <dmg> <版本号>
set -euo pipefail

dmg="$1"; version="$2"
here="$(cd "$(dirname "$0")" && pwd)"
app=/Applications/intelligent-position.app
data="$HOME/Library/Application Support/OpenIP"
test ! -e "$app"

mount="$(mktemp -d)"
hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$dmg" > /dev/null
ditto "$mount/intelligent-position.app" "$app"
hdiutil detach "$mount" > /dev/null

codesign --verify --deep --strict "$app"
plist() { /usr/libexec/PlistBuddy -c "Print :$1" "$app/Contents/Info.plist"; }
test "$(plist CFBundleShortVersionString)" = "$version"
test "$(plist LSMinimumSystemVersion)" = 13.0
for program in "$app/Contents/Helpers/ip" "$app/Contents/MacOS/intelligent-position"; do
  lipo "$program" -verify_arch arm64 x86_64
done
# 内核的两种架构都要写明最低 13.0，不然在旧系统上报的错没人看得懂。
test "$(vtool -show-build "$app/Contents/Helpers/ip" | grep -c 'minos 13.0')" = 2
python3 "$here/check_kernel.py" "$app/Contents/Helpers/ip" "$version"

"$app/Contents/MacOS/intelligent-position" & pid=$!
sleep 15
kill -0 "$pid" || { echo "App 自己退出了"; exit 1; }
kill "$pid"
wait "$pid" || true
echo "App 打开了 15 秒，没有自己退出"

mkdir -p "$data" && echo keep > "$data/marker"
rm -rf "$app"
test "$(cat "$data/marker")" = keep
echo "装、打开、查内核、删掉都对，数据目录还在"
