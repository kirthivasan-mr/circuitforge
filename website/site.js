const $ = (q, r = document) => r.querySelector(q);
const $$ = (q, r = document) => [...r.querySelectorAll(q)];

// 3D scenes
(async () => {
  if (!webgl) return document.documentElement.classList.add('nogl');
  try { await document.fonts.load('10px "Forge Silk"'); } catch {}
  const box = $('#journey');
  if (box) {
    const steps = $$('section', box);
    box.addEventListener('step', (e) => steps.forEach((s, i) => s.classList.toggle('now', i === e.detail)));
    journey($('canvas', box), box);
  }
  $$('[data-view]').forEach((c) => viewer(c, +c.dataset.view, { shift: 0.27, zoom: 2, turn: -0.7 }));
  const lg = $('#logger');
  if (lg) new IntersectionObserver((e, o) => {
    if (!e.some((x) => x.isIntersecting)) return;
    o.disconnect();
    const s = document.createElement('script'); s.src = 'logger.js';
    s.onload = () => viewer(lg, 0, { drag: true, zoom: 1.55, turn: 0.5, build: makeLogger });
    document.head.append(s);
  }, { rootMargin: '900px' }).observe(lg);
  const c = $('#viewer');
  if (c) {
    const about = ['5 V from USB-C to 3.3 V on a pin header, with a status light.', 'A 555 timer that blinks an LED about once per second.', 'An I2C sensor on a 32 mm round board with mounting holes.', 'Coin cell, push button, resistor and LED. The simplest board to build.'];
    const v = viewer(c, 0, { drag: true, zoom: 1.5 });
    const pick = (i) => { v.show(i); $('.info h3').textContent = BOARDS[i].name; $('.info p').textContent = about[i]; $$('.tabs button').forEach((b, j) => b.setAttribute('aria-pressed', i === j)); };
    BOARDS.forEach((b, i) => { const t = document.createElement('button'); t.type = 'button'; t.textContent = b.name; t.onclick = () => pick(i); $('.tabs').append(t); });
    pick(0);
  }
})();

// Before and after routing
$$('.wipe').forEach((w) => { $('input', w).oninput = (e) => w.style.setProperty('--at', e.target.value + '%'); });

// The demo starts from the beginning when you scroll to it, and stops when it is out of view. A click pauses it.
$$('.film video').forEach((v) => {
  let held = matchMedia('(prefers-reduced-motion: reduce)').matches, seen = false;
  const run = () => (seen && !held ? v.play().catch(() => {}) : v.pause());
  new IntersectionObserver((e) => {
    const now = e.at(-1);
    if (!now.isIntersecting) { seen = false; v.currentTime = 0; } else if (now.intersectionRatio >= 0.3) seen = true;
    run();
  }, { threshold: [0, 0.3] }).observe(v);
  v.onclick = () => { held = !v.paused; run(); };
});

// Cards catch the light of the pointer
$$('.bento').forEach((g) => g.addEventListener('pointermove', (e) => $$('.card', g).forEach((c) => { const r = c.getBoundingClientRect(); c.style.setProperty('--x', e.clientX - r.left + 'px'); c.style.setProperty('--y', e.clientY - r.top + 'px'); })));

// Copy buttons
document.addEventListener('click', async (e) => {
  const b = e.target.closest('[data-copy]');
  if (!b) return;
  const note = $('em', b) || b, old = note.textContent;
  try {
    await navigator.clipboard.writeText(b.dataset.copy ? $(b.dataset.copy).textContent : $('span', b).textContent);
    note.textContent = 'Copied';
  } catch {
    note.textContent = 'Press Ctrl+C';
    getSelection().selectAllChildren(b.dataset.copy ? $(b.dataset.copy) : $('span', b));
  }
  setTimeout(() => (note.textContent = old), 1800);
});

