"""Prepare one project-local Cargo path override for Rune's virtual Linux clock.

The real-time player and the normal release build are intentionally unchanged.
The patched copy lives under target, not the original checkout or Cargo cache.
Only the pinned source is accepted. No command writes a global Cargo config.
"""
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

HERE=Path(__file__).resolve().parent
ROOT=HERE.parent
REV="31baa59c14d3279d92e98e4a49e8f3d8e5410367"
UPSTREAM="https://github.com/anomalyco/rune"
STILL_SHA="9d0e99c95be3a5d5251be8cea53ef391279d05b9a2f21c780578d0e42cdb195f"

def source():
    metadata=json.loads(subprocess.check_output([
        "cargo","metadata","--locked","--format-version","1",
        "--filter-platform","x86_64-unknown-linux-gnu"
    ],cwd=ROOT))
    package=next(p for p in metadata["packages"] if p["name"]=="rune-media-av")
    expected=f"git+{UPSTREAM}?rev={REV}#{REV}"
    if package["source"]!=expected:
        raise SystemExit("Review the Linux virtual decoder patch before changing the pinned Rune version")
    src=Path(package["manifest_path"]).parent
    if digest(src/"src/video/linux/still.rs")!=STILL_SHA:
        raise SystemExit("Unknown Rune virtual decoder version")
    return src

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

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
    src=source()
    target=ROOT/"target"/"linux-qa"
    target.mkdir(parents=True,exist_ok=True)
    patch=HERE/"linux-virtual.patch"
    override=target/("rune-media-av-"+REV[:9]+"-"+digest(patch)[:12])
    if not override.is_dir():
        with tempfile.TemporaryDirectory(dir=target) as d:
            stage=Path(d)/"media"
            shutil.copytree(src,stage)
            shutil.copyfile(src.parents[1]/"LICENSE",stage/"LICENSE")
            (stage/"Cargo.toml").write_text(standalone_manifest(src),encoding="utf-8")
            subprocess.run(["patch","-p1","-i",str(patch)],cwd=stage,check=True)
            stage.rename(override)
    config=target/"paths.toml"
    config.write_text("paths = ["+json.dumps(str(override),ensure_ascii=False)+"]\n",encoding="utf-8")
    print(config)

if __name__=="__main__":
    prepare()
