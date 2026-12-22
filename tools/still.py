"""Optional local diffusion inference. Only a private work directory is exposed."""
import os
import pathlib
import sys

def main():
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
    os.environ["PYTORCH_ENABLE_MPS_FALLBACK"] = "1"
    import torch
    import numpy as np
    from PIL import Image
    from diffusers import StableDiffusionInpaintPipeline, DPMSolverMultistepScheduler

    base, mode, seed = sys.argv[1:]
    device = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"
    dtype = torch.float16 if device == "cuda" else torch.float32
    pipe = StableDiffusionInpaintPipeline.from_pretrained(
        str(pathlib.Path(base) / "base"), variant="fp16", use_safetensors=True,
        torch_dtype=dtype, local_files_only=True,
    )
    pipe.scheduler = DPMSolverMultistepScheduler.from_config(
        pipe.scheduler.config, use_karras_sigmas=True, algorithm_type="dpmsolver++"
    )
    pipe.set_progress_bar_config(disable=True)
    if device == "mps":
        pipe.enable_attention_slicing(4)
    pipe.to(device)
    generator = torch.Generator(device="cpu").manual_seed(int(seed))
    prompt = sys.stdin.read().strip()
    pano = mode == "panorama"
    if pano:
        prompt = (prompt + ", " if prompt else "") + (
            "continuous wide panoramic landscape, equirectangular 360 degree environment, "
            "matching surroundings and light, detailed, cinematic still"
        )
    negative = "text, logo, watermark, split screen, borders, duplicate scene, low quality, blurry"

    def numerical_check(_pipe, step, _t, data):
        if step in (0, steps_in_run-1) and not torch.isfinite(data["latents"]).all():
            raise RuntimeError("Diffusion produced non-finite latents")
        return data

    steps_in_run=0
    def run(pixels, alpha, steps):
        nonlocal steps_in_run
        steps_in_run=steps
        width,height = pixels.size
        with torch.inference_mode():
            result = pipe(
                prompt=prompt, negative_prompt=negative, image=pixels, mask_image=alpha,
                width=width,height=height, generator=generator,callback_on_step_end=numerical_check,
                strength=1.0, num_inference_steps=steps, guidance_scale=6.5,
            )
        if result.nsfw_content_detected and any(result.nsfw_content_detected):
            raise ValueError("请调整图片或提示词后再试")
        if device == "mps":
            torch.mps.synchronize()
            torch.mps.empty_cache()
        return result.images[0]

    source=Image.open('image.png').convert("RGB")
    selection=Image.open('mask.png').convert("L")
    result=run(source, selection, 20)
    if pano:
        # Rotate the longitude seam into the middle of a second inference
        # window. The caller restores the original source at full resolution.
        pathlib.Path("seam").touch()
        w,h=result.size
        texture=np.roll(np.array(result),w//2,axis=1)
        strip=texture[:,w//4:3*w//4]
        x=np.arange(strip.shape[1],dtype=np.float32)
        dist=np.abs(x-x.size/2+0.5)
        band=np.broadcast_to((dist<w/16).astype(np.uint8)*255,strip.shape[:2])
        repair=run(Image.fromarray(strip), Image.fromarray(band),14)
        weight=np.clip((w/16-dist)/(w/48),0,1)[None,:,None]
        strip[:]=(strip*(1-weight)+np.asarray(repair)*weight).round().astype(np.uint8)
        result=Image.fromarray(np.roll(texture,-w//2,axis=1))
    result.save("result.png")

if __name__=="__main__":
    main()
