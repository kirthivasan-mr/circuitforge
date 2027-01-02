'use strict';
// Voltages, currents and heat of the saved schematic at rest. KiCad's ngspice
// calculates them (src/project/spice.rs). What the schematic does not say is
// asked for here and kept with the project.
let simulated = null; // { design, ...result }
const simNow = () => (simulated?.design === model?.design ? simulated : null);
// 0.0036 A reads 3.6 mA.
function si(v, unit) {
  if (!v) return '0 ' + unit;
  const [k, p] = [[1, ''], [1e3, 'm'], [1e6, 'µ'], [1e9, 'n']].find(([k]) => Math.abs(v) * k >= 1) || [1e9, 'n'];
  return +(v * k).toPrecision(3) + ' ' + p + unit;
}
async function simulate(conditions) {
  const result = await api('simulate', { revision: model.revision, conditions });
  simulated = { ...result, design: model.design };
  const n = result.findings?.length || 0;
  log(
    result.problem ? 'Simulation: ' + result.problem : 'Simulation: ' + (n ? n + (n === 1 ? ' problem' : ' problems') : 'no problems') + ' in the saved schematic',
    n ? 'bad' : result.problem ? '' : 'good',
  );
  switchTab('simulation');
}
function openSimulation() {
  switchTab('simulation');
  if (canSimulate() && !simNow()) task('Calculating the circuit…', () => simulate());
}
const canSimulate = () => !!model?.schematics?.length && !busy && !following && !viewerSession;
function listSimulation(row, box) {
  const s = simNow(),
    ask = el('button', 'Supplies and loads…');
  ask.id = 'simAsk';
  ask.disabled = !canSimulate();
  ask.onclick = askConditions;
  if (!s) return void row('Simulation', model?.schematics?.length ? 'Click the tab again to calculate voltages and currents of the saved schematic.' : 'This project has no schematic.');
  box.append(ask);
  if (sheetChanges().length) row('Saved schematic', 'Unsaved changes are not part of this result.');
  if (s.problem) return void row('Not calculated', s.problem, 'bad');
  const jump = (line, ref) => (line.onclick = () => select(parts.find((p) => p.ref === ref), true)),
    doubt = (v) => (v.depends_on ? ' · only if ' + v.depends_on.join(', ') + ' does nothing there' : '');
  for (const f of s.findings) {
    const line = row(f.reference || f.net, f.message, 'bad');
    if (f.reference && !sch && parts.some((p) => p.ref === f.reference)) jump(line, f.reference);
  }
  if (!s.findings.length) row('Ratings', 'No part is over its rating in this calculation.', 'good');
  for (const v of s.supplies) row(v.supply, v.v + ' V gives ' + si(v.a, 'A') + ', ' + si(v.power_w, 'W'));
  for (const l of s.loads) row(l.pin, 'takes ' + si(l.a, 'A'));
  if (s.needs.length) row('State for more', s.needs.join(' · '));
  if (s.not_modelled.length) row('Not simulated', s.not_modelled.map((p) => p.reference + ' ' + p.value).join(', '));
  for (const p of s.parts) row(p.reference, si(p.v, 'V') + ' · ' + si(p.a, 'A') + ' · ' + si(p.power_w, 'W') + doubt(p));
  for (const n of s.nets) row(n.net, si(n.v, 'V') + doubt(n));
  if (s.unknown_nets.length) row('Unknown nets', s.unknown_nets.join(', '));
  if (s.assumed.length) row('Assumed', s.assumed.join(' · '));
  row('Note', 'Estimates at rest with simple models. Compare important values with the datasheets.');
}

