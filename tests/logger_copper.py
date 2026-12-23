"""Measure the exported four-layer logger tracks without calling the router."""
import heapq
import json
import math
import re
import sys
from collections import defaultdict
from pathlib import Path

pcb = Path(sys.argv[1]).read_text(encoding="utf8")
segments = re.findall(r'\(segment \(start ([^)]+)\) \(end ([^)]+)\) \(width ([^)]+)\) \(layer "([^"]+)"\) \(net (\d+)\)', pcb)
vias = re.findall(r'\(via \(at ([^)]+)\) \(size [^)]+\) \(drill [^)]+\) \(layers "F.Cu" "B.Cu"\) \(net (\d+)\)', pcb)
layers = {s[3] for s in segments}
if "--keep-usb" in sys.argv:
    # The reroute needs only three of the four available layers.
    assert layers == {"F.Cu", "In1.Cu", "B.Cu"} and '"In2.Cu" signal' in pcb
else:
    assert layers == {"F.Cu", "In1.Cu", "In2.Cu", "B.Cu"}


def point(s):
    return tuple(map(float, s.split()))


def measure(net, start, end):
    number = re.search(r'\(net (\d+) "' + re.escape(net) + r'"\)', pcb)[1]
    graph = defaultdict(list)
    inner = []
    for a, b, width, layer, n in segments:
        if n != number:
            continue
        a, b = point(a), point(b)
        if layer == "In1.Cu":
            assert float(width) == 0.25
            inner.append((a, b))
        for u, v in [(a, b), (b, a)]:
            graph[u, layer].append((math.dist(a, b), 0, (v, layer)))
    for pos, n in vias:
        if n == number:
            for layer in layers:
                for dest in layers - {layer}:
                    graph[point(pos), layer].append((0, 1, (point(pos), dest)))
    queue = [(0, 0, (start, "F.Cu"))]
    seen = set()
    while queue:
        length, drills, vertex = heapq.heappop(queue)
        if vertex in seen:
            continue
        seen.add(vertex)
        if vertex == (end, "F.Cu"):
            assert drills == (0 if net == "/CC1" else 2)
            return round(length * 1e6), inner
        for cost, via, dest in graph[vertex]:
            heapq.heappush(queue, (length + cost, drills + via, dest))
    raise AssertionError(net)


def distance(p, segment):
    a, b = map(lambda v: complex(*v), segment)
    u = (b - a) / abs(b - a)
    t = ((complex(*p) - a) * u.conjugate()).real
    return abs(a + u * min(abs(b - a), max(0, t)) - complex(*p))


dp, plus = measure("/USB_DP", (30.15, 69.05), (76.75, 49.25))
dn, minus = measure("/USB_DN", (30.15, 70.95), (76.75, 48))
cc, _ = measure("/CC1", (13.15, 64), (18.7, 73.9))
# Non-intersecting segments (KiCad DRC) have a closest point at an endpoint.
gap = min(distance(p, s) for a, b in [(plus, minus), (minus, plus)]
          for t in a for p in t for s in b) - 0.25
assert gap >= 0.25 - 1e-8 and abs(dp - dn) <= 50000 and abs(cc - 14000000) <= 50000
if len(sys.argv) > 2 and sys.argv[2] != "--keep-usb":
    report = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8-sig"))
    assert report["segments"] == len(segments) and report["vias"] == len(vias)
    rules = report["constraints"]
    assert rules["pairs"][0]["lengths_nm"] == [dp, dn]
    assert rules["lengths"][0]["length_nm"] == cc
print(json.dumps(dict(dp_nm=dp, dn_nm=dn, skew_nm=abs(dp-dn), cc1_nm=cc,
                      min_inner_gap_nm=round(gap * 1e6), segments=len(segments), vias=len(vias))))
