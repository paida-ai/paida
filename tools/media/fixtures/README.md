# Codec fixtures

Each generated FFmpeg test pattern contains 12 frames at 128 × 72.
The WebM file also contains a 440 Hz tone. The installation test converts
each clip with the packaged software decoders, then counts decoded frames
in the resulting H.264 and AAC streams. To regenerate on a development host
with the source encoders installed, run the commands below in a new directory.

```sh
pattern='testsrc2=s=128x72:r=12:d=1'
ffmpeg -f lavfi -i "$pattern" -c:v libsvtav1 -preset 10 \
  -svtav1-params 'lp=2' -crf 27 -pix_fmt yuv420p -movflags +faststart av1.mp4
ffmpeg -f lavfi -i "$pattern" -c:v libx265 -x265-params 'log-level=error:pools=2' -tag:v hvc1 -pix_fmt yuv420p hevc.mov
ffmpeg -f lavfi -i "$pattern" -c:v prores_ks -profile:v 0 -pix_fmt yuv422p10le prores.mov
ffmpeg -f lavfi -i "$pattern" -f lavfi -i 'sine=d=1:r=48000' -c:v libvpx-vp9 -threads 2 -row-mt 1 -pix_fmt yuv420p -c:a libopus -b:a 48k vp9.webm
ffmpeg -f lavfi -i "$pattern" -c:v ffv1 -pix_fmt yuv420p ffv1.mkv
```
