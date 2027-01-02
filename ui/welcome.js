// The introduction. It opens once per user, before the first project, and later from
// the project chooser, the agents dialog and the command palette.
let welcomeStep = 0;
const welcomePages = [...document.querySelectorAll('#welcome .wpage')];
const welcoming = () => !$('welcome').hidden;
async function showWelcome(step = 0) {
  document.querySelectorAll('dialog[open]').forEach((d) => d.close());
  $('welcome').hidden = false;
  document.body.classList.add('welcoming');
  document.querySelector('main').inert = true;
  $('promptCopied').textContent = '';
  welcomeTo(step);
  try {
    const { kicad } = await api('welcome');
    const note = $('welcomeKicad');
    note.className = kicad ? 'good' : 'warn';
    note.textContent = kicad ? 'KiCad 10 was found on this computer.' : 'KiCad 10 was not found. Checks, layout, 3D and manufacturing files need it. ';
    if (!kicad) {
      const link = el('a', 'Get KiCad 10');
      link.href = 'https://www.kicad.org/download/';
      link.target = '_blank';
      note.append(link);
    }
    await placeAgents(document.querySelector('#welcome .agentHost'));
  } catch (e) {
    fail(e);
  }
}
function welcomeTo(step) {
  welcomeStep = step;
  const last = step === welcomePages.length - 1;
  welcomePages.forEach((p, i) => (p.hidden = i !== step));
  document.querySelectorAll('#welcome [data-step]').forEach((b) => {
    if (+b.dataset.step === step) b.ariaCurrent = 'step';
    else b.removeAttribute('aria-current');
  });
  $('welcomeBack').style.visibility = step ? '' : 'hidden';
  $('welcomeOpen').hidden = !last;
  $('welcomeNext').textContent = last ? 'New project' : 'Next';
  $('welcomeSkip').textContent = model ? 'Close' : 'Skip';
  document.querySelector('#welcome .wbody').scrollTop = 0;
  welcomePages[step].querySelector('h1').focus({ preventScroll: true });
}
function closeWelcome() {
  $('welcome').hidden = true;
  document.body.classList.remove('welcoming');
  document.querySelector('main').inert = false;
}
function newProject() {
  $('chooser').showModal();
  $('blank').click();
}
document.querySelectorAll('#welcome [data-step]').forEach((b) => (b.onclick = () => welcomeTo(+b.dataset.step)));
$('welcomeBack').onclick = () => welcomeTo(welcomeStep - 1);
$('welcomeNext').onclick = () => {
  if (welcomeStep < welcomePages.length - 1) return welcomeTo(welcomeStep + 1);
  closeWelcome();
  newProject();
};
$('welcomeOpen').onclick = () => {
  closeWelcome();
  openBoard('pick');
};
$('welcomeSkip').onclick = () => {
  closeWelcome();
  if (!model) $('chooser').showModal();
};
$('howItWorks').onclick = () => showWelcome();
$('mcpHow').onclick = () => showWelcome(1);
async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const box = document.createElement('textarea');
    box.value = text;
    document.body.append(box);
    box.select();
    document.execCommand('copy');
    box.remove();
  }
}
document.querySelectorAll('#prompts button').forEach((b) => {
  b.onclick = async () => {
    await copyText(b.textContent);
    $('promptCopied').textContent = 'Copied. Paste it into your agent.';
  };
});

