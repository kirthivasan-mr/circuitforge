'use strict';
// Several components at once: box selection, Ctrl+A, and move, copy and delete
// as one step. The set holds part IDs on the board, symbol and wire IDs on a sheet.
let group = new Set(),
  clip = null;
const movableWire = (w) => w.kind === 'wire' && w.id && w.points.length === 2;
function groupItems() {
  const all = sch ? [...sheet.symbols, ...sheet.wires.filter(movableWire)] : parts;
  return all.filter((g) => group.has(g.id));
}
// 0 unless at least two things are selected together.
function groupSize() {
  if (group.size < 2) return 0;
  const n = groupItems().length;
  return n > 1 ? n : 0;
}
const isWire = (g) => !!g.points;
function groupName(items = groupItems()) {
  const n = items.filter((g) => !isWire(g)).length,
    w = items.length - n;
  return [n && n + (n === 1 ? ' component' : ' components'), w && w + (w === 1 ? ' wire' : ' wires')].filter(Boolean).join(' and ');
}
function pickGroup(ids) {
  group = new Set(ids);
  const items = groupItems(),
    one = items.find((g) => !isWire(g)) || null;
  picked = new Set();
  highlight = '';
  if (items.length < 2) group = new Set();
  if (sch) {
    if (!items.includes(symbol)) symbol = one;
    wire = items.length === 1 && isWire(items[0]) ? items[0] : null;
  } else if (!items.includes(chosen)) chosen = one;
  inspect();
  renderList();
  paint();
}
// Ctrl+click, or Shift+click, adds a component or takes it out again.
function toggleGroup(item, before = selectedIds()) {
  const ids = new Set(before);
  if (!ids.delete(item.id)) ids.add(item.id);
  pickGroup(ids);
}
function selectedIds() {
  if (groupSize()) return [...group];
  const one = sch ? symbol || wire : chosen;
  return one ? [one.id] : [];
}
function selectAll() {
  if (!model) return;
  if (mode !== 'select') $('select').click();
  pickGroup((sch ? [...sheet.symbols, ...sheet.wires.filter(movableWire)] : parts.filter((p) => !hidden.has(p.layer))).map((g) => g.id));
  if (groupSize()) say(groupName() + ' selected');
}

