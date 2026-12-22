#!/bin/sh
set -eu
self=$(/usr/bin/readlink -f -- "$0")
export PAIDA_CPU_PREVIEW=1
export RUNE_VIDEO_DECODE=software
exec "${self%/*}/Paida" "$@"
