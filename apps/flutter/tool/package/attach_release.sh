#!/usr/bin/env bash
# 把一个目录里的安装包挂到 GitHub Release 上。只在发布用的工作流里跑（flutter.yml、app-release.yml），要 GH_TOKEN。
#
#   tool/package/attach_release.sh <目录>
#
# 打 app-v* 标签时挂到同名 Release；还没有就建草稿，发布说明由维护者定稿后再公开。几个 job 可能同时在建，建失败就再查一次。
# 手动触发时看 RELEASE_TAG：挂到那个已有的 Release（比如标签打得早、当时还没有这个平台的包），不新建。
set -euo pipefail

[ $# -eq 1 ] || { echo "用法：$0 <目录>" >&2; exit 2; }
if [ "$GITHUB_REF_TYPE" = tag ]; then
  tag="$GITHUB_REF_NAME"
else
  tag="${RELEASE_TAG:-}"
fi
case "$tag" in
  app-v*) ;;
  *) echo "只认 app-v 开头的标签：$tag" >&2; exit 1 ;;
esac
if ! gh release view "$tag" > /dev/null 2>&1; then
  [ "$GITHUB_REF_TYPE" = tag ] || { echo "没有 $tag 这个 Release" >&2; exit 1; }
  gh release create "$tag" --draft --verify-tag --title "$tag" --notes "草稿，发布说明待补。" ||
    gh release view "$tag" > /dev/null
fi
gh release upload "$tag" "$1"/* --clobber
