"""Run the optional end-to-end generation check inside a temporary Python environment."""
from pathlib import Path
import os, subprocess, sys, tempfile, venv

def run(*parts):
    print("Running",parts[1:],flush=True)
    subprocess.run(parts,check=True)

with tempfile.TemporaryDirectory(prefix="paida-video-") as directory:
    tmp=Path(directory)
    os.environ.update(HF_HOME=str(tmp/"hf"),HF_HUB_DISABLE_IMPLICIT_TOKEN="1",HF_HUB_DISABLE_XET="1",
                      HF_HUB_DOWNLOAD_TIMEOUT="160",OMP_NUM_THREADS="2",MKL_NUM_THREADS="2",
                      PAIDA_SMALL_SAMPLE="1",PAIDA_GENERATED_EVIDENCE=str(Path("evidence/model-project").resolve()))
    py=tmp / ("py/Scripts/python.exe" if os.name=="nt" else "py/bin/python")
    os.environ.update(PAIDA_VIDEO_PYTHON=str(py),PAIDA_VIDEO_MODELS=str(tmp/"models"))
    venv.create(tmp/"py",with_pip=True)
    run(py,"-m","pip","install","-q","--no-cache-dir","torch==2.7.1","torchvision==0.22.1",
        "--index-url","https://download.pytorch.org/whl/cpu")
    run(py,"-m","pip","install","-q","--no-cache-dir","-r","tools/requirements-generation.txt")
    run(py,"tools/fetch-model.py",tmp/"models")
    if test:=os.environ.get("PAIDA_GENERATION_TEST"):
        run(test,"--ignored","--nocapture")
    else:
        run(sys.executable, "tools/paida-cargo.py", "test","--release","--features","verify","--locked","--test","generation","--","--ignored","--nocapture")
