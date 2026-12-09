#!/bin/sh
# 安装 I.P. 本机运行环境：下载内核（ip）和团队上下文系统（tcms），需要时下载 PostgreSQL，
# 初始化，再装成登录后自动起的后台服务。说明见 docs/ip/local-runtime.md。
#
#   curl -fsSL https://raw.githubusercontent.com/GgMacroFinance-dotcom/Intelligent-Position-release/main/rust/deploy/local/install.sh | sh
#
# 可用环境变量：
#   IP_HOME         装在哪，默认 ~/.ip
#   IP_VERSION      装哪个版本（发布的 tag，如 v0.8.0），默认最新
#   IP_DOWNLOAD_BASE 从别处下载安装包（镜像，或本机测试用的 file:// 目录），里面要有 ip-runtime-<平台>.tar.gz 和 .sha256
#   IP_PG_BIN       用已经装好的 PostgreSQL（14 以上）的 bin 目录，不下载
#   IP_PG_VERSION   下载哪个版本的 PostgreSQL（theseus-rs/postgresql-binaries 的 tag），默认它的最新版
#   IP_NO_SERVICE=1 只安装、初始化，不装成后台服务
#
# 同一台电脑再运行一次就是升级：换掉程序，数据和配置不动，重启后台服务。
set -eu

REPO="GgMacroFinance-dotcom/Intelligent-Position-release"
PG_REPO="theseus-rs/postgresql-binaries"
IP_HOME="${IP_HOME:-$HOME/.ip}"

say() { printf '%s\n' "$*"; }
die() { printf '安装失败：%s\n' "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }

if [ "$(id -u)" = "0" ]; then
  die "不要用 root 运行。PostgreSQL 不允许以 root 初始化；本机运行环境装在当前用户名下，不需要 sudo"
fi

os="$(uname -s)"
arch="$(uname -m)"
case "$arch" in
  x86_64|amd64) arch=x86_64 ;;
  arm64|aarch64) arch=aarch64 ;;
  *) die "不支持的 CPU 架构 $arch" ;;
esac
case "$os" in
  Linux) target="$arch-unknown-linux-gnu" ;;
  Darwin) target="$arch-apple-darwin" ;;
  MINGW*|MSYS*|CYGWIN*) die "Windows 请先装 WSL2（wsl --install），在 WSL 的 Ubuntu 里运行这个脚本" ;;
  *) die "不支持的系统 $os" ;;
esac

if has curl; then
  fetch() { curl -fsSL --retry 3 -o "$2" "$1"; }
  fetch_stdout() { curl -fsSL --retry 3 "$1"; }
elif has wget; then
  fetch() { wget -q -O "$2" "$1"; }
  fetch_stdout() { wget -q -O - "$1"; }
else
  die "要 curl 或 wget"
fi
has tar || die "要 tar"
has git || die "要 git（团队上下文仓库是一个 git 仓库）。macOS 上运行 xcode-select --install，Linux 上用包管理器装"

if has sha256sum; then
  sha256() { sha256sum "$1" | cut -d' ' -f1; }
elif has shasum; then
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
  die "要 sha256sum 或 shasum 校验下载的文件"
fi

