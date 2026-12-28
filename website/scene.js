// The boards in 3D. Everything is built from the example files in boards.js; three.js draws it.
const TOP = 0.8; // half of a 1.6 mm board
const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
const ease = (a, b, v) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };
const mix = (a, b, t) => a + (b - a) * t;
const still = matchMedia('(prefers-reduced-motion: reduce)').matches;

// Tracks that are not ground: a ground pour leaves a gap around them.
const hot = (b, l) => b.tracks.filter((t) => t[1] === l && t[0] !== b.pour);

// Light lines: every piece is a flat strip, and the shader draws a round bar with a halo in it.
const lineShader = {
  vertexShader: `attribute vec4 ends; attribute vec4 info; varying vec2 vP; varying vec4 vE; varying vec4 vI;
    void main(){ vP = position.xz; vE = ends; vI = info; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.); }`,
  fragmentShader: `precision highp float; varying vec2 vP; varying vec4 vE; varying vec4 vI;
    uniform float time, show, alpha, halo, scan, pulse; uniform vec3 core, glow;
    void main(){
      vec2 a = vE.xy, b = vE.zw, ab = b - a; float len = max(length(ab), 1e-4);
      float h = clamp(dot(vP - a, ab) / (len * len), 0., 1.), d = length(vP - a - ab * h), at = vI.y + h * len;
      float head = clamp((show * 1.5 - vI.w * .5), 0., 1.) * (vI.z + 1.);
      if (show <= 0. || at >= head) discard;
      float aa = fwidth(d) + .001, line = 1. - smoothstep(vI.x - aa, vI.x + aa, d);
      float air = exp(-max(d - vI.x, 0.) * 3.2) * halo * smoothstep(1.3, .5, d);
      float run = pow(max(0., 1. - abs(fract(at / 26. - time * .32 + vI.w * 3.) - .5) * 7.), 2.) * pulse;
      float tip = show < 1. && head < vI.z + .9 ? exp(-abs(head - at) * 1.1) * 1.6 : 0.;
      float beam = exp(-abs(vP.x - scan) * .55) * .9;
      float hot = run + tip + beam;
      vec3 c = core * line * (.62 + hot * .7) + vec3(.75, .9, 1.) * line * clamp(hot, 0., 1.) * .75 + glow * air * (.42 + hot * .9);
      gl_FragColor = vec4(c * alpha, 1.);
    }`,
};
function lines(list, y, opt = {}) {
  // list: [{pts: [[x, z], …], w, seed}]
  const pos = [], ends = [], info = [], idx = [], M = opt.margin ?? 1.3;
  for (const { pts, w, seed = 0 } of list) {
    let total = 0, at = 0;
    for (let i = 1; i < pts.length; i++) total += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
    for (let i = 1; i < pts.length; i++) {
      const [ax, az] = pts[i - 1], [bx, bz] = pts[i], l = Math.hypot(bx - ax, bz - az);
      if (l < 1e-4) continue;
      const ux = (bx - ax) / l, uz = (bz - az) / l, m = w / 2 + M, n = pos.length / 3;
      for (const [s, t] of [[-1, -1], [-1, 1], [1, 1], [1, -1]]) {
        const [cx, cz] = s < 0 ? [ax, az] : [bx, bz];
        pos.push(cx + ux * s * m - uz * t * m, y, cz + uz * s * m + ux * t * m);
        ends.push(ax, az, bx, bz); info.push(w / 2, at, total, seed);
      }
      idx.push(n, n + 1, n + 2, n, n + 2, n + 3);
      at += l;
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('ends', new THREE.Float32BufferAttribute(ends, 4));
  g.setAttribute('info', new THREE.Float32BufferAttribute(info, 4));
  g.setIndex(idx);
  const mat = new THREE.ShaderMaterial({
    ...lineShader, side: THREE.DoubleSide, transparent: true, depthWrite: false,
    blending: THREE.CustomBlending, blendEquation: THREE.MaxEquation, blendSrc: THREE.OneFactor, blendDst: THREE.OneFactor,
    uniforms: { time: { value: 0 }, show: { value: 1 }, alpha: { value: 1 }, halo: { value: opt.halo ?? 1 }, scan: { value: 1e4 }, pulse: { value: opt.pulse ?? 1 },
      core: { value: new THREE.Color().setRGB(...(opt.core || [0.1, 0.56, 1]), THREE.LinearSRGBColorSpace) }, glow: { value: new THREE.Color().setRGB(...(opt.glow || [0, 0.3, 1]), THREE.LinearSRGBColorSpace) } },
  });
  const mesh = new THREE.Mesh(g, mat);
  mesh.frustumCulled = false; mesh.renderOrder = opt.order ?? 5;
  return mesh;
}
const points = (d) => d.split('M').filter(Boolean).map((s) => {
  const c = s.match(/^([-\d.]+) ([-\d.]+)a([\d.]+)/);
  if (c) return [...Array(25)].map((_, i) => [+c[1] + +c[3] * (1 - Math.cos(i * Math.PI / 12)), +c[2] + +c[3] * Math.sin(i * Math.PI / 12)]);
  const p = s.replace('Z', '').split('L').map((q) => q.trim().split(' ').map(Number));
  return s.includes('Z') ? [...p, p[0]] : p;
});

function rounded(w, h, r, x = -w / 2, y = -h / 2) {
  const s = new THREE.Shape(); r = Math.min(r, w / 2, h / 2);
  s.moveTo(x + r, y).lineTo(x + w - r, y).absarc(x + w - r, y + r, r, -Math.PI / 2, 0).lineTo(x + w, y + h - r).absarc(x + w - r, y + h - r, r, 0, Math.PI / 2).lineTo(x + r, y + h).absarc(x + r, y + h - r, r, Math.PI / 2, Math.PI).lineTo(x, y + r).absarc(x + r, y + r, r, Math.PI, Math.PI * 1.5);
  return s;
}
// A block standing on y = 0. x and z give its middle.
function block(w, d, h, r = 0.1, x = 0, z = 0, y = 0, bevel = Math.min(0.07, h / 4)) {
  const g = new THREE.ExtrudeGeometry(rounded(w - 2 * bevel, d - 2 * bevel, r), { depth: h - 2 * bevel, bevelSize: bevel, bevelThickness: bevel, bevelSegments: 3, curveSegments: 10 });
  return g.rotateX(-Math.PI / 2).translate(x, y + bevel, z);
}
function canvasMap(w, h, px, draw, srgb = true) {
  const c = document.createElement('canvas'); c.width = w * px; c.height = h * px;
  const g = c.getContext('2d'); g.scale(px, px); g.lineCap = g.lineJoin = 'round'; draw(g);
  const t = new THREE.CanvasTexture(c); t.anisotropy = 8; if (srgb) t.colorSpace = THREE.SRGBColorSpace;
  return t;
}

let shared;
function kit() {
  if (shared) return shared;
  const m = (color, metalness, roughness, more) => new THREE.MeshStandardMaterial({ color, metalness, roughness, envMapIntensity: 1.1, ...more });
  return (shared = {
    chip: m(0x090b10, 0.15, 0.3), metal: m(0xbfd2f2, 1, 0.22), shell: m(0x7fa6d0, 1, 0.27), cap: m(0x0f4a9c, 0.2, 0.4), dark: m(0x0c0f16, 0.3, 0.45),
    lens: () => m(0x9fd4ff, 0, 0.3, { emissive: 0x2a9bff, emissiveIntensity: 2.2 }),
  });
}
function partMesh(p, pads, K) {
  const g = new THREE.Group(), [x, z, w, d] = p.box, add = (geo, mat) => { const m = new THREE.Mesh(geo, mat); g.add(m); return m; };
  const cx = x + w / 2, cz = z + d / 2;
  let height = 1, lens;
  if (/^[CR]_\d/.test(p.fp) || /^LED_\d/.test(p.fp)) {
    const cap = p.fp[0] === 'C', led = p.fp[0] === 'L', h = cap ? 1.05 : led ? 0.6 : 0.55; height = h;
    add(block(w * 0.62, d - 0.08, h - 0.04, 0.05), led ? K.chip : cap ? K.cap : K.chip);
    for (const s of [-1, 1]) add(block(w * 0.24, d, h, 0.06, s * w * 0.38), K.metal);
    if (led) { lens = K.lens(); add(block(w * 0.44, d * 0.72, h + 0.3, 0.18), lens); }
  } else if (/^(SOT|SOIC)/.test(p.fp)) {
    const h = p.fp[1] === 'O' && p.fp[2] === 'T' ? 1.1 : 1.5; height = h;
    add(block(w, d, h, 0.12, cx, cz, 0.1, 0.1), K.chip);
    for (const q of pads) {
      const dx = q[2] - p.x, dz = q[3] - p.y, s = Math.sign(dx), edge = s * w / 2, out = Math.abs(dx - edge);
      add(block(out * 0.62, 0.4, 0.16, 0.04, dx, dz, 0.05, 0.03), K.metal);
      add(block(0.16, 0.4, h * 0.52, 0.04, edge + s * out * 0.62, dz, 0.05, 0.03), K.metal);
      add(block(out * 0.62, 0.4, 0.16, 0.04, edge + s * out * 0.3, dz, h * 0.42, 0.03), K.metal);
    }
    const t = p.val.replace('-3.3', ''), map = canvasMap(d, w, 110, (c) => { c.fillStyle = '#a9c8ff'; c.textAlign = 'center'; c.font = `${Math.min(w * 0.34, d * 1.3 / t.length)}px "Forge Silk"`; c.fillText(t, d / 2, w * 0.62); c.beginPath(); c.arc(d * 0.86, w * 0.2, 0.13, 0, 7); c.fill(); });
    const label = add(new THREE.PlaneGeometry(d, w), new THREE.MeshBasicMaterial({ map, transparent: true }));
    label.rotation.set(-Math.PI / 2, 0, Math.PI / 2); label.position.y = h + 0.12;
  } else if (/^USB/.test(p.fp)) {
    height = 3.3;
    const s = rounded(w, 3.2, 1.45), hole = rounded(w - 0.7, 2.5, 1.1); s.holes.push(hole);
    add(new THREE.ExtrudeGeometry(s, { depth: 7, bevelSize: 0.05, bevelThickness: 0.05, bevelSegments: 2, curveSegments: 18 }).translate(0, 1.66, -2.9), K.shell);
    add(new THREE.ExtrudeGeometry(hole, { depth: 0.4, bevelEnabled: false }).translate(0, 1.66, -2.6), K.dark);
    add(new THREE.BoxGeometry(6.6, 0.7, 5).translate(0, 1.66, 0.6), K.dark);
    add(new THREE.BoxGeometry(5.6, 0.06, 2.4).translate(0, 2.04, 1.7), K.metal);
  } else if (/^PinHeader/.test(p.fp)) {
    height = 8;
    pads.forEach((q, i) => { add(block(2.5, 2.5, 2.5, 0.4, 0, i * 2.54, 0, 0.12), K.chip); add(new THREE.BoxGeometry(0.64, 9.4, 0.64).translate(0, 3.9, i * 2.54), K.metal); });
  } else if (/^Battery/.test(p.fp)) {
    height = 5;
    add(new THREE.CylinderGeometry(11, 11.2, 2.2, 72).translate(15.29, 1.1, 0), K.dark);
    add(new THREE.CylinderGeometry(10, 10, 3, 72).translate(15.29, 2.2, 0), K.shell);
    add(new THREE.TorusGeometry(8.7, 0.12, 8, 90).rotateX(Math.PI / 2).translate(15.29, 3.7, 0), K.metal);
    add(block(9.5, 3.4, 0.3, 1.6, 2.6, 0, 3.85), K.metal); add(block(0.5, 3.4, 3.9, 0.1, -1.7), K.metal);
  } else if (/^LED_D/.test(p.fp)) {
    height = 8; lens = K.lens();
    add(new THREE.CylinderGeometry(2.9, 2.9, 1, 40).translate(1.27, 0.6, 0), lens); add(new THREE.CapsuleGeometry(2.45, 3.4, 12, 36).translate(1.27, 3.6, 0), lens);
  } else if (/^R_Axial/.test(p.fp)) {
    height = 2.5;
    add(new THREE.CapsuleGeometry(1.15, 3.9, 10, 28).rotateZ(Math.PI / 2).translate(3.81, 1.3, 0), K.cap);
    add(new THREE.CylinderGeometry(0.28, 0.28, 8, 12).rotateZ(Math.PI / 2).translate(3.81, 1.3, 0), K.metal);
    [2.2, 3.2, 4.2, 5.4].forEach((X) => add(new THREE.CylinderGeometry(1.18, 1.18, 0.4, 28).rotateZ(Math.PI / 2).translate(X, 1.3, 0), X > 5 ? K.metal : K.chip));
    for (const X of [0, 7.62]) add(new THREE.CylinderGeometry(0.28, 0.28, 1.5, 12).translate(X, 0.6, 0), K.metal);
  } else if (/^SW/.test(p.fp)) {
    height = 5;
    add(block(w, d, 3.5, 0.3, cx, cz), K.shell); add(new THREE.CylinderGeometry(1.7, 1.7, 1.8, 36).translate(cx, 4.2, cz), K.chip);
  }
  g.userData = { lens, height };
  return g;
}

function makeBoard(b) {
  const K = kit(), W = b.w, H = b.h, ox = W / 2, oz = H / 2, root = new THREE.Group(), fade = [];
  const std = (o) => { const m = new THREE.MeshStandardMaterial({ envMapIntensity: 1, ...o }); fade.push(m); return m; };
  const outline = b.round ? new THREE.Shape().absarc(0, 0, ox, 0, Math.PI * 2) : rounded(W, H, 1);
  const flat = (y, mat, order) => {
    const g = new THREE.ShapeGeometry(outline, 48), p = g.attributes.position, uv = g.attributes.uv;
    for (let i = 0; i < p.count; i++) uv.setXY(i, p.getX(i) / W + 0.5, p.getY(i) / H + 0.5);
    const m = new THREE.Mesh(g.rotateX(-Math.PI / 2), mat); m.position.y = y; if (order) m.renderOrder = order; return m;
  };
  const px = Math.min(58, 2048 / Math.max(W, H));
  const stroke = (g, extra) => hot(b, 'F').forEach((t) => { g.lineWidth = t[2] + extra; g.stroke(new Path2D(t[3])); });
  const padFill = (g, grow, pick) => b.pads.filter(pick).forEach((p) => { g.save(); g.translate(p[2], p[3]); g.rotate(-p[6] * Math.PI / 180); const w = p[4] + 2 * grow, h = p[5] + 2 * grow; g.beginPath(); g.roundRect(-w / 2, -h / 2, w, h, p[7] === 'o' || p[7] === 'c' ? Math.min(w, h) / 2 : 0.2); g.fill(); g.restore(); });
  const face = canvasMap(W, H, px, (g) => {
    g.fillStyle = '#04060b'; g.fillRect(0, 0, W, H);
    if (b.pour) { g.fillStyle = '#0a1120'; if (b.round) { g.beginPath(); g.arc(ox, oz, ox - 0.5, 0, 7); g.fill(); } else g.fillRect(0.5, 0.5, W - 1, H - 1); g.strokeStyle = g.fillStyle = '#04060b'; stroke(g, 0.55); padFill(g, 0.28, (p) => p[9] !== b.pour); }
  });
  // base
  const core = new THREE.Group();
  const slab = new THREE.Mesh(new THREE.ExtrudeGeometry(outline, { depth: TOP * 2, bevelEnabled: false, curveSegments: 48 }).rotateX(-Math.PI / 2).translate(0, -TOP, 0), std({ color: 0x070a12, metalness: 0.3, roughness: 0.42 }));
  core.add(slab, flat(TOP + 0.01, std({ map: face, metalness: 0.1, roughness: 0.5, envMapIntensity: 0.22 })));
  const rim = b.round ? [[...Array(97)].map((_, i) => [ox * Math.cos(i * Math.PI / 48), ox * Math.sin(i * Math.PI / 48)])] : [outline.getPoints(8).map((p) => [p.x, -p.y])].map((p) => [...p, p[0]]);
  const edge = lines(rim.map((pts) => ({ pts, w: 0.07 })), 0, { halo: 0.75, pulse: 0.5 }); core.add(edge);
  // copper
  const trk = (l) => b.tracks.filter((t) => t[1] === l).map((t, i, a) => ({ pts: points(t[3])[0].map(([x, y]) => [x - ox, y - oz]), w: t[2], seed: i / a.length }));
  const front = new THREE.Group(), back = new THREE.Group();
  const F = lines(trk('F'), TOP + 0.035), B = lines(trk('B'), -TOP - 0.035, { core: [0.05, 0.36, 0.95] });
  front.add(F); back.add(B);
  const pad = new THREE.MeshStandardMaterial({ color: 0xa9c4f2, metalness: 1, roughness: 0.3 }); fade.push(pad);
  b.pads.forEach((p) => {
    const r = p[7] === 'o' || p[7] === 'c' ? Math.min(p[4], p[5]) / 2 : 0.2, s = rounded(p[4], p[5], r);
    if (p[8].length) { const [a, c = a] = p[8]; if (a >= p[4]) return; s.holes.push(rounded(a, c, Math.min(a, c) / 2)); }
    for (const [grp, y] of p[8].length ? [[front, TOP + 0.045], [back, -TOP - 0.075]] : [[front, TOP + 0.045]]) {
      const m = new THREE.Mesh(new THREE.ExtrudeGeometry(s, { depth: 0.03, bevelEnabled: false }).rotateX(-Math.PI / 2), pad);
      m.position.set(p[2] - ox, y, p[3] - oz); m.rotation.y = p[6] * Math.PI / 180; grp.add(m);
    }
  });
  b.vias.forEach((v) => { for (const [g, y] of [[front, TOP + 0.05], [back, -TOP - 0.05]]) { const m = new THREE.Mesh(new THREE.TorusGeometry(0.23, 0.09, 8, 24).rotateX(Math.PI / 2), pad); m.position.set(v[0] - ox, y, v[1] - oz); g.add(m); } });
  let pour;
  if (b.pour) {
    const map = canvasMap(W, H, px / 1.5, (g) => {
      g.fillStyle = '#0b5cff'; if (b.round) { g.beginPath(); g.arc(ox, oz, ox - 0.5, 0, 7); g.fill(); } else g.fillRect(0.5, 0.5, W - 1, H - 1);
      g.globalCompositeOperation = 'destination-out'; stroke(g, 0.5); padFill(g, 0.25, (p) => p[9] !== b.pour);
    });
    pour = flat(TOP + 0.022, new THREE.MeshBasicMaterial({ map, transparent: true, opacity: 0, depthWrite: false, side: THREE.DoubleSide }), 3); front.add(pour);
  }
  // print
  const printMat = new THREE.MeshBasicMaterial({ transparent: true, depthWrite: false, side: THREE.DoubleSide, map: canvasMap(W, H, px, (g) => {
    g.strokeStyle = g.fillStyle = '#c9dcff'; g.lineWidth = 0.13; g.stroke(new Path2D(b.silk)); g.textAlign = 'center'; g.font = '1.45px "Forge Silk"';
    b.parts.forEach((p) => { g.save(); g.translate(p.t[0], p.t[1]); g.rotate(-p.t[2] * Math.PI / 180); g.fillText(p.ref, 0, 0.5); g.restore(); });
  }) });
  const print = flat(TOP + 0.09, printMat, 6);
  const parts = new THREE.Group(), lenses = [];
  b.parts.forEach((p) => { const m = partMesh(p, b.pads.filter((q) => q[0] === p.ref), K); if (m.userData.lens) lenses.push(m.userData.lens); m.position.set(p.x - ox, TOP + 0.05, p.y - oz); m.rotation.y = p.a * Math.PI / 180; parts.add(m); });
  root.add(core, front, back, print, parts);
  const glows = [F, B, edge];
  return {
    root, b,
    set({ time = 0, copper = 1, body = 1, explode = 0, plane = 0, scan = 1e4, lift = 0, led = 1 } = {}) {
      glows.forEach((m) => { m.material.uniforms.time.value = time; m.material.uniforms.scan.value = scan; });
      F.material.uniforms.show.value = B.material.uniforms.show.value = copper; edge.material.uniforms.alpha.value = body;
      fade.forEach((m) => { m.opacity = body; m.transparent = body < 0.995; m.visible = body > 0.01; });
      printMat.opacity = body; print.visible = body > 0.01; if (pour) { pour.material.opacity = plane; pour.visible = plane > 0.01; }
      parts.children.forEach((m, i, a) => { const t = clamp(lift * 1.6 - i / a.length * 0.6); m.userData.up = t * t * 46; m.position.y = TOP + 0.05 + m.userData.up + explode * 11; m.visible = t < 0.98; m.rotation.x = t * 1.2; });
      print.position.y = TOP + 0.09 + explode * 6.6; front.position.y = explode * 3.4; back.position.y = -explode * 4;
      lenses.forEach((m) => { m.emissiveIntensity = 0.15 + led * 2.4; });
    },
  };
}

function makeSheet(b) {
  // the schematic as light, lying in the same place as the board
  const sc = b.sch, k = 0.31, X = (x) => (x - 99) * k, Z = (y) => (y - 78) * k, g = new THREE.Group();
  const conv = (d) => points(d).map((p) => p.map(([x, y]) => [X(x), Z(y)]));
  const shapes = sc.syms.flatMap((s, i) => conv(s.body + s.line + s.solid).map((pts) => ({ pts, w: 0.09, seed: i / sc.syms.length })));
  const a = lines(shapes, 0, { margin: 0.7, halo: 0.7, pulse: 0, core: [0.55, 0.8, 1] }), w = lines(conv(sc.wires).map((pts, i, n) => ({ pts, w: 0.1, seed: i / n.length })), 0, { margin: 0.9, halo: 1 });
  const TW = 48, TH = 18, text = new THREE.Mesh(new THREE.PlaneGeometry(TW, TH).rotateX(-Math.PI / 2), new THREE.MeshBasicMaterial({ transparent: true, depthWrite: false, side: THREE.DoubleSide, map: canvasMap(TW, TH, 50, (c) => {
    c.translate(TW / 2, TH / 2); c.fillStyle = '#e6f1ff';
    const put = (t, x, y, size, al = 'left', col = '#e6f1ff', turn) => { c.save(); c.translate(X(x), Z(y)); if (turn) c.rotate(-Math.PI / 2); c.fillStyle = col; c.textAlign = al; c.font = `${size}px "Forge Silk"`; c.fillText(t, 0, 0); c.restore(); };
    sc.syms.forEach((s) => {
      if (s.ref[0] === '#') { if (!/FLG/.test(s.ref)) put(s.val, s.x, s.val === 'GND' ? s.y + 5 : s.y - 3.4, 0.55, 'center', '#5f9dff'); return; }
      const d = { R2: -1, D1: -1 }[s.ref] || 1, al = d < 0 ? 'right' : 'left';
      if (s.names.length || s.ref === 'J2') put(`${s.ref}  ${s.val}`, s.x, s.y - (s.ref === 'J1' ? 14.6 : s.ref === 'J2' ? 4.6 : 7), 0.8, 'center');
      else { put(s.ref, s.x + 2.4 * d, s.y - 0.4, 0.8, al); put(s.val, s.x + 2.4 * d, s.y + 2.3, 0.58, al, '#7ea7e8'); }
      s.names.forEach(([n, x, y, r]) => (r === 90 ? put(n, x + 0.7, y, 0.5, 'left', '#7ea7e8', 1) : put(n, x, y + 0.7, 0.5, r === 180 ? 'right' : 'left', '#7ea7e8')));
    });
  }) }));
  text.renderOrder = 7; g.add(a, w, text);
  return { root: g, set(show, alpha, time) { for (const m of [a, w]) { m.material.uniforms.show.value = show; m.material.uniforms.alpha.value = alpha; m.material.uniforms.time.value = time; } text.material.opacity = alpha * ease(0.4, 1, show); g.visible = alpha > 0.01; } };
}

// The data logger: part shapes from KiCad's 3D export, faces from its board render (logger.js)
function makeLogger() {
  const L = LOGGER, raw = Uint8Array.from(atob(L.data), (c) => c.charCodeAt(0)).buffer, root = new THREE.Group(), parts = new THREE.Group();
  const mats = L.mats.map((c) => { const hi = Math.max(...c), metal = hi > 0.35 && hi < 0.8; return new THREE.MeshStandardMaterial({ color: new THREE.Color(...c), metalness: metal ? 0.75 : 0.1, roughness: metal ? 0.34 : 0.45, envMapIntensity: metal ? 0.6 : 0.3 }); });
  for (const [name, geos] of L.parts) {
    const g = new THREE.Group(); g.name = name;
    for (const [mat, at, n, count] of geos) {
      const q = new Int16Array(raw, at, n * 3), pos = new Float32Array(n * 3); for (let i = 0; i < pos.length; i++) pos[i] = q[i] / 500;
      const nor = at + Math.ceil(n * 6 / 4) * 4, geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(pos, 3)); geo.setAttribute('normal', new THREE.BufferAttribute(new Int8Array(raw, nor, n * 3), 3, true));
      geo.setIndex(new THREE.BufferAttribute(new Uint32Array(raw, nor + Math.ceil(n * 3 / 4) * 4, count), 1)); g.add(new THREE.Mesh(geo, mats[mat]));
    }
    parts.add(g);
  }
  const s = new THREE.Shape(), a = L.w / 2, b = L.h / 2; s.moveTo(-a, -b).lineTo(a, -b).lineTo(a, b).lineTo(-a, b).closePath();
  for (const [x, y, d] of L.holes) s.holes.push(new THREE.Path().absarc(x, -y, d / 2, 0, Math.PI * 2, true));
  root.add(new THREE.Mesh(new THREE.ExtrudeGeometry(s, { depth: TOP * 2, bevelEnabled: false, curveSegments: 32 }).rotateX(-Math.PI / 2).translate(0, -TOP, 0), new THREE.MeshStandardMaterial({ color: 0x0a101c, metalness: 0.2, roughness: 0.5 })));
  const face = (src, y, below) => {
    const map = new THREE.Texture(), img = new Image(); map.colorSpace = THREE.SRGBColorSpace; map.anisotropy = 8; img.onload = () => { map.image = img; map.needsUpdate = true; }; img.src = src;
    const g = new THREE.ShapeGeometry(s, 32), p = g.attributes.position; for (let i = 0; i < p.count; i++) g.attributes.uv.setXY(i, (below ? -1 : 1) * p.getX(i) / L.w + 0.5, p.getY(i) / L.h + 0.5);
    root.add(new THREE.Mesh(g.rotateX(-Math.PI / 2).translate(0, y, 0), new THREE.MeshStandardMaterial({ map, metalness: 0.1, roughness: 0.5, envMapIntensity: 0.25, side: below ? THREE.BackSide : THREE.FrontSide, emissive: 0xffffff, emissiveMap: map, emissiveIntensity: 0.2 })));
  };
  face(L.top, TOP + 0.01); face(L.bottom, -TOP - 0.01, true);
  const edge = lines([{ pts: [[-a, -b], [a, -b], [a, b], [-a, b], [-a, -b]], w: 0.09 }], 0, { halo: 0.75, pulse: 0.5 }); root.add(edge, parts);
  const sky = new THREE.HemisphereLight(0xffffff, 0x8090a8, 2.2), sun = new THREE.DirectionalLight(0xfff4e6, 2.4); sun.position.set(18, 40, 26); root.add(sky, sun);
  return { root, b: L, set({ time = 0, lift = 0 } = {}) {
    edge.material.uniforms.time.value = time;
    parts.children.forEach((m, i, all) => { const t = clamp(lift * 1.6 - i / all.length * 0.6); m.position.y = t * t * 46; m.visible = t < 0.98; });
  } };
}

function stage(canvas, fov = 30) {
  const r = new THREE.WebGLRenderer({ canvas, antialias: true, powerPreference: 'high-performance' });
  r.setPixelRatio(Math.min(devicePixelRatio, innerWidth < 820 ? 1.75 : 2)); r.toneMapping = THREE.ACESFilmicToneMapping; r.toneMappingExposure = 1.15; r.setClearColor(0x000000, 1);
  const scene = new THREE.Scene(), cam = new THREE.PerspectiveCamera(fov, 1, 1, 400);
  // a dark studio with strip lights, for the reflections
  const room = new THREE.Scene(), strip = (c, i, w, h, x, y, z) => { const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(c).multiplyScalar(i), side: THREE.DoubleSide })); m.position.set(x, y, z); m.lookAt(0, 0, 0); room.add(m); };
  strip(0xd6ecff, 9, 7, 0.9, 0, 10, -7); strip(0x0a86ff, 14, 2.4, 9, -10, 3, 0); strip(0x0a86ff, 11, 2.4, 9, 10, 4, -3); strip(0x9ad2ff, 5, 12, 0.8, 0, 4, 11); strip(0x0070ff, 3, 14, 14, 0, -11, 0);
  const pm = new THREE.PMREMGenerator(r); scene.environment = pm.fromScene(room, 0.02).texture; pm.dispose();
  const key = new THREE.DirectionalLight(0xa8d4ff, 0.45); key.position.set(-20, 22, -16); scene.add(key);
  let size = '';
  const fit = () => { const w = canvas.clientWidth, h = canvas.clientHeight, s = w + 'x' + h; if (s !== size && w) { size = s; r.setSize(w, h, false); cam.aspect = w / h; } return [w, h]; };
  const loop = (draw) => {
    let on = false, id = 0, last = 0, time = still ? 3 : 0;
    const tick = (t) => { id = 0; if (!on || document.hidden) return; const dt = Math.min(0.05, (t - last) / 1000 || 0.016); last = t; if (!still) time += dt; draw(time, dt); r.render(scene, cam); id = requestAnimationFrame(tick); };
    const wake = () => { if (on && !id) id = requestAnimationFrame(tick); };
    new IntersectionObserver(([e]) => { on = e.isIntersecting; wake(); }, { rootMargin: '80px' }).observe(canvas); document.addEventListener('visibilitychange', wake);
  };
  return { r, scene, cam, fit, loop };
}
function dust(n, spread) {
  const p = new Float32Array(n * 3); for (let i = 0; i < n * 3; i++) p[i] = (Math.random() - 0.5) * spread;
  const g = new THREE.BufferGeometry(); g.setAttribute('position', new THREE.BufferAttribute(p, 3));
  return new THREE.Points(g, new THREE.PointsMaterial({ color: 0x3f93ff, size: 0.16, transparent: true, opacity: 0.55, depthWrite: false, blending: THREE.AdditiveBlending }));
}

