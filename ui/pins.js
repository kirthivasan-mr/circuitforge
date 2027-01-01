'use strict';
// The pin inspector: the electrical type of each pin, which the schematic check
// (ERC) compares. A change is a draft edit like any other. It holds for every part
// with the same symbol in this project, and the library stays as it is.
const PIN_TYPES = {
  input: 'Input',
  output: 'Output',
  bidirectional: 'Bidirectional',
  tri_state: 'Tri-state',
  passive: 'Passive',
  free: 'Free',
  unspecified: 'Unspecified',
  power_in: 'Power input',
  power_out: 'Power output',
  open_collector: 'Open collector',
  open_emitter: 'Open emitter',
  no_connect: 'Unconnected',
};
const pinTypeName = (type) => PIN_TYPES[type] || type;
const pinDialog = (() => {
  const dlg = el('dialog');
  dlg.id = 'pinDlg';
  dlg.setAttribute('aria-labelledby', 'pinTitle');
  const title = el('h2');
  title.id = 'pinTitle';
  const scope = el('p'),
    filter = el('input'),
    box = el('div', '', 'importPins'),
    table = el('table'),
    head = table.createTHead().insertRow(),
    rows = table.createTBody(),
    status = el('p'),
    ends = el('div', '', 'ends'),
    cancel = el('button', 'Cancel'),
    go = el('button', 'Apply', 'primary');
  filter.id = 'pinFilter';
  filter.placeholder = 'Find a pin by number, name or type';
  filter.setAttribute('aria-label', filter.placeholder);
  for (const text of ['Pin', 'Name', 'Electrical type', 'In the library']) head.append(el('th', text));
  box.append(table);
  status.id = 'pinStatus';
  status.setAttribute('role', 'status');
  cancel.id = 'pinCancel';
  cancel.onclick = () => dlg.close();
  go.id = 'pinApply';
  ends.append(cancel, go);
  dlg.append(title, scope, filter, box, status, ends);
  document.body.append(dlg);
  return { dlg, title, scope, filter, rows, status, go };
})();
async function inspectPins() {
  const part = symbol;
  if (!part || part.ref.startsWith('#')) return say('Select a part on the schematic first.');
  const { dlg, title, scope, filter, rows, status, go } = pinDialog,
    lib = part.lib,
    def = defFor(part),
    users = [...new Set(docs.flatMap((d) => d.symbols.filter((p) => p.lib === lib).map((p) => p.ref)))].sort((a, b) =>
      a.localeCompare(b, 'en', { numeric: true }),
    );
  const pins = [...new Map((def?.pins || []).map((k) => [k.number, k])).values()].sort((a, b) =>
    a.number.localeCompare(b.number, 'en', { numeric: true }),
  );
  let library = {};
  try {
    const { changed } = await api('pin_types');
    library = Object.fromEntries(changed.filter((c) => c.symbol === lib).map((c) => [c.pin, c.library_type]));
  } catch (e) {
    log('The library types could not be read: ' + e.message);
  }
  if (symbol !== part) return;
  title.textContent = 'Pins of ' + part.ref;
  scope.textContent =
    (users.length > 1 ? 'A change applies to all ' + users.length + ' parts with this symbol: ' + users.join(', ') + '. ' : '') +
    'Changes hold for this project only. Check the type in the datasheet, because a wrong type can hide a real error.';
  const wanted = {};
  const refresh = () => {
    const n = Object.keys(wanted).length,
      differ = pins.filter((k) => (wanted[k.number] || pinType(lib, k)) !== (library[k.number] || k.electrical_type)).length;
    status.textContent = differ ? differ + (differ === 1 ? ' pin differs' : ' pins differ') + ' from the library.' : 'All pins are as in the library.';
    go.disabled = !n || busy || following || !!generated;
  };
  rows.replaceChildren();
  for (const k of pins) {
    const now = pinType(lib, k),
      original = library[k.number] || k.electrical_type,
      used = k.alternates?.find((a) => a.name === part.alternates?.[k.number]),
      tr = rows.insertRow(),
      select = el('select'),
      back = el('button', pinTypeName(original));
    tr.insertCell().textContent = k.number;
    tr.insertCell().textContent = used ? used.name : k.name === '~' ? '' : k.name;
    for (const [type, name] of Object.entries(PIN_TYPES)) select.add(new Option(name, type));
    select.value = used ? used.electrical_type : now;
    select.dataset.pin = k.number;
    select.setAttribute('aria-label', 'Type of pin ' + k.number);
    back.title = 'Use the type from the library';
    const mark = () => {
      tr.classList.toggle('changed', !used && select.value !== original);
      back.disabled = !!used || select.value === original;
    };
    if (used) {
      select.disabled = true;
      select.title = 'This pin uses its function ' + used.name + ', which has its own type.';
    }
    select.onchange = () => {
      if (select.value === now) delete wanted[k.number];
      else wanted[k.number] = select.value;
      mark();
      refresh();
    };
    back.onclick = () => {
      select.value = original;
      select.onchange();
    };
    tr.insertCell().append(select);
    tr.insertCell().append(back);
    mark();
  }
  filter.value = '';
  filter.oninput = () => {
    const q = filter.value.trim().toLowerCase();
    for (const tr of rows.rows) {
      const select = tr.querySelector('select'),
        text = [tr.cells[0].textContent, tr.cells[1].textContent, pinTypeName(select.value)].join(' ').toLowerCase();
      tr.hidden = !text.includes(q);
    }
  };
  go.onclick = () => {
    const list = Object.entries(wanted);
    commitEdit('Changed the type of ' + part.ref + ' pin ' + list.map(([n]) => n).join(', '), () => {
      const next = { ...pinTypes[lib] };
      for (const [number, type] of list) {
        if (type === pins.find((k) => k.number === number).electrical_type) delete next[number];
        else next[number] = type;
      }
      pinTypes = { ...pinTypes, [lib]: next };
    });
    dlg.close();
    inspect();
  };
  refresh();
  dlg.showModal();
}