# 下载 $1 到 $2，并用同名的 .sha256 文件校验；对不上就停。
fetch_verified() {
  fetch "$1" "$2" || die "下载失败：$1"
  fetch "$1.sha256" "$2.sha256" || die "下载校验和失败：$1.sha256"
  want="$(cut -d' ' -f1 < "$2.sha256" | tr -d '\r\n')"
  got="$(sha256 "$2")"
  [ -n "$want" ] && [ "$want" = "$got" ] || die "校验和对不上：$1（期望 $want，实际 $got）"
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM

mkdir -p "$IP_HOME"
chmod 700 "$IP_HOME"

# 1. 内核和团队上下文系统。
if [ -n "${IP_DOWNLOAD_BASE:-}" ]; then
  base="$IP_DOWNLOAD_BASE"
elif [ -n "${IP_VERSION:-}" ]; then
  base="https://github.com/$REPO/releases/download/$IP_VERSION"
else
  base="https://github.com/$REPO/releases/latest/download"
fi
say "下载 I.P.（$target）……"
fetch_verified "$base/ip-runtime-$target.tar.gz" "$tmp/ip.tar.gz"
rm -rf "$IP_HOME/app.new"
mkdir -p "$IP_HOME/app.new"
tar -xzf "$tmp/ip.tar.gz" -C "$IP_HOME/app.new" --strip-components=1
[ -x "$IP_HOME/app.new/bin/ip" ] && [ -x "$IP_HOME/app.new/bin/tcms" ] || die "安装包里没有 bin/ip 或 bin/tcms"
rm -rf "$IP_HOME/app.old"
[ -d "$IP_HOME/app" ] && mv "$IP_HOME/app" "$IP_HOME/app.old"
mv "$IP_HOME/app.new" "$IP_HOME/app"
rm -rf "$IP_HOME/app.old"
ip="$IP_HOME/app/bin/ip"
say "✓ $("$ip" --version)"

# 已经初始化过：这是升级，重启后台服务就好。
if [ -f "$IP_HOME/local.json" ]; then
  if [ "${IP_NO_SERVICE:-}" != "1" ]; then
    "$ip" local service install --home "$IP_HOME"
    "$ip" local service restart --home "$IP_HOME"
  fi
  say "✓ 升级完成。数据和配置没动。"
  exit 0
fi

# 2. PostgreSQL：用现成的（14 以上），没有就下载一份只给这里用的。
pg_bin="${IP_PG_BIN:-}"
if [ -z "$pg_bin" ] && has pg_config; then
  major="$(pg_config --version | sed -n 's/^PostgreSQL \([0-9][0-9]*\).*/\1/p')"
  dir="$(pg_config --bindir)"
  if [ -n "$major" ] && [ "$major" -ge 14 ] && [ -x "$dir/postgres" ] && [ -x "$dir/initdb" ]; then
    pg_bin="$dir"
  fi
fi
if [ -z "$pg_bin" ]; then
  pg_version="${IP_PG_VERSION:-}"
  if [ -z "$pg_version" ]; then
    pg_version="$(fetch_stdout "https://api.github.com/repos/$PG_REPO/releases/latest" \
      | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)"
    [ -n "$pg_version" ] || die "查不到 PostgreSQL 的最新版本，用 IP_PG_VERSION 指定（如 17.6.0），或用 IP_PG_BIN 指向已装好的"
  fi
  say "下载 PostgreSQL $pg_version……"
  fetch_verified "https://github.com/$PG_REPO/releases/download/$pg_version/postgresql-$pg_version-$target.tar.gz" "$tmp/pg.tar.gz"
  rm -rf "$IP_HOME/pgsql"
  mkdir -p "$IP_HOME/pgsql"
  tar -xzf "$tmp/pg.tar.gz" -C "$IP_HOME/pgsql" --strip-components=1
  pg_bin="$IP_HOME/pgsql/bin"
fi
say "✓ PostgreSQL：$pg_bin"

# 3. 初始化、装成后台服务。
"$ip" local init --home "$IP_HOME" --pg-bin "$pg_bin"
if [ "${IP_NO_SERVICE:-}" != "1" ]; then
  "$ip" local service install --home "$IP_HOME"
fi

say ""
say "装好了。把 $IP_HOME/app/bin 加进 PATH 就能直接用 ip 命令（zsh 写进 ~/.zprofile，bash 写进 ~/.profile）："
say "  export PATH=\"$IP_HOME/app/bin:\$PATH\""
say "还差一步：把模型的 key 填进 $IP_HOME/secrets.env（默认 GLM_API_KEY），几秒后自动启动。"
