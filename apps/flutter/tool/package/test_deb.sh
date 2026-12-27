#!/bin/sh
# 在干净的 Debian、Ubuntu 上装 .deb、打开、查内核、卸载。会装系统包、改系统，只在一次性的容器里以 root 跑：
#
#   docker run --rm -v "$PWD:/repo:ro" -v "$PWD/dist:/dist:ro" ubuntu:24.04 \
#     sh /repo/apps/flutter/tool/package/test_deb.sh /dist/intelligent-position_*.deb <版本号>
set -eu
deb="$1"; version="$2"
here="$(cd "$(dirname "$0")" && pwd)"
data="$HOME/.local/share/openip"
export DEBIAN_FRONTEND=noninteractive

apt-get update -qq
# 只装必需的依赖：缺了哪个，下面就打不开。
apt-get install -y -qq --no-install-recommends "$deb" > /dev/null
dpkg -s intelligent-position | grep -E '^(Version|Depends)'
if ldd /opt/intelligent-position/ip /opt/intelligent-position/ip_app /opt/intelligent-position/lib/*.so | grep 'not found'; then
  echo "少声明了依赖"; exit 1
fi
test -x /usr/bin/intelligent-position
test -f /usr/share/applications/dev.intelligent_position.ip_app.desktop

# 测试自己要的东西，装在查完依赖以后。
apt-get install -y -qq --no-install-recommends python3 xvfb xauth dbus gnome-keyring > /dev/null
python3 "$here/check_kernel.py" /opt/intelligent-position/ip "$version"
"$here/open_app.sh" intelligent-position

mkdir -p "$data" && echo keep > "$data/marker"
apt-get remove -y -qq intelligent-position
test ! -e /opt/intelligent-position
test ! -e /usr/bin/intelligent-position
test "$(cat "$data/marker")" = keep
echo "装、打开、查内核、卸载都对，数据目录还在"
