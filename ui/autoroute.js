'use strict';
// Route the open connections of the saved board with the built-in router. The
// result is a checked draft, which the user saves or rejects.
const autorouteDialog = (() => {
  const dlg = el('dialog');
  dlg.id = 'routeAllDlg';
  dlg.setAttribute('aria-labelledby', 'routeAllTitle');
  const title = el('h2', 'Autoroute'),
    open = el('p'),
    label = el('label', 'Stop after '),
    limit = el('select'),
    notes = el('ul'),
    ends = el('div', '', 'ends'),
    cancel = el('button', 'Cancel'),
    go = el('button', 'Start routing', 'primary');
  title.id = 'routeAllTitle';
  open.id = 'routeAllOpen';
  limit.id = 'routeAllLimit';
  for (const [name, s] of [['30 seconds', 30], ['2 minutes', 120], ['5 minutes', 300], ['10 minutes', 600]]) limit.add(new Option(name, s));
  limit.value = 120;
  label.append(limit);
  for (const text of [
    'Widths, gaps and via sizes come from the net classes of the board.',
    'Saved tracks stay, unless they block a connection. Lock a track in KiCad to keep it in any case.',
    'You see the tracks and the KiCad checks before anything is saved.',
  ]) notes.append(el('li', text));
  cancel.type = 'button';
  cancel.onclick = () => dlg.close();
  go.id = 'routeAllGo';
  ends.append(cancel, go);
  dlg.append(title, open, label, notes, ends);
  document.body.append(dlg);
  go.onclick = () => {
    dlg.close();
    stageBoard({ autoroute: { passes: 20, timeout_s: +limit.value } }, 'Preparing the board…', 'Reject routing');
  };
  return { dlg, open };
})();
const canAutoroute = () => !!model && !busy && !sch && !following && !viewerSession && parts.length > 0 && !preview?.copper;
function autorouteBoard() {
  if (generated) return say('Save the new layout first. Then it can be routed.');
  if (pendingCount() || preview?.transaction) return say('Save or discard your edits before routing.');
  cancelTool();
  const n = model.saved_state?.unrouted;
  if (n === 0) return say('Every connection of this board is already routed.');
  autorouteDialog.open.textContent = n
    ? n + (n === 1 ? ' connection is' : ' connections are') + ' open on the saved board.'
    : 'The router looks for the open connections of the saved board.';
  autorouteDialog.dlg.showModal();
}
// One line of progress. Only the router reports a total.
function routingLine({ step, seconds, limit, open, total }) {
  const done = total - open;
  return step + (total ? ' · ' + done + ' of ' + total + ' connected' : '') + ' · ' + seconds + ' s of at most ' + limit + ' s';
}
$('routeAll').onclick = autorouteBoard;
