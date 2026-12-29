#!/usr/bin/env bash
# 桌面版（ToC）：把内核放进 macOS 的 App，签名，打成 dmg（docs/ip/desktop.md 第 10 节）。先编好 App 和两种架构的内核：
#
#   for t in aarch64 x86_64; do
#     MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release --locked -p ip-cli --target $t-apple-darwin
#   done
#   tool/personal.sh build macos --release
#   tool/package/macos.sh <arm64 的 ip> <x86_64 的 ip> <签名身份> <输出的 dmg>
#
# 签名身份给 `-` 是临时签名：只能自己测，别人下载后系统会拦。给 Developer ID 时照公证的要求签（hardened runtime、时间戳），
# 公证另做。
set -euo pipefail

[ $# -eq 4 ] || { echo "用法：$0 <arm64 的 ip> <x86_64 的 ip> <签名身份> <输出的 dmg>" >&2; exit 2; }
arm64="$1"; x86_64="$2"; identity="$3"; dmg="$4"
flutter="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=/dev/null
. "$flutter/product/personal.env"
app="$flutter/build/macos/Build/Products/Release/$IP_FILE_NAME.app"

version="$("$flutter/tool/package/version.sh")"
mkdir -p "$app/Contents/Helpers" "$(dirname "$dmg")"
lipo -create "$arm64" "$x86_64" -output "$app/Contents/Helpers/ip"
chmod 755 "$app/Contents/Helpers/ip"
[ "$("$app/Contents/Helpers/ip" desktop --version)" = "ip-desktop $version" ] || { echo "内核不是 $version：重新编一遍" >&2; exit 1; }
cp "$flutter/../../LICENSE" "$app/Contents/Resources/LICENSE"
# 两种架构的依赖一样，收一次就行。
python3 "$flutter/tool/package/kernel_licenses.py" aarch64-apple-darwin "$app/Contents/Resources/LICENSES-kernel.txt"

options=(--force --sign "$identity")
if [ "$identity" = - ]; then
  # 临时签名没有团队号，开了 hardened runtime 会拒绝加载自己的框架，App 起不来。
  options+=(--timestamp=none)
else
  options+=(--timestamp --options runtime)
fi
# 从里往外签：框架和动态库、内核、最后是 App。内核不要任何权利。
find "$app/Contents/Frameworks" -depth \( -name '*.framework' -o -name '*.dylib' \) -print0 |
  xargs -0 -I{} codesign "${options[@]}" {}
codesign "${options[@]}" --identifier "$IP_APP_ID.kernel" "$app/Contents/Helpers/ip"
codesign "${options[@]}" --entitlements "$flutter/macos/Runner/Release.entitlements" "$app"
codesign --verify --deep --strict --verbose=2 "$app"

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/$IP_FILE_NAME.app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname "$IP_NAME" -srcfolder "$stage" -format UDZO -ov "$dmg"
[ "$identity" = - ] || codesign --force --timestamp --sign "$identity" "$dmg"
hdiutil verify "$dmg"
