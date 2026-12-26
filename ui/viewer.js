import * as THREE from '/three/three.module.js';
import { GLTFLoader } from '/three/loaders/GLTFLoader.js';
import { OrbitControls } from '/three/controls/OrbitControls.js';
import { mergeGeometries } from '/three/utils/BufferGeometryUtils.js';

// A small studio environment for reflections, so copper, pads and metal
// component bodies read as metal instead of rendering black.
function studio() {
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0x3a3d42);
  const room = new THREE.Mesh(
    new THREE.BoxGeometry(10, 6, 10),
    new THREE.MeshBasicMaterial({ color: 0x55585e, side: THREE.BackSide }),
  );
  room.position.y = 2;
  scene.add(room);
  for (const [x, y, z, w, h, d, k] of [
    [0, 4.9, 0, 6, 0.1, 6, 3.2], // soft top light
    [-4.9, 2.5, 0, 0.1, 2.5, 5, 1.6],
    [4.9, 2, -1, 0.1, 2, 4, 1.1],
    [0, 2, 4.9, 4, 2, 0.1, 0.9],
  ]) {
    const panel = new THREE.Mesh(
      new THREE.BoxGeometry(w, h, d),
      new THREE.MeshBasicMaterial({ color: new THREE.Color(k, k, k) }),
    );
    panel.position.set(x, y, z);
    scene.add(panel);
  }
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
    const id = parts + '|' + o.material.uuid + '|' + Object.keys(g.attributes).sort() + !!g.index;
    if (!groups.has(id)) groups.set(id, { parts, material: o.material, list: [] });
    groups.get(id).list.push(g);
  });
  const board = new THREE.Group();
  for (const { parts, material, list } of groups.values()) {
    const geometry = mergeGeometries(list);
    if (!geometry) throw Error('The 3D model could not be prepared.');
    for (const g of list) g.dispose();
    const mesh = new THREE.Mesh(geometry, material);
    mesh.userData.kind = parts ? 'part' : material.transparent ? 'mask' :
      look(material) === body ? 'body' : 'copper';
    board.add(mesh);
  }
  for (const g of used) g.dispose();
  return board;
}

// KiCad's colours are pale and shiny under studio light, which hides the tracks
// below the mask. Use a dark green matte board with clearly lighter copper.
function paint(board) {
  for (const { material: m, userData } of board.children) {
    if (userData.kind === 'part') {
      m.envMapIntensity = 0.8;
      continue;
    }
    m.map = null;
    m.envMapIntensity = 0.25;
    m.metalness = 0;
    m.roughness = 1;
    const { r, g, b } = m.color;
    if (userData.kind === 'body') m.color.set(0x0c2a19);
    else if (userData.kind === 'mask') {
      // Silkscreen is as transparent as the mask, but white.
      if (Math.min(r, g, b) > 0.6) {
        m.color.set(0xf2f5ee);
        m.opacity = 1;
      } else {
        m.color.set(0x07391d);
        m.opacity = 0.5;
        m.depthWrite = false;
      }
    } else {
      m.metalness = 0.25;
      m.roughness = 0.7;
      m.envMapIntensity = 0.5;
      // Tracks and pours are gold in KiCad's file, exposed pads are grey.
      m.color.set(r > 2 * b ? 0xf0c25a : 0xd5d2c4);
    }
    m.needsUpdate = true;
  }
}

export async function showBoard(bytes, host, fit, signal, views = {}) {
  // KiCad embeds all geometry. Never resolve external URIs from a project.
  const manager = new THREE.LoadingManager();
  manager.setURLModifier(() => { throw Error('External 3D reference refused'); });
  const { scene: loaded } = await new GLTFLoader(manager).parseAsync(bytes, '');
  signal.throwIfAborted();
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
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 0.9;
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  host.replaceChildren(renderer.domElement);

  const pmrem = new THREE.PMREMGenerator(renderer);
  const env = pmrem.fromScene(studio(), 0.04).texture;
  pmrem.dispose();
  scene.environment = env;
  scene.environmentIntensity = 0.3;
  scene.add(board, new THREE.HemisphereLight(0xffffff, 0xffffff, 0.9));
  // The main light follows the camera, so both sides are equally bright and
  // nothing flares up while the board turns.
  const key = new THREE.DirectionalLight(0xffffff, 2.2);
  scene.add(key);

  // Soft contact shadow under the board so it does not float in space.
  const size = box.getSize(new THREE.Vector3());
  const shadowTex = (() => {
    const c = document.createElement('canvas');
    c.width = c.height = 128;
    const g = c.getContext('2d');
    const grad = g.createRadialGradient(64, 64, 8, 64, 64, 64);
    grad.addColorStop(0, 'rgba(0,0,0,0.55)');
    grad.addColorStop(1, 'rgba(0,0,0,0)');
    g.fillStyle = grad;
    g.fillRect(0, 0, 128, 128);
    return new THREE.CanvasTexture(c);
  })();
  const shadow = new THREE.Mesh(
    new THREE.PlaneGeometry(size.x * 1.5, size.z * 1.5 || size.y * 1.5),
    new THREE.MeshBasicMaterial({ map: shadowTex, transparent: true, depthWrite: false }),
  );
  shadow.rotation.x = -Math.PI / 2;
  shadow.position.y = -size.y / 2 - radius * 0.06;
  scene.add(shadow);

  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.12;
  controls.screenSpacePanning = true;
  controls.minDistance = radius * 0.08;
  controls.maxDistance = radius * 18;

  // Render on demand; keep animating only while damping settles.
  let frame = 0;
  const tick = () => {
    frame = 0;
    if (controls.update()) request();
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
  const restored = () => { views.status?.(null); resize(); };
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
  fit.onclick = () => look(new THREE.Vector3(0.55, 1.1, 1.35));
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
  toggle(views.parts, true, (v) => each('part', (m) => { m.visible = v; }));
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
    shadow.geometry.dispose();
    shadow.material.dispose();
    shadowTex.dispose();
    env.dispose();
    renderer.dispose();
    renderer.forceContextLoss();
    host.replaceChildren();
    for (const b of buttons) { b.onclick = null; b.disabled = true; }
  }, { once: true });
  resize();
  fit.click();
}
