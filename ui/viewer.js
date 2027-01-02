import * as THREE from '/three/three.module.js';
import { GLTFLoader } from '/three/loaders/GLTFLoader.js';
import { OrbitControls } from '/three/controls/OrbitControls.js';
import { mergeGeometries } from '/three/utils/BufferGeometryUtils.js';

// Soft light from all sides, so shiny metal never reflects black.
function studio() {
  const scene = new THREE.Scene();
  const room = new THREE.Mesh(
    new THREE.BoxGeometry(10, 6, 10),
    new THREE.MeshBasicMaterial({ color: 0xb4b6bc, side: THREE.BackSide }),
  );
  scene.add(room);
  const panel = new THREE.Mesh(
    new THREE.BoxGeometry(6, 0.1, 6),
    new THREE.MeshBasicMaterial({ color: new THREE.Color(2.4, 2.4, 2.4) }),
  );
  panel.position.y = 2.9;
  scene.add(panel);
  return scene;
}

// KiCad writes one primitive per solid face group: tens of thousands on a large
// board, each a draw call. Bake them into one mesh per material and kind.
// KiCad names components by reference; the board's own shapes are unnamed
// ("=>[0:1:1:9]"), with the board body written last.
function merge(root) {
  root.updateMatrixWorld(true);
  const top = root.children.length === 1 && !root.children[0].isMesh &&
    root.children[0].children.length ? root.children[0] : root;
  const part = (o) => {
    while (o.parent && o.parent !== top) o = o.parent;
    return !!o.name && !o.name.startsWith('=>');
  };
  const look = (m) => m.color.getHexString() + m.opacity;
  // Pads with a plated hole reach through the board. KiCad shows them in gold
  // and the others, which get solder paste, in grey.
  const pads = [];
  root.traverse((o) => {
    if (!o.isMesh || part(o) || o.material.transparent || !o.material.metalness) return;
    const { r, g, b } = o.material.color;
    if (r !== g || g !== b) return;
    o.geometry.computeBoundingBox();
    pads.push([o, o.geometry.boundingBox.clone().applyMatrix4(o.matrixWorld)]);
  });
  const tall = Math.max(0, ...pads.map(([, b]) => b.max.y - b.min.y));
  const holes = pads.filter(([, b]) => b.max.y - b.min.y > tall * 0.9)
    .map(([, b]) => b.getCenter(new THREE.Vector3()));
  const through = new Set(pads
    .filter(([, b]) => holes.some((h) => h.x > b.min.x && h.x < b.max.x && h.z > b.min.z && h.z < b.max.z))
    .map(([o]) => o));
  const groups = new Map();
  const used = new Set();
  let body = null;
  root.traverse((o) => {
    if (!o.isMesh) return;
    used.add(o.geometry);
    const parts = part(o);
    if (!parts && !o.material.transparent) body = look(o.material);
    // A mirrored matrix would turn the faces inside out, so flip those back.
    const g = o.geometry.clone().applyMatrix4(o.matrixWorld);
    if (o.matrixWorld.determinant() < 0) {
      const i = g.index.array;
      for (let n = 0; n < i.length; n += 3) [i[n], i[n + 1]] = [i[n + 1], i[n]];
    }
    const plated = through.has(o);
    const id = parts + '|' + plated + '|' + o.material.uuid + '|' + Object.keys(g.attributes).sort() + !!g.index;
    if (!groups.has(id)) groups.set(id, { parts, plated, material: o.material, list: [] });
    groups.get(id).list.push(g);
  });
  const board = new THREE.Group();
  for (const { parts, plated, material, list } of groups.values()) {
    const geometry = mergeGeometries(list);
    if (!geometry) throw Error('The 3D model could not be prepared.');
    for (const g of list) g.dispose();
    const mesh = new THREE.Mesh(geometry, material);
    mesh.userData.kind = parts ? 'part' : material.transparent ? 'mask' :
      look(material) === body ? 'body' : 'copper';
    mesh.userData.through = plated;
    board.add(mesh);
  }
  for (const g of used) g.dispose();
  return board;
}

