'use strict';
// Which parts are noisy or sensitive, which stand too close, and better places.
// The suggested places become a normal draft edit that one undo takes back.
const adviceDialog = (() => {
  const dlg = el('dialog');
  dlg.id = 'adviceDlg';
  dlg.setAttribute('aria-labelledby', 'adviceTitle');
  const title = el('h2', 'Placement advice'),
    body = el('div', '', 'adviceList'),
    note = el('p'),
    ends = el('div', '', 'ends'),
    cancel = el('button', 'Close'),
    go = el('button', 'Move parts', 'primary');
  title.id = 'adviceTitle';
  note.id = 'adviceNote';
  note.setAttribute('role', 'status');
  go.id = 'adviceGo';
  cancel.onclick = () => dlg.close();
  ends.append(cancel, go);
  dlg.append(title, body, note, ends);
  document.body.append(dlg);
  return { dlg, body, note, go };
})();
async function placementAdvice() {
  const { dlg, body, note, go } = adviceDialog;
  if (pendingCount()) return say('Save or discard your edits first. The advice is for the saved board.');
  body.replaceChildren();
  go.disabled = true;
  note.textContent = 'Looking at the parts and nets…';
  dlg.showModal();
  let r;
  try {
    r = await api('placement');
  } catch (e) {
    note.textContent = e.message;
    return;
  }
  for (const [key, label] of [
    ['connector', 'Connectors'],
    ['power', 'Power'],
    ['noisy', 'Noisy'],
    ['sensitive', 'Sensitive'],
  ]) {
    const row = el('div', '', 'kv'),
      names = el('b', r.groups[key].map((p) => p.reference).join(', ') || 'none');
    names.title = r.groups[key].map((p) => p.reference + ': ' + p.why).join('\n');
    row.append(el('span', label), names);
    body.append(row);
  }
  for (const w of r.warnings) body.append(el('p', w.message));
  const places = r.moves.filter((m) => parts.some((p) => p.id === m.id && active(p)));
  note.textContent = places.length
    ? 'New places for ' + places.map((m) => m.reference).join(', ') + '. ' + (r.warnings.length ? r.warnings.length + ' warnings become ' + r.after + '. ' : '') + 'You see the move before you save, and can undo it.'
    : r.note ? r.note + '.' : r.warnings.length ? 'No better free place was found. A larger board or other fixed parts would help.' : 'No noisy part is too close to a sensitive one. The groups are a guess from names, pins and nets.';
  go.disabled = !places.length;
  go.onclick = () => {
    dlg.close();
    setView(false);
    try {
      commitEdit('Moved ' + places.length + ' parts to quieter places', () => {
        for (const m of places) Object.assign(parts.find((p) => p.id === m.id), { x: m.x_nm / 1e6, y: m.y_nm / 1e6 });
      });
    } catch (e) {
      fail(e);
    }
  };
}
