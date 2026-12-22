"""Opt-in, offline AnimateDiff smoke generator. No web calls or hosted account."""
import argparse
import os
import pathlib
import sys
import subprocess

def render(base, prompt, seed, out, frames, width, height, ffmpeg):
    import torch
    from diffusers import AnimateDiffPipeline, MotionAdapter, EulerDiscreteScheduler
    from safetensors.torch import load_file

    device = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"
    dtype = torch.float32 if device == "cpu" else torch.float16
    adapter = MotionAdapter().to(dtype=dtype)
    adapter.load_state_dict(load_file(str(base / "animatediff_lightning_4step_diffusers.safetensors")))
    pipe = AnimateDiffPipeline.from_pretrained(
        str(base / "base"),
        motion_adapter=adapter, torch_dtype=dtype, use_safetensors=True, variant="fp16", local_files_only=True,
    )
    pipe.scheduler = EulerDiscreteScheduler.from_config(
        pipe.scheduler.config, timestep_spacing="trailing", beta_schedule="linear"
    )
    pipe.enable_vae_slicing()
    if device == "mps":
        pipe.enable_attention_slicing(4)
    def flush(_pipe, _i, _time, inputs):
        if device == "mps":
            torch.mps.synchronize()
            torch.mps.empty_cache()
        return inputs
    pipe.to(device)
    print(f"AnimateDiff-Lightning · {device} · {width}x{height} · {frames} frames · seed {seed}", flush=True)
    with torch.inference_mode():
        images=pipe(prompt=prompt, width=width, height=height, num_frames=frames, num_inference_steps=4,
            guidance_scale=1.0, callback_on_step_end=flush, generator=torch.Generator(device="cpu").manual_seed(seed)).frames[0]
    encode_rgb(ffmpeg, out, width, height,
               b"".join(frame.convert("RGB").tobytes() for frame in images))


def encode_rgb(ffmpeg, out, width, height, data):
    """The generator and the clean-install test use this same encoder."""
    out.parent.mkdir(parents=True,exist_ok=True)
    temp=out.with_suffix(".part.mp4")
    cmd=[str(ffmpeg),"-hide_banner","-y","-v","error","-f","rawvideo","-pix_fmt","rgb24","-s",f"{width}x{height}",
         "-r","8","-i","pipe:0","-vf","fps=24","-c:v","libx264","-threads","2","-crf","16","-g","12","-bf","0","-pix_fmt","yuv420p","-movflags","+faststart",str(temp)]
    try:
        result=subprocess.run(cmd,input=data,stderr=subprocess.PIPE,
                              creationflags=subprocess.CREATE_NO_WINDOW if os.name=="nt" else 0)
        if result.returncode:
            lines = result.stderr.decode("utf-8", "replace").strip().splitlines()
            detail = lines[0][:115] if lines else f"exit {result.returncode}"
            raise RuntimeError(f"FFmpeg 编码失败 · {detail}")
        temp.replace(out)
    finally:
        temp.unlink(missing_ok=True)

if __name__=="__main__":
    if marker:=os.environ.get("PAIDA_RUN_MARKER"):
        pathlib.Path(marker).touch()
    p=argparse.ArgumentParser()
    p.add_argument("--ffmpeg", type=pathlib.Path, default=pathlib.Path(os.environ.get("PAIDA_FFMPEG_DIR",""))/("ffmpeg.exe" if os.name=="nt" else "ffmpeg"))
    p.add_argument("--models",required=True,type=pathlib.Path)
    p.add_argument("--out",required=True,type=pathlib.Path)
    p.add_argument("--prompt")
    p.add_argument("--seed",default=3721,type=int)
    p.add_argument("--frames",default=16,type=int,choices=range(8,33))
    p.add_argument("--width",default=448,type=int)
    p.add_argument("--height",default=256,type=int)
    a=p.parse_args()
    if not all(64<=n<=768 and n%8==0 for n in (a.width,a.height)):
        p.error("width and height must be multiples of 8 in [64, 768]")
    os.environ["HF_HUB_OFFLINE"]="1"
    os.environ["HF_HUB_DISABLE_IMPLICIT_TOKEN"]="1"
    os.environ.setdefault("PYTORCH_ENABLE_MPS_FALLBACK","1")
    render(a.models,a.prompt or sys.stdin.read(),a.seed,a.out,a.frames,a.width,a.height,a.ffmpeg)
