'use strict';
const $ = (id) => document.getElementById(id),
  canvas = document.querySelector('canvas'),
  c = canvas.getContext('2d');
const key = location.hash.slice(1);
async function api(op, params = {}) {
  const res = await fetch('/api', {
    method: 'POST',
    headers: { 'X-Session': key, 'Content-Type': 'application/json' },
    body: JSON.stringify({ op, ...params }),
  });
  if (!res.ok) throw Error('Workspace expired. Reopen CircuitForge.');
  const data = await res.json();
  if (data.error) throw Error(data.error);
  return data;
}
setInterval(() => api('ping').catch(() => {}), 45000);
const icons = {
  spark: 'M10 3Q10 12 2 13Q10 14 10 22Q11 14 19 13Q11 12 10 3M19 2v6m-3-3h6',
  book: 'M4 3v18m5-18v18m4-17 6 16',
  rotate: 'M3 4v6h6M3 10a9 9 0 1 1 2 8',
  flip: 'M12 2v20M9 6L3 18h6zM15 6l6 12h-6z',
  pour: 'M4 4h16v16H4zM8 20 20 8M4 16 16 4M14 20l6-6',
  trace: 'M2 18h8l10-10V3M2 15v6h3v-6zM17 3h6v3h-6z',
  via: 'M20 12a8 8 0 11-16 0 8 8 0 1116 0M15 12a3 3 0 11-6 0 3 3 0 116 0',
  trash: 'M3 6h18M9 6V3h6v3M6 7l1 14h10l1-14M10 10v7m4-7v7',
  send: 'M12 21V3m-7 7 7-7 7 7',
  folder: 'M2 19V5h7l2 3h11v11z M2 11h20',
  shield: 'M12 2l9 4v6q-1 6-9 10-8-4-9-10V6z M8 12l3 3 5-6',
  export: 'M5 10H3v11h18V10h-2 M12 15V2m-5 5 5-5 5 5',
  download: 'M12 3v12m-5-5 5 5 5-5M4 20h16',
  cursor: 'M4 3l16 10-8 1-4 7z',
  hand: 'M7 12V5a1.5 1.5 0 013 0v6-8a1.5 1.5 0 013 0v7-4a1.5 1.5 0 013 0v8q0 6-6 6h-2q-3 0-5-3l-4-6q0-3 3-1l2 2z',
  undo: 'M9 5L3 11l6 6 M3 11h12q6 0 6 8',
  redo: 'M15 5l6 6-6 6 M21 11H9q-6 0-6 8',
  grid: 'M4 4h16v16H4z M4 12h16M12 4v16',
  minus: 'M5 12h14',
  plus: 'M5 12h14M12 5v14',
  fit: 'M9 4H4v5M15 4h5v5M4 15v5h5M15 20h5v-5',
  target: 'M12 2v5m0 10v5M2 12h5m10 0h5M20 12a8 8 0 11-16 0 8 8 0 1116 0',
  search: 'M16 16l5 5M18 10a8 8 0 11-16 0 8 8 0 1116 0',
  up: 'M6 15l6-6 6 6',
  move: 'M2 12h20M12 2v20M5 9l-3 3 3 3m14-6 3 3-3 3M9 5l3-3 3 3M9 19l3 3 3-3',
  chip: 'M5 5h14v14H5z M9 9h6v6H9z M9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3M19 9h3m-3 6h3',
  net: 'M3 4h6v6H3zM15 14h6v6h-6zM9 7h9v7',
  eye: 'M2 12Q12-3 22 12Q12 27 2 12z M15 12a3 3 0 11-6 0 3 3 0 116 0',
  off: 'M3 3l18 18M3 12q4 7 12 6M9 6q8-2 12 6',
};
const icon = (k) =>
  '<svg width="16" height="16" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.7" fill="none" stroke-linecap="round" stroke-linejoin="round"><path d="' +
  icons[k] +
  '"/></svg>';
document.querySelectorAll('[data-i]').forEach((e) => e.insertAdjacentHTML('afterbegin', icon(e.dataset.i)));
function el(tag, text, cls) {
  const n = document.createElement(tag);
  n.textContent = text ?? '';
  if (cls) n.className = cls;
  return n;
}
const palette = {
  'F.Cu': '#ef7060',
  'B.Cu': '#508aff',
  'F.SilkS': '#e4f2ec',
  'B.SilkS': '#b7bfd1',
  'Edge.Cuts': '#77e4cb',
  Pads: '#ffca75',
  Vias: '#82d3cf',
  Labels: '#eeeeee',
  Zones: '#427965',
};
let electrical = null,
  model,
  scene,
  parts = [],
  chosen,
  layerList = [],
  hidden = new Set(),
  mode = 'select',
  listMode = 'components',
  highlight = '',
  historyLog = [],
  past = [],
  future = [],
  preview = null,
  busy = false,
  tab = 'activity',
  hover = null, // Where the pointer is on the board or sheet, in mm.
  drag = null;
let W = 0,
  H = 0,
  S = 1,
  X = 0,
  Y = 0,
  fitScale = 1,
  bounds,
  frame,
  notice;
const mm = (n) => Math.round(n * 1e6) / 1e6;
function log(msg, cls) {
  historyLog.unshift([new Date().toLocaleTimeString([], { hour12: false }), msg, cls]);
  events();
}
function say(msg) {
  clearTimeout(notice);
  $('hint').textContent = msg;
  notice = setTimeout(() => ($('hint').textContent = ''), 6000);
}
const FILES_CHANGED = /project files changed/i;
function fail(e) {
  // Reloads, or offers to when there are unsaved edits.
  if (FILES_CHANGED.test(e.message)) syncDisk().catch(() => {});
  say(e.message);
  log(e.message, 'bad');
  $('result').textContent = e.message;
}
const edits = () => parts.filter((p) => p.x !== p.ox || p.y !== p.oy || p.turns);
function events() {
  const box = $('events');
  box.replaceChildren();
  const changed = edits();
  $('changes').textContent = 'Changes (' + pendingCount() + ')';
  const row = (a, b, cls) => {
    const d = el('div', '', 'event');
    d.append(el('time', a), el('span', b, cls));
    box.append(d);
    return d;
  };
  if (tab === 'activity') historyLog.forEach((r) => row(...r));
  if (tab === 'agentErrors') for (const { names, reasons } of agentStops) for (const r of reasons) row(names, r, 'bad');
  if (tab === 'agentNotes') for (const n of agentNotes) row('Note', n);
  if (tab === 'changes') {
    if (!pendingCount()) row('Draft', 'No pending edits');
    listChanges(row);
    changed.forEach(
      (p) =>
        (row(
          p.ref,
          [p.ox, p.oy].join(', ') + ' → ' + [p.x, p.y].join(', ') + ' mm · ' + p.angle_deg + '°',
        ).onclick = () => {
          setView(false);
          select(p, true);
        }),
    );
  }
  if (tab === 'simulation') listSimulation(row, box);
  if (tab === 'erc' && electrical) {
    const e = electrical;
    row(
      'Schematic',
      e.errors + ' errors in ' + e.total + ' findings on the saved schematic. Design checks covers draft edits.',
      e.errors ? 'bad' : 'good',
    );
    for (const f of e.polarity || []) row("Polarity", f.description, "bad");
    for (const f of e.items)
      row(
        f.sheet + ' ' + f.severity,
        f.description + ' ' + f.items.map((i) => i.description).join(' / '),
        f.severity === 'error' ? 'bad' : '',
      );
    if (e.next) {
      let more = el('button', 'Show more findings');
      more.onclick = () => readERC(e.next);
      box.append(more);
    }
  }
  if (tab === 'issues') {
    if (!preview) return void row('DRC', 'Open Design checks to run KiCad on this design.');
    const v = preview.validation;
    row(
      'KiCad ' + v.kicad,
      v.baseline_errors +
        ' existing errors · ' +
        v.new_or_uncertain.length +
        ' new or uncertain · ' +
        v.candidate_warnings_or_exclusions +
        ' warnings or exclusions · ' + v.unrouted + ' unrouted',
      v.allowed ? 'good' : 'bad',
    );
    if (v.notice) row('KiCad version', v.notice);
    if (v.routing) row('Routing', v.unrouted + ' connections are ' + v.routing + ' yet. You can save this and route later. Export needs all of them.');
    if (v.fab_profile) {
      const f = v.fab_profile, r = f.rules_mm;
      row('Fabrication profile', f.copper_layers + ' layers · ' + f.finish + ' · minimums in mm · track ' + r.min_track_width +
        ' · gap ' + r.min_clearance + ' · drill ' + r.min_through_hole_diameter + ' · ring ' + r.min_via_annular_width + ' · via ' + r.min_via_diameter + ' · mask web ' + r.solder_mask_min_width);
    }
    if (v.review_note) row('Engineering review', v.review_note);
    if (v.zones?.reason) row('Zones', v.zones.reason, 'bad');
    if (v.straightened)
      row('Straightened tracks', v.straightened.pieces_before + ' pieces became ' + v.straightened.pieces_after + ' on ' + v.straightened.nets.join(', ') + '.' + (v.straightened.left ? ' ' + v.straightened.left + ' stretch(es) had no room.' : ''));
    for (const warning of v.advisories || []) {
      const point = warning.xy_nm.map(n => n / 1e6);
      row('Review · ' + (warning.reference || warning.net), warning.message + ' (' + point.map(n => n.toFixed(3)).join(', ') + ' mm)')
        .onclick = () => { setView(false); center(...point); };
    }
    for (const warning of v.bom_warnings || []) row('BOM', warning.message);
    const routed = v.autoroute?.reroute || v.autoroute;
    if (routed) row(routed.backend === 'native-rust' ? 'Rust autorouter' : 'Autoroute', (routed.segments ?? 0) + ' segments, ' + (routed.vias ?? 0) + ' vias, ' + (routed.misses_per_pass ? routed.misses_per_pass.length + ' routing passes, ' : '') + v.unrouted + ' unrouted');
    const mm = n => (n/1e6).toFixed(4);
    const kept = v.autoroute?.preserved;
    if (kept && (kept.segments || kept.vias)) row('Preserved copper', kept.segments + ' segments, ' + kept.vias + ' vias');
    for (const p of v.autoroute?.constraints?.pairs || [])
      row(p.layer+' pair',p.lengths_nm.map(mm).join(' / ')+' mm, skew '+mm(p.skew_nm)+' mm, straight gap '+mm(p.straight_gap_nm)+' mm');
    for (const l of v.autoroute?.constraints?.lengths || [])
      row(l.net,mm(l.length_nm)+' mm of '+mm(l.target_nm)+' mm target');
    const ar = v.autoroute?.reroute || v.autoroute;
    if (v.autoroute?.shoved_nets)
      row('Shove', v.autoroute.ripped_segments + ' segments and ' + v.autoroute.ripped_vias + ' vias displaced on ' +
        (v.autoroute.shoved_nets.join(', ') || 'no nets') + ', round ' + v.autoroute.round + '; ' + (ar?.segments ?? 0) + ' segments rerouted');
    for (const c of ar?.net_classes || [])
      if (c.routed_nets) row('Class ' + c.name, c.routed_nets + ' nets · ' + mm(c.track_width_nm) + ' mm track · ' + mm(c.clearance_nm) + ' mm clearance · via ' + mm(c.via_diameter_nm) + '/' + mm(c.via_drill_nm) + ' mm');
    for (const p of ar?.planes?.planes || [])
      row(p.layer + ' plane', p.net + (p.split ? ' (split)' : '') + ' · ' + p.fanouts + ' fanouts, ' + p.direct_pads + ' direct, ' + p.preserved_pads + ' kept' + (p.missed ? ', ' + p.missed + ' missed' : ''), p.missed ? 'bad' : undefined);
    if (ar?.outline && !ar.outline.rectangular) row('Board outline', ar.outline.vertices + ' vertices, ' + ar.outline.cutouts + ' cutouts');
    const off = ar?.preserved;
    if (off && (off.off_grid || off.arcs)) row('Off-grid copper', off.off_grid + ' off-grid items, ' + off.arcs + ' arcs kept verbatim');
    for (const via of v.transitions || [])
      row(via.net, via.from + ' to ' + via.to + ' / drill ' + via.drill_nm / 1e6 + ' mm / diameter ' + via.size_nm / 1e6 + ' mm')
        .onclick = () => { setView(false); center(...via.xy_nm.map(n => n / 1e6)); };
    for (const w of v.route_feedback?.warnings || [])
      row(w.net, (w.kind === 'sharp_bend' ? 'Sharp bend' : 'Off-angle segment') + ' at ' + w.xy_nm.map(n => n / 1e6).join(', ') + ' mm')
        .onclick = () => { setView(false); center(...w.xy_nm.map(n => n / 1e6)); };
    for (const issue of v.manufacturing_issues || []) row('Confirm before export', issueText(issue));
    for (const s of v.crowded_symbols || []) row('Schematic', s.message);
    for(const issue of v.blocking_findings || []) {
      const at=issue.items?.[0]?.pos;
      const item=row(issue.type,issue.description+(at?' at '+at.x+', '+at.y+' mm':''),'bad');
      if(at) item.onclick=()=>{setView(false); center(at.x,at.y);};
    }
    for (const z of v.zones?.zones || []) {
      const f = z.fill;
      row(
        'Zone ' + (z.name || z.net),
        z.net + ' on ' + z.layers.join(', ') + ' / clearance ' + z.clearance_mm + ' mm / ' + z.pad_connection +
          ' pads / ' + f.polygons + ' filled region(s), ' + f.area_mm2 + ' mm²' + (f.islands ? ' / ' + f.islands + ' island(s) kept' : ''),
        f.polygons ? (f.islands ? '' : 'good') : 'bad',
      ).onclick = () => {
        const o = (scene.zone_outlines || []).find((g) => g.id === z.id);
        setView(false);
        if (o) center(...o.points.reduce((s, p) => [s[0] + p[0] / o.points.length, s[1] + p[1] / o.points.length], [0, 0]));
      };
    }
    for (const w of v.zones?.warnings || [])
      row('Zone ' + w.net, w.kind === 'empty_fill' ? 'KiCad produced no fill. Check clearance, outline and net.' : w.count + ' isolated region(s) ' + (w.regions||[]).map(p=>p.xy_mm?.join(', ')+' mm').join(' / '), 'bad');
    for (const f of v.polarity || []) row("Polarity", f.description, "bad");
    if (v.erc) {
      const e = v.erc;
      row(
        'ERC',
        e.baseline_errors +
          ' existing errors · ' +
          e.new_or_uncertain.length +
          ' new or uncertain · ' +
          e.candidate_warnings_or_exclusions +
          ' warnings or exclusions',
        e.allowed ? 'good' : 'bad',
      );
      for (const issue of [...e.new_or_uncertain, ...e.findings.filter((i) => i.severity !== 'error')])
        row(
          'ERC · ' + issue.type,
          issue.description + ' ' + issue.items.map((x) => x.description).join(' / '),
          issue.severity === 'error' ? 'bad' : '',
        );
    }
    for (const issue of [
      ...v.new_or_uncertain,
      ...v.findings.filter((i) => !preview.transaction || i.severity !== 'error'),
    ]) {
      const r = row(
        issue.type,
        issue.description + ' — ' + issue.items.map((x) => x.description).join(' / '),
        issue.severity === 'error' ? 'bad' : '',
      );
      r.onclick = () => {
        const pt = issue.items[0]?.pos;
        if (pt) {
          setView(false);
          center(pt.x, pt.y);
        }
      };
    }
    if (v.findings.length === 80) row('Report', 'Showing the first 80 findings and all new errors.');
  }
}
const issueText = (i) =>
  (i.reference && !i.message?.includes(i.reference) ? i.reference + ': ' : '') +
  (i.message || i.error || 'The board is more than twice as large as its parts need. Resize the outline if that is not intended.');
