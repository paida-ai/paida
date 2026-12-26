"""Native Stage3D snapshots and theme-invariant media checks in disposable projects."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

from studio12_capture import SIZE, check_png, rect_inside
from studio12_fixture import isolated_env

SCENES = {
    "card": ("stage3d-open-1",),
    "editor": ("stage3d-main-viewport", "stage3d-pip-surface", "stage3d-gizmo-rail"),
    "dynamic": ("stage3d-timeline", "stage3d-export-video", "stage3d-main-viewport"),
    "plan2d": ("stage3d-plan2d",),
    "history": ("stage3d-history-drawer",),
    "pose": ("stage3d-main-viewport",),
    "camview": ("stage3d-main-viewport",),
    "env": ("stage3d-env-shadows",),
    "modal": ("stage3d-pose-modal",),
    "yunjing": ("stage3d-timeline",),
    "furniture": ("stage3d-main-viewport",),
    "shortcuts": ("stage3d-shortcuts-dialog",),
}


def sample(path, bounds, scale, pip):
    # Stay inside the image, avoiding the panel stroke, title bar and HUD.
    x, y, width, height = bounds
    left, top, right, bottom = (0.08, 0.28, 0.92, 0.89) if pip else (0.19, 0.34, 0.72, 0.76)
    x0, x1 = [round((x + width * t) * scale) for t in (left, right)]
    y0, y1 = [round((y + height * t) * scale) for t in (top, bottom)]
    w, h = x1 - x0, y1 - y0
    cmd = ["ffmpeg", "-nostdin", "-v", "error", "-i", str(path),
           "-vf", f"format=rgb24,crop={w}:{h}:{x0}:{y0}",
           "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"]
    rgb = subprocess.check_output(cmd, timeout=45)
    if len(rgb) != w * h * 3:
        raise RuntimeError(f"{path.name} incomplete RGB readback")
    colors = len({rgb[i:i + 3] for i in range(0, len(rgb), 3)})
    if colors < 128 or max(rgb) - min(rgb) < 50:
        raise RuntimeError(f"{path.name} empty viewport, PiP={pip}, colors={colors}")
    return {"area": [x0, y0, w, h], "colors": colors,
            "sha256": hashlib.sha256(rgb).hexdigest()}


def check_renderer(log, expect_auto_cpu):
    if expect_auto_cpu:
        text = log.read_text(encoding="utf8", errors="replace")
        if "paida: no hardware DXGI adapter, using software preview" not in text:
            raise RuntimeError(f"{log.name} missing automatic software preview selection")
        if 'rune: GPU "' in text:
            raise RuntimeError(f"{log.name} unexpectedly initialized a GPU renderer")


def capture(binary, output, scene, theme, scale, cpu, expect_auto_cpu=False):
    name = ("cpu-" if cpu else "") + f"{theme}-stage3d-{scene}"
    png = output / (name + ".png")
    tree = output / (name + ".json")
    log = output / (name + ".log")
    with tempfile.TemporaryDirectory(prefix="paida-stage3d-") as tmp:
        root = Path(tmp)
        env = isolated_env(root, root / "project", host=root / "home")
        env.pop("RUNE_CPU_FIRST", None)
        if cpu:
            env["RUNE_CPU_FIRST"] = "only"
        cmd = [str(binary), "--size", f"{SIZE[0]}x{SIZE[1]}", "--scale", str(scale),
               "--theme", theme, "--scene", "stage3d-" + scene, "--settle",
               "--snap", str(png), "--tree", str(tree)]
        with log.open("wb") as fh:
            proc = subprocess.run(cmd, env=env, stdout=fh, stderr=fh, timeout=120)
        if proc.returncode != 0:
            code = f"{proc.returncode} (0x{proc.returncode & 0xffffffff:08X})"
            raise RuntimeError(f"{name} exited {code}: " +
                               log.read_text(encoding="utf8", errors="replace")[-750:])
    check_renderer(log, expect_auto_cpu and not cpu)
    check_png(png, scale)
    data = json.loads(tree.read_bytes())
    rects = {item.get("key"): item["rect"] for item in data["elements"] if item.get("key")}
    for key in SCENES[scene]:
        if key not in rects or not rect_inside(rects[key], [0, 0, *SIZE]):
            raise RuntimeError(f"{name} invalid or missing {key}: {rects.get(key)}")
    if scene == "card" and "panel-compose" in rects:
        raise RuntimeError("stage card has a media composer")
    result = {"file": png.name, "sha256": hashlib.sha256(png.read_bytes()).hexdigest(),
              "regions": {k: rects[k] for k in SCENES[scene]}}
    if scene == "editor":
        result["media"] = {
            "main": sample(png, rects["stage3d-main-viewport"], scale, False),
            "pip": sample(png, rects["stage3d-pip-surface"], scale, True),
        }
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    parser.add_argument("--expect-auto-cpu", action="store_true",
                        help="require the unpinned Windows software-only path on every default capture")
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    report = {"system": platform.system(), "arch": platform.machine(),
              "scale": args.scale, "revision": os.getenv("GITHUB_SHA"),
              "captures": {}, "failures": {}}
    for cpu, scenes in ((False, SCENES), (True, ["editor"])):
        for scene in scenes:
            pair = {}
            key = ("cpu-" if cpu else "") + scene
            for theme in ("dark", "light"):
                name = f"{key}/{theme}"
                try:
                    pair[theme] = capture(args.binary.resolve(), output, scene, theme, args.scale,
                                          cpu, args.expect_auto_cpu)
                    report["captures"][name] = pair[theme]
                except (KeyError, ValueError, RuntimeError, OSError, AssertionError, subprocess.SubprocessError) as e:
                    report["failures"][name] = str(e)
                    print(name, str(e), flush=True)
            if len(pair) == 2 and scene == "editor":
                if pair["dark"]["media"] != pair["light"]["media"]:
                    report["failures"][key] = "theme changed viewport media"
            (output / "checks.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    print("Stage3D", len(report["captures"]), "captures", report["failures"])
    if report["failures"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
