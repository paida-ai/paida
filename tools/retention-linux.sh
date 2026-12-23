#!/usr/bin/env bash
# The processes share a machine, never the scene or heap. These are memory
# samples at idle checkpoints, not independent timing comparisons.
set -euo pipefail
driver="$(realpath "$1")"
test -x "$driver"
mkdir -p "$2"
out="$(realpath "$2")"
echo "glibc $(getconf GNU_LIBC_VERSION)" > "$out/system.txt"
uname -srmo >> "$out/system.txt"
gst-inspect-1.0 --version >> "$out/system.txt"

modes=(canvas playback mixed mixed-limited)
runtime="${3:-}"
if [[ -n "$runtime" ]]; then
    runtime="$(realpath "$runtime")"
    test -d "$runtime/plugins"
    test -x "$runtime/bin/gst-plugin-scanner"
    test -r "$runtime/lib/libgstreamer-1.0.so.0"
    modes+=(reference)
fi
declare -a pids
for mode in "${modes[@]}"; do
    dir="$out/$mode"
    mkdir "$dir"
    (
        unset MALLOC_ARENA_MAX
        if [[ "$mode" == mixed-limited ]]; then
            export MALLOC_ARENA_MAX=2
        fi
        export PAIDA_RETENTION="${mode%-limited}"
        if [[ "$mode" == reference ]]; then
            # Same executable on the host's stock plugins as an in-run control.
            export PAIDA_RETENTION=playback
        elif [[ -n "$runtime" ]]; then
            export PAIDA_VERIFY_MEDIA_ROOT="$runtime"
            export LD_LIBRARY_PATH="$runtime/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
            export GST_PLUGIN_PATH_1_0="$runtime/plugins" GST_PLUGIN_PATH="$runtime/plugins"
            export GST_PLUGIN_SYSTEM_PATH_1_0='' GST_PLUGIN_SYSTEM_PATH=''
            export GST_PLUGIN_SCANNER_1_0="$runtime/bin/gst-plugin-scanner"
            export GST_PLUGIN_SCANNER="$GST_PLUGIN_SCANNER_1_0"
            registry="$(mktemp -d "${RUNNER_TEMP:-/tmp}/paida-$mode.XXXXXX")"
            export GST_REGISTRY_1_0="$registry/gst.bin"
            export GST_REGISTRY="$GST_REGISTRY_1_0"
            trap 'rm -f -- "$GST_REGISTRY_1_0"; rmdir "$registry" || true' EXIT
        fi
        export PAIDA_EVIDENCE="$dir"
        "$driver" --ignored --nocapture retained_objects > "$dir/runner.log" 2>&1
        grep -F '1 passed; 0 failed' "$dir/runner.log"
    ) &
    pids+=("$!")
done
status=0
for pid in "${pids[@]}"; do
    wait "$pid" || status=1
done
for mode in "${modes[@]}"; do
    echo "$mode"
    tail -n 6 "$out/$mode/runner.log"
done
exit "$status"
