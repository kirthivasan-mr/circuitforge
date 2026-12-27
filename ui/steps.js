'use strict';
// Where the agent is: parts, schematic, placement, routing, checks.
// Worked out from the activity feed alone, so a window opened late shows the same
// as one that was open all the time. Display only: nothing here can save or edit.
const STEPS = [
  ['parts', 'Parts'],
  ['schematic', 'Schematic'],
  ['placement', 'PCB'],
  ['routing', 'Routing'],
  ['final', 'Final check'],
];
// The list on the canvas stays this short. Everything else is in the Agent tab.
const SHOWN = ['schematic', 'placement', 'routing'];
const STEP_WORDS = { open: 'not started', current: 'in progress', done: 'done', blocked: 'has errors' };
const STEP_MARKS = { open: '○', current: '▸', done: '✓', blocked: '!' };
// The same agent program coming back after this long has a new task.
const STEP_GAP = 30 * 60000;

const newRun = () => ({
  t: 0,
  at: null, // The step the last call was about.
  parts: false,
  drafts: {}, // Draft -> its steps, also for drafts that correct another one.
  open: [], // Drafts and failed calls that no later one replaced: tx, keys, reasons.
  commits: [], // Saved drafts that were not undone.
  final: null,
});
const newSteps = () => ({ runs: {}, last: 'agent' });

function draftSteps(e, run) {
  const keys = new Set(run.drafts[e.amends]);
  if (e.sheets || e.parts?.length || e.wires || e.removed) keys.add('schematic');
  if (e.layout || e.placements || e.moves || e.sync_pcb || e.outline || e.tool === 'preview') keys.add('placement');
  if (e.routes || e.copper || e.zones || e.autoroute) keys.add('routing');
  return STEPS.map(([k]) => k).filter((k) => keys.has(k));
}
const stepSaved = (run, key) => run.commits.some((d) => d.keys.includes(key));
// Work is saved with its errors. They count until a later save of that step.
const savedErrors = (run, key) => run.commits.findLast((d) => d.keys.includes(key))?.reasons;
function stepEvent(all, e) {
  const id = e.session || all.last;
  let run = all.runs[id];
  if (!run || e.t - run.t > STEP_GAP) run = all.runs[id] = newRun();
  run.t = e.t;
  all.last = id;
  const replace = (keys, only = () => true) =>
    (run.open = run.open.filter((d) => !only(d) || !d.keys.some((k) => keys.includes(k))));
  switch (e.tool) {
    case 'progress':
      if (e.operation === 'layout') run.at = 'placement';
      break;
    case 'checking':
      if (e.pcb === false) run.at = 'schematic';
      else if (!['placement', 'routing'].includes(run.at)) run.at = stepSaved(run, 'placement') ? 'routing' : 'placement';
      break;
    case 'inspect':
      if (e.query === 'library') {
        run.at = 'parts';
        run.parts ||= !e.error;
      } else if (['review', 'validation'].includes(e.query)) {
        run.at = 'final';
        const left = e.query === 'review' ? e.todo : e.allowed === false;
        const notes = e.error ? [] : e.notes || [];
        const why = e.error ? [e.error] : left ? e.findings || e.reasons : [];
        run.final = {
          done: e.query === 'review' && !e.error && e.status === 'clear',
          reasons: why?.length ? why : left && !notes.length ? ['findings to fix'] : [],
          notes,
        };
      }
      break;
    case 'manufacture':
      run.at = 'final';
      run.final = {
        done: !e.error && !!e.output,
        reasons: e.error ? [e.error] : e.findings?.length ? e.findings : [],
      };
      break;
    case 'layout':
      run.at = 'placement';
      replace(['placement'], (d) => !d.tx);
      if (e.error) run.open.push({ tx: null, keys: ['placement'], reasons: [e.error] });
      break;
    case 'draft':
    case 'preview': {
      const keys = draftSteps(e, run);
      if (!keys.length) break;
      replace(keys);
      run.at = keys.at(-1);
      if (e.tx) run.drafts[e.tx] = keys;
      const why = e.error ? [e.error] : e.allowed === false ? e.reasons || [] : null;
      run.open.push({
        tx: e.tx || null,
        keys,
        unrouted: e.unrouted,
        reasons: why && (why.length ? why : ['the checks found new errors']),
      });
      break;
    }
    case 'transaction':
      if (e.action === 'undo' && !e.error) {
        // Another agent may have saved it.
        for (const r of Object.values(all.runs)) r.commits = r.commits.filter((d) => d.tx !== e.tx);
        run.open = [];
        run.final = null;
        run.at = null;
      } else if (e.action === 'abort' && !e.error) {
        run.open = run.open.filter((d) => d.tx !== e.tx);
      } else if (e.action === 'commit') {
        const draft = run.open.find((d) => d.tx && d.tx === e.tx);
        if (e.error) {
          if (draft) draft.reasons ||= [e.error];
          break;
        }
        const old = run.commits.find((d) => d.tx === e.tx);
        if (!old && run.drafts[e.tx]) run.commits.push({ tx: e.tx, keys: run.drafts[e.tx], unrouted: draft?.unrouted, reasons: draft?.reasons });
        // The project moved on: older drafts and checks no longer count.
        run.open = [];
        run.final = null;
        run.at = null;
      }
      break;
  }
}
// What the strip shows for one step: its state, and a note for the eye and ear.
function stepState(run, key) {
  const draft = run.open.findLast((d) => d.keys.includes(key));
  if (draft?.reasons) return { state: 'blocked' };
  if (draft) return { state: 'current', note: 'checked, not saved' };
  if (key === 'final') {
    if (run.final?.reasons.length) return { state: 'blocked' };
    if (run.final?.done) return { state: 'done' };
    if (run.final?.notes?.length) return { state: 'current', note: run.final.notes.length + ' to review' };
    return { state: run.at === key ? 'current' : 'open' };
  }
  if (run.at === key) return { state: 'current' };
  if (key === 'parts') return { state: run.parts ? 'done' : 'open' };
  if (!stepSaved(run, key)) return { state: 'open' };
  if (savedErrors(run, key)) return { state: 'blocked', note: 'saved' };
  const left = key === 'routing' && run.commits.at(-1).unrouted;
  return left ? { state: 'current', note: left + ' open' } : { state: 'done' };
}