function switchTab(t) {
  tab = t;
  for (const k of ['issues', 'activity', 'changes', 'erc', 'simulation', 'agentErrors', 'agentNotes']) $(k).classList.toggle('active', k === t);
  events();
}
for (const k of ['activity', 'changes', 'agentErrors', 'agentNotes']) $(k).onclick = () => switchTab(k);
// Opening the tab runs the checks when there is no current result.
$('issues').onclick = () => {
  switchTab('issues');
  if (model && !preview && !following && !viewerSession) task('Running KiCad design checks…', checkDesign);
};
$('expand').onclick = () => document.querySelector('.bottom').classList.toggle('large');
function active(p) {
  return !following && !preview?.copper && p && !p.has_outline && !p.grouped && !p.locked && ['F.Cu', 'B.Cu'].includes(p.layer) && p.id;
}
let viewerSession = null;
// What the 3D view is doing, with a clock, so that a long export never looks frozen.
let viewClock = 0;
let viewSeconds = 0; // How long KiCad took for the last board it had not seen before.
function viewLoading(step) {
  const box = $('viewLoad');
  if (!step) {
    clearInterval(viewClock);
    viewClock = 0;
    box.hidden = true;
    return;
  }
  const items = [...box.querySelectorAll('li')];
  const now = items.findIndex((li) => li.dataset.step === step);
  items.forEach((li, i) => { li.className = i < now ? 'done' : i === now ? 'now' : ''; });
  $('viewStep').textContent = 'Opening the 3D view';
  box.hidden = false;
  if (viewClock) return;
  const begin = Date.now();
  const tick = () => {
    const s = Math.round((Date.now() - begin) / 1000);
    $('viewTime').textContent = s + ' s' + (s > 90 ? ' · KiCad is still working' :
      viewSeconds ? ' · the last new board took ' + viewSeconds + ' s' : ' · a large board can take a minute');
  };
  tick();
  viewClock = setInterval(tick, 500);
}
function close3d() {
  if (!viewerSession) return;
  viewLoading(null);
  viewerSession.abort();
  viewerSession = null;
  $('viewer').hidden = true;
  document.querySelector('main').classList.remove('viewing');
  $('three').classList.remove('on');
  $('pcb').classList.toggle('on', !sch);
  $('schematic').classList.toggle('on', sch);
  controls();
}
$('viewAgain').onclick = () => {
  close3d();
  $('three').click();
};
$('three').onclick = async () => {
  if (!model || busy || drag || viewerSession) return;
  // The view shows the saved board as it is on disk now.
  let revision = await syncDisk().catch(() => null);
  if (!model || busy || drag || viewerSession) return;
  $('viewProblem').hidden = true;
  cancelTool();
  const session = viewerSession = new AbortController();
  const status = $('viewStatus');
  document.querySelector('main').classList.add('viewing');
  $('viewer').hidden = false;
  $('three').classList.add('on');
  for (const id of ['pcb', 'schematic']) $(id).classList.remove('on');
  controls();
  $('viewFit').disabled = true;
  status.title = '';
  status.textContent = 'Opening the 3D view…';
  viewLoading('export');
  try {
    const { showBoard } = await import('/viewer.js').catch(() => {
      throw Error('The 3D viewer failed to load. Restart CircuitForge.');
    });
    session.signal.throwIfAborted();
    const asked = Date.now();
    let res;
    // An agent may add files at any moment, so follow the folder a few times.
    for (let tries = 0; ; tries++) {
      res = await fetch('/board.glb', {
        method: 'POST', headers: { 'X-Session': key, 'Content-Type': 'application/json' },
        body: JSON.stringify({ revision: revision || model.revision }), signal: session.signal,
      });
      if (res.ok) break;
      const why = (await res.text()) || 'KiCad could not export this saved PCB.';
      if (tries === 3 || !FILES_CHANGED.test(why)) throw Error(why);
      revision = (await api('disk')).revision;
      session.signal.throwIfAborted();
    }
    const [count, names] = (res.headers.get('X-Missing-Models') || '0;').split(';');
    const took = Math.round((Date.now() - asked) / 1000);
    // A board seen before comes from the cache at once and says nothing about the next one.
    if (took > 2) viewSeconds = took;
    let ready = '';
    await showBoard(await res.arrayBuffer(), $('space'), $('viewFit'), session.signal, {
      top: $('viewTop'), bottom: $('viewBottom'), parts: $('viewParts'), inside: $('viewInside'),
      status: (msg) => { status.textContent = msg ?? ready; },
      step: viewLoading,
    });
    session.signal.throwIfAborted();
    viewLoading(null);
    ready = status.textContent = model.board + ' · Saved PCB' + (pendingCount() ? ' · Draft omitted' : '') +
      (+count ? ` · ${count} part${count === '1' ? '' : 's'} without a 3D model` : '');
    status.title = +count ? 'No 3D model found: ' + names.split(',').join(', ') : '';
  } catch (e) {
    if (session.signal.aborted) return;
    viewLoading(null);
    status.textContent = 'No 3D view';
    $('viewWhy').textContent = FILES_CHANGED.test(e.message)
      ? 'The project files keep changing, so the board could not be read. Try again when the agent or KiCad is done.'
      : e.message;
    $('viewProblem').hidden = false;
  }
};
function controls() {
  const n = pendingCount() || preview?.validation?.pcb_diff?.length || 0;
  $('state').textContent = busy ? 'Working…' : model ? (n ? 'Draft' : 'Saved project' + (leftOpen(model.saved_state) && ' with ' + leftOpen(model.saved_state))) : 'No project';
  $('state').classList.toggle('bad', !busy && !n && !!leftOpen(model?.saved_state));
  $('dirty').textContent = n ? n + ' pending' : '';
  $('erc').disabled = busy || !model?.schematics?.length;
  $('simulation').disabled = !canSimulate() && !simNow();
  $('reject').hidden = !preview?.agent || preview?.published;
  $('reject').textContent = preview?.rejectLabel || (preview?.profileEdit ? 'Reject profile' : 'Reject agent proposal');
  $('reject').disabled = busy;
  $('undo').disabled = busy || !past.length;
  $('redo').disabled = busy || !future.length;
  // Save runs the checks itself, and errors do not stop it. Only a refused
  // outline change waits for the next edit.
  $('save').disabled =
    busy || !n || preview?.published ||
    (!!preview?.transaction && !savable(preview.validation) && !(preview.validation.pcb_diff && pendingCount()));
  $('fabRules').disabled = busy || !model || following || !!viewerSession || !!n || !!preview?.agent;
  $('manufacture').disabled = busy || !!n || !model;
  $('manufacture').hidden = !model;
  $('reset').disabled = busy || !n;
  $('open').disabled = busy;
  if ($('changeFootprint')) $('changeFootprint').disabled = busy || following || !!viewerSession;
  $('apply').disabled =
    $('x').disabled =
    $('y').disabled =
      busy || !(sch ? editableSymbol() : active(chosen));
  studioControls();
  $('three').disabled = busy || !model || ['draft', 'preview'].includes(model.follow);
  if (preview?.copper) {
    for (const id of ['chat', 'route', 'library', 'three', 'generate']) $(id).disabled = true;
  }
  if (following)
    for (const id of ['save', 'reset', 'chat', 'manufacture', 'apply', 'x', 'y', 'generate', 'rotate', 'flip', 'delete', 'route', 'routeAll', 'newPour', 'library', 'value', 'undo', 'redo'])
      if ($(id)) $(id).disabled = true;
  if (following) $('editValue').querySelector('button').disabled = $('flip').disabled = true;
  if (viewerSession) {
    for (const id of ['save','chat']) $(id).disabled = true;
  }
  events();
}
function inspect() {
  if (sch) return inspectSymbol();
  const p = chosen;
  $('info').replaceChildren();
  $('pins').replaceChildren();
  if (pickedItems().length) return inspectCopper();
  if (pickedPour()) return inspectPour();
  if (!p) {
    $('x').value = $('y').value = '';
    return controls();
  }
  const info = $('info');
  if (groupSize()) {
    $('x').value = p.x;
    $('y').value = p.y;
    const items = groupItems();
    info.append(
      el('h2', groupName(items) + ' selected'),
      el('small', items.map((q) => q.ref).join(', ')),
      el('small', 'Drag to move them together. X and Y are those of ' + p.ref + '.'),
    );
    return controls();
  }
  info.append(el('span', p.layer, 'side'), el('h2', p.ref), el('small', p.library));
  for (const [k, v] of [
    ['Value', p.value || '—'],
    ['Rotation', p.angle_deg + '°'],
    ['Placement', active(p) ? 'Movable' : 'Read only'],
  ]) {
    let d = el('div', '', 'kv');
    d.append(el('span', k), el('b', v));
    info.append(d);
  }
  if (p.library) info.append(footprintButton(p.library));
  $('x').value = p.x;
  $('y').value = p.y;
  const list = el('div', '', 'pads');
  $('pins').replaceChildren(el('div', 'Pads & nets  ·  ' + p.pads.length, 'cap'), list);
  for (const pin of p.pads) {
    const row = el('button', 'Pad ' + pin.number, 'row');
    row.append(el('small', pin.net || 'No net'));
    row.onclick = () => net(pin.net);
    list.append(row);
  }
  controls();
}
function net(n) {
  highlight = n === highlight ? '' : n;
  renderList();
  paint();
  say(highlight ? 'Net  ·  ' + highlight : 'All nets');
}
function select(p, focus = false) {
  if (!p) return;
  chosen = p;
  picked = new Set();
  group = new Set();
  highlight = '';
  inspect();
  renderList();
  if (focus) center(p.x, p.y);
  paint();
}
function renderList() {
  if (sch) return symbolList();
  const q = $('filter').value.toLowerCase(),
    l = $('list');
  l.replaceChildren();
  const fps = listMode === 'components';
  const data = fps ? parts : (generated || model).nets.filter(Boolean);
  for (const p of data) {
    if (!(fps ? [p.ref, p.library, p.value].join(' ') : p).toLowerCase().includes(q)) continue;
    const b = el('button', '', 'row' + ((fps ? chosen === p || group.has(p.id) : highlight === p) ? ' selected' : ''));
    b.innerHTML = icon(fps ? 'chip' : 'net');
    b.append(el('span', fps ? p.ref : p));
    if (fps) b.append(el('small', p.value || p.library.split(':').pop()));
    b.onclick = (e) =>
      !fps ? net(p) : e.ctrlKey || e.shiftKey || e.metaKey ? toggleGroup(p) : select(p, true);
    l.append(b);
  }
  $('count').textContent = l.childElementCount;
}
for (const mode of ['components', 'nets'])
  $(mode).onclick = () => {
    if (!model) return;
    if (sch) return symbolList();
    listMode = mode;
    $('filter').value = '';
    $('filter').placeholder = mode === 'nets' ? 'Find net' : 'Find reference or value';
    $('group').textContent = mode === 'nets' ? 'Nets' : 'Footprints';
    for (const k of ['components', 'nets']) $(k).classList.toggle('active', mode === k);
    renderList();
  };
