#!/usr/bin/env bash
# Build a self-contained review window, separate from the installed desktop client.
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$PWD"
out="${PAIDA_STUDIO_DIST:-$root/dist/Paida-Studio-05}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
tmp="$(mktemp -d "$out/.paida-studio.XXXXXXXX")"
trap 'rm -rf "$tmp"' EXIT
python3 tools/paida-cargo.py build --locked --release --example studio
bundle="$tmp/PaidaStudio.app"
resources="$bundle/Contents/Resources"
mkdir -p "$resources/samples" "$bundle/Contents/MacOS"
install -m 755 target/release/examples/studio "$bundle/Contents/MacOS/PaidaStudio"
strip -x "$bundle/Contents/MacOS/PaidaStudio"
cp samples/{window.preview,turn.preview,rain}.mp4 "$resources/samples/"
cp samples/README.md "$resources/samples/"
cp tools/Rune-LICENSE.txt "$resources/"
if [[ -f dist/Paida.app/Contents/Resources/Paida.icns ]]; then
    cp dist/Paida.app/Contents/Resources/Paida.icns "$resources/"
else
    mkdir -p "$tmp/Paida.iconset"
    sips -s format png assets/paida.svg --out "$tmp/paida.png" >/dev/null
    for n in 16 32 128 256 512; do
        sips -z "$n" "$n" "$tmp/paida.png" --out "$tmp/Paida.iconset/icon_${n}x${n}.png" >/dev/null
        sips -z "$((n*2))" "$((n*2))" "$tmp/paida.png" --out "$tmp/Paida.iconset/icon_${n}x${n}@2x.png" >/dev/null
    done
    iconutil -c icns "$tmp/Paida.iconset" -o "$resources/Paida.icns"
fi
python3 - "$bundle" <<'PY'
from pathlib import Path
import sys,subprocess,plistlib,re
contents=Path(sys.argv[1])/"Contents"
exe=contents/"MacOS"/"PaidaStudio"
build=subprocess.check_output(["xcrun","vtool","-show-build",exe],text=True)
minos=re.search(r"(?m)^\s*minos\s+([0-9.]+)",build)[1]
props=dict(CFBundleName="PaidaStudio",CFBundleDisplayName="拍嗒 · 桌面设计预览 05",
    CFBundleIdentifier="ai.paida.studio.review05",CFBundlePackageType="APPL",
    CFBundleExecutable="PaidaStudio",CFBundleIconFile="Paida.icns",CFBundleVersion="5",
    CFBundleShortVersionString="0.0.5",LSMinimumSystemVersion=minos,NSHighResolutionCapable=True,
    NSHumanReadableCopyright="拍嗒 Paida · 桌面设计预览")
(contents/"Info.plist").write_bytes(plistlib.dumps(props))
PY
plutil -lint "$bundle/Contents/Info.plist"
otool -L "$bundle/Contents/MacOS/PaidaStudio" | awk 'NR>1 && $1 !~ /^\/(usr\/lib|System\/Library)\// {print "Unexpected dependency", $1; bad=1} END {exit bad}'
codesign --force --sign - "$bundle"
codesign --verify --deep --strict "$bundle"
if [[ -e "$out/PaidaStudio.app" ]]; then
    test "$(plutil -extract CFBundleIdentifier raw -o - "$out/PaidaStudio.app/Contents/Info.plist")" = ai.paida.studio.review05
    mv "$out/PaidaStudio.app" "$tmp/previous.app"
fi
mv "$bundle" "$out/"
zip="Paida-Studio-macOS-$(uname -m).zip"
ditto -c -k --norsrc --keepParent "$out/PaidaStudio.app" "$tmp/$zip"
mv "$tmp/$zip" "$out/"
echo "$out/PaidaStudio.app"
echo "$out/$zip"
