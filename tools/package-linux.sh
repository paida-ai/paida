#!/usr/bin/env bash
# Package the native release with its own CLI tools and playback stack.
set -euo pipefail
cd "$(dirname "$0")/.."
package=paida-preview
en_name='Paida Preview'
zh_name=拍嗒预览版
archive=Paida-linux
dest="$PWD/dist"
if [[ "${1:-}" == --foundation || "${1:-}" == --projects ]]; then
    edition=06
    if [[ "$1" == --projects ]]; then edition=07; fi
    package="paida-studio-$edition"
    en_name="Paida $edition"
    zh_name="拍嗒 $edition"
    archive="Paida-$edition-linux"
    dest="$dest/Paida-Studio-$edition"
    shift
fi
if (($#)); then echo 'Usage: bash tools/package-linux.sh [--foundation|--projects]' >&2; exit 2; fi
arch="$(dpkg --print-architecture)"
case "$arch" in amd64|arm64) ;; *) exit 2 ;; esac
version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' apps/desktop/Cargo.toml | head -1)"
out="${PAIDA_DIST_DIR:-$dest}"
runtime=target/media-runtime/linux/media
test -x "$runtime/bin/ffmpeg" && test -x "$runtime/bin/ffprobe" && test -f "$runtime/plugins/libgstlibav.so" || {
    echo 'Run python3 tools/media/build.py --platform linux first' >&2; exit 1; }
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
app="$stage/usr/lib/$package"
mkdir -p "$app" "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/share/applications" "$stage/usr/share/icons/hicolor/scalable/apps" "$out"
install -m 755 target/release/paida "$app/paida"
strip "$app/paida"
patchelf --set-rpath '$ORIGIN/media/lib' "$app/paida"
cp -a "$runtime" "$app/media"
install -m 755 tools/media/launch-linux "$app/Paida"
install -m 755 tools/software-preview.sh "$app/software-preview.sh"
install -m 644 tools/Rune-LICENSE.txt "$app/"
mkdir -p "$app/notices"
install -m 644 tools/notices/*.txt crates/paida-runtime/src/director_step/{UPSTREAM_LICENSE.MIT,PROVENANCE.md} "$app/notices/"
ln -s "../lib/$package/Paida" "$stage/usr/bin/$package"
ln -s "../lib/$package/software-preview.sh" "$stage/usr/bin/$package-cpu"
install -m 644 assets/paida.svg "$stage/usr/share/icons/hicolor/scalable/apps/$package.svg"
install -Dm 644 tools/Rune-LICENSE.txt "$stage/usr/share/doc/$package/copyright"
cat > "$stage/DEBIAN/control" <<EOF
Package: $package
Version: $version
Section: video
Priority: optional
Architecture: $arch
Maintainer: Paida contributors
Depends: libc6 (>= 2.39), libgcc-s1, libstdc++6, libglib2.0-0t64, libpulse0, zlib1g, libvulkan1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libx11-6, libxcb1, libegl1, libgl1, libasound2t64, libfontconfig1
Recommends: fonts-noto-cjk, mesa-vulkan-drivers, xdg-desktop-portal
Description: Paida infinite canvas and in-node video preview
 Offline technical preview for Ubuntu 24.04 $arch with embedded media tools.
EOF
cat > "$stage/usr/share/applications/$package.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=$en_name
Name[zh_CN]=$zh_name
Exec=$package
Icon=$package
Categories=AudioVideo;Video;
Terminal=false
EOF
dpkg-deb --root-owner-group -Zxz -z3 --build "$stage" "$out/${package}_${version}_$arch.deb"
tar -czf "$out/$archive-$arch.tar.gz" -C "$app" .
