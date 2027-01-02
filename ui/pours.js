'use strict';
// Draw, reshape, set up and delete copper pours. Pours of the draft are kept
// apart from tracks: new ones are added, saved ones changed by UUID. Only the
// outline and the settings are edited here. KiCad fills the copper when the
// draft is checked or saved.
const noPours = () => ({ changed: {}, added: [] });
let pours = noPours(), // changed: id -> new item, or null when deleted
  pourPick = null,
  pourLine = null, // the outline being drawn
  poursOn = null, // the project whose pours stay visible after saving
  pourCache = {};
const pourCount = () => Object.keys(pours.changed).length + pours.added.length;
const POUR_FIELDS = ['net', 'layer', 'clearance_nm', 'min_thickness_nm', 'pad_connection', 'thermal_gap_nm', 'thermal_bridge_nm', 'priority'];
const PAD_JOINS = { thermal: 'Thermal spokes', solid: 'Solid copper', none: 'Not connected' };

function savedPours() {
  return (scene.zone_outlines || [])
    .filter((g) => g.id && (g.settings || g.net))
    .map((g) => ({
      id: g.id, held: g.held, layers: g.layers, net: g.net, layer: g.layer,
      ...g.settings,
      outline: undefined,
      points: g.settings ? g.settings.outline.map((p) => p.map((n) => n / 1e6)) : g.points,
    }));
}
// The board's pours with the draft applied.
function livePours() {
  if (pourCache.scene === scene && pourCache.pours === pours) return pourCache.list;
  const list = [...savedPours().map((g) => (g.id in pours.changed ? pours.changed[g.id] : g)), ...pours.added].filter(Boolean);
  pourCache = { scene, pours, list };
  return list;
}
const samePour = (a, b) =>
  POUR_FIELDS.every((k) => a[k] === b[k]) && a.points.length === b.points.length && a.points.every((p, i) => same(p, b.points[i]));
// The draft state with one pour replaced, or deleted when `item` is null.
function withPour(state, id, item) {
  if (state.added.some((g) => g.id === id))
    return { ...state, added: state.added.map((g) => (g.id === id ? item : g)).filter(Boolean) };
  const changed = { ...state.changed },
    saved = savedPours().find((g) => g.id === id);
  if (item && samePour(item, saved)) delete changed[id];
  else changed[id] = item;
  return { ...state, changed };
}
// A pour counts as selected only while nothing else is.
const pickedPour = () =>
  (!sch && pourPick && !chosen && !picked.size && !groupSize() && livePours().find((g) => g.id === pourPick)) || null;
const fixedPour = (g) => !!(following || preview?.copper || g.held);

function pourData() {
  const outline = (g) => g.points.map(toNM),
    settings = (g) => Object.fromEntries(POUR_FIELDS.map((k) => [k, g[k]])),
    saved = new Map(savedPours().map((g) => [g.id, g])),
    changed = Object.entries(pours.changed);
  return {
    zones: pours.added.map((g) => ({ ...settings(g), outline: outline(g) })),
    edits: changed.filter(([, g]) => g).map(([id, g]) => {
      const old = saved.get(id),
        edit = { id };
      for (const k of POUR_FIELDS) if (g[k] !== old[k]) edit[k] = g[k];
      if (JSON.stringify(outline(g)) !== JSON.stringify(outline(old))) edit.outline = outline(g);
      return edit;
    }),
    remove: changed.filter(([, g]) => !g).map(([id]) => id),
  };
}
const pourName = (g) => (g.net || 'No net') + ' on ' + (g.layers?.length > 1 ? g.layers.join(', ') : g.layer);
function listPours(row) {
  const line = (name, g) => {
    row(name, pourName(g)).onclick = () => {
      setView(false);
      if (livePours().some((p) => p.id === g.id)) pickPour(g.id);
      else center(...g.points[0]);
    };
  };
  const saved = new Map(savedPours().map((g) => [g.id, g]));
  for (const [id, g] of Object.entries(pours.changed)) line(g ? 'Changed pour' : 'Removed pour', g || saved.get(id));
  for (const g of pours.added) line('New pour', g);
}

