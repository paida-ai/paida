"""Explicitly prepare offline test assets. No credentials or executable model code."""
import argparse
from pathlib import Path
from huggingface_hub import snapshot_download, hf_hub_download

parser=argparse.ArgumentParser()
parser.add_argument("models",type=Path)
args=parser.parse_args()
snapshot_download("Lykon/dreamshaper-8",revision="a7e52b98680b1ba8ff7bce97c7f9f2e2e5337917",
    local_dir=args.models/"base",allow_patterns=["model_index.json","scheduler/scheduler_config.json",
    "tokenizer/*","*/config.json","*/preprocessor_config.json","*.fp16.safetensors"],token=False,max_workers=3)
hf_hub_download("ByteDance/AnimateDiff-Lightning","animatediff_lightning_4step_diffusers.safetensors",
    revision="027c893eec01df7330f5d4b733bc9485ee02e8b2",local_dir=args.models,token=False)