$('filter').oninput = () => model && renderList();
function configureLayers(data) {
  const inner = [...new Set([...(data.layers || []), ...scene.tracks.map(t=>t.layer)])].filter(l=>/^In\d+\.Cu$/.test(l));
  const colors = ['#bb8afb','#45c8a6','#f1ab5a','#e673c9','#87cbed','#cce775'];
  inner.forEach((l,i)=>palette[l]=colors[i%colors.length]);
  const routing = $('copper').value;
  $('copper').replaceChildren(...['F.Cu', ...inner.filter((l) => (data.layers || []).includes(l)), 'B.Cu'].map((l) => new Option(l)));
  $('copper').value = routing;
  if (!$('copper').value) $('copper').value = 'F.Cu';
  layerList = ['F.Cu', ...inner, 'B.Cu','Pads','Vias','F.SilkS','B.SilkS','Labels','Zones','Edge.Cuts'];
  hidden = new Set([...((model.follow && scene.zone_outlines?.length) || poursOn === model.path ? [] : ['Zones']), 'B.SilkS']);
}
function layers() {
  $('layers').replaceChildren();
  for (const l of layerList) {
    const b = el('button', '', 'row' + (hidden.has(l) ? ' off' : '')),
      s = el('span', '', 'swatch');
    s.style.background = palette[l];
    b.append(s, el('span', l));
    b.insertAdjacentHTML('beforeend', icon(hidden.has(l) ? 'off' : 'eye'));
    b.onclick = () => {
      if (hidden.has(l)) hidden.delete(l);
      else hidden.add(l);
      layers();
      paint();
    };
    $('layers').append(b);
  }
}
$('all').onclick = () => {
  hidden.clear();
  layers();
  paint();
};