// Geometry
function pourArea(pts) {
  return Math.abs(pts.reduce((n, p, i) => {
    const q = pts[(i + 1) % pts.length];
    return n + p[0] * q[1] - q[0] * p[1];
  }, 0)) / 2;
}
// Why an outline cannot be used, or an empty text.
function badOutline(pts) {
  if (pts.length < 3) return 'An outline needs at least three corners.';
  if (pts.length > 256) return 'An outline can have at most 256 corners.';
  const n = pts.length,
    side = (i) => [pts[i], pts[(i + 1) % n]];
  for (let i = 0; i < n; i++)
    for (let j = i + 2; j < n; j++)
      if (!(i === 0 && j === n - 1) && gap(side(i), side(j)).d < 1e-6) return 'The outline crosses or touches itself.';
  return pourArea(pts) < 0.01 ? 'The outline is too small.' : '';
}
// Corners that lie on their neighbour are one corner.
const cleanOutline = (pts) => pts.filter((p, i) => !same(p, pts[(i + 1) % pts.length]));
function poursMeet(a, b) {
  const on = (g) => g.layers || [g.layer],
    [p, q] = [extent(a.points), extent(b.points)];
  return a.net !== b.net && on(a).some((l) => on(b).includes(l)) && p[0] < q[2] && q[0] < p[2] && p[1] < q[3] && q[1] < p[3];
}
// Pours of two nets may only overlap when it is clear which one goes first.
// The smaller one does, or it would get no copper at all.
function rankPour(state, item, fresh) {
  const others = () => [...savedPours().map((g) => (g.id in state.changed ? state.changed[g.id] : g)), ...state.added]
    .filter((g) => g && g.id !== item.id && poursMeet(g, item));
  const larger = others().filter((g) => pourArea(g.points) >= pourArea(item.points));
  if (fresh && larger.length) item = { ...item, priority: Math.max(...larger.map((g) => g.priority || 0)) + 1 };
  for (let tries = 0; tries < 20; tries++) {
    const tie = others().find((g) => (g.priority || 0) === item.priority);
    if (!tie) break;
    if (pourArea(tie.points) < pourArea(item.points) && !tie.held) state = withPour(state, tie.id, { ...tie, priority: tie.priority + 1 });
    else item = { ...item, priority: item.priority + 1 };
  }
  return fresh ? { ...state, added: [...state.added, item] } : withPour(state, item.id, item);
}

