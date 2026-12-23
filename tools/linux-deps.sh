#!/usr/bin/env bash
# Disposable validation hosts only.
set -eu
APT_OPTS=(-o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30)
DEBIAN_FRONTEND=noninteractive sudo apt-get "${APT_OPTS[@]}" update -qq
DEBIAN_FRONTEND=noninteractive sudo apt-get "${APT_OPTS[@]}" install -y --no-install-recommends fonts-noto-cjk mesa-vulkan-drivers libvulkan1 libxkbcommon-dev libwayland-dev libegl1 libgl1 libasound2t64 pulseaudio pulseaudio-utils weston xvfb xauth x11-utils xdotool ffmpeg gstreamer1.0-tools gstreamer1.0-libav gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-pulseaudio
gst-inspect-1.0 avdec_h264 | head -15
gst-inspect-1.0 avdec_aac | head -15
