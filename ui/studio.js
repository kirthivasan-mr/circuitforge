'use strict';
// PCB and sheet edits share one undo record per gesture or assistant turn.
let generated = null,
  starter = null;
let sch = false,
  docs = [],
  sheet,
  symbol,
  wire,
  routes = [],
  pcbBounds,
  placing,
  line,
  pointer,
  baseline,
  pinTypes = {}; // Unsaved electrical types by symbol name and pin number.
const nm = (n) => Math.round(n * 1e6),
  toNM = (pt) => pt.map(nm);
const norm = (a) => ((a % 360) + 360) % 360;
const same = (a, b) => a.every((x, i) => nm(x) === nm(b[i]));
const byRef = (a, b) => a.ref.localeCompare(b.ref, 'en', { numeric: true });
const defFor = (p) => sheet.defs.get(p.lib);
const pinType = (lib, k) => pinTypes[lib]?.[k.number] || k.electrical_type;
function initStudio(file, keep) {
  generated = starter = null;
  sch = false;
  symbol = wire = null;
  routes = [];
  copper = noCopper();
  pours = noPours();
  pourPick = null;
  picked = new Set();
  group = new Set();
  pinTypes = {};
  pointer = null;
  docs = model.schematics
    .map(({ file, root, contents: d }) => ({
      file,
      root,
      defs: new Map([...model.library, ...d.defs].map((d) => [d.lib, d])),
      symbols: d.symbols.map((p) => ({ ...p, angle: norm(p.angle), home: { xy: p.xy, angle: norm(p.angle) } })),
      wires: d.wires,
      notes: d.annotations,
      paper: d.paper,
    }))
    .sort((a, b) => Number(b.root) - Number(a.root));
  sheet = docs[0];
  $('sheet').replaceChildren(...docs.map((d, i) => new Option(d.file, i)));
  for (const p of parts) for (const pad of p.pads) pad.oa = pad.angle;
  baseline = snapshot();
  cancelTool();
  viewChrome();
  // A reload keeps the conversation. Its edits are part of the saved files or undone.
  if (!keep || following) resetChat();
}
function snapshot() {
  return {
    layout: !!generated,
    pcb: edits().map((p) => [p.id, p.x, p.y, p.turns]),
    routes: [...routes],
    copper,
    pours,
    pinTypes,
    docs: docs.map((d) => ({
      symbols: d.symbols.map((p) => ({ ...p })),
      wires: [...d.wires],
      notes: [...d.notes],
    })),
  };
}
function pose(p) {
  p.angle_deg = p.turns ? norm(p.oa + p.turns * 90) : p.oa;
  const a = rad(p.angle_deg);
  for (const pad of p.pads) {
    const [x, y] = pad.xy || [0, 0];
    pad.dx = x * Math.cos(a) - y * Math.sin(a);
    pad.dy = x * Math.sin(a) + y * Math.cos(a);
    pad.angle = pad.oa + p.turns * 90;
  }
}
function restore(state) {
  if (!!generated !== state.layout) useLayout(state.layout ? starter : null);
  for (const p of edits()) {
    p.x = p.ox;
    p.y = p.oy;
    p.turns = 0;
    pose(p);
  }
  for (const [id, x, y, t] of state.pcb) {
    const p = parts.find((p) => p.id === id);
    p.x = x;
    p.y = y;
    p.turns = t;
    pose(p);
  }
  // Drafts saved by older versions have no copper edits or route IDs.
  routes = state.routes.map((r) => (r.id ? r : { ...r, id: crypto.randomUUID() }));
  copper = state.copper || noCopper();
  pours = state.pours || noPours();
  pinTypes = state.pinTypes || {};
  picked = new Set(pickedItems().map((g) => g.id));
  docs.forEach((d, i) => {
    d.symbols = state.docs[i].symbols.map((p) => ({ ...p }));
    d.wires = [...state.docs[i].wires];
    d.notes = [...state.docs[i].notes];
  });
  symbol = sheet?.symbols.find((p) => p.id === symbol?.id);
  wire = null;
}
function sheetChanges() {
  if (!baseline) return [];
  return docs.flatMap((d, i) => {
    const base = baseline.docs[i],
      old = new Map(base.symbols.map((p) => [p.id, p]));
    const existing = new Set([...d.symbols, ...d.wires, ...d.notes].map((p) => p.id));
    const joints = base.notes.filter((n) => n.kind === 'junction' && n.id);
    const remove = [...base.symbols, ...base.wires, ...joints].filter((p) => !existing.has(p.id)).map((p) => p.id);
    const symbols = d.symbols
      .filter((p) => {
        const o = old.get(p.id);
        return !o || !same(o.xy, p.xy) || o.angle !== p.angle || o.value !== p.value || o.footprint !== p.footprint || JSON.stringify(o.properties) !== JSON.stringify(p.properties);
      })
      .map((p) => ({
        id: p.fresh ? null : p.id,
        lib: p.lib,
        reference: p.ref,
        xy: toNM(p.xy),
        angle: p.angle,
        value: p.value,
        properties: p.properties,
        footprint: (p.fresh ? p.packageSelected : p.footprint !== old.get(p.id)?.footprint) ? p.footprint : undefined,
        any_package: p.anyPackage || undefined,
        symbol_unit: p.fresh ? p.unit : undefined,
        alternates: p.fresh ? p.alternates : undefined,
      }));
    // New wires go to the Rust planner as paths: it splits saved wires and
    // adds junctions on staging, the same way it does for cf_draft.
    const paths = d.wires.filter((w) => w.fresh).map((w) => w.points.map(toNM));
    const pin_types = Object.entries(pinTypes).flatMap(([lib, types]) => {
      const part = d.symbols.find((p) => p.lib === lib);
      return !part ? [] : Object.entries(types)
        .filter(([number, type]) => d.defs.get(lib)?.pins.some((k) => k.number === number && k.electrical_type !== type))
        .map(([number, type]) => ({ pin: part.ref + '.' + number, type }));
    });
    return symbols.length || paths.length || remove.length || pin_types.length
      ? [{ file: d.file, symbols, paths, remove, pin_types }]
      : [];
  });
}
function pendingCount() {
  return (
    Number(!!generated) +
    edits().length +
    routes.length +
    copperCount() +
    pourCount() +
    sheetChanges().reduce((n, d) => n + d.symbols.length + d.paths.length + d.remove.length + d.pin_types.length, 0)
  );
}
function routeData(g) {
  return {
    points: g.points.map(toNM),
    net: g.net,
    layer: g.layer,
    width_nm: nm(g.width),
    vias: (g.vias || []).map((v) => ({ point: v.point, size_nm: nm(v.size), drill_nm: nm(v.drill), to: v.to })),
  };
}
const otherSide = (layer) => (layer === 'F.Cu' ? 'B.Cu' : 'F.Cu');
// A route as runs of points on one layer, split where its vias switch side.
// A route that ends in a via has a last run of one point.
function legs(r) {
  const out = [];
  let from = 0,
    layer = r.layer;
  for (const { point, to } of r.vias || []) {
    out.push({ layer, points: r.points.slice(from, point + 1) });
    from = point;
    layer = to || otherSide(layer);
  }
  return [...out, { layer, points: r.points.slice(from) }];
}
function makeDraft() {
  const revision = model.revision,
    pour = pourData(),
    tracks = copperCount() ? copperData() : {};
  return {
    revision,
    layout: generated?.digest,
    moves: edits().map((p) => ({ revision, id: p.id, x_nm: nm(p.x), y_nm: nm(p.y), turns: p.turns, tracks: 'keep' })),
    routes: routes.map(routeData),
    copper:
      copperCount() || pour.edits.length || pour.remove.length
        ? { ...tracks, remove: [...(tracks.remove || []), ...pour.remove], zones: pour.edits }
        : undefined,
    zones: pour.zones,
    sheets: sheetChanges(),
  };
}
function listChanges(row) {
  if (preview?.copper) row('Proposal', scene.tracks.length + ' total segments, ' + scene.vias.length + ' vias. Review Design checks.');
  else if (generated) row('Layout', parts.length + ' KiCad library footprints from the saved netlist');
  if (copperCount()) listCopper(row);
  if (pourCount()) listPours(row);
  for (const r of routes)
    row(r.net, r.layer + ' · ' + r.width + ' mm · ' + (r.points.length - 1) + ' segments' +
      (r.vias?.length ? ' · ' + r.vias.length + (r.vias.length === 1 ? ' via' : ' vias') : '')).onclick = () => {
      setView(false);
      center(...r.points[0]);
    };
  for (const d of sheetChanges()) {
    const jump = () =>
      setView(
        true,
        docs.find((s) => s.file === d.file),
      );
    for (const p of d.symbols)
      row(
        p.reference,
        (p.id ? 'Edit ' : 'Place ') +
          p.value +
          ' · ' +
          p.xy.map((n) => n / 1e6).join(', ') +
          ' mm · ' +
          p.angle +
          '°',
      ).onclick = jump;
    for (const t of d.pin_types) row(t.pin, 'Pin type ' + pinTypeName(t.type)).onclick = jump;
    if (d.paths.length || d.remove.length) {
      const joints = junctionsFor(docs.find((x) => x.file === d.file) || sheet).length;
      row(
        d.file,
        d.paths.length +
          ' wire segments added · ' +
          d.remove.length +
          ' items removed' +
          (joints ? ' · ' + joints + ' junctions' : ''),
      ).onclick = jump;
    }
  }
}
function commitEdit(label, fn, assistant = false) {
  if (preview?.copper) return say('Discard or reject the proposal before editing.');
  if (following) return say('The agent is working. You can edit when it stops.');
  if ((busy && !assistant) || drag) return;
  const from = snapshot();
  exportedTo = null;
  try {
    fn();
    if (generated && sheetChanges().length) throw Error('Undo Create layout before editing the schematic.');
  } catch (e) {
    restore(from);
    renderList();
    inspect();
    paint();
    throw e;
  }
  const to = snapshot();
  if (JSON.stringify(from) === JSON.stringify(to)) return;
  past.push({ from, to, label });
  if (past.length > 100) past.shift();
  future = [];
  renderList();
  invalidate();
  log(label);
}
function replayDraft(src, dest, key) {
  if (busy || drag || !src.length) return;
  cancelTool();
  const op = src.pop();
  dest.push(op);
  exportedTo = null;
  restore(op[key]);
  renderList();
  invalidate();
  log((key === 'to' ? 'Redid ' : 'Undid ') + op.label);
}
// Crash recovery. The server keeps one draft per project beside its
// transactions, stamped with the revision it was made on. A draft for another
// revision is never merged: the user discards it or keeps it untouched.
let recovering = true,
  saveTimer = null,
  exportedTo = null;
