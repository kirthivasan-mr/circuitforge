"""Move and rotate routed parts: their tracks and vias follow, pass KiCad and save."""

import private  # noqa: F401
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1]).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)


def track(name, a, b, layer="F.Cu", more=""):
    return (
        f' (segment (start {a[0]} {a[1]}) (end {b[0]} {b[1]}) (width 0.35) (layer "{layer}")'
        f'{more} (net 1) (uuid "{uid(name)}"))'
    )


def via(name, x, y):
    return f' (via (at {x} {y}) (size 0.7) (drill 0.35) (layers "F.Cu" "B.Cu") (net 1) (uuid "{uid(name)}"))'


def uid(n):
    return f"b1d70020-1111-4000-b222-{n:012d}"


def project(name, copper, change=lambda text: text):
    board = shutil.copytree("samples/Probe", root / name) / "Probe.kicad_pcb"
    lines = [n for n in board.read_text().splitlines() if not n.startswith(" (segment")]
    board.write_text(change("\n".join(lines[:-1] + copper + lines[-1:]) + "\n"), newline="\n")
    return board


corner = project(
    "Corner",
    [track(1, (20, 18), (24, 22)), track(2, (24, 22), (36, 22)), track(3, (36, 22), (40, 18))],
)
# The track runs on past TP1, and another one branches off its middle.
through = project("Through", [track(1, (15, 18), (40, 18)), track(2, (30, 18), (30, 22))])
back = project("Back", [via(1, 20, 18), track(2, (20, 18), (40, 18), "B.Cu"), via(3, 40, 18)])
turned = project(
    "Turned",
    [track(1, (21.5, 18), (40, 18))],
    lambda text: text.replace('(pad "1" smd circle (at 0 0)', '(pad "1" smd circle (at 1.5 0)', 1),
)
held = project("Held", [track(1, (20, 18), (40, 18), more=" (locked yes)")])


def flip(text):
    """TP1 and TP2 on the back. TP3 stays on the front, right above TP1."""
    parts = text.split(" (footprint ")
    for i in (1, 2):
        for layer in ("Cu", "SilkS", "Mask"):
            parts[i] = parts[i].replace(f'"F.{layer}"', f'"B.{layer}"')
    return " (footprint ".join(parts).replace("(at 20 28)", "(at 20 18)")


flipped = project("Flipped", [track(1, (20, 18), (40, 18), "B.Cu")], flip)
server = subprocess.Popen([exe, "--serve", corner], stdout=subprocess.PIPE, text=True)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        page.set_default_timeout(8000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("dialog", lambda d: d.accept())
        page.goto(server.stdout.readline().strip())

        def wait():
            expect(page.locator("#open")).to_be_enabled(timeout=120000)

        def at(x, y):
            return page.evaluate(
                "([x,y])=>{const r=canvas.getBoundingClientRect();return [X+x*S+r.x,Y+y*S+r.y]}",
                [x, y],
            )

        def move(a, b, end=True):
            page.mouse.move(*at(*a))
            page.mouse.down()
            page.mouse.move(*at(a[0] + 5, a[1] + 5))
            page.mouse.move(*at(*b))
            if end:
                page.mouse.up()

        def tracks():
            return sorted(sorted(t) for t in page.evaluate("liveCopper().tracks.map(g=>g.points)"))

        def load(board):
            page.click("#open")
            page.fill("#path", str(board))
            page.click("#loadpath button")
            wait()
            expect(page.locator("#file")).to_have_attribute("title", re.compile(re.escape(board.parent.name)))
            page.click("#fit")
            page.select_option("#snap", "1")

        def save(name):
            page.screenshot(path=root / (name + ".png"))
            shown = tracks()
            page.click("#issues")
            wait()
            print(name, page.locator("#result").inner_text(), flush=True)
            v = page.evaluate("preview?.validation")
            assert v["allowed"] and v["unrouted"] == 0, v
            page.click("#save")
            wait()
            until(page, "!preview && !pendingCount()")
            assert tracks() == shown

        wait()
        page.click("#fit")
        page.select_option("#snap", "1")
        before = tracks()
        moved = [[[18, 20], [22, 20]], [[22, 20], [24, 22]], [[24, 22], [36, 22]], [[36, 22], [40, 18]]]
        move((20, 18), (18, 20), end=False)
        assert tracks() == moved, tracks()
        # Escape puts the part and its tracks back.
        page.keyboard.press("Escape")
        page.mouse.up()
        assert tracks() == before and page.evaluate("pendingCount()") == 0
        # A pad in the middle of the part turns in place, so no track changes.
        page.click("#rotate")
        assert tracks() == before and page.evaluate("copperCount()") == 0
        page.click("#undo")
        # Shift leaves the tracks where they are.
        page.keyboard.down("Shift")
        move((20, 18), (18, 20))
        page.keyboard.up("Shift")
        assert tracks() == before and page.evaluate("edits().length") == 1
        page.click("#undo")
        # A typed position does the same as a drag, in one undo step.
        page.fill("#x", "18")
        page.fill("#y", "20")
        page.click("#apply")
        assert tracks() == moved, tracks()
        page.click("#undo")
        assert tracks() == before and page.evaluate("pendingCount()") == 0
        page.click("#redo")
        assert tracks() == moved
        save("corner")

        # Both halves of a passing track follow. Beyond the branch it stays.
        load(through)
        move((20, 18), (20, 21))
        assert tracks() == [
            [[15, 18], [17, 18]],
            [[17, 18], [20, 21]],
            [[20, 21], [23, 18]],
            [[23, 18], [30, 18]],
            [[30, 18], [30, 22]],
            [[30, 18], [40, 18]],
        ], tracks()
        save("through")
        assert f'(end 40.000000 18.000000) (width 0.350000) (layer "F.Cu") (net 1) (uuid "{uid(1)}")' in through.read_text()

        # A via on the pad rides along and takes its track on the back.
        load(back)
        move((40, 18), (40, 22))
        assert tracks() == [[[20, 18], [36, 18]], [[36, 18], [40, 22]]], tracks()
        assert page.evaluate("liveCopper().vias.map(v=>v.xy)") == [[20, 18], [40, 22]]
        save("back")

        # Rotation swings a pad that is off center.
        load(turned)
        page.locator("#list button").first.click()
        page.click("#rotate")
        assert tracks() == [[[20, 16.5], [21.5, 18]], [[21.5, 18], [40, 18]]], tracks()
        save("turned")

        # A locked track stays, and a new piece joins it to the pad.
        load(held)
        move((20, 18), (20, 22))
        assert tracks() == [[[20, 18], [20, 22]], [[20, 18], [40, 18]]], tracks()
        save("held")

        # Parts on the back move and turn too. The routing layer picks the side
        # where parts overlap.
        load(flipped)
        page.mouse.click(*at(20, 18))
        expect(page.locator("#info h2")).to_have_text("TP3")
        page.select_option("#copper", "B.Cu")
        move((20, 18), (20, 21))
        expect(page.locator("#info h2")).to_have_text("TP1")
        assert tracks() == [[[20, 21], [23, 18]], [[23, 18], [40, 18]]], tracks()
        page.click("#rotate")
        save("flipped")
        assert "(at 20 21.000000 90.000000)" in flipped.read_text()
        assert not errors, errors
        browser.close()
        print("PASS tracks follow parts: drag, typed position, rotation, vias, branches, locks, back side, undo and save", root)
finally:
    server.terminate()
    server.wait(timeout=10)
