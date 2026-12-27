#!/usr/bin/env bash
# Exercise real video in the two Linux compositors on a disposable Actions host.
set -euo pipefail
export XDG_RUNTIME_DIR="$(mktemp -d "$RUNNER_TEMP/paida-visual-XXXXXX")"
export GST_AUDIO_SINK=pulsesink LIBGL_ALWAYS_SOFTWARE=1
export RUNE_UNIX_BACKEND=x11 XDG_SESSION_TYPE=x11
mkdir -p evidence
git rev-parse HEAD "$REFERENCE" > evidence/revisions.txt
git rev-parse HEAD^ > evidence/virtual-clock-reference.txt
sha256sum target/release/paida > evidence/binary.txt
pulseaudio --daemonize --exit-idle-time=-1 --log-target="file:$XDG_RUNTIME_DIR/pulse.log"
trap 'pulseaudio --kill || true' EXIT
pactl load-module module-null-sink sink_name=paida_sample rate=48000 channels=2
pactl set-default-sink paida_sample
export PULSE_SINK=paida_sample
status=0
for renderer in desktop software; do
  export PAIDA_REVIEW_SOFTWARE=0
  if [[ "$renderer" == software ]]; then export PAIDA_REVIEW_SOFTWARE=1; fi
  folder="evidence/$renderer"
  xvfb-run -a -s "-screen 0 1680x1050x24 -noreset" \
    python3 -X utf8 tools/check-studio126-desktop.py --app target/release/paida \
      --auto-renderer --output "$folder" 2>&1 | tee "evidence/$renderer.log" || status=1
  if [[ -f "$folder/summary.json" ]]; then
    python3 -X utf8 tools/check-studio126-pictures.py "$folder" "evidence/$renderer-pictures.json" \
      2>&1 | tee "evidence/$renderer-pixels.log" || status=1
  else
    status=1
  fi
done
exit "$status"
