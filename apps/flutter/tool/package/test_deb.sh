#!/bin/sh
# 在干净的 Debian、Ubuntu 上装 .deb、打开、查内核、卸载。会装系统包、改系统，只在一次性的容器里以 root 跑：
#
#   docker run --rm -v "$PWD:/repo:ro" -v "$PWD/dist:/dist:ro" ubuntu:24.04 \
#     sh /repo/apps/flutter/tool/package/test_deb.sh /dist/*.deb <版本号>
set -eu
deb="$1"; version="$2"
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=/dev/null
. "$here/../../product/personal.env"
name="$(printf %s "$IP_FILE_NAME" | tr '[:upper:]' '[:lower:]')"
data="$HOME/.local/share/$name"
export DEBIAN_FRONTEND=noninteractive

apt-get update -qq
# 只装必需的依赖：缺了哪个，下面就打不开。
apt-get install -y -qq --no-install-recommends "$deb" > /dev/null
dpkg -s "$name" | grep -E '^(Version|Depends)'
if ldd "/opt/$name/ip" "/opt/$name/$name" | grep 'not found'; then
  echo "少声明了依赖"; exit 1
fi
test -x "/usr/bin/$name"
grep -Fx "Name=$IP_NAME" "/usr/share/applications/$IP_APP_ID.desktop"

# 测试自己要的东西，装在查完依赖以后。
apt-get install -y -qq --no-install-recommends python3 xvfb xauth dbus gnome-keyring > /dev/null
python3 "$here/check_kernel.py" "/opt/$name/ip" "$version"
"$here/open_app.sh" "$name"

mkdir -p "$data" && echo keep > "$data/marker"
apt-get remove -y -qq "$name"
test ! -e "/opt/$name"
test ! -e "/usr/bin/$name"
test "$(cat "$data/marker")" = keep
echo "装、打开、查内核、卸载都对，数据目录还在"
