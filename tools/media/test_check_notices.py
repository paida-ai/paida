"""Offline unit tests for tools/media/check-notices.py."""

from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import plistlib
import shutil
import sys
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "check_notices",
    Path(__file__).with_name("check-notices.py"),
)
assert SPEC and SPEC.loader
cn = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = cn
SPEC.loader.exec_module(cn)

REPO_ROOT = Path(__file__).resolve().parents[2]


def _write(path: Path, data: bytes, *, executable: bool = False) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    if executable:
        path.chmod(0o755)


def _copy_notices(notice_root: Path) -> None:
    for installed_rel, source_rel in cn.NOTICE_SOURCES:
        dst = notice_root / installed_rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO_ROOT / source_rel, dst)


def _seed_media(media_root: Path, components: list[str]) -> None:
    (media_root / "licenses").mkdir(parents=True, exist_ok=True)
    (media_root / "runtime.json").write_text(
        json.dumps({"components": components}),
        encoding="utf-8",
    )
    for component in components:
        for name in cn.expected_license_files(component):
            _write(media_root / "licenses" / name, f"license for {component}\n".encode("utf-8"))


class CheckNoticesTests(unittest.TestCase):
    def test_macos_bundle_valid_and_rejects_missing_or_tampered_notice(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            app = Path(tmp) / "Paida.app"
            contents = app / "Contents"
            resources = contents / "Resources"
            _copy_notices(resources)
            _seed_media(resources / "media", ["ffmpeg", "x264", "dav1d"])
            _write(contents / "MacOS/Paida", b"bin", executable=True)
            _write(contents / "Helpers/ffmpeg", b"ff", executable=True)
            _write(contents / "Helpers/ffprobe", b"fp", executable=True)
            _write(resources / "Paida.icns", b"icns")
            with (contents / "Info.plist").open("wb") as handle:
                plistlib.dump({"CFBundleExecutable": "Paida"}, handle)

            evidence = Path(tmp) / "notices-mac.json"
            self.assertEqual(
                cn.main(["--platform", "macos", "--app", str(app), "--evidence", str(evidence)]),
                0,
            )
            report = json.loads(evidence.read_text(encoding="utf-8"))
            self.assertEqual(len(report["notices"]), len(cn.NOTICE_SOURCES))
            self.assertEqual(len(report["media_licenses"]), 5)

            (resources / "notices/rusqlite.txt").write_text("tampered\n", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "digest mismatch"):
                cn.verify_macos(app, REPO_ROOT)

            (resources / "notices/QuickJS.txt").unlink()
            with self.assertRaisesRegex(RuntimeError, "Missing notice"):
                cn.verify_macos(app, REPO_ROOT)

    def test_linux_valid_and_rejects_symlink_or_missing_launcher_flags(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "paida-preview"
            _copy_notices(root)
            _seed_media(
                root / "media",
                ["ffmpeg", "x264", "dav1d", "gstreamer", "gst-plugins-base", "gst-libav"],
            )
            for rel in (
                "paida",
                "Paida",
                "media/bin/ffmpeg",
                "media/bin/ffprobe",
                "media/bin/gst-plugin-scanner",
            ):
                _write(root / rel, b"elf", executable=True)
            _write(root / "media/plugins/libgstlibav.so", b"so")
            _write(
                root / "software-preview.sh",
                b"#!/bin/sh\nexport PAIDA_CPU_PREVIEW=1\nexport RUNE_VIDEO_DECODE=software\n",
                executable=True,
            )
            result = cn.verify_linux(root, REPO_ROOT, deb_system=False)
            self.assertEqual(result["platform"], "linux")

            _write(root / "software-preview.sh", b"#!/bin/sh\necho nope\n", executable=True)
            with self.assertRaisesRegex(RuntimeError, "PAIDA_CPU_PREVIEW=1"):
                cn.verify_linux(root, REPO_ROOT, deb_system=False)

            _write(
                root / "software-preview.sh",
                b"#!/bin/sh\nexport PAIDA_CPU_PREVIEW=1\nexport RUNE_VIDEO_DECODE=software\n",
                executable=True,
            )
            helper = root / "media/bin/ffprobe"
            outside = Path(tmp) / "outside-ffprobe"
            _write(outside, b"elf", executable=True)
            helper.unlink()
            helper.symlink_to(outside)
            with self.assertRaisesRegex(RuntimeError, "must not be a symlink"):
                cn.verify_linux(root, REPO_ROOT, deb_system=False)

    def test_windows_valid_and_rejects_missing_zlib_license_or_notice(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "Paida"
            _copy_notices(root)
            _seed_media(root / "media", ["ffmpeg", "x264", "dav1d", "zlib"])
            for rel in ("Paida.exe", "README.md", "media/bin/ffmpeg.exe", "media/bin/ffprobe.exe"):
                _write(root / rel, b"pe")
            _write(
                root / "Software-preview.cmd",
                b'@echo off\r\nset "PAIDA_CPU_PREVIEW=1"\r\nset "RUNE_VIDEO_DECODE=software"\r\n',
            )
            result = cn.verify_windows(root, REPO_ROOT)
            self.assertEqual(result["platform"], "windows")
            self.assertIn("licenses/zlib-LICENSE.txt", result["media_licenses"])

            (root / "media/licenses/zlib-LICENSE.txt").unlink()
            with self.assertRaisesRegex(RuntimeError, "Missing media licenses/zlib-LICENSE.txt"):
                cn.verify_windows(root, REPO_ROOT)

            _write(root / "media/licenses/zlib-LICENSE.txt", b"zlib\n")
            (root / "notices/PROVENANCE.md").unlink()
            with self.assertRaisesRegex(RuntimeError, "Missing notice notices/PROVENANCE.md"):
                cn.verify_windows(root, REPO_ROOT)


if __name__ == "__main__":
    unittest.main()
