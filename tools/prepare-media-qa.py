"""Prepare the pinned media dependency in the project's target directory.

The desktop configuration only changes SDR presentation, not the source media.
The patched copy lives under target, not the original checkout or Cargo cache.
Only the pinned source is accepted. No command writes a global Cargo config.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import argparse
import sys

HERE=Path(__file__).resolve().parent
ROOT=HERE.parent
REV="31baa59c14d3279d92e98e4a49e8f3d8e5410367"
UPSTREAM="https://github.com/anomalyco/rune"
STILL_SHA="9d0e99c95be3a5d5251be8cea53ef391279d05b9a2f21c780578d0e42cdb195f"
WIN_SHA="8dbedc6a105e87d1a8fbb663fb5525035539f5d1ff6ed24c6c01f2360c7c9f2d"

def source(windows):
    metadata=json.loads(subprocess.check_output([
        "cargo","metadata","--locked","--format-version","1",
        "--filter-platform","x86_64-pc-windows-msvc" if windows else
        "aarch64-apple-darwin" if sys.platform == "darwin" else "x86_64-unknown-linux-gnu"
    ],cwd=ROOT))
    package=next(p for p in metadata["packages"] if p["name"]=="rune-media-av")
    expected=f"git+{UPSTREAM}?rev={REV}#{REV}"
    if package["source"]!=expected:
        raise SystemExit("Review the media override before changing the pinned Rune version")
    src=Path(package["manifest_path"]).parent
    path="src/video/windows/decoder.rs" if windows else "src/video/linux/still.rs"
    if digest(src/path)!=(WIN_SHA if windows else STILL_SHA):
        raise SystemExit("Unknown Rune virtual decoder version")
    return src

def digest(path):
    return hashlib.sha256(path.read_bytes().replace(b"\r\n",b"\n")).hexdigest()

def standalone_manifest(src):
    # Keep the same features and Git source IDs for all sibling Rune crates.
    # Only the media crate uses the patched local sources.
    workspace=(src.parents[1]/"Cargo.toml").read_text(encoding="utf-8")
    crate=(src/"Cargo.toml").read_text(encoding="utf-8").split("[lints]")[0]
    lines=[crate,"[workspace]","[workspace.package]",'edition = "2024"',
           'license = "MIT"',"[workspace.dependencies]"]
    for dep in sorted(set(re.findall(r"^([\w-]+) = \{ workspace = true",crate,re.M))):
        entry=re.search("^"+re.escape(dep)+" = .*$",workspace,re.M)
        if entry is None:
            raise SystemExit(f"Missing pinned workspace requirement: {dep}")
        lines.append(re.sub(r'path = "[^"]+"',f'git = "{UPSTREAM}", rev = "{REV}"',entry.group(0)))
    return "\n".join(lines)+"\n"

def prepare():
    parser=argparse.ArgumentParser()
    mode=parser.add_mutually_exclusive_group()
    mode.add_argument("--windows-software",action="store_true")
    mode.add_argument("--desktop",action="store_true")
    args=parser.parse_args()
    windows=args.windows_software or sys.platform == "win32"
    src=source(windows)
    target=ROOT/"target"/("desktop-media" if args.desktop else "windows-qa" if windows else "linux-qa")
    target.mkdir(parents=True,exist_ok=True)
    patches=[HERE/("rune-windows-color.patch" if windows else "rune-sdr.patch")]
    if not args.desktop and not windows:
        patches.append(HERE/"linux-virtual.patch")
    key=hashlib.sha256("".join(digest(p) for p in [Path(__file__),*patches]).encode()).hexdigest()
    override=target/("rune-media-av-"+REV[:9]+"-"+key[:12])
    if not override.is_dir():
        with tempfile.TemporaryDirectory(dir=target) as d:
            stage=Path(d)/"media"
            shutil.copytree(src,stage)
            shutil.copyfile(src.parents[1]/"LICENSE",stage/"LICENSE")
            (stage/"Cargo.toml").write_text(standalone_manifest(src),encoding="utf-8")
            if args.windows_software:
                decoder=stage/"src/video/windows/decoder.rs"
                text=decoder.read_text(encoding="utf-8")
                marker="    let deadline = rune_core::time::now() + GPU_WAIT;"
                assert text.count(marker)==1
                # The software experiment never provides a D3D presentation
                # device. Do not spend three seconds waiting for it on each
                # open, seek and frame step. Leave normal hardware use intact.
                gate='''    if force_software_decode()
        && std::env::var_os("PAIDA_CPU_PREVIEW").is_some_and(|v| v == "1")
    {
        return None;
    }
'''
                decoder.write_text(text.replace(marker,gate+marker), encoding="utf-8")
            for patch in patches:
                # Git ships on all development hosts. Keep the temporary copy
                # outside its enclosing worktree for git apply's path rules.
                subprocess.run(
                    ["git", "apply", "--unidiff-zero", "--ignore-space-change", str(patch)],
                    cwd=stage, env={**os.environ, "GIT_CEILING_DIRECTORIES": str(stage.parent)},
                    check=True)
            stage.rename(override)
    config=target/"paths.toml"
    config.write_text("paths = ["+json.dumps(str(override),ensure_ascii=False)+"]\n",encoding="utf-8")
    print(config)

if __name__=="__main__":
    prepare()
