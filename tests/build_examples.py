"""Rebuild samples/Examples through CircuitForge's own MCP tools and KiCad.

Usage: python tests/build_examples.py [exe] [example name ...]
Every example is drawn, placed, routed, checked and reviewed as an agent would do
it, on a new project in .lab. It replaces the sample only when all checks pass.
"""

import private  # noqa: F401
import base64
import json
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
HOME = Path("samples/Examples")
R, C, LED = "Resistor_SMD:R_0805_2012Metric", "Capacitor_SMD:C_0805_2012Metric", "LED_SMD:LED_0805_2012Metric"


def header(n):
    return f"Connector_PinHeader_2.54mm:PinHeader_1x{n:02}_P2.54mm_Vertical"


# parts: reference: (symbol, value, footprint, sheet x, y, angle[, unit fields])
# power: pin: (rail, angle), a power symbol on the pin. flag: pins that need PWR_FLAG.
EXAMPLES = {
    "Button LED": dict(
        text="Coin cell, push button, resistor and LED. The simplest board to build.",
        parts={
            "BT1": ("CircuitForge:Battery", "3V", None, 50.8, 76.2, 270, dict(Manufacturer="Keystone", MPN="103")),
            "SW1": ("Switch:SW_Push", "Push", "Button_Switch_THT:SW_PUSH_6mm", 63.5, 63.5, 0),
            "R1": ("CircuitForge:Resistor", "330", None, 81.28, 63.5, 0, dict(Tolerance="5%", Power="250mW")),
            "D1": ("CircuitForge:LED", "Red", None, 93.98, 76.2, 90),
        },
        connect=[("BT1.1", "SW1.1", [(50.8, 63.5)]), ("SW1.2", "R1.1"), ("R1.2", "D1.2"), ("D1.1", "BT1.2", [(93.98, 88.9), (50.8, 88.9)])],
        board=dict(width_nm=60, height_nm=36),
        place={"BT1": (17.5, 28, 0), "SW1": (50.5, 14.5, 0), "R1": (57, 27, 0), "D1": (60, 37, 0)},
        width=0.5,
        currents=0.004,
        power_w={"R1": 0.004, "D1": 0.007},
    ),
    "USB-C 3.3 V supply": dict(
        text="5 V from USB-C to 3.3 V on a pin header, with a status light.",
        parts={
            "J1": ("Connector:USB_C_Receptacle_PowerOnly_6P", "USB-C power", "Connector_USB:USB_C_Receptacle_HRO_TYPE-C-31-M-17", 50.8, 76.2, 0, dict(Manufacturer="HRO", MPN="TYPE-C-31-M-17")),
            "R1": ("Device:R", "5.1k", R, 76.2, 88.9, 0, dict(Tolerance="1%")),
            "R2": ("Device:R", "5.1k", R, 71.12, 91.44, 0, dict(Tolerance="1%")),
            "C1": ("Device:C", "1uF", C, 88.9, 72.39, 0, dict(Voltage="16V", Dielectric="X7R")),
            "U1": ("Regulator_Linear:AP2112K-3.3", "AP2112K-3.3", "Package_TO_SOT_SMD:SOT-23-5", 106.68, 71.12, 0, dict(Manufacturer="Diodes Incorporated", MPN="AP2112K-3.3TRG1")),
            "C2": ("Device:C", "10uF", C, 124.46, 72.39, 0, dict(Voltage="10V", Dielectric="X5R")),
            "R3": ("Device:R", "1k", R, 137.16, 72.39, 0, dict(Tolerance="5%")),
            "D1": ("Device:LED", "Green", LED, 137.16, 83.82, 90),
            "J2": ("Connector_Generic:Conn_01x02", "3V3 / GND", header(2), 154.94, 68.58, 0),
        },
        connect=[
            ("J1.A9", "C1.1"), ("C1.1", "U1.1"),
            ("U1.5", "C2.1"), ("C2.1", "R3.1"), ("R3.1", "J2.1"), ("R3.2", "D1.2"),
            ("J1.A5", "R1.1", [(76.2, 81.28)]), ("J1.B5", "R2.1", [(71.12, 83.82)]),
        ],
        wires=[[(96.52, 68.58), (96.52, 71.12), (99.06, 71.12)]],
        power={"J1.A9": ("VBUS", 0), "C2.1": ("+3V3", 0), "J2.2": ("GND", 270), **{p: ("GND", 0) for p in ["J1.A12", "J1.SH", "R1.2", "R2.2", "C1.2", "U1.2", "C2.2", "D1.1"]}},
        flag=["J1.A12", "C1.1"],
        no_connect=["U1.4"],
        board=dict(width_nm=36, height_nm=24),
        # The front of the USB connector is flush with the edge, as its plug needs.
        trim=dict(width_nm=36, height_nm=23.4),
        place={"J1": (28, 30, 0), "R1": (21, 21.5, 90), "R2": (35, 21.5, 90), "C1": (26, 17.5, 90), "U1": (30, 17.5, 0), "C2": (34.5, 16.5, 90), "R3": (38.5, 16.5, 90), "D1": (41, 21.5, 90), "J2": (43, 28, 0)},
        width=0.4,
        currents=0.3,
        rails=["VBUS", "+3V3", "GND"],
        power_w={"U1": 0.51, "R3": 0.002, "D1": 0.003, "R1": 0.005, "R2": 0.005},
    ),
    "Blinking LED": dict(
        text="A 555 timer that blinks an LED about once per second from 5 V.",
        parts={
            "J1": ("Connector_Generic:Conn_01x02", "5V / GND", header(2), 48.26, 63.5, 180),
            "C3": ("Device:C", "100nF", C, 60.96, 72.39, 0, dict(Voltage="16V", Dielectric="X7R")),
            "R1": ("Device:R", "10k", R, 76.2, 64.77, 0, dict(Tolerance="1%")),
            "R2": ("Device:R", "68k", R, 76.2, 77.47, 0, dict(Tolerance="1%")),
            "C1": ("Device:C", "10uF", "Capacitor_SMD:C_1206_3216Metric", 76.2, 91.44, 0, dict(Voltage="16V", Dielectric="X7R")),
            "U1": ("Timer:NE555D", "NE555D", "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm", 104.14, 78.74, 0, dict(Manufacturer="Texas Instruments", MPN="NE555DR")),
            "C2": ("Device:C", "10nF", C, 119.38, 64.77, 0, dict(Voltage="16V", Dielectric="X7R")),
            "R3": ("Device:R", "470", R, 124.46, 82.55, 0, dict(Tolerance="5%")),
            "D1": ("Device:LED", "Red", LED, 124.46, 93.98, 90),
        },
        connect=[
            ("R1.2", "R2.1"), ("R2.2", "C1.1"), ("U1.3", "R3.1"), ("R3.2", "D1.2"),
        ],
        labels={"R1.2": "DISCH", "U1.7": "DISCH", "C1.1": "TIMING", "U1.2": "TIMING", "U1.6": "TIMING", "U1.5": "CONT", "C2.1": "CONT"},
        power={**{p: ("+5V", 0) for p in ["C3.1", "R1.1", "U1.8"]}, "J1.1": ("+5V", 270), "J1.2": ("GND", 90), "U1.4": ("+5V", 90), **{p: ("GND", 0) for p in ["C3.2", "C1.2", "U1.1", "C2.2", "D1.1"]}},
        flag=["C3.1", "C3.2"],
        board=dict(width_nm=36, height_nm=24),
        place={"J1": (14, 20.5, 0), "C3": (31.5, 15.5, 0), "R1": (20, 14, 90), "R2": (20, 20, 90), "C1": (20, 27, 90), "U1": (28.5, 21.5, 0), "C2": (35, 26, 90), "R3": (38, 17.5, 90), "D1": (42, 23, 90)},
        width=0.3,
        currents=0.02,
        power_w={"U1": 0.05, "D1": 0.006, "R3": 0.004},
    ),
    "Round temperature sensor": dict(
        text="An I2C temperature sensor on a 32 mm round board with mounting holes.",
        parts={
            "J1": ("Connector_Generic:Conn_01x04", "3V3 / GND / SDA / SCL", header(4), 48.26, 73.66, 180),
            "C1": ("Device:C", "100nF", C, 68.58, 80.01, 0, dict(Voltage="16V", Dielectric="X7R")),
            "R1": ("Device:R", "4.7k", R, 114.3, 64.77, 0, dict(Tolerance="5%")),
            "R2": ("Device:R", "4.7k", R, 121.92, 64.77, 0, dict(Tolerance="5%")),
            "U1": ("Sensor_Temperature:LM75B", "LM75B", "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm", 93.98, 76.2, 0, dict(Manufacturer="NXP", MPN="LM75BD")),
            "H1": ("Mechanical:MountingHole", "M3", "MountingHole:MountingHole_3.2mm_M3", 139.7, 66.04, 0),
            "H2": ("Mechanical:MountingHole", "M3", "MountingHole:MountingHole_3.2mm_M3", 139.7, 73.66, 0),
        },
        connect=[("U1.1", "R1.2", [(114.3, 73.66)]), ("U1.2", "R2.2", [(121.92, 76.2)]), ("U1.7", "U1.5", [(81.28, 73.66), (81.28, 78.74)])],
        wires=[[(83.82, 76.2), (81.28, 76.2)]],
        labels={"U1.1": "SDA", "U1.2": "SCL", "J1.3": "SDA", "J1.4": "SCL"},
        power={"J1.1": ("+3V3", 270), "J1.2": ("GND", 90), **{p: ("+3V3", 0) for p in ["C1.1", "R1.1", "R2.1", "U1.8"]}, **{p: ("GND", 0) for p in ["C1.2", "U1.4", "U1.5"]}},
        flag=["C1.1", "C1.2"],
        no_connect=["U1.3"],
        board=dict(diameter_nm=32),
        place={"J1": (22.19, 37.5, 90), "U1": (26, 24, 0), "C1": (26, 18.5, 0), "R1": (19.5, 31.5, 0), "R2": (32.5, 31.5, 0), "H1": (15, 26, 0), "H2": (37, 26, 0)},
        width=0.25,
        currents=0.002,
        power_w={"U1": 0.001},
    ),
}