function autosave() {
  if (recovering || following || preview?.agent || preview?.copper) return;
  clearTimeout(saveTimer);
  saveTimer = setTimeout(saveNow, 600);
}
// Undo steps kept with the draft: each state once, newest first, while they fit.
const HISTORY_BYTES = 4e6;
function savedHistory() {
  const states = [],
    labels = [];
  let size = 0;
  for (const op of [...past].reverse()) {
    size += JSON.stringify(op.from).length;
    if (size > HISTORY_BYTES) break;
    states.unshift(op.from);
    labels.unshift(op.label);
  }
  return { states, labels };
}
async function saveNow() {
  saveTimer = null;
  if (recovering || following || !model) return;
  try {
    if (!pendingCount()) return await api('draft_discard');
    const defs = docs.map((d) =>
      [...new Set(d.symbols.filter((p) => p.fresh).map((p) => p.lib))].map((l) => d.defs.get(l)).filter(Boolean),
    );
    // Cached canvas paths (Path2D and _-prefixed pad caches) are rebuilt on
    // demand, so they are never saved.
    const draft = JSON.parse(
      JSON.stringify(
        {
          state: snapshot(),
          starter: generated ? starter : null,
          defs,
          labels: past.map((op) => op.label),
          history: savedHistory(),
          exported: exportedTo,
        },
        (k, v) => (v instanceof Path2D || k.startsWith('_') ? undefined : v),
      ),
    );
    await api('draft_save', { revision: model.revision, draft });
  } catch (e) {
    log('Draft not saved: ' + e.message);
  }
}
async function offerRecovery() {
  recovering = true;
  let saved;
  try {
    saved = await api('draft_load');
  } catch (e) {
    return say('A saved draft could not be read and was left on disk: ' + e.message);
  }
  if (!saved.found) {
    recovering = false;
    return;
  }
  const d = saved.draft,
    n = d.labels?.length || 0,
    when = new Date(saved.saved_ms).toLocaleString(),
    what = 'an unsaved draft from ' + when + ' (' + n + (n === 1 ? ' edit' : ' edits') + ')';
  if (saved.stale) {
    if (confirm('This project changed after ' + what + ' was made, so it cannot be restored here. Discard it? Cancel keeps it on disk and pauses autosave.')) {
      await api('draft_discard');
      recovering = false;
      log('Discarded the outdated draft');
    } else log('Kept the outdated draft on disk. Edits are not saved automatically until it is discarded.');
    return;
  }
  const note = d.exported ? ' These edits were already exported to ' + d.exported + '.' : '';
  if (!confirm('Restore ' + what + '?' + note + ' Cancel discards it.')) {
    await api('draft_discard');
    recovering = false;
    return log('Discarded saved draft');
  }
  const from = snapshot();
  try {
    if (d.state.docs.length !== docs.length) throw Error('sheet count changed');
    docs.forEach((doc, i) => (d.defs?.[i] || []).forEach((def) => doc.defs.has(def.lib) || doc.defs.set(def.lib, def)));
    if (d.starter) starter = d.starter;
    restore(d.state);
    // Restored pours have to be seen. The layer is hidden in a new window.
    for (const g of [...pours.added, ...Object.values(pours.changed)].filter(Boolean)) showPours(g.layer);
  } catch (e) {
    restore(from);
    renderList();
    invalidate();
    return say('The saved draft does not match this project and was left on disk: ' + e.message);
  }
  const { states = [], labels = [] } = d.history || {},
    steps = [...states, snapshot()];
  past = labels.map((label, i) => ({ label, from: steps[i], to: steps[i + 1] }));
  // Steps that were not kept can still be undone together.
  if (past.length < n || !past.length)
    past.unshift({ from, to: steps[0], label: 'Restored draft (' + n + (n === 1 ? ' edit)' : ' edits)') });
  future = [];
  exportedTo = d.exported || null;
  recovering = false;
  renderList();
  invalidate();
  log('Restored ' + what);
}
function clearDraft() {
  cancelTool();
  restore(baseline);
  past = [];
  future = [];
  renderList();
  invalidate();
}
function viewChrome() {
  $('pcb').classList.toggle('on', !sch);
  $('schematic').classList.toggle('on', sch);
  $('sheetbar').hidden = !sch;
  $('nets').hidden = document.querySelector('.layers').hidden = $('traceSettings').hidden = sch;
  $('routeLabel').textContent = sch ? 'Wire' : 'Route';
  $('components').textContent = sch ? 'Symbols' : 'Components';
  $('components').classList.toggle('active', sch || listMode === 'components');
  $('group').textContent = sch ? 'Sheet symbols' : listMode === 'components' ? 'Footprints' : 'Nets';
  $('filter').value = '';
  $('filter').placeholder = sch
    ? 'Find symbol'
    : listMode === 'nets'
      ? 'Find net'
      : 'Find reference or value';
  $('valueField').hidden = !sch;
  $('snap').disabled = sch;
  if (sch) {
    $('snap').dataset.prev = $('snap').value;
    $('snap').add(new Option('1.27 mm', '1.27'));
    $('snap').value = '1.27';
  } else if ($('snap').lastChild.value === '1.27') {
    $('snap').lastChild.remove();
    $('snap').value = $('snap').dataset.prev;
  }
}
function setView(on, target = sheet) {
  close3d();
  if (!model || drag) return;
  if (on && generated)
    return say('Undo Create layout before editing this sheet, or save the routed PCB.');
  if (on && !target) return say('No schematic found. Choose Open project → New circuit.');
  cancelTool();
  highlight = '';
  pourPick = null;
  picked = new Set();
  group = new Set();
  if (sch !== on) {
    sch = on;
    viewChrome();
  }
  if (on) {
    sheet = target;
    $('sheet').value = docs.indexOf(sheet);
    symbol = sheet.symbols.find((p) => p.ref === chosen?.ref) || sheet.symbols[0];
    wire = null;
    const pts = [
      ...sheet.symbols.map((p) => p.xy),
      ...sheet.wires.flatMap((w) => w.points),
      ...sheet.notes.map((n) => n.xy),
    ];
    const extent = (k) => {
      const ns = pts.map((p) => p[k]);
      return [Math.min(...ns), Math.max(...ns)];
    };
    const [x, x2] = extent(0),
      [y, y2] = extent(1);
    bounds = pts.length
      ? { cx: (x + x2) / 2, cy: (y + y2) / 2, w: Math.max(55, x2 - x + 24), h: Math.max(45, y2 - y + 24) }
      : { cx: 114.3, cy: 76.2, w: 124, h: 82 };
  } else bounds = pcbBounds;
  fit();
  renderList();
  inspect();
  paint();
  saveView();
}
// The next start shows the same project and sheet again.
let savedView = '';
function saveView() {
  if (!model || following) return;
  const view = sch ? sheet.file : null,
    key = model.path + '|' + view;
  if (key === savedView) return;
  savedView = key;
  api('view', { sheet: view }).catch(() => (savedView = ''));
}
$('pcb').onclick = () => setView(false);
$('schematic').onclick = () => setView(true);
$('sheet').onchange = () => setView(true, docs[+$('sheet').value]);
function studioControls() {
  for (const id of ['library', 'route', 'pcb', 'schematic', 'sheet', 'chat', 'submit'])
    $(id).disabled = busy || !model;
  $('generate').hidden =
    sch ||
    !!generated ||
    !model ||
    model.footprints.length > 0 ||
    !sheet?.symbols.length;
  $('generate').disabled = busy;
  $('syncBoard').hidden = !sch || !parts.length || !!generated;
  $('syncBoard').disabled = busy || following || !!routes.length || !!edits().length || !!copperCount() || !!pourCount();
  if (model)
    $('size').textContent = sch
      ? sheet.symbols.length +
        ' symbols   ·   ' +
        sheet.wires.filter((w) => w.kind === 'wire').length +
        ' wire segments   ·   ' +
        docs.length +
        (docs.length===1?' sheet':' sheets')
      : (model.edge_bbox_size_nm || []).map((n) => mm(n / 1e6)).join(' × ') +
        ' mm   ·   ' +
        parts.length +
        ' footprints   ·   ' +
        (liveCopper().tracks.length + routes.reduce((n, r) => n + r.points.length - 1, 0)) +
        ' tracks   ·   ' +
        (liveCopper().vias.length + routes.reduce((n, r) => n + (r.vias?.length || 0), 0)) +
        ' vias';
  const several = groupSize();
  $('rotate').disabled = busy || (!!several && !placing) || !(placing || (sch ? editableSymbol() : active(chosen)));
  const pour = pickedPour();
  $('delete').hidden = !sch && !picked.size && !pour;
  $('delete').disabled = busy || !(sch ? several || wire || editableSymbol() : pour ? !fixedPour(pour) : picked.size && !pickedItems().some(fixedCopper));
  $('value').disabled = $('editValue').querySelector('button').disabled = busy || !editableSymbol();
  $('width').disabled = !!line;
  $('copper').disabled = !!line && $('copper').options.length < 3;
  $('flip').hidden = $('routeAll').hidden = sch;
  $('routeAll').disabled = !canAutoroute();
  $('newPour').hidden = sch;
  $('newPour').disabled = !canPour();
  $('flip').disabled = busy || sch || !!several || !!preview?.copper || !active(chosen);
  $('via').disabled = busy || sch || !line;
  $('via').classList.toggle('on', !!line?.armed);
  $('provider').disabled = $('settings').disabled = busy;
  if (generated) $('schematic').title = 'Undo layout or save the routed board to edit the schematic';
  else $('schematic').title = 'View schematic';
}
function editableSymbol() {
  return sch && symbol?.id && !symbol.locked;
}
function symbolList() {
  const q = $('filter').value.toLowerCase(),
    list = $('list');
  list.replaceChildren();
  for (const p of [...sheet.symbols].sort(byRef)) {
    if (![p.ref, p.value, p.lib].join(' ').toLowerCase().includes(q)) continue;
    const b = el('button', '', 'row' + (p === symbol || group.has(p.id) ? ' selected' : ''));
    b.innerHTML = icon('net');
    b.append(el('span', p.ref), el('small', p.value));
    b.onclick = (e) => (e.ctrlKey || e.shiftKey || e.metaKey ? toggleGroup(p) : pickSymbol(p, true));
    list.append(b);
  }
  $('count').textContent = list.childElementCount;
}
function pickSymbol(p, focus = false) {
  symbol = p;
  wire = null;
  group = new Set();
  inspect();
  symbolList();
  if (focus) focusSymbol();
  paint();
}
function focusSymbol() {
  if (symbol) center(...symbol.xy, Math.max(fitScale, Math.min(W, H) / 28));
}
function inspectSymbol() {
  const p = symbol,
    info = $('info');
  info.replaceChildren();
  $('pins').replaceChildren();
  $('value').value = p?.value || '';
  componentRequest++;
  packageRequest++;
  $('packageChoice').replaceChildren();
  $('packageInfo').textContent = '';
  $('packageField').hidden = !p || p.ref.startsWith('#');
  if (p && $('componentDetails').open) loadPackages();
  $('componentPreview').textContent = '';
  $('componentFields').replaceChildren();
  $('componentUnit').replaceChildren(new Option('Auto', ''));
  $('componentDetails').hidden = $('componentUnit').hidden = true;
  $('bulkTargets').replaceChildren();
  $('bulkFields').open = false;
  $('bulkFields').hidden = !p || p.locked || sheet.symbols.length < 2;
  if (p) checkComponent(false);
  $('x').value = p?.xy[0] ?? '';
  $('y').value = p?.xy[1] ?? '';
  if (p) {
    info.append(el('span', p.angle + '°', 'side'), el('h2', p.ref), el('small', p.lib));
    if (!p.ref.startsWith('#')) info.append(footprintButton(p.footprint));
    const pins = pinsOf(p),
      box = el('div', '', 'pads');
    const cap = el('div', 'Pins  ·  ' + pins.length, 'cap');
    if (pins.length && !p.ref.startsWith('#')) {
      const types = el('button', 'Pin types…');
      types.id = 'editPinTypes';
      types.title = 'See and change the electrical type of each pin';
      types.onclick = () => inspectPins().catch(fail);
      cap.append(types);
    }
    $('pins').append(cap, box);
    for (const pin of pins) {
      const b = el('button', 'Pin ' + pin.number, 'row');
      b.append(el('small', pin.name === '~' ? pin.xy.join(', ') : pin.name));
      const other = pin.alternates?.find((a) => a.name === p.alternates?.[pin.number]);
      b.title = pinTypeName(other ? other.electrical_type : pinType(p.lib, pin)) + ' pin. Click to start a wire.';
      b.onclick = () => {
        if (!busy) {
          startLine();
          addPoint(pin.xy);
        }
      };
      box.append(b);
    }
  } else
    info.append(
      el('h2', wire ? 'Wire selected' : 'Schematic'),
      el(
        'small',
        wire ? 'Delete to remove this segment' : 'Place a part from Library or start a design in chat.',
      ),
    );
  if (groupSize()) {
    const items = groupItems();
    info.replaceChildren(
      el('h2', groupName(items) + ' selected'),
      el('small', items.filter((g) => !isWire(g)).map((g) => g.ref).join(', ')),
      el('small', 'Drag to move · Ctrl+C and Ctrl+V to copy · Delete to remove'),
    );
    $('pins').replaceChildren();
    if (p && !p.locked && items.filter((g) => !isWire(g)).length > 1) {
      // The other selected symbols get the same value, package or properties.
      listTargets();
      for (const box of $('bulkTargets').querySelectorAll('input')) box.checked = group.has(box.value);
      $('bulkFields').open = true;
    }
  }
  controls();
}
function footprintButton(name) {
  const row = el('div', '', 'kv footprint'),
    b = el('button', name ? libName(name) : 'Choose…');
  b.id = 'changeFootprint';
  b.title = (name ? name + '. ' : '') + 'Click to replace the footprint';
  b.onclick = changeFootprint;
  row.append(el('span', 'Footprint'), b);
  return row;
}
function moveSymbol(to) {
  if (groupSize() && symbol) return shiftGroup(to.map((v, i) => v - symbol.xy[i]));
  if (editableSymbol()) commitEdit('Moved ' + symbol.ref, () => (symbol.xy = to));
}
$('bulkFields').ontoggle = () => {
  if ($('bulkFields').open && symbol && !$('bulkTargets').childElementCount) listTargets();
};
function listTargets() {
  $('bulkTargets').replaceChildren();
  for (const part of sheet.symbols.filter(s => s !== symbol && !s.locked && !s.ref.startsWith('#')).sort(byRef)) {
    const label = el('label'), input = el('input');
    input.type = 'checkbox';
    input.value = part.id;
    label.append(input, el('span',part.ref+'   '+part.value));
    $('bulkTargets').append(label);
  }
}
let componentRequest = 0, packageRequest = 0;
$('componentDetails').ontoggle = () => {
  if ($('componentDetails').open) loadPackages();
};
async function loadPackages() {
  const p = symbol, selector = $('packageChoice'), note = $('packageInfo');
  if (!p || p.ref.startsWith('#') || selector.options.length) return;
  const request = ++packageRequest;
  selector.disabled = true;
  note.textContent = 'Checking installed pad numbers...';
  try {
    const { packages } = await api('catalog', {
      item: 'packages', symbol: p.lib, source: p.fresh ? 'kicad' : 'project',
    });
    if (request !== packageRequest || symbol !== p) return;
    const current = packages.find(m => m.footprint === p.footprint);
    if (!current) selector.add(new Option(p.footprint || 'Unassigned', ''));
    for (const m of packages) selector.add(new Option(m.footprint, m.footprint));
    selector.value = current?.footprint || '';
    selector.disabled = !packages.length || !editableSymbol();
    selector.onchange = () => {
      const m = packages.find(item => item.footprint === selector.value);
      selector.title = selector.value;
      if (!m) {
        note.textContent = packages.length ? 'Choose a verified package.' : 'No installed package passed the pin check.';
        return;
      }
      const body = m.body_mm ? m.body_mm.map(v => +v.toFixed(3)).join(' x ') + ' mm' : 'unavailable';
      const pitch = m.pitch_mm ? +m.pitch_mm.toFixed(3) + ' mm' : 'unavailable';
      note.textContent = m.footprint + ' | Fab outline ' + body + ' | Pad pitch ' + pitch +
        ' | ' + Object.keys(m.pin_to_pad).length + ' pads verified.' +
        (m.footprint.includes('_0402_') ? ' Small pads can be difficult to hand solder.' : '');
    };
    selector.onchange();
  } catch (err) {
    if (request === packageRequest) note.textContent = err.message;
  }
}
async function checkComponent(save) {
  const p = symbol, ticket = ++componentRequest;
  if (!p) return;
  const preview = $('componentPreview'), unit = $('componentUnit'), fields = $('componentFields');
  const properties = { ...p.properties };
  for (const field of fields.querySelectorAll('input')) {
    if (field.value.trim() || field.name in properties) properties[field.name] = field.value;
  }
  try {
    const result = await api('component', { lib: p.lib, value: $('value').value, suffix: unit.value, properties });
    if (ticket !== componentRequest || symbol !== p) return;
    if (!fields.childElementCount) {
      unit.hidden = !result.units.length;
      for (const u of result.units) unit.add(new Option(u, u));
      $('componentDetails').hidden = false;
      const hints = { Voltage:'16V', Power:'250mW', Current:'1A', Temperature:'-40..85', Dielectric:'X7R', Tolerance:'1%', Datasheet:'https://...' };
      for (const name of result.fields) {
        const label = el('label', name), input = document.createElement('input');
        input.name = name;
        input.maxLength = 256;
        input.placeholder = hints[name] || '';
        input.value = properties[name] || '';
        label.append(input);
        fields.append(label);
      }
    }
    const d = result.data;
    preview.dataset.invalid = String(!!result.issue);
    preview.textContent = result.issue || (d.unit ? d.value + ' = ' + Number(d.value_si.toPrecision(13)) + ' ' + d.unit : d.value);
    if (save && d && !busy && editableSymbol()) {
      const choice = $('packageChoice').value;
      const ids = new Set([...$('bulkTargets').querySelectorAll('input:checked')].map(input => input.value));
      const others = sheet.symbols.filter(s => ids.has(s.id));
      const changePackage = choice && choice !== p.footprint;
      const changeValue = d.value !== p.value;
      const changed = Object.fromEntries(Object.entries(d.properties).filter(([key,v]) => v !== p.properties?.[key]));
      const updates = [[p,d]];
      for (const other of others) {
        if (other.locked || (changePackage && other.lib !== p.lib))
          throw Error('Choose unlocked symbols of the same library type for a shared footprint.');
        const result = await api('component', {lib:other.lib, value:changeValue ? d.value : other.value,
          properties:{...other.properties,...changed}});
        if (result.issue) throw Error(other.ref + ' - ' + result.issue);
        updates.push([other,result.data]);
      }
      if (ticket !== componentRequest || symbol !== p || busy) return;
      commitEdit('Changed ' + updates.map(([s]) => s.ref).join(', '), () => {
        for (const [s,data] of updates) {
          Object.assign(s, {value:data.value, value_si:data.value_si, properties:data.properties});
          if (changePackage) {
            s.footprint = choice;
            s.packageSelected = true;
          }
        }
      });
    }
  } catch (err) {
    if (ticket === componentRequest) {preview.dataset.invalid = 'true'; preview.textContent = err.message;}
  }
}
$('editValue').oninput = () => checkComponent(false);
$('editValue').onsubmit = (e) => {
  e.preventDefault();
  checkComponent(true);
};
function rotatePart(p, isSheet) {
  if (!p || (isSheet ? p.locked : !active(p))) throw Error('Selection is read only.');
  if (isSheet) p.angle = norm(p.angle + 90);
  else {
    movePart(p, () => {
      p.turns = (p.turns + 1) % 4;
      pose(p);
    });
  }
}
$('rotate').onclick = () => {
  if (placing) {
    placing.angle = norm(placing.angle + 90);
    paint();
    return;
  }
  const p = sch ? symbol : chosen;
  commitEdit('Rotated ' + p.ref, () => rotatePart(p, sch));
};
$('delete').onclick = () => {
  if (!sch) return pickedPour() ? deletePour() : deleteCopper();
  if (groupSize()) return deleteGroup();
  commitEdit('Removed ' + (wire ? 'wire' : symbol.ref), () => {
    const freed = wire ? wire.points : pinsOf(symbol).map((p) => p.xy);
    if (wire) sheet.wires = sheet.wires.filter((w) => w !== wire);
    else sheet.symbols = sheet.symbols.filter((p) => p !== symbol);
    pruneJunctions(freed);
    symbol = wire = null;
  });
};
// Drop saved junctions the deletion left joining fewer than three wire ends
// and no wire interior. Coincident ends stay connected without a junction.
function pruneJunctions(points) {
  const wires = sheet.wires.filter((w) => w.kind === 'wire' && w.points.length === 2);
  sheet.notes = sheet.notes.filter((n) => {
    if (n.kind !== 'junction' || !n.id || !points.some((p) => same(p, n.xy))) return true;
    const ends = wires.flatMap((w) => w.points).filter((p) => same(p, n.xy)).length;
    return ends >= 3 || wires.some((w) => interior(w.points, n.xy));
  });
}
function local(p, [x, y]) {
  const a = rad(p.angle);
  y = -y;
  if (p.mirror === 'x') y = -y;
  if (p.mirror === 'y') x = -x;
  return [mm(p.xy[0] + x * Math.cos(a) - y * Math.sin(a)), mm(p.xy[1] + x * Math.sin(a) + y * Math.cos(a))];
}
function pinsOf(p, def = defFor(p)) {
  return (def?.pins || [])
    .filter((k) => !k.unit || k.unit === p.unit)
    .map((k) => {
      const a = -rad(k.angle);
      return {
        ...k,
        name: p.alternates?.[k.number] || k.name,
        xy: local(p, k.xy),
        end: local(p, [k.xy[0] + k.length * Math.cos(a), k.xy[1] + k.length * Math.sin(a)]),
      };
    });
}
function pathLine(points, color, width = 0.22) {
  c.beginPath();
  points.forEach((pt) => c.lineTo(...pt));
  c.strokeStyle = color;
  c.lineWidth = Math.max(width, 1 / S);
  c.stroke();
}
function drawSymbol(p) {
  const def = defFor(p),
    [x, y] = p.xy,
    marked = p === symbol || group.has(p.id),
    main = marked ? '#4cc2ff' : '#f6c47b';
  const pins = pinsOf(p);
  if (marked) {
    const dx = Math.max(3.6, ...pins.map((k) => Math.abs(k.xy[0] - x) + 0.65)),
      dy = Math.max(3.6, ...pins.map((k) => Math.abs(k.xy[1] - y) + 1.7));
    c.fillStyle = '#0d99ff1f';
    c.fillRect(x - dx, y - dy, 2 * dx, 2 * dy);
    c.strokeStyle = '#0d99ff';
    c.lineWidth = 1 / S;
    c.strokeRect(x - dx, y - dy, 2 * dx, 2 * dy);
  }
  if (!def) {
    c.strokeStyle = main;
    c.lineWidth = 0.25;
    c.strokeRect(x - 2, y - 2, 4, 4);
  }
  for (const g of def?.art || []) {
    if (g.unit && g.unit !== p.unit) continue;
    const pts = g.points.map((pt) => local(p, pt));
    c.lineWidth = Math.max(0.22, 1 / S);
    c.strokeStyle = main;
    if (g.kind === 'rectangle') {
      const [[a, b], [u, v]] = pts;
      c.fillStyle = '#302a25';
      c.fillRect(a, b, u - a, v - b);
      c.strokeRect(a, b, u - a, v - b);
    } else if (g.kind === 'circle') {
      c.beginPath();
      c.arc(...pts[0], g.radius, 0, Math.PI * 2);
      c.stroke();
    } else if (g.kind === 'arc') {
      const path = new Path2D();
      outline(path, { kind: 'arc', points: pts });
      c.stroke(path);
    } else pathLine(pts, main);
  }
  const power = def?.power || p.ref.startsWith('#'),
    drawn = new Set();
  for (const k of pins) {
    if (k.hidden) continue;
    const key = [k.xy, k.end].join(',');
    if (drawn.has(key)) continue;
    drawn.add(key);
    const dx = k.end[0] - k.xy[0], dy = k.end[1] - k.xy[1];
    if (k.length) pathLine([k.xy, k.end], main);
    if (!power || mode === 'route') circle(...k.xy, Math.max(0.22, 1.5 / S), mode === 'route' ? '#fff' : '#80cde2');
  }
}
// The paper and its frame, as KiCad shows them.
function drawPaper([w, h]) {
  c.strokeStyle = '#5a5a5a';
  c.lineWidth = 1 / S;
  c.strokeRect(0, 0, w, h);
  c.strokeRect(10, 10, w - 20, h - 20);
}
function drawSheet() {
  if (sheet.paper) drawPaper(sheet.paper);
  for (const w of sheet.wires)
    pathLine(
      w.points,
      wire === w || group.has(w.id)
        ? '#fff'
        : w.kind === 'bus'
          ? '#609df0'
          : w.kind === 'polyline'
            ? '#73809b'
            : w.fresh
              ? '#70f8c8'
              : '#50c8a5',
      w.kind === 'bus' ? 0.55 : 0.23,
    );
  const ends = new Map();
  for (const w of sheet.wires)
    if (w.kind === 'wire')
      for (const pt of w.points) {
        const k = pt.join(',');
        ends.set(k, (ends.get(k) || 0) + 1);
        if (ends.get(k) === 3) circle(...pt, 0.42, '#68e8bc');
      }
  for (const n of sheet.notes) {
    const [x, y] = n.xy;
    if (n.kind === 'junction') circle(x, y, 0.42, '#60dfb6');
    else if (n.kind === 'sheet') {
      c.strokeStyle = '#79a9e6';
      c.lineWidth = 0.24;
      c.strokeRect(x, y, ...n.size);
    } else if (n.kind === 'frame') {
      c.strokeStyle = '#c4736f';
      c.lineWidth = 0.2;
      c.setLineDash([1.6, 1]);
      c.strokeRect(x, y, ...n.size);
      c.setLineDash([]);
    } else if (n.kind === 'no_connect') {
      pathLine(
        [
          [x - 0.5, y - 0.5],
          [x + 0.5, y + 0.5],
        ],
        '#96acda',
      );
      pathLine(
        [
          [x + 0.5, y - 0.5],
          [x - 0.5, y + 0.5],
        ],
        '#96acda',
      );
    }
  }
  for (const p of sheet.symbols) drawSymbol(p);
  drawText(sheetText(sheet));
  if (placing && pointer) {
    c.globalAlpha = 0.7;
    const ghost = { ...placing, xy: pointer };
    drawSymbol(ghost);
    drawText(sheetText({ symbols: [ghost] }));
    c.globalAlpha = 1;
  }
  drawBox();
  drawRubber();
}
function drawTracks() {
  for (const r of routes) {
    for (const g of legs(r))
      if (!hidden.has(g.layer) && g.points.length > 1) {
        pathLine(g.points, palette[g.layer], r.width);
        for (const pt of g.points) circle(...pt, 2.5 / S, '#fff');
      }
    if (!hidden.has('Vias')) drawVias(r);
  }
  drawRubber();
}
function drawVias(r) {
  for (const v of r.vias || []) {
    circle(...r.points[v.point], v.size / 2, palette.Vias);
    circle(...r.points[v.point], v.drill / 2, '#141414');
  }
}

