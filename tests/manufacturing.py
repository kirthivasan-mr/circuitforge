"""Exercise the checked-export gate and inspect a real LED manufacturing ZIP."""

import lab  # noqa: F401
import csv
import hashlib
import io
import json
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path


def call(path, op, expected=0, **args):
    p = subprocess.run(
        [exe, path, op, json.dumps(args)], text=True, capture_output=True, timeout=480
    )
    assert p.returncode == expected, (p.stdout, p.stderr)
    return json.loads(p.stdout if expected == 0 else p.stderr)


def verify(archive, digest=None):
    if digest:
        assert hashlib.sha256(archive.read_bytes()).hexdigest() == digest
    with zipfile.ZipFile(archive) as z:
        assert z.testzip() is None
        names = z.namelist()
        assert len(names) == len(set(names))
        report = json.loads(z.read("Review.json"))
        assert (
            report["validation"]["unrouted"]
            == report["validation"]["baseline_errors"]
            == 0
        )
        assert report["validation"]["erc"]["baseline_errors"] == 0
        assert not report["validation"]["polarity"]
        drc = json.loads(z.read("drc.json"))
        assert not drc["unconnected_items"] and not drc["schematic_parity"]
        assert not any(x["severity"] == "error" for x in drc["violations"])
        assert len([n for n in names if n.endswith(".gbr")]) == 9
        assert len(json.loads(z.read("Blank-job.gbrjob"))["FilesAttributes"]) == 9
        for n in names:
            if n.endswith(".gbr"):
                assert z.read(n).rstrip().endswith(b"M02*")
            if n.endswith(".drl"):
                assert z.read(n).rstrip().endswith(b"M30")
        assert {
            "Blank-PTH.drl",
            "Blank-NPTH.drl",
            "Blank-B_Mask.gbr",
            "Blank-F_Mask.gbr",
        } <= set(names)
        for name in ["BOM.csv", "Positions.csv"]:
            rows = list(csv.reader(io.StringIO(z.read(name).decode())))
            assert {r[0]: r[1] for r in rows[1:]} == {
                "D1": "Red",
                "R1": "330",
                "BT1": "3V",
            }
        print("Verified", len(names), "files", archive, flush=True)


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
    print("Test root", root, flush=True)
    verify(Path(sys.argv[2]))
    # Without a schematic there is no BOM and no parity check.
    bare = shutil.copytree("samples/Probe", root / "Bare") / "Probe.kicad_pcb"
    revision = call(bare, "inspect")["revision"]
    error = call(bare, "manufacture", 2, revision=revision)["error"]
    assert "matching schematic" in error, error
    # A board that was never saved here is checked in full. Findings that are a
    # matter of judgement are listed first and nothing is written. The LED board
    # beside the ZIP is copied without its receipts, as if KiCad had made it.
    archive = Path(sys.argv[2])
    led = archive.name.split("-manufacturing-")
    source = archive.parent / f"{led[0]}.cf-export-{led[1].split('-')[0]}"
    fake = shutil.copytree(source, root / "Finished" / "Blank") / "Blank.kicad_pcb"
    revision = call(fake, "inspect")["revision"]
    asked = call(fake, "manufacture", revision=revision)
    if "needs_acceptance" in asked:
        assert asked["issues"] and not list(root.glob("**/*.zip")), asked
        kinds = asked["needs_acceptance"]
        asked = call(fake, "manufacture", revision=revision, accept=kinds, outputs=["pdf"])
        with zipfile.ZipFile(asked["output"]) as z:
            assert json.loads(z.read("Review.json"))["accepted_issues"], asked
            assert len([n for n in z.namelist() if n.endswith(".pdf")]) == 2, z.namelist()
        Path(asked["output"]).unlink()
    else:
        Path(asked["output"]).unlink()
    # The regular edit gate allows an existing unchanged error. The ZIP gate must refuse it.
    for label, before, after in [
        ("unrouted", "(at 20 18)", "(at 20 23)"),
        ("track_width", "(width 0.35)", "(width 0.01)"),
    ]:
        sample = shutil.copytree("samples/Probe", root / label)
        pcb = sample / "Probe.kicad_pcb"
        shutil.copyfile("samples/Blank/Blank.kicad_sch", sample / "Probe.kicad_sch")
        pcb.write_text(pcb.read_text().replace(before, after))
        item = call(pcb, "inspect", query="footprints", filter="TP3")
        assert "DRC errors" in call(pcb, "manufacture", 2, revision=item["revision"])["error"]
        preview = call(
            pcb,
            "preview",
            revision=item["revision"],
            id=item["items"][0]["id"],
            x_nm=30000000,
            y_nm=28000000,
        )
        assert preview["validation"]["unchanged_errors"] > 0, preview
        if label == "unrouted":
            assert preview["validation"]["unrouted"] > 0
        out = call(
            pcb,
            "transaction",
            action="commit",
            transaction=preview["transaction"],
            digest=preview["digest"],
        )["output"]
        assert (
            "DRC errors"
            in call(out, "manufacture", 2, revision=preview["digest"])["error"]
        )
        assert "stale revision" in call(out, "manufacture", 2, revision="wrong")["error"]
        assert not list(root.glob("*.zip"))
    print(
        "PASS manufacturing ZIP, KiCad source, accepted findings, stale revision and existing error gates"
    )
