"""Exercise Rune's actual macOS AX role fallback, without opening a window.

In a throwaway copy, sample the real SharedA11yTree just before calling
AppKit. try_write is deterministic even when there is no queued worker, so
the old lock ordering can be proved without intentionally hanging the test.
"""
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
TEST = "feed_exposes_group_role_application_group_subrole_and_feed_role_description"
MARKER = "AX_WRITER_FREE="
PROBE = """impl SharedA11yTree {
    pub(crate) fn check_role_fallback(&self) {
        eprintln!("AX_WRITER_FREE={}", self.0.try_write().is_ok());
    }
}
"""


def inject(source, token, before):
    if source.count(token) != 1:
        raise SystemExit(f"Unexpected pinned Rune source around {token!r}")
    return source.replace(token, before + token)


def check():
    if sys.platform != "darwin":
        raise SystemExit("The native accessibility regression requires macOS")
    env = {**os.environ, "CARGO_NET_OFFLINE": "true"}
    # Inspect Cargo's actual selection, including CI's existing local override.
    arch = "aarch64" if platform.machine() == "arm64" else "x86_64"
    metadata = json.loads(subprocess.check_output(
        [
            sys.executable, "-B", HERE / "paida-cargo.py", "metadata",
            "--locked", "--offline", "--format-version", "1",
            "--filter-platform", f"{arch}-apple-darwin",
        ],
        text=True, env=env, cwd=ROOT,
    ))
    [package] = [p for p in metadata["packages"] if p["name"] == "rune-a11y"]
    source = Path(package["manifest_path"]).resolve().parent
    if source.parent != ROOT / "target/desktop-media":
        raise SystemExit("Cargo did not select the local macOS accessibility override")

    with tempfile.TemporaryDirectory(prefix="paida-mac-ax-") as tmp:
        crate = Path(tmp) / "a11y"
        shutil.copytree(source, crate)
        env.update(CARGO_TARGET_DIR=str(Path(tmp) / "build"), GIT_CEILING_DIRECTORIES=tmp)
        tree = crate / "src/tree.rs"
        node = crate / "src/macos/node.rs"
        text = tree.read_text(encoding="utf-8")
        tree.write_text(inject(text, "impl SharedA11yTree {", PROBE), encoding="utf-8")
        fixed = node.read_text(encoding="utf-8")
        subprocess.run(
            ["git", "apply", "--reverse", HERE / "rune-macos-ax.patch"],
            check=True, cwd=crate, env=env,
        )
        original = node.read_text(encoding="utf-8")
        for version, content, expected in [
            ("pinned", original, "false"),
            ("patched", fixed, "true"),
        ]:
            instrumented = inject(
                content, "msg_send_super![",
                "self.ivars().context.upgrade()?.tree.check_role_fallback();\n",
            )
            node.write_text(instrumented, encoding="utf-8")
            result = subprocess.run(
                [
                    sys.executable, "-B", HERE / "paida-cargo.py", "test",
                    "--manifest-path", crate / "Cargo.toml", "--offline",
                    "--features", "macos", "--lib", TEST, "--", "--nocapture",
                ],
                cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT, timeout=180,
            )
            readings = [
                line.split(MARKER, 1)[1].strip()
                for line in result.stdout.splitlines()
                if MARKER in line
            ]
            if result.returncode or not readings or set(readings) != {expected}:
                print(result.stdout, file=sys.stderr)
                raise SystemExit(f"{version} AX writer availability should be {expected}")
            print(f"{version}: native role descriptions passed, writer available = {expected}")


if __name__ == "__main__":
    check()
