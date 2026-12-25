"""Run Cargo with the same pinned media code used to package Paida."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def run_cargo(args, override=()):
    command = ["cargo", *override, *args]
    if args[:1] != ["test"]:
        return subprocess.call(command, cwd=ROOT)
    # Tests can run real desktop code, including asynchronous autosave and
    # generation reconciliation. Isolate the entire device, even on CI.
    with tempfile.TemporaryDirectory(prefix="paida-cargo-test-") as tmp:
        device = Path(tmp).resolve()
        env = os.environ.copy()
        for key in ("PAIDA_GENERATION_CONFIG", "PAIDA_PROJECT_DIR", "PAIDA_FIXTURE_PROCESS"):
            env.pop(key, None)
        env.setdefault("CARGO_HOME", str(Path.home() / ".cargo"))
        env.setdefault("RUSTUP_HOME", str(Path.home() / ".rustup"))
        env.update(
            HOME=str(device), USERPROFILE=str(device),
            APPDATA=str(device / "config"), LOCALAPPDATA=str(device / "local"),
            XDG_CONFIG_HOME=str(device / "config"), XDG_DATA_HOME=str(device / "data"),
            XDG_CACHE_HOME=str(device / "cache"), PAIDA_NO_KEYCHAIN="1",
            PAIDA_LIBRARY_DIR=str(device / "projects"),
            PAIDA_DESKTOP_STATE=str(device / "desktop.json"),
            PAIDA_DIALOGUE_DB=str(device / "conversations.sqlite"),
            PAIDA_TASK_JOURNAL_PATH=str(device / "tasks.json"),
            PAIDA_RECEIPTS_PATH=str(device / "receipts.json"),
        )
        return subprocess.call(command, cwd=ROOT, env=env)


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
        return run_cargo(args)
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
    return run_cargo(args, override)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
