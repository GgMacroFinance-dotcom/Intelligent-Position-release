#!/usr/bin/env bash
# 把 packs/ 下的每个目录打成一个 I.P. 包（.ipctx）。不连数据库，要 git。
#   packs/build.sh <输出目录>
# IP_BIN 指到编好的 ip，默认 rust/target/release/ip。
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
IP=${IP_BIN:-$HERE/../rust/target/release/ip}
OUT=${1:?要写输出目录}
mkdir -p "$OUT"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

pack() { # 目录 包的名字 来源id（发布以后不能改：改了用户再导入时认不出是同一个来源） 其余参数
  local dir=$1 name=$2 source=$3
  shift 3
  cp -r "$HERE/$dir/context" "$WORK/$dir"
  git -C "$WORK/$dir" init -q
  git -C "$WORK/$dir" add -A
  git -C "$WORK/$dir" -c user.name=pack -c user.email=pack@example.com commit -qm "$name"
  "$IP" export --config "$HERE/$dir/ip.yaml" --context "$WORK/$dir" --source-id "$source" \
    --name "$name" --out "$OUT/$dir.ipctx" "$@"
}

pack office 办公 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a01
pack macro 宏观研究 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a02 \
  --tool-purpose "macro=取美国和中国的宏观数据（利率、国债、CPI、PMI 等），没有它宏观研究员取不到数" \
  --tool-homepage "macro=https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/tree/main/macro-mcp"
pack math 初中数学 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a03
pack seo SEO 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a04
pack legal 法律助理 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a05
pack counsel 公司法务 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a06
pack post-training 模型后训练 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a07
pack ai-infra "AI Infra" 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a08
pack finance 财务 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a09
pack ops 运维测试 7a0f8f0e-6b1f-4a53-9c0d-2f6f3c1c5a0a