// A new pour
const pourDialog = (() => {
  const dlg = el('dialog');
  dlg.id = 'pourDlg';
  dlg.setAttribute('aria-labelledby', 'pourTitle');
  const title = el('h2', 'New copper pour'),
    about = el('p', 'A pour fills an area with copper of one net. KiCad keeps the gap to everything else and fills it when you check or save.'),
    box = el('div', '', 'pourFields'),
    ends = el('div', '', 'ends'),
    cancel = el('button', 'Cancel'),
    draw = el('button', 'Draw outline'),
    whole = el('button', 'Fill whole board', 'primary');
  title.id = 'pourTitle';
  cancel.onclick = () => dlg.close();
  draw.id = 'pourDraw';
  whole.id = 'pourWhole';
  ends.append(cancel, draw, whole);
  dlg.append(title, about, box, ends);
  document.body.append(dlg);
  return { dlg, box, draw, whole };
})();
function pourNets() {
  const pads = new Map();
  for (const p of parts) for (const k of p.pads) if (k.net && !/^unconnected-/.test(k.net)) pads.set(k.net, (pads.get(k.net) || 0) + 1);
  const ground = (n) => /(^|\/)[ADP]?GND/i.test(n);
  return [...pads].sort((a, b) => ground(b[0]) - ground(a[0]) || b[1] - a[1] || a[0].localeCompare(b[0])).map(([n]) => n);
}
function pourChoice(label, id, options, value, change) {
  const row = el('label', '', 'kv'),
    box = el('select');
  box.id = id;
  for (const [v, text] of options) box.add(new Option(text, v));
  box.value = value;
  if (change) box.onchange = () => change(box.value);
  row.append(el('span', label), box);
  return row;
}
function pourNumber(label, id, value, min, change) {
  const row = el('label', '', 'kv'),
    box = el('input');
  Object.assign(box, { id, type: 'number', step: '0.05', min, max: '10', value: +value.toFixed(4) });
  if (change)
    box.onchange = () => {
      const n = box.valueAsNumber;
      if (!Number.isFinite(n) || n < min || n > 10) {
        box.value = +value.toFixed(4);
        return say(label + ' must be ' + min + ' to 10 mm.');
      }
      change(nm(n));
    };
  row.append(el('span', label + ' mm'), box);
  return row;
}
const canPour = () => !!model && !busy && !sch && !following && !viewerSession && parts.length > 0 && !preview?.copper;
const copperLayers = () => [...$('copper').options].map((o) => [o.value, o.value]);
function newPour() {
  cancelTool();
  const nets = pourNets(),
    { dlg, box, draw, whole } = pourDialog;
  if (!nets.length) return say('No pad of this board has a net yet.');
  box.replaceChildren(
    pourChoice('Net', 'pourNet', nets.map((n) => [n, n]), nets[0]),
    pourChoice('Layer', 'pourLayer', copperLayers(), $('copper').value),
    pourNumber('Gap to other nets', 'pourGap', Math.max(clearanceOf(), 0.25), 0),
    pourChoice('Pads of the net', 'pourPads', Object.entries(PAD_JOINS), 'thermal'),
  );
  const made = () => {
    const clearance = $('pourGap').valueAsNumber;
    if (!(clearance >= 0 && clearance <= 10)) return say('The gap must be 0 to 10 mm.');
    dlg.close();
    return {
      id: crypto.randomUUID(), net: $('pourNet').value, layer: $('pourLayer').value, clearance_nm: nm(clearance),
      min_thickness_nm: 250000, pad_connection: $('pourPads').value, thermal_gap_nm: 500000, thermal_bridge_nm: 500000, priority: 0,
    };
  };
  whole.onclick = () => {
    const g = made();
    if (!g) return;
    // KiCad cuts the fill at the real edge of boards that are not rectangles.
    const inset = Math.max(0.5, model.rules?.design?.min_copper_edge_clearance || 0),
      { cx, cy, w, h } = pcbBounds,
      [x, y] = [w / 2 - inset, h / 2 - inset];
    addPour({ ...g, points: [[cx - x, cy - y], [cx + x, cy - y], [cx + x, cy + y], [cx - x, cy + y]].map((p) => p.map(mm)) });
  };
  draw.onclick = () => {
    const g = made();
    if (!g) return;
    cancelTool();
    mode = 'pour';
    pourLine = { ...g, points: [] };
    showPours(g.layer);
    $('newPour').classList.add('on');
    $('select').classList.remove('on');
    say('Click the corners of the pour · Enter, or a click on the first corner, closes it · Esc cancels');
  };
  dlg.showModal();
}
function showPours(layer) {
  poursOn = model.path;
  for (const l of ['Zones', layer]) hidden.delete(l);
  layers();
}
function addPour(g) {
  const why = badOutline(g.points);
  if (why) return say(why);
  showPours(g.layer);
  commitEdit('New pour for ' + pourName(g), () => (pours = rankPour(pours, g, true)));
  pickPour(g.id);
}
function pourCorner(pt) {
  const pts = pourLine.points;
  if (pts.length > 2 && Math.hypot(pt[0] - pts[0][0], pt[1] - pts[0][1]) * S < 10) return closePour();
  const at = snapGrid(pt);
  if (!pts.length || !same(pts.at(-1), at)) pts.push(at);
  paint();
}
function closePour() {
  const g = { ...pourLine, points: cleanOutline(pourLine.points) },
    why = badOutline(g.points);
  // The corners stay, so that the mistake can be corrected.
  if (why) return say(why + ' Backspace takes back the last corner.');
  cancelTool();
  addPour(g);
}

