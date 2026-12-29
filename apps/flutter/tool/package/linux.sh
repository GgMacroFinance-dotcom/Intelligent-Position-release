#!/usr/bin/env bash
# 把桌面版（ToC）的 App 和内核打成 AppImage 和 .deb（docs/ip/desktop.md 第 10 节）。先在同一种架构的机器上编好两样：
#
#   (cd rust && cargo build --release --locked -p ip-cli)
#   apps/flutter/tool/personal.sh build linux --release
#   apps/flutter/tool/package/linux.sh <内核 ip> <构建号> <输出目录>
#
# 要系统里有 cargo、python3、curl、dpkg-dev、file、desktop-file-utils。
set -euo pipefail

[ $# -eq 3 ] || { echo "用法：$0 <内核 ip> <构建号> <输出目录>" >&2; exit 2; }
kernel="$(realpath "$1")"; build="$2"
mkdir -p "$3"; out="$(realpath "$3")"
app="$(cd "$(dirname "$0")/../.." && pwd)"
packaging="$app/linux/packaging"
# shellcheck source=/dev/null
. "$app/product/personal.env"
id="$IP_APP_ID"
# 程序、.deb 的包、安装目录、数据目录都叫这个；.deb 的包名只能小写。
exe="$(printf %s "$IP_FILE_NAME" | tr '[:upper:]' '[:lower:]')"
fill() { sed -e "s|@IP_NAME@|$IP_NAME|g" -e "s|@IP_APP_ID@|$IP_APP_ID|g" -e "s|@EXECUTABLE@|$exe|g" "$packaging/$1"; }
version="$("$app/tool/package/version.sh")"

# 打 AppImage 的工具和它垫在最前面的运行时（都是 MIT），钉版本和校验和。
tool_version=1.9.0
runtime_version=20251108
case "$(uname -m)" in
  x86_64)
    flutter_arch=x64; deb_arch=amd64
    tool_sha=46fdd785094c7f6e545b61afcfb0f3d98d8eab243f644b4b17698c01d06083d1
    runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64)
    flutter_arch=arm64; deb_arch=arm64
    tool_sha=04f45ea45b5aa07bb2b071aed9dbf7a5185d3953b11b47358c1311f11ea94a96
    runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "不支持的架构：$(uname -m)" >&2; exit 1 ;;
esac
arch="$(uname -m)"

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
fetch() { # <地址> <校验和> <存到>
  curl -fsSL --retry 3 -o "$3" "$1"
  echo "$2  $3" | sha256sum --check --quiet
}

# 两种包里都一样的部分：App、内核、许可。
bundle="$stage/bundle"
cp -a "$app/build/linux/$flutter_arch/release/bundle" "$bundle"
# 编的时候忘了用 personal.sh，出来的是 ToB 的 App。
grep -qaF "$id" "$bundle/ip_app" || { echo "这不是桌面版：用 tool/personal.sh 重新编" >&2; exit 1; }
mv "$bundle/ip_app" "$bundle/$exe"
install -m 755 "$kernel" "$bundle/ip"
[ "$("$bundle/ip" desktop --version)" = "ip-desktop $version" ] || { echo "内核是 $("$bundle/ip" desktop --version)，应该是 $version：重新编一遍" >&2; exit 1; }
install -m 644 "$app/../../LICENSE" "$bundle/LICENSE"
python3 "$app/tool/package/kernel_licenses.py" "$(uname -m)-unknown-linux-gnu" "$bundle/LICENSES-kernel.txt"
icons="$app/macos/Runner/Assets.xcassets/AppIcon.appiconset"

# ---- .deb ----
root="$stage/deb"
opt="$root/opt/$exe"
mkdir -p "$root/DEBIAN" "$(dirname "$opt")" "$root/usr/bin" "$root/usr/share/applications" "$root/usr/share/doc/$exe"
cp -a "$bundle" "$opt"
ln -s "/opt/$exe/$exe" "$root/usr/bin/$exe"
fill app.desktop.in > "$root/usr/share/applications/$id.desktop"
install -m 644 "$app/../../LICENSE" "$root/usr/share/doc/$exe/copyright"
for size in 128 256 512; do
  install -D -m 644 "$icons/app_icon_$size.png" "$root/usr/share/icons/hicolor/${size}x$size/apps/$id.png"
done
fill postrm.in > "$root/DEBIAN/postrm"
chmod 755 "$root/DEBIAN/postrm"
# 依赖从可执行文件里算出来。包里自带的库（Flutter 引擎、插件）没有包信息，跳过。
# 算不出来的手写：libepoxy 运行时才打开 EGL 和 OpenGL；内核连模型要系统的根证书，没有时 ip desktop 起不来。
mkdir -p "$stage/shlibs/debian"
echo "Source: $exe" > "$stage/shlibs/debian/control"
depends="$(cd "$stage/shlibs" && dpkg-shlibdeps -O --ignore-missing-info -l"$opt/lib" \
  "$opt/$exe" "$opt/ip" "$opt"/lib/*.so 2> "$stage/shlibs.log" | sed -n 's/^shlibs:Depends=//p')"
[ -n "$depends" ] || { cat "$stage/shlibs.log" >&2; exit 1; }
depends="$depends, libegl1, libgl1, libgles2, ca-certificates"
cat > "$root/DEBIAN/control" <<CONTROL
Package: $exe
Version: $version-$build
Architecture: $deb_arch
Maintainer: Intelligent Position contributors
Homepage: https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release
Installed-Size: $(du -sk --exclude=DEBIAN "$root" | cut -f1)
Depends: $depends
Recommends: bubblewrap, gnome-keyring | org.freedesktop.secrets
Section: misc
Priority: optional
Description: AI-native organization on your own computer
 $IP_NAME: the app together with its local kernel. Agents run on
 this computer, or the app connects to a host you already have.
CONTROL
chmod -R u=rwX,go=rX "$root"
dpkg-deb --root-owner-group -Zxz --build "$root" "$out/${exe}_$version-${build}_$deb_arch.deb"

# ---- AppImage ----
dir="$stage/AppDir"
cp -a "$bundle" "$dir"
fill AppRun.in > "$dir/AppRun"
chmod 755 "$dir/AppRun"
fill app.desktop.in > "$dir/$id.desktop"
install -m 644 "$icons/app_icon_256.png" "$dir/$id.png"
ln -s "$id.png" "$dir/.DirIcon"
github=https://github.com/AppImage
fetch "$github/appimagetool/releases/download/$tool_version/appimagetool-$arch.AppImage" "$tool_sha" "$stage/appimagetool"
fetch "$github/type2-runtime/releases/download/$runtime_version/runtime-$arch" "$runtime_sha" "$stage/runtime"
chmod +x "$stage/appimagetool"
# 打包的机器上不一定有 FUSE，让工具先解开自己再跑。
ARCH="$arch" "$stage/appimagetool" --appimage-extract-and-run --no-appstream --runtime-file "$stage/runtime" \
  "$dir" "$out/$IP_FILE_NAME-$version-$build-linux-$flutter_arch.AppImage"

(cd "$out" && for f in *.deb *.AppImage; do sha256sum "$f" > "$f.sha256"; done && ls -l)