// The corners of a part's outline on the board, `pad` mm wider.
function partCorners(p, pad = 0) {
  const a = rad(p.angle_deg),
    cs = Math.cos(a),
    sn = Math.sin(a),
    [x0, y0, x1, y1] = p.box || partBox(p);
  return [
    [x0 - pad, y0 - pad],
    [x1 + pad, y0 - pad],
    [x1 + pad, y1 + pad],
    [x0 - pad, y1 + pad],
  ].map(([u, v]) => [p.x + cs * u - sn * v, p.y + sn * u + cs * v]);
}
// The part whose body is under a point. The smallest wins, on the chosen side first.
function bodyHit(x, y) {
  const front = $('copper').value === 'B.Cu' ? 'B.Cu' : 'F.Cu',
    slack = 2 / S;
  let best = Infinity,
    found = null;
  for (const p of parts) {
    if (hidden.has(p.layer)) continue;
    const a = rad(p.angle_deg),
      dx = x - p.x,
      dy = y - p.y,
      u = dx * Math.cos(a) + dy * Math.sin(a),
      v = dy * Math.cos(a) - dx * Math.sin(a),
      [x0, y0, x1, y1] = p.box || partBox(p);
    if (u < x0 - slack || u > x1 + slack || v < y0 - slack || v > y1 + slack) continue;
    const size = (x1 - x0) * (y1 - y0) * (p.layer === front ? 1 : 1e6);
    if (size < best) {
      best = size;
      found = p;
    }
  }
  return found;
}
// Sheet area of a symbol: its drawing, and its pins too when `pins` is set.
function symbolArea(p, pins = true) {
  const def = defFor(p),
    pts = (def?.art || [])
      .filter((g) => !g.unit || g.unit === p.unit)
      .flatMap((g) =>
        g.kind === 'circle'
          ? [[g.points[0][0] - g.radius, g.points[0][1] - g.radius], [g.points[0][0] + g.radius, g.points[0][1] + g.radius]]
          : g.points,
      )
      .map((pt) => local(p, pt));
  for (const k of pinsOf(p, def)) pts.push(k.end, ...(pins ? [k.xy] : []));
  if (!pts.length) pts.push(p.xy);
  return extent(pts);
}
const extent = (pts) => {
  const xs = pts.map((p) => p[0]),
    ys = pts.map((p) => p[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
};
function symbolBody([x, y]) {
  let best = Infinity,
    found = null;
  for (const p of sheet.symbols) {
    const [x0, y0, x1, y1] = symbolArea(p, false);
    if (x < x0 || x > x1 || y < y0 || y > y1) continue;
    const size = (x1 - x0) * (y1 - y0);
    if (size < best) {
      best = size;
      found = p;
    }
  }
  return found;
}

// A box drawn to the right takes what lies inside it, one drawn to the left also
// takes what it touches.
function startBox(e) {
  const at = world(e);
  drag = { box: [at, at], add: e.shiftKey || e.ctrlKey || e.metaKey ? selectedIds() : null, id: e.pointerId };
}
function drawBox() {
  if (!drag?.box) return;
  const [[x, y], [u, v]] = drag.box;
  c.fillStyle = '#0d99ff1f';
  c.strokeStyle = '#0d99ff';
  c.lineWidth = 1 / S;
  c.setLineDash(u < x ? [4 / S, 3 / S] : []);
  c.fillRect(x, y, u - x, v - y);
  c.strokeRect(x, y, u - x, v - y);
  c.setLineDash([]);
}
function endBox(cancel) {
  const { box: [a, b], add } = drag;
  drag = null;
  paint();
  if (cancel) return;
  if (Math.hypot(a[0] - b[0], a[1] - b[1]) * S < 4) {
    // A click on an empty place.
    if (add) return;
    if (picked.size) pickCopper([]);
    else if (groupSize()) pickGroup([]);
    return;
  }
  const [x0, y0, x1, y1] = extent([a, b]),
    touch = b[0] < a[0],
    takes = ([l, t, r, d]) => (touch ? l <= x1 && r >= x0 && t <= y1 && d >= y0 : l >= x0 && r <= x1 && t >= y0 && d <= y1);
  const found = sch
    ? [...sheet.symbols.filter((p) => takes(symbolArea(p))), ...sheet.wires.filter((w) => movableWire(w) && takes(extent(w.points)))]
    : parts.filter((p) => !hidden.has(p.layer) && takes(extent(partCorners(p))));
  if (!found.length && !sch && !add) {
    const copper = liveCopper().all.filter(
      (g) => g.id && !hidden.has(isVia(g) ? 'Vias' : g.layer) && takes(extent(isVia(g) ? [g.xy] : g.points)),
    );
    if (copper.length) return pickCopper(copper.map((g) => g.id));
  }
  pickGroup([...(add || []), ...found.map((g) => g.id)]);
}

// Move everything selected by the same distance in mm.
function shiftGroup([dx, dy], loose = false) {
  if (!mm(dx) && !mm(dy)) return paint();
  const to = ([x, y]) => [mm(x + dx), mm(y + dy)],
    items = groupItems();
  if (!sch) {
    const all = items.filter(active),
      lead = all.includes(chosen) ? chosen : all[0];
    if (!lead) return say('These parts are locked or read only.');
    const set = () => all.forEach((p) => ([p.x, p.y] = to([p.x, p.y])));
    commitEdit('Moved ' + groupName(all), () => (loose ? set() : movePart(lead, set, undefined, attached(all))));
    if (all.length < items.length) say(items.length - all.length + ' locked part(s) stayed in place');
    return;
  }
  const symbols = items.filter((g) => !isWire(g) && !g.locked && g.id),
    wires = items.filter(isWire);
  if (!symbols.length && !wires.length) return say('These symbols are locked.');
  const labels = sheet.notes.filter(
    (n) => /label$/.test(n.kind) && symbols.some((p) => pinsOf(p).some((k) => same(k.xy, n.xy))),
  ).length;
  commitEdit('Moved ' + groupName([...symbols, ...wires]), () => {
    const keep = new Set([...group].filter((id) => !wires.some((w) => w.id === id)));
    for (const p of symbols) p.xy = to(p.xy);
    // A moved wire is a new one: the planner joins it where it lands.
    sheet.wires = sheet.wires.map((w) => {
      if (!wires.includes(w)) return w;
      const next = segment(...w.points.map(to));
      keep.add(next.id);
      return next;
    });
    pruneJunctions(wires.flatMap((w) => w.points));
    group = keep;
  });
  if (labels) say(labels + ' net label(s) stayed in place. Move them in KiCad, or connect the pins again.');
}
// Live preview while the pointer moves. The edit itself is made on release.
function previewShift([dx, dy]) {
  const { origins, wires } = drag;
  for (const { p, xy } of origins) {
    const at = [mm(xy[0] + dx), mm(xy[1] + dy)];
    if (sch) p.xy = at;
    else [p.x, p.y] = at;
  }
  if (sch)
    sheet.wires = wires.map((w) =>
      group.has(w.id) && movableWire(w) ? { ...w, points: w.points.map(([x, y]) => [mm(x + dx), mm(y + dy)]) } : w,
    );
}
function groupOrigins() {
  return groupItems()
    .filter((g) => !isWire(g) && (sch ? !g.locked && g.id : active(g)))
    .map((p) => ({ p, xy: sch ? p.xy : [p.x, p.y] }));
}
function endGroupDrag(shift) {
  previewShift([0, 0]);
  if (sch) sheet.wires = drag.wires;
  const loose = !sch && !drag.follow;
  drag = null;
  if (shift) shiftGroup(shift, loose);
  else paint();
}

function deleteGroup() {
  const items = groupItems().filter((g) => isWire(g) || (!g.locked && g.id));
  if (!items.length) return say('These symbols are locked.');
  commitEdit('Removed ' + groupName(items), () => {
    const freed = items.flatMap((g) => (isWire(g) ? g.points : pinsOf(g).map((k) => k.xy)));
    sheet.wires = sheet.wires.filter((w) => !items.includes(w));
    sheet.symbols = sheet.symbols.filter((p) => !items.includes(p));
    pruneJunctions(freed);
    group = new Set();
    symbol = wire = null;
  });
}
const IN_SCHEMATIC = 'Parts are copied and deleted in the schematic. Update PCB then brings the change here.';
function copyGroup() {
  if (!sch) return say(IN_SCHEMATIC);
  const items = groupSize() ? groupItems() : [symbol || wire].filter(Boolean);
  if (!items.length) return say('Select something to copy first.');
  const symbols = items.filter((g) => !isWire(g));
  clip = {
    symbols: symbols.map((p) => ({ ...p })),
    wires: items.filter(isWire).map((w) => w.points),
    defs: new Map(symbols.map((p) => [p.lib, defFor(p)])),
  };
  say(groupName(items) + ' copied · Ctrl+V pastes at the pointer');
}
function pasteGroup() {
  if (!sch) return say(IN_SCHEMATIC);
  if (!clip) return say('Copy something first.');
  if (!takesParts(sheet)) return say('Switch to the root sheet or a sheet used once below it to paste.');
  const [x0, y0, x1, y1] = extent([...clip.symbols.map((p) => p.xy), ...clip.wires.flat()]),
    middle = [(x0 + x1) / 2, (y0 + y1) / 2],
    // Whole grid steps, so pins and wires stay on the grid.
    by = snapGrid((hover || [middle[0] + 12.7, middle[1] + 12.7]).map((v, i) => v - middle[i])),
    to = ([x, y]) => [mm(x + by[0]), mm(y + by[1])],
    names = new Map(),
    made = [];
  commitEdit('Pasted ' + groupName([...clip.symbols, ...clip.wires.map((points) => ({ points }))]), () => {
    for (const old of clip.symbols) {
      const def = clip.defs.get(old.lib);
      if (!def) throw Error(old.ref + ' has no symbol in the libraries, so it cannot be copied.');
      if (!sheet.defs.has(old.lib)) sheet.defs.set(old.lib, def);
      const p = newSymbol(def, null, old.value, to(old.xy), old.angle);
      // Units of one part stay one part.
      if (names.has(old.ref)) p.ref = names.get(old.ref);
      names.set(old.ref, p.ref);
      Object.assign(p, {
        unit: old.unit,
        alternates: old.alternates,
        properties: { ...old.properties },
        footprint: old.footprint,
        packageSelected: !!old.footprint,
        excluded: old.excluded,
      });
      sheet.symbols.push(p);
      made.push(p.id);
    }
    for (const points of clip.wires) {
      const w = segment(...points.map(to));
      sheet.wires.push(w);
      made.push(w.id);
    }
  });
  pickGroup(made);
  if (clip.symbols.some((p) => p.mirror)) say('Mirrored symbols were pasted without the mirroring. Check their wires.');
}
