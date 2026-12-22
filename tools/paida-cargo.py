"""Run Cargo with the same pinned media code used to package Paida."""
from pathlib import Path
import os
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]


def main(args):
    if args and args[0] in ("build", "check", "run", "test", "clippy"):
        status = subprocess.call([sys.executable, ROOT / "tools/check-lines.py"], cwd=ROOT, stdout=sys.stderr)
        if status:
            return status
    flags = " ".join(args).split(" -- ", 1)[0]
    profile, prepare = "desktop-media", ["--desktop"]
    if sys.platform.startswith("linux") and any(
        name in flags for name in ("verify", "record", "--all-features")
    ):
        profile, prepare = "linux-qa", []
    elif os.name == "nt" and ("software-preview" in flags or "--all-features" in flags):
        profile, prepare = "windows-qa", ["--windows-software"]
    elif os.name == "nt":
        return subprocess.call(["cargo", *args], cwd=ROOT)
    config = ROOT / "target" / profile / "paths.toml"
    local = ROOT / ".cargo" / "config.toml"
    # The disposable CI hosts already set the same override for commands
    # run by their native display, model and release test drivers.
    active = local.is_file() and config.is_file() and local.read_bytes() == config.read_bytes()
    override = []
    if not active:
        env = os.environ.copy()
        if "--offline" in args or "--frozen" in args:
            env["CARGO_NET_OFFLINE"] = "true"
        subprocess.run(
            [sys.executable, ROOT / "tools" / "prepare-media-qa.py", *prepare],
            cwd=ROOT, env=env, stdout=subprocess.DEVNULL, check=True,
        )
        override = ["--config", str(config)]
    return subprocess.call(["cargo", *override, *args], cwd=ROOT)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