// The look of KiCad's own 3D viewer: its board colours, light parts and crisp
// white text.
function paint(board) {
  for (const mesh of board.children) {
    const { userData } = mesh;
    if (userData.kind === 'part') {
      const m = mesh.material;
      // KiCad leaves out how metallic a part is, and glTF then takes it for bare
      // metal: black plastic without any light on it. Treat those as plain colour.
      if (m.metalness === 1 && m.roughness === 1) {
        m.metalness = 0;
        m.roughness = 0.6;
      }
      m.envMapIntensity = 0.5;
      mesh.castShadow = mesh.receiveShadow = true;
      continue;
    }
    // Matte: a sheen over the whole board would wash out its dark green.
    const { r, g, b } = mesh.material.color;
    const m = mesh.material = new THREE.MeshLambertMaterial({
      // KiCad writes the board's sRGB colours without converting them.
      color: new THREE.Color().setRGB(r, g, b, THREE.SRGBColorSpace),
      side: THREE.DoubleSide,
    });
    mesh.receiveShadow = true;
    if (userData.kind === 'mask') {
      if (Math.min(r, g, b) > 0.6) {
        // Silkscreen lies 25 microns above the mask.
        userData.kind = 'silk';
        m.color.set(0xffffff);
        m.emissive.set(0x3c3c3c);
        m.polygonOffset = true;
        m.polygonOffsetFactor = m.polygonOffsetUnits = -4;
      } else {
        m.transparent = true;
        m.opacity = 0.76;
        m.depthWrite = false;
      }
    } else if (userData.kind === 'copper') {
      // Tracks and pours are gold in KiCad's file, pads are grey.
      m.color.set(r > 2 * b || userData.through ? 0xd4b012 : 0xc4c4c4);
    }
  }
}

