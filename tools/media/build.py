"""Build a relocatable, pinned media runtime. Only build hosts fetch sources."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
LOCK = json.loads((HERE / "sources.json").read_text(encoding="utf-8"))
ROOT = HERE.parents[1]
RECIPES = ["build.py", "build-codecs.sh", "build-gstreamer.sh", "sources.json", "NOTICE.txt"]


def sha(path):
    h = hashlib.sha256()
    with path.open("rb") as src:
        for block in iter(lambda: src.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def fetch(spec, cache, offline):
    file = cache / spec["name"]
    if file.is_file() and sha(file) == spec["sha256"]:
        return file
    if offline:
        raise SystemExit(f"Missing or corrupt source archive: {file.name}")
    for url in dict.fromkeys([spec["url"], spec.get("mirror", spec["url"])]):
        with tempfile.TemporaryDirectory(dir=cache) as temp:
            partial = Path(temp) / file.name
            for _ in range(3):
                result = subprocess.run(["curl", "--proto", "=https", "--proto-redir", "=https",
                    "--connect-timeout", "20", "--max-time", "300", "-fsSL",
                    "--continue-at", "-", "-o", str(partial), url])
                if result.returncode:
                    continue
                if sha(partial) != spec["sha256"]:
                    raise SystemExit(f"Source checksum mismatch: {file.name}")
                partial.replace(file)
                return file
    raise SystemExit(f"Could not fetch {file.name}")


def unpack(archive, target):
    target.mkdir()
    subprocess.run(["tar", "-xf", archive, "--strip-components=1", "-C", target], check=True)


def hashes(folder):
    return {str(p.relative_to(folder)): sha(p)
            for p in sorted(folder.rglob("*")) if p.is_file()}


def main():
    default = "macos" if sys.platform == "darwin" else "linux"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", choices=("windows", "linux", "macos"), default=default)
    parser.add_argument("--cache", type=Path, default=ROOT / "target/media-sources")
    parser.add_argument("--dest", type=Path)
    parser.add_argument("--work", type=Path, help="Keep a new build directory for diagnosis")
    parser.add_argument("--jobs", type=int, default=min(6, os.cpu_count() or 2))
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--fetch-only", action="store_true")
    parser.add_argument("--cli-only",action="store_true", help="Linux service without a desktop playback stack")
    args = parser.parse_args()
    target = args.platform
    if args.jobs < 1:
        parser.error("jobs must be positive")
    if args.cli_only and target != "linux":
        parser.error("--cli-only is for the Linux service image")
    inputs = ["ffmpeg", "x264", "dav1d"]
    if target == "linux" and not args.cli_only:
        inputs.extend(name for name in LOCK if name.startswith("gst"))
    elif target == "windows":
        inputs.append("zlib")
    args.cache.mkdir(parents=True, exist_ok=True)
    archives = {name: fetch(LOCK[name], args.cache.resolve(), args.offline) for name in inputs}
    if args.fetch_only:
        return
    machine = platform.machine().lower()
    if target == "windows":
        if not sys.platform.startswith("linux") or machine != "x86_64":
            parser.error("Cross-build Windows x64 on Linux x64 with MinGW-w64")
    elif target != default or sys.platform not in ("darwin", "linux"):
        parser.error("Use a native macOS or Linux build host")
    dest = (args.dest or ROOT / "target/media-runtime" / ("linux-cli" if args.cli_only else target)).resolve()
    dest.mkdir(parents=True, exist_ok=True)
    stamp = dest / "build.json"
    keys = {f: sha(HERE / f) for f in RECIPES}
    if stamp.is_file():
        previous = json.loads(stamp.read_text())
        if (previous.get("machine") == machine and previous.get("platform") == target
                and previous.get("components")==inputs and previous.get("recipe") == keys and previous.get("hashes")
                and previous["hashes"] == hashes(dest / "media")):
            print("Verified cached media tools", dest)
            return
    with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryDirectory(dir=dest) as stage:
        work = (args.work.resolve() if args.work else Path(tmp)) / "media-build"
        work.mkdir(parents=True)
        for name, archive in archives.items():
            unpack(archive, work / name)
        if target == "linux" and not args.cli_only:
            unpack(archives["ffmpeg"], work / "ffmpeg-decode")
        subprocess.run(["bash", HERE / "build-codecs.sh", target, str(args.jobs)], cwd=work, check=True)
        if target == "linux" and not args.cli_only:
            subprocess.run(["bash", HERE / "build-gstreamer.sh", str(args.jobs)], cwd=work, check=True)
        output = work / "out"
        sources = output / "sources"
        sources.mkdir()
        licenses = output / "licenses"
        licenses.mkdir()
        for recipe in RECIPES:
            shutil.copyfile(HERE / recipe, sources / recipe)
        for name, archive in archives.items():
            shutil.copyfile(archive, sources / archive.name)
            files = (["COPYING.GPLv2", "COPYING.LGPLv2.1", "LICENSE.md"] if name == "ffmpeg"
                     else ["LICENSE" if name == "zlib" else "COPYING"])
            for filename in files:
                shutil.copyfile(work / name / filename, licenses / f"{name}-{filename}.txt")
        shutil.copyfile(HERE / "NOTICE.txt", output / "NOTICE.txt")
        info = {"platform": target, "machine": machine, "components": inputs, "recipe": keys}
        (output / "runtime.json").write_text(json.dumps(info, indent=2) + "\n")
        staged = Path(stage) / "media"
        shutil.copytree(output, staged)
        info["hashes"] = hashes(staged)
        install = dest / "media"
        if install.exists():
            if not stamp.is_file():
                raise SystemExit(f"Refusing to overwrite an unmanaged directory: {install}")
            install.rename(Path(stage) / "previous")
        staged.rename(install)
        stamp.write_text(json.dumps(info, indent=2) + "\n")
        print("Built Paida media runtime", target, machine, install)


if __name__ == "__main__":
    main()
