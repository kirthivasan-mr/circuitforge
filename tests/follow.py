"""Agent activity: the workspace mirrors an MCP build live and view only, by itself.

Usage: python tests/follow.py [exe] [fresh output dir]
Starts an MCP server and a workspace on the same fresh Blank copy,
builds the battery / 330 ohm / LED circuit over MCP and checks the
workspace shows each staged draft and commit without any workspace action.
"""

import private  # noqa: F401
import base64
import json
import os
import subprocess
from pathlib import Path
from editor_wait import until
from playwright.sync_api import sync_playwright
os.environ["CIRCUITFORGE_TEST_LIVE"] = "1"
from agent_client import board, exe, root, rpc, server, tool, nm  # noqa: E402


def wait(page, expr, what, timeout=60000):
    try:
        until(page, expr, timeout=timeout)
    except Exception:
        state = page.evaluate(
            "() => ({path: model && model.path, follow: model && model.follow, following,"
            " log: historyLog.slice(0, 5).map(r => r[1]), parts: parts.length})"
        )
        raise AssertionError(f"{what}: {state}")


def diagram(name, tag, **args):
    result = rpc("tools/call", dict(name=name, arguments=args))
    text, image = result["content"]
    assert text["type"] == "text" and image["mimeType"] == "image/png"
    (root / f"{tag}.png").write_bytes(base64.b64decode(image["data"], validate=True))
    return result["structuredContent"]


