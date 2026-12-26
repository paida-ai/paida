"""Prove what the selected frame actually shows, independently of UI labels."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess


def observe(file, box):
    # The horizontal scan lies on the chart's blue centre line. Its yellow bar
    # is 16 pixels wide in the 320 x 180 source and moves five pixels per frame.
    cx, cy, width = box
    start = cx - width // 2
    row = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file", "-i", str(file),
        "-vf", f"crop={width}:1:{start}:{cy},format=rgb24", "-frames:v", "1",
        "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1",
    ], timeout=20)
    if len(row) != 3 * width:
        raise ValueError("Incomplete row")
    yellow = [x for x, (r, g, b) in enumerate(zip(row[::3], row[1::3], row[2::3]))
              if r > 217 and 169 < g < 249 and b < 181]
    if not yellow or yellow[-1] - yellow[0] + 1 != len(yellow):
        raise ValueError(f"Could not identify the moving bar in {file.name}")
    if abs(len(yellow) * 320 / width - 16) > 3:
        raise ValueError(f"Invalid chart scale for {file.name}")
    return round((sum(yellow) / len(yellow) + .5) * 320 / width, 4)


def run(folder):
    data = json.loads((folder / "summary.json").read_bytes())
    # At scale 1 the fitted 16:9 movie is centred on these two viewport boxes.
    positions = {(1280, 800): (436, 300, 780), (840, 560): (250, 200, 443)}
    results = []
    for case in data["cases"]:
        box = positions[tuple(case["viewport"])]
        for label in ("source", "edit", "restored", "candidate", "short"):
            shot = case["screens"][label]
            name = shot["file"]
            if Path(name).name != name:
                raise ValueError("Unexpected image path")
            file = folder / name
            if sha256(file.read_bytes()).hexdigest() != shot["sha256"]:
                raise ValueError("Image digest mismatch")
            take = "candidate" if label in ("candidate", "short") else "original"
            expected = case[take]["motion"]["x_at_original_time"]
            actual = observe(file, box)
            results.append(dict(file=name, take=take, target_frame=24, expected_x=expected,
                                observed_x=actual, poster=abs(actual - 40) < 2,
                                matched=abs(expected - actual) < 2))
    return dict(samples=results, matched=sum(r["matched"] for r in results),
                posters=sum(r["poster"] for r in results))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    report = run(args.folder)
    with args.output.open("x", encoding="utf8") as f:
        json.dump(report, f, indent=2)
        f.write("\n")
    print("Correct pictures", report["matched"], "poster images", report["posters"])
    if len(report["samples"]) != 10 or report["matched"] != 10:
        raise SystemExit("At least one selected frame differs from the displayed picture")
