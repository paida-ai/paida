"""Build an NSIS per-user installer and a matching portable zip, including tools."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[1]
VERSION = re.search(r'^version = "([0-9.]+)"', (ROOT / "apps/desktop/Cargo.toml").read_text(), re.M)[1]


def main():
    dest = Path(os.environ.get("PAIDA_DIST_DIR", ROOT / "dist")).resolve()
    dest.mkdir(parents=True, exist_ok=True)
    runtime = ROOT / "target/media-runtime/windows/media"
    nsis = shutil.which("makensis") or str(Path(os.environ.get("ProgramFiles(x86)", "")) / "NSIS/makensis.exe")
    for tool in ["ffmpeg.exe", "ffprobe.exe"]:
        if not (runtime / "bin" / tool).is_file():
            raise SystemExit("Missing runtime. Build the Windows tools on Linux x64 first.")
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        stage = Path(tmp)
        files = stage / "files"
        shutil.copytree(runtime, files / "media")
        shutil.copyfile(ROOT / "target/x86_64-pc-windows-msvc/release/paida.exe", files / "Paida.exe")
        shutil.copyfile(ROOT / "tools/Rune-LICENSE.txt", files / "Rune-LICENSE.txt")
        notices = files / "notices"
        shutil.copytree(ROOT / "tools/notices", notices)
        for name in ("UPSTREAM_LICENSE.MIT", "PROVENANCE.md"):
            shutil.copyfile(ROOT / "crates/paida-runtime/src/director_step" / name, notices / name)
        shutil.copyfile(ROOT / "README.md", files / "README.md")
        (files / "Software-preview.cmd").write_text(
            '@echo off\nsetlocal\nset "PAIDA_CPU_PREVIEW=1"\nset "RUNE_VIDEO_DECODE=software"\n"%~dp0Paida.exe" %*\n',
            encoding="ascii")
        entries = sorted(files.rglob("*"), key=lambda p: (len(p.parts), str(p)), reverse=True)
        remove = []
        archive = stage / "Paida-win-x64.zip"
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
            for entry in entries:
                name = entry.relative_to(files)
                if entry.is_file():
                    z.write(entry, name.as_posix())
                action = "Delete" if entry.is_file() else "RMDir"
                remove.append(f'    {action} "$INSTDIR\\{name.as_posix().replace("/", chr(92))}"')
        nsi = (ROOT / "tools/media/windows-installer.nsi").read_text(encoding="utf-8")
        script = nsi.replace("@VERSION@", VERSION).replace("@REMOVE@", "\n".join(remove))
        (stage / "setup.nsi").write_text(script, encoding="utf-8-sig")
        subprocess.run([nsis, "setup.nsi"], cwd=stage, check=True)
        for path in (archive, stage / f"Paida-Setup-{VERSION}-x64.exe"):
            path.replace(dest / path.name)


if __name__ == "__main__":
    main()
