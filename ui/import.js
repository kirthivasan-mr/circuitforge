'use strict';
// Import a downloaded symbol and footprint into the project, and change or delete
// a part that was imported before.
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
    ['zip', 'Downloaded ZIP', 'C:\\Downloads\\part.zip'],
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
    input.placeholder = input.dataset.hint = hint;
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
    row.id = 'importRow-' + kind;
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
  const intro = el('p');
  dlg.append(title, intro, form);
  document.body.append(dlg);
  form.onsubmit = (e) => {
    e.preventDefault();
    if (!go.disabled) saveImport();
  };
  return { dlg, title, intro, fields, report, go };
})();
let importTicket = 0,
  importPick = '',
  importName = '',
  zipPick = {}, // The file to take when a ZIP has several of a kind.
  editing = ''; // The library name of the part that is changed, empty for a new one.
const importInput = (write) => ({
  ...Object.fromEntries(Object.entries(importDialog.fields).map(([kind, input]) => [kind, input.value.trim()])),
  pick: importPick,
  zip_pick: zipPick,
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
  if (!editing) for (const input of Object.values(fields)) input.placeholder = input.dataset.hint;
  const filled = (kind) => fields[kind].value.trim();
  if (!editing && !filled('zip') && !(filled('symbol') && filled('footprint'))) return importNote('Choose the ZIP from the part site, or a symbol and a footprint.', '');
  importNote('Reading the files…', '');
  try {
    const r = await api(editing ? 'edit_part' : 'import_part', importInput(false));
    if (ticket === importTicket) showImport(r);
  } catch (e) {
    if (ticket === importTicket) importNote(e.message);
  }
}
function showImport(r) {
  const { report, go } = importDialog;
  report.replaceChildren();
  for (const [kind, { files, picked }] of Object.entries(r.zip || {})) {
    if (!editing && importDialog.fields.zip.value.trim() && !importDialog.fields[kind].value.trim()) importDialog.fields[kind].placeholder = 'From the ZIP: ' + leaf(picked);
    if (files.length < 2) continue;
    const label = el('label', { symbol: 'Symbol file', footprint: 'Footprint', model: '3D model' }[kind] + ' in the ZIP'),
      select = el('select');
    select.id = 'zipPick-' + kind;
    select.append(...files.map((f) => new Option(leaf(f), f)));
    select.value = picked;
    select.onchange = () => {
      zipPick[kind] = select.value;
      if (kind === 'symbol') importPick = '';
      readImport();
    };
    label.append(select);
    report.append(label);
  }
  if (r.symbols.length > 1) {
    const label = el('label', 'Symbol in this file'),
      select = el('select');
    select.id = 'importPick';
    select.append(...r.symbols.map((s) => new Option(s)));
    select.value = r.symbol;
    select.onchange = () => {
      importPick = select.value;
      if (!editing) importName = '';
      readImport();
    };
    label.append(select);
    report.append(label);
  }
  if (editing) {
    for (const [kind, path] of Object.entries(r.files))
      importDialog.fields[kind].placeholder = path ? 'Now ' + leaf(path) : 'No 3D model yet';
    if (r.used.length) report.append(el('p', 'Used by ' + r.used.join(', ') + '.'));
  } else {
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
  }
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
  // The board file changes with the model, so edits made on the old one must be saved first.
  const blocked = r.on_board > 0 && pendingCount() > 0;
  if (blocked) report.append(el('p', 'This also changes the saved board. Save or discard your edits first.', 'bad'));
  else if (r.redraw) report.append(el('p', 'The footprint on the board is replaced in the same place for ' + r.used.join(', ') + '. Tracks stay as they are, so run Design checks afterwards.'));
  else if (r.on_board) report.append(el('p', 'The 3D model is also set on the board for ' + r.used.join(', ') + '.'));
  for (const text of r.problems) report.append(el('p', text, 'bad'));
  for (const text of r.notes) report.append(el('p', text));
  if (r.ready || (editing && !r.problems.length)) report.append(el('p', 'All ' + r.pins.length + ' pins have a pad. Compare the pin names with the datasheet, because only the numbers are checked.', 'good'));
  go.disabled = !r.ready || blocked;
}
async function saveImport() {
  const { dlg, go } = importDialog;
  ++importTicket;
  go.disabled = true;
  let done;
  try {
    done = await api(editing ? 'edit_part' : 'import_part', importInput(true));
  } catch (e) {
    return importNote(e.message);
  }
  dlg.close();
  log((editing ? 'Changed ' : 'Imported ') + done.lib + (done.kept ? '. The old files are in ' + plainPath(done.kept) : ''), 'good');
  await showLibrary(done.lib);
}
// Take the changed files over and show the project's own parts. Only library files
// changed, or the board when nothing is unsaved, so a draft stays.
async function showLibrary(find) {
  try {
    await syncDisk();
  } catch (e) {
    fail(e);
  }
  libraryTab = 'used';
  $('valueKind').value = $('pinCount').value = '';
  $('lookupPart').value = find;
  if (!$('catalog').open) $('catalog').showModal();
  browse();
}
function openImport(name) {
  const { dlg, title, intro, fields, go } = importDialog;
  editing = name;
  importPick = '';
  importName = name;
  zipPick = {};
  $('importRow-zip').hidden = !!name;
  title.textContent = name ? 'Edit ' + name : 'Import a part';
  intro.textContent = name
    ? 'Choose a new file only for what you want to change. The rest stays, and the old files are kept as a copy.'
    : 'Choose the ZIP you downloaded for KiCad, or its files one by one. They are copied into this project, and your own files stay as they are.';
  go.textContent = name ? 'Save changes' : 'Import';
  for (const input of Object.values(fields)) {
    input.value = '';
    input.placeholder = input.dataset.hint;
  }
  if (name) readImport();
  else importNote('Choose the ZIP from the part site, or a symbol and a footprint.', '');
  dlg.showModal();
  fields[name ? 'model' : 'zip'].focus();
}
$('importPart').onclick = () => openImport('');
// Buttons for the selected part in the library, when it was imported.
function importedActions(lib) {
  const name = lib.split(':')[0],
    box = el('div', '', 'importedActions'),
    edit = el('button', 'Edit files…'),
    remove = el('button', 'Delete part…');
  edit.id = 'editPart';
  remove.id = 'deletePart';
  edit.onclick = () => openImport(name);
  remove.onclick = async () => {
    if (!confirm('Delete ' + name + ' from this project? Its symbol, footprint and 3D model are moved to a backup folder inside the project.')) return;
    remove.disabled = true;
    try {
      await saveNow(); // So that an unsaved use of the part is seen.
      const done = await api('delete_part', { name });
      log('Deleted ' + name + '. Its files are in ' + plainPath(done.kept), 'good');
      await showLibrary('');
    } catch (e) {
      remove.disabled = false;
      box.querySelector('p')?.remove();
      box.append(el('p', e.message, 'bad'));
    }
  };
  box.append(edit, remove);
  return box;
}