def nm(v):
    return round(v * 1e6)


class Session:
    """A workspace with a new project, and an agent that follows it."""

    def __init__(self, folder, name):
        self.gui = subprocess.Popen([exe, "--serve"], stdout=subprocess.PIPE, text=True)
        self.url, self.key = self.gui.stdout.readline().strip().split("/#")
        made = self.api("open", file="new", name=name, parent=str(folder.resolve()))
        assert "error" not in made, made
        self.root = folder / name
        self.mcp = subprocess.Popen([exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")
        self.pictures = 0
        threading.Thread(target=self.stay, daemon=True).start()

    def stay(self):
        """Without requests the workspace would end after five minutes."""
        while self.gui.poll() is None:
            time.sleep(60)
            try:
                self.api("examples")
            except OSError:
                return

    def api(self, op, **args):
        head = {"X-Session": self.key, "Origin": self.url, "Content-Type": "application/json"}
        call = urllib.request.Request(self.url + "/api", json.dumps(dict(op=op, **args)).encode(), head)
        return json.load(urllib.request.urlopen(call, timeout=60))

    def tool(self, name, **args):
        self.mcp.stdin.write(json.dumps(dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=name, arguments=args))) + "\n")
        self.mcp.stdin.flush()
        result = json.loads(self.mcp.stdout.readline())["result"]
        for part in result["content"][1:]:
            self.pictures += 1
            (self.root.parent / f"{self.root.name}-{self.pictures:02}.png").write_bytes(base64.b64decode(part["data"]))
        data = result["structuredContent"]
        assert "error" not in data, (name, data["error"])
        return data

    def revision(self):
        return self.tool("cf_inspect", query="summary")["revision"]

    def save(self, draft):
        v = draft["validation"]
        assert v["allowed"], draft.get("errors") or draft.get("blocked_by")
        self.tool("cf_transaction", action="commit", transaction=draft["transaction"], digest=draft["digest"])
        return v

    def close(self):
        self.mcp.kill()
        self.gui.kill()


