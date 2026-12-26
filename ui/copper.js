'use strict';
// Select, delete, drag and resize single tracks and vias on the board.
// Saved items are changed by UUID and new ones are added, so everything else
// keeps its exact text (core/src/board/copper.rs). Routes that are still
// pending stay whole until one of their pieces is edited.
const noCopper = () => ({ changed: {}, added: [] });
let copper = noCopper(), // changed: id -> new item, or null when deleted
  picked = new Set(),
  liveCache = {};
const isVia = (g) => !g.points;
const copperCount = () => Object.keys(copper.changed).length + copper.added.length;
const plain = ({ path, route, ...g }) => g;
const fixedCopper = (g) => !!(following || preview?.copper || g.locked);

function explode(r) {
  const items = legs(r).flatMap((g, leg) =>
    g.points.slice(1).map((p, i) => ({
      kind: 'segment',
      id: r.id + ':' + leg + '.' + i,
      net: r.net,
      layer: g.layer,
      width: r.width,
      points: [g.points[i], p],
      route: r.id,
    })),
  );
  (r.vias || []).forEach((v, i) =>
    items.push({
      id: r.id + ':v' + i,
      net: r.net,
      xy: r.points[v.point],
      size: v.size,
      drill: v.drill,
      layers: ['F.Cu', 'B.Cu'],
      route: r.id,
    }),
  );
  return items;
}
// The board's copper with the draft applied. `tracks` and `vias` leave out
// pending routes, which are drawn separately. `all` includes their pieces.
function liveCopper() {
  if (liveCache.scene === scene && liveCache.copper === copper && liveCache.routes === routes) return liveCache;
  const now = (g) => (g.id && g.id in copper.changed ? copper.changed[g.id] : g);
  const added = copper.added;
  const tracks = [...scene.tracks.map(now), ...added.filter((g) => !isVia(g))].filter(Boolean).map((g) => {
    if (g.path) return g;
    const path = new Path2D();
    path.moveTo(...g.points[0]);
    path.lineTo(...g.points[1]);
    return { ...g, path };
  });
  const vias = [...scene.vias.map(now), ...added.filter(isVia)].filter((v) => v?.xy);
  const all = [...tracks, ...vias, ...routes.flatMap(explode)];
  return (liveCache = { scene, copper, routes, tracks, vias, all, byId: new Map(all.map((g) => [g.id, g])) });
}
const pickedItems = () => [...picked].map((id) => liveCopper().byId.get(id)).filter(Boolean);

// A new draft state with items replaced (or deleted, null) and added.
function withEdits(state, changes, adds = []) {
  const ids = new Map(changes),
    split = state.routes.filter((r) => explode(r).some((g) => ids.has(g.id)));
  const added = [...state.copper.added, ...split.flatMap(explode).map(plain)],
    own = new Set(added.map((g) => g.id)),
    changed = { ...state.copper.changed };
  for (const [id, item] of ids) if (!own.has(id)) changed[id] = item && plain(item);
  return {
    routes: split.length ? state.routes.filter((r) => !split.includes(r)) : state.routes,
    copper: {
      changed,
      added: added
        .map((g) => (ids.has(g.id) ? ids.get(g.id) && plain(ids.get(g.id)) : g))
        .filter(Boolean)
        .concat(adds),
    },
  };
}
function applyCopper(state) {
  copper = state.copper;
  routes = state.routes;
}
function copperData() {
  const saved = Object.entries(copper.changed),
    kept = saved.filter(([, g]) => g).map(([, g]) => g);
  const track = (g) => ({ points: g.points.map(toNM), width_nm: nm(g.width) }),
    via = (g) => ({ xy_nm: toNM(g.xy), size_nm: nm(g.size), drill_nm: nm(g.drill) });
  return {
    remove: saved.filter(([, g]) => !g).map(([id]) => id),
    tracks: [
      ...kept.filter((g) => !isVia(g)).map((g) => ({ id: g.id, ...track(g) })),
      ...copper.added.filter((g) => !isVia(g)).map((g) => ({ net: g.net, layer: g.layer, ...track(g) })),
    ],
    vias: [
      ...kept.filter(isVia).map((g) => ({ id: g.id, ...via(g) })),
      ...copper.added.filter(isVia).map((g) => ({ net: g.net, ...via(g) })),
    ],
  };
}
function describeCopper(items) {
  const vias = items.filter(isVia).length,
    tracks = items.length - vias;
  return [tracks && tracks + (tracks === 1 ? ' track' : ' tracks'), vias && vias + (vias === 1 ? ' via' : ' vias')]
    .filter(Boolean)
    .join(' and ');
}
function listCopper(row) {
  const old = new Map([...scene.tracks, ...scene.vias].map((g) => [g.id, g]));
  const line = (name, items) => {
    if (items.length)
      row(name, describeCopper(items) + ' · ' + [...new Set(items.map((g) => g.net))].join(', ')).onclick = () => {
        setView(false);
        center(...(items[0].xy || items[0].points[0]));
      };
  };
  const saved = Object.entries(copper.changed);
  line('Removed', saved.filter(([, g]) => !g).map(([id]) => old.get(id)).filter(Boolean));
  line('Changed', saved.filter(([, g]) => g).map(([, g]) => g));
  line('Added', copper.added);
}

