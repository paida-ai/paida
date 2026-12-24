#!/usr/bin/env bash
# Run on a clean, disposable Ubuntu desktop as an unprivileged user.
set -euo pipefail
if [[ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]]; then exec dbus-run-session -- bash "$0" "$@"; fi
cd "$(dirname "$0")/../.."
app="${1:-/usr/bin/paida-preview}"
out="$2"
mkdir -p "$out"
if dpkg-query -W -f='${binary:Package} ${Status}\n' | grep 'install ok installed' | grep -E '^(ffmpeg|libav(codec|format|util|filter)[0-9]|libsw(scale|resample)[0-9]|gstreamer1\.0|libgst)'; then
    echo "System media packages present in clean environment" >&2
    exit 1
fi
export XDG_RUNTIME_DIR="$(mktemp -d)"
background=()
cleanup() {
    for child in "${background[@]}"; do kill "$child" 2>/dev/null || true; done
    wait || true
    rm -rf "$XDG_RUNTIME_DIR"
}
trap cleanup EXIT
pipewire >"$out/pipewire.log" 2>&1 & background+=("$!")
pipewire-pulse >"$out/pulse.log" 2>&1 & background+=("$!")
wireplumber >"$out/wireplumber.log" 2>&1 & background+=("$!")
for i in {1..100};do
    if pactl info >/dev/null 2>&1; then break; fi
    sleep .1
done
pactl load-module module-null-sink sink_name=paida_sample rate=48000 channels=2
pactl set-default-sink paida_sample
export PULSE_SINK=paida_sample GST_AUDIO_SINK=pulsesink
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=1
export LIBGL_ALWAYS_SOFTWARE=1
printf 'xwayland disable\noutput * mode 1680x1050\nseat seat0 fallback true\n' >"$XDG_RUNTIME_DIR/sway.conf"
sway -c "$XDG_RUNTIME_DIR/sway.conf" >"$out/sway.log" 2>&1 & background+=("$!")
for i in {1..160}; do
    socket=$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -type s -name 'wayland-*' -print -quit)
    if [[ -n "$socket" ]]; then break; fi
    sleep .1
done
test -S "$socket" || { tail -20 "$out/sway.log"; exit 1; }
for backend in x11 wayland; do
    unset DISPLAY WAYLAND_DISPLAY
    export XDG_SESSION_TYPE="$backend" RUNE_UNIX_BACKEND="$backend"
    opts=()
    if [[ "$backend" = x11 ]]; then
        opts=(xvfb-run -a -s "-screen 0 1680x1050x24 -noreset")
    else
        export WAYLAND_DISPLAY="${socket##*/}"
    fi
    if [[ "$backend" = x11 ]]; then
        python3 tools/check-service.py "$app" --desktop --media --evidence "$out/mcp-linux.json"
        python3 -B tools/check-installed-director.py "$app" --evidence "$out/director-linux.json"
        python3 tools/check-generation.py "$app" --desktop --evidence "$out/generation-linux.json"
    fi
    "${opts[@]}" python3 tools/check-service.py "$app" --live --media --evidence "$out/mcp-$backend.json"
    "${opts[@]}" python3 tools/check-generation.py "$app" --live --evidence "$out/generation-$backend.json"
    "${opts[@]}" python3 tools/studio11_fixture.py "$app" --evidence "$out/real-$backend.json"
    # Hot-switch local video readers in the installed app. No generation
    # capability is granted. Both display protocols must reach actual PTS.
    "${opts[@]}" python3 tools/retention_window.py "$app" \
        --evidence "$out/$backend-short-switches.jsonl" --rounds 12
    "${opts[@]}" python3 tools/retention_window.py "$app" \
        --evidence "$out/$backend-short-software.jsonl" --rounds 12 --cpu
    record="$XDG_RUNTIME_DIR/$backend.pcm"
    parec -d paida_sample.monitor --format=s16le --rate=48000 --channels=1 >"$record" 2>"$out/$backend-audio.log" &
    pid=$!
    "${opts[@]}" python3 tools/media/verify.py "$app" "$out/$backend.json" --window
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
    python3 - "$record" "$out/$backend.json" <<'PY'
from pathlib import Path
import array, json, sys
pcm=array.array("h",Path(sys.argv[1]).read_bytes())
peak=max(map(abs,pcm),default=0)
if peak<32: raise SystemExit("No sound reached the isolated output")
p=Path(sys.argv[2])
e=json.loads(p.read_text())
e["audio_loopback_peak"]=peak
p.write_text(json.dumps(e,indent=2)+"\n")
print("Audio loopback peak",peak)
PY
    "${opts[@]}" python3 tools/media/verify.py "$app" "$out/$backend-cpu.json" --window --cpu
done
