#!/usr/bin/env bash
# 编、跑、测桌面版（ToC）。后面接平常给 flutter 的参数，它把 product/personal.env 里的身份带给 Dart 和各系统的原生工程：
#
#   tool/personal.sh run -d linux
#   tool/personal.sh build macos --release
#   tool/personal.sh test integration_test/local_mode_test.dart -d linux
#
# 直接用 flutter 编出来的是 ToB 的 App，两个是各自独立的产品（docs/ip/desktop.md 4.5）。
set -euo pipefail

cd "$(dirname "$0")/.."
product=product/personal.env
# shellcheck source=/dev/null
. "$product"
export IP_PRODUCT
# macOS 的工程（macos/Runner/Configs/AppInfo.xcconfig）从这几个拿。
export FLUTTER_XCODE_IP_NAME="$IP_NAME" FLUTTER_XCODE_IP_FILE_NAME="$IP_FILE_NAME" FLUTTER_XCODE_IP_APP_ID="$IP_APP_ID"
extra=(--dart-define-from-file="$product")
if [ "$1" = build ]; then extra+=(--build-name="$IP_VERSION"); fi
exec flutter "$@" "${extra[@]}"
