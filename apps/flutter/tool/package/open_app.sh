#!/bin/sh
# Linux：在虚拟屏幕里打开 App，过 15 秒还在跑、没有没接住的异常就算打开了，再关掉。
# 给几个就在同一个桌面会话里同时打开几个：每个产品只开一个，不能把别的产品当成自己（docs/ip/desktop.md 4.5）。
#
#   open_app.sh <App 程序>...
#
# 要 xvfb、dbus、gnome-keyring：没有 Secret Service 时 App 读不出存的东西。钥匙串放临时目录，不碰自己的。
set -eu
home="$(mktemp -d)"
trap 'rm -rf "$home"' EXIT
export HOME="$home" XDG_DATA_HOME="$home/data" XDG_CONFIG_HOME="$home/config"
# shellcheck disable=SC2016 # 里面的变量由内层的 sh 展开
xvfb-run -a -s "-screen 0 1280x800x24" dbus-run-session -- sh -eu -c '
  echo test | gnome-keyring-daemon --unlock --components=secrets > /dev/null
  pids=""
  for app in "$@"; do
    "$app" > "$HOME/$(basename "$app").log" 2>&1 & pids="$pids $!"
    echo "$app"
  done
  sleep 15
  for pid in $pids; do
    kill -0 "$pid" || { cat "$HOME"/*.log; echo "App 自己退出了"; exit 1; }
  done
  for pid in $pids; do kill "$pid"; wait "$pid" || true; done
' sh "$@"
if grep -A 10 "Unhandled Exception" "$home"/*.log; then echo "App 有没接住的异常"; exit 1; fi
echo "$# 个 App 打开了 15 秒，没有自己退出"
