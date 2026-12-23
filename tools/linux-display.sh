#!/usr/bin/env bash
# Run only on a disposable CI worker, with a process-local audio server and displays.
set -euo pipefail
: "${RUNNER_TEMP:?Use a temporary Linux runner}"
export XDG_RUNTIME_DIR="$(mktemp -d "$RUNNER_TEMP/paida-session-XXXXXX")"
export PAIDA_EVIDENCE="${PAIDA_EVIDENCE:-$PWD/evidence}"
mkdir -p "$PAIDA_EVIDENCE"
export GST_AUDIO_SINK=pulsesink
export LIBGL_ALWAYS_SOFTWARE=1
pulseaudio --daemonize --exit-idle-time=-1 --log-target="file:$XDG_RUNTIME_DIR/pulse.log"
pactl load-module module-null-sink sink_name=paida_sample rate=48000 channels=2
pactl set-default-sink paida_sample
export PULSE_SINK=paida_sample
weston --backend=headless-backend.so --use-pixman --socket=paida-wayland --width=1680 --height=1050 --idle-time=0 --log="$PAIDA_EVIDENCE/weston.log" &
wpid=$!
trap 'kill "$wpid" 2>/dev/null || true; pulseaudio --kill || true' EXIT
for i in {1..120}; do test -S "$XDG_RUNTIME_DIR/paida-wayland" && break; sleep .1; done
test -S "$XDG_RUNTIME_DIR/paida-wayland" || { cat "$PAIDA_EVIDENCE/weston.log"; exit 1; }
status=0
if [[ -n "${PAIDA_WINDOW_DRIVER:-}" ]]; then
  window_test=("$PAIDA_WINDOW_DRIVER" --ignored --nocapture)
else
  window_test=(cargo test --release --features verify --locked --test run-demo -- --ignored --nocapture)
fi
for backend in x11 wayland; do
  export RUNE_UNIX_BACKEND="$backend"
  export XDG_SESSION_TYPE="$backend"
  unset WAYLAND_DISPLAY DISPLAY
  if [[ "$backend" == "x11" ]]; then
    # Keep the X11 server alive between the readiness check and the client's
    # connection. An authentication or startup failure should be obvious.
    runner=(xvfb-run -a -s "-screen 0 1680x1050x24 -noreset" bash -c '
      for i in {1..50}; do
        if xdpyinfo >/dev/null 2>&1; then exec "$@"; fi
        sleep 0.1
      done
      echo "X11 display did not become ready" >&2
      exit 70
    ' _)
  else
    runner=()
    export WAYLAND_DISPLAY=paida-wayland
  fi
  wav="$PAIDA_EVIDENCE/$backend.wav"
  ffmpeg -v error -f pulse -i paida_sample.monitor -ar 48000 -ac 1 -t 32 -y "$wav" &
  rec=$!
  sleep 0.6
  "${runner[@]}" "${window_test[@]}" 2>&1 | tee "$PAIDA_EVIDENCE/$backend-window.log" || status=1
  kill -INT "$rec" || true
  wait "$rec" || true
  python3 - "$wav" <<'PY' || status=1
import sys,wave,array
with wave.open(sys.argv[1],'rb') as w:
    pcm=array.array('h',w.readframes(w.getnframes()))
    peak=max(map(abs,pcm),default=0)
    print(f'Loopback {sys.argv[1]}: peak {peak} of 32768, samples {len(pcm)}')
    if peak<32:raise SystemExit("Audio track did not reach the virtual output")
PY
  PAIDA_HD_TEST=1 "${runner[@]}" "${window_test[@]}" 2>&1 | tee "$PAIDA_EVIDENCE/$backend-1080p.log" || status=1
  if [[ -n "${PAIDA_COLOR_DRIVER:-}" ]]; then
    "${runner[@]}" "$PAIDA_COLOR_DRIVER" --ignored --nocapture 2>&1 | tee "$PAIDA_EVIDENCE/$backend-color.log" || status=1
  elif [[ -z "${PAIDA_WINDOW_DRIVER:-}" ]]; then
    "${runner[@]}" cargo test --release --features verify --locked --test color -- --ignored --nocapture 2>&1 | tee "$PAIDA_EVIDENCE/$backend-color.log" || status=1
  fi
  if [[ -n "${PAIDA_TEST_EXE:-}" && -z "${PAIDA_WINDOW_DRIVER:-}" ]]; then
    "${runner[@]}" python3 -X utf8 tools/studio11_fixture.py "$PAIDA_TEST_EXE" \
      --evidence "$PAIDA_EVIDENCE/live-$backend.json" || status=1
  fi
  if [[ "${PAIDA_TIMING:-no}" == yes ]]; then
    RUNE_CPU_FIRST=off "${runner[@]}" python3 tools/native-trace.py --passive 2>&1 | tee "$PAIDA_EVIDENCE/$backend-timing.log" || status=1
  fi
done
exit "$status"
