#!/usr/bin/env python3
"""Maximum 1,000 physical lines per source file, including comments and blanks."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

LIMIT = 1000
ROOT = Path(__file__).resolve().parents[1]
BINARY = {
    ".mp3", ".mp4", ".mov", ".webm", ".mkv", ".m4v", ".wav", ".aac", ".flac",
    ".jpg", ".jpeg", ".avif", ".webp", ".gif", ".png", ".ico", ".icns", ".pdf",
    ".ttf", ".otf", ".woff", ".woff2", ".zip", ".gz", ".xz", ".safetensors",
    ".dmg", ".pyc", ".deb", ".dll", ".exe", ".so", ".dylib", ".wasm", ".bin",
}
LOCKFILES = {"Cargo.lock", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "bun.lock"}


def is_source(path):
    """Opt out data by name, so new languages and extensionless scripts count."""
    if path.name in LOCKFILES or path.suffix.lower() in BINARY | {".md", ".rst", ".adoc"}:
        return False
    if path.parts[:2] == ("docs", "evidence") and path.suffix in {".json", ".jsonl", ".csv"}:
        return False
    return True


def physical_lines(data):
    if data.startswith((b"\xff\xfe", b"\xfe\xff")):
        data = data.decode("utf-16").encode()
    normalized = data.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
    return normalized.count(b"\n") + int(bool(normalized) and not normalized.endswith(b"\n"))


def index_files(repo):
    """Read blobs from the index. An unstaged trim must not hide a violation."""
    entries = subprocess.check_output(["git", "ls-files", "--stage", "-z"], cwd=repo)
    with subprocess.Popen(["git", "cat-file", "--batch"], cwd=repo,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            for record in entries.split(b"\0"):
                if not record:
                    continue
                meta, name = record.split(b"\t", 1)
                mode, oid, stage = meta.split()
                path = Path(os.fsdecode(name))
                if stage != b"0":
                    raise ValueError(f"Unmerged file: {path}")
                if not mode.startswith(b"100") or not is_source(path):
                    continue
                proc.stdin.write(oid + b"\n")
                proc.stdin.flush()
                header = proc.stdout.readline().split()
                if len(header) != 3 or header[1] != b"blob":
                    raise ValueError(f"Cannot read staged source: {path}")
                size = int(header[2])
                data = proc.stdout.read(size)
                if len(data) != size or proc.stdout.read(1) != b"\n":
                    raise ValueError(f"Incomplete staged source: {path}")
                yield path, data
        finally:
            proc.stdin.close()
    if proc.returncode:
        raise ValueError("git cat-file failed")


def disk_files(repo):
    if (repo / ".git").exists():
        names = subprocess.check_output(
            ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"], cwd=repo)
        paths = (Path(os.fsdecode(s)) for s in names.split(b"\0") if s)
    else:
        # A source-only archive / container build context has no Git index.
        def tree():
            for directory, children, filenames in os.walk(repo):
                children[:] = [c for c in children if c not in {".git", "target", "node_modules", "__pycache__", ".secrets"}]
                for name in filenames:
                    yield (Path(directory) / name).relative_to(repo)
        paths = tree()
    for path in paths:
        f = repo / path
        if is_source(path) and not f.is_symlink() and f.is_file():
            yield path, f.read_bytes()


def check(repo, staged):
    rows = []
    bad = []
    for path, data in (index_files(repo) if staged else disk_files(repo)):
        n = physical_lines(data)
        rows.append((n, path.as_posix()))
        if n > LIMIT:
            bad.append(f"{path.as_posix()}  {n} lines (limit {LIMIT}, over by {n - LIMIT})")
    if not rows:
        raise ValueError(f"No source files found in {repo.name}")
    n, name = max(rows)
    label = "workspace" if (repo / "CONTEXT.md").exists() else repo.name
    print(f"{label}  {len(rows)} files checked, longest {name} ({n}/{LIMIT})")
    for message in sorted(bad):
        print(message, file=sys.stderr)
    if bad:
        print("Split the file by responsibility before committing.", file=sys.stderr)
    return not bad


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staged", action="store_true", help="read the complete Git index")
    parser.add_argument("--all", action="store_true", help="also check adjacent nested Paida repos")
    parser.add_argument("--tree", type=Path, help="source-only build directory to inspect")
    args = parser.parse_args()
    root = (args.tree or ROOT).resolve()
    repos = [root]
    if args.all:
        repos.extend(path for path in [root / "paida", root / "server"] if (path / ".git").exists())
    try:
        results = [check(repo, args.staged) for repo in repos]
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Source length check failed: {error}", file=sys.stderr)
        return 2
    return 0 if all(results) else 1


if __name__ == "__main__":
    sys.exit(main())
