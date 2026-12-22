#!/usr/bin/env bash
# Pack the already built native desktop binary for Ubuntu 24.04.
set -euo pipefail
cd "$(dirname "$0")/.."
architecture="$(dpkg --print-architecture)"
case "$architecture" in
    amd64|arm64) ;;
    *) echo "Unsupported package architecture: $architecture" >&2; exit 1;;
esac
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/share/applications" "$stage/usr/share/icons/hicolor/scalable/apps" dist
install -m 755 target/release/paida "$stage/usr/bin/paida-preview"
strip "$stage/usr/bin/paida-preview"
install -m 644 assets/paida.svg "$stage/usr/share/icons/hicolor/scalable/apps/paida-preview.svg"
install -Dm 644 tools/Rune-LICENSE.txt "$stage/usr/share/doc/paida-preview/copyright"
cat > "$stage/DEBIAN/control" <<EOF
Package: paida-preview
Version: 0.1.1
Section: video
Priority: optional
Architecture: $architecture
Maintainer: Paida contributors
Depends: libc6 (>= 2.39), libgcc-s1, libvulkan1, libxkbcommon0, libwayland-client0, libx11-6, libxcb1, libegl1, libgl1, libasound2t64, libfontconfig1, gstreamer1.0-libav, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, gstreamer1.0-pulseaudio, ffmpeg
Recommends: fonts-noto-cjk, mesa-vulkan-drivers, xdg-desktop-portal
Description: Paida infinite canvas and in-node video preview
 Offline technical preview for Ubuntu 24.04 $architecture.
EOF
cat > "$stage/usr/share/applications/paida-preview.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Paida Preview
Name[zh_CN]=拍嗒预览版
Exec=paida-preview
Icon=paida-preview
Categories=AudioVideo;Video;
Terminal=false
EOF
dpkg-deb --root-owner-group -Zxz -z3 --build "$stage" "dist/paida-preview_0.1.1_$architecture.deb"