// Selecting and changing
function pickPour(id) {
  chosen = null;
  picked = new Set();
  group = new Set();
  highlight = '';
  pourPick = id;
  inspect();
  renderList();
  paint();
}
const pourSides = (g) => g.points.map((p, i) => [p, g.points[(i + 1) % g.points.length]]);
function pourHit([x, y]) {
  if (hidden.has('Zones')) return null;
  let best = 6 / S,
    found = null;
  const front = $('copper').value;
  for (const g of livePours()) {
    if (hidden.has(g.layer)) continue;
    for (const side of pourSides(g)) {
      // Pours of two layers often share their outline. The chosen layer wins.
      const d = gap([[x, y], [x, y]], side).d + (g.layer === front ? 0 : 1e-3);
      if (d < best) [best, found] = [d, g];
    }
  }
  return found;
}
// A corner of the selected pour, or the middle of a side, which adds a corner.
function pourHandle([x, y]) {
  const g = pickedPour();
  if (!g || fixedPour(g) || hidden.has('Zones')) return null;
  const near = ([u, v]) => Math.hypot(x - u, y - v) * S < 7;
  let index = g.points.findIndex(near);
  if (index >= 0) return { g, index, points: g.points };
  index = pourSides(g).findIndex(([a, b]) => near(middle(a, b)));
  if (index < 0 || g.points.length >= 256) return null;
  const points = [...g.points];
  points.splice(index + 1, 0, middle(...pourSides(g)[index]));
  return { g, index: index + 1, points };
}
const middle = (a, b) => [mm((a[0] + b[0]) / 2), mm((a[1] + b[1]) / 2)];
function startPourDrag(handle, e) {
  drag = { pour: handle, from: pours, id: e.pointerId, x: e.offsetX, y: e.offsetY };
  canvas.style.cursor = 'move';
}
function dragPour(e) {
  const { g, index, points } = drag.pour;
  if (!drag.moved && Math.hypot(e.offsetX - drag.x, e.offsetY - drag.y) <= 3) return;
  drag.moved = true;
  const to = snapGrid(world(e));
  drag.points = points.map((p, i) => (i === index ? to : p));
  pours = withPour(drag.from, g.id, { ...g, points: drag.points });
  paint();
}
function endPourDrag(cancel) {
  const { pour: { g }, from, points, moved } = drag;
  drag = null;
  pours = from;
  canvas.style.cursor = 'crosshair';
  // A corner that is dropped on its neighbour goes away.
  if (moved && !cancel) changePour(g, { points: cleanOutline(points) }, 'Reshaped pour ');
  paint();
}
function changePour(g, values, label = 'Changed pour ') {
  const next = { ...g, ...values },
    why = values.points && badOutline(next.points);
  if (values.layer) next.layers = undefined;
  if (why) return say(why);
  if (values.layer) showPours(values.layer);
  // Asking for a priority is no reason to change it again.
  commitEdit(label + pourName(next), () => (pours = 'priority' in values ? withPour(pours, g.id, next) : rankPour(pours, next, false)));
}
function deletePour() {
  const g = pickedPour();
  if (!g) return;
  if (fixedPour(g)) return say(g.held || 'This pour cannot be changed now.');
  commitEdit('Deleted pour ' + pourName(g), () => {
    pours = withPour(pours, g.id, null);
    pourPick = null;
  });
}
function inspectPour() {
  const g = pickedPour(),
    info = $('info'),
    several = g.layers?.length > 1;
  info.append(el('span', several ? g.layers.length + ' layers' : g.layer, 'side'), el('h2', 'Copper pour'), el('small', g.net || 'No net'));
  if (fixedPour(g)) info.append(el('small', g.held || 'Read only'));
  else {
    const nets = pourNets(),
      set = (key) => (v) => changePour(g, { [key]: v });
    if (g.net && !nets.includes(g.net)) nets.unshift(g.net);
    const rows = [
      pourChoice('Net', 'pourNetNow', nets.map((n) => [n, n]), g.net, set('net')),
      ...(several ? [] : [pourChoice('Layer', 'pourLayerNow', copperLayers(), g.layer, set('layer'))]),
      pourNumber('Gap', 'pourGapNow', g.clearance_nm / 1e6, 0, set('clearance_nm')),
      pourNumber('Thinnest copper', 'pourMinNow', g.min_thickness_nm / 1e6, 0.05, set('min_thickness_nm')),
      pourChoice('Pads', 'pourPadsNow', Object.entries(PAD_JOINS), g.pad_connection, set('pad_connection')),
      ...(g.pad_connection === 'thermal'
        ? [
            pourNumber('Spoke gap', 'pourSpokeGap', g.thermal_gap_nm / 1e6, 0, set('thermal_gap_nm')),
            pourNumber('Spoke width', 'pourSpoke', g.thermal_bridge_nm / 1e6, 0.05, set('thermal_bridge_nm')),
          ]
        : []),
      pourChoice('Priority', 'pourRank', [...Array(Math.max(11, g.priority + 1)).keys()].map((n) => [n, n]), g.priority, (v) => changePour(g, { priority: +v })),
    ];
    for (const row of rows) row.querySelector('input,select').disabled = busy;
    info.append(...rows, el('small', 'Drag a corner to move it, or the middle of a side to add one. Drop a corner on the next one to remove it. Where pours overlap, the higher priority is filled first.'));
  }
  $('x').value = $('y').value = '';
  controls();
}

