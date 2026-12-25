"""Run the Rune client's own live-window trace against a temporary large canvas.

No desktop input automation or screen capture. Only Rune's built-in test clock
and the app's own native frame timestamps are used. Never mix CPU-submit and
display presentation timestamps.
"""
import argparse
import json
import math
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def board(count):
    data = dict(view=dict(offset=[0, 0], zoom=0.74), next=count, nodes={}, links=[])
    for index in range(count):
        number = index + 1
        video = index % 5 == 0
        image = "samples/portrait.jpg" if index % 2 == 0 else "samples/tram.jpg"
        clip = dict(id=1, file="samples/window.mp4", width=512, height=288, duration=2)
        data["nodes"][str(number)] = dict(
            id=number, title=f"素材 {index:04}", prompt="", kind="Video" if video else "Image",
            pos=[132 + index % 10 * 278, 130 + index // 10 * 208], size=[218, 122.625],
            image=None if video else image,
            roll=dict(selected=1 if video else None, clips=[clip] if video else []),
        )
        if index:
            data["links"].append([index, number])
        if index > 9 and index % 2 == 0:
            data["links"].append([number - 10, number])
    return data


def actions():
    # The renderer can run slowly on a software GPU. Keep supplying moves
    # until the configured number of native frames has actually been traced.
    out = []
    for i in range(150):
        direction = 1 if i % 4 < 2 else -1
        source = dict(x=10, y=225, button="middle") if i % 2 == 0 else dict(key="node-body-2")
        out.append(dict(t=round(0.4 + i * 1.25, 3), type="drag", dur=1.2,
                        dx=direction * 48, dy=direction * 17, **source))
    return dict(events=out)


def stats(values):
    values = sorted(values)
    if not values:
        return None
    def pct(p):
        return round(values[math.ceil(len(values) * p / 100) - 1], 3)
    return dict(n=len(values), p50=pct(50), p95=pct(95), p99=pct(99),
                max=pct(100), gt50=sum(v > 50 for v in values))


def measure(path, count, trial, links):
    with path.open(encoding="utf-8") as f:
        header = json.loads(next(f))
        rows = [json.loads(line) for line in f]
    assert header["clock"] == "wall", header
    titles = {d["id"]: d["nm"].split("/")[-1] for row in rows for d in row.get("m", [])}
    target_ids = {i for i, key in titles.items() if key == "node-body-2"}
    assert target_ids, "the test card was not drawn"
    cells = [e[1:3] for row in rows for e in row.get("e", []) if e[0] in target_ids and len(e) > 2]
    if len(cells) < 3 or len(set(map(tuple, cells))) < 3:
        raise RuntimeError("motion not observed in the rendered element tree")
    # Exclude cold open and the brief interval before the first pointer press.
    warm = [row for row in rows if row["t"] >= 500]
    submit = [b["t"] - a["t"] for a, b in zip(warm, warm[1:])]
    presented = [x["present_dt_ms"] for x in warm if x.get("present_dt_ms") is not None]
    cpu = [x["quality"]["cpu_ms"] for x in warm if "quality" in x]
    assert len(submit) >= 25, "not enough active window samples"
    return dict(os=platform.system(), arch=platform.machine(), backend=os.getenv("RUNE_UNIX_BACKEND"),
                trial=trial, nodes=count, links=links, motion_samples=len(cells),
                viewport=[header["width"], header["height"]], scale=header.get("scale"),
                hz=header.get("hz"), wall_ms=rows[-1]["t"], frames=len(rows),
                submit_ms=stats(submit), presentation_ms=stats(presented), cpu_ms=stats(cpu))


def passive_measure(path, count, trial, links):
    # The wall clock comes from on_frame_encoded and on_frame_presented,
    # rather than the frame-forcing motion trace. Ignore only startup.
    events = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]
    moves = [e for e in events if "gesture" in e]
    if not moves:
        raise RuntimeError("the live test received no pointer input")
    first_move = moves[0].get("delivered_ms",moves[0]["at"])
    start = first_move + 120
    frames = [e for e in events if e.get("submitted_ms", -1) >= start]
    actual = {e["seq"]: e["presented_ms"] for e in events if "presented_ms" in e}
    drawn = [e for e in events if "anchor" in e]
    motion = {tuple(e["anchor"]) for e in drawn if e["anchor"]}
    assert len(motion) > 2 and all(e["nodes"] == count for e in drawn), "no verified movement"
    assert len(frames) > 3
    def intervals(values):
        return stats(b-a for a,b in zip(values,values[1:]))
    def feedback(release):
        return stats([e["delay_ms"] for e in events if "feedback" in e and
                      e["release"] == release and e["delay_ms"] is not None])
    submitted = [f["submitted_ms"] for f in frames]
    times = [actual[f["seq"]] for f in frames if actual.get(f["seq"]) is not None]
    return dict(os=platform.system(),arch=platform.machine(),backend=os.getenv("RUNE_UNIX_BACKEND"),
                trial=trial,nodes=count,links=links,viewport=drawn[-1]["viewport"],
                clock="passive",hz=next((e["hz"] for e in frames if e["hz"]),None),
                first_input_dispatch_ms=round(first_move,3),
                wall_ms=submitted[-1]-submitted[0],motion_samples=len(motion),frames=len(frames),
                missing_feedback=sum(f["seq"] not in actual for f in frames),
                dropped=sum(f["seq"] in actual and actual[f["seq"]] is None for f in frames),
                submit_ms=intervals(submitted),presentation_ms=intervals(times),
                build_ms=stats([f["update_ms"] for f in frames if f["update_ms"] is not None]),
                press_feedback_ms=feedback(False),release_feedback_ms=feedback(True))