export async function showBoard(bytes, host, fit, signal, views = {}) {
  // KiCad embeds all geometry. Never resolve external URIs from a project.
  const manager = new THREE.LoadingManager();
  manager.setURLModifier(() => { throw Error('External 3D reference refused'); });
  // Let the page draw the next step before each long piece of work.
  const step = async (name) => {
    views.step?.(name);
    await new Promise((done) => setTimeout(done, 30));
    signal.throwIfAborted();
  };
  await step('read');
  const { scene: loaded } = await new GLTFLoader(manager).parseAsync(bytes, '');
  await step('prepare');
  const board = merge(loaded);
  paint(board);
  const box = new THREE.Box3().setFromObject(board);
  if (box.isEmpty()) throw Error('KiCad returned an empty board model.');
  const radius = box.getBoundingSphere(new THREE.Sphere()).radius;
  board.position.sub(box.getCenter(new THREE.Vector3()));
  board.traverse((obj) => {
    for (const m of obj.material ? [obj.material].flat() : []) {
      if (m.map) m.map.anisotropy = 8;
    }
  });

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(32, 1, radius / 200, radius * 60);
  let renderer;
  try {
    renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: 'high-performance' });
  } catch {
    throw Error('3D needs WebGL, which is unavailable. Update the graphics driver or restart CircuitForge.');
  }
  // Draw at twice the size on ordinary screens too: thin tracks and small text
  // stay sharp.
  renderer.setPixelRatio(2);
  renderer.toneMapping = THREE.NoToneMapping;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  host.replaceChildren(renderer.domElement);

  const pmrem = new THREE.PMREMGenerator(renderer);
  const env = pmrem.fromScene(studio(), 0.04).texture;
  pmrem.dispose();
  scene.environment = env;
  scene.environmentIntensity = 0.45;
  scene.add(board, new THREE.HemisphereLight(0xffffff, 0xd8dae0, 1));
  // One light follows the camera, so what you look at is always lit.
  const key = new THREE.DirectionalLight(0xffffff, 1);
  scene.add(key);
  // One light above and one below stay with the board. Their shadows show how
  // tall the parts are, and are drawn once because nothing moves.
  for (const side of [1, -1]) {
    const sun = new THREE.DirectionalLight(0xffffff, 1.7);
    sun.position.set(-0.45, side, -0.35).multiplyScalar(radius * 2);
    sun.castShadow = true;
    sun.shadow.mapSize.set(4096, 4096);
    sun.shadow.intensity = 0.8;
    sun.shadow.normalBias = radius / 1500;
    const c = sun.shadow.camera;
    c.left = c.bottom = -radius;
    c.right = c.top = radius;
    c.near = radius * 0.5;
    c.far = radius * 3.5;
    scene.add(sun);
  }
  renderer.shadowMap.autoUpdate = false;
  renderer.shadowMap.needsUpdate = true;
  const size = box.getSize(new THREE.Vector3());

  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.12;
  controls.screenSpacePanning = true;
  controls.minDistance = radius * 0.08;
  controls.maxDistance = radius * 18;

  // Render on demand; keep animating only while damping settles.
  let frame = 0, before = 0, slow = 0;
  const tick = (now) => {
    frame = 0;
    // Damping takes a number of frames, not a time. Drawn in software, without a
    // graphics card, it would go on for many seconds. Then go to its end at once.
    slow = before && now - before > 120 ? slow + 1 : 0;
    if (slow > 1) controls.enableDamping = false;
    const moving = controls.update();
    before = moving ? now : 0;
    if (moving) request();
    // Silkscreen, mask and copper sit microns apart. Fit the depth range to the
    // model at every distance so the right one is in front.
    const away = camera.position.length();
    camera.near = Math.max(away - radius * 1.2, radius / 200);
    camera.far = away + radius * 2;
    camera.updateProjectionMatrix();
    key.position.set(-0.35, 0.5, 1).applyQuaternion(camera.quaternion);
    renderer.render(scene, camera);
    host.dataset.calls = renderer.info.render.calls;
  };
  const request = () => { if (!frame) frame = requestAnimationFrame(tick); };
  controls.addEventListener('change', request);

  const resize = () => {
    const w = host.clientWidth, h = host.clientHeight;
    if (!w || !h) return;
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    renderer.setSize(w, h, true);
    request();
  };
  const observer = new ResizeObserver(resize);
  observer.observe(host);

  // A context can be lost when the GPU resets or the window sleeps. Recover
  // instead of leaving an empty panel.
  const canvas = renderer.domElement;
  const lost = (e) => { e.preventDefault(); views.status?.('Graphics reset · restoring 3D view…'); };
  const restored = () => { views.status?.(null); renderer.shadowMap.needsUpdate = true; resize(); };
  canvas.addEventListener('webglcontextlost', lost);
  canvas.addEventListener('webglcontextrestored', restored);
  const visible = () => { if (!document.hidden) resize(); };
  document.addEventListener('visibilitychange', visible);

  // Camera presets. Y is up in KiCad's GLB; the copper top faces +Y.
  const look = (dir) => {
    const w = host.clientWidth || 1, h = host.clientHeight || 1;
    const fov = THREE.MathUtils.degToRad(camera.fov);
    const hfov = Math.atan(Math.tan(fov / 2) * (w / h));
    const flat = Math.abs(dir.y) > 0.99;
    // Straight down: frame the board outline. Angled: frame its bounding sphere.
    const fitH = flat ? size.z / 2 / Math.tan(fov / 2) + size.y : radius / Math.sin(fov / 2);
    const fitW = flat ? size.x / 2 / Math.tan(hfov) + size.y : radius / Math.sin(hfov);
    controls.target.set(0, 0, 0);
    camera.position.copy(dir).normalize().multiplyScalar(Math.max(fitH, fitW) * (flat ? 1.15 : 1.18));
    camera.up.set(0, 1, 0);
    if (flat) camera.up.set(0, 0, -Math.sign(dir.y));
    camera.lookAt(0, 0, 0);
    controls.update();
    request();
  };
  fit.onclick = () => look(new THREE.Vector3(0.3, 1.25, 1.05));
  if (views.top) views.top.onclick = () => look(new THREE.Vector3(0, 1, 0.0001));
  if (views.bottom) views.bottom.onclick = () => look(new THREE.Vector3(0, -1, 0.0001));
  // Parts on or off, and a see-through board that shows the inner copper.
  const toggle = (button, on, apply) => {
    if (!button) return;
    const set = (v) => { on = v; button.setAttribute('aria-pressed', v); apply(v); request(); };
    button.onclick = () => set(!on);
    set(on);
  };
  const each = (kind, f) => { for (const m of board.children) if (m.userData.kind === kind) f(m); };
  toggle(views.parts, true, (v) => {
    each('part', (m) => { m.visible = v; });
    renderer.shadowMap.needsUpdate = true;
  });
  toggle(views.inside, false, (v) => {
    each('mask', (m) => { m.visible = !v; });
    each('body', ({ material: m }) => {
      m.transparent = v;
      m.opacity = v ? 0.18 : 1;
      m.depthWrite = !v;
      m.needsUpdate = true;
    });
  });
  const buttons = [fit, views.top, views.bottom, views.parts, views.inside].filter(Boolean);
  for (const b of buttons) b.disabled = false;

  signal.addEventListener('abort', () => {
    cancelAnimationFrame(frame);
    observer.disconnect();
    document.removeEventListener('visibilitychange', visible);
    canvas.removeEventListener('webglcontextlost', lost);
    canvas.removeEventListener('webglcontextrestored', restored);
    controls.dispose();
    board.traverse((obj) => {
      obj.geometry?.dispose();
      if (obj.material) for (const m of [obj.material].flat()) { m.map?.dispose(); m.dispose(); }
    });
    env.dispose();
    renderer.dispose();
    renderer.forceContextLoss();
    host.replaceChildren();
    for (const b of buttons) { b.onclick = null; b.disabled = true; }
  }, { once: true });
  resize();
  fit.click();
  // The first picture is on screen when this returns.
  await new Promise((done) => requestAnimationFrame(() => setTimeout(done, 0)));
}
