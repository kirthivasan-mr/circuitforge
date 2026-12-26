'use strict';
let conversation = [],
  settings,
  connection = null;
const pane = document.querySelector('.chatpane');
function toggleChat(on) {
  pane.hidden = !on;
  document.querySelector('.right').hidden = on;
  $('chat').classList.toggle('on', on);
  if (on) {
    $('prompt').focus();
    $('messages').scrollTop = $('messages').scrollHeight;
  }
}
$('chat').onclick = () => toggleChat(pane.hidden);
$('hideChat').onclick = () => toggleChat(false);
function bubble(text, role = 'assistant') {
  const msg = el('div', text, 'bubble ' + role);
  $('messages').append(msg);
  msg.scrollIntoView({ block: 'nearest' });
  return msg;
}
function resetChat() {
  conversation = [];
  $('messages').replaceChildren();
  $('prompt').value = '';
  $('provider').value = 'offline';
  toggleChat(false);
  bubble(
    'I can edit your draft. Choose a starting point or type a command. Each turn can be undone in one step.',
  );
  const ideas = docs.some((d) => d.root)
    ? ['Build a voltage divider', 'Build an LED circuit', 'Build an RC filter']
    : ['Move TP3 to 30 28', 'Rotate TP3', 'Route TP1.1 to TP2.1'];
  $('suggestions').replaceChildren();
  for (const text of ideas) {
    const b = el('button', text);
    b.onclick = () => {
      $('prompt').value = text;
      $('prompt').focus();
    };
    $('suggestions').append(b);
  }
  api('ai_settings')
    .then((data) => {
      settings = data;
      providerLabel();
    })
    .catch(fail);
  providerLabel();
}
function providerLabel() {
  const model = connection
    ? connection.model + ' via ' + new URL(connection.url).host
    : settings
      ? settings.model + ' via ' + settings.host
      : 'configured provider';
  $('privacy').textContent =
    $('provider').value === 'offline'
      ? 'Local commands · No model connected'
      : 'Sends design context to ' + model;
  $('endpoint').textContent =
    'Current model · ' +
    model +
    '. Use a trusted HTTPS provider or a local server. Session settings override launch settings.';
  $('prompt').placeholder =
    $('provider').value === 'offline'
      ? 'Try “build an LED circuit”'
      : 'Ask about the design or request changes…';
}
$('connection').onsubmit = (e) => {
  e.preventDefault();
  const url = $('modelUrl').value.trim(),
    name = $('modelName').value.trim();
  if (!/^(https:\/\/|http:\/\/(localhost|127\.0\.0\.1):)/.test(url) || /[@?#]/.test(url) || !name) {
    $('endpoint').textContent =
      'Use HTTPS or a local loopback port. Remove URL credentials and query parameters and enter a model ID.';
    return;
  }
  connection = { url, model: name, key: $('modelKey').value };
  $('modelKey').value = '';
  $('provider').value = 'model';
  conversation = [];
  providerLabel();
  $('config').close();
};
$('forgetProvider').onclick = () => {
  connection = null;
  conversation = [];
  $('connection').reset();
  $('provider').value = 'offline';
  providerLabel();
  $('config').close();
};
$('config').onclose = () => {
  $('modelKey').value = '';
};
$('provider').onchange = () => {
  conversation = [];
  providerLabel();
};
$('settings').onclick = () => {
  $('modelUrl').value = connection?.url || 'http://127.0.0.1:11434/v1/chat/completions';
  $('modelName').value = connection?.model || settings?.model || '';
  providerLabel();
  $('config').showModal();
};
$('okConfig').onclick = () => $('config').close();
function required(ok, message) {
  if (!ok) throw Error(message);
}
function coord(x, y) {
  required(
    [x, y].every((v) => typeof v === 'number' && Number.isFinite(v) && Math.abs(v) < 2100),
    'Expected coordinates in mm.',
  );
  return [mm(x), mm(y)];
}
function unique(items, ref) {
  const matches = items.filter((p) => p.ref === ref);
  required(matches.length === 1, 'Expected one ' + ref + ' in the current design.');
  return matches[0];
}
function pinTarget(key, pcb, layer) {
  required(typeof key === 'string', 'Expected a reference and pin, such as R1.2.');
  const [ref, number] = key.split('.');
  const p = unique(pcb ? parts : sheet.symbols, ref);
  const pins = (pcb ? p.pads : pinsOf(p)).filter((k) => k.number === number);
  required(pins.length === 1, 'Unknown or ambiguous pin ' + key);
  const k = pins[0];
  if (!pcb) return k;
  required(k.through || p.layer === layer, 'Pad ' + key + ' is unavailable on ' + layer);
  return { xy: coord(p.x + k.dx, p.y + k.dy), net: k.net };
}
function placePart(name, ref, value, pt, angle = 0) {
  required(takesParts(sheet), 'Choose Open project → New circuit, or switch to the root sheet or a sheet used once below it.');
  const def = model.library.find((d) => d.lib === 'CircuitForge:' + name);
  required(def && [0, 90, 180, 270].includes(angle), 'Unknown part or unsupported rotation.');
  required(
    value == null || (typeof value === 'string' && value.length <= 128 && !/[\x00-\x1f]/.test(value)),
    'Invalid symbol value.',
  );
  required(ref == null || typeof ref === 'string', 'Invalid reference.');
  const p = newSymbol(def, ref, value, pt, angle);
  sheet.symbols.push(p);
  symbol = p;
  wire = null;
  return p;
}
function template(name) {
  required(['divider', 'filter', 'led'].includes(name), 'Unknown template.');
  required(takesParts(sheet), 'Start a New circuit or select the root sheet.');
  const xs = sheet.symbols.map((p) => p.xy[0]).concat(sheet.wires.flatMap((w) => w.points.map((p) => p[0])));
  const x = xs.length ? mm(Math.ceil((Math.max(...xs) + 20) / 1.27) * 1.27) : 101.6;
  const pt = (dx, dy) => coord(x + dx, 76.2 + dy);
  if (name === 'led') {
    placePart('Battery', null, '3V', pt(0, 0), 270);
    placePart('Resistor', null, '330', pt(15.24, -12.7));
    placePart('LED', null, 'Red', pt(30.48, 0), 90);
    addWires([pt(0, -5.08), pt(0, -12.7), pt(10.16, -12.7)]);
    addWires([pt(20.32, -12.7), pt(30.48, -12.7), pt(30.48, -5.08)]);
    addWires([pt(30.48, 5.08), pt(30.48, 12.7), pt(0, 12.7), pt(0, 5.08)]);
  } else {
    placePart('Resistor', null, '10k', pt(0, -7.62), 270);
    placePart(
      name === 'filter' ? 'Capacitor' : 'Resistor',
      null,
      name === 'filter' ? '100nF' : '10k',
      pt(0, 7.62),
      270,
    );
    placePart('Header_3', null, 'IN / OUT / GND', pt(30.48, 0));
    addWires([pt(0, -12.7), pt(20.32, -12.7), pt(20.32, -2.54), pt(25.4, -2.54)]);
    addWires([pt(0, -2.54), pt(0, 0), pt(0, 2.54)]);
    addWires([pt(0, 0), pt(25.4, 0)]);
    addWires([pt(0, 12.7), pt(20.32, 12.7), pt(20.32, 2.54), pt(25.4, 2.54)]);
  }
}
function executeAction(a) {
  required(a && typeof a === 'object', 'Invalid edit.');
  if (a.op === 'template') {
    template(a.name);
    return true;
  }
  if (a.op === 'add') {
    placePart(a.part, a.ref, a.value, coord(a.x, a.y), a.angle);
    return true;
  }
  if (a.op === 'connect' || a.op === 'route') {
    const pcb = a.op === 'route',
      layer = a.layer ?? 'F.Cu',
      width = a.width ?? 0.25;
    required(pcb || sheet, 'No schematic in this project.');
    const start = pinTarget(a.from, pcb, layer),
      end = pinTarget(a.to, pcb, layer);
    required(!same(start.xy, end.xy), 'Select distinct pins.');
    const via = a.via ?? [];
    required(Array.isArray(via) && via.length <= 64, 'Invalid waypoints.');
    const points = [start.xy];
    for (const pt of [...via, end.xy]) {
      required(Array.isArray(pt) && pt.length === 2, 'Invalid waypoint.');
      points.push(...bend(points.at(-1), coord(...pt), !pcb).slice(1));
    }
    if (pcb) {
      required(
        [...$('copper').options].some((o) => o.value === layer) && Number.isFinite(width) && width >= 0.01 && width <= 10,
        'Unsupported layer or track width.',
      );
      required(start.net && start.net === end.net, 'PCB pads must share a named net.');
      routes = [...routes, { id: crypto.randomUUID(), net: start.net, layer, width, points: bevel(points, width) }];
    } else addWires(points);
    return !pcb;
  }
  required(['move', 'rotate', 'set'].includes(a.op), 'Unsupported action. No edits applied.');
  const schematic = a.op === 'set' || (a.view ?? (sch ? 'schematic' : 'pcb')) === 'schematic';
  required(!a.view || ['pcb', 'schematic'].includes(a.view), 'Invalid view.');
  const p = unique(schematic ? sheet?.symbols || [] : parts, a.ref);
  required(schematic ? !p.locked : active(p), 'Read-only selection.');
  if (a.op === 'set') {
    required(
      typeof a.value === 'string' && a.value.trim() && a.value.length <= 128 && !/[\x00-\x1f]/.test(a.value),
      'Invalid value.',
    );
    p.value = a.value;
  } else if (a.op === 'rotate') rotatePart(p, schematic);
  else if (schematic) p.xy = coord(a.x, a.y);
  else {
    const to = coord(a.x, a.y);
    movePart(p, () => ([p.x, p.y] = to));
  }
  if (schematic) {
    symbol = p;
    wire = null;
  } else chosen = p;
  return schematic;
}
function offline(text) {
  const input = text
    .trim()
    .replace(/[.!]$/, '')
    .replace(/^please\s+/i, '');
  let m, action;
  if (
    /^(?:build|create|design|make|add)\s+(?:an? )?(?:voltage divider|led(?: circuit)?|rc (?:low.pass )?filter)$/i.test(
      input,
    )
  ) {
    action = {
      op: 'template',
      name: /divider/i.test(input) ? 'divider' : /led/i.test(input) ? 'led' : 'filter',
    };
  } else if ((m = input.match(/^rotate\s+(\w+)(?:\s+90°?)?$/i)))
    action = { op: 'rotate', ref: m[1].toUpperCase() };
  else if ((m = input.match(/^move\s+(\w+)\s+(?:to\s+)?(-?[\d.]+)[ ,]+(-?[\d.]+)(?:\s*mm)?$/i)))
    action = { op: 'move', ref: m[1].toUpperCase(), x: +m[2], y: +m[3] };
  else if ((m = input.match(/^set\s+(\w+)\s+(?:to\s+)?(.+)$/i)))
    action = { op: 'set', ref: m[1].toUpperCase(), value: m[2] };
  else if ((m = input.match(/^(connect|wire|route)\s+(\w+\.\w+)\s+(?:to\s+)?(\w+\.\w+)$/i)))
    action = {
      op: m[1].toLowerCase() === 'route' ? 'route' : 'connect',
      from: m[2].toUpperCase(),
      to: m[3].toUpperCase(),
    };
  else if ((m = input.match(/^add\s+(\w+)(?:\s+(\w+))?\s+at\s+(-?[\d.]+)[ ,]+(-?[\d.]+)$/i))) {
    const part = model.library.find((d) => d.lib.split(':')[1].toLowerCase() === m[1].toLowerCase());
    action = { op: 'add', part: part?.lib.split(':')[1], ref: m[2]?.toUpperCase(), x: +m[3], y: +m[4] };
  }
  required(
    action,
    'Offline commands support templates, add, move, rotate, set, connect and route. See Setup for examples or select AI model for free-form requests.',
  );
  return {
    message:
      action.op === 'template'
        ? 'Placed three wired symbols. Verify the connections and component values before use.'
        : 'Updated the draft.',
    actions: [action],
  };
}
function context(message) {
  const refs = (arr, p) =>
    [...new Set([p, ...arr.filter((o) => message.toUpperCase().includes(o.ref)), ...arr])]
      .filter(Boolean)
      .slice(0, 45);
  return {
    message,
    recent: conversation.slice(-6),
    view: sch ? 'schematic' : 'pcb',
    selected: (sch ? symbol : chosen)?.ref,
    library: model.library.map((d) => [
      d.lib.split(':')[1],
      d.prefix,
      d.pins.map((k) => [k.number, k.xy[0], -k.xy[1], k.name]),
    ]),
    board: refs(parts, chosen).map((p) => [
      p.ref,
      p.value,
      p.x,
      p.y,
      p.angle_deg,
      p.pads.slice(0, 20).map((k) => [k.number, k.net, mm(p.x + k.dx), mm(p.y + k.dy)]),
    ]),
    rootSheet: takesParts(sheet),
    symbols: sheet
      ? refs(sheet.symbols, symbol).map((p) => [
          p.ref,
          p.value,
          p.lib,
          p.xy,
          p.angle,
          pinsOf(p)
            .slice(0, 20)
            .map((k) => [k.number, k.xy]),
        ])
      : [],
    wireSegments: sheet?.wires.slice(-120).map((w) => w.points),
    draftRoutes: routes.slice(-20),
    pending: pendingCount(),
  };
}
// Chat edits stay in the draft. The user starts the checks, and saves.
function offerCheck(reply) {
  document.querySelectorAll('#messages .check').forEach((b) => b.remove());
  const b = el('button', 'Run design checks', 'check');
  b.onclick = () => {
    b.remove();
    task('Running KiCad design checks…', checkDesign);
  };
  reply.append(document.createElement('br'), b);
}
$('prompt').onkeydown = (e) => {
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault();
    $('send').requestSubmit();
  }
};
$('send').onsubmit = (e) => {
  e.preventDefault();
  const message = $('prompt').value.trim();
  if (!message || busy || drag) return;
  const online = $('provider').value === 'model';
  cancelTool();
  bubble(message, 'user');
  $('prompt').value = '';
  task(online ? 'Waiting for model…' : 'Editing draft…', async () => {
    const reply = bubble(online ? 'Thinking…' : 'Applying…');
    try {
      const plan = online ? await api('chat', { connection, input: context(message) }) : offline(message);
      required(Array.isArray(plan.actions) && plan.actions.length <= 64, 'Too many actions.');
      const oldChosen = chosen,
        oldSymbol = symbol?.id;
      let view = sch;
      if (plan.actions.length) {
        try {
          const definitions = new Map((sheet?.symbols || []).map(p => [p.ref, p.lib]));
          for (const action of plan.actions) {
            if (action.op === 'add') definitions.set(action.ref, 'CircuitForge:' + action.part);
            if (['add','set'].includes(action.op) && action.value != null) {
              const checked = await api('component', { lib: definitions.get(action.ref), value: action.value });
              required(!checked.issue, checked.issue);
              action.value = checked.data.value;
            }
          }
          commitEdit(
            'Chat · ' + message.slice(0, 64),
            () => {
              for (const action of plan.actions) view = executeAction(action);
            },
            true,
          );
        } catch (err) {
          chosen = oldChosen;
          symbol = sheet?.symbols.find((p) => p.id === oldSymbol);
          inspect();
          renderList();
          throw err;
        }
        const selected = symbol;
        setView(view);
        if (view && selected) pickSymbol(selected);
        else if (!view && chosen) select(chosen, true);
        switchTab('changes');
      }
      reply.textContent =
        plan.message +
        (plan.actions.length
          ? '\n\n' +
            plan.actions
              .map((a) => [a.op, a.name || a.ref || a.from, a.to].filter(Boolean).join(' '))
              .join(' · ') +
            ' · Review Changes or undo.'
          : '');
      conversation.push({ message, reply: reply.textContent.slice(0, 1500) });
      if (plan.actions.length && pendingCount()) offerCheck(reply);
    } catch (err) {
      reply.classList.add('bad');
      reply.textContent = err.message;
      log(err.message, 'bad');
    }
    reply.scrollIntoView({ block: 'nearest' });
  });
};
openBoard('default');