def run():
    parser = argparse.ArgumentParser()
    parser.add_argument("--frames", type=int, default=500)
    parser.add_argument("--passive", action="store_true")
    parser.add_argument("--pan-only",action="store_true",
        help="use app-driven camera movement to compare rendering paths without input dispatch")
    parser.add_argument("--seconds",type=int,default=7)
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--sizes", type=int, nargs="+", default=[100, 500, 1000])
    parser.add_argument("--keep-traces", action="store_true")
    parser.add_argument("--evidence", type=Path, default=ROOT/"evidence")
    parser.add_argument("--exe", type=Path, default=ROOT/"target/release"/("paida.exe" if os.name == "nt" else "paida"))
    args = parser.parse_args()
    if args.pan_only:
        args.passive=True
    args.evidence.mkdir(parents=True, exist_ok=True)
    tag = os.getenv("RUNE_UNIX_BACKEND", platform.system().lower())
    mode = "passive" if args.passive else "native"
    if args.pan_only:
        mode="pan-"+os.getenv("RUNE_CPU_FIRST","auto")
    output = args.evidence / f"{mode}-{tag}.jsonl"
    with tempfile.TemporaryDirectory(prefix="paida-native-") as tmp, output.open("w",encoding="utf-8") as dest:
        project = Path(tmp)
        shutil.copytree(ROOT/"samples", project/"samples")
        canvas = project/"episodes/ep01/canvases/main.canvas.json"
        canvas.parent.mkdir(parents=True)
        fixture = project/"script.json"
        fixture.write_text(json.dumps(actions()), encoding="utf-8")
        for trial in range(1, args.trials + 1):
            for size in args.sizes:
                data = board(size)
                canvas.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
                trace = (args.evidence if args.keep_traces else project)/f"{tag}-{mode}-{size}-{trial}.jsonl"
                env = {**os.environ, "PAIDA_SAMPLE_DIR": str(project)}
                cmd = [str(args.exe)]
                if args.pan_only:
                    env["PAIDA_CAMERA_BENCH"]="1"
                else:
                    cmd.extend(["--window-script",str(fixture)])
                if args.passive:
                    env.update(PAIDA_FRAME_EVIDENCE=str(trace.resolve()),PAIDA_FRAME_SECONDS=str(args.seconds))
                else:
                    cmd.extend(["--native","--trace", str(trace), "--frames", str(args.frames)])
                subprocess.run(cmd, env=env, timeout=(args.seconds + 35 if args.passive else 145), check=True)
                result = (passive_measure if args.passive else measure)(trace, size, trial, len(data["links"]))
                result["cpu_first"]=env.get("RUNE_CPU_FIRST","auto")
                result["clock"]=mode
                line = json.dumps(result)
                print("NATIVE",line,flush=True)
                print(line, file=dest, flush=True)


if __name__ == "__main__":
    run()