// Drawing
function pourPath(pts, close = true) {
  c.beginPath();
  pts.forEach((p, i) => (i ? c.lineTo(...p) : c.moveTo(...p)));
  if (close) c.closePath();
}
function drawPours() {
  if (hidden.has('Zones')) return;
  // KiCad's fill only fits the saved board. Edited pours show their area.
  const stale = edits().length || routes.length || copperCount() || pourCount();
  if (!stale)
    for (const g of scene.zones)
      if (!hidden.has(g.layer)) {
        c.fillStyle = g.island ? '#e0913a66' : (palette[g.layer] || '#639998') + '44';
        c.fill(g.path, 'evenodd');
      }
  const now = pickedPour(),
    touched = new Set([...Object.keys(pours.changed), ...pours.added.map((g) => g.id)]);
  c.save();
  for (const g of livePours()) {
    if (hidden.has(g.layer)) continue;
    const color = palette[g.layer] || '#639998';
    pourPath(g.points);
    if (touched.has(g.id)) {
      c.fillStyle = color + '2b';
      c.fill();
    }
    c.setLineDash(g === now ? [] : [0.6, 0.4]);
    c.lineWidth = g === now ? 2.5 / S : Math.max(0.12, 1.2 / S);
    c.strokeStyle = g === now ? '#fff' : color;
    c.stroke();
  }
  // Rule areas have no net and stay as they are.
  c.setLineDash([0.6, 0.4]);
  for (const g of scene.zone_outlines || [])
    if (!g.id || !(g.settings || g.net)) if (!hidden.has(g.layer)) stroke({ ...g, width: Math.max(0.12, 1.2 / S) }, palette[g.layer] || '#639998');
  c.restore();
}
function drawPourTool() {
  const now = pickedPour();
  if (now && !fixedPour(now) && !hidden.has('Zones') && mode === 'select') {
    const box = (p, r, fill) => {
      c.beginPath();
      c.rect(p[0] - r / S, p[1] - r / S, (2 * r) / S, (2 * r) / S);
      c.fillStyle = fill;
      c.fill();
      c.lineWidth = 1.5 / S;
      c.strokeStyle = '#0d99ff';
      c.stroke();
    };
    for (const [a, b] of pourSides(now)) {
      if (Math.hypot(a[0] - b[0], a[1] - b[1]) * S > 30) box(middle(a, b), 2.5, '#0d99ff');
      box(a, 4, '#fff');
    }
  }
  if (!pourLine) return;
  const pts = pointer ? [...pourLine.points, pointer] : pourLine.points,
    color = palette[pourLine.layer] || '#ffe487';
  if (pts.length > 1) {
    pourPath(pts);
    c.fillStyle = color + '2b';
    c.fill();
    pourPath(pts, false);
    c.lineWidth = 2 / S;
    c.strokeStyle = '#ffe487';
    c.stroke();
  }
  for (const p of pourLine.points) circle(...p, 3.5 / S, '#fff');
  if (pointer) circle(...pointer, 3 / S, '#4cc2ff');
}
$('newPour').onclick = () => (mode === 'pour' ? cancelTool() : newPour());
