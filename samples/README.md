# Playback fixtures

These media files are existing playback fixtures, not a runtime dependency. The two featured 512×288 shots were rendered before version 0.1.4 using AnimateDiff-Lightning (four steps, 16 frames at 8 fps, delivered at 24 fps) with DreamShaper 8. The performers and scenery are fictional. The chime is synthesized for audio-path verification.

| File | Purpose | Source |
| --- | --- | --- |
| window.mp4 | First candidate, AAC track | seed 3721 + two synthesized tones |
| turn.mp4 | Alternate, no audio | seed 8402 |
| tram.jpg | Scene thumbnail | seed 85250 |
| portrait.jpg | Character thumbnail | still of the second candidate |
| rain.mp4 | Additional test of a 3 s clip | SD 1.5 and the same motion adapter |
| sync.mp4 | H.264/AAC, 24 fps. A white flash and test tone at whole seconds. | FFmpeg test pattern |

Each poster is a frame from its accompanying video. The example canvas illustrates how to organize references. These samples were generated from prompts, without reference conditioning.

The `*.preview.mp4` companions were encoded from the two originals with FFmpeg, H.264, no B-frames, and at most 12 frames per GOP. They avoid a GStreamer PTS offset seen while seeking. Original exports use the unchanged input files.


The two `*.poster.png` files are lossless RGB stills of frame zero from the
corresponding `*.preview.mp4` file. The original JPEGs remain available to
check older project layouts. To extract the built-in stills with FFmpeg, run
the following from this directory.

```sh
for shot in window turn; do
  ffmpeg -nostdin -i "$shot.preview.mp4" -map 0:v:0 -frames:v 1 \
    -vf "scale=768:768:force_original_aspect_ratio=decrease:in_color_matrix=bt601:flags=bicubic+accurate_rnd+full_chroma_int,format=rgb24" \
    -update 1 -n "$shot.poster.png"
done
```