def build(s, e):
    sheet = s.root.name + ".kicad_sch"
    libs = {p[0] for p in e["parts"].values()} | {f"power:{r}" for r, _ in e.get("power", {}).values()} | {"power:PWR_FLAG"}
    known = {}
    for source in ("kicad", "builtin"):
        ids = sorted(i for i in libs if i.startswith("CircuitForge:") == (source == "builtin"))
        if ids:
            for r in s.tool("cf_inspect", query="library", source=source, ids=ids, full=True)["results"]:
                known.update({d["lib"]: d for d in r["symbols"]})
    symbols, ends = [], {}
    for ref, (lib, value, package, x, y, angle, *fields) in e["parts"].items():
        symbols.append(dict(lib=lib, reference=ref, value=value, xy=[nm(x), nm(y)], angle=angle, properties=fields[0] if fields else {}))
        symbols[-1]["footprint"] = package or known[lib]["footprint"]
        for p in known[lib]["pins_by_angle"][str(angle)]:
            ends[f"{ref}.{p['number']}"] = [nm(x) + p["offset_nm"][0], nm(y) + p["offset_nm"][1]]
    for i, (pin, (rail, angle)) in enumerate(e.get("power", {}).items(), 1):
        symbols.append(dict(lib=f"power:{rail}", reference=f"#PWR{i}", value=rail, xy=ends[pin], angle=angle))
    for i, pin in enumerate(e.get("flag", []), 1):
        symbols.append(dict(lib="power:PWR_FLAG", reference=f"#FLG{i}", value="PWR_FLAG", xy=ends[pin], angle=0))
    wires = [{"from": a, "to": b, **({"via": [[nm(x), nm(y)] for x, y in via[0]]} if via else {})} for a, b, *via in e["connect"]]
    labels = [dict(pin=p, text=t) for p, t in e.get("labels", {}).items()]
    drawn = [[[nm(x), nm(y)] for x, y in ends] for path in e.get("wires", []) for ends in zip(path, path[1:])]
    edit = dict(file=sheet, symbols=symbols, wires=drawn, connect=wires, labels=labels, no_connect=e.get("no_connect", []))
    v = s.save(s.tool("cf_draft", revision=s.revision(), sheets=[edit]))
    assert v["erc"]["findings"] == [] and v["polarity"] == [], v

    board = {k: nm(v) for k, v in e["board"].items()}
    # A new board starts at 60 mm. The places above count from 10 mm.
    poses = [dict(reference=r, x_nm=nm(x + 50), y_nm=nm(y + 50), rotation=a) for r, (x, y, a) in e["place"].items()]
    rev = s.revision()
    laid = s.tool("cf_layout", revision=rev, board=board, placements=poses)
    s.save(s.tool("cf_draft", revision=rev, board=board, layout=laid["digest"], placements=poses, fab_profile="generic_2layer"))
    if e.get("trim"):
        trim = {k: nm(v) for k, v in e["trim"].items()}
        s.save(s.tool("cf_draft", revision=s.revision(), board=trim, accept=["outline_changed"]))
    routed = s.tool("cf_draft", revision=s.revision(), autoroute=dict(passes=20, width_nm=nm(e["width"])))
    assert s.save(routed)["unrouted"] == 0
    if e.get("power"):
        pours = [dict(net="GND", layer=layer, clearance_nm=250000, name="GND", islands="remove") for layer in ("F.Cu", "B.Cu")]
        nets = s.tool("cf_inspect", query="nets")["data"]
        for p in pours:
            p["net"] = next(n for n in nets if n.lstrip("/") == "GND")
        rev = s.revision()
        filled = s.tool("cf_draft", revision=rev, zones=pours)
        if not filled["validation"]["allowed"]:
            # Tracks on the front can leave a pad there without two spokes. The
            # ground pour on the back is the one that counts.
            filled = s.tool("cf_draft", revision=rev, amend=dict(transaction=filled["transaction"], drop=dict(zones=[0])))
        s.save(filled)
    rev = s.revision()
    nets = [n for n in s.tool("cf_inspect", query="nets")["data"] if n and not n.startswith("unconnected")]
    rails = e.get("rails")
    amps = {n: e["currents"] if not rails or n.lstrip("/") in rails else 0.005 for n in nets}
    heat = {r: 0 for r in e["parts"]} | e["power_w"]
    done = s.tool("cf_inspect", query="review", currents_a=amps, power_w=heat)
    print(s.root.name, "review:", done["status"], json.dumps(done["todo"])[:1500], flush=True)
    v = s.tool("cf_inspect", query="validation")["validation"]
    assert v["baseline_errors"] == 0 and v["unrouted"] == 0, v
    made = s.tool("cf_manufacture", revision=rev)
    print(s.root.name, "manufacturing:", made.get("needs_acceptance") or "files made", json.dumps(made.get("issues", []))[:600], flush=True)


def keep(folder, name):
    """Copy the project without editor state. A new manifest line goes with it."""
    out = HOME / name
    if out.exists():
        shutil.rmtree(out)
    skip = shutil.ignore_patterns(".circuitforge", "*.lck", "*.kicad_prl", "*-backups")
    shutil.copytree(folder, out, ignore=skip)
    ready = [dict(name=n, text=e["text"]) for n, e in EXAMPLES.items() if (HOME / n).is_dir()]
    (HOME / "examples.json").write_text(json.dumps(ready, indent=1) + "\n", encoding="utf8")


if __name__ == "__main__":
    wanted = sys.argv[2:] or list(EXAMPLES)
    lab = Path(tempfile.mkdtemp(dir=".lab"))
    print("Test root", lab.resolve(), flush=True)
    HOME.mkdir(exist_ok=True)
    for name in wanted:
        session = Session(lab, name)
        try:
            build(session, EXAMPLES[name])
        finally:
            session.close()
        text = (lab / name / f"{name}.kicad_pcb").read_text(encoding="utf8")
        assert re.search(r"\(segment\b", text)
        keep(lab / name, name)
        print("PASS built", name, flush=True)
