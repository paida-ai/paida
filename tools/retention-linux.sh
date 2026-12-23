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

declare -a pids
for mode in canvas playback mixed mixed-limited; do
    dir="$out/$mode"
    mkdir "$dir"
    (
        unset MALLOC_ARENA_MAX
        if [[ "$mode" == mixed-limited ]]; then
            export MALLOC_ARENA_MAX=2
        fi
        export PAIDA_RETENTION="${mode%-limited}"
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
for mode in canvas playback mixed mixed-limited; do
    echo "$mode"
    tail -n 6 "$out/$mode/runner.log"
done
exit "$status"
