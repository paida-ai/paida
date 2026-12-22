#!/usr/bin/env bash
# Temporary Linux builders. Installed components only contain output binaries.
set -euo pipefail
sudo apt-get update -qq
packages=(build-essential pkg-config nasm curl)
if [[ "$1" == windows ]]; then
  packages+=(gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64)
else
  packages+=(flex bison libglib2.0-dev libpulse-dev zlib1g-dev ninja-build python3-venv patchelf libwayland-dev libxkbcommon-dev libegl1-mesa-dev libasound2-dev)
fi
sudo apt-get install -y --no-install-recommends "${packages[@]}"
if [[ "$1" != windows ]]; then
    python3 -m venv "$RUNNER_TEMP/build-venv"
    "$RUNNER_TEMP/build-venv/bin/pip" --disable-pip-version-check install 'meson==1.9.2'
    echo "$RUNNER_TEMP/build-venv/bin" >>"$GITHUB_PATH"
fi
