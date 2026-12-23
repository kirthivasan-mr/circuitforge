"""Select, move, resize and delete saved tracks and vias, check them in KiCad and save."""

import private  # noqa: F401
import os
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


def project(name, copper):
    board = shutil.copytree("samples/Probe", root / name) / "Probe.kicad_pcb"
    lines = [n for n in board.read_text().splitlines() if not n.startswith(" (segment")]
    board.write_text("\n".join(lines[:-1] + copper + lines[-1:]) + "\n", newline="\n")
    return board


trapezoid = project(
    "Slide",
    [track(1, (20, 18), (24, 22)), track(2, (24, 22), (36, 22)), track(3, (36, 22), (40, 18))],
)
hop = project(
    "Hop",
    [
        track(1, (20, 18), (28, 18)),
        via(2, 28, 18),
        track(3, (28, 18), (34, 18), "B.Cu"),
        via(4, 34, 18),
        track(5, (34, 18), (40, 18)),
    ],
)
straight = project("Pads", [track(1, (20, 18), (40, 18))])
held = project("Held", [track(1, (20, 18), (40, 18), more=" (locked yes)")])
server = subprocess.Popen([exe, "--serve", trapezoid], stdout=subprocess.PIPE, text=True)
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
            expect(page.locator("#check")).to_be_enabled(timeout=120000)

        def at(x, y):
            return page.evaluate(
                "([x,y])=>{const r=canvas.getBoundingClientRect();return [X+x*S+r.x,Y+y*S+r.y]}",
                [x, y],
            )

        def tap(x, y):
            page.mouse.click(*at(x, y))

        def move(a, b, end=True):
            page.mouse.move(*at(*a))
            page.mouse.down()
            page.mouse.move(*at((a[0] + b[0]) / 2, (a[1] + b[1]) / 2))
            page.mouse.move(*at(*b))
            if end:
                page.mouse.up()

        def hint(text):
            expect(page.locator("#hint")).to_contain_text(text)

        def tracks():
            return page.evaluate("liveCopper().tracks.map(g=>g.points)")

        def load(board):
            page.click("#open")
            page.fill("#path", str(board))
            page.click("#loadpath button")
            wait()
            expect(page.locator("#file")).to_contain_text(board.parent.name)
            page.click("#fit")
            page.select_option("#snap", "1")

        def check():
            page.click("#check")
            wait()
            print(page.locator("#result").inner_text(), flush=True)
            return page.evaluate("preview?.validation")

        def save():
            page.click("#save")
            wait()
            until(page, "!preview && !pendingCount()")

        wait()
        page.click("#fit")
        page.select_option("#snap", "1")
        expect(page.locator("#delete")).to_be_hidden()

        # A dragged track keeps its angles: both neighbours stretch along themselves.
        before = tracks()
        tap(30, 22)
        expect(page.locator("#info h2")).to_have_text("Track")
        expect(page.locator("#info")).to_contain_text("SIGNAL")
        expect(page.locator("#delete")).to_be_visible()
        assert page.evaluate("pendingCount()") == 0
        slid = [[[20, 18], [26, 24]], [[26, 24], [34, 24]], [[34, 24], [40, 18]]]
        move((30, 22), (30, 24), end=False)
        assert tracks() == slid, tracks()
        page.screenshot(path=root / "drag.png")
        # Escape puts everything back and leaves no undo step.
        page.keyboard.press("Escape")
        page.mouse.up()
        assert tracks() == before and page.evaluate("pendingCount()") == 0
        move((30, 22), (30, 24))
        assert tracks() == slid
        page.click("#undo")
        assert tracks() == before
        page.click("#redo")
        assert tracks() == slid
        page.select_option("#trackWidth", "0.5")
        old = trapezoid.read_text().splitlines()
        v = check()
        assert v["allowed"] and v["unrouted"] == 0, v
        save()
        new = trapezoid.read_text().splitlines()
        assert len(new) == len(old)
        assert [i for i, (a, b) in enumerate(zip(old, new)) if a != b] == [
            i for i, n in enumerate(old) if n.startswith(" (segment")
        ]
        assert all(uid(i) in trapezoid.read_text() for i in (1, 2, 3))
        assert page.evaluate("scene.tracks.map(g=>g.width)") == [0.35, 0.5, 0.35]

        # Deleting a piece opens the net, which KiCad blocks. Draw it again from
        # the track ends that are left.
        tap(30, 24)
        page.keyboard.press("Delete")
        assert len(tracks()) == 2
        page.screenshot(path=root / "deleted.png")
        v = check()
        assert not v["allowed"] and v["unrouted"] == 1, v
        page.click("#route")
        tap(26, 24)
        tap(34, 24)
        assert page.evaluate("routes.length") == 1
        assert check()["allowed"]
        # A pending track can be edited too, before it is saved.
        page.click("#select")
        move((30, 24), (30, 25))
        assert page.evaluate("routes.length") == 0
        assert [[27, 25], [33, 25]] in tracks(), tracks()
        assert check()["allowed"]
        # The draft survives a reload.
        until(page, "saveTimer === null")
        page.wait_for_timeout(1000)
        page.reload()
        wait()
        until(page, "copperCount() > 0")
        assert [[27, 25], [33, 25]] in tracks(), tracks()
        assert check()["allowed"]
        save()
        text = trapezoid.read_text()
        assert text.count("(segment ") == 3 and uid(2) not in text

        # A dragged via takes its tracks along on both layers.
        load(hop)
        move((28, 18), (28, 20))
        assert page.evaluate("liveCopper().vias.map(v=>v.xy)") == [[28, 20], [34, 18]]
        page.screenshot(path=root / "via.png")
        v = check()
        assert v["allowed"] and v["unrouted"] == 0, v
        save()
        assert page.evaluate("scene.tracks.length") == 5
        # Double-click takes the whole connection, up to the pads.
        page.mouse.dblclick(*at(28, 20))
        assert page.evaluate("picked.size") == 7
        page.screenshot(path=root / "connection.png")
        expect(page.locator("#info h2")).to_have_text("5 tracks and 2 vias")
        page.click("#delete")
        assert page.evaluate("liveCopper().all.length") == 0
        page.click("#undo")
        # Shift-click adds to the selection.
        tap(28, 20)
        page.keyboard.down("Shift")
        tap(34, 18)
        page.keyboard.up("Shift")
        expect(page.locator("#info h2")).to_have_text("2 vias")
        tap(45, 30)
        assert page.evaluate("picked.size") == 0
        tap(28, 20)
        page.keyboard.press("Escape")
        assert page.evaluate("picked.size") == 0

        # Between two pads the ends stay on the pads.
        load(straight)
        # An agent draft that only edits copper opens as a proposal, read only.
        tx = page.evaluate(
            """id=>api('draft',{draft:{revision:model.revision,moves:[],routes:[],sheets:[],
              copper:{tracks:[{id,width_nm:600000}]}}}).then(d=>d.transaction)""",
            uid(1),
        )
        page.click("#review")
        page.fill("#tx", tx)
        page.locator("#lookup button").last.click()
        until(page, "preview?.copper && scene.tracks[0].width === 0.6")
        tap(30, 18)
        expect(page.locator("#info")).to_contain_text("Read only")
        page.click("#reject")
        until(page, "!preview && scene.tracks[0].width === 0.35 && !busy")
        move((30, 18), (30, 21))
        assert tracks() == [
            [[23, 21], [37, 21]],
            [[20, 18], [23, 21]],
            [[40, 18], [37, 21]],
        ], tracks()
        v = check()
        assert v["allowed"] and v["unrouted"] == 0, v

        # Locked copper can be looked at, not changed.
        load(held)
        move((30, 18), (30, 21))
        hint("Locked")
        expect(page.locator("#info")).to_contain_text("Read only")
        expect(page.locator("#delete")).to_be_disabled()
        page.keyboard.press("Delete")
        assert page.evaluate("pendingCount()") == 0
        assert not errors, errors
        browser.close()
        print("PASS track editing: slide, via drag, width, delete, redraw, undo, recovery, locks, DRC and save", root)
finally:
    server.terminate()
    server.wait(timeout=10)