// Pointer tools. Use exact pad/pin coordinates before grid snapping.
function cancelTool() {
  // Vias switch the layer while drawing. Go back to the side it started on.
  if (line) $('copper').value = line.layer;
  placing = line = pointer = pourLine = null;
  $('newPour').classList.remove('on');
  mode = 'select';
  highlight = '';
  $('route').classList.remove('on');
  $('pan').classList.remove('on');
  $('select').classList.add('on');
  canvas.style.cursor = 'crosshair';
  $('width').disabled = $('copper').disabled = false;
  $('via').disabled = true;
  $('via').classList.remove('on');
  clearTimeout(notice);
  $('hint').textContent = '';
  paint();
}
function startLine() {
  cancelTool();
  mode = 'route';
  $('route').classList.add('on');
  $('select').classList.remove('on');
  say(
    sch
      ? 'Click pins or corners · Enter to finish · Esc to cancel'
      : 'Start on a connected pad · Click corners, then a matching pad · Esc cancels',
  );
}
$('route').onclick = () => (mode === 'route' ? cancelTool() : startLine());
const world = (e) => [(e.offsetX - X) / S, (e.offsetY - Y) / S];
function snapGrid(pt) {
  const step = sch ? 1.27 : +$('snap').value;
  return pt.map((x) => mm(Math.round(x / step) * step));
}
function nearest(pt) {
  let found,
    best = 10 / S;
  function test(xy, net = '', track = false) {
    const d = Math.hypot(xy[0] - pt[0], xy[1] - pt[1]);
    if (d < best) {
      best = d;
      found = { xy, net, track };
    }
  }
  if (sch) {
    for (const p of sheet.symbols) for (const pin of pinsOf(p)) test(pin.xy);
    for (const w of sheet.wires) if (w.kind === 'wire') for (const xy of w.points) test(xy);
    for (const n of sheet.notes)
      if (['port', 'junction', 'label', 'global_label', 'hierarchical_label'].includes(n.kind)) test(n.xy);
  } else {
    const layer = $('copper').value;
    for (const p of parts)
      for (const pad of p.pads)
        if (pad.through || p.layer === layer) test([mm(p.x + pad.dx), mm(p.y + pad.dy)], pad.net);
    const { all } = liveCopper();
    for (const v of all) if (isVia(v)) test(v.xy, v.net);
    // Open track ends, so a deleted piece can be drawn again. Ends on other
    // nets do not attract the pointer.
    for (const g of all)
      if (!isVia(g) && g.layer === layer && g.net && (!line || g.net === line.net))
        for (const xy of [g.points[0], g.points.at(-1)]) test(xy, g.net, true);
  }
  return found;
}
function bend(a, b, schematic) {
  const dx = b[0] - a[0],
    dy = b[1] - a[1],
    d = Math.min(Math.abs(dx), Math.abs(dy));
  const mid = schematic ? [b[0], a[1]] : [mm(a[0] + Math.sign(dx) * d), mm(a[1] + Math.sign(dy) * d)];
  return [a, mid, b].filter((p, i, arr) => !i || !same(p, arr[i - 1]));
}
// Trim perpendicular grid turns without moving endpoints. Adjacent corners
// each consume at most a third of their shared segment.
function bevel(points, width) {
  if (points.length < 3) return points;
  const out = [points[0]];
  for (let i = 1; i < points.length - 1; i++) {
    const p = toNM(points[i]);
    const delta = q => toNM(q).map((n, k) => n - p[k]);
    const a = delta(points[i - 1]), b = delta(points[i + 1]);
    const span = v => Math.max(Math.abs(v[0]), Math.abs(v[1]));
    const trim = Math.floor(Math.min(nm(width * 2), span(a) / 3, span(b) / 3));
    if (trim && a[0] * b[0] + a[1] * b[1] === 0) {
      for (const v of [a, b]) out.push(p.map((n, k) => (n + Math.sign(v[k]) * trim) / 1e6));
    } else out.push(points[i]);
  }
  return out.concat([points.at(-1)]);
}
// Bevel each layer's run by itself, so corners at vias stay under the via.
function finished(path) {
  const points = [path.points[0]],
    vias = [];
  legs(path).forEach((g, i) => {
    points.push(...bevel(g.points, path.width).slice(1));
    if (path.vias[i]) vias.push({ ...path.vias[i], point: points.length - 1 });
  });
  return { id: crypto.randomUUID(), net: path.net, layer: path.layer, width: path.width, points, vias };
}
// Diameter and drill for a new via: the chosen size, else the net's class as in
// core/src/board/router/classes.rs, raised to the board's minimums.
function viaSize(net) {
  const [size, drill] = $('viaSize').value.split('/').map(Number);
  if (drill) return { size, drill };
  const ns = model.rules?.net_settings || {},
    rules = model.rules?.design || {},
    classes = ns.classes || [],
    base = classes.find((k) => k.name === 'Default') || classes[0] || {};
  const glob = (p) =>
    new RegExp('^' + p.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*').replace(/\?/g, '.') + '$', 's');
  const name = [ns.netclass_assignments?.[net]].flat()[0] ||
    (ns.netclass_patterns || []).find((p) => glob(p.pattern || '').test(net))?.netclass;
  const k = classes.find((k) => k.name === name) || base;
  const hole = Math.max(k.via_drill ?? base.via_drill ?? 0.3, rules.min_through_hole_diameter || 0);
  return {
    drill: hole,
    size: Math.max(
      k.via_diameter ?? base.via_diameter ?? 0.6,
      rules.min_via_diameter || 0,
      mm(hole + 2 * (rules.min_via_annular_width || 0)),
    ),
  };
}
// Bring the track to a point, put a through via there and go on from the other side.
function dropVia(at = pointer) {
  if (!line || sch || busy) return;
  const last = line.points.at(-1),
    pt = at || last,
    target = nearest(pt);
  if (target && target.net !== line.net) return say('Cannot join different nets.');
  if (target && !target.track) return say('Move away from the pad or via first. A via needs its own spot.');
  if (line.vias.some((v) => same(line.points[v.point], pt))) return say('There is already a via here.');
  line.points.push(...bend(last, pt, false).slice(1));
  const v = { point: line.points.length - 1, ...viaSize(line.net) },
    side = otherSide($('copper').value);
  if (line.to && line.to !== side) v.to = line.to;
  line.vias.push(v);
  line.armed = false;
  line.to = null;
  $('copper').value = v.to || side;
  studioControls();
  paint();
  say('Via ' + v.size + ' / ' + v.drill + ' mm · now on ' + $('copper').value + ' · Enter ends the track here');
}
// Choosing another layer while routing puts a via there at the next click.
$('copper').onchange = () => {
  if (!line || sch) return paint();
  const now = legs(line).at(-1).layer,
    to = $('copper').value;
  $('copper').value = now;
  line.to = to === now ? null : to;
  line.armed = !!line.to;
  studioControls();
  if (line.to) say('Click where the via to ' + line.to + ' goes');
};
$('via').onclick = () => {
  if (!line) return;
  line.armed = !line.armed;
  line.to = null;
  studioControls();
  say(line.armed ? 'Click where the via goes' : line.net + ' on ' + $('copper').value);
};
function drawRubber() {
  if (mode !== 'route' || !pointer) return;
  if (line) {
    const next = bend(line.points.at(-1), pointer, sch).slice(1);
    if (sch) pathLine(line.points.concat(next), '#88ffcb', line.width);
    else {
      const path = finished({ ...line, points: line.points.concat(next) }),
        runs = legs(path);
      runs.forEach((g, i) => {
        if (g.points.length > 1) pathLine(g.points, i === runs.length - 1 ? '#ffe487' : palette[g.layer], line.width);
      });
      drawVias(path);
    }
    for (const p of line.points) circle(...p, 3 / S, '#fff');
  }
  c.beginPath();
  c.arc(...pointer, 7 / S, 0, Math.PI * 2);
  c.lineWidth = 1.5 / S;
  c.strokeStyle = '#4cc2ff';
  c.stroke();
}
function addPoint(pt, target) {
  if (!line) {
    if (!sch && !target?.net) return say('Start on a pad, via or track end with a named net on ' + $('copper').value);
    line = {
      net: target?.net || '',
      width: sch ? 0.23 : +$('width').value,
      layer: $('copper').value,
      points: [pt],
      vias: [],
    };
    highlight = line.net;
    studioControls();
    say((line.net || 'Wire') + ' · Click a destination or add corners. ' + (sch ? '' : 'V adds a via. ') + 'Enter finishes.');
    paint();
    return;
  }
  if (line.armed) return dropVia(pt);
  if (!sch && target && target.net !== line.net) return say('Cannot join different nets.');
  line.points.push(...bend(line.points.at(-1), pt, sch).slice(1));
  if (target && line.points.length > 1) finishLine();
  paint();
}
// KiCad joins a wire end to another wire only at that wire's ends or a junction.
// Split a segment wherever a new end lands on its interior. Crossings stay apart.
function interior([a, b], p) {
  const [A, B, P] = [a, b, p].map(toNM);
  const cross = (B[0] - A[0]) * (P[1] - A[1]) - (B[1] - A[1]) * (P[0] - A[0]);
  const between = (i) => Math.min(A[i], B[i]) <= P[i] && P[i] <= Math.max(A[i], B[i]);
  return cross === 0 && between(0) && between(1) && !same(a, p) && !same(b, p);
}
function segment(a, b) {
  return { id: crypto.randomUUID(), kind: 'wire', fresh: true, points: [a, b] };
}
// Splitting and junctions are planned in Rust (core/src/board/wiring.rs).
// Without a plan, new segments are added as drawn and planned on staging.
function addWires(points, plan) {
  if (!plan) {
    for (let i = 1; i < points.length; i++)
      if (!same(points[i - 1], points[i])) sheet.wires.push(segment(points[i - 1], points[i]));
    return;
  }
  const gone = new Set(plan.remove);
  sheet.wires = sheet.wires.filter((w) => !gone.has(w.id));
  sheet.wires.push(...plan.add.map(([a, b]) => segment(a.map((v) => v / 1e6), b.map((v) => v / 1e6))));
}
function planWires(points) {
  const existing = sheet.wires
    .filter((w) => w.kind === 'wire' && w.points.length === 2)
    .map((w) => [w.id, w.points.map(toNM)]);
  const junctions = sheet.notes.filter((n) => n.kind === 'junction').map((n) => toNM(n.xy));
  const pins = sheet.symbols.flatMap((p) => pinsOf(p).map((k) => [p.ref + '.' + k.number, toNM(k.xy)]));
  return api('wires', { existing, junctions, paths: [points.map(toNM)], pins });
}
// Junctions the staged draft will add, shown in the change list.
function junctionsFor(d) {
  const wires = d.wires.filter((w) => w.kind === 'wire' && w.points.length === 2),
    count = new Map(),
    fresh = new Set();
  for (const w of wires)
    for (const p of w.points) {
      const k = toNM(p).join(',');
      count.set(k, (count.get(k) || 0) + 1);
      if (w.fresh) fresh.add(k);
    }
  const have = new Set(d.notes.filter((n) => n.kind === 'junction').map((n) => toNM(n.xy).join(',')));
  return [...fresh]
    .filter((k) => count.get(k) >= 3 && !have.has(k))
    .map((k) => k.split(',').map(Number))
    .filter((p) => !wires.some((w) => interior(w.points, p.map((v) => v / 1e6))));
}
async function finishLine() {
  if (!line || line.points.length < 2 || busy) return;
  const path = line;
  cancelTool();
  let plan;
  if (sch)
    try {
      plan = await planWires(path.points);
    } catch (e) {
      return say(e.message);
    }
  if (!sch && $('shove').checked) return shoveLine(finished(path));
  commitEdit(sch ? 'Drew wire' : 'Routed ' + path.net, () => {
    if (sch) addWires(path.points, plan);
    else routes = [...routes, finished(path)];
  });
}
function symbolHit(pt) {
  let best,
    score = Infinity;
  for (const p of sheet.symbols) {
    const d = Math.hypot(p.xy[0] - pt[0], p.xy[1] - pt[1]);
    if (d < Math.max(5 / S, 2.7) && d < score) {
      score = d;
      best = p;
    }
  }
  return best;
}
function wireHit([x, y]) {
  return sheet.wires.find((w) => {
    if (w.kind !== 'wire' || !w.id || w.points.length !== 2) return false;
    const [[a, b], [u, v]] = w.points,
      dx = u - a,
      dy = v - b;
    const t = Math.max(0, Math.min(1, ((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy)));
    return Math.hypot(x - a - dx * t, y - b - dy * t) < 4 / S;
  });
}
function toolDown(e) {
  if (e.button !== 0 || mode === 'pan') return false;
  const pt = world(e);
  if (placing) {
    const p = { ...placing, xy: snapGrid(pt) };
    cancelTool();
    commitEdit('Placed ' + p.ref, () => {
      sheet.symbols.push(p);
      symbol = p;
      wire = null;
    });
    return true;
  }
  if (mode === 'pour') {
    pourCorner(pt);
    return true;
  }
  if (mode === 'route') {
    const target = nearest(pt);
    addPoint(target?.xy || snapGrid(pt), target);
    return true;
  }
  if (!sch) return false;
  const near = symbolHit(pt),
    w = !near && wireHit(pt),
    p = near || (!w && symbolBody(pt)),
    several = groupSize() && group.has((p || w)?.id);
  if ((p || w) && (e.ctrlKey || e.metaKey || e.shiftKey)) {
    toggleGroup(p || w);
    return true;
  }
  if (several) {
    // Drag everything that is selected.
    if (p) symbol = p;
    canvas.setPointerCapture(e.pointerId);
    drag = { origins: groupOrigins(), wires: sheet.wires, pt, id: e.pointerId };
    inspect();
    return true;
  }
  if (p) {
    pickSymbol(p);
    if (!editableSymbol()) return true;
    canvas.setPointerCapture(e.pointerId);
    drag = { symbol: p, from: p.xy, pt, id: e.pointerId };
    return true;
  }
  if (w) {
    group = new Set();
    symbol = null;
    wire = w;
    inspect();
    renderList();
    paint();
    return true;
  }
  if (e.shiftKey || e.ctrlKey || e.metaKey) return false;
  symbol = wire = null;
  group = new Set();
  inspect();
  renderList();
  paint();
  return false;
}
function toolMove(e) {
  if (drag?.copper) {
    dragCopper(e);
    return true;
  }
  if (drag?.pour) {
    dragPour(e);
    return true;
  }
  if (!drag && mode === 'pour') {
    pointer = snapGrid(world(e));
    paint();
    return true;
  }
  if (sch && drag?.origins) {
    const by = world(e).map((n, i) => n - drag.pt[i]);
    drag.shift = Math.hypot(...by) * S > 3 ? snapGrid(by) : null;
    previewShift(drag.shift || [0, 0]);
    paint();
    return true;
  }
  if (drag?.symbol) {
    const pt = world(e),
      d = pt.map((n, i) => n - drag.pt[i]);
    drag.symbol.xy = Math.hypot(...d) * S > 3 ? snapGrid(drag.from.map((n, i) => n + d[i])) : drag.from;
    paint();
    return true;
  }
  if (!drag && (placing || mode === 'route')) {
    const pt = world(e);
    pointer = placing ? snapGrid(pt) : nearest(pt)?.xy || snapGrid(pt);
    paint();
    return true;
  }
  return false;
}
function endSymbolDrag(cancel) {
  const { symbol: p, from } = drag,
    to = p.xy;
  drag = null;
  p.xy = from;
  if (!cancel && !same(from, to)) moveSymbol(to);
  else paint();
}
canvas.oncontextmenu = (e) => {
  e.preventDefault();
  cancelTool();
};
// New parts go on the root sheet or on a sheet used once directly below it.
function takesParts(doc) {
  if (!doc || doc.root) return !!doc;
  const root = docs.find((d) => d.root);
  return root?.notes.filter((n) => n.kind === 'sheet' && n.file === doc.file).length === 1;
}
function newSymbol(def, ref, value, xy, angle = 0) {
  const names = docs.flatMap((d) => d.symbols.map((p) => p.ref)).concat(parts.map((p) => p.ref));
  if (!ref) {
    let n = 1;
    while (names.includes(def.prefix + n)) n++;
    ref = def.prefix + n;
  }
  if (!ref.startsWith(def.prefix) || !/^[1-9][0-9]{0,5}$/.test(ref.slice(def.prefix.length)) || names.includes(ref))
    throw Error('Invalid or duplicate reference ' + ref);
  return {
    id: crypto.randomUUID(),
    fresh: true,
    lib: def.lib,
    ref,
    value: value || def.value,
    angle,
    xy,
    unit: 1,
  };
}
let libraryTab = 'builtins', libraryRequest = 0, selectionRequest = 0, libraryOffset = 0;
const tabs = ['builtins','kicadLib','used','footprints','installedPackages'];
async function browse(offset = 0) {
  const ticket = ++libraryRequest, q = $('lookupPart').value.trim(),
    box = $('results'), detail = $('detail');
  box.replaceChildren();
  detail.replaceChildren();
  box.scrollTop = 0;
  for (const name of tabs) $(name).classList.toggle('active', libraryTab === name);
  const boardOnly = libraryTab === 'footprints', packages = libraryTab === 'installedPackages';
  $('valueKind').disabled = $('pinCount').disabled = boardOnly || packages;
  $('prevParts').disabled = $('nextParts').disabled = true;
  $('matchCount').textContent = 'Searching...';
  let items, total, imported = [];
  try {
    if (boardOnly) {
      const list = parts.filter(p => [p.library,p.ref,p.value].join(' ').toLowerCase().includes(q.toLowerCase()));
      items = list.slice(offset,offset+25);
      total = list.length;
    } else {
      const source = libraryTab === 'used' ? 'project' : libraryTab === 'builtins' ? 'builtin' : 'kicad';
      const count = $('pinCount').value;
      const data = await api('catalog', { source, filter:q, offset, kind:$('valueKind').value,
        pin_count: count === '' ? undefined : Number(count), item:packages ? 'footprint' : 'symbol' });
      if (ticket !== libraryRequest) return;
      total = data.total;
      items = packages ? data.footprints.map(lib => ({lib})) : data.symbols;
      if (source === 'project') {
        imported = (await api('imported_parts')).parts;
        if (ticket !== libraryRequest) return;
        for (const p of items) {
          p.doc = docs.find(d => d.symbols.some(s => s.lib === p.lib));
          const instance = p.doc?.symbols.find(s => s.lib === p.lib);
          if (instance) Object.assign(p, {ref:instance.ref,id:instance.id});
          // A part of the project's own library that is not on a sheet yet is
          // placed like an installed one.
          else p.source = 'kicad';
        }
      }
    }
  } catch (error) {
    if (ticket === libraryRequest) $('matchCount').textContent = error.message;
    return;
  }
  libraryOffset = offset;
  $('matchCount').textContent = total ? (offset+1)+'-'+(offset+items.length)+' of '+total : '0 matches';
  $('prevParts').disabled = offset === 0;
  $('nextParts').disabled = offset+items.length >= total;
  for (let p of items) {
    const name = p.lib || p.library;
    const b = el('button', '', 'row');
    b.innerHTML = icon(p.library ? 'chip' : 'net');
    b.append(el('span', p.source === 'kicad' || packages ? name : name.split(':').pop().replaceAll('_', ' ')));
    box.append(b);
    b.title = name;
    b.onclick = async () => {
      const selection = ++selectionRequest;
      for (const item of box.children) item.classList.toggle('selected', item === b);
      detail.scrollTop = 0;
      if (packages) {
        detail.replaceChildren(el('h2',name),el('p','Installed footprint. Pin mapping has not been verified.'));
        return;
      }
      if (p.source === 'kicad' && !p.pins) {
        detail.replaceChildren(el('p','Reading symbol...'));
        try {
          const data = await api('catalog',{source:'kicad',filter:name,symbol:name});
          if (ticket !== libraryRequest || selection !== selectionRequest) return;
          p = data.symbols.find(d => d.lib === name);
          if (!p?.pins) throw Error('Symbol changed. Search again.');
        } catch (error) {
          if (selection === selectionRequest && ticket === libraryRequest) detail.textContent = error.message;
          return;
        }
      }
      const def = p.doc?.defs.get(name) || p;
      let unit = 1, alternates = {};
      const pins = def.pins || p.pads || [];
      detail.replaceChildren(el('small', name), el('h2', p.value || p.ref));
      if (p.description) detail.append(el('p',p.description));
      if (p.source === 'kicad' && p.kind !== 'text') detail.append(el('p','Set a '+p.kind+' value in the inspector after placing this symbol.'));
      if (p.source === 'kicad' && p.units > 1) {
        const select = el('select'), label = el('label','Symbol unit');
        select.id = 'symbolUnit';
        for (let i=1;i<=p.units;i++) select.add(new Option('Unit '+i,i));
        label.append(select);
        detail.append(label);
        select.onchange = () => { unit = Number(select.value); refresh(); };
      }
      const preview = el('canvas');
      preview.width = 500;
      preview.height = 236;
      detail.append(preview);
      const ctx = preview.getContext('2d');
      const options = el('div'), pinInfo = el('details');
      pinInfo.id = 'libraryPins';
      function refresh() {
        alternates = {};
        options.replaceChildren();
        const pins = (def.pins || p.pads || []).filter(k => !k.unit || k.unit === unit);
        pinInfo.replaceChildren(el('summary', 'Pin functions (' + pins.length + ')'));
        for (const k of pins) {
          if (p.source === 'kicad') pinInfo.append(el('div', k.number+'   '+k.name+'   '+k.electrical_type));
        }
        for (const k of pins) if (p.source === 'kicad' && k.alternates?.length) {
          const select = el('select'), label = el('label','Pin '+k.number);
          select.add(new Option(k.name,''));
          for (const alt of k.alternates) select.add(new Option(alt.name,alt.name));
          select.onchange = () => { if (select.value) alternates[k.number] = select.value; else delete alternates[k.number]; };
          label.append(select);
          options.append(label);
        }
        ctx.resetTransform();
        ctx.clearRect(0,0,500,236);
        ctx.translate(250, 118);
        const pts = p.pads?.map((k) => k.xy) || pins.map((k) => k.xy);
        const scale = Math.min(
          30,
          212 / Math.max(1, ...pts.map((pt) => Math.abs(pt[0]))),
          94 / Math.max(1, ...pts.map((pt) => Math.abs(pt[1]))),
        );
        ctx.scale(scale, -scale);
        ctx.strokeStyle = '#f5c578';
        ctx.lineWidth = Math.max(0.2, 2 / scale);
        for (const g of def.art || []) {
          if (g.unit && g.unit !== unit) continue;
          const path = new Path2D();
          if (g.kind === 'circle') path.arc(...g.points[0], g.radius, 0, Math.PI * 2);
          else outline(path, { ...g, kind: g.kind === 'rectangle' ? 'rect' : g.kind });
          ctx.stroke(path);
        }
        for (const k of pins) {
          ctx.fillStyle = '#7ae8ca';
          if (k.size) ctx.fillRect(k.xy[0] - k.size[0] / 2, -k.xy[1] - k.size[1] / 2, ...k.size);
          else {
            ctx.beginPath();
            ctx.moveTo(...k.xy);
            ctx.lineTo(
              k.xy[0] + k.length * Math.cos(rad(k.angle)),
              k.xy[1] - k.length * Math.sin(rad(k.angle)),
            );
            ctx.stroke();
            ctx.beginPath();
            ctx.arc(...k.xy, 0.22, 0, 7);
            ctx.fill();
          }
        }
      }
      refresh();
      detail.append(
        el(
          'p',
          pins.length +
            (p.library ? ' pads' : ' pins') +
            (p.ref ? ' · ' + p.ref : ' · ' + p.prefix + ' series'),
        ),
      );
      if (def.footprint && !def.pin_to_pad) detail.append(el('p','Default footprint (unverified): '+def.footprint));
      if (def.footprint && def.pin_to_pad) {
        detail.append(el('p', def.footprint), el('p', pins.map((k) =>
          k.number + (k.name === k.number ? '' : ' (' + k.name + ')') + ' → pad ' + def.pin_to_pad[k.number]
        ).join(' · ')));
      }
      const button = el('button', p.ref ? 'Locate ' + p.ref : 'Place on schematic', 'primary');
      button.disabled = p.source === 'project' && !p.ref;
      button.onclick = () => {
        $('catalog').close();
        if (p.library) {
          setView(false);
          select(p, true);
        } else if (p.doc) {
          if (generated) return say('Undo Create layout before editing the schematic.');
          setView(true, p.doc);
          pickSymbol(
            p.doc.symbols.find((s) => s.id === p.id),
            true,
          );
        } else {
          if (generated) return say('Undo Create layout before placing new parts.');
          const root = takesParts(sheet) ? sheet : docs.find((d) => d.root);
          if (!root) return say('Choose Open project → New circuit to start a schematic.');
          if (!sch || sheet !== root) setView(true, root);
          cancelTool();
          if (p.source === 'kicad' && !root.defs.has(p.lib)) root.defs.set(p.lib,p);
          placing = newSymbol(p);
          placing.unit = unit;
          placing.alternates = alternates;
          placing.footprint = p.footprint;
          placing.excluded = p.power;
          if (p.units > 1) {
            const sibling = root.symbols.find(s => s.lib === p.lib &&
              !root.symbols.some(o => o.ref === s.ref && o.unit === unit));
            if (sibling) { placing.ref = sibling.ref; placing.value = sibling.value; }
          }
          studioControls();
          say('Click to place ' + placing.ref + ' · R rotates · Esc cancels');
        }
      };
      detail.append(button,options);
      if (p.source === 'kicad') detail.append(pinInfo);
      if (imported.includes(name.split(':')[0])) detail.append(importedActions(name));
    };
  }
  if (box.firstChild) box.firstChild.click();
  else box.append(el('p', 'No matching parts.'));
}
for (const k of tabs)
  $(k).onclick = () => {
    libraryTab = k;
    $('lookupPart').value = '';
    browse();
  };
$('library').onclick = () => {
  $('valueKind').value = $('pinCount').value = '';
  libraryTab = 'builtins';
  $('lookupPart').value = '';
  browse();
  $('catalog').showModal();
  $('lookupPart').focus();
};
$('showBom').onclick = () => {
  const groups = new Map(), rows = $('bomRows');
  rows.replaceChildren();
  for (const doc of docs) for (const part of doc.symbols) {
    if (part.excluded || part.ref.startsWith('#')) continue;
    const footprint = part.footprint || model.library.find(d => d.lib === part.lib)?.footprint;
    const fields = [part.value, footprint || 'Unassigned', part.properties?.MPN || ''];
    const key = JSON.stringify(fields);
    if (!groups.has(key)) groups.set(key, { fields, refs: new Set() });
    groups.get(key).refs.add(part.ref);
  }
  for (const { fields, refs } of groups.values()) {
    const row = rows.insertRow();
    for (const cell of [refs.size, [...refs].sort().join(', '), ...fields]) row.insertCell().textContent = cell;
  }
  if (!groups.size) rows.insertRow().insertCell().textContent = 'No parts';
  $('draftBom').showModal();
};
$('closeBom').onclick = () => $('draftBom').close();
for (const id of ['lookupPart','valueKind','pinCount']) $(id).oninput = () => browse();
$('prevParts').onclick = () => browse(libraryOffset-25);
$('nextParts').onclick = () => browse(libraryOffset+25);
$('closeLibrary').onclick = () => $('catalog').close();

function useLayout(data) {
  if (sch) setView(false);
  generated = data;
  scene = (data || model).scene;
  configureLayers(data || model);
  layers();
  buildParts(data || model);
  prepare();
  pcbBounds = bounds;
  fit();
  $('components').click();
}
$('generate').onclick = () => {
  if (pendingCount()) return say('Save the schematic before creating a PCB.');
  if (
    !confirm(
      'Create a draft with KiCad library footprints? Verify pad pitch and actual parts before using this layout.',
    )
  )
    return;
  task('Resolving saved schematic nets…', async () => {
    starter = await api('layout', { revision: model.revision });
    commitEdit('Created starter PCB from schematic', () => useLayout(starter), true);
    switchTab('changes');
  });
};
