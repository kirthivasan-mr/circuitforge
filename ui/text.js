'use strict';
// Text on the schematic. Positions, directions and alignment come from the
// saved sheet, as KiCad draws them. A name or value that would cover other text
// or another part is shown at the nearest clear place beside its own part.
const TEXT_WIDTH = 0.56; // Consolas advance per unit of text size.
const lengthOf = (text) => [...text].filter((ch) => ch !== '\u0305').length;
const overbar = (text) => text.replaceAll(/~\{([^}]*)\}/g, (_, t) => [...t].map((ch) => ch + '\u0305').join(''));
const turned = ([x, y], angle) => {
  const a = rad(angle);
  return [x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a)];
};
const crosses = (a, b, slack = 0.05) =>
  a[0] < b[2] - slack && b[0] < a[2] - slack && a[1] < b[3] - slack && b[1] < a[3] - slack;
const around = (points) => [
  Math.min(...points.map((p) => p[0])),
  Math.min(...points.map((p) => p[1])),
  Math.max(...points.map((p) => p[0])),
  Math.max(...points.map((p) => p[1])),
];
// One line of text. `place` turns a point relative to the anchor into the sheet.
function textItem(text, at, { h = 0, v = 0, angle = 0, size = 1.27, color, place = (q) => q, pin }) {
  const w = lengthOf(text) * TEXT_WIDTH * size,
    x = h < 0 ? -w : h > 0 ? 0 : -w / 2,
    y = v < 0 ? -size : v > 0 ? 0 : -size / 2;
  const corner = (p) => {
    const [dx, dy] = place(turned(p, angle));
    return [at[0] + dx, at[1] + dy];
  };
  const box = around([corner([x, y]), corner([x + w, y + size])]);
  const [ux, uy] = place(turned([1, 0], angle));
  return { text, size, color, box, vertical: Math.abs(uy) > Math.abs(ux), pin };
}
const aligned = (list = []) => ({
  h: list.includes('left') ? 1 : list.includes('right') ? -1 : 0,
  v: list.includes('top') ? 1 : list.includes('bottom') ? -1 : 0,
});
function noteText(n) {
  // Titles of blocks are larger than other text.
  const color = n.kind !== 'text' ? '#9cd6fa' : n.size > 1.9 ? '#7fa8ff' : '#a9b9cf',
    size = n.size > 0 ? n.size : 1.27,
    angle = norm(n.angle || 0);
  if (n.kind === 'sheet') return [textItem(n.text, [n.xy[0], n.xy[1] - 0.6], { h: 1, v: -1, size: 1.65, color: '#adcfff' })];
  if (n.kind === 'text') {
    const lines = n.text.split(/\\n|\n/),
      { h, v } = aligned(n.justify);
    return lines.map((line, i) => {
      const row = v > 0 ? i : v < 0 ? i - lines.length + 1 : i - (lines.length - 1) / 2,
        [dx, dy] = turned([0, row * size * 1.6], angle);
      return textItem(line.slice(0, 200), [n.xy[0] + dx, n.xy[1] + dy], { h, v, angle, size, color });
    });
  }
  // Labels start at their anchor and run away from it: 0 right, 90 up, 180
  // left, 270 down. Vertical ones read upwards. Ports run into their sheet.
  const way = n.kind === 'port' ? norm(angle + 180) : angle,
    vertical = way === 90 || way === 270,
    back = way === 180 || way === 270,
    framed = n.kind !== 'label',
    gap = framed ? 0.9 : 0,
    [dx, dy] = turned([gap, 0], way),
    lift = framed ? 0 : -0.3;
  return [
    {
      ...textItem(overbar(n.text), [n.xy[0] + dx + (vertical ? lift : 0), n.xy[1] + dy + (vertical ? 0 : lift)], {
        h: back ? -1 : 1,
        v: framed ? 0 : -1,
        angle: vertical ? 90 : 0,
        size,
        color,
      }),
      frame: framed && n.kind !== 'port' ? { at: n.xy, way } : undefined,
    },
  ];
}
function pinText(p, def) {
  if (!def || def.power || p.ref.startsWith('#')) return [];
  const out = [],
    seen = new Set(),
    offset = def.pin_name_offset ?? 0.508;
  for (const k of pinsOf(p, def)) {
    if (k.hidden || !k.length || seen.has(k.xy + '|' + k.end)) continue;
    seen.add(k.xy + '|' + k.end);
    const ux = Math.sign(mm(k.end[0] - k.xy[0])),
      uy = Math.sign(mm(k.end[1] - k.xy[1])),
      vertical = uy !== 0,
      angle = vertical ? 90 : 0,
      // Towards the body, as the reader sees the text run.
      h = vertical ? -uy : ux,
      mid = [(k.xy[0] + k.end[0]) / 2, (k.xy[1] + k.end[1]) / 2],
      beside = (by) => (vertical ? [mid[0] + by, mid[1]] : [mid[0], mid[1] + by]);
    if (def.show_pin_numbers !== false)
      out.push(textItem(k.number, beside(-0.2), { v: -1, angle, size: 0.82, color: '#a4bdda', pin: true }));
    if (def.show_pin_names === false || !k.name || k.name === '~') continue;
    const name = overbar(k.name),
      look = { angle, size: 0.85, color: '#d5dfec', pin: true };
    if (offset > 0) {
      const d = Math.max(offset, 0.45);
      out.push(textItem(name, [k.end[0] + ux * d, k.end[1] + uy * d], { ...look, h }));
    } else out.push(textItem(name, beside(0.2), { ...look, v: 1 }));
  }
  return out;
}
// Body and pins of a symbol on the sheet, and the sides its pins leave from.
function symbolShape(p, def) {
  const art = [];
  for (const g of def?.art || []) {
    if (g.unit && g.unit !== p.unit) continue;
    const r = g.radius || 0;
    for (const pt of g.points) {
      const [x, y] = local(p, pt);
      art.push([x - r, y - r], [x + r, y + r]);
    }
  }
  const pins = pinsOf(p, def).filter((k) => !k.hidden),
    ends = pins.map((k) => k.xy);
  if (!art.length) art.push(...(ends.length ? ends : [[p.xy[0] - 2, p.xy[1] - 2], [p.xy[0] + 2, p.xy[1] + 2]]));
  const body = around(art),
    sides = [[], [], [], []];
  for (const q of ends) {
    const out = [body[0] - q[0], q[0] - body[2], body[1] - q[1], q[1] - body[3]],
      far = Math.max(...out);
    if (far > 0) sides[out.lastIndexOf(far)].push(q);
  }
  return { body, sides, lines: pins.map((k) => around([k.xy, k.end])) };
}
// The same places core/src/board/schematic.rs writes for new and turned symbols.
function fieldSpots({ body: [x0, y0, x1, y1], sides }) {
  const gap = 1.27,
    line = 1.778,
    free = sides.map((s) => !s.length),
    cx = Math.round((x0 + x1) / 2 / gap) * gap,
    cy = Math.round((y0 + y1) / 2 / gap) * gap,
    above = [[cx, y0 - gap - line], [cx, y0 - gap]],
    below = [[cx, y1 + gap], [cx, y1 + gap + line]],
    right = [[x1 + gap, cy - line / 2], [x1 + gap, cy + line / 2]],
    left = [[x0 - gap, cy - line / 2], [x0 - gap, cy + line / 2]];
  if (free[2] && free[3]) return { at: [above[1], below[0]], h: 0 };
  if (free[2]) return { at: above, h: 0 };
  if (free[3]) return { at: below, h: 0 };
  if (free[1]) return { at: right, h: 1 };
  if (free[0]) return { at: left, h: -1 };
  const x = Math.max(...sides[2].map((q) => q[0])) + gap;
  return { at: [[x, y0 - gap - line], [x, y0 - gap]], h: 1 };
}
const FIELD_LOOK = { Reference: { size: 1.4, color: '#e5f2ff' }, Value: { size: 1.25, color: '#8bb5df' } };
// The first choice for each visible name, value and other field of a symbol.
function fieldText(p, def, shape) {
  const power = def?.power || p.ref.startsWith('#'),
    textOf = (name, saved) =>
      name === 'Reference' ? p.ref : name === 'Value' ? p.value : (p.properties?.[name] ?? saved);
  if (p.fields && p.home && p.home.angle === p.angle) {
    const by = [p.xy[0] - p.home.xy[0], p.xy[1] - p.home.xy[1]],
      place = ([x, y]) => {
        const q = local({ ...p, xy: [0, 0] }, [x, -y]);
        return q;
      };
    return p.fields.map((f) =>
      textItem(textOf(f.name, f.text) || '', [f.xy[0] + by[0], f.xy[1] + by[1]], {
        ...aligned(f.justify),
        angle: f.angle,
        place,
        color: FIELD_LOOK[f.name]?.color || '#a9b9cf',
        size: FIELD_LOOK[f.name] ? Math.min(Math.max(f.size, 1), 1.4) : f.size,
      }),
    );
  }
  if (power) return [textItem(p.value, local(p, def?.value_position || [0, 3.81]), FIELD_LOOK.Value)];
  const spots = fieldSpots(shape);
  return ['Reference', 'Value']
    .map((name, i) => textItem(textOf(name) || '', spots.at[i], { ...FIELD_LOOK[name], h: spots.h }))
    .filter((t) => t.text);
}
// Other places for the same lines: each side of the part, near ones first.
function otherSpots(items, { body: [x0, y0, x1, y1], sides }) {
  const line = 1.778,
    out = [],
    cx = (x0 + x1) / 2,
    cy = (y0 + y1) / 2,
    reach = (side, axis) => sides[side].map((q) => q[axis]),
    rows = items.length;
  for (let step = 0; step < 6; step++) {
    const d = 0.9 + step * line,
      stack = (x, y, h) =>
        out.push(
          items.map((t, i) => textItem(t.text, [x, y + i * line], { size: t.size, color: t.color, h })),
        );
    const up = y0 - d - (rows - 1) * line,
      down = y1 + d,
      mid = cy - ((rows - 1) * line) / 2;
    stack(cx, up, 0);
    stack(cx, down, 0);
    stack(x1 + d, mid, 1);
    stack(x0 - d, mid, -1);
    // Beside pins that leave upwards or downwards.
    for (const [side, y] of [[2, up], [3, down]])
      if (sides[side].length) {
        stack(Math.max(...reach(side, 0)) + d, y, 1);
        stack(Math.min(...reach(side, 0)) - d, y, -1);
      }
    // And above or below pins that leave sideways.
    for (const [side, x, h] of [[1, x1 + d, 1], [0, x0 - d, -1]])
      if (sides[side].length) {
        stack(x, Math.min(...reach(side, 1)) - d - (rows - 1) * line, h);
        stack(x, Math.max(...reach(side, 1)) + d, h);
      }
  }
  return out;
}
/** All text of a sheet, placed so that no line covers another one or a part. */
function sheetText({ symbols, wires = [], notes = [] }, defOf = defFor) {
  const fixed = notes.flatMap((n) => (n.text && n.kind !== 'junction' && n.kind !== 'no_connect' ? noteText(n) : []));
  const shapes = symbols.map((p) => {
    const def = defOf(p),
      shape = symbolShape(p, def);
    fixed.push(...pinText(p, def));
    return { p, def, ...shape };
  });
  const lines = wires.flatMap((w) => w.points.slice(1).map((q, i) => around([w.points[i], q])));
  for (const l of lines) for (const i of [0, 1]) if (l[i] === l[i + 2]) (l[i] -= 0.1), (l[i + 2] += 0.1);
  const placed = [],
    frames = notes.filter((n) => n.kind === 'sheet').map((n) => [...n.xy, n.xy[0] + n.size[0], n.xy[1] + n.size[1]]);
  // ponytail: compares every text with every box; use a grid if large sheets get slow.
  const cost = (items, own, saved) => {
    let n = 0;
    for (const { box } of items) {
      for (const t of fixed) if (crosses(box, t.box)) n += 100;
      for (const t of placed) if (crosses(box, t.box)) n += 100;
      for (const f of frames) if (crosses(box, f)) n += 100;
      for (const s of shapes) {
        // KiCad libraries may put a name inside its own body on purpose.
        if (s === own && saved) continue;
        if (crosses(box, s.body)) n += 100;
        for (const l of s.lines) if (crosses(box, [l[0] - 0.1, l[1] - 0.1, l[2] + 0.1, l[3] + 0.1])) n += 50;
      }
      for (const l of lines) if (crosses(box, l)) n += 1;
    }
    for (let i = 1; i < items.length; i++) for (let j = 0; j < i; j++) if (crosses(items[i].box, items[j].box)) n += 100;
    return n;
  };
  for (const s of shapes) {
    let best = fieldText(s.p, s.def, s),
      least = cost(best, s, true);
    if (least >= 50)
      for (const items of otherSpots(best, s)) {
        const n = cost(items, s, false);
        if (n < least) (best = items), (least = n);
        if (!n) break;
      }
    placed.push(...best.map((t) => ({ ...t, owner: s.p.ref })));
  }
  return [...fixed, ...placed];
}
function drawText(items) {
  c.save();
  c.textAlign = 'center';
  c.textBaseline = 'middle';
  for (const t of items) {
    if (t.frame) labelFrame(t);
    if (t.size * S < 3.2 || (t.pin && S <= 7)) continue;
    c.font = '500 ' + t.size + 'px Consolas,monospace';
    c.fillStyle = t.color;
    const x = (t.box[0] + t.box[2]) / 2,
      y = (t.box[1] + t.box[3]) / 2;
    if (!t.vertical) {
      c.fillText(t.text, x, y);
      continue;
    }
    c.save();
    c.translate(x, y);
    c.rotate(-Math.PI / 2);
    c.fillText(t.text, 0, 0);
    c.restore();
  }
  c.restore();
}
// Global and hierarchical labels have an outline with its point on the wire.
function labelFrame({ box, frame: { at, way }, color }) {
  const long = (way === 0 || way === 180 ? box[2] - box[0] : box[3] - box[1]) + 1.3,
    half = (way === 0 || way === 180 ? box[3] - box[1] : box[2] - box[0]) / 2 + 0.25;
  pathLine(
    [[0, 0], [0.6, -half], [long, -half], [long, half], [0.6, half], [0, 0]].map((q) => {
      const [x, y] = turned(q, way);
      return [at[0] + x, at[1] + y];
    }),
    color,
    0.14,
  );
}