const rad = (a) => (-a * Math.PI) / 180;
function outline(path, g, start = true) {
  let [a, b, d] = g.points;
  if (!a) return;
  if (start) path.moveTo(...a);
  if (g.kind === 'rect') {
    path.rect(...a, b[0] - a[0], b[1] - a[1]);
    return;
  }
  if (g.kind === 'circle') {
    let r = Math.hypot(a[0] - b[0], a[1] - b[1]);
    path.moveTo(a[0] + r, a[1]);
    path.arc(...a, r, 0, 2 * Math.PI);
    return;
  }
  if (g.kind === 'arc') {
    const u = b[0] - a[0],
      v = b[1] - a[1],
      w = d[0] - a[0],
      z = d[1] - a[1],
      den = 2 * (u * z - v * w);
    if (Math.abs(den) > 1e-10) {
      let x = a[0] + ((u * u + v * v) * z - (w * w + z * z) * v) / den,
        y = a[1] + ((w * w + z * z) * u - (u * u + v * v) * w) / den;
      path.arc(
        x,
        y,
        Math.hypot(a[0] - x, a[1] - y),
        Math.atan2(a[1] - y, a[0] - x),
        Math.atan2(d[1] - y, d[0] - x),
        den < 0,
      );
      return;
    }
  }
  for (let i = 1; i < g.points.length; i++) path.lineTo(...g.points[i]);
  if (g.kind.endsWith('poly') || g.kind === 'filled_polygon') path.closePath();
}
// Selection outline in footprint-local mm: the courtyard when the footprint has
// one, otherwise its pads and graphics. Drawn with the part's own rotation.
function partBox(p) {
  const pts = [];
  const add = (g) => {
    if (g.kind === 'circle' && g.points.length === 2) {
      const [[cx, cy], [ex, ey]] = g.points,
        r = Math.hypot(ex - cx, ey - cy);
      pts.push([cx - r, cy - r], [cx + r, cy + r]);
    } else pts.push(...g.points);
  };
  const court = p.graphics.filter((g) => /CrtYd$/.test(g.layer));
  for (const g of court.length ? court : p.graphics) add(g);
  if (!court.length)
    for (const pad of p.pads) {
      const [x, y] = pad.xy || [0, 0],
        h = Math.max(...pad.size) / 2;
      pts.push([x - h, y - h], [x + h, y + h]);
    }
  if (!pts.length) return [-0.5, -0.5, 0.5, 0.5];
  const xs = pts.map((q) => q[0]),
    ys = pts.map((q) => q[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}
let boardShape;
function prepare() {
  const edges = scene.art.filter((g) => g.layer === 'Edge.Cuts');
  // Some footprints define part of the board perimeter, including USB cutouts.
  for (const p of parts) {
    const cs = Math.cos(rad(p.angle_deg)),
      sn = Math.sin(rad(p.angle_deg));
    for (const g of p.graphics)
      if (g.layer === 'Edge.Cuts') {
        edges.push({
          ...g,
          points: g.points.map(([x, y]) => [p.x + cs * x - sn * y, p.y + sn * x + cs * y]),
        });
      }
  }
  // Match nearly coincident endpoints for rendering only. Validation uses the original coordinates.
  const joint = (pt) => pt.map((n) => Math.round(n * 1000)).join(',');
  boardShape = new Path2D();
  const pending = edges.filter((g) => g.kind === 'line' || g.kind === 'arc');
  for (const g of edges) if (!pending.includes(g)) outline(boardShape, g);
  while (pending.length) {
    let g = pending.pop(),
      line = new Path2D();
    outline(line, g);
    const start = joint(g.points[0]);
    let end = joint(g.points.at(-1));
    while (end !== start) {
      const i = pending.findIndex((t) => [joint(t.points[0]), joint(t.points.at(-1))].includes(end));
      if (i < 0) break;
      let t = pending.splice(i, 1)[0];
      if (joint(t.points[0]) !== end) t = { ...t, points: [...t.points].reverse() };
      outline(line, t, false);
      end = joint(t.points.at(-1));
    }
    if (end === start) boardShape.addPath(line);
  }
  let pts = edges.flatMap((g) => g.points);
  for (const g of edges)
    if (g.kind === 'circle') {
      let [a, b] = g.points,
        r = Math.hypot(a[0] - b[0], a[1] - b[1]);
      pts.push([a[0] - r, a[1] - r], [a[0] + r, a[1] + r]);
    }
  if (!pts.length) pts = parts.map((p) => [p.x, p.y]).concat(scene.tracks.flatMap((g) => g.points));
  if (!pts.length)
    pts = [
      [0, 0],
      [100, 80],
    ];
  let x = Infinity,
    y = Infinity,
    x2 = -Infinity,
    y2 = -Infinity;
  for (const [a, b] of pts) {
    x = Math.min(x, a);
    x2 = Math.max(x2, a);
    y = Math.min(y, b);
    y2 = Math.max(y2, b);
  }
  bounds = { cx: (x + x2) / 2, cy: (y + y2) / 2, w: Math.max(x2 - x, 5), h: Math.max(y2 - y, 5) };
  for (const p of parts) {
    const a = rad(p.angle_deg),
      cs = Math.cos(a),
      sn = Math.sin(a);
    let r = 0;
    for (const pad of p.pads) {
      const [x, y] = pad.xy || [0, 0];
      pad.dx = cs * x - sn * y;
      pad.dy = sn * x + cs * y;
      pad.size ??= [0, 0];
      r = Math.max(r, Math.hypot(x, y) + Math.max(...pad.size) / 2);
    }
    p.r = Math.max(0.5, r);
    p.box = partBox(p);
  }
  for (const g of [...scene.tracks, ...scene.art, ...scene.zones, ...(scene.zone_outlines || []), ...parts.flatMap((p) => p.graphics)]) {
    g.path = new Path2D();
    outline(g.path, g);
  }
}
function center(x, y, scale = Math.max(S, fitScale * 3)) {
  S = scale;
  X = W / 2 - S * x;
  Y = H / 2 - S * y;
  paint();
}
function fit() {
  if (!bounds) return;
  // A project can be ready before the observer below has run for the first time.
  if (!W) measure();
  fitScale = 0.87 * Math.min(W / bounds.w, H / bounds.h);
  center(bounds.cx, bounds.cy, fitScale);
}
function zoom(k, x = W / 2, y = H / 2) {
  if (!model) return;
  const s = Math.min(fitScale * 100, Math.max(fitScale * 0.15, S * k));
  X = x - ((x - X) * s) / S;
  Y = y - ((y - Y) * s) / S;
  S = s;
  paint();
}
function measure() {
  let w = canvas.clientWidth,
    h = canvas.clientHeight,
    dpr = devicePixelRatio;
  canvas.width = Math.round(w * dpr);
  canvas.height = Math.round(h * dpr);
  X += (w - W) / 2;
  Y += (h - H) / 2;
  W = w;
  H = h;
}
new ResizeObserver(() => {
  measure();
  if (S === fitScale) fit();
  paint();
}).observe(canvas);
function paint() {
  if (!frame) frame = requestAnimationFrame(draw);
}
function circle(x, y, r, color) {
  if (!(r > 0)) return;
  c.beginPath();
  c.arc(x, y, r, 0, 2 * Math.PI);
  c.fillStyle = color;
  c.fill();
}
function stroke(g, color) {
  c.strokeStyle = color;
  c.lineWidth = Math.max(0.82 / S, g.width);
  if (g.solid) {
    c.fillStyle = color;
    c.fill(g.path);
  }
  c.stroke(g.path);
}
function tint(net, color) {
  return !highlight ? color : highlight === net ? '#4cc2ff' : color + '42';
}
// Dot grid as a repeating pattern: one fill per frame regardless of zoom.
const gridTile = document.createElement('canvas');
let gridKey = '';
function drawGrid(g) {
  const dpr = canvas.width / W,
    size = Math.max(1, Math.round(g * dpr)),
    k = size + ':' + dpr;
  if (k !== gridKey) {
    gridKey = k;
    gridTile.width = gridTile.height = size;
    const t = gridTile.getContext('2d');
    t.fillStyle = '#4a4a4a';
    t.fillRect(0, 0, Math.max(1, 1.5 * dpr), Math.max(1, 1.5 * dpr));
  }
  const pattern = c.createPattern(gridTile, 'repeat');
  pattern.setTransform(new DOMMatrix([g / size, 0, 0, g / size, X % g, Y % g]));
  c.fillStyle = pattern;
  c.fillRect(0, 0, W, H);
}
// Heads-up text changes rarely; skip DOM writes (and layout) when unchanged.
const hudState = {};
function hud(zoomText, scaleText, scaleWidth) {
  const w = Math.round(scaleWidth) + 'px';
  if (hudState.z !== zoomText) $('zoom').textContent = hudState.z = zoomText;
  if (hudState.s !== scaleText) $('scale').textContent = hudState.s = scaleText;
  if (hudState.w !== w) $('scale').style.width = hudState.w = w;
}
// Pad and drill outlines in board coordinates, rebuilt only when the part moves.
function padShape(p, pad) {
  const k = p.x + ',' + p.y + ',' + pad.dx + ',' + pad.dy + ',' + pad.angle + ',' + pad.size;
  if (pad._k === k) return pad;
  const [w, h] = pad.size,
    m = new DOMMatrix().translateSelf(p.x + pad.dx, p.y + pad.dy).rotateSelf(-pad.angle),
    local = new Path2D();
  local.roundRect(-w / 2, -h / 2, w, h, Math.min(w, h) * ({ oval: 0.5, circle: 0.5, roundrect: 0.2 }[pad.shape] || 0));
  pad._path = new Path2D();
  pad._path.addPath(local, m);
  pad._drill = null;
  if (pad.drill > 0) {
    pad._drill = new Path2D();
    pad._drill.arc(p.x + pad.dx, p.y + pad.dy, pad.drill / 2, 0, 2 * Math.PI);
  }
  pad._k = k;
  return pad;
}
function draw() {
  frame = 0;
  if (!scene || !W || !H) return;
  c.setTransform(canvas.width / W, 0, 0, canvas.height / H, 0, 0);
  c.clearRect(0, 0, W, H);
  let step = sch ? 1.27 : +$('snap').value;
  while (step * S < 15) step *= 2;
  drawGrid(step * S);
  let scale = 10 ** Math.floor(Math.log10(100 / S));
  if (scale * S < 20) scale *= 5;
  else if (scale * S < 40) scale *= 2;
  hud(Math.round((100 * S) / fitScale) + '%', mm(scale) + ' mm', scale * S);
  c.save();
  c.translate(X, Y);
  c.scale(S, S);
  c.lineCap = 'round';
  c.lineJoin = 'round';
  if (sch) {
    drawSheet();
    c.restore();
    return;
  }
  c.fillStyle = '#1b2a24';
  c.fill(boardShape, 'evenodd');
  drawPours();
  const live = liveCopper();
  for (const g of live.tracks)
    if (!hidden.has(g.layer)) stroke(g, tint(g.net, palette[g.layer] || '#927ed3'));
  if (!hidden.has('Vias'))
    for (const v of live.vias)
      if (v.xy) {
        circle(...v.xy, v.size / 2, tint(v.net, palette.Vias));
        circle(...v.xy, v.drill / 2, '#141414');
      }
  const visible = (g) => palette[g.layer] && !hidden.has(g.layer);
  for (const g of scene.art) if (visible(g)) stroke(g, palette[g.layer]);
  // Parts on the chosen side are drawn over, and picked before, the others.
  const front = $('copper').value === 'B.Cu' ? 'B.Cu' : 'F.Cu';
  for (const p of [...parts.filter((p) => p.layer !== front), ...parts.filter((p) => p.layer === front)]) {
    if (
      X + (p.x + p.r) * S < -50 ||
      X + (p.x - p.r) * S > W + 50 ||
      Y + (p.y + p.r) * S < -50 ||
      Y + (p.y - p.r) * S > H + 50
    )
      continue;
    c.save();
    c.translate(p.x, p.y);
    c.rotate(rad(p.angle_deg));
    for (const g of p.graphics) if (visible(g)) stroke(g, palette[g.layer]);
    c.restore();
    if (!hidden.has('Pads'))
      for (const pad of p.pads) {
        if (!pad.through && hidden.has(p.layer)) continue;
        const [w, h] = pad.size;
        if (w <= 0 || h <= 0) continue;
        padShape(p, pad);
        c.fillStyle = tint(pad.net, pad.through ? '#f5df9d' : p.layer === 'F.Cu' ? palette.Pads : '#92baff');
        c.fill(pad._path);
        if (pad._drill) {
          c.fillStyle = '#141414';
          c.fill(pad._drill);
        }
      }
  }
  drawTracks();
  drawPicked();
  drawPourTool();
  drawBox();
  c.restore();
  const marked = highlight ? [] : groupSize() ? groupItems() : chosen ? [chosen] : [];
  c.textAlign = 'center';
  c.font = '600 11px Inter, "Segoe UI Variable Text", "Segoe UI", sans-serif';
  c.lineWidth = 3;
  c.strokeStyle = '#1e1e1e';
  c.fillStyle = '#e1f0ed';
  if (!hidden.has('Labels') && !highlight) {
    const occupied = [];
    for (const p of parts) {
      if (marked.includes(p) || hidden.has(p.layer) || (p.r * S < 9 && S < 17)) continue;
      const x = X + p.x * S,
        y = Y + p.y * S - 5 - Math.min(25, p.r * S),
        w = 4 + p.ref.length * 3.4;
      if (
        x < -w ||
        x > W + w ||
        y < 0 ||
        y > H ||
        occupied.some((a) => Math.abs(a.x - x) < a.w + w && Math.abs(a.y - y) < 14)
      )
        continue;
      occupied.push({ x, y, w });
      c.strokeText(p.ref, x, y);
      c.fillText(p.ref, x, y);
    }
  }
  if (!hidden.has('Vias') && !hidden.has('Labels'))
    for (const v of live.vias) {
      if (!v.xy || (S < 18 && live.vias.length > 12) || (highlight && highlight !== v.net)) continue;
      const text = v.layers.join(' / ') + '  drill ' + v.drill + ' mm';
      const x = X + v.xy[0] * S, y = Y + v.xy[1] * S - v.size * S / 2 - 10;
      c.strokeText(text, x, y);
      c.fillText(text, x, y);
    }
  drawConflicts();
  for (const p of edits()) {
    c.strokeStyle = '#fdbf69';
    c.lineWidth = 1.5;
    c.setLineDash([5, 4]);
    c.beginPath();
    c.moveTo(X + p.ox * S, Y + p.oy * S);
    c.lineTo(X + p.x * S, Y + p.y * S);
    c.stroke();
    c.setLineDash([]);
    circle(X + p.ox * S, Y + p.oy * S, 3, '#fdbf69');
  }
  for (const p of marked) {
    const corners = partCorners(p, 4 / S).map(([x, y]) => [X + x * S, Y + y * S]);
    c.beginPath();
    corners.forEach((q, i) => (i ? c.lineTo(...q) : c.moveTo(...q)));
    c.closePath();
    c.lineWidth = 2;
    c.lineJoin = 'round';
    c.strokeStyle = '#0d99ff';
    c.stroke();
    c.fillStyle = '#0d99ff1f';
    c.fill();
    const ys = corners.map((q) => q[1]),
      xs = corners.map((q) => q[0]),
      x = (Math.min(...xs) + Math.max(...xs)) / 2,
      w = Math.max(38, 16 + p.ref.length * 7),
      top = Math.max(3, Math.min(...ys) - 24);
    if (Math.max(...ys) > 0 && Math.min(...ys) < H) {
      c.fillStyle = '#0d99ff';
      c.beginPath();
      c.roundRect(x - w / 2, top, w, 20, 4);
      c.fill();
      c.fillStyle = '#ffffff';
      c.fillText(p.ref, x, top + 14);
    }
  }
}

// Whether a board point lies on a pad's rectangle.
function onPad(p, pad, x, y, slack = 0) {
  const a = rad(pad.angle),
    u = x - p.x - pad.dx,
    v = y - p.y - pad.dy;
  return (
    Math.abs(u * Math.cos(a) + v * Math.sin(a)) <= pad.size[0] / 2 + slack &&
    Math.abs(v * Math.cos(a) - u * Math.sin(a)) <= pad.size[1] / 2 + slack
  );
}
function hit(x, y) {
  let best = Infinity,
    found;
  const front = $('copper').value === 'B.Cu' ? 'B.Cu' : 'F.Cu';
  for (const p of parts) {
    if (hidden.has(p.layer)) continue;
    let dx = x - p.x,
      dy = y - p.y;
    if (Math.hypot(dx, dy) > p.r + 5 / S) continue;
    let distance = Math.hypot(dx, dy);
    if (distance > Math.max(6 / S, Math.min(2, p.r))) distance = Infinity;
    for (const pad of p.pads) {
      if (onPad(p, pad, x, y, 2 / S)) distance = Math.min(distance, Math.hypot(dx - pad.dx, dy - pad.dy));
    }
    if (distance === Infinity) continue;
    const under = found && (p.layer === front) - (found.layer === front);
    if (!found || under > 0 || (!under && distance < best)) {
      best = distance;
      found = p;
    }
  }
  return found;
}
function invalidate() {
  preview = null;
  $('result').className = '';
  $('result').textContent = generated
    ? 'Starter layout. Route all nets and verify package sizes.'
    : pendingCount()
      ? 'Saving runs KiCad checks first. ' +
        (sheetChanges().length
          ? 'Schematic changes do not update PCB nets or footprints.'
          : 'Tracks follow the parts you move.')
      : 'Edits stay in a draft until you save the project.';
  inspect();
  paint();
  autosave();
}
function change(p, from, to, loose = false) {
  if (busy || !active(p) || from.every((n, i) => n === to[i])) return;
  [p.x, p.y] = from;
  const set = () => ([p.x, p.y] = to);
  commitEdit('Moved ' + p.ref + ' to ' + to.join(', ') + ' mm', () => (loose ? set() : movePart(p, set)));
}
$('undo').onclick = () => replayDraft(past, future, 'from');
$('redo').onclick = () => replayDraft(future, past, 'to');
$('reset').onclick = () => {
  if (!confirm('Discard all pending edits?')) return;
  clearDraft();
  log('Discarded draft');
};
$('apply').onclick = () => {
  const to = [$('x').valueAsNumber, $('y').valueAsNumber].map(mm);
  if (!to.every((n) => Number.isFinite(n) && Math.abs(n) <= 2099.999999))
    return say('Enter valid X and Y coordinates in mm.');
  if (sch) return moveSymbol(to);
  if (groupSize()) return shiftGroup([to[0] - chosen.x, to[1] - chosen.y]);
  change(chosen, [chosen.x, chosen.y], to);
};
for (const k of ['x', 'y'])
  $(k).onkeydown = (e) => {
    if (e.key === 'Enter') $('apply').click();
  };
$('focus').onclick = () =>
  sch
    ? focusSymbol()
    : chosen && center(chosen.x, chosen.y, Math.max(fitScale, Math.min(W, H) / (chosen.r * 5)));
$('fit').onclick = () => (sch ? setView(true) : fit());
$('plus').onclick = () => zoom(1.4);
$('minus').onclick = () => zoom(1 / 1.4);
$('snap').onchange = $('copper').onchange = paint;
for (const k of ['pan', 'select'])
  $(k).onclick = () => {
    cancelTool();
    mode = k;
    for (const name of ['pan', 'select']) $(name).classList.toggle('on', name === k);
    canvas.style.cursor = k === 'pan' ? 'grab' : 'crosshair';
  };
canvas.onwheel = (e) => {
  e.preventDefault();
  if (!drag) zoom(Math.exp(-e.deltaY * 0.0016), e.offsetX, e.offsetY);
};
canvas.onpointerdown = (e) => {
  if (!model || busy || drag || e.button > 1) return;
  if (toolDown(e)) return;
  canvas.setPointerCapture(e.pointerId);
  const x = e.offsetX,
    y = e.offsetY,
    tool = e.button === 0 && mode === 'select',
    pick = tool && !sch,
    handle = pick && pourHandle(world(e)),
    // Pads first, then tracks, then the body of a part. Alt reaches a track under a part.
    near = pick && !e.altKey ? hit(...world(e)) : null,
    g = pick && !near && copperHit(world(e));
  if (handle) return startPourDrag(handle, e);
  if (g) return startCopperDrag(g, e);
  const pour = pick && !near && pourHit(world(e));
  if (pour) return pickPour(pour.id);
  if (pick && pourPick) {
    pourPick = null;
    inspect();
    paint();
  }
  const p = near || (pick && !e.altKey ? bodyHit(...world(e)) : null);
  if (p && (e.ctrlKey || e.metaKey)) return toggleGroup(p);
  // An empty place starts a selection box. The Pan tool and the middle button pan.
  if (!p && tool && !following) return startBox(e);
  const several = p && groupSize() && group.has(p.id),
    before = selectedIds();
  if (several) {
    chosen = p;
    inspect();
  } else if (p) select(p);
  drag = { p, x, y, X, Y, id: e.pointerId, from: p ? [p.x, p.y] : null };
  if (several) drag.origins = groupOrigins();
  // Shift moves a part without its tracks. A Shift click adds the part or takes it out.
  if (e.shiftKey) drag.before = before;
  else if (p && active(p))
    drag.follow = { from: { copper, routes }, held: attached(several ? drag.origins.map((o) => o.p) : p) };
  canvas.style.cursor = p ? (active(p) ? 'move' : 'not-allowed') : 'grabbing';
};
canvas.onpointermove = (e) => {
  const x = e.offsetX,
    y = e.offsetY;
  hover = world(e);
  $('coords').textContent = 'X  ' + ((x - X) / S).toFixed(3) + '    Y  ' + ((y - Y) / S).toFixed(3);
  if (toolMove(e)) return;
  if (!drag || drag.id !== e.pointerId) return;
  if (drag.box) {
    drag.box[1] = world(e);
    return paint();
  }
  const dx = x - drag.x,
    dy = y - drag.y,
    p = drag.p;
  if (!p) {
    X = drag.X + dx;
    Y = drag.Y + dy;
  } else if (active(p)) {
    const grid = +$('snap').value,
      round = (n) => mm(grid * Math.round(n / grid));
    const moved = (drag.moved ||= Math.hypot(dx, dy) > 3);
    p.x = $('x').value = moved ? round(drag.from[0] + dx / S) : drag.from[0];
    p.y = $('y').value = moved ? round(drag.from[1] + dy / S) : drag.from[1];
    if (drag.origins) previewShift([p.x - drag.from[0], p.y - drag.from[1]]);
    if (drag.follow)
      carryCopper(p, { x: drag.from[0], y: drag.from[1], a: rad(p.angle_deg) }, drag.follow.from, drag.follow.held);
  }
  paint();
};
function endDrag(cancel) {
  if (!drag) return;
  if (drag.box) return endBox(cancel);
  if (drag.origins && sch) return endGroupDrag(!cancel && drag.shift);
  if (drag.symbol) return endSymbolDrag(cancel);
  if (drag.copper) return endCopperDrag(cancel);
  if (drag.pour) return endPourDrag(cancel);
  const { p, from, follow: tracks, origins, before, moved } = drag,
    click = !p && X === drag.X && Y === drag.Y;
  if (before && p && !moved && !cancel) {
    drag = null;
    return toggleGroup(p, before);
  }
  if (origins) {
    if (tracks) applyCopper(tracks.from);
    canvas.style.cursor = 'crosshair';
    return endGroupDrag(!cancel && moved && [p.x - from[0], p.y - from[1]]);
  }
  drag = null;
  // A click on empty board clears the selected copper.
  if (click && !cancel && picked.size) pickCopper([]);
  if (p && active(p)) {
    if (tracks) applyCopper(tracks.from);
    if (cancel) {
      [p.x, p.y] = from;
      inspect();
      paint();
    } else change(p, from, [p.x, p.y], !tracks);
  }
  canvas.style.cursor = mode === 'pan' ? 'grab' : 'crosshair';
}
canvas.onpointerup = () => endDrag(false);
canvas.onlostpointercapture = canvas.onpointercancel = () => endDrag(true);
document.onkeydown = (e) => {
  const all = (e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'a';
  // Ctrl+A keeps its usual meaning in a text field and never marks the whole page.
  if (all && !e.target.matches('textarea,input:not([type=checkbox])')) {
    e.preventDefault();
    if (!viewerSession && !busy && !drag && !document.querySelector('dialog[open]')) selectAll();
    return;
  }
  if (viewerSession) {
    if (e.key === 'Escape' && !document.querySelector('dialog[open]')) close3d();
    return;
  }
  if (busy || !model || document.querySelector('dialog[open]') || e.target.matches('input,select,textarea'))
    return;
  const k = e.key.toLowerCase();
  if (k === 'escape') {
    endDrag(true);
    cancelTool();
    highlight = '';
    if (picked.size) pickCopper([]);
    if (groupSize()) pickGroup([]);
    if (pourPick) {
      pourPick = null;
      inspect();
    }
    if (model) renderList();
    paint();
    return;
  }
  if (drag) return;
  if (e.ctrlKey || e.metaKey) {
    if (k === 'z' || k === 'y') {
      e.preventDefault();
      $(k === 'z' && !e.shiftKey ? 'undo' : 'redo').click();
    }
    // Marked text, such as a finding, is still copied as text.
    if (k === 'c' && !String(getSelection())) copyGroup();
    if (k === 'v') pasteGroup();
    return;
  }
  if (k === '/') {
    e.preventDefault();
    $('filter').focus();
  }
  if (k === 'r') $('rotate').click();
  if (k === 'a') $('library').click();
  if (k === 'x' || k === 'w') $('route').click();
  if (k === 'delete') {
    if (!sch && !picked.size && chosen) say(IN_SCHEMATIC);
    $('delete').click();
  }
  if (k === 'enter') mode === 'pour' ? closePour() : finishLine();
  if (k === 'backspace' && pourLine) {
    pourLine.points.pop();
    paint();
  }
  if (k === 'f') $('fit').click();
  if (k === 'h') $('pan').click();
  if (k === 'v') line && !sch ? dropVia() : $('select').click();
};
window.onbeforeunload = (e) => {
  if (pendingCount() && !preview?.published) {
    e.preventDefault();
    e.returnValue = '';
  }
};
async function task(message, fn, current = true) {
  if (busy || drag) return;
  busy = true;
  controls();
  $('hint').textContent = message;
  clearTimeout(notice);
  // KiCad can need minutes on a large board: show what it does and offer Cancel.
  const watch = setInterval(async () => {
    const now = await api('progress').catch(() => ({})),
      { step, seconds } = now;
    if (!busy || !step) return ($('stopCheck').hidden = true);
    $('hint').textContent = now.total == null ? step + ' in KiCad · ' + seconds + ' s' : routingLine(now);
    $('stopCheck').hidden = false;
  }, 1000);
  try {
    // Work on the files as they are now, not as they were when the project was opened.
    if (current && model && !following) await syncDisk();
    await fn();
    $('hint').textContent = '';
  } catch (e) {
    fail(e);
  } finally {
    clearInterval(watch);
    $('stopCheck').hidden = true;
    busy = false;
    controls();
  }
}
$('stopCheck').onclick = () => {
  $('stopCheck').hidden = true;
  $('hint').textContent = 'Stopping…';
  api('cancel').catch(fail);
};
function buildParts(data) {
  parts = data.footprints
    .map((f) => {
      const [x, y] = f.xy_nm.map((n) => n / 1e6);
      return { ...f, ...scene.parts[f.id], turns: 0, oa: f.angle_deg, x, y, ox: x, oy: y };
    })
    .sort((a, b) => a.ref.localeCompare(b.ref, 'en', { numeric: true }));
  // Follow is view only: start with nothing selected rather than an arbitrary part.
  chosen = following
    ? null
    : parts.find((p) => p.ref === 'C21') ||
    parts.find((p) => p.ref === 'TP3') ||
    parts.find(active) ||
    parts[0];
  for (const p of parts) for (const pad of p.pads) pad.oa = pad.angle;
}
async function openBoard(file, path, options={}) {
  const exported = preview?.published && exportedTo,
    drop = pendingCount() && !preview?.published,
    choosing = $('chooser').open;
  if (drop && !confirm('Discard pending edits and switch projects?')) return;
  close3d();
  $('chooser').close();
  await task('Reading project…', async () => {
    while (polling) await new Promise((done) => setTimeout(done, 50)); // Let a running agent update finish.
    clearTimeout(saveTimer);
    // Leaving after an export with no later edits: the work is in the export.
    if (drop || exported) await api('draft_discard');
    let next;
    try { next = await api('open', { file, path,...options }); }
    catch(e){ $('openError').textContent=e.message; $('chooser').showModal(); return; }
    if(next.empty){
      $('openError').textContent=next.message || '';
      if(next.welcome) showWelcome(); else $('chooser').showModal();
      return;
    }
    if(next.cancelled){
      if(drop) saveNow();
      if(choosing || !model) $('chooser').showModal();
      return;
    }
    endFollowView();
    feedAt=0;
    $('projectActions').hidden=false;
    $('newProject').hidden=true;
    $('openError').textContent='';
    showModel(next, file);
    log('Drag a part to move it, or an empty place to select several  ·  Scroll to zoom  ·  Middle button pans  ·  F to fit');
  }, false);
}
// Files can change while the project is open: an agent adds a library, or KiCad
// saves the board. What the user sees is reloaded, unsaved edits never are.
let diskAt = 0;
async function syncDisk() {
  const from = model;
  if (!from || following) return null;
  const disk = await api('disk');
  diskAt = Date.now();
  if (model !== from || following) return null;
  if (disk.revision === model.revision) {
    $('diskBadge').hidden = true;
    return disk.revision;
  }
  if (disk.design === model.design) {
    // Only other files changed. Everything on screen and in the draft still fits.
    model.revision = disk.revision;
    if (preview?.transaction) {
      if (preview.again) preview.outdated = true;
      else preview = null;
    }
    $('diskBadge').hidden = true;
    controls();
    autosave();
    return disk.revision;
  }
  if (held() || placing || drag) {
    const edits = pendingCount() || preview?.transaction;
    $('diskText').textContent = edits
      ? 'Your unsaved edits are kept, but they were made on the old files.'
      : 'Reload to see the change.';
    $('diskReload').textContent = edits ? 'Discard my edits and reload' : 'Reload project';
    $('diskBadge').hidden = false;
    return disk.revision;
  }
  await reloadModel();
  return model.revision;
}
// Show the saved files again without losing the place on the board or sheet.
async function reloadModel() {
  const saved = await api('load'),
    view = { X, Y, S, sch, file: sheet?.file, ref: (sch ? symbol : chosen)?.ref, hidden, layers: layerList.join() };
  showModel(saved, 'live', true);
  if (view.layers === layerList.join()) {
    hidden = view.hidden;
    layers();
  }
  if (view.sch) {
    setView(true, docs.find((d) => d.file === view.file) || sheet);
    symbol = sheet.symbols.find((p) => p.ref === view.ref) || null;
  } else chosen = parts.find((p) => p.ref === view.ref) || null;
  if (view.sch === sch) [X, Y, S] = [view.X, view.Y, view.S];
  $('diskBadge').hidden = true;
  inspect();
  renderList();
  paint();
  log('The project files changed, so the project was reloaded');
}
async function reloadProject() {
  const n = pendingCount();
  if (n && !confirm('Discard ' + n + (n === 1 ? ' unsaved edit' : ' unsaved edits') + ' and load the changed files?')) return false;
  close3d();
  await task('Reloading project…', async () => {
    cancelTool();
    clearTimeout(saveTimer);
    if (n) await api('draft_discard');
    preview = null;
    await reloadModel();
  }, false);
  return true;
}
$('diskReload').onclick = reloadProject;
async function diskTick() {
  if (!model || busy || drag || following || recovering || Date.now() - diskAt < 2000) return;
  await syncDisk();
}
// Replace the open model and all derived view state. `keep` preserves the
// activity log and view (used while following an agent).
function showModel(next, file, keep = false) {
  const wasSch = sch,
    kept = historyLog;
  electrical = null;
  model = next;
  const rootSheet=model.schematics?.find(s=>s.root);
  $('upgradeCopy').hidden=!rootSheet || (model.version==='20260206' && rootSheet.contents.version==='20260306');
  scene = model.scene;
  buildParts(model);
  highlight = '';
  past = [];
  future = [];
  historyLog = [];
  preview = null;
  configureLayers(model);
  recovering = true;
  initStudio(file, keep);
  prepare();
  pcbBounds = bounds;
  fit();
  layers();
  $('components').click();
  invalidate();
  const project = model.board.replace(/\.kicad_pcb$/, '');
  $('file').textContent = project;
  $('file').title = plainPath(model.path);
  document.title = 'CircuitForge  ·  ' + project;
  $('size').textContent =
    [...(model.edge_bbox_size_nm || [])].map((n) => mm(n / 1e6)).join(' × ') +
    ' mm   ·   ' +
    parts.length +
    ' footprints   ·   ' +
    scene.tracks.length +
    ' tracks   ·   ' +
    scene.vias.length +
    ' vias';
  switchTab('activity');
  if (!keep) log(
    'Opened ' +
      model.board +
      '  ·  ' +
      parts.length +
      ' footprints, ' +
      model.nets.filter(Boolean).length +
      ' nets',
    'good',
  );
  if (!keep) offerRecovery();
  if (!keep && model.skipped?.length)
    log('Not copied into checks: ' + model.skipped.map((s) => s.name + ' (' + s.why + ')').join(', '));
  if (keep) {
    recovering=false;
    historyLog.push(...kept);
    if (wasSch) setView(true);
  } else if (file === 'blank' || model.open_sheet) setView(true, docs.find((d) => d.file === model.open_sheet) || sheet);
  if (!keep) saveView();
}
// Agent activity: poll the MCP feed of the open project. While an agent works,
// a badge says so and its drafts and commits show read-only as they happen.
// Editing returns when it stops. The agent's checked transactions remain the
// only way its changes are saved.
let following = false,
  waiting = false, // The agent paused or dropped its draft, which stays on screen.
  feedAt = 0,
  polling = false,
  lastEvent = null;
// How long an agent counts as working after a finished call, and during one.
const AGENT_IDLE = 20000,
  AGENT_CALL = 180000;
const leaf = (p, n = 1) => String(p || '').split(/[\\/]/).slice(-n).join('/');
const libName = (l) => String(l || '').split(':').pop();
function describe(e) {
  if (e.error) return ['Agent ' + e.tool + ' failed: ' + e.error, 'bad'];
  switch (e.tool) {
    case 'inspect':
      if (e.query === 'image') return ['Agent looked at ' + (e.filter || 'the board')];
      if (e.status) return ['Agent reviewed the board: ' + (e.todo ? e.todo + ' to fix' : 'nothing to fix'), e.todo ? '' : 'good'];
      return ['Agent read ' + e.query + (e.filter ? ' (' + e.filter + ')' : '')];
    case 'draft': {
      const parts = e.parts || [],
        placed = parts.filter((p) => p.new),
        bits = [];
      if (placed.length)
        bits.push('placed ' + placed.map((p) => [p.reference, libName(p.lib), p.value].filter(Boolean).join(' ')).join(', '));
      if (parts.length > placed.length) bits.push('changed ' + (parts.length - placed.length) + ' symbol(s)');
      if (e.wires) bits.push(e.wires + ' wire(s)');
      if (e.removed) bits.push('removed ' + e.removed + ' item(s)');
      if (e.moves) bits.push('moved ' + e.moves + ' footprint(s)');
      if (e.layout) bits.push('starter PCB');
      if (e.placements) bits.push(e.placements + (e.placements === 1 ? ' explicit placement' : ' explicit placements'));
      if (e.routes) bits.push(e.routes + ' route(s)');
      if (e.vias) bits.push(e.vias + ' via(s)');
      if (e.copper) bits.push('edited ' + e.copper + ' track(s) or via(s)');
      if (e.bends) bits.push(e.bends + ' routing warning(s)');
      if (e.zones) bits.push(e.zones + ' zone(s) on ' + [...new Set(e.zone_nets || [])].join(', '));
      if (e.islands) bits.push(e.islands + ' island(s) kept');
      if (e.empty_zones) bits.push(e.empty_zones + ' empty zone(s)');
      const why = e.reasons || [];
      const result = e.allowed
        ? 'checks passed'
        : (e.can_save === false ? 'blocked: ' : 'has errors: ') + (why.slice(0, 3).join('; ') || (e.new_errors || 0) + ' new error(s)') + (why.length > 3 ? '; and more' : '');
      const extra =
        (e.unrouted ? '  ·  ' + (e.routing || 'unrouted') + ', ' + e.unrouted + ' connection(s) open' : '') +
        (e.silk ? '  ·  ' + e.silk + ' silkscreen overlap(s)' : '') +
        (e.polarity ? '  ·  ' + e.polarity + ' polarity warning(s)' : '');
      return ['Agent draft: ' + (bits.join(', ') || 'no changes') + '  ·  ' + result + extra, e.allowed ? 'good' : 'bad'];
    }
    case 'layout':
      return ['Agent picked footprints (' + (e.placements || 0) + (e.placements === 1 ? ' explicit placement): ' : ' explicit placements): ') + (e.footprints || []).map((f) => f.ref + ' ' + libName(f.library)).join(', ')];
    case 'transaction':
    case 'validate':
      return ['Agent ' + (e.action || e.tool) + (e.output ? ' → ' + leaf(e.output) : '') + (leftOpen(e.saved) && '  ·  saved with ' + leftOpen(e.saved)), e.output ? 'good' : ''];
    case 'open':
      return ['Agent opened ' + leaf(e.board, 2)];
    case 'manufacture':
      return ['Agent generated manufacturing files' + (e.output ? ' → ' + leaf(e.output) : ''), 'good'];
    default:
      return ['Agent ' + e.tool];
  }
}
function followState(text) {
  $('followState').textContent = text;
}
const plainPath = (p) => String(p || '').replace(/^\\\\\?\\([A-Za-z]:)/, '$1');
async function followShow(next, label, view) {
  if (!following) return;
  close3d();
  showModel(next, 'path', true);
  // Show the side the agent is changing: schematic edits on the sheet, PCB edits on the board.
  if (view === 'sch' && docs.length && !sch) setView(true);
  else if (view === 'pcb' && sch) setView(false);
  followState(label);
  controls();
}
// Draft candidates show read-only; commits and undos advance the open project.
// Where the agent is after an event: a commit or undo moves it to the output;
// any other call reports the board it was bound to. Compared by project folder.
const folderOf = (p) => String(p || '').replace(/[\\/][^\\/]+\.kicad_pcb$/, '');
const agentAt = (e) => folderOf(e.tool === 'transaction' && e.output ? e.output : e.board);
let followAt = '';
async function followTo(folder, label) {
  if (!following || !folder || folder === followAt) return;
  await followShow(await api('agent_open', { path: folder }), label + ' · ' + leaf(folder));
  followAt = folder;
}
async function followEvent(e) {
  if (e.tool === 'progress') {
    followState(e.operation === 'layout' ? 'Placing components...' : 'Preparing draft...');
    return;
  }
  if (e.error) {
    followState('Call failed');
    return;
  }
  if (e.tool === 'checking' || e.tool === 'layout') {
    const label = e.tool === 'layout' ? 'Placement preview' : e.pcb ? 'Checking copper...' : 'Checking schematic...';
    await followTo(folderOf(e.board), 'Agent project');
    followState(label);
    if (e.frame) {
      const frame = await api('agent_frame', { frame: e.frame });
      if (frame) await followShow(frame, label, e.pcb === false ? 'sch' : 'pcb');
    }
    return;
  }
  // A dropped draft stays on screen until the next draft or save replaces it.
  if (e.tool === 'transaction' && e.action === 'abort') {
    if (draftShown()) followState('Draft dropped · not saved');
    return;
  }
  if (e.tool === 'draft' && e.tx) {
    // Drafts render from their candidate; the followed project stays where the agent is.
    await followTo(folderOf(e.board), 'Agent project');
    const candidate = await api('agent_candidate', { tx: e.tx });
    candidate.tx = e.tx;
    await followShow(
      candidate,
      'Draft · ' + (e.allowed ? 'checks passed' : e.can_save === false ? 'blocked' : 'has errors'),
      e.layout || e.routes || e.copper || e.moves || e.zones ? 'pcb' : 'sch',
    );
    if (following && candidate.validation) {
      preview = { validation: candidate.validation };
      controls();
    }
    return;
  }
  const label = e.tool === 'transaction' ? (e.action === 'undo' ? 'Undone' : 'Committed') : 'Agent project';
  if(e.tool==='transaction' && e.output) {
    const saved = await api('load');
    saved.follow = 'commit'; // An agent view, so its zones stay visible.
    await followShow(saved, label);
    return;
  }
  await followTo(agentAt(e), label);
}
const running = (e) => !e.error && ['progress', 'checking'].includes(e.tool);
const fresh = (e) => Date.now() - e.t < (running(e) ? AGENT_CALL : AGENT_IDLE);
const saves = (e) => !e.error && e.tool === 'transaction' && e.output && ['commit', 'undo'].includes(e.action);
// Unsaved work, open proposals and the 3D view are never replaced by agent activity.
const held = () => !following && !!(recovering || viewerSession || line || preview?.transaction || pendingCount());
// An agent's draft or placement preview is on screen instead of the saved project.
const draftShown = () => following && ['draft', 'preview'].includes(model.follow);
function setWaiting(on) {
  if (waiting === on) return;
  waiting = on;
  $('followBadge').classList.toggle('waiting', on);
  $('followTitle').textContent = on ? 'Waiting for agent' : 'Agent working';
  $('followEnd').hidden = !on;
  if (on) followState('This draft is not saved');
}
$('followEnd').onclick = () => {
  if (following && !busy) task('Opening the saved project…', stopFollow, false);
};
function agentBadge(on) {
  $('followBadge').hidden = !on;
  showSteps(on);
  if (on && held())
    followState(pendingCount() || preview?.transaction ? 'Save or discard your edits to see its changes' : '');
}
async function agentTick() {
  if (!model || busy || drag) return;
  const feed = await api('agent_feed', { after: feedAt });
  if (busy || drag) return;
  const events = feed.events;
  if (events.length) lastEvent = events.at(-1);
  const working = !!lastEvent && fresh(lastEvent);
  readSteps(events, feedAt, held());
  agentBadge(working || draftShown());
  // Leave the events unread; they are shown once the user's own work is done.
  if (held()) return;
  feedAt = feed.next;
  if (!working) {
    if (events.some(saves)) await showSaved();
    // Agents pause to think. Their last draft stays until something replaces it
    // or the user asks for the saved project.
    if (draftShown()) setWaiting(true);
    else if (following) await stopFollow();
    return;
  }
  setWaiting(false);
  const dropped = new Set(events.filter((e) => e.action === 'abort').map((e) => e.tx));
  for (const [i, e] of events.entries()) {
    if (!fresh(e)) {
      if (saves(e)) await showSaved();
      continue;
    }
    // A call that already ended or a draft already dropped has nothing left to show.
    if ((running(e) && i < events.length - 1) || (e.tool === 'draft' && dropped.has(e.tx))) continue;
    if (!running(e)) log(...describe(e));
    // Reading the design does not interrupt the user.
    if (!following && ['inspect', 'open', 'validate', 'manufacture'].includes(e.tool)) continue;
    if (held() || busy || drag) continue;
    if (!following) startFollow();
    try {
      await followEvent(e);
    } catch (err) {
      log('Agent view: ' + err.message, 'bad');
    }
  }
}
async function showSaved() {
  const from = model, saved = await api('load');
  if (busy || drag || held() || model !== from || saved.revision === from.revision) return;
  showModel(saved, 'live', true);
  log('Agent saved ' + saved.board, 'good');
  controls();
}
function startFollow() {
  clearTimeout(saveTimer);
  cancelTool();
  following = true;
  followAt = folderOf(model.path);
  chosen = null;
  picked = new Set();
  group = new Set();
  document.body.classList.add('following');
  followState('');
  renderList();
  inspect();
  paint();
}
function endFollowView() {
  following = false;
  setWaiting(false);
  lastEvent = null;
  document.body.classList.remove('following');
  $('followBadge').hidden = true;
  showSteps(false);
}
async function stopFollow() {
  // A draft the agent never committed gives way to the saved project.
  const saved = ['draft', 'preview'].includes(model.follow) ? await api('load') : null;
  endFollowView();
  if (saved) showModel(saved, 'path', true);
  else preview = null;
  inspect();
  log('Agent stopped. You can edit again.');
}
// An agent asked for a new project while this window has none open.
async function openRequested() {
  if (busy) return;
  const { path } = await api('requested');
  if (!path || model) return;
  if (!$('welcome').hidden) closeWelcome();
  // Reading the project waits for the end of this poll.
  setTimeout(() => openBoard('path', path));
}
(async function agentLoop() {
  polling = true;
  try {
    if (model) {
      await agentTick();
      await diskTick();
    } else await openRequested();
  } catch { /* Retry on the next poll. */ }
  finally { polling = false; }
  setTimeout(agentLoop, following ? 150 : 500);
})();
$('open').onclick = () => $('chooser').showModal();
$('cancel').onclick = () => $('chooser').close();
$('pick').onclick=()=>openBoard('pick');
$('blank').onclick=async()=>{
  $('newProject').hidden=false;
  $('openError').textContent='';
  $('projectName').focus();
  if(!$('projectParent').value) $('projectParent').value=(await api('mcp_info')).parent;
};
$('browseParent').onclick=async()=>{
  const result=await api('pick_parent',{parent:$('projectParent').value});
  if(result.path) $('projectParent').value=result.path;
};
$('newProject').onsubmit=e=>{
  e.preventDefault();
  openBoard('new',null,{name:$('projectName').value.trim(),parent:$('projectParent').value.trim()});
};
$('upgradeCopy').onclick=()=>{
  if(pendingCount() || preview) {
    $('openError').textContent='Finish pending edits before upgrading.';
    return;
  }
  openBoard('upgrade',null,{revision:model.revision});
};
for (const op of ['reveal','kicad']) $(op).onclick=()=>api(op).catch(e=>$('openError').textContent=e.message);
$('loadpath').onsubmit = (e) => {
  e.preventDefault();
  openBoard('path', $('path').value.trim().replace(/^"|"$/g, ''));
};
$('closeChanges').onclick = () => $('pcbChanges').close();
$('syncBoard').onclick = () => task('Checking linked footprints and copper...', async () => {
  preview = null;
  preview = await api('draft', {draft:{...makeDraft(), sync_pcb:true}});
  report([preview]);
  const v = preview.validation, rows = $('syncRows');
  rows.replaceChildren();
  const describe = part => part ? [part.value, part.footprint,
    ...Object.entries(part.properties).map(([key,val]) => key+' '+val)].join('\n') : '';
  for (const change of v.pcb_diff) {
    const row = rows.insertRow();
    row.title = change.symbol_id;
    for (const value of [(change.footprint_changed && change.action === 'change' ? 'new footprint' : change.action) + (change.nets_changed ? ' (nets)' : ''),
      change.reference,describe(change.before),describe(change.after)]) row.insertCell().textContent = value;
  }
  $('syncStatus').textContent = v.pcb_diff.length+' linked changes. '+v.unrouted+' unrouted. '+
    (v.allowed ? 'Ready for review and saving.' : savable(v) ? 'It has errors, see Design checks. You can save and fix them later.' : 'Save blocked. See Design checks.');
  $('pcbChanges').showModal();
});
$('fabRules').onclick = async () => {
  const { profiles, problem, file } = await api('fab_profiles').catch((e) => (fail(e), {}));
  if (!profiles) return;
  $('profileName').replaceChildren(...profiles.map((p) =>
    new Option(p.name + (/layer/i.test(p.name) ? '' : ' · ' + p.copper_layers + ' layers') + ' · ' + p.rules_mm.min_track_width.toFixed(2) + ' mm track, ' +
      p.rules_mm.min_clearance.toFixed(2) + ' mm gap · ' + p.finish, p.id)));
  $('profileName').value = model.rules?.fab_profile || 'generic_' + model.layers.filter((l) => l.endsWith('.Cu')).length + 'layer';
  if (!$('profileName').value) $('profileName').selectedIndex = 0;
  $('profileFile').textContent = problem || 'Add your own manufacturer in ' + plainPath(file);
  $('fabSetup').showModal();
};
$('profileCancel').onclick = () => $('fabSetup').close();
$('profileStage').onclick = () => {
  $('fabSetup').close();
  // Choosing a profile here is the user's yes to its layers.
  stageBoard({fab_profile: $('profileName').value, accept: ['layers_added']}, 'Checking fabrication profile…');
};
function stageBoard(options, message, rejectLabel) {
  const run = async () => {
    for (const m of options.moves || []) m.revision = model.revision;
    const result = await api('draft', {draft: {...makeDraft(), ...options}});
    const candidate = await api('agent_candidate', {tx: result.transaction});
    if (candidate.revision !== result.digest) throw Error('This draft was changed on disk. Run the checks again.');
    cancelTool();
    past = [];
    future = [];
    useLayout(candidate);
    preview = {...result, agent: true, copper: true, profileEdit: !!options.fab_profile, rejectLabel, again: run};
    report([result]);
    inspect();
  };
  task(message, run);
}
// Interactive shove from the track tool: the drawn track is committed and
// copper it displaces is rerouted around it in one checked draft.
function shoveLine(path) {
  if (routes.length || pendingCount()) return say('Check or remove pending edits before shoving.');
  const route = routeData(path);
  stageBoard({autoroute: {shove: {route}, passes: 8}}, 'Shoving copper and running KiCad checks...');
}
// Make tracks that climb in tiny steps plain. The checked result is shown before saving.
function straightenTracks() {
  if (pendingCount() || preview?.transaction) return say('Save or discard your edits before straightening tracks.');
  setView(false);
  stageBoard({straighten: true}, 'Straightening tracks and running KiCad checks…');
}
// Put the selected part on the other side of the board, turned over left to right.
$('flip').onclick = () => {
  const p = chosen;
  if (!active(p)) return;
  if (pendingCount()) return say('Save or discard your edits before flipping a part.');
  stageBoard(
    { moves: [{ revision: model.revision, id: p.id, x_nm: nm(p.x), y_nm: nm(p.y), turns: 0, flip: true, tracks: 'keep' }] },
    'Flipping ' + p.ref + ' and running KiCad checks...',
  );
};
// Check the draft, or the saved board when nothing is pending.
// Errors never keep work from being saved, only an outline change that the user
// did not agree to.
const savable = (v) => v.can_save ?? v.allowed;
// What a saved project still has open, such as "5 errors and 12 open connections".
function leftOpen(state) {
  const errors = (state?.drc_errors || 0) + (state?.erc_errors || 0),
    open = state?.unrouted || 0;
  return [errors && errors + (errors === 1 ? ' error' : ' errors'), open && open + (open === 1 ? ' open connection' : ' open connections')]
    .filter(Boolean)
    .join(' and ');
}
async function checkDesign() {
  preview = null;
  $('result').className = '';
  const count = pendingCount();
  preview = count
    ? await api('draft', { draft: makeDraft() })
    : await api('check', { revision: model.revision });
  report({ length: count });
  if (preview.validation.route_feedback?.warnings.length) log('Review sharp bends or off-angle segments in Design checks.');
}
function report(moves) {
  const v = preview.validation;
  const message = v.zones?.reason || (!moves.length
    ? v.baseline_errors + ' existing errors.'
    : v.autoroute && v.unrouted
      ? v.unrouted + ' connections remain unrouted. You can save and route them later.'
    : v.allowed
      ? 'No new errors. Ready to save.' + (v.routing ? ' ' + v.unrouted + ' connections are ' + v.routing + ' yet.' : '')
      : (savable(v) ? '' : 'Save blocked. ') +
        (v.new_or_uncertain.length + (v.erc?.new_or_uncertain.length || 0) + (v.blocking_findings?.length || 0)) +
        ' new or changed errors.' + (savable(v) ? ' You can save and fix them later.' : ''));
  $('result').className = (moves.length ? v.allowed : !v.baseline_errors) ? 'good' : 'bad';
  $('result').textContent = message;
  log(message, $('result').className);
  switchTab('issues');
}
$('fabClose').onclick = () => $('fabReceipt').close();
let fabAccept = [];
$('manufacture').onclick = () => {
  fabAccept = [];
  $('fabIssues').replaceChildren();
  $('fabCreate').textContent = 'Create files';
  $('fabExport').showModal();
};
$('fabCancel').onclick = () => $('fabExport').close();
$('fabCreate').onclick = () => {
  const outputs = [...$('fabExport').querySelectorAll('input:checked')].map((i) => i.value);
  $('fabExport').close();
  task('Checking the saved project and generating manufacturing files…', async () => {
    const result = await api('manufacture', { revision: model.revision, accept: fabAccept, outputs });
    if (result.needs_acceptance) {
      // Findings that are a matter of judgement: the user decides.
      fabAccept = [...fabAccept, ...result.needs_acceptance];
      $('fabIssues').replaceChildren(
        el('p', 'The board passes the electrical checks. Please look at these points first:'),
        ...result.issues.map((i) => el('p', issueText(i), 'issue')),
      );
      $('fabCreate').textContent = 'Accept and create files';
      $('fabExport').showModal();
      return;
    }
    preview = { validation: result.validation };
    switchTab('issues');
    const v = result.validation;
    $('fabDetails').textContent = result.files.length + ' files · 0 DRC errors · 0 unrouted · ' +
      (v.candidate_warnings_or_exclusions + v.erc.candidate_warnings_or_exclusions) +
      ' warnings or exclusions · ' + v.polarity.length + ' polarity warnings · ' +
      (v.advisories || []).length + ' electrical advisories · ' + (v.bom_warnings || []).length + ' BOM warnings. ' +
      (v.fab_profile ? v.fab_profile.copper_layers + ' layers · ' + v.fab_profile.finish : 'No generic profile selected.') +
      ' Review Design checks for details.';
    $('fabPath').textContent = 'Written beside the project: ' + result.output.replace(/^\\\\\?\\([A-Za-z]:)/, '$1');
    $('fabSave').dataset.zip = result.output;
    $('fabSaved').textContent = '';
    $('fabReceipt').showModal();
    log('Generated ' + $('fabPath').textContent);
    // Automated runs (navigator.webdriver) skip the native dialog, which would block the session.
    if (!navigator.webdriver) await saveFab().catch((e) => log('Save a copy: ' + e.message, 'bad'));
  });
};
// Ask where to keep a copy of the ZIP; the original stays beside the project with its receipts.
async function saveFab() {
  const zip = $('fabSave').dataset.zip;
  if (!zip) return;
  const r = await api('fab_save', { path: zip });
  if (r.saved) {
    $('fabSaved').textContent = 'Copy saved to ' + r.saved;
    log('Saved manufacturing ZIP copy to ' + r.saved, 'good');
  }
}
$('fabSave').onclick = () => saveFab().catch(fail);
$('save').onclick = () =>
  task('Checking and saving project…', async () => {
    // Other project files changed since this proposal was checked: check it again.
    if (preview?.outdated) {
      const { again } = preview;
      clearDraft();
      await again();
      if (!savable(preview.validation)) return;
    }
    // Reuse the checks when they were made for exactly this draft.
    if (!preview?.transaction || !savable(preview.validation)) {
      await checkDesign();
      if (!savable(preview.validation)) return;
    }
    const checked = preview.validation;
    const out = await api('transaction', {
      transaction: preview.transaction,
      digest: preview.digest,
      action: 'commit',
    });
    if (out.in_place) {
      clearTimeout(saveTimer);
      await api('draft_discard');
      showModel(await api('load'),'live',true);
      if (!following) resetChat();
      const left = leftOpen(checked.state);
      log('Saved ' + model.board + (left && ' with ' + left + '. Design checks lists them'), checked.allowed ? 'good' : 'bad');
      if (!checked.allowed) {
        // Keep the errors in view. They still have to be fixed.
        preview = { validation: checked };
        $('result').className = 'bad';
        $('result').textContent = 'Saved with ' + left + '. Manufacturing needs a board without them.';
        switchTab('issues');
      }
      return;
    }
    preview.published = true;
    $('destination').textContent =
      out.output.startsWith(String.fromCharCode(92, 92, 63, 92)) && out.output[5] === ':'
        ? out.output.slice(4)
        : out.output;
    const dest = out.output + (out.output.includes('\\') ? '\\' : '/') + model.board;
    $('reopen').onclick = () => {
      $('receipt').close();
      openBoard('path', dest);
    };
    $('receipt').showModal();
    exportedTo = out.output;
    saveNow();
    log('Exported ' + out.output, 'good');
    $('result').textContent = 'Copy exported. You are still editing the original draft.';
  });
$('close').onclick = () => $('receipt').close();

const agentNote = {
  new: 'Not connected',
  connected: 'Connected',
  off: 'Connected, but turned off in the agent',
};
// Ticked at first: every agent that does not start this copy yet.
async function showAgents() {
  const { agents } = await api('agents');
  const list = $('agentList');
  list.replaceChildren();
  for (const a of agents) {
    const row = document.createElement('label');
    const box = document.createElement('input');
    const name = document.createElement('b');
    const note = document.createElement('small');
    box.type = 'checkbox';
    box.value = a.id;
    box.checked = ['new', 'other', 'connected'].includes(a.state);
    box.disabled = a.state === 'connected' || a.state === 'unreadable';
    name.textContent = a.name;
    note.textContent =
      agentNote[a.state] ||
      (a.state === 'other'
        ? 'Uses another copy: ' + a.detail
        : a.state === 'pinned'
          ? 'Always opens one project: ' + a.detail
          : 'Not changed: ' + a.detail + '. Add CircuitForge by hand with the settings below.');
    row.title = a.file;
    row.className = a.state;
    row.append(box, name, note);
    list.append(row);
  }
  if (!agents.length) {
    list.textContent = 'No coding agents found on this computer. Install one, or use the settings below.';
    $('otherAgent').open = true;
  }
  markAgents(agents);
  countAgents();
}
function countAgents() {
  const n = document.querySelectorAll('#agentList input:checked:enabled').length;
  $('connectAgents').disabled = !n;
  $('connectAgents').textContent = n
    ? 'Connect ' + n + (n === 1 ? ' agent' : ' agents')
    : document.querySelector('#agentList .connected') && !document.querySelector('#agentList input:enabled')
      ? 'All connected'
      : 'Connect';
}
// A dot on the button when an agent still starts another copy, such as an old version.
function markAgents(agents) {
  const old = agents.filter((a) => a.state === 'other').map((a) => a.name);
  $('mcp').classList.toggle('attention', old.length > 0);
  $('mcp').title = old.length
    ? old.join(', ') + (old.length === 1 ? ' uses' : ' use') + ' another copy of CircuitForge. Click to update.'
    : 'Let Claude, Codex, Cursor and other coding agents work on this project';
}
api('agents').then((r) => markAgents(r.agents), () => {});

// The Update button shows only while our releases hold a newer version than this one.
let release = {};
let updating = false;
async function lookForUpdate() {
  if (updating) return;
  try {
    release = await api('update');
  } catch {
    return; // Offline or no answer: keep what is known.
  }
  $('updateApp').hidden = !release.version;
  $('updateApp').title = release.version ? 'CircuitForge ' + release.version + ' is out' : '';
}
lookForUpdate();
// Setup opened this window after an update.
api('updated').then(({ version, agents_closed }) => {
  if (!version) return;
  $('updatedText').textContent = 'CircuitForge was updated to ' + version;
  $('updatedAgents').textContent = agents_closed ? 'Restart your agents to connect them again.' : '';
  $('updatedBar').hidden = false;
}, () => {});
$('updatedClose').onclick = () => ($('updatedBar').hidden = true);
setInterval(lookForUpdate, 6 * 3600 * 1000);
$('updateApp').onclick = () => {
  $('updateTitle').textContent = 'CircuitForge ' + release.version + ' is out';
  $('updateText').textContent =
    'You have ' + release.current + '. ' +
    (release.install
      ? 'CircuitForge downloads the update, restarts and opens your project again.'
      : 'This copy cannot update itself. Get the new one from the release page.');
  $('updateNotes').textContent = release.notes;
  $('updateNotes').hidden = !release.notes;
  $('updateStatus').textContent = '';
  $('updateNow').textContent = release.install ? 'Update now' : 'Open release page';
  $('updateDlg').showModal();
};
$('updateLater').onclick = () => $('updateDlg').close();
// Setup closes the window after the download, so the dialog stays until then.
$('updateDlg').oncancel = (e) => updating && e.preventDefault();
$('updateNow').onclick = async () => {
  if (!release.install) {
    window.open(release.page, '_blank', 'noopener');
    $('updateDlg').close();
    return;
  }
  if (busy || unsavedCount()) {
    $('updateStatus').textContent = busy
      ? 'Wait until the current check is done.'
      : 'Save or discard your changes first.';
    return;
  }
  const status = (text) => ($('updateStatus').textContent = text);
  const bar = $('updateBar');
  updating = true;
  $('updateNow').disabled = $('updateLater').disabled = true;
  bar.hidden = false;
  bar.value = 0;
  status('Downloading…');
  let installing = false;
  const timer = setInterval(async () => {
    try {
      const now = await api('update_progress');
      if (!updating) return;
      installing = now.installing;
      if (installing) {
        bar.removeAttribute('value'); // A moving bar: setup shows its own progress.
        status('Installing… Windows may ask for your permission. CircuitForge then restarts by itself.');
      } else if (now.bytes) {
        bar.value = Math.min(100, Math.round((now.bytes / release.bytes) * 100));
        status('Downloading… ' + bar.value + '%');
      }
    } catch {}
  }, 500);
  try {
    // Setup closes CircuitForge, so an answer means that it was not installed.
    savedView = '';
    saveView();
    await api('update_install');
  } catch (e) {
    // In a browser window the page outlives the program.
    if (installing && e instanceof TypeError) return window.close();
    status(e.message.replace(/\.?$/, '.'));
  } finally {
    clearInterval(timer);
    updating = false;
    bar.hidden = true;
    $('updateNow').disabled = $('updateLater').disabled = false;
  }
};
$('agentList').onchange = countAgents;
// The agents dialog and the introduction share one panel. It moves to where it is needed.
async function placeAgents(host) {
  const info = await api('mcp_info');
  $('mcpJson').value = JSON.stringify(info.config, null, 2);
  $('mcpCopy').textContent = 'Copy config';
  $('connectionStatus').textContent = '';
  $('otherAgent').open = false;
  host.append($('agentPanel'));
  await showAgents();
}
$('mcp').onclick = async () => {
  try {
    await placeAgents($('mcpDlg').querySelector('.agentHost'));
    $('mcpDlg').showModal();
  } catch (e) {
    alert(e.message);
  }
};
$('connectAgents').onclick = async () => {
  const ids = [...document.querySelectorAll('#agentList input:checked:enabled')].map((b) => b.value);
  $('connectAgents').disabled = true;
  try {
    const { results } = await api('connect', { agents: ids });
    const names = (failed) => results.filter((r) => !!r.error === failed);
    const done = names(false).map((r) => r.name);
    $('connectionStatus').textContent = [
      done.length ? 'Connected ' + done.join(', ') + '. Restart ' + (done.length === 1 ? 'it' : 'them') + ' to finish.' : '',
      ...names(true).map((r) => r.name + ' was not changed: ' + r.error + '.'),
    ]
      .filter(Boolean)
      .join(' ');
    await showAgents();
  } catch (e) {
    $('connectionStatus').textContent = e.message;
    countAgents();
  }
};
$('mcpCopy').onclick = async () => {
  $('mcpJson').select();
  try {
    await navigator.clipboard.writeText($('mcpJson').value);
  } catch {
    document.execCommand('copy');
  }
  $('mcpCopy').textContent = 'Copied';
};
$('mcpClose').onclick = () => $('mcpDlg').close();

$('reject').onclick = () =>
  task('Rejecting proposal…', async () => {
    await api('transaction', { transaction: preview.transaction, action: 'abort' });
    clearDraft();
    log('Rejected agent proposal');
    switchTab('activity');
  });
function readERC(offset = 0) {
  task('Checking saved schematic…', async () => {
    const data = await api('erc', { revision: model.revision, offset });
    if (offset) data.items = electrical.items.concat(data.items);
    electrical = data;
    switchTab('erc');
    document.querySelector('.bottom').classList.add('large');
    if (offset) $('events').scrollTop = $('events').children[offset]?.offsetTop || 0;
  });
}
$('erc').onclick = () => readERC();

// Window controls. In CircuitForge's own window (WebView2) the page is the
// whole frame and talks to the window through window.ipc; in a browser app
// window (fallback) the server acts for its own window through /window.
const nativeWindow = !!window.ipc?.postMessage;
async function windowCommand(action) {
  if (nativeWindow) {
    window.ipc.postMessage(action);
    return { ok: true };
  }
  const res = await fetch('/window', {
    method: 'POST',
    headers: { 'X-Session': key, 'Content-Type': 'application/json' },
    body: JSON.stringify({
      action, title: document.title,
      inner: [Math.round(innerWidth * devicePixelRatio), Math.round(innerHeight * devicePixelRatio)],
    }),
  });
  const r = res.ok ? await res.json() : { ok: false };
  if (r.retry) {
    await new Promise((done) => setTimeout(done, 250));
    return windowCommand(action);
  }
  if ('maximized' in r) showMaximized(r.maximized);
  return r;
}
function showMaximized(on) {
  // Browser fallback: its own title bar (with its own buttons) shows whenever
  // the window is not frameless-maximized, so show these only when it is hidden.
  if (windowApp && !nativeWindow) $('winctl').hidden = !on;
  document.body.classList.toggle('maximized', on);
  $('winMax').title = $('winMax').ariaLabel = on ? 'Restore' : 'Maximize';
  $('winMaxIcon').setAttribute('d', on ? 'M2.5 4.5h7v7h-7z M4.5 4.5V2.5h7v7h-2' : 'M2.5 2.5h9v9h-9z');
  $('winMax').dataset.on = on ? '1' : '';
}
window.cfWindowState = showMaximized;
const toggleMaximize = () => windowCommand(nativeWindow ? 'toggle' : $('winMax').dataset.on ? 'restore' : 'maximize');
let windowApp = false;
if (nativeWindow) {
  windowApp = true;
  $('winctl').hidden = false;
  document.body.classList.add('native');
  // Resize edges around the frameless window (hidden while maximized).
  for (const d of ['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw']) {
    const edge = el('div', '', 'edge ' + d);
    edge.onpointerdown = (e) => { if (e.button === 0) { e.preventDefault(); windowCommand('resize:' + d); } };
    document.body.append(edge);
  }
  // The header is the title bar: drag to move, double-click to maximize.
  let lastDown = 0;
  document.querySelector('header').addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || e.target.closest('button,input,select,a,label,#file,#dirty')) return;
    const now = e.timeStamp;
    if (now - lastDown < 400) { lastDown = 0; toggleMaximize(); return; }
    lastDown = now;
    windowCommand('drag');
  });
  windowCommand('state');
} else {
  windowCommand('status').then((s) => {
    windowApp = !!s.app;
    // Open maximized without the browser title bar once the title is set.
    if (!s.app) return;
    let tries = 0;
    const first = () => windowCommand('maximize').then((r) => { if (!r.ok && ++tries < 12) setTimeout(first, 300); });
    setTimeout(first, 300);
  }).catch(() => {});
  // The browser's Maximize (button or title bar double-click) becomes the frameless view.
  let stateTimer = 0;
  addEventListener('resize', () => {
    if (!windowApp) return;
    clearTimeout(stateTimer);
    stateTimer = setTimeout(() => windowCommand('state').then((r) => { if (r.zoomed) windowCommand('maximize'); }), 200);
  });
  document.querySelector('header').ondblclick = (e) => {
    if (!$('winctl').hidden && !e.target.closest('button,input,select,a')) toggleMaximize();
  };
}
$('winMin').onclick = () => windowCommand('minimize');
$('winMax').onclick = toggleMaximize;
const unsavedCount = () => pendingCount() || preview?.validation?.pcb_diff?.length || 0;
$('winClose').onclick = () => {
  const n = unsavedCount();
  if (n && !confirm(`Close CircuitForge? ${n} draft change${n === 1 ? '' : 's'} not saved will be lost.`)) return;
  windowCommand('close').then((r) => { if (!r.ok) window.close(); }).catch(() => window.close());
};

