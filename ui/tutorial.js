'use strict';
// Example projects and the guided first board.

// The start window offers each installed example. It opens as a copy.
api('examples').then(
  ({ examples }) => {
    $('examples').hidden = !examples.length;
    $('exampleList').replaceChildren(
      ...examples.map((e) => {
        const b = el('button');
        b.append(el('b', e.name), el('small', e.text));
        b.onclick = () => openBoard('example', null, { name: e.name });
        return b;
      }),
    );
  },
  () => {},
);

// The tutorial never keeps its own progress. Each step looks at the project, so
// undoing something or coming back later shows the right step.
const TUTOR = { battery: 'CircuitForge:Battery', resistor: 'CircuitForge:Resistor', led: 'CircuitForge:LED' };
const tutorRoot = () => docs.find((d) => d.root);
const tutorSymbol = (lib) => tutorRoot()?.symbols.find((p) => p.lib === lib);
// Things joined by lines: each group is a set of names, each line two points.
function tutorJoined(from, to, lines, touches) {
  const seen = new Set(),
    queue = [from];
  while (queue.length) {
    const at = queue.pop();
    for (const [i, points] of lines.entries()) {
      if (seen.has(i) || !points.some((p) => touches(at, p, points))) continue;
      seen.add(i);
      queue.push(...points.map((p) => ({ point: p })));
    }
    if (touches(at, to.point, [to.point]) || (to.pad && at.point && touches(to, at.point, [at.point]))) return true;
  }
  return false;
}
const tutorTouch = (at, p, points) =>
  at.pad
    ? onPad(at.part, at.pad, ...p)
    : same(at.point, p) || (points.length === 2 && interior(points, at.point));
function tutorWired(libA, pinA, libB, pinB) {
  const pin = (lib, n) => pinsOf(tutorSymbol(lib)).find((k) => k.number === n)?.xy;
  if (!tutorSymbol(libA) || !tutorSymbol(libB)) return false;
  const a = pin(libA, pinA),
    b = pin(libB, pinB),
    lines = tutorRoot().wires.filter((w) => w.kind === 'wire').map((w) => w.points);
  return !!a && !!b && tutorJoined({ point: a }, { point: b }, lines, tutorTouch);
}
const tutorResistor = (lib, pin) => tutorWired(lib, pin, TUTOR.resistor, '1') || tutorWired(lib, pin, TUTOR.resistor, '2');
// Nets of the board whose pads are not joined by tracks yet.
function tutorOpen() {
  const nets = new Map();
  for (const part of parts)
    for (const pad of part.pads)
      if (pad.net) nets.set(pad.net, [...(nets.get(pad.net) || []), { part, pad, point: [part.x + pad.dx, part.y + pad.dy] }]);
  const tracks = [...liveCopper().tracks, ...routes];
  return [...nets].filter(([net, [first, ...others]]) => {
    const lines = tracks.filter((t) => t.net === net).flatMap((t) => t.points.slice(1).map((p, i) => [t.points[i], p]));
    return others.some((o) => !tutorJoined(first, o, lines, tutorTouch));
  });
}
// The first pad of another net that a pending track of this net touches. KiCad
// does the real check on saving. This only explains it while drawing.
function tutorHit(net) {
  for (const track of routes.filter((r) => r.net === net))
    for (const [i, b] of track.points.slice(1).entries())
      for (const part of parts)
        for (const pad of part.pads) {
          const a = track.points[i],
            [x, y] = [part.x + pad.dx, part.y + pad.dy],
            [dx, dy] = [b[0] - a[0], b[1] - a[1]],
            along = Math.max(0, Math.min(1, ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy || 1)));
          if (pad.net !== net && Math.hypot(a[0] + along * dx - x, a[1] + along * dy - y) < Math.max(...pad.size) / 2 + track.width / 2 + 0.2)
            return part.ref + ' pad ' + pad.number;
        }
  return '';
}
let tutorOn = false,
  tutorSaw3d = false,
  tutorShown = '';