let stepsRead = newSteps(), // After the events that agentTick will not see again.
  stepsNow = stepsRead,
  stepsShown = '',
  agentNotes = [], // Advice from the last review. Nothing here is an error.
  agentStops = []; // What keeps the agent's work from being finished: step names, reasons.
// `after` is where these events start in the feed: 0 is another project or its
// first read. Unread events are sent again, so they never go into stepsRead.
function readSteps(events, after, unread) {
  if (!after) stepsNow = stepsRead = newSteps();
  if (!events.length) return void (stepsNow = stepsRead);
  stepsNow = structuredClone(stepsRead);
  for (const e of events) stepEvent(stepsNow, e);
  if (!unread) stepsRead = stepsNow;
}
function showSteps(on) {
  let box = $('agentSteps');
  if (!box) {
    box = el('div');
    box.id = 'agentSteps';
    box.hidden = true;
    const list = el('ol'),
      said = el('p', '', 'stepWord');
    list.setAttribute('aria-label', 'Agent progress');
    said.setAttribute('role', 'status');
    box.append(list, said);
    $('followBadge').after(box);
  }
  const run = stepsNow.runs[stepsNow.last],
    steps = run ? STEPS.map(([key, name]) => ({ key, name, ...stepState(run, key) })) : [];
  const list = steps.filter((s) => SHOWN.includes(s.key));
  // An agent that only reads the design is not at any step.
  box.hidden = !on || list.every((s) => s.state === 'open');
  const stops = run ? run.open.filter((d) => d.reasons).map(({ keys, reasons }) => ({ keys, reasons })) : [];
  if (run && !stops.length)
    for (const [key] of STEPS) {
      const reasons = savedErrors(run, key);
      if (reasons && !stops.some((s) => s.reasons === reasons)) stops.push({ keys: [key], reasons });
    }
  if (run?.final?.reasons.length) stops.push({ keys: ['final'], reasons: run.final.reasons });
  const notes = run?.final?.notes || [];
  const now = JSON.stringify([steps, stops, notes, run?.at]);
  if (now === stepsShown) return;
  stepsShown = now;
  agentStops = stops.map(({ keys, reasons }) => ({
    names: steps.filter((s) => keys.includes(s.key)).map((s) => s.name).join(' and '),
    reasons,
  }));
  agentNotes = notes;
  agentTab();
  const [items, said] = box.children;
  items.replaceChildren(
    ...list.map((s) => {
      const item = el('li', '', 'step ' + s.state),
        mark = el('i', STEP_MARKS[s.state]);
      mark.setAttribute('aria-hidden', 'true');
      if (s.key === run.at) item.setAttribute('aria-current', 'step');
      item.append(mark, el('span', s.name), el('span', ', ' + STEP_WORDS[s.state] + (s.note ? ', ' + s.note : ''), 'stepWord'));
      return item;
    }),
  );
  said.textContent = steps
    .filter((s) => s.state === 'blocked' || s.key === run.at)
    .map((s) => s.name + ' ' + STEP_WORDS[s.state])
    .join(', ');
}
// The reasons are in the bottom panel, on tabs that are there only when needed.
function agentTab() {
  const count = agentStops.reduce((n, s) => n + s.reasons.length, 0);
  $('agentErrors').hidden = !count;
  $('agentErrors').textContent = 'Agent errors (' + count + ')';
  $('agentNotes').hidden = !agentNotes.length;
  $('agentNotes').textContent = 'Review notes (' + agentNotes.length + ')';
  if (tab === 'agentErrors') count ? events() : switchTab('activity');
  if (tab === 'agentNotes') agentNotes.length ? events() : switchTab('activity');
}
