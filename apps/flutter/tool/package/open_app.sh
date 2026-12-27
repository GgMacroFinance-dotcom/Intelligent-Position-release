#!/bin/sh
# Linux：在虚拟屏幕里打开 App，过 15 秒还在跑、没有没接住的异常就算打开了，再关掉。
#
#   open_app.sh <App 程序> [截图存到.png]
#
# 要 xvfb、dbus、gnome-keyring：没有 Secret Service 时 App 读不出存的东西。钥匙串放临时目录，不碰自己的。
set -eu
app="$1"; shot="${2:-}"
home="$(mktemp -d)"; log="$home/app.log"
trap 'rm -rf "$home"' EXIT
export app shot log HOME="$home" XDG_DATA_HOME="$home/data" XDG_CONFIG_HOME="$home/config"
# shellcheck disable=SC2016 # 里面的变量由内层的 sh 展开
xvfb-run -a -s "-screen 0 1280x800x24" dbus-run-session -- sh -eu -c '
  echo test | gnome-keyring-daemon --unlock --components=secrets > /dev/null
  "$app" > "$log" 2>&1 & pid=$!
  sleep 15
  kill -0 "$pid" || { cat "$log"; echo "App 自己退出了"; exit 1; }
  if [ -n "$shot" ]; then import -window root "$shot"; fi
  kill "$pid"
  wait "$pid" || true
'
if grep -A 10 "Unhandled Exception" "$log"; then echo "App 有没接住的异常"; exit 1; fi
echo "App 打开了 15 秒，没有自己退出"
