#!/usr/bin/env bash
# Verify the disk image after a real copy and detach, with no access to Homebrew.
set -euo pipefail
cd "$(dirname "$0")/../.."
image=$1
evidence=$2
mode=${3:---window}
scratch="$(mktemp -d)"
mount="$scratch/volume"
target="$scratch/Applications/拍嗒 Paida.app"
trap 'if mount | grep -F " on $mount " >/dev/null; then hdiutil detach "$mount" -quiet; fi; rm -rf "$scratch"' EXIT
hdiutil verify "$image" >/dev/null
hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$mount" "$image" >/dev/null
mkdir "$scratch/Applications"
ditto "$mount/Paida.app" "$target"
hdiutil detach "$mount" -quiet
codesign --verify --deep --strict --verbose=2 "$target"
python3 tools/media/check-notices.py --platform macos --app "$target" --source-root "$PWD" --evidence "$(dirname "$evidence")/notices-mac.json"
plutil -extract LSMinimumSystemVersion raw -o - "$target/Contents/Info.plist"
if plutil -extract LSEnvironment json -o - "$target/Contents/Info.plist" >/dev/null 2>&1; then
    echo "Local environment embedded in application" >&2
    exit 1
fi
set -- "$target/Contents/MacOS/Paida" "$evidence" --sandbox
if [[ "$mode" != --reader-only ]]; then set -- "$@" --window; fi
python3 tools/media/verify.py "$@"

python3 tools/check-service.py "$target/Contents/MacOS/Paida" --desktop --media --evidence "$(dirname "$evidence")/mcp-mac.json"
python3 -B tools/check-installed-director.py "$target/Contents/MacOS/Paida" --evidence "$(dirname "$evidence")/director-mac.json"
python3 tools/check-generation.py "$target/Contents/MacOS/Paida" --desktop --evidence "$(dirname "$evidence")/generation-mac.json"
if [[ "$mode" != --reader-only ]]; then
    python3 tools/check-generation.py "$target/Contents/MacOS/Paida" --live --evidence "$(dirname "$evidence")/generation-live.json"
    python3 tools/studio11_fixture.py "$target/Contents/MacOS/Paida" --evidence "$(dirname "$evidence")/real-mac.json"
fi
