#!/usr/bin/env bash
# App 和内核共用一个版本号（docs/ip/desktop.md 4.2）。
#
#   tool/package/version.sh           核对几处写的一样，打印版本号；不一样就失败
#   tool/package/version.sh 0.9.1     把几处一起改成 0.9.1
set -euo pipefail

app="$(cd "$(dirname "$0")/../.." && pwd)"
rust="$app/../../rust"

pubspec() { sed -n 's/^version: *\([0-9.]*\).*/\1/p' "$app/pubspec.yaml"; }
dart() { sed -n "s/^const kAppVersion = '\(.*\)';.*/\1/p" "$app/lib/src/version.dart"; }
# [workspace.package] 里的 version 是文件里第一个顶格写的。
kernel() { sed -n 's/^version = "\(.*\)"$/\1/p' "$rust/Cargo.toml" | head -n 1; }

if [ $# -gt 0 ]; then
  new="$1"
  [[ "$new" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "版本号要写成 1.2.3：$new" >&2; exit 2; }
  # -i.bak 是 GNU 和 BSD 的 sed 都认的写法。
  sed -i.bak "s/^version: *[0-9.]*/version: $new/" "$app/pubspec.yaml"
  sed -i.bak "s/^const kAppVersion = '.*';/const kAppVersion = '$new';/" "$app/lib/src/version.dart"
  sed -i.bak "s/^version = \".*\"$/version = \"$new\"/" "$rust/Cargo.toml"
  rm -f "$app/pubspec.yaml.bak" "$app/lib/src/version.dart.bak" "$rust/Cargo.toml.bak"
  # 只改锁文件里我们自己这些 crate 的版本，不升级依赖。
  (cd "$rust" && cargo update --workspace --offline --quiet)
fi

version="$(pubspec)"
if [ -z "$version" ] || [ "$(dart)" != "$version" ] || [ "$(kernel)" != "$version" ]; then
  echo "版本号不一致：pubspec.yaml 是 $version，version.dart 是 $(dart)，rust/Cargo.toml 是 $(kernel)" >&2
  echo "用 tool/package/version.sh <版本号> 一起改" >&2
  exit 1
fi
echo "$version"
