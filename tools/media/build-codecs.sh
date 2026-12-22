#!/usr/bin/env bash
# Invoked by build.py in a disposable directory. Nothing installs on the host.
set -eo pipefail
platform=$1
jobs=$2
out="$PWD/out"
prefix="$PWD/deps"
mkdir -p "$out/bin" "$prefix/lib/pkgconfig" "$prefix/include"
export LC_ALL=C
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
unset PKG_CONFIG_PATH
xopts=()
fopts=()
suffix=''
case "$platform" in
    macos)
        export MACOSX_DEPLOYMENT_TARGET=13.0
        ;;
    linux)
        ;;
    windows)
        suffix=.exe
        cross=x86_64-w64-mingw32-
        xopts+=(--host=x86_64-w64-mingw32 --cross-prefix="$cross")
        fopts+=(--enable-cross-compile --cross-prefix="$cross" --arch=x86_64 --target-os=mingw32
                --enable-w32threads --disable-pthreads --extra-ldflags=-static
                --extra-cflags=-I../deps/include --extra-ldflags=-L../deps/lib)
        # A static zlib provides PNG without a zlib1.dll dependency.
        (cd zlib && make -j "$jobs" -f win32/Makefile.gcc PREFIX="$cross" libz.a)
        cp zlib/libz.a "$prefix/lib/"
        cp zlib/{zlib,zconf}.h "$prefix/include/"
        ;;
    *) echo "Unsupported build platform $platform" >&2; exit 2;;
esac
(
    cd x264
    ./configure --prefix="$prefix" --enable-pic --enable-static --disable-cli \
        --disable-opencl --disable-avs --disable-swscale --disable-lavf \
        --disable-ffms --disable-gpac --disable-lsmash "${xopts[@]}"
    make -j "$jobs"
    make install-lib-static
)
(
    cd ffmpeg
    ./configure --disable-autodetect --disable-network --disable-debug --disable-doc \
        --disable-ffplay --disable-shared --enable-static --enable-zlib \
        --enable-gpl --enable-libx264 --pkg-config=pkg-config --pkg-config-flags=--static \
        --disable-protocols --enable-protocol=file,pipe \
        --disable-outdevs --disable-indevs --enable-indev=lavfi \
        --disable-encoders --enable-encoder=libx264,aac,png,mjpeg,ffv1,rawvideo,wrapped_avframe,pcm_s16le \
        --disable-muxers --enable-muxer=mp4,mov,matroska,image2,image2pipe,rawvideo,wav,null,framemd5 \
        "${fopts[@]}"
    make -j "$jobs" "ffmpeg$suffix" "ffprobe$suffix"
    for tool in ffmpeg ffprobe; do
        install -m 755 "$tool$suffix" "$out/bin/$tool$suffix"
    done
)