// Resizable panels: drag the edges between the side panels, canvas and log.
(() => {
  const main = document.querySelector('main');
  const bottom = document.querySelector('.bottom');
  const left = document.querySelector('aside.left');
  const right = document.querySelector('aside.right');
  const chat = document.querySelector('aside.chatpane');
  const shown = (e) => e && !e.hidden && e.offsetWidth > 0;
  const rightPane = () => (shown(chat) ? chat : right);
  function place() {
    const m = main.getBoundingClientRect();
    const lg = $('leftGutter'), rg = $('rightGutter');
    // Write only on change: writing an attribute again would re-trigger observers.
    const set = (g, show, x) => {
      if (g.hidden === show) g.hidden = !show;
      const left = Math.round(x) + 'px';
      if (show && g.style.left !== left) g.style.left = left;
    };
    set(lg, shown(left), left.getBoundingClientRect().right - m.left);
    const r = rightPane();
    set(rg, shown(r), r.getBoundingClientRect().left - m.left);
  }
  let queued = 0;
  const later = () => { if (!queued) queued = requestAnimationFrame(() => { queued = 0; place(); }); };
  const ro = new ResizeObserver(later);
  for (const e of [main, left, right, chat]) ro.observe(e);
  // Panels appear and disappear through their own hidden attribute or main's class.
  const mo = new MutationObserver(later);
  mo.observe(main, { attributes: true, attributeFilter: ['class'] });
  for (const e of [left, right, chat]) mo.observe(e, { attributes: true, attributeFilter: ['hidden'] });
  function drag(gutter, kind, apply) {
    gutter.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      gutter.setPointerCapture(e.pointerId);
      gutter.classList.add('dragging');
      document.body.classList.add('resizing', kind);
      const move = (ev) => { apply(ev); later(); };
      const up = () => {
        gutter.releasePointerCapture(e.pointerId);
        gutter.classList.remove('dragging');
        document.body.classList.remove('resizing', kind);
        gutter.removeEventListener('pointermove', move);
        gutter.removeEventListener('pointerup', up);
        gutter.removeEventListener('pointercancel', up);
      };
      gutter.addEventListener('pointermove', move);
      gutter.addEventListener('pointerup', up);
      gutter.addEventListener('pointercancel', up);
    });
  }
  const clamp = (v, lo, hi) => Math.round(Math.max(lo, Math.min(hi, v)));
  drag($('leftGutter'), 'gx', (e) => {
    const w = clamp(e.clientX - main.getBoundingClientRect().left, 160, innerWidth * 0.4);
    main.style.setProperty('--left-w', w + 'px');
  });
  drag($('rightGutter'), 'gx', (e) => {
    const w = clamp(main.getBoundingClientRect().right - e.clientX, 220, innerWidth * 0.5);
    main.style.setProperty(shown(chat) ? '--chat-w' : '--right-w', w + 'px');
  });
  drag($('bottomGutter'), 'gy', (e) => {
    const article = bottom.parentElement.getBoundingClientRect();
    const h = clamp(article.bottom - e.clientY, 72, article.height - 160);
    bottom.classList.remove('large');
    bottom.style.setProperty('--bottom-h', h + 'px');
  });
  // Double-click an edge to restore its default size.
  $('leftGutter').ondblclick = () => { main.style.removeProperty('--left-w'); };
  $('rightGutter').ondblclick = () => { main.style.removeProperty(shown(chat) ? '--chat-w' : '--right-w'); };
  $('bottomGutter').ondblclick = () => { bottom.style.removeProperty('--bottom-h'); };
  addEventListener('resize', later);
  place();
})();
