"""Upgrade a disposable legacy design and check the saved files using KiCad 10."""

import lab  # noqa: F401
import json, os, shutil, subprocess, sys, tempfile, urllib.request
from pathlib import Path


exe = Path(sys.argv[1]).resolve()
source = Path(sys.argv[2]).resolve()
dest = Path(sys.argv[3]).resolve()
assert not dest.exists()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print(root, flush=True)
env = dict(
    os.environ,
    LOCALAPPDATA=str(root / "local"),
    APPDATA=str(root / "appdata"),
    USERPROFILE=str(root),
    KICAD_CONFIG_HOME=str(root / "appdata"),
)
for d in ("local", "appdata"):
    (root / d).mkdir()
# A new KiCad profile has no library tables. Use the installed defaults.
tables = Path(env["CIRCUITFORGE_KICAD"]).resolve().parents[1] / "share/kicad/template"
(root / "appdata/10.0").mkdir()
for t in ("sym-lib-table", "fp-lib-table"):
    shutil.copy2(tables / t, root / "appdata/10.0" / t)
project = shutil.copytree(
    source.parent,
    root / "Original",
    ignore=shutil.ignore_patterns(".circuitforge", "*.lck", "*.kicad_prl"),
)
board = project / source.name
before = {p: p.read_bytes() for p in project.rglob("*") if p.is_file()}
server = subprocess.Popen(
    [exe, "--serve", board], stdout=subprocess.PIPE, text=True, env=env
)
try:
    origin, key = server.stdout.readline().strip().split("/#")

    def call(**data):
        request = urllib.request.Request(
            origin + "/api",
            json.dumps(data).encode(),
            {"Origin": origin, "X-Session": key, "Content-Type": "application/json"},
        )
        with urllib.request.urlopen(request, timeout=240) as response:
            result = json.load(response)
            assert "error" not in result, result.get("error")
            return result

    initial = call(op="open", file="default")
    new = call(op="open", file="upgrade", revision=initial["revision"])
    assert all(p.read_bytes() == v for p, v in before.items())
    assert Path(new["path"]).parent.name == "Original-KiCad10"
    assert (
        new["version"] == "20260206"
        and new["schematics"][0]["contents"]["version"] == "20260306"
    )
    assert set(new["nets"]) - {""} == set(initial["nets"]) - {""}

    def pads(scene):
        return sorted(
            (fp["ref"], p["number"], p.get("net") or "")
            for fp in scene["footprints"]
            for p in fp["pads"]
        )

    assert pads(new) == pads(initial)
    for k in ["tracks", "vias", "zones", "edge_bbox_size_nm"]:
        assert new[k] == initial[k], k
    for kind, task, ext, flags in [
        ("pcb", "drc", "pcb", ["--refill-zones", "--schematic-parity"]),
        ("sch", "erc", "sch", []),
    ]:
        path = (root / "Original-KiCad10" / source.name).with_suffix(".kicad_" + ext)
        report = root / (task + ".json")
        subprocess.run(
            [
                env["CIRCUITFORGE_KICAD"],
                kind,
                task,
                *flags,
                "--severity-all",
                "--format",
                "json",
                "-o",
                report,
                path,
            ],
            check=True,
            env=env,
        )
        data = json.loads(report.read_bytes())
        assert not any(
            data.get(k) for k in ["violations", "unconnected_items", "schematic_parity"]
        ), data
        assert not any(s["violations"] for s in data.get("sheets", []))
    shutil.copytree(
        root / "Original-KiCad10",
        dest,
        ignore=shutil.ignore_patterns(".circuitforge", "*.kicad_prl", "*.lck"),
    )
    for task in ["drc", "erc"]:
        shutil.copy2(
            root / (task + ".json"), dest.parent / (dest.name + "-" + task + ".json")
        )
    print(
        "PASS checked upgrade, original unchanged, pad nets, copper counts, ERC, DRC and parity",
        dest,
    )
finally:
    server.kill()
    server.wait()
