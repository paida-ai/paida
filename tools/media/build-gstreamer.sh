#!/usr/bin/env bash
# Private GStreamer installation for the desktop player. Keep the libav
# decoder separate from the GPL command-line encoder.
set -euo pipefail
jobs=$1
root="$PWD"
prefix="$root/gst"
mkdir -p "$prefix" out/lib out/plugins out/bin
unset PKG_CONFIG_LIBDIR
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig"
export LD_LIBRARY_PATH="$prefix/lib"
(
    cd ffmpeg-decode
    ./configure --prefix="$prefix" --libdir="$prefix/lib" --disable-static --enable-shared \
        --disable-autodetect --disable-network --disable-programs --disable-debug --disable-doc \
        --disable-everything --enable-decoder=h264,aac,aac_latm,mp3,mp3float,alac,ac3,eac3,opus \
        --enable-parser=h264,aac,aac_latm,mpegaudio,ac3,opus \
        --enable-bsf=h264_mp4toannexb,aac_adtstoasc --enable-filter=buffer,buffersink,yadif
    make -j "$jobs"
    make install
)
# Use the system GLib, libc and PulseAudio client. No system GStreamer
# development packages or downloads of unpinned Meson subprojects.
build() {
    local component=$1
    shift
    meson setup "build-$component" "$component" --prefix="$prefix" --libdir=lib \
        --default-library=shared --buildtype=release --wrap-mode=nodownload \
        -Dauto_features=disabled -Dtests=disabled -Ddoc=disabled "$@"
    meson compile -j "$jobs" -C "build-$component"
    meson install -C "build-$component" --no-rebuild
}
build gstreamer -Dtools=enabled
build gst-plugins-base -Dapp=enabled -Dplayback=enabled -Dtypefind=enabled \
    -Daudioconvert=enabled -Daudioresample=enabled -Dvolume=enabled \
    -Dvideoconvertscale=enabled -Dvideorate=enabled -Dsubparse=enabled
build gst-plugins-good -Disomp4=enabled -Daudioparsers=enabled -Dpulse=enabled -Dautodetect=enabled
build gst-plugins-bad -Dvideoparsers=enabled
build gst-libav
# Copy the SONAME, not unversioned development links. Resolve transitive
# libraries from this private directory without exporting LD_LIBRARY_PATH.
for file in "$prefix"/lib/*.so.*; do
    [[ ! -L "$file" ]] || continue
    soname=$(patchelf --print-soname "$file")
    test -n "$soname"
    install -m 644 "$file" "out/lib/$soname"
    strip --strip-unneeded "out/lib/$soname"
    patchelf --set-rpath '$ORIGIN' "out/lib/$soname"
done
for file in "$prefix"/lib/gstreamer-1.0/*.so; do
    dest="out/plugins/$(basename "$file")"
    install -m 644 "$file" "$dest"
    strip --strip-unneeded "$dest"
    patchelf --set-rpath '$ORIGIN/../lib' "$dest"
done
install -m 755 "$prefix/libexec/gstreamer-1.0/gst-plugin-scanner" out/bin/
install -m 755 "$prefix/bin/gst-inspect-1.0" out/bin/
for tool in out/bin/gst-*; do
    strip "$tool"
    patchelf --set-rpath '$ORIGIN/../lib' "$tool"
done
unset LD_LIBRARY_PATH
export GST_PLUGIN_PATH_1_0="$root/out/plugins" GST_PLUGIN_SYSTEM_PATH_1_0=''
export GST_PLUGIN_SCANNER_1_0="$root/out/bin/gst-plugin-scanner" GST_REGISTRY_1_0="$root/registry.bin"
for element in playbin3 playbin appsink qtdemux h264parse aacparse avdec_h264 avdec_aac videoconvert videoscale audioconvert audioresample pulsesink; do
    out/bin/gst-inspect-1.0 "$element" > /dev/null
done
