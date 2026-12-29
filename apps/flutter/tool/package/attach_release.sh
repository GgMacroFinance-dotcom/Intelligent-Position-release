#!/usr/bin/env bash
# 把一个目录里的安装包挂到 GitHub Release 上。只在发布用的工作流里跑（desktop-release.yml），要 GH_TOKEN。
#
#   tool/package/attach_release.sh <目录>
#
# 挂到同名 Release；还没有就建草稿，发布说明由维护者定稿后再公开。几个 job 可能同时在建，建失败就再查一次。
# 不当仓库的“最新 Release”：ToB 的主页链接和安装脚本都从那里取。公开草稿时也不要勾 Set as the latest release。
set -euo pipefail

[ $# -eq 1 ] || { echo "用法：$0 <目录>" >&2; exit 2; }
# shellcheck source=/dev/null
. "$(dirname "$0")/../../product/personal.env"
tag="$GITHUB_REF_NAME"
case "$GITHUB_REF_TYPE $tag" in
  "tag $IP_RELEASE_TAG"*) ;;
  *) echo "只认 $IP_RELEASE_TAG 开头的标签：$tag" >&2; exit 1 ;;
esac
if ! gh release view "$tag" > /dev/null 2>&1; then
  gh release create "$tag" --draft --latest=false --verify-tag --title "$IP_NAME $IP_VERSION" --notes "草稿，发布说明待补。" ||
    gh release view "$tag" > /dev/null
fi
gh release upload "$tag" "$1"/* --clobber