// The first screens: a finished board, then the same board from schematic to files.
function journey(canvas, box) {
  const { scene, cam, fit, loop } = stage(canvas), b = BOARDS[0], board = makeBoard(b), sheet = makeSheet(b), all = new THREE.Group(), motes = dust(420, 90);
  all.add(board.root, sheet.root); scene.add(all, motes);
  const rats = lines(b.rats.map((r, i) => ({ pts: [[r[1] - b.w / 2, r[2] - b.h / 2], [r[3] - b.w / 2, r[4] - b.h / 2]], w: 0.05, seed: i / b.rats.length })), TOP + 0.3, { margin: 0.5, halo: 0.5, pulse: 0, core: [0.6, 0.8, 1] }); all.add(rats);
  const beam = new THREE.Mesh(new THREE.PlaneGeometry(b.h + 5, 9).rotateY(Math.PI / 2), new THREE.ShaderMaterial({ transparent: true, depthWrite: false, side: THREE.DoubleSide, blending: THREE.AdditiveBlending, uniforms: { a: { value: 0 } }, vertexShader: 'varying vec2 u; void main(){ u = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.); }', fragmentShader: 'varying vec2 u; uniform float a; void main(){ float e = smoothstep(0., .12, u.x) * smoothstep(1., .88, u.x); gl_FragColor = vec4(vec3(.08, .45, 1.) * (pow(1. - u.y, 2.) * .55 + smoothstep(.03, 0., abs(u.y - .02)) * 1.4) * e * a, 1.); }' })); beam.position.y = 4.6; beam.renderOrder = 8; all.add(beam);
  // [camera x y z, look at y, turn]
  const keys = [[0, 14.5, 43, 0, 2.72], [0, 3, 88, 0, 0], [9, 42, 56, 0, -0.35], [-3, 60, 40, 0, 0.18], [-15, 34, 60, 0, 0.32], [6, 24, 82, 3.2, -0.62]];
  const tags = [...box.querySelectorAll('.tags span')], heights = [13.5, 7.6, 4.2, 0, -4.8], v = new THREE.Vector3();
  let p = -1, mx = 0, my = 0, sx = 0, sy = 0;
  if (matchMedia('(hover: hover)').matches) addEventListener('pointermove', (e) => { mx = e.clientX / innerWidth - 0.5; my = e.clientY / innerHeight - 0.5; }, { passive: true });
  loop((time, dt) => {
    const [w, h] = fit(), small = w < 820, r = box.getBoundingClientRect(), n = keys.length - 1;
    let goal = clamp(-r.top / (r.height - innerHeight)) * n; if (still) goal = Math.round(goal);
    p = p < 0 || still ? goal : p + (goal - p) * (1 - Math.exp(-dt * 7));
    const i = Math.min(n - 1, Math.floor(p)), t = ease(0.12, 0.88, p - i), k = keys[i].map((a, j) => mix(a, keys[i + 1][j], t));
    sx += (mx - sx) * 0.05; sy += (my - sy) * 0.05;
    const far = small ? mix(mix(1.25, 1.85, ease(0.3, 0.8, p)), 2.1, ease(1.2, 1.8, p)) : Math.max(1, 1.6 / cam.aspect) * mix(1, 1.12, ease(0.3, 0.9, p)), sway = still ? 0 : Math.sin(time * 0.25) * 0.09 * (1 - ease(0.3, 0.8, p) * 0.6);
    cam.position.set(k[0] * far + sx * 7, k[1] * far - sy * 5, k[2] * far); cam.lookAt(0, k[3], 0);
    const side = ease(0.35, 0.95, p);
    cam.setViewOffset(w, h, small ? 0 : -w * 0.19 * side, small ? mix(-h * 0.46, h * 0.2, side) : mix(-h * 0.41, 0, side), w, h); cam.updateProjectionMatrix();
    all.rotation.y = k[4] + sway;
    const lift = p < 1 ? ease(0.12, 0.8, p) : 1 - ease(1.3, 1.98, p), body = p < 1 ? 1 - ease(0.35, 0.85, p) : ease(1.15, 1.6, p), copper = p < 1 ? 1 - ease(0.05, 0.6, p) : ease(2.15, 2.95, p);
    const sweep = ease(3.25, 3.4, p) * (1 - ease(4.05, 4.25, p)), scan = still ? 6 : Math.sin(time * 0.9) * (b.w / 2 + 2);
    board.set({ time, lift, body, copper, explode: ease(4.2, 4.92, p), plane: ease(3.05, 3.5, p) * mix(0.2, 0.42, ease(4.2, 4.9, p)), scan: sweep > 0.02 ? scan : 1e4, led: p < 1 ? 1 : ease(3.5, 3.9, p) });
    beam.position.x = scan; beam.material.uniforms.a.value = sweep;
    const up = ease(0.5, 0.95, p), fold = ease(1.12, 1.6, p);
    sheet.set(ease(0.5, 1, p), up * (1 - ease(1.25, 1.65, p)), time); sheet.root.rotation.x = (1 - fold) * Math.PI / 2; sheet.root.position.y = TOP + 1;
    rats.material.uniforms.show.value = ease(1.75, 2.1, p); rats.material.uniforms.alpha.value = 1 - ease(2.3, 2.85, p); rats.visible = p > 1.7 && p < 2.9;
    motes.rotation.y = time * 0.012 + p * 0.12;
    const tag = ease(4.6, 4.95, p);
    all.updateMatrixWorld();
    tags.forEach((el, j) => { v.set(b.w / 2 + 1.5, heights[j], b.h / 2 - 2).applyMatrix4(all.matrixWorld).project(cam); el.style.opacity = tag; el.style.transform = `translate(${Math.min((v.x + 1) / 2 * w, w - (small ? 112 : 150))}px, ${(1 - v.y) / 2 * h}px) translateY(-50%)`; });
    const now = String(Math.round(p)); if (box.dataset.step !== now) { box.dataset.step = now; box.dispatchEvent(new CustomEvent('step', { detail: +now })); }
  });
}

