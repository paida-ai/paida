# AV1 smoke fixture

`av1.mp4` is a generated FFmpeg test pattern, 12 frames at 128 × 72.
It tests decoding without an AV1 hardware decoder. Recreate the test pattern
on a development machine with libsvtav1.

```sh
ffmpeg -f lavfi -i 'testsrc2=s=128x72:r=12:d=1' -c:v libsvtav1 -preset 10 \
  -svtav1-params 'lp=2' -crf 27 -pix_fmt yuv420p -movflags +faststart av1.mp4
```