// Command palette: Ctrl+Shift+P or F1. Commands with an id press that button, so they
// follow its rules. A command that cannot run now is not listed.
const commands = [
  ['Open project…', 'Project', 'Ctrl O', () => openBoard('pick'), () => !$('open').disabled, 'existing file browse load'],
  ['New project…', 'Project', 'Ctrl N', newProject, () => !$('open').disabled, 'create file'],
  ['Open project from a path…', 'Project', '', () => { $('chooser').showModal(); $('path').focus(); }, () => !$('open').disabled, 'load file'],
  ['Save project', 'Project', 'Ctrl S', 'save'],
  ['Open project folder', 'Open', 'Shift Alt R', () => api('reveal'), () => !!model, 'reveal in file explorer show files'],
  ['Open project in KiCad', 'Open', '', () => api('kicad'), () => !!model],
  ['Open terminal in project folder', 'Open', '', () => api('terminal'), () => !!model, 'powershell console command line shell'],
  ['Open CircuitForge projects folder', 'Open', '', () => api('projects_folder'), null, 'documents home file explorer'],
  ['Copy project path', 'Project', '', () => copyText(plainPath(model.path)).then(() => say('Project path copied')), () => !!model, 'clipboard file'],
  ['Connect agents…', 'Agents', '', 'mcp', null, 'mcp claude codex cursor'],
  ['Open or close AI chat', 'Agents', '', 'chat', null, 'assistant'],
  ['Show PCB', 'View', '', 'pcb', () => !!model, 'board layout'],
  ['Show schematic', 'View', '', 'schematic', () => !!model, 'sheet'],
  ['Show 3D view', 'View', '', 'three', null, 'model'],
  ['Fit to window', 'View', 'F', 'fit', () => !!model && !viewerSession, 'zoom'],
  ['Open component library', 'Edit', 'A', 'library', null, 'place part symbol footprint'],
  ['Route tracks or wires', 'Edit', 'X', 'route', null, 'draw'],
  ['Reload project from disk', 'Project', '', reloadProject, () => !!model && !following && !busy, 'refresh changed files'],
  ['Undo', 'Edit', 'Ctrl Z', 'undo'],
  ['Redo', 'Edit', 'Ctrl Y', 'redo'],
  ['Select all components', 'Edit', 'Ctrl A', selectAll, () => !!model && !viewerSession, 'group everything'],
  ['Copy selected symbols', 'Edit', 'Ctrl C', copyGroup, () => sch && !viewerSession, 'duplicate'],
  ['Paste symbols', 'Edit', 'Ctrl V', pasteGroup, () => sch && !!clip && !following, 'duplicate'],
  ['Discard changes', 'Edit', '', 'reset', null, 'revert'],
  ['Run design checks', 'Check', '', 'issues', () => !!model, 'drc validate'],
  ['Replace footprint…', 'Edit', '', changeFootprint, () => !viewerSession && !!(sch ? symbol && !symbol.ref.startsWith('#') : chosen), 'package change swap part'],
  ['Edit pin types…', 'Edit', '', inspectPins, () => sch && !!symbol && !symbol.ref.startsWith('#') && !viewerSession, 'inspector electrical input output passive power erc'],
  ['Autoroute…', 'Board', '', 'routeAll', null, 'autorouter route all connections automatic tracks'],
  ['New copper pour…', 'Board', '', 'newPour', null, 'zone fill ground plane gnd polygon area'],
  ['Straighten tracks…', 'Board', '', straightenTracks, () => !!model && !generated && !following && !viewerSession && scene?.tracks?.length > 0, 'steps stepped zigzag jagged staircase smooth clean copper routing'],
  ['Placement advice…', 'Board', '', placementAdvice, () => !!model && !generated && parts.length > 1, 'noise power signal suggest position group'],
  ['Check schematic (ERC)', 'Check', '', 'erc', null, 'electrical rules'],
  ['Simulate the circuit', 'Check', '', 'simulation', null, 'spice voltage current power heat calculate ngspice operating point'],
  ['Update PCB from schematic', 'Board', '', 'syncBoard', null, 'sync'],
  ['Create layout from schematic', 'Board', '', 'generate'],
  ['Fabrication profile…', 'Board', '', 'fabRules', null, 'rules minimums'],
  ['Export manufacturing ZIP', 'Board', '', 'manufacture', null, 'gerber drill bom fabrication'],
  ['Start the 5-minute tutorial', 'Help', '', () => startTutorial(), () => !$('open').disabled, 'learn first board guide help'],
  ['How CircuitForge works', 'Help', '', () => showWelcome(), null, 'introduction tour welcome mcp onboarding'],
].map(([title, group, keys, run, when, words = '']) => {
  const button = typeof run === 'string' && $(run);
  return {
    title, group, keys,
    text: (title + ' ' + group + ' ' + words).toLowerCase(),
    ready: () => (!when || when()) && (!button || (!button.disabled && !button.hidden)),
    run: button ? () => button.click() : run,
  };
});
let found = [], at = 0;
function listCommands() {
  const words = $('paletteInput').value.toLowerCase().split(/\s+/).filter(Boolean);
  // Titles that match come before commands that only match a related word.
  const rank = (c) => (words.every((w) => c.title.toLowerCase().includes(w)) ? 0 : 1);
  found = commands
    .filter((c) => c.ready() && words.every((w) => c.text.includes(w)))
    .sort((a, b) => rank(a) - rank(b));
  at = 0;
  const list = $('paletteList');
  list.replaceChildren(
    ...found.map((c, i) => {
      const row = el('div', '', 'command');
      row.id = 'command' + i;
      row.setAttribute('role', 'option');
      row.append(el('span', c.title), el('small', c.group));
      for (const k of c.keys ? c.keys.split(' ') : []) row.append(el('kbd', k));
      row.onpointermove = () => i !== at && pointAt(i);
      row.onclick = () => runCommand(c);
      return row;
    }),
  );
  if (!found.length) list.append(el('p', 'No command matches.'));
  pointAt(0);
}
function pointAt(i) {
  at = i;
  [...$('paletteList').querySelectorAll('.command')].forEach((row, n) => {
    row.setAttribute('aria-selected', n === i);
    if (n === i) row.scrollIntoView({ block: 'nearest' });
  });
  $('paletteInput').setAttribute('aria-activedescendant', found.length ? 'command' + i : '');
}
async function runCommand(c) {
  $('palette').close();
  try {
    await c.run();
  } catch (e) {
    fail(e);
  }
}
const blocked = () => busy || drag || welcoming() || document.querySelector('dialog[open]');
function showPalette() {
  if (blocked()) return;
  $('paletteInput').value = '';
  $('palette').showModal();
  listCommands();
}
$('commands').onclick = showPalette;
$('paletteInput').oninput = listCommands;
$('paletteInput').onkeydown = (e) => {
  const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
  if (step && found.length) pointAt((at + step + found.length) % found.length);
  else if (e.key === 'Enter' && found[at]) runCommand(found[at]);
  else return;
  e.preventDefault();
};
// A click beside the palette closes it.
$('palette').onclick = (e) => e.target === $('palette') && $('palette').close();
const shortcut = (e) =>
  [e.ctrlKey || e.metaKey ? 'Ctrl' : '', e.shiftKey ? 'Shift' : '', e.altKey ? 'Alt' : '', e.key.toUpperCase()].filter(Boolean).join(' ');
addEventListener(
  'keydown',
  (e) => {
    const keys = shortcut(e);
    const opens = keys === 'Ctrl Shift P' || keys === 'F1';
    if (!opens && !['Ctrl O', 'Ctrl N', 'Ctrl S', 'Shift Alt R'].includes(keys)) return;
    // Keep these from the browser and from the editor, where R alone rotates a part.
    e.preventDefault();
    e.stopPropagation();
    if (opens) return $('palette').open ? $('palette').close() : showPalette();
    const c = commands.find((x) => x.keys === keys);
    if (!blocked() && c.ready()) runCommand(c);
  },
  true,
);
