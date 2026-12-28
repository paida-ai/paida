"""Prepare the pinned media and macOS accessibility overrides under target.

The desktop overrides cover SDR presentation, macOS AX and Linux video clocks.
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

LINUX_CLOCK_SHA = {
    "abi.rs": "0ae2a601bc116184ef665eb19a03962dd2b57ce6f144307e52d5df050090cdb7",
    "ffi.rs": "3d2ed7a9865f5614cfb17bdd4dfd559a989c3da809b998b54db43208d11d1e69",
}

AX_SOURCE_SHA="fd4c0d5391048bda898269d63746eaa9de159b8021c932144593eabe79e5c4dd"
AX_FIXED_SHA="82c3637f0ed07a0ad888809cee0995421cea1960a54cff31dc2594bddb348bb5"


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
    return src, metadata["packages"]

def digest(path):
    return hashlib.sha256(path.read_bytes().replace(b"\r\n",b"\n")).hexdigest()

def standalone_manifest(src):
    # Keep the same features and Git source IDs for all sibling Rune crates.
    # Only the overridden crate uses the patched local sources.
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

def tree_digest(root):
    # Hash every relative name and full file digest, ignoring checkout CRLF.
    h = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise SystemExit("Unexpected symlink in Rune sources")
        if path.is_file():
            h.update(path.relative_to(root).as_posix().encode() + b"\0")
            h.update(bytes.fromhex(digest(path)))
    return h.hexdigest()


def prepare_macos_ax(packages, target):
    # Rune's AXRoleDescription fallback enters AppKit again. Keep the fix
    # scoped to macOS and never touch the pinned checkout in Cargo's cache.
    package = next(p for p in packages if p["name"] == "rune-a11y")
    src = Path(package["manifest_path"]).parent
    if package["source"] != f"git+{UPSTREAM}?rev={REV}#{REV}":
        raise SystemExit("Review the macOS accessibility override before updating Rune")
    revision = subprocess.check_output(
        ["git", "-C", str(src), "rev-parse", "HEAD"], text=True
    ).strip()
    if revision != REV or tree_digest(src) != AX_SOURCE_SHA:
        raise SystemExit("Unexpected Rune accessibility revision or source hash")

    patch = HERE / "rune-macos-ax.patch"
    out = target / f"rune-a11y-{REV[:9]}-{digest(patch)[:12]}"
    if not out.is_dir():
        with tempfile.TemporaryDirectory(dir=target) as tmp:
            stage = Path(tmp) / "a11y"
            shutil.copytree(src, stage)
            shutil.copyfile(src.parents[1] / "LICENSE", stage / "LICENSE")
            (stage / "Cargo.toml").write_text(standalone_manifest(src), encoding="utf-8")
            subprocess.run(
                ["git", "apply", str(patch)], cwd=stage,
                env={**os.environ, "GIT_CEILING_DIRECTORIES": str(stage.parent)},
                check=True,
            )
            if digest(stage / "src/macos/node.rs") != AX_FIXED_SHA:
                raise SystemExit("The macOS accessibility patch did not match the reviewed change")
            stage.rename(out)
    if digest(out / "src/macos/node.rs") != AX_FIXED_SHA:
        raise SystemExit("Unexpected macOS accessibility override in target")
    return out


def install_media(stage, target):
    # Hash the actual package, including its generated manifest. A change
    # to another platform's preparation code must not invalidate this one.
    prefix = f"rune-media-av-{REV[:9]}-"
    checksum = tree_digest(stage)
    destination = target / (prefix + checksum[:12])
    # Reuse earlier cache keys only after comparing the complete contents.
    for candidate in [destination, *sorted(target.glob(prefix + "*"))]:
        if candidate.is_dir() and not candidate.is_symlink() and tree_digest(candidate) == checksum:
            return candidate
    try:
        stage.rename(destination)
    except OSError:
        if destination.is_symlink() or not destination.is_dir() or tree_digest(destination) != checksum:
            raise
    return destination


def prepare():
    parser=argparse.ArgumentParser()
    mode=parser.add_mutually_exclusive_group()
    mode.add_argument("--windows-software",action="store_true")
    mode.add_argument("--desktop",action="store_true")
    args=parser.parse_args()
    windows=args.windows_software or sys.platform == "win32"
    src, packages = source(windows)
    target=ROOT/"target"/("desktop-media" if args.desktop else "windows-qa" if windows else "linux-qa")
    target.mkdir(parents=True,exist_ok=True)
    patches=[] if windows else [HERE/"rune-sdr.patch"]
    if sys.platform.startswith("linux") and not windows:
        for filename, expected in LINUX_CLOCK_SHA.items():
            if digest(src / "src/video/linux" / filename) != expected:
                raise SystemExit(f"Review the Linux video clock patch for {filename}")
        patches.append(HERE / "rune-linux-time.patch")
    if not args.desktop and not windows:
        patches.append(HERE/"linux-virtual.patch")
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
        override = install_media(stage, target)
    paths = [str(override)]
    if sys.platform == "darwin" and args.desktop and not windows:
        paths.append(str(prepare_macos_ax(packages, target)))
    config=target/"paths.toml"
    config.write_text("paths = "+json.dumps(paths,ensure_ascii=False)+"\n",encoding="utf-8")
    print(config)

if __name__=="__main__":
    prepare()
