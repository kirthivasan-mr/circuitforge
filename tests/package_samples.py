"""Build KiCad 10 sample copies without modifying the legacy regression fixtures."""

import os, shutil, subprocess, tempfile
from pathlib import Path

# What KiCad, CircuitForge and Python leave beside a design on this computer. The
# Excludes lines in installer/CircuitForge.iss name the same files of a design.
LOCAL = shutil.ignore_patterns(
    "*.lck", "*.kicad_prl", "*.pyc", "__pycache__", ".circuitforge", ".history", "*-backups"
)


def local(path):
    """True for a file that belongs to this computer and not in a package."""
    return bool(LOCAL(None, path.parts))


def stage():
    dest = Path("target/installer-samples")
    cli = (
        os.environ.get("CIRCUITFORGE_KICAD")
        or shutil.which("kicad-cli")
        or Path(os.environ["LOCALAPPDATA"]) / "Programs/KiCad/10.0/bin/kicad-cli.exe"
    )
    Path("target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir="target") as tmp:
        for name in ("Divider", "Probe", "TinyTapeout"):
            src = Path("samples") / name
            folder = shutil.copytree(
                src,
                Path(tmp) / name,
                ignore=LOCAL,
            )
            for kind in ("pcb", "sch"):
                for design in sorted(folder.rglob("*.kicad_" + kind)):
                    subprocess.run(
                        [cli, kind, "upgrade", design.resolve()],
                        check=True,
                        timeout=120,
                    )
            for original in src.rglob("*"):
                if not original.is_file() or local(original):
                    continue
                rel = original.relative_to(src)
                p = folder / rel
                if p.suffix in (".kicad_pcb", ".kicad_sch"):
                    expected = "20260206" if p.suffix == ".kicad_pcb" else "20260306"
                    assert (
                        "(version " + expected + ")"
                        in p.read_text(encoding="utf8")[:200]
                    ), p
                dst = dest / name / rel
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(p, dst)


if __name__ == "__main__":
    stage()
