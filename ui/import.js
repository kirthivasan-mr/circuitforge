'use strict';
// Import a downloaded symbol and footprint into the project.
const importDialog = (() => {
  const dlg = el('dialog');
  dlg.id = 'importDlg';
  dlg.setAttribute('aria-labelledby', 'importTitle');
  const title = el('h2', 'Import a part');
  title.id = 'importTitle';
  const form = el('form');
  form.id = 'importForm';
  const fields = {};
  for (const [kind, label, hint] of [
    ['symbol', 'Symbol', 'C:\\Downloads\\part.kicad_sym'],
    ['footprint', 'Footprint', 'C:\\Downloads\\part.kicad_mod'],
    ['model', '3D model (optional)', 'C:\\Downloads\\part.step'],
  ]) {
    const row = el('div', '', 'importRow'),
      name = el('label', label),
      input = el('input'),
      browseFile = el('button', 'Browse…');
    input.id = 'import-' + kind;
    name.htmlFor = input.id;
    input.placeholder = hint;
    input.spellcheck = false;
    input.onchange = () => readImport();
    browseFile.type = 'button';
    browseFile.onclick = async () => {
      try {
        const { path } = await api('pick_part', { kind });
        if (!path) return;
        input.value = path;
        readImport();
      } catch (e) {
        importNote(e.message);
      }
    };
    row.append(name, input, browseFile);
    form.append(row);
    fields[kind] = input;
  }
  const report = el('div');
  report.id = 'importReport';
  report.setAttribute('aria-live', 'polite');
  const ends = el('div', '', 'ends'),
    go = el('button', 'Import', 'primary'),
    cancel = el('button', 'Cancel');
  go.id = 'importGo';
  cancel.id = 'importCancel';
  cancel.type = 'button';
  cancel.onclick = () => dlg.close();
  go.disabled = true;
  ends.append(cancel, go);
  form.append(report, ends);
  dlg.append(title, el('p', 'Choose the KiCad files of one part. They are copied into this project, and your own files stay as they are.'), form);
  document.body.append(dlg);
  form.onsubmit = (e) => {
    e.preventDefault();
    if (!go.disabled) saveImport();
  };
  return { dlg, fields, report, go };
})();
let importTicket = 0,
  importPick = '',
  importName = '';
const importInput = (write) => ({
  ...Object.fromEntries(Object.entries(importDialog.fields).map(([kind, input]) => [kind, input.value.trim()])),
  pick: importPick,
  name: importName,
  write,
});
function importNote(message, cls = 'bad') {
  importDialog.go.disabled = true;
  importDialog.report.replaceChildren(el('p', message, cls));
}
// Every change of a field reads the files again and shows what would be written.
async function readImport() {
  const { fields, go } = importDialog,
    ticket = ++importTicket;
  go.disabled = true;
  if (!fields.symbol.value.trim() || !fields.footprint.value.trim()) return importNote('Choose a symbol and a footprint.', '');
  importNote('Reading the files…', '');
  try {
    const r = await api('import_part', importInput(false));
    if (ticket === importTicket) showImport(r);
  } catch (e) {
    if (ticket === importTicket) importNote(e.message);
  }
}
function showImport(r) {
  const { report, go } = importDialog;
  report.replaceChildren();
  if (r.symbols.length > 1) {
    const label = el('label', 'Symbol in this file'),
      select = el('select');
    select.id = 'importPick';
    select.append(...r.symbols.map((s) => new Option(s)));
    select.value = r.symbol;
    select.onchange = () => {
      importPick = select.value;
      importName = '';
      readImport();
    };
    label.append(select);
    report.append(label);
  }
  const label = el('label', 'Library name'),
    name = el('input');
  name.id = 'importName';
  name.maxLength = 80;
  name.value = r.name;
  name.onchange = () => {
    importName = name.value.trim();
    readImport();
  };
  label.append(name);
  report.append(label);
  if (r.description) report.append(el('p', r.description));
  const table = el('table'),
    head = table.createTHead().insertRow(),
    body = table.createTBody();
  for (const text of ['Pin', 'Name', 'Pad']) head.append(el('th', text));
  const row = (cells, bad) => {
    const tr = body.insertRow();
    if (bad) tr.className = 'bad';
    for (const text of cells) tr.insertCell().textContent = text;
  };
  // Mismatches first, so they are seen without scrolling.
  for (const p of [...r.pins].sort((a, b) => a.pad - b.pad)) row([p.number, p.name === '~' ? '' : p.name, p.pad ? p.number : 'missing'], !p.pad);
  for (const pad of r.extra) row(['missing', '', pad], true);
  const box = el('div', '', 'importPins');
  box.append(table);
  report.append(box);
  for (const text of r.problems) report.append(el('p', text, 'bad'));
  for (const text of r.notes) report.append(el('p', text));
  if (r.ready) report.append(el('p', 'All ' + r.pins.length + ' pins have a pad. Compare the pin names with the datasheet, because only the numbers are checked.', 'good'));
  go.disabled = !r.ready;
}
async function saveImport() {
  const { dlg, go } = importDialog;
  ++importTicket;
  go.disabled = true;
  let done;
  try {
    done = await api('import_part', importInput(true));
  } catch (e) {
    return importNote(e.message);
  }
  dlg.close();
  log('Imported ' + done.lib, 'good');
  try {
    // Only library files are new, so the draft stays and the new revision is taken over.
    if (typeof syncDisk === 'function') await syncDisk();
    else model.revision = (await api('disk')).revision;
  } catch (e) {
    fail(e);
  }
  libraryTab = 'used';
  $('valueKind').value = $('pinCount').value = '';
  $('lookupPart').value = done.lib;
  if (!$('catalog').open) $('catalog').showModal();
  browse();
}
$('importPart').onclick = () => {
  importPick = importName = '';
  for (const input of Object.values(importDialog.fields)) input.value = '';
  importNote('Choose a symbol and a footprint.', '');
  importDialog.dlg.showModal();
  importDialog.fields.symbol.focus();
};
