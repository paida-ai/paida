#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export PAIDA_CPU_PREVIEW=1
exec ./Paida "$@"