const tutorSteps = [
  {
    title: 'Start a new project',
    text: 'Click Open project, then New project. Give it a name and click Create project.',
    // An empty project, or one that holds nothing but this circuit.
    done: () => {
      const root = tutorRoot();
      return !!root && docs.length === 1 && parts.length <= 3 && root.symbols.every((p) => Object.values(TUTOR).includes(p.lib));
    },
  },
  {
    title: 'Place three parts',
    text: 'Show the Schematic. Click Library, pick a part, click Place on schematic, then click on the sheet. Leave some room between the parts. R turns a part.',
    list: () => [
      ['Battery', !!tutorSymbol(TUTOR.battery)],
      ['Resistor', !!tutorSymbol(TUTOR.resistor)],
      ['LED', !!tutorSymbol(TUTOR.led)],
    ],
  },
  {
    title: 'Set the resistor to 330 ohm',
    text: 'Click the resistor. In the Inspector on the right, type 330 as its value and click Set. It limits the current through the LED.',
    done: () => /^330\D*$/.test(tutorSymbol(TUTOR.resistor)?.value || ''),
  },
  {
    title: 'Wire the circuit',
    text: 'Click Wire, then a pin, then the pin to join it to. The Inspector lists the pins of the selected part. On the LED, A is the plus side and K the minus side.',
    list: () => [
      ['Battery + to the resistor', tutorResistor(TUTOR.battery, '1')],
      ['Resistor to LED A', tutorResistor(TUTOR.led, '2')],
      ['LED K to battery −', tutorWired(TUTOR.led, '1', TUTOR.battery, '2')],
    ],
  },
  {
    title: 'Save the schematic',
    text: 'Click Save project. KiCad checks the circuit. If it finds errors, they are listed after saving. Fix them and save again.',
    done: () => (model.schematics.find((s) => s.root)?.contents.symbols.length || 0) >= 3 && !sheetChanges().length && !model.saved_state?.erc_errors,
  },
  {
    title: 'Create the board',
    text: 'Show the PCB and click Create layout. Each symbol becomes a real part with pads, placed for you.',
    done: () => parts.length === 3,
  },
  {
    title: 'Route the tracks',
    text: 'Click Route, then a pad, then the other pad of its net. To go around a pad of another net, click corners in between. Ctrl+Z takes a track back.',
    list: () => {
      const open = new Set(tutorOpen().map(([net]) => net));
      const names = [...new Set(parts.flatMap((p) => p.pads.map((k) => k.net)).filter(Boolean))];
      return names.map((net) => {
        const ends = parts.flatMap((p) => p.pads.filter((k) => k.net === net).map((k) => p.ref + ' pad ' + k.number)).join(' to '),
          over = tutorHit(net);
        return [ends + (over ? ': touches ' + over + ', undo it and go around' : ''), !open.has(net) && !over];
      });
    },
  },
  {
    title: 'Check and save the board',
    text: 'Click Save project. KiCad checks distances, holes and open connections, and the board outline is fitted to the parts.',
    done: () => !pendingCount() && scene.tracks.length > 0 && !leftOpen(model.saved_state),
  },
  {
    title: 'Look at it in 3D',
    text: 'Click 3D and drag to turn the board. It shows the saved project.',
    done: () => (tutorSaw3d ||= !!viewerSession),
  },
];
const coach = el('section', '', 'coach');
coach.id = 'coach';
coach.hidden = true;
coach.setAttribute('aria-label', 'Tutorial');
// Above both the canvas and the 3D view.
document.querySelector('#viewer').before(coach);
function tutorNow() {
  if (!model) return 0;
  const at = tutorSteps.findIndex((s) => !(s.done ? s.done() : s.list().every(([, ok]) => ok)));
  return at < 0 ? tutorSteps.length : at;
}
function tutorTick() {
  if (!tutorOn || busy || drag) return;
  let at;
  try {
    at = tutorNow();
  } catch {
    return; // The project is being replaced. Look again soon.
  }
  const s = tutorSteps[at],
    list = s?.list && model ? s.list() : [],
    key = JSON.stringify([at, list]);
  if (key === tutorShown) return;
  tutorShown = key;
  const end = !s,
    text = el('div', '', 'coachText'),
    close = el('button', end ? 'Finish' : 'Close', end ? 'primary' : '');
  close.id = 'coachClose';
  close.title = 'You can start the tutorial again from Commands';
  close.onclick = () => stopTutorial();
  text.append(
    el('b', end ? 'You made and checked your first board' : s.title),
    el('span', end ? 'Next: Manufacturing ZIP makes the files for a manufacturer. Or open an example from Open project.' : s.text),
  );
  if (list.length) {
    const ul = el('ul');
    for (const [name, ok] of list) {
      const li = el('li', name, ok ? 'done' : '');
      li.setAttribute('aria-label', name + (ok ? ', done' : ', open'));
      ul.append(li);
    }
    text.append(ul);
  }
  coach.replaceChildren(el('small', end ? 'Done' : 'Step ' + (at + 1) + ' of ' + tutorSteps.length), text, close);
  coach.dataset.step = at;
}
function startTutorial() {
  if (welcoming()) closeWelcome();
  tutorOn = true;
  tutorSaw3d = false;
  tutorShown = '';
  coach.hidden = false;
  tutorTick();
  if (tutorNow() > 0) return;
  newProject();
  if (!$('projectName').value) $('projectName').value = 'First board';
}
function stopTutorial() {
  tutorOn = false;
  coach.hidden = true;
}
setInterval(tutorTick, 300);
// The last page of the introduction leads here as well.
{
  const b = el('button', 'Start the 5-minute tutorial');
  b.id = 'welcomeTutorial';
  b.onclick = startTutorial;
  $('prompts').closest('.wpage').lastElementChild.append(el('p', 'Or make a small board by hand first, without an agent.', 'tip'), b);
}
