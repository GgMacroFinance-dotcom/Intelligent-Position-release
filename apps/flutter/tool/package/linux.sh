#!/usr/bin/env bash
# 把 App 和内核打成 AppImage 和 .deb（docs/ip/desktop.md 第 10 节）。先在同一种架构的机器上编好两样：
#
#   (cd rust && cargo build --release --locked -p ip-cli)
#   (cd apps/flutter && flutter build linux --release)
#   apps/flutter/tool/package/linux.sh <内核 ip> <构建号> <输出目录>
#
# 要系统里有 cargo、python3、curl、dpkg-dev、file、desktop-file-utils。
set -euo pipefail

[ $# -eq 3 ] || { echo "用法：$0 <内核 ip> <构建号> <输出目录>" >&2; exit 2; }
kernel="$(realpath "$1")"; build="$2"
mkdir -p "$3"; out="$(realpath "$3")"
app="$(cd "$(dirname "$0")/../.." && pwd)"
packaging="$app/linux/packaging"
id=dev.intelligent_position.ip_app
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
install -m 755 "$kernel" "$bundle/ip"
[ "$("$bundle/ip" --version)" = "ip $version" ] || { echo "内核是 $("$bundle/ip" --version)，应该是 $version：重新编一遍" >&2; exit 1; }
install -m 644 "$app/../../LICENSE" "$bundle/LICENSE"
python3 "$app/tool/package/kernel_licenses.py" "$(uname -m)-unknown-linux-gnu" "$bundle/LICENSES-kernel.txt"
icons="$app/macos/Runner/Assets.xcassets/AppIcon.appiconset"

# ---- .deb ----
root="$stage/deb"
opt="$root/opt/intelligent-position"
mkdir -p "$root/DEBIAN" "$(dirname "$opt")" "$root/usr/bin" "$root/usr/share/applications" "$root/usr/share/doc/intelligent-position"
cp -a "$bundle" "$opt"
ln -s /opt/intelligent-position/ip_app "$root/usr/bin/intelligent-position"
install -m 644 "$packaging/$id.desktop" "$root/usr/share/applications/"
install -m 644 "$app/../../LICENSE" "$root/usr/share/doc/intelligent-position/copyright"
for size in 128 256 512; do
  install -D -m 644 "$icons/app_icon_$size.png" "$root/usr/share/icons/hicolor/${size}x$size/apps/$id.png"
done
install -m 755 "$packaging/postrm" "$root/DEBIAN/postrm"
# 依赖从可执行文件里算出来。包里自带的库（Flutter 引擎、插件）没有包信息，跳过。
# 算不出来的手写：libepoxy 运行时才打开 EGL 和 OpenGL；内核连模型要系统的根证书，没有时 ip desktop 起不来。
mkdir -p "$stage/shlibs/debian"
echo "Source: intelligent-position" > "$stage/shlibs/debian/control"
depends="$(cd "$stage/shlibs" && dpkg-shlibdeps -O --ignore-missing-info -l"$opt/lib" \
  "$opt/ip_app" "$opt/ip" "$opt"/lib/*.so 2> "$stage/shlibs.log" | sed -n 's/^shlibs:Depends=//p')"
[ -n "$depends" ] || { cat "$stage/shlibs.log" >&2; exit 1; }
depends="$depends, libegl1, libgl1, libgles2, ca-certificates"
cat > "$root/DEBIAN/control" <<CONTROL
Package: intelligent-position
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
 The Intelligent Position app together with its local kernel. Agents run on
 this computer, or the app connects to a host you already have.
CONTROL
chmod -R u=rwX,go=rX "$root"
dpkg-deb --root-owner-group -Zxz --build "$root" "$out/intelligent-position_$version-${build}_$deb_arch.deb"

# ---- AppImage ----
dir="$stage/AppDir"
cp -a "$bundle" "$dir"
install -m 755 "$packaging/AppRun" "$dir/AppRun"
# 桌面文件的 Exec 要指到包里有的程序。
sed 's/^Exec=.*/Exec=ip_app/' "$packaging/$id.desktop" > "$dir/$id.desktop"
install -m 644 "$icons/app_icon_256.png" "$dir/$id.png"
ln -s "$id.png" "$dir/.DirIcon"
github=https://github.com/AppImage
fetch "$github/appimagetool/releases/download/$tool_version/appimagetool-$arch.AppImage" "$tool_sha" "$stage/appimagetool"
fetch "$github/type2-runtime/releases/download/$runtime_version/runtime-$arch" "$runtime_sha" "$stage/runtime"
chmod +x "$stage/appimagetool"
# 打包的机器上不一定有 FUSE，让工具先解开自己再跑。
ARCH="$arch" "$stage/appimagetool" --appimage-extract-and-run --no-appstream --runtime-file "$stage/runtime" \
  "$dir" "$out/IntelligentPosition-$version-$build-linux-$flutter_arch.AppImage"

(cd "$out" && for f in *.deb *.AppImage; do sha256sum "$f" > "$f.sha256"; done && ls -l)
