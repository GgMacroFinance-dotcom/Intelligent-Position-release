#!/bin/sh
# 打本机运行环境的安装包（docs/ip/local-runtime.md 第 7 节）：发布工作流和本机测试都用它。
#
#   rust/deploy/local/package.sh <平台> <ip 可执行文件> <tcms 可执行文件> <输出目录>
#
# 输出 <输出目录>/ip-runtime-<平台>.tar.gz 和同名的 .sha256。包里：
#   bin/ip、bin/tcms
#   share/ip.example.yaml、share/examples/macro-data/、share/macro-mcp/（宏观取数的 MCP 服务器，要 node）
#   LICENSE、NOTICE-tcms（团队上下文系统是 MIT 许可）、install.sh
set -eu

[ $# -eq 4 ] || { echo "用法：$0 <平台> <ip> <tcms> <输出目录>" >&2; exit 2; }
target="$1"; ip="$2"; tcms="$3"; out="$4"
here="$(cd "$(dirname "$0")" && pwd)"
rust="$(cd "$here/../.." && pwd)"
repo="$(cd "$rust/.." && pwd)"

name="ip-runtime-$target"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT INT TERM
root="$stage/$name"
mkdir -p "$root/bin" "$root/share/examples" "$root/share/macro-mcp"

cp "$ip" "$root/bin/ip"
cp "$tcms" "$root/bin/tcms"
chmod 755 "$root/bin/ip" "$root/bin/tcms"
cp "$rust/ip.example.yaml" "$root/share/ip.example.yaml"
cp -R "$rust/examples/macro-data" "$root/share/examples/macro-data"
# macro-mcp 没有运行时依赖，只带运行要的文件。
cp "$repo/macro-mcp/package.json" "$repo/macro-mcp/README.md" "$root/share/macro-mcp/"
[ -f "$repo/macro-mcp/LICENSE" ] && cp "$repo/macro-mcp/LICENSE" "$root/share/macro-mcp/"
cp -R "$repo/macro-mcp/bin" "$repo/macro-mcp/src" "$root/share/macro-mcp/"
cp "$repo/LICENSE" "$root/LICENSE"
if [ -n "${TCMS_LICENSE:-}" ] && [ -f "$TCMS_LICENSE" ]; then
  cp "$TCMS_LICENSE" "$root/NOTICE-tcms"
fi
cp "$here/install.sh" "$root/install.sh"
chmod 755 "$root/install.sh"

mkdir -p "$out"
tar -czf "$out/$name.tar.gz" -C "$stage" "$name"
if command -v sha256sum >/dev/null 2>&1; then
  (cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
else
  (cd "$out" && shasum -a 256 "$name.tar.gz" > "$name.tar.gz.sha256")
fi
echo "$out/$name.tar.gz"