const SIM_KINDS = {
  net_v: ['Voltage of a net', 'V', 'nets'],
  pin_a: ['Current into a pin', 'mA', 'pins'],
  pin_v: ['Voltage at an output pin', 'V', 'pins'],
  forward_v: ['Diode voltage at 10 mA', 'V', 'diodes'],
  open: ['Switch is open', '', 'switches'],
};
const simDialog = (() => {
  const dlg = el('dialog');
  dlg.id = 'simDlg';
  dlg.setAttribute('aria-labelledby', 'simTitle');
  const title = el('h2', 'Supplies and loads'),
    about = el('p', 'Say what the schematic does not: what feeds it, what the chips take and which outputs are on. Nets such as +3V3 supply their voltage by themselves, and switches count as closed.'),
    list = el('div', '', 'simRows'),
    add = el('button', 'Add'),
    note = el('p', '', 'simNote'),
    ends = el('div', '', 'ends'),
    cancel = el('button', 'Cancel'),
    go = el('button', 'Calculate', 'primary');
  title.id = 'simTitle';
  add.id = 'simAdd';
  go.id = 'simGo';
  note.setAttribute('role', 'status');
  cancel.onclick = () => dlg.close();
  ends.append(cancel, go);
  dlg.append(title, about, list, add, note, ends);
  document.body.append(dlg);
  return { dlg, list, add, note, go };
})();
function simRow(names, kind, target, value) {
  const line = el('div', '', 'simRow'),
    what = el('select'),
    where = el('select'),
    amount = el('input'),
    unit = el('span'),
    gone = el('button', '×');
  what.setAttribute('aria-label', 'Kind');
  where.setAttribute('aria-label', 'Net, pin or part');
  amount.setAttribute('aria-label', 'Value');
  amount.type = 'number';
  amount.step = 'any';
  gone.title = 'Remove this line';
  for (const [k, [text, , list]] of Object.entries(SIM_KINDS)) if (names[list].length) what.add(new Option(text, k));
  const fill = () => {
    const [, sign, list] = SIM_KINDS[what.value];
    where.replaceChildren(
      ...names[list].map((n) => (n.pin ? new Option(n.pin + (n.name ? ' ' + n.name.split('_')[0] : '') + ' · ' + n.net, n.pin) : new Option(n, n))),
    );
    unit.textContent = sign;
    amount.hidden = !sign;
  };
  what.value = kind;
  fill();
  what.onchange = fill;
  // A pin may have been stated by its name.
  if (target) {
    if (![...where.options].some((o) => o.value === target)) where.add(new Option(target, target));
    where.value = target;
  }
  if (value != null) amount.value = kind === 'pin_a' ? +(value * 1000).toPrecision(6) : value;
  gone.onclick = () => line.remove();
  line.append(what, where, amount, unit, gone);
  line.read = () => ({ kind: what.value, target: where.value, value: amount.hidden ? null : amount.valueAsNumber });
  return line;
}
function askConditions() {
  task('Reading nets and pins…', async () => {
    const names = await api('simulation_names', { revision: model.revision }),
      given = simNow()?.conditions || {},
      { dlg, list, add, note, go } = simDialog;
    note.textContent = '';
    list.replaceChildren();
    for (const kind of Object.keys(SIM_KINDS))
      for (const [target, value] of Array.isArray(given[kind]) ? given[kind].map((r) => [r, null]) : Object.entries(given[kind] || {}))
        list.append(simRow(names, kind, target, value));
    const fresh = () => list.append(simRow(names, 'net_v', names.nets.find((n) => /VBUS|VCC|VDD|VIN|VBAT/i.test(n) && !list.textContent.includes(n))));
    if (!list.children.length) fresh();
    add.onclick = fresh;
    list.oninput = () => (note.textContent = '');
    go.onclick = () => {
      const out = { net_v: {}, pin_v: {}, pin_a: {}, forward_v: {}, open: [] };
      for (const line of list.children) {
        const { kind, target, value } = line.read();
        if (kind === 'open') out.open.push(target);
        else if (!Number.isFinite(value)) return (note.textContent = 'Enter a value for ' + target + ', or remove its line.');
        else if (target in out[kind]) return (note.textContent = target + ' is stated twice.');
        else out[kind][target] = kind === 'pin_a' ? value / 1000 : value;
      }
      dlg.close();
      task('Calculating the circuit…', () => simulate(out));
    };
    dlg.showModal();
  });
}
$('simulation').onclick = openSimulation;
