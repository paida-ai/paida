"""Linux GStreamer sample-clock regression. Requires GI Gst + GstApp + GstVideo and FFmpeg."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

import gi

for module in ("Gst", "GstApp", "GstVideo"):
    gi.require_version(module, "1.0")
from gi.repository import Gst, GstApp, GstVideo


MOVIE = Path(__file__).resolve().parents[1] / "samples/window.mp4"
FPS, COUNT = 24, 48
WIDTH, HEIGHT = 512, 288
SIZE = WIDTH * HEIGHT * 3 // 2
CUES = (2, 9, 44, 47, 0, 47, 2)


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def reference(path):
    # A second decoder in display order. No GStreamer timestamps or seeks
    # participate in choosing these reference pictures.
    raw = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-xerror", "-threads", "1",
        "-i", path, "-map", "0:v:0", "-pix_fmt", "yuv420p", "-fps_mode",
        "passthrough", "-threads", "1", "-f", "rawvideo", "-",
    ], timeout=45)
    require(len(raw) == COUNT * SIZE, "unexpected reference length")
    frames = [raw[i:i + SIZE] for i in range(0, len(raw), SIZE)]
    # In window.mp4 frames 33 and 35 have identical pixels. Every seek
    # target, including frame 47, is unambiguous in this reference.
    require(all(frames.count(frames[n]) == 1 for n in CUES), "ambiguous seek reference")
    return frames


def pixels(buffer):
    data = buffer.extract_dup(0, buffer.get_size())
    meta = GstVideo.buffer_get_video_meta(buffer)
    if meta is None:
        require(len(data) == SIZE, "unidentified I420 layout")
        return data
    # Strip only allocation padding. Check all visible Y, U and V bytes.
    rows = []
    for plane, scale in enumerate((1, 2, 2)):
        for y in range(HEIGHT // scale):
            start = meta.offset[plane] + y * meta.stride[plane]
            rows.append(data[start:start + WIDTH // scale])
    return b"".join(rows)


def inspect(sample, expected, index):
    require(sample is not None, f"no sample at frame {index}")
    buffer = sample.get_buffer()
    segment = sample.get_segment()
    require(buffer.pts != Gst.CLOCK_TIME_NONE, "missing buffer PTS")
    require(segment and segment.format == Gst.Format.TIME, "missing time segment")
    pts = buffer.pts
    stream = segment.to_stream_time(Gst.Format.TIME, pts)
    details = dict(frame=index, buffer_ns=pts, start_ns=segment.start,
                   time_ns=segment.time, stream_ns=stream)
    require(pixels(buffer) == expected[index], f"picture mismatch {details}")
    require(stream != Gst.CLOCK_TIME_NONE, f"invalid stream timestamp {details}")
    # Same 1e-5-frame rounding guard as Paida's comparison tests.
    require((stream * FPS + Gst.SECOND // 100000) // Gst.SECOND == index,
            f"wrong picture clock {details}")
    details["sha256"] = hashlib.sha256(expected[index]).hexdigest()
    return details


def check(path, label, expected):
    pipe = Gst.parse_launch(
        "filesrc name=source ! qtdemux name=demux demux.video_0 ! queue ! "
        "h264parse ! avdec_h264 ! video/x-raw,format=I420 ! "
        "appsink name=frames sync=false max-buffers=1 wait-on-eos=false"
    )
    pipe.get_by_name("source").set_property("location", str(path))
    sink = pipe.get_by_name("frames")
    require(isinstance(sink, GstApp.AppSink), "missing appsink")
    timeout = 10 * Gst.SECOND
    try:
        pipe.set_state(Gst.State.PLAYING)
        frames = [inspect(sink.try_pull_sample(timeout), expected, n) for n in range(COUNT)]
        require(sink.try_pull_sample(timeout) is None and sink.is_eos(), "unexpected sample count")
        pipe.set_state(Gst.State.PAUSED)
        seeks = []
        for n in CUES:
            # Mirror compare/context.rs frame_seek, including the final picture.
            at = round((n + 0.2) * Gst.SECOND / FPS)
            ok = pipe.seek(1.0, Gst.Format.TIME, Gst.SeekFlags.FLUSH | Gst.SeekFlags.ACCURATE,
                           Gst.SeekType.SET, at, Gst.SeekType.NONE, -1)
            require(ok, f"failed to seek to frame {n}")
            state, current, _ = pipe.get_state(timeout)
            require(state == Gst.StateChangeReturn.SUCCESS and current == Gst.State.PAUSED,
                    f"seek did not settle for frame {n}")
            seeks.append(inspect(sink.try_pull_preroll(timeout), expected, n))
    finally:
        pipe.set_state(Gst.State.NULL)
    return dict(source=label, sequential=len(frames), unique_pictures=len(set(expected)),
                first=frames[0], last=frames[-1],
                exact_seeks=seeks, byte_identical=True)


def main():
    Gst.init(None)
    expected = reference(MOVIE)
    sample = check(MOVIE, "samples/window.mp4", expected)
    with tempfile.TemporaryDirectory(prefix="paida-gst-clock-") as tmp:
        control = Path(tmp) / "no-reorder.mp4"
        subprocess.run([
            "ffmpeg", "-nostdin", "-v", "error", "-i", MOVIE, "-map", "0:v:0",
            "-an", "-c:v", "libx264", "-bf", "0", "-crf", "0", "-threads", "1", control,
        ], check=True, timeout=45)
        require(reference(control) == expected, "lossless control changed picture bytes")
        straight = check(control, "H264 control without B frames", expected)
    print(json.dumps(dict(gstreamer=Gst.version_string(), cases=[sample, straight]), indent=2))


if __name__ == "__main__":
    main()
