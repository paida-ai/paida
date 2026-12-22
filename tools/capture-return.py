"""Verify the returned take in a new process, with no model environment."""
from pathlib import Path
import json,os,sys,subprocess,tempfile

root=Path(sys.argv[1]).resolve()
target=Path(sys.argv[2]).resolve()
target.mkdir(parents=True,exist_ok=True)
project=json.loads((root/"episodes/ep01/canvases/main.canvas.json").read_text(encoding="utf-8"))
selected=project["nodes"]["3"]["roll"]["selected"]
assert selected>2
env={key:value for key,value in os.environ.items() if not key.startswith("PAIDA_VIDEO_")}
env.update(PAIDA_PROJECT_DIR=str(root),HF_HUB_OFFLINE="1")
events=[
    {"t":0.35,"key":"play-3"},
    {"t":0.75,"key":"expand-3"},
    {"t":1.35,"key":"collapse"},
    {"t":1.95,"key":"open-history-3"},
    {"t":2.50,"key":f"play-3-{selected}"},
    {"t":3.8,"key":"close-history"},
]
with tempfile.TemporaryDirectory(prefix="paida-return-") as directory:
    previous=Path(directory)/"session.json"
    previous.write_text(json.dumps({"events":events}),encoding="utf-8")
    trace=Path(directory)/"timeline.jsonl"
    exe=sys.argv[3] if len(sys.argv)>3 else os.environ.get("PAIDA_CAPTURE_EXE")
    run=[exe] if exe else [sys.executable,"tools/paida-cargo.py","run","--release","--locked","--features","verify","--"]
    subprocess.run(run+["--script",str(previous),"--trace",str(trace),"--settle",
        "--frames","108","--fps","24","--video",str(target/"reopened.mp4"),"--scale","1"],env=env,check=True)
    events=[json.loads(i) for i in trace.read_text(encoding="utf-8").splitlines()]
    states=[(e["t"],m["nm"]) for e in events for m in e.get("m",[])]
    for suffix in [f"/movie-3-{selected}/footage-3", "/collapse", f"/movie-3-{selected}/footage-3-{selected}","/close-history"]:
        assert any(item.endswith(suffix) for _,item in states),suffix
    print(f"REOPENED ORIGINAL NODE · no model environment · {selected} · expanded and compared",flush=True)