// What meets this item's net at a point: track ends, tracks passing through,
// curves, vias and pads. Without a layer, look on every layer.
function joints(pt, item, layer) {
  const out = [];
  for (const g of liveCopper().all) {
    if (g.id === item.id || g.net !== item.net) continue;
    if (isVia(g)) {
      if (same(g.xy, pt)) out.push({ kind: 'via', item: g });
    } else if (!layer || g.layer === layer) {
      if (same(g.points[0], pt) || same(g.points.at(-1), pt))
        out.push({ kind: g.points.length > 2 ? 'arc' : 'end', item: g });
      else if (g.points.length === 2 && interior(g.points, pt)) out.push({ kind: 'mid', item: g });
    }
  }
  for (const p of parts)
    for (const pad of p.pads)
      if (pad.net === item.net && (!layer || pad.through || p.layer === layer) && onPad(p, pad, ...pt))
        out.push({ kind: 'pad' });
  return out;
}
const newTrack = (g, points) => ({
  kind: 'segment', id: crypto.randomUUID(), net: g.net, layer: g.layer, width: g.width, points,
});
// Move a track sideways so its line passes through a point. A plain corner
// slides along the neighbouring track, which keeps every angle. At a pad, via
// or branch the end stays put and a 45 degree piece joins it to the moved track.
// Returns edits, a reason why not, or null when the point is out of reach.
function slideTrack(g, to) {
  const [A, B] = g.points,
    minus = (a, b) => [a[0] - b[0], a[1] - b[1]],
    dot = (a, b) => a[0] * b[0] + a[1] * b[1],
    cross = (a, b) => a[0] * b[1] - a[1] * b[0],
    unit = (a) => a.map((x) => x / Math.hypot(...a)),
    along = (p, d, k) => [mm(p[0] + d[0] * k), mm(p[1] + d[1] * k)];
  const u = unit(minus(B, A)),
    n = [-u[1], u[0]],
    off = dot(minus(to, A), n);
  if (Math.abs(off) < 1e-6) return { changes: [], adds: [] };
  for (const t of liveCopper().all)
    if (t.id !== g.id && t.net === g.net && (isVia(t) ? [t.xy] : t.layer === g.layer ? [t.points[0], t.points.at(-1)] : []).some((p) => interior(g.points, p)))
      return 'Another track or via joins the middle of this one. Move or delete that first.';
  const changes = [],
    adds = [],
    ends = [];
  for (const [E, F] of [[A, B], [B, A]]) {
    const at = joints(E, g, g.layer),
      side = at.length === 1 && at[0].kind === 'end' && !fixedCopper(at[0].item) ? at[0].item : null;
    let P = along(E, n, off);
    if (side) {
      const Q = same(side.points[0], E) ? side.points[1] : side.points[0],
        w = unit(minus(E, Q)),
        lean = cross(w, u);
      if (Math.abs(lean) > 0.05) {
        const t = cross(minus(P, Q), u) / lean;
        if (t < -1e-6) return null;
        P = along(Q, w, t);
        changes.push([side.id, same(P, Q) ? null : { ...plain(side), points: side.points.map((p) => (same(p, E) ? P : p)) }]);
        ends.push(P);
        continue;
      }
    }
    if (at.length) {
      P = along(P, unit(minus(F, E)), Math.abs(off));
      adds.push(newTrack(g, [E, P]));
    }
    ends.push(P);
  }
  if (dot(minus(ends[1], ends[0]), u) < 1e-6) return null;
  changes.push([g.id, { ...plain(g), points: ends }]);
  return { changes, adds };
}
// Move a via and redraw the tracks that end in it.
function moveVia(v, to) {
  if (same(v.xy, to)) return { changes: [], adds: [] };
  const at = joints(v.xy, v);
  if (at.some((j) => j.kind === 'pad')) return 'This via sits on a pad. Delete it instead.';
  if (at.some((j) => j.kind !== 'end' || fixedCopper(j.item)))
    return 'A curved, locked or passing track holds this via in place.';
  const changes = [[v.id, { ...plain(v), xy: to }]],
    adds = [];
  for (const { item } of at) {
    const far = same(item.points[0], v.xy) ? item.points[1] : item.points[0],
      path = bend(far, to, false);
    changes.push([item.id, path.length > 1 ? { ...plain(item), points: path.slice(0, 2) } : null]);
    if (path.length > 2) adds.push(newTrack(item, path.slice(1)));
  }
  return { changes, adds };
}
// Where a pad touches a straight track: the nearest point to the pad's middle.
function onTrack(p, pad, [a, b]) {
  const [x, y] = [p.x + pad.dx, p.y + pad.dy],
    d = [b[0] - a[0], b[1] - a[1]],
    t = Math.max(0, Math.min(1, ((x - a[0]) * d[0] + (y - a[1]) * d[1]) / (d[0] ** 2 + d[1] ** 2))),
    pt = [mm(a[0] + d[0] * t), mm(a[1] + d[1] * t)];
  return onPad(p, pad, ...pt) ? pt : null;
}
// The copper that has to follow a part: vias on its pads, and every track that
// reaches one of its pads or those vias. Each track lists its stops in order,
// the points that move with the part and the points that other copper holds.
function attached(moved) {
  const { all } = liveCopper(),
    list = [moved].flat(),
    pads = list.flatMap((p) => p.pads.filter((pad) => pad.net).map((pad) => ({ p, pad }))),
    nets = new Set(pads.map(({ pad }) => pad.net)),
    free = list.length > 1 ? enclosed(list, all.filter((g) => nets.has(g.net))) : new Set(),
    near = all.filter((g) => nets.has(g.net) && !free.has(g)),
    vias = near.filter(isVia),
    reaches = ({ p, pad }, g) => pad.net === g.net && (pad.through || p.layer === g.layer),
    under = (v) => pads.find(({ p, pad }) => pad.net === v.net && onPad(p, pad, ...v.xy)),
    onVia = vias.filter(under),
    riding = new Set(onVia.filter((v) => !fixedCopper(v))),
    tracks = [],
    // Copper that cannot be redrawn stays, and a new piece joins it to the pad.
    bridges = new Map(),
    bridge = (g, layer, width, pt) => bridges.set([g.net, layer, ...pt].join(), { g: { net: g.net, layer, width }, pt });
  for (const v of onVia)
    if (!riding.has(v)) {
      const joined = near.find((g) => !isVia(g) && [g.points[0], g.points.at(-1)].some((pt) => same(pt, v.xy)));
      bridge(v, under(v).p.layer, joined?.width || +$('width').value, v.xy);
    }
  for (const g of near) {
    if (isVia(g)) continue;
    const ends = [g.points[0], g.points.at(-1)],
      own = pads.filter((o) => reaches(o, g)),
      moves = (pt) => own.some(({ p, pad }) => onPad(p, pad, ...pt)) || [...riding].some((v) => v.net === g.net && same(v.xy, pt));
    if (g.points.length > 2 || fixedCopper(g)) {
      const held = ends.filter(moves);
      if (g.points.length === 2 && !held.length)
        for (const { p, pad } of own) {
          const pt = onTrack(p, pad, g.points);
          if (pt) held.push(pt);
        }
      for (const pt of held) bridge(g, g.layer, g.width, pt);
      continue;
    }
    const middle = [],
      stop = (pt, move) => {
        if (pt && !ends.some((e) => same(e, pt))) middle.push({ pt, move });
      };
    for (const { p, pad } of own) if (!ends.some((e) => onPad(p, pad, ...e))) stop(onTrack(p, pad, g.points), true);
    for (const v of riding) if (v.net === g.net && interior(g.points, v.xy)) stop(v.xy, true);
    if (!middle.length && !ends.some(moves)) continue;
    for (const o of near) {
      if (o === g || o.net !== g.net || riding.has(o)) continue;
      for (const pt of isVia(o) ? [o.xy] : o.layer === g.layer ? [o.points[0], o.points.at(-1)] : [])
        if (interior(g.points, pt) && !moves(pt)) stop(pt, false);
    }
    for (const q of parts)
      if (!list.includes(q))
        for (const pad of q.pads)
          if (pad.net === g.net && (pad.through || q.layer === g.layer) && !ends.some((e) => onPad(q, pad, ...e)))
            stop(onTrack(q, pad, g.points), false);
    const from = (s) => Math.hypot(s.pt[0] - ends[0][0], s.pt[1] - ends[0][1]);
    const stops = [
      { pt: ends[0], move: moves(ends[0]) },
      ...middle.sort((a, b) => from(a) - from(b)),
      { pt: ends[1], move: moves(ends[1]) },
    ];
    // Only the stops where a held stretch meets a moving one matter.
    tracks.push({ g, stops: stops.filter((s, i) => s.move !== stops[i - 1]?.move || s.move !== stops[i + 1]?.move) });
  }
  return { vias: [...riding], tracks, bridges: [...bridges.values()], free: [...free] };
}
// Copper that only joins pads of the moved parts. It keeps its shape and moves along.
function enclosed(list, near) {
  const ends = (g) => (isVia(g) ? [g.xy] : [g.points[0], g.points.at(-1)]),
    passes = (g, pt) => !isVia(g) && g.points.length === 2 && interior(g.points, pt),
    joined = (a, b) =>
      a.net === b.net &&
      (isVia(a) || isVia(b) || a.layer === b.layer) &&
      (ends(a).some((p) => passes(b, p) || ends(b).some((q) => same(p, q))) || ends(b).some((p) => passes(a, p))),
    onPart = (g, p) =>
      p.pads.some(
        (pad) =>
          pad.net === g.net &&
          (pad.through || isVia(g) || p.layer === g.layer) &&
          (ends(g).some((e) => onPad(p, pad, ...e)) || (!isVia(g) && g.points.length === 2 && onTrack(p, pad, g.points))),
      ),
    left = new Set(near),
    out = new Set();
  for (const start of near) {
    if (!left.delete(start)) continue;
    const run = [start];
    for (const g of run) for (const o of left) if (joined(g, o)) left.delete(o), run.push(o);
    const held = run.some((g) => fixedCopper(g) || (!isVia(g) && g.points.length > 2) || parts.some((p) => !list.includes(p) && onPart(g, p)));
    if (!held && run.some((g) => list.some((p) => onPart(g, p)))) run.forEach((g) => out.add(g));
  }
  return out;
}
// From a held point to a moved one, leaving along the old track where possible.
function follow(held, to, old) {
  const diagonal = bend(held, to, false),
    straight = bend(to, held, false).reverse(),
    turn = ([a, b]) => (b ? ((b[0] - a[0]) * (old[0] - a[0]) + (b[1] - a[1]) * (old[1] - a[1])) / Math.hypot(b[0] - a[0], b[1] - a[1]) : 0);
  return turn(straight) > turn(diagonal) ? straight : diagonal;
}
function redraw({ vias, tracks, bridges, free }, shift) {
  const still = (pt) => same(shift(pt), pt);
  const changes = vias.filter((v) => !still(v.xy)).map((v) => [v.id, { ...plain(v), xy: shift(v.xy) }]),
    adds = [];
  for (const g of free)
    changes.push([g.id, isVia(g) ? { ...plain(g), xy: shift(g.xy) } : { ...plain(g), points: g.points.map(shift) }]);
  for (const { g, stops } of tracks) {
    if (stops.every((s) => !s.move || still(s.pt))) continue;
    const pieces = stops.slice(1).flatMap((b, i) => {
      const a = stops[i];
      if (a.move === b.move) return [{ kept: !a.move, points: a.move ? [shift(a.pt), shift(b.pt)] : [a.pt, b.pt] }];
      const path = a.move ? follow(b.pt, shift(a.pt), a.pt).reverse() : follow(a.pt, shift(b.pt), b.pt);
      return path.slice(1).map((pt, k) => ({ points: [path[k], pt] }));
    });
    // The saved track keeps its identity in the stretch that did not move.
    const main = pieces.find((s) => s.kept) || pieces[0];
    changes.push([g.id, main ? { ...plain(g), points: main.points } : null]);
    for (const s of pieces) if (s !== main) adds.push(newTrack(g, s.points));
  }
  for (const { g, pt } of bridges) {
    const path = bend(pt, shift(pt), false);
    path.slice(1).forEach((q, k) => adds.push(newTrack(g, [path[k], q])));
  }
  return { changes, adds };
}
// Give a part a new pose and take its tracks along. `held` is what attached()
// found in the state `from`, before the part moved.
function movePart(p, set, from = { copper, routes }, held = attached(p)) {
  const old = { x: p.x, y: p.y, a: rad(p.angle_deg) };
  set();
  carryCopper(p, old, from, held);
}
function carryCopper(p, old, from, held) {
  const turn = rad(p.angle_deg) - old.a,
    cs = Math.round(Math.cos(turn)),
    sn = Math.round(Math.sin(turn));
  if (p.x === old.x && p.y === old.y && cs === 1) return applyCopper(from);
  const { changes, adds } = redraw(held, ([x, y]) => {
    const u = x - old.x,
      v = y - old.y;
    return [mm(p.x + cs * u - sn * v), mm(p.y + sn * u + cs * v)];
  });
  applyCopper(changes.length || adds.length ? withEdits(from, changes, adds) : from);
}
// The run of tracks and vias around an item, up to the next pad or branch.
function wholeRun(start) {
  const found = new Map([[start.id, start]]),
    queue = [start];
  while (queue.length) {
    const g = queue.pop();
    for (const pt of isVia(g) ? [g.xy] : [g.points[0], g.points.at(-1)]) {
      const at = joints(pt, g, isVia(g) ? undefined : g.layer);
      if (at.length > (isVia(g) ? 2 : 1) || at.some((j) => !j.item || j.kind === 'mid')) continue;
      for (const { item } of at)
        if (!found.has(item.id)) {
          found.set(item.id, item);
          queue.push(item);
        }
    }
  }
  return [...found.keys()];
}
function copperHit([x, y]) {
  const { all } = liveCopper();
  let best = Infinity,
    found = null;
  const test = (g, d, reach) => {
    if (d <= reach && d < best) {
      best = d;
      found = g;
    }
  };
  if (!hidden.has('Vias'))
    for (const v of all) if (isVia(v) && v.id) test(v, Math.hypot(x - v.xy[0], y - v.xy[1]), Math.max(v.size / 2, 5 / S));
  if (found) return found;
  const front = $('copper').value;
  for (const g of all) {
    if (isVia(g) || !g.id || hidden.has(g.layer)) continue;
    const reach = Math.max(g.width / 2, 5 / S);
    let d;
    if (g.points.length === 2) {
      const [[a, b], [p, q]] = g.points,
        t = Math.max(0, Math.min(1, ((x - a) * (p - a) + (y - b) * (q - b)) / ((p - a) ** 2 + (q - b) ** 2 || 1)));
      d = Math.hypot(x - a - (p - a) * t, y - b - (q - b) * t);
    } else {
      c.save();
      c.setTransform(1, 0, 0, 1, 0, 0);
      c.lineWidth = 2 * reach;
      d = c.isPointInStroke(g.path, x, y) ? reach / 2 : Infinity;
      c.restore();
    }
    // Where layers overlap, prefer the one chosen for routing.
    test(g, g.layer === front ? d : d + 1e-3, reach + 1e-3);
  }
  return found;
}
function pickCopper(ids, toggle = false) {
  chosen = null;
  group = new Set();
  highlight = '';
  if (!toggle) picked = new Set();
  for (const id of ids)
    if (toggle && picked.has(id)) picked.delete(id);
    else picked.add(id);
  inspect();
  renderList();
  paint();
}
function inspectCopper() {
  const items = pickedItems(),
    info = $('info'),
    tracks = items.filter((g) => !isVia(g)),
    layersOf = [...new Set(tracks.map((g) => g.layer))],
    one = items.length === 1 && items[0];
  const title = !one ? describeCopper(items) : isVia(one) ? 'Via' : one.points.length > 2 ? 'Curved track' : 'Track';
  info.append(
    el('span', layersOf.length === 1 ? layersOf[0] : layersOf.length ? layersOf.length + ' layers' : 'Through', 'side'),
    el('h2', title),
    el('small', [...new Set(items.map((g) => g.net || 'No net'))].join(', ')),
  );
  const line = (k, v) => {
    const d = el('div', '', 'kv');
    d.append(el('span', k), typeof v === 'string' ? el('b', v) : v);
    info.append(d);
  };
  const locked = items.some(fixedCopper);
  if (one && isVia(one)) line('Diameter / drill', one.size + ' / ' + one.drill + ' mm');
  if (tracks.length) {
    const straight = tracks.filter((g) => g.points.length === 2);
    const widths = [...new Set(tracks.map((g) => g.width))];
    if (locked || straight.length < tracks.length) line('Width', widths.join(', ') + ' mm');
    else {
      const box = document.createElement('select');
      box.id = 'trackWidth';
      box.setAttribute('aria-label', 'Width of the selected tracks');
      if (widths.length > 1) box.add(new Option('Mixed', ''));
      const known = [...$('width').options].map((o) => +o.value);
      for (const w of [...new Set([...known, ...widths])].sort((a, b) => a - b)) box.add(new Option(w + ' mm', w));
      box.value = widths.length > 1 ? '' : widths[0];
      box.disabled = busy;
      box.onchange = () => resizeTracks(+box.value);
      line('Width', box);
    }
    if (straight.length === tracks.length)
      line('Length', +tracks.reduce((n, g) => n + Math.hypot(g.points[1][0] - g.points[0][0], g.points[1][1] - g.points[0][1]), 0).toFixed(3) + ' mm');
  }
  line('Editing', locked ? 'Read only' : 'Movable');
  $('x').value = $('y').value = '';
  controls();
}
function resizeTracks(width) {
  const items = pickedItems().filter((g) => !isVia(g));
  if (!width || !items.length || items.some(fixedCopper)) return;
  commitEdit('Set ' + describeCopper(items) + ' to ' + width + ' mm', () =>
    applyCopper(withEdits({ copper, routes }, items.map((g) => [g.id, { ...g, width }]))),
  );
}
function deleteCopper() {
  const items = pickedItems();
  if (!items.length) return;
  if (items.some(fixedCopper)) return say('Locked or grouped copper cannot be deleted here.');
  commitEdit('Deleted ' + describeCopper(items) + ' on ' + [...new Set(items.map((g) => g.net || 'no net'))].join(', '), () => {
    applyCopper(withEdits({ copper, routes }, items.map((g) => [g.id, null])));
    picked = new Set();
  });
}
function startCopperDrag(g, e) {
  pickCopper([g.id], e.shiftKey);
  drag = { copper: g, x: e.offsetX, y: e.offsetY, id: e.pointerId, from: { copper, routes }, still: e.shiftKey };
  canvas.style.cursor = fixedCopper(g) ? 'not-allowed' : 'move';
}
function dragCopper(e) {
  const g = drag.copper;
  if (drag.still || Math.hypot(e.offsetX - drag.x, e.offsetY - drag.y) <= 3) return;
  const refuse = (why) => {
    drag.still = true;
    say(why);
  };
  if (fixedCopper(g)) return refuse('Locked or grouped copper stays in place.');
  if (g.points?.length > 2) return refuse('Curved tracks can be deleted but not moved.');
  // Always plan from the state before the drag.
  const shown = { copper, routes };
  applyCopper(drag.from);
  const to = snapGrid(world(e)),
    plan = isVia(g) ? moveVia(g, to) : slideTrack(g, to);
  if (typeof plan === 'string') return refuse(plan);
  applyCopper(plan ? withEdits(drag.from, plan.changes, plan.adds) : shown);
  drag.moved = copper !== drag.from.copper && (!plan || plan.changes.length > 0);
  paint();
}
function endCopperDrag(cancel) {
  const { copper: g, from, moved } = drag,
    after = { copper, routes };
  drag = null;
  applyCopper(from);
  canvas.style.cursor = 'crosshair';
  if (moved && !cancel) commitEdit('Moved ' + (isVia(g) ? 'via' : 'track') + ' on ' + g.net, () => applyCopper(after));
  else paint();
}
canvas.ondblclick = (e) => {
  if (!model || busy || sch || mode !== 'select' || e.shiftKey) return;
  const pt = world(e),
    g = !(hit(...pt) && !e.altKey) && copperHit(pt);
  if (e.ctrlKey || e.metaKey) return;
  if (g) pickCopper(wholeRun(g));
};
function drawPicked() {
  for (const g of pickedItems())
    if (isVia(g)) {
      circle(...g.xy, g.size / 2 + 2.5 / S, '#fff');
      circle(...g.xy, g.size / 2, palette.Vias);
      circle(...g.xy, g.drill / 2, '#141414');
    } else {
      const path = g.path || liveCopper().byId.get(g.id).path;
      const lay = (color, width) => {
        if (path) stroke({ path, width }, color);
        else pathLine(g.points, color, width);
      };
      lay('#fff', Math.max(g.width, 0.8 / S) + 5 / S);
      lay(palette[g.layer] || '#927ed3', g.width);
    }
}

