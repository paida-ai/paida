"""Render each QA state in an isolated client process with a bounded wait."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

dest=Path("evidence")
dest.mkdir(exist_ok=True)
exe=Path("target/release/paida.exe" if os.name=="nt" else "target/release/paida").resolve()
failures=[]
for scene,at in [("canvas",0),("compare",0),("playing",0.8),("expanded",1.25)]:
    out=dest/(scene+".png")
    args=[str(exe),"--snap",str(out.resolve()),"--fps","24","--settle"]
    if scene!="canvas":
        args+=["--scene",scene,"--at",str(at)]
    print("Capture",scene,flush=True)
    log=dest/(scene+"-capture.log")
    with tempfile.TemporaryDirectory(prefix="paida-shot-") as d, log.open("wb") as f:
        try:
            result=subprocess.run(args,env={**os.environ,"PAIDA_PROJECT_DIR":d},
                stdout=f,stderr=subprocess.STDOUT,timeout=65)
            if result.returncode or not out.exists() or out.stat().st_size<4096:
                failures.append((scene,result.returncode))
        except subprocess.TimeoutExpired:
            failures.append((scene,"timeout"))
    print(log.read_text(encoding="utf-8",errors="replace")[-780:])
if failures:
    print("Failed to capture",failures,file=sys.stderr)
    sys.exit(1)