// A small two-layer router: A* with straight and diagonal steps, a price for turns and vias,
// and another try that starts with the nets that were missed.
{
  const svg = $('#maze');
  if (svg) {
    const W = 44, H = 22, D = [[1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1], [0, -1], [1, -1]];
    const first = () => ({ pins: [[14, 5, 29, 5], [4, 9, 39, 11], [4, 18, 39, 5]],
      wall: new Set([...Array(W * H).keys()].filter((c) => { const x = c % W, y = Math.floor(c / W); return y < 15 && (x === 21 || x === 22 || (y > 12 && x > 9 && x < 34)); })) });
    let s = first(), drag = null;
    const id = (x, y, l) => (l * H + y) * W + x;
    function path(net, used, via) {
      const [sx, sy, tx, ty] = s.pins[net], best = new Map(), from = new Map(), heap = [];
      const push = (f, g, n) => { let i = heap.push([f, g, n]) - 1; while (i) { const p = (i - 1) >> 1; if (heap[p][0] <= heap[i][0]) break; [heap[p], heap[i]] = [heap[i], heap[p]]; i = p; } };
      const pop = () => { const r = heap[0], e = heap.pop(); if (heap.length) { heap[0] = e; let i = 0; for (;;) { let c = 2 * i + 1; if (c >= heap.length) break; if (c + 1 < heap.length && heap[c + 1][0] < heap[c][0]) c++; if (heap[c][0] >= heap[i][0]) break; [heap[c], heap[i]] = [heap[i], heap[c]]; i = c; } } return r; };
      const far = (x, y) => { const a = Math.abs(x - tx), b = Math.abs(y - ty); return 10 * Math.max(a, b) + 4 * Math.min(a, b); };
      const free = (x, y, l) => x >= 0 && y >= 0 && x < W && y < H && !used.has(id(x, y, l)) && !(l === 0 && s.wall.has(y * W + x)) && !s.pins.some((p, i) => i !== net && l === 0 && (Math.hypot(p[0] - x, p[1] - y) < 1.5 || Math.hypot(p[2] - x, p[3] - y) < 1.5));
      const add = (g, x, y, l, d, prev) => { const n = id(x, y, l) * 9 + d; if (g < (best.get(n) ?? 1e9)) { best.set(n, g); from.set(n, prev); push(g + far(x, y), g, n); } };
      add(0, sx, sy, 0, 8, -1);
      while (heap.length) {
        const [, g, n] = pop();
        if (g > best.get(n)) continue;
        const d = n % 9, c = (n - d) / 9, x = c % W, y = Math.floor(c / W) % H, l = c >= W * H ? 1 : 0;
        if (x === tx && y === ty && l === 0) { const out = []; for (let m = n; m >= 0; m = from.get(m)) { const q = (m - (m % 9)) / 9; out.unshift([q % W, Math.floor(q / W) % H, q >= W * H ? 1 : 0]); } return out; }
        if (free(x, y, 1 - l)) add(g + via, x, y, 1 - l, 8, n);
        for (let e = 0; e < 8; e++) {
          const t = d === 8 ? 0 : Math.min((e - d + 8) % 8, (d - e + 8) % 8);
          if (t > 2) continue;
          const [dx, dy] = D[e];
          if (!free(x + dx, y + dy, l) || (dx && dy && !(free(x + dx, y, l) && free(x, y + dy, l)))) continue;
          add(g + (dx && dy ? 14 : 10) + t * 3, x + dx, y + dy, l, e, n);
        }
      }
    }
    function draw() {
      const via = +$('#viaCost').value * 20; // one square is 0.5 mm
      let order = [0, 1, 2], got = [], top = [];
      for (let pass = 0; pass < 4; pass++) {
        const used = new Set(); got = []; const missed = [];
        for (const n of order) { const p = path(n, used, via); if (p) { got[n] = p; p.forEach((c) => used.add(id(...c))); } else missed.push(n); }
        if (got.filter(Boolean).length > top.filter(Boolean).length) top = got;
        if (!missed.length) break;
        order = [...missed, ...order.filter((n) => !missed.includes(n))];
      }
      let vias = 0, len = 0;
      const lines = ['', ''], dots = [];
      top.forEach((p) => p && p.forEach((c, i) => {
        const q = p[i - 1];
        if (!q || q[2] !== c[2]) { if (q) { vias++; dots.push(c); } lines[c[2]] += `M${c[0] + 0.5} ${c[1] + 0.5}`; } else { lines[c[2]] += `L${c[0] + 0.5} ${c[1] + 0.5}`; len += Math.hypot(c[0] - q[0], c[1] - q[1]) / 2; }
      }));
      $('#art').innerHTML = [...s.wall].map((w) => `<rect x="${w % W}" y="${Math.floor(w / W)}" width="1" height="1" fill="#16233f"/>`).join('') +
        `<g fill="none" stroke-width=".5" stroke-linecap="round" stroke-linejoin="round"><path stroke="#1747b0" d="${lines[1]}"/><path stroke="#3aa5ff" d="${lines[0]}"/></g>` + dots.map((c) => `<circle cx="${c[0] + 0.5}" cy="${c[1] + 0.5}" r=".52" fill="#e2f1ff"/><circle cx="${c[0] + 0.5}" cy="${c[1] + 0.5}" r=".22" fill="#010307"/>`).join('');
      $$('#pins g').forEach((g) => { const [n, e] = g.dataset.pin.split(','); g.setAttribute('transform', `translate(${s.pins[n][+e] + 0.5} ${s.pins[n][+e + 1] + 0.5})`); });
      const miss = 3 - top.filter(Boolean).length;
      $('#routed').textContent = `${miss ? miss + ' not reached' : 'All reached'} · ${len.toFixed(1)} mm · ${vias} via${vias === 1 ? '' : 's'}`;
      $('#viaOut').textContent = (+$('#viaCost').value).toFixed(1) + ' mm';
    }
    svg.innerHTML = `<g id="art"></g><g id="pins">${[0, 1, 2].flatMap((n) => [0, 2].map((e) => `<g data-pin="${n},${e}" tabindex="0" role="button" aria-label="Pad ${'ABC'[n]}, move with the arrow keys" style="cursor:grab"><circle r="1.5" fill="transparent"/><circle r=".95" fill="#e2f1ff"/><text y=".42" font-size="1.2" text-anchor="middle" fill="#020a1c" font-weight="600">${'ABC'[n]}</text></g>`)).join('')}</g>`;
    const cell = (e) => { const r = svg.getBoundingClientRect(); return [Math.max(0, Math.min(W - 1, Math.floor((e.clientX - r.left) / r.width * W))), Math.max(0, Math.min(H - 1, Math.floor((e.clientY - r.top) / r.height * H)))]; };
    const move = ([n, e], x, y) => {
      if (x < 0 || y < 0 || x >= W || y >= H || s.wall.has(y * W + x) || s.pins.some((p, i) => [0, 2].some((f) => !(i === n && f === e) && Math.hypot(p[f] - x, p[f + 1] - y) < 2))) return;
      s.pins[n][e] = x; s.pins[n][e + 1] = y; draw();
    };
    svg.onpointerdown = (e) => {
      const g = e.target.closest('[data-pin]'), [x, y] = cell(e);
      if (g) { drag = g.dataset.pin.split(',').map(Number); svg.setPointerCapture(e.pointerId); return e.preventDefault(); }
      if (s.pins.some((p) => [0, 2].some((f) => Math.hypot(p[f] - x, p[f + 1] - y) < 2))) return;
      const near = [[x, y], [x + 1, y], [x, y + 1], [x + 1, y + 1]].filter(([a, b]) => a < W && b < H).map(([a, b]) => b * W + a), del = s.wall.has(near[0]);
      near.forEach((w) => (del ? s.wall.delete(w) : s.wall.add(w))); draw();
    };
    svg.onpointermove = (e) => drag && move(drag, ...cell(e));
    svg.onpointerup = svg.onpointercancel = () => (drag = null);
    svg.onkeydown = (e) => {
      const g = e.target.closest('[data-pin]'), d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
      if (!g || !d) return;
      e.preventDefault(); const p = g.dataset.pin.split(',').map(Number); move(p, s.pins[p[0]][p[1]] + d[0], s.pins[p[0]][p[1] + 1] + d[1]);
    };
    $('#viaCost').oninput = draw;
    $('#again').onclick = () => { s = first(); $('#viaCost').value = 7.5; draw(); };
    draw();
  }
}

// Track width for a current: IPC-2221, outer layer, 0.035 mm copper, 10 °C warming
{
  const amps = $('#amps');
  if (amps) {
    const show = () => {
      const area = (amps.value / (0.048 * 10 ** 0.44)) ** (1 / 0.725); // square mils
      const mm = area * 0.0254 ** 2 / 0.035;
      $('#ampsOut').textContent = (+amps.value).toFixed(1) + ' A';
      $('#widthOut').textContent = `at least ${(Math.ceil(mm * 100) / 100).toFixed(2)} mm wide`;
      $('#trk').style.height = mm * 60 + 'px';
    };
    amps.oninput = show;
    show();
  }
}