// Copper that a drag brings too close to another net. KiCad decides on saving;
// this only warns while the part, track or via can still go elsewhere.
function clearanceOf() {
  const base = (model.rules?.net_settings?.classes || []).find((k) => k.name === 'Default');
  return Math.max(base?.clearance ?? 0.2, model.rules?.design?.min_clearance || 0);
}
function gap([a, b], [p, q]) {
  const near = ([x, y], [[u, v], [m, n]]) => {
    const dx = m - u,
      dy = n - v,
      t = Math.max(0, Math.min(1, ((x - u) * dx + (y - v) * dy) / (dx * dx + dy * dy || 1))),
      at = [u + dx * t, v + dy * t];
    return { d: Math.hypot(x - at[0], y - at[1]), at };
  };
  const cross = (o, m, n) => (m[0] - o[0]) * (n[1] - o[1]) - (m[1] - o[1]) * (n[0] - o[0]),
    [k, l, m, n] = [cross(a, b, p), cross(a, b, q), cross(p, q, a), cross(p, q, b)];
  if (k * l < 0 && m * n < 0) return { d: 0, at: [p[0] + ((q[0] - p[0]) * k) / (k - l), p[1] + ((q[1] - p[1]) * k) / (k - l)] };
  return [near(a, [p, q]), near(b, [p, q]), near(p, [a, b]), near(q, [a, b])].reduce((x, y) => (y.d < x.d ? y : x));
}
function conflicts(from) {
  const old = new Set(from.copper.added),
    moved = [
      ...Object.entries(copper.changed).filter(([id, g]) => g && from.copper.changed[id] !== g).map(([, g]) => g),
      ...copper.added.filter((g) => !old.has(g)),
    ];
  if (!moved.length) return [];
  const clear = clearanceOf(),
    own = new Set(moved.map((g) => g.id)),
    pairs = (g) => (isVia(g) ? [[g.xy, g.xy]] : g.points.slice(1).map((p, i) => [g.points[i], p])),
    wide = (g) => (isVia(g) ? g.size : g.width) / 2,
    out = [];
  for (const g of moved) {
    const reach = wide(g) + clear - 1e-4;
    for (const o of liveCopper().all) {
      if (own.has(o.id) || o.net === g.net || !(isVia(o) || isVia(g) || o.layer === g.layer)) continue;
      for (const s of pairs(g))
        for (const t of pairs(o)) {
          const hit = gap(s, t);
          if (hit.d < reach + wide(o)) out.push(hit.at);
        }
    }
    for (const p of parts)
      for (const pad of p.pads) {
        if ((pad.net && pad.net === g.net) || !(pad.through || isVia(g) || p.layer === g.layer)) continue;
        const mid = [p.x + pad.dx, p.y + pad.dy];
        for (const [a, b] of pairs(g)) {
          const t = Math.max(0, Math.min(1, ((mid[0] - a[0]) * (b[0] - a[0]) + (mid[1] - a[1]) * (b[1] - a[1])) /
            ((b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2 || 1)));
          const at = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
          if (onPad(p, pad, ...at, reach)) out.push(at);
        }
      }
  }
  return out;
}
let warned = false;
function drawConflicts() {
  const from = !sch && (drag?.follow?.from || (drag?.copper && drag.from)),
    found = from ? conflicts(from) : [];
  for (const [x, y] of found.slice(0, 200)) {
    c.strokeStyle = '#ff4d4d';
    c.lineWidth = 2;
    c.beginPath();
    c.arc(X + x * S, Y + y * S, 9, 0, Math.PI * 2);
    c.stroke();
  }
  if (found.length) say('Closer than ' + clearanceOf() + ' mm to other copper');
  else if (warned) $('hint').textContent = '';
  warned = found.length > 0;
}