// One board to look at from all sides
function viewer(canvas, first, opt = {}) {
  const { scene, cam, fit, loop } = stage(canvas, 28), made = {}, spin = new THREE.Group(); scene.add(spin, dust(160, 110));
  let cur, turn = opt.turn ?? -0.5, tilt = opt.tilt ?? 0.62, vt = 0, drag = null, born = 0, time = 0;
  const show = (i) => { if (cur) spin.remove(cur.root); cur = made[i] ||= opt.build ? opt.build() : makeBoard(BOARDS[i]); spin.add(cur.root); born = time; };
  show(first);
  if (opt.drag) {
    canvas.style.touchAction = 'pan-y'; canvas.style.cursor = 'grab';
    canvas.onpointerdown = (e) => { drag = [e.clientX, e.clientY]; canvas.setPointerCapture(e.pointerId); canvas.style.cursor = 'grabbing'; };
    canvas.onpointermove = (e) => { if (!drag) return; vt = (e.clientX - drag[0]) * 0.008; turn += vt; tilt = clamp(tilt + (e.clientY - drag[1]) * 0.006, -1.3, 1.45); drag = [e.clientX, e.clientY]; };
    canvas.onpointerup = canvas.onpointercancel = () => { drag = null; canvas.style.cursor = 'grab'; };
    canvas.onkeydown = (e) => { const d = { ArrowLeft: [-0.15, 0], ArrowRight: [0.15, 0], ArrowUp: [0, 0.12], ArrowDown: [0, -0.12] }[e.key]; if (d) { e.preventDefault(); turn += d[0]; tilt = clamp(tilt + d[1], -1.3, 1.45); } };
  }
  loop((t, dt) => {
    time = t; const [w, h] = fit(), b = cur.b, reach = Math.hypot(b.w, b.h) * (opt.zoom ?? 1.75) * Math.max(1, (opt.shift ? 1.15 : 1.5) / cam.aspect);
    if (!drag && !still) { turn += vt + dt * (Math.abs(vt) > 0.002 ? 0 : 0.16); vt *= 0.94; }
    cam.position.set(0, Math.sin(tilt) * reach, Math.cos(tilt) * reach); cam.lookAt(0, 0, 0);
    if (opt.shift) cam.setViewOffset(w, h, w < 820 ? 0 : -w * opt.shift, w < 820 ? h * 0.2 : 0, w, h);
    cam.updateProjectionMatrix(); spin.rotation.y = turn;
    const a = still ? 1 : clamp((t - born) / 1.5);
    cur.set({ time: t, copper: ease(0.2, 1, a), lift: 1 - ease(0, 0.75, a), led: ease(0.8, 1, a) });
  });
  return { show };
}
const webgl = (() => { try { return !!document.createElement('canvas').getContext('webgl2'); } catch { return false; } })();
