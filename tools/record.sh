#!/usr/bin/env bash
# The Rune renderer replays only the authored demo. No desktop capture,
# source project edits or model job. The offscreen movie has no audio track.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z "${PAIDA_RECORD_EXE:-}" ]]; then
  python3 tools/paida-cargo.py build --locked --release --features record
  PAIDA_RECORD_EXE=target/release/paida
fi
mkdir -p evidence
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
PAIDA_PROJECT_DIR="$scratch/demo" "$PAIDA_RECORD_EXE" \
    --script tools/showcase.json --settle --frames 396 --fps 24 --scale 1 --pointer \
    --trace "$scratch/frames.jsonl" --crf 16 --video evidence/canvas-walkthrough.mp4
python3 - "$scratch/frames.jsonl" <<'PY'
import json,sys
frames=[json.loads(line) for line in open(sys.argv[1])][1:]
assert len(frames)==396
names=[(f["t"],m["nm"]) for f in frames for m in f.get("m",[])]
for name in ["footage-3","collapse","close-history","footage-3-2","choose-3-2"]:
    assert any(n.endswith("/"+name) for _,n in names),name
assert any(t>12150 and n.endswith("/surface/movie-3-2") for t,n in names)
assert any(t>13180 and n.endswith("/surface/movie-3-1") for t,n in names)
print("396 Rune frames · both takes · expanded playback · selection and undo")
PY
