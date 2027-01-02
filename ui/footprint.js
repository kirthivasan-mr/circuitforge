'use strict';
// Replace the footprint of a part, from the schematic or the board. The choice is
// a draft edit, and the checked PCB update puts it on the board in the same place.
const footprintDialog = (() => {
  const dlg = el('dialog');
  dlg.id = 'footprintDlg';
  dlg.setAttribute('aria-labelledby', 'footprintTitle');
  const title = el('h2'),
    now = el('p'),
    filter = el('input'),
    label = el('label'),
    any = el('input'),
    list = el('div', '', 'footprintList'),
    note = el('p'),
    ends = el('div', '', 'ends'),
    cancel = el('button', 'Cancel'),
    go = el('button', 'Replace footprint', 'primary');
  title.id = 'footprintTitle';
  filter.id = 'footprintFilter';
  filter.placeholder = 'Search footprints, such as 0805 or SOT-23';
  filter.setAttribute('aria-label', filter.placeholder);
  any.type = 'checkbox';
  any.id = 'footprintAny';
  label.append(any, el('span', 'Search all installed footprints with matching pad numbers'));
  list.setAttribute('role', 'listbox');
  note.id = 'footprintNote';
  note.setAttribute('role', 'status');
  cancel.onclick = () => dlg.close();
  go.id = 'footprintGo';
  ends.append(cancel, go);
  dlg.append(title, now, filter, label, list, note, ends);
  document.body.append(dlg);
  return { dlg, title, now, filter, any, list, note, go };
})();
let footprintTicket = 0;
// The schematic symbol behind the selected part, in both views.
function symbolOfPart() {
  if (sch) return { part: symbol, doc: sheet };
  for (const doc of docs) {
    const part = doc.symbols.find((p) => p.ref === chosen?.ref);
    if (part) return { part, doc };
  }
  return {};
}
function changeFootprint() {
  const { part, doc } = symbolOfPart(),
    { dlg, title, now, filter, any, list, note, go } = footprintDialog;
  if (!part || part.ref.startsWith('#')) return say('This part has no symbol on the schematic, so its footprint can only be changed in KiCad.');
  if (part.locked) return say(part.ref + ' is locked. Unlock it in KiCad first.');
  if (generated) return say('Save the new layout first. Then the footprint can be replaced.');
  const placed = parts.some((p) => p.ref === part.ref);
  if (placed && (routes.length || edits().length || copperCount() || pourCount())) return say('Save or discard your board edits first. Then replace the footprint.');
  let pick = null;
  title.textContent = 'Footprint of ' + part.ref;
  now.textContent = 'Now ' + (part.footprint || 'none') + '.';
  filter.value = '';
  any.checked = false;
  const choose = (p, row) => {
    pick = p;
    for (const r of list.children) r.setAttribute('aria-selected', r === row);
    go.disabled = !p || p.footprint === part.footprint;
    if (p)
      note.textContent =
        (p.outside_filters ? 'This one is not in the usual list of the symbol. Only the pad numbers were compared, so check the pin order in the datasheet. ' : '') +
        (p.body_mm ? 'Body ' + p.body_mm.map((v) => +v.toFixed(2)).join(' × ') + ' mm. ' : '') +
        (p.pitch_mm ? 'Pad pitch ' + +p.pitch_mm.toFixed(3) + ' mm.' : '');
  };
  const search = async () => {
    const ticket = ++footprintTicket,
      text = filter.value.trim();
    const kept = pick?.footprint;
    note.textContent = 'Comparing pad numbers…';
    try {
      const r = await api('catalog', { item: 'packages', symbol: part.lib, source: part.fresh ? 'kicad' : 'project', filter: text, all: any.checked });
      if (ticket !== footprintTicket) return;
      list.replaceChildren(
        ...r.packages.slice(0, 200).map((p) => {
          const row = el('button', '', 'row');
          row.setAttribute('role', 'option');
          row.append(el('span', p.footprint), el('small', p.footprint === part.footprint ? 'current' : p.outside_filters ? 'other' : ''));
          row.onclick = () => choose(p, row);
          row.dataset.footprint = p.footprint;
          return row;
        }),
      );
      note.textContent = !r.packages.length
        ? any.checked && text.length < 2 ? 'Type at least two letters to search all footprints.' : 'No footprint with matching pad numbers.'
        : r.packages.length + ' fit.' + (r.more || r.packages.length > 200 ? ' Type more letters to see the rest.' : '');
      // A choice made while the search ran stays when it is still in the list.
      const again = [...list.children].find((row) => row.dataset.footprint === (pick?.footprint || kept));
      if (again) again.click();
      else choose(null);
    } catch (e) {
      if (ticket === footprintTicket) note.textContent = e.message;
    }
  };
  let timer = 0;
  filter.oninput = () => {
    clearTimeout(timer);
    timer = setTimeout(search, 250);
  };
  any.onchange = search;
  go.onclick = () => {
    dlg.close();
    try {
      commitEdit('Footprint of ' + part.ref + ' is now ' + pick.footprint, () => {
        const p = doc.symbols.find((s) => s.id === part.id);
        Object.assign(p, { footprint: pick.footprint, packageSelected: true, anyPackage: !!pick.outside_filters });
      });
    } catch (e) {
      return fail(e);
    }
    inspect();
    // The board takes it over in one checked update, which the user then saves.
    if (placed) $('syncBoard').onclick();
  };
  dlg.showModal();
  search();
}