gui = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    url = gui.stdout.readline().strip()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport={"width": 1440, "height": 880})
        page.goto(url)
        wait(page, "() => typeof model !== 'undefined' && model && model.path", "workspace load")
        assert page.locator("#follow, #review, #autoroute, #check").count() == 0
        assert page.inner_text("#file") == board.stem
        wait(page, "() => !busy && !recovering && !following", "idle workspace is editable")

        rpc(
            "initialize",
            dict(protocolVersion="2025-11-25", capabilities={}, clientInfo=dict(name="follow-test", version="1")),
        )
        lib = {d["lib"].split(":")[1]: d for d in tool("cf_inspect", query="library", full=True)["symbols"]}
        wait(page, "() => historyLog.some(r => r[1].startsWith('Agent read library'))", "library event")
        assert page.is_visible("#followBadge") and not page.evaluate("following"), "reading must not lock the editor"
        rev = tool("cf_inspect", query="summary")["revision"]

        parts = {
            "BT1": ("Battery", "3V", nm(101.6, 76.2), 270),
            "R1": ("Resistor", "330", nm(116.84, 63.5), 0),
            "D1": ("LED", "Red", nm(132.08, 76.2), 90),
        }
        pins, symbols = {}, []
        for ref, (name, value, xy, angle) in parts.items():
            d = lib[name]
            for p in d["pins_by_angle"][str(angle)]:
                pins[ref, p["name"]] = [a + b for a, b in zip(xy, p["offset_nm"])]
            symbols.append(dict(id=None, lib=d["lib"], reference=ref, value=value, xy=xy, angle=angle))
        wires = []
        for path in [
            [pins["BT1", "+"], nm(101.6, 63.5), pins["R1", "1"]],
            [pins["R1", "2"], nm(132.08, 63.5), pins["D1", "A"]],
            [pins["D1", "K"], pins["BT1", "-"]],
        ]:
            wires.extend(zip(path, path[1:]))
        page.evaluate("""() => {
            window.sawSheet = false;
            new MutationObserver(() => {
              if (model.follow === 'preview' && sch && docs[0].symbols.length === 3)
                window.sawSheet = true;
            }).observe(document.getElementById('followState'), {childList: true});
        }""")
        sch = tool(
            "cf_draft",
            revision=rev,
            sheets=[dict(file=board.with_suffix(".kicad_sch").name, symbols=symbols, wires=wires)],
        )
        assert sch["validation"]["allowed"], sch
        # Staged, uncommitted schematic appears read-only.
        wait(page, "() => model.follow === 'draft' && sch && docs[0].symbols.length === 3", "schematic draft shown on the sheet")
        assert page.evaluate("window.sawSheet")
        assert page.is_disabled("#save") and page.is_disabled("#chat"), "view only while the agent works"
        assert page.evaluate("() => chosen === null")
        assert any("placed BT1 Battery 3V" in r for r in page.evaluate("() => historyLog.map(r => r[1])"))
        assert page.is_disabled("#three"), "3D must stay off for an uncommitted draft"
        page.screenshot(path=str(root / "follow-draft.png"))

        out = tool("cf_transaction", transaction=sch["transaction"], action="commit", digest=sch["digest"])["output"]
        tool("cf_open", path=out)
        wait(page, "() => model.follow === 'commit' && model.revision === " + repr(sch["digest"]), "schematic commit followed")

        placements = [dict(reference="R1", x_nm=69190000, y_nm=23000000, rotation=0)]
        layout = diagram("cf_layout", "agent-placement", revision=sch["digest"], placements=placements)
        wait(page, "() => historyLog.some(r => r[1].startsWith('Agent picked footprints (1 explicit placement'))", "footprint event")
        wait(page, "() => model.follow === 'preview' && !sch && parts.length === 3 && scene.tracks.length === 0", "placement visible before any draft")
        assert page.is_disabled("#three")
        page.evaluate("""() => {
            window.sawChecking = false;
            new MutationObserver(() => {
              if (model.follow === 'preview' && scene.vias.length === 2)
                window.sawChecking = true;
            }).observe(document.getElementById('followState'), {childList: true});
        }""")
        pads = {f["ref"] + "." + p["number"]: p for f in layout["pads"]["footprints"] for p in f["pads"]}

        def route(a, b, *via):
            return dict(
                net=pads[a]["net"],
                layer="F.Cu",
                width_nm=500000,
                points=[pads[a]["xy_nm"], *(nm(*pt) for pt in via), pads[b]["xy_nm"]],
            )

        draft_args = dict(
            revision=sch["digest"],
            board=dict(width_nm=100_000_000, height_nm=70_000_000),
            layout=layout["digest"],
            placements=placements,
            routes=[
                dict(route("BT1.1", "R1.1", (20.755, 16), (62.19, 16)),
                     vias=[dict(point=i,size_nm=800000,drill_nm=400000) for i in [1,2]]),
                route("BT1.2", "D1.1"),
                route("D1.2", "R1.2", (56.27, 30), (76.81, 30)),
            ],
        )
        pcb = tool("cf_draft", **draft_args)
        assert pcb["validation"]["unrouted"] == 0, pcb["validation"]
        warning, = pcb["validation"]["route_feedback"]["warnings"]
        assert warning["kind"] == "sharp_bend" and warning["route"] == 2
        assert warning["suggested_replacement_nm"] == [nm(75.81,30),nm(76.81,29)]
        wait(page, "() => model.follow === 'draft' && !sch && parts.length === 3 && scene.tracks.length === 7", "PCB draft shown on the board")
        wait(page, "() => historyLog.some(r => r[1].includes('starter PCB, 1 explicit placement'))", "draft placement count")
        assert page.evaluate("() => window.sawChecking && scene.vias.length === 2 && scene.vias.every(v => v.drill === 0.4)")
        assert page.evaluate("() => scene.tracks.some(t => t.layer === 'B.Cu')")
        # Exercise an agent correcting the corner, not just receiving a warning.
        assert tool("cf_transaction", action="abort", transaction=pcb["transaction"])["aborted"]
        # The dropped draft stays on screen, marked as not saved, until the next one.
        wait(page, "() => document.getElementById('followState').textContent.includes('not saved')", "aborted proposal marked")
        assert page.evaluate("() => model.follow === 'draft' && parts.length === 3 && following")
        points = draft_args["routes"][warning["route"]]["points"]
        i = warning["point"]
        points[i:i+1] = warning["suggested_replacement_nm"]
        pcb = diagram("cf_draft", "agent-routed", **draft_args)
        assert pcb["validation"]["unrouted"] == 0 and pcb["validation"]["allowed"]
        assert pcb["validation"]["route_feedback"]["warnings"] == []
        wait(page, "() => model.follow === 'draft' && scene.tracks.length === 8", "beveled route checked")
        reviewer = browser.new_page()
        reviewer.goto(url)
        wait(reviewer, "() => typeof model !== 'undefined' && model && model.path", "reviewer ready")
        # Opened late, a window catches up. Its own proposal is then kept while the agent goes on.
        wait(reviewer, "() => following && model.follow === 'draft'", "late window catches up")
        # A pausing agent does not blank the board. The user leaves its draft.
        wait(reviewer, "() => waiting && following && model.follow === 'draft' && parts.length === 3", "agent idle, draft kept", 40000)
        assert reviewer.inner_text("#followTitle") == "Waiting for agent"
        reviewer.click("#followEnd")
        wait(reviewer, "() => !following && !busy && !model.follow", "saved project back")
        assert reviewer.evaluate("() => model.revision") == sch["digest"]
        assert reviewer.is_hidden("#followBadge")
        stage = {k: v for k, v in draft_args.items() if k != "revision"}
        reviewer.evaluate("options => stageBoard(options, 'Staging')", stage)
        wait(reviewer, "() => preview?.copper && !busy && scene.vias.length === 2", "via review")
        assert reviewer.is_enabled("#save") and reviewer.is_disabled("#route")
        assert "F.Cu to B.Cu / drill 0.4 mm" in reviewer.locator("#events").inner_text()
        reviewer.on("dialog", lambda d: d.accept())
        reviewer.click("#reset")
        wait(reviewer, "() => !preview && !generated && parts.length === 0 && !scene.vias.length", "discard proposal restores original board")
        reviewer.close()
        final = tool("cf_transaction", transaction=pcb["transaction"], action="commit", digest=pcb["digest"])["output"]
        wait(
            page,
            "() => model.follow === 'commit' && parts.length === 3"
            " && scene.tracks.length === 8 && model.revision === " + repr(pcb["digest"]),
            "PCB commit followed",
        )
        assert not page.is_disabled("#three"), "3D allowed on a committed project"
        page.screenshot(path=str(root / "follow-pcb.png"))

        # A back-side ground plane: the follower first sees the outline, then
        # KiCad's fill, and the PNG returned to the agent carries the same fill.
        routed = tool("cf_open", path=final)["revision"]
        page.evaluate("""() => {
            window.sawOutline = window.sawFill = false;
            new MutationObserver(() => {
              if (model.follow !== 'preview') return;
              if (scene.zone_outlines?.length && !scene.zones.length) window.sawOutline = true;
              if (scene.zones.length) window.sawFill = true;
            }).observe(document.getElementById('followState'), {childList: true});
        }""")
        ground = pads["BT1.2"]["net"]
        plane = [nm(12, 12), nm(108, 12), nm(108, 78), nm(12, 78)]
        filled = diagram(
            "cf_draft",
            "agent-zone",
            revision=routed,
            zones=[dict(net=ground, layer="B.Cu", outline=plane, clearance_nm=300000, name="GND")],
        )
        v = filled["validation"]
        assert v["allowed"] and v["unrouted"] == 0, v
        info, = v["zones"]["zones"]
        assert info["net"] == ground and info["layers"] == ["B.Cu"] and info["fill"]["polygons"] >= 1, info
        wait(
            page,
            "() => model.follow === 'draft' && !sch && scene.zones.length > 0 && scene.zones.every(z => z.layer === 'B.Cu')"
            " && !hidden.has('Zones') && scene.zone_outlines.length === 1",
            "filled zone shown in follow",
        )
        assert page.evaluate("() => window.sawFill"), "filled preview frame before checks finished"
        wait(page, "() => historyLog.some(r => r[1].includes('1 zone(s) on " + ground + "'))", "zone event")
        assert page.evaluate("() => chosen === null"), "no automatic selection while following"
        page.screenshot(path=str(root / "follow-zone.png"))
        # Pixel proof the fill is painted: the board centre is tinted, not the plain board colour.
        tint = page.evaluate("""() => {
            const [x, y] = [X + S * 60, Y + S * 45];
            const d = document.querySelector('canvas').getContext('2d').getImageData(x * devicePixelRatio, y * devicePixelRatio, 1, 1).data;
            return [...d.slice(0, 3)];
        }""")
        assert tint != [0x1B, 0x2A, 0x24], tint
        final = tool("cf_transaction", transaction=filled["transaction"], action="commit", digest=filled["digest"])["output"]
        wait(
            page,
            "() => model.follow === 'commit' && !sch && scene.zones.length > 0 && !hidden.has('Zones') && model.revision === "
            + repr(filled["digest"]),
            "zone commit followed",
        )

        # The agent restarts. A new MCP server finds the same open project by itself.
        restarted = subprocess.Popen(
            [exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8"
        )

        def call(name, **args):
            restarted.stdin.write(json.dumps(dict(jsonrpc="2.0", id=1, method="tools/call",
                                                  params=dict(name=name, arguments=args))) + "\n")
            restarted.stdin.flush()
            return json.loads(restarted.stdout.readline())["result"]["structuredContent"]

        try:
            base = call("cf_inspect", query="summary")["revision"]
            assert base == filled["digest"]
            one = call(
                "cf_draft",
                revision=base,
                sheets=[dict(file=board.with_suffix(".kicad_sch").name, symbols=[dict(symbols[1], reference="R9", xy=nm(116.84, 101.6))])],
            )
            assert one["transaction"], one  # blocked by ERC (lone part) but still shown
            wait(page, "() => model.follow === 'draft' && docs[0].symbols.length === 4", "draft after restart")
            # A fresh follower catches up to where the agent is now, not the older chain.
            late = browser.new_page(viewport={"width": 1200, "height": 800})
            late.goto(url)
            wait(late, "() => typeof model !== 'undefined' && model && model.path", "second workspace load")
            wait(late, "() => following && model.follow === 'draft' && docs[0].symbols.length === 4", "catch-up to restart")
            foreign = str(Path("samples/Probe/Probe.kicad_pcb").resolve()).replace("\\", "/")
            err = late.evaluate("p => api('agent_open', {path: p}).then(() => '', e => e.message)", foreign)
            assert "only versions of the open project" in err, err
        finally:
            restarted.stdin.close()
            restarted.wait(timeout=10)

        wait(page, "() => waiting && docs[0].symbols.length === 4", "last draft kept while the agent is quiet", 40000)
        page.click("#followEnd")
        wait(page, "() => !following && !busy && document.getElementById('followBadge').hidden", "agent stopped and saved project reloaded", 40000)
        assert page.evaluate("() => model.revision") == base, "stop shows the version the agent is on"
        assert page.is_enabled("#library"), "editing returns when the agent stops"
        browser.close()
    assert not list(root.glob("*.cf-export-*")), "live commits stay in the project folder"
    print("PASS follow agent: library, schematic draft and commit, footprints, routed PCB draft and commit, filled ground zone draft and commit, agent restart, catch-up, project scope, view only, stop", final)
finally:
    gui.kill()
    server.stdin.close()
    server.wait(timeout=10)
