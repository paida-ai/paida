#!/usr/bin/env bash
# Build a relocatable ad-hoc signed app and drag-to-install disk image.
set -euo pipefail
cd "$(dirname "$0")/.."
profile=standard
bundle=Paida.app
default_dest="$PWD/dist"
if [[ "${1:-}" == --foundation ]]; then
    profile=foundation
    bundle=Paida06.app
    default_dest="$default_dest/Paida-Studio-06"
    shift
elif [[ "${1:-}" == --projects ]]; then
    profile=projects
    bundle=Paida07.app
    default_dest="$default_dest/Paida-Studio-07"
    shift
fi
if (($#)); then echo 'Usage: bash tools/package-mac.sh [--foundation|--projects]' >&2; exit 2; fi
dest="${PAIDA_DIST_DIR:-$default_dest}"
mkdir -p "$dest"
dest="$(cd "$dest" && pwd)"
version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' apps/desktop/Cargo.toml | head -1)"
runtime="$PWD/target/media-runtime/macos/media"
python3 tools/media/build.py --platform macos
python3 tools/paida-cargo.py build --locked --release --features bundled-media
stage="$(mktemp -d "$dest/stage.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/$bundle"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$stage/Paida.iconset"
cp target/release/paida "$app/Contents/MacOS/Paida"
mkdir -p "$app/Contents/Helpers" "$app/Contents/Resources/media"
for tool in ffmpeg ffprobe; do
    helper="$app/Contents/Helpers/$tool"
    install -m 755 "$runtime/bin/$tool" "$helper"
    otool -L "$helper" | awk 'NR>1 && $1 !~ /^\/(usr\/lib|System\/Library)\// {print "Non-system library", $1; bad=1} END {exit bad}'
    codesign --force --sign - "$helper"
done
cp -R "$runtime"/{licenses,sources,NOTICE.txt,runtime.json} "$app/Contents/Resources/media/"
cp tools/Rune-LICENSE.txt "$app/Contents/Resources/"
mkdir -p "$app/Contents/Resources/notices"
cp tools/notices/*.txt crates/paida-runtime/src/director_step/{UPSTREAM_LICENSE.MIT,PROVENANCE.md} "$app/Contents/Resources/notices/"
strip -x "$app/Contents/MacOS/Paida"
sips -s format png assets/paida.svg --out "$stage/paida.png" >/dev/null
for n in 16 32 128 256 512; do
    sips -z "$n" "$n" "$stage/paida.png" --out "$stage/Paida.iconset/icon_${n}x${n}.png" >/dev/null
    sips -z "$((n*2))" "$((n*2))" "$stage/paida.png" --out "$stage/Paida.iconset/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$stage/Paida.iconset" -o "$app/Contents/Resources/Paida.icns"
python3 - "$app" "$version" "$profile" <<'PY'
import sys,plistlib,pathlib,subprocess,re
app=pathlib.Path(sys.argv[1])
programs = [app/"Contents/MacOS/Paida", *sorted((app/"Contents/Helpers").iterdir())]
def deployment_target(program):
    headers = subprocess.check_output(["xcrun", "vtool", "-show-build", program], text=True)
    return re.search(r"^\s*minos\s+([0-9.]+)", headers, re.MULTILINE).group(1)
minimum = max(map(deployment_target, programs), key=lambda v: tuple(map(int, v.split("."))))
info=dict(CFBundleExecutable="Paida",CFBundleIconFile="Paida.icns",CFBundlePackageType="APPL",
    CFBundleIdentifier="ai.paida.canvas.preview",CFBundleName="Paida",CFBundleDisplayName="拍嗒",
    CFBundleShortVersionString=sys.argv[2],CFBundleVersion="5",NSHighResolutionCapable=True,
    NSSupportsAutomaticGraphicsSwitching=True,LSMultipleInstancesProhibited=True,
    LSMinimumSystemVersion=minimum)
if sys.argv[3] == "foundation":
    info.update(CFBundleIdentifier="ai.paida.studio.foundation06", CFBundleName="Paida 06",
                CFBundleDisplayName="拍嗒 06", CFBundleVersion="6")
elif sys.argv[3] == "projects":
    info.update(CFBundleIdentifier="ai.paida.studio.projects07", CFBundleName="Paida 07",
                CFBundleDisplayName="拍嗒 07", CFBundleVersion="7")
with (app/"Contents"/"Info.plist").open('wb') as fp:plistlib.dump(info,fp)
PY
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --deep --strict --verbose=1 "$app"
mkdir "$stage/volume"
mv "$app" "$stage/volume/"
ln -s /Applications "$stage/volume/Applications"
if [[ "$profile" == foundation ]]; then version="06"; fi
if [[ "$profile" == projects ]]; then version="07"; fi
dmg="Paida-$version-$(uname -m).dmg"
hdiutil create -quiet -volname "Paida $version" -srcfolder "$stage/volume" -format UDZO "$stage/$dmg"
hdiutil verify "$stage/$dmg" > /dev/null
if [[ -d "$dest/$bundle" ]]; then mv "$dest/$bundle" "$stage/previous.app"; fi
mv "$stage/volume/$bundle" "$dest/$bundle"
mv "$stage/$dmg" "$dest/$dmg"
echo "$dest/$bundle"
echo "$dest/$dmg"
