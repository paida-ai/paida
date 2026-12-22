#!/usr/bin/env bash
# Build a local, ad-hoc signed validation app. Optional model paths are local-only.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 tools/prepare-media-qa.py --desktop
cargo --config target/desktop-media/paths.toml build --locked --release
mkdir -p dist
stage="$(mktemp -d "$PWD/dist/stage.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/Paida.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$stage/Paida.iconset"
cp target/release/paida "$app/Contents/MacOS/Paida"
cp tools/Rune-LICENSE.txt "$app/Contents/Resources/"
strip -x "$app/Contents/MacOS/Paida"
sips -s format png assets/paida.svg --out "$stage/paida.png" >/dev/null
for n in 16 32 128 256 512; do
    sips -z "$n" "$n" "$stage/paida.png" --out "$stage/Paida.iconset/icon_${n}x${n}.png" >/dev/null
    sips -z "$((n*2))" "$((n*2))" "$stage/paida.png" --out "$stage/Paida.iconset/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$stage/Paida.iconset" -o "$app/Contents/Resources/Paida.icns"
python3 - "$app" <<'PY'
import sys,plistlib,os,pathlib
app=pathlib.Path(sys.argv[1])
info=dict(CFBundleExecutable="Paida",CFBundleIconFile="Paida.icns",CFBundlePackageType="APPL",
    CFBundleIdentifier="ai.paida.canvas.preview",CFBundleName="Paida",CFBundleDisplayName="拍嗒",
    CFBundleShortVersionString="0.1.0",CFBundleVersion="1",NSHighResolutionCapable=True,
    NSSupportsAutomaticGraphicsSwitching=True,LSMultipleInstancesProhibited=True)
env={k:os.environ[k] for k in ["PAIDA_VIDEO_PYTHON","PAIDA_VIDEO_MODELS","PAIDA_FFMPEG_DIR","PAIDA_PROJECT_DIR"] if k in os.environ}
if env:
    env["PATH"]="/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
    info["LSEnvironment"]=env
with (app/"Contents"/"Info.plist").open('wb') as fp:plistlib.dump(info,fp)
PY
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict --verbose=1 "$app"
if [[ -d dist/Paida.app ]]; then mv dist/Paida.app "$stage/previous.app"; fi
mv "$app" dist/Paida.app
echo "$PWD/dist/Paida.app"
