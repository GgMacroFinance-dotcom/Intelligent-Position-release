#!/usr/bin/env bash
# 桌面版（ToC）的版本号：App 和它带的内核（`ip desktop`）共用一个，和 ToB 的 App、内核都无关（docs/ip/desktop.md 4.2）。
#
#   tool/package/version.sh           核对两处写的一样，打印版本号；不一样就失败
#   tool/package/version.sh 0.0.2     把两处一起改成 0.0.2
set -euo pipefail

app="$(cd "$(dirname "$0")/../.." && pwd)"
product="$app/product/personal.env"
kernel="$app/../../rust/crates/ip-server/src/desktop/mod.rs"

in_product() { sed -n 's/^IP_VERSION="\(.*\)"$/\1/p' "$product"; }
in_kernel() { sed -n 's/^pub const VERSION: &str = "\(.*\)";$/\1/p' "$kernel"; }

if [ $# -gt 0 ]; then
  new="$1"
  [[ "$new" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "版本号要写成 1.2.3：$new" >&2; exit 2; }
  # -i.bak 是 GNU 和 BSD 的 sed 都认的写法。
  sed -i.bak "s/^IP_VERSION=\".*\"$/IP_VERSION=\"$new\"/" "$product"
  sed -i.bak "s/^pub const VERSION: &str = \".*\";$/pub const VERSION: \&str = \"$new\";/" "$kernel"
  rm -f "$product.bak" "$kernel.bak"
fi

version="$(in_product)"
if [ -z "$version" ] || [ "$(in_kernel)" != "$version" ]; then
  echo "版本号不一致：product/personal.env 是 $version，内核的 desktop::VERSION 是 $(in_kernel)" >&2
  echo "用 tool/package/version.sh <版本号> 一起改" >&2
  exit 1
fi
echo "$version"
