"""Black-box test of the installed client. No developer media programs needed."""
import argparse
import hashlib
import json
import os
import runpy
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


def require(value, message):
    if not value:
        raise RuntimeError(message)


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def installed_files(executable):
    if sys.platform == "darwin":
        contents = executable.parent.parent
        return contents / "Helpers", contents / "Resources/media"
    base = executable.parent / "media"
    return base / "bin", base


def isolated_env(tmp):
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("PAIDA_", "RUNE_", "GST_", "LD_", "DYLD_", "PYTHON"))}
    home = tmp / "home"
    home.mkdir()
    env.update(HOME=str(home), USERPROFILE=str(home), XDG_CACHE_HOME=str(home / "cache"),
               PAIDA_PROJECT_DIR=str(tmp / "unused"), RUNE_GPU_LOG="1",
               TMPDIR=str(tmp), TEMP=str(tmp), TMP=str(tmp))
    if os.name == "nt":
        root = Path(os.environ["SystemRoot"])
        env["PATH"] = os.pathsep.join(map(str, (root / "System32", root)))
    else:
        env["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
    # test-linux.sh selects one display server per run. Keep that selection
    # while still discarding arbitrary renderer overrides from the host.
    if sys.platform.startswith("linux"):
        backend = os.environ.get("RUNE_UNIX_BACKEND")
        if backend in ("wayland", "x11"):
            env["RUNE_UNIX_BACKEND"] = backend
    for name in ("ffmpeg", "ffprobe", "gst-inspect-1.0"):
        require(shutil.which(name, path=env["PATH"]) is None, f"Unexpected system program: {name}")
    return env


def package_check(exe, tools, media, env):
    expected = {"ffmpeg", "x264", "dav1d"}
    manifest = json.loads((media / "runtime.json").read_bytes())
    if sys.platform.startswith("linux"):
        expected.update(("gstreamer", "gst-plugins-base", "gst-plugins-good",
                         "gst-plugins-bad", "gst-libav"))
    if os.name == "nt":
        expected.add("zlib")
    require(set(manifest["components"]) == expected, "Incomplete runtime manifest")
    source_lock = json.loads((media / "sources/sources.json").read_bytes())
    for component in expected:
        item = source_lock[component]
        require(digest(media / "sources" / item["name"]) == item["sha256"], component)
    suffix = ".exe" if os.name == "nt" else ""
    programs = [tools / (name + suffix) for name in ("ffmpeg", "ffprobe")]
    for tool in programs:
        require(tool.is_file() and not tool.is_symlink(), f"Missing embedded tool: {tool.name}")
    if sys.platform == "darwin":
        for binary in [exe, *programs]:
            lines = subprocess.check_output(["/usr/bin/otool", "-L", binary], text=True)
            for row in lines.splitlines()[1:]:
                require(row.strip().startswith(("/System/Library/", "/usr/lib/")), row)
    if sys.platform.startswith("linux"):
        programs.append(exe.parent / "paida")
    return {p.name: digest(p) for p in [exe, *programs]}


def check_codecs(tools, env, tmp):
    """Require actual decoded video and audio in the compatibility copies."""
    suffix = ".exe" if os.name == "nt" else ""
    fixtures = Path(__file__).resolve().parent / "fixtures"
    counts = {}
    for filename in ("av1.mp4", "hevc.mov", "prores.mov", "vp9.webm", "ffv1.mkv"):
        out = tmp / (filename + ".preview.mp4")
        subprocess.run([tools / ("ffmpeg" + suffix), "-nostdin", "-v", "error",
            "-protocol_whitelist", "file", "-i", fixtures / filename, "-map", "0:v:0",
            "-map", "0:a:0?", "-c:v", "libx264", "-threads", "2", "-pix_fmt", "yuv420p",
            "-bf", "0", "-c:a", "aac", "-n", out], env=env, check=True, timeout=45)
        raw = subprocess.check_output([tools / ("ffprobe" + suffix), "-v", "error",
            "-count_frames", "-show_entries", "stream=codec_name,nb_read_frames,has_b_frames",
            "-of", "json", out], env=env, timeout=30)
        streams = json.loads(raw)["streams"]
        counts[filename] = {s["codec_name"]: int(s["nb_read_frames"]) for s in streams}
        require(counts[filename].get("h264") == 12 and streams[0]["has_b_frames"] == 0,
                f"Missing video from {filename}")
        if filename == "vp9.webm":
            require(counts[filename].get("aac", 0) > 0, "Opus audio conversion failed")
    return counts


def run_window(command, report, env, media, color):
    per_window = dict(env, PAIDA_SMOKE_REPORT=str(report))
    if color:
        per_window["PAIDA_COLOR_CHECK"] = "hover"
    proc = subprocess.Popen(command, env=per_window, cwd=report.parent)
    deadline = time.monotonic() + 150
    loaded = set()
    try:
        while proc.poll() is None:
            if sys.platform.startswith("linux"):
                try:
                    mapped = Path(f"/proc/{proc.pid}/maps").read_text().splitlines()
                except (FileNotFoundError, ProcessLookupError):
                    mapped = []
                for row in mapped:
                    fields = row.split(maxsplit=5)
                    if len(fields) != 6:
                        continue
                    lib = Path(fields[-1])
                    if lib.name.startswith(("libgst", "libavcodec", "libavformat", "libavutil",
                                            "libavfilter", "libswresample", "libswscale")):
                        require(media in lib.parents, f"Outside private runtime: {lib}")
                        loaded.add(lib.name)
            require(time.monotonic() < deadline, "Native window timed out")
            time.sleep(.07)
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    require(proc.returncode == 0, f"Application stopped during window check: {proc.returncode}")
    data = json.loads(report.read_bytes())
    require(data["error"] is None, str(data["error"]))
    if sys.platform.startswith("linux"):
        backend = env.get("RUNE_UNIX_BACKEND")
        if backend:
            require(data["backend"] == backend, f"Expected a {backend} window")
            display = "WAYLAND_DISPLAY" if backend == "wayland" else "DISPLAY"
            require(env.get(display), f"No {display} for {backend}")
        for library in ("libgstreamer-1.0.so.", "libgstapp-1.0.so.", "libgstlibav.so", "libavcodec.so."):
            require(any(name.startswith(library) for name in loaded), f"Not loaded: {library}")
        data["private_libraries"] = sorted(loaded)
    if color:
        inspection = data["inspection"]
        cover, first, final = inspection["samples"]
        require(inspection["previewed"], "No muted preview")
        require(cover["pts"] is None and first["pts"] == 0 and final["pts"] >= .8,
                "Missing poster, frame zero, or continuous playback")
        def differences(row):
            return [abs(a - b) for p, q in zip(cover["rgb"][:16], row["rgb"][:16])
                    for a, b in zip(p, q)]
        values = differences(first)
        require(max(values) <= 12 and sum(values) / len(values) <= 2, "Initial color mismatch")
        require(max(differences(final)) >= 12, "No motion in the generated take")
        data["first_max_delta"] = max(values)
        data["first_mean_delta"] = round(sum(values) / len(values), 4)
    else:
        shots = data["shots"]
        require(len(shots) == 2 and all(shot["frames"] >= 4 for shot in shots), "No playback")
        require(shots[0]["audio"] and not shots[1]["audio"], "Incorrect audio metadata")
        if env.get("PAIDA_CPU_PREVIEW") == "1":
            require(all(shot["cpu_pictures"] > 0 for shot in shots), "No CPU presentation")
    return data


def check(args):
    exe = args.app.resolve(strict=True)
    tools, media = installed_files(exe)
    with tempfile.TemporaryDirectory(prefix="Paida clean ") as folder:
        tmp = Path(folder) / "空白项目 01"
        tmp.mkdir()
        env = isolated_env(tmp)
        if args.cpu:
            env.update(PAIDA_CPU_PREVIEW="1", RUNE_VIDEO_DECODE="software")
        checks = {"executables": package_check(exe, tools, media, env),
                  "host_media_on_path": False, "mac_sandbox": args.sandbox}
        command = [str(exe)]
        if args.sandbox:
            require(sys.platform == "darwin", "Only macOS supports this test sandbox")
            profile = ('(version 1)(allow default)(deny network*)'
                       '(deny file-read* (subpath "/opt/homebrew") (subpath "/usr/local") '
                       '(subpath "/opt/local"))')
            command = ["/usr/bin/sandbox-exec", "-p", profile, *command]
        result = tmp / "test.import"
        # An invalid developer override must have no effect on packaged builds.
        env["PAIDA_FFMPEG_DIR"] = str(tmp / "nonexistent")
        ret = subprocess.run([*command, "--check-media", result], env=env, cwd=tmp, timeout=140)
        checks["import"] = json.loads(result.read_bytes())
        info = checks["import"]
        require(ret.returncode == 0 and info.get("reopened"), f"Import failed: {info}")
        for name in ("ffmpeg", "ffprobe"):
            require(info[name].startswith(name + " version 8.1.4 "), info[name])
        if sys.platform == "darwin":
            require(len(info["reader_pts"]) == 3, "Missing Apple decoder results")
        require(not (tmp / "unused").exists(), "Opened a default project")
        # Exercise the same raw RGB pipe and encoder options as local model
        # output, without installing a model or Python modules on this host.
        encode = runpy.run_path(str(Path(__file__).resolve().parents[1] / "animate.py"))["encode_rgb"]
        suffix = ".exe" if os.name == "nt" else ""
        out = tmp / "model output.mp4"
        data = b"".join(bytes([i * 12, 20, 192]) * (128 * 96) for i in range(16))
        encode(tools / ("ffmpeg" + suffix), out, 128, 96, data)
        result = subprocess.check_output([tools / ("ffprobe" + suffix), "-v", "error",
            "-show_entries", "stream=codec_name,nb_frames,width,height", "-of", "json", out], env=env)
        shot = json.loads(result)["streams"][0]
        require(shot["codec_name"] == "h264" and int(shot["nb_frames"]) == 48, "Raw input failed")
        checks["model_encoder"] = shot
        checks["conversions"] = check_codecs(tools, env, tmp)
        if args.window:
            root = tmp / "test.project"
            shutil.copytree(root, tmp / "color.project")
            checks["window"] = run_window(command, tmp / "test.json", env, media, False)
            checks["handoff"] = run_window(command, tmp / "color.json", env, media, True)
        return checks


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--window", action="store_true")
    parser.add_argument("--sandbox", action="store_true")
    parser.add_argument("--cpu", action="store_true")
    args = parser.parse_args()
    result = check(args)
    args.evidence.parent.mkdir(parents=True, exist_ok=True)
    args.evidence.write_text(json.dumps(result, indent=2) + "\n", encoding="utf8")
    print("Verified", result["import"]["platform"], result["import"]["arch"],
          result["import"]["ffmpeg"].split()[2], "native window" if args.window else "reader")
