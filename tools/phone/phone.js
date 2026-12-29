// Page manette de MiniVilleAuto (P53). Pas de build, pas de dépendance.
//
// Elle envoie au relais (POST /s?c=CODE) un paquet numéroté :
//   { cid, seq, mx, my, lx, ly, scroll, steer, throttle, brake, btn: [noms d'actions], pt? }
// tout de suite à chaque appui ou relâchement, et toutes les 33 ms sinon. Le relais borne les
// valeurs et ne garde que les noms de sa liste blanche (tools/phone_pad.py).
//
// Le jeu répond par son état : le mode choisit les boutons affichés (à pied, voiture, bateau, vol,
// carte, comptoir, menus), `acts` les boutons du moment (« Entrer · PHARMACIE »), `list` les choix
// du téléphone du jeu. Tout se fait ainsi depuis le téléphone, sans toucher le clavier du PC.
//
// Logique de disposition, de zones tactiles et de réglages inspirée de phone/phone.js du dépôt
// pattssun/GTA-Times-Square (commit 46247fd, licence MIT, © 2026 Patrick Sun ; notice dans
// assets/CREDITS.md). Le design, les textes et les icônes sont les nôtres.
import { makeTilt, gravityFromEuler } from './tilt.js';
import { MODES, labels, okLabels, airStick, fitMap, mapPoint, pairsKey, buttonsToSend } from './pad.js';

const $ = (s) => document.querySelector(s);
const ui = $('#ui');
const clamp = (v, a, b) => (v < a ? a : v > b ? b : v);
const store = {
  get(k, d) { try { const v = localStorage.getItem('minivilleauto.phone.' + k); return v === null ? d : v; } catch { return d; } },
  set(k, v) { try { localStorage.setItem('minivilleauto.phone.' + k, String(v)); } catch { /* navigation privée : réglages valables pour cette visite */ } },
};

// ---- Réglages (gardés dans le téléphone) -------------------------------------------------------
const S = {
  look: clamp(+store.get('look', 1) || 1, 0.4, 2.2),
  steer: clamp(Math.round(+store.get('steer', 1)) || 0, 0, 2),      // 0 Calme, 1 Normal, 2 Vif
  by: store.get('by', 'tilt') === 'touch' ? 'touch' : 'tilt',
  flip: store.get('flip', '0') === '1',
  buzz: store.get('buzz', '1') === '1',
  turned: store.get('turned', '0') === '1',                          // page à l'envers (portrait verrouillé)
};
const tilt = makeTilt(); tilt.flip = S.flip; tilt.level = S.steer;

// Aides de la première minute : chacune disparaît dès que le pouce correspondant a servi.
const learn = (what) => { if (!ui.classList.contains('knows-' + what)) { ui.classList.add('knows-' + what); store.set('knows-' + what, 1); } };
for (const what of ['move', 'look']) if (store.get('knows-' + what, '0') === '1') ui.classList.add('knows-' + what);
setTimeout(() => { learn('move'); learn('look'); }, 60000);

// Safari lit un balayage depuis le bord gauche comme « retour » : une entrée d'historique de plus l'absorbe.
try { history.pushState(null, '', location.href); addEventListener('popstate', () => history.pushState(null, '', location.href)); } catch { /* pas permis */ }

// ---- La surface : toujours en paysage ----------------------------------------------------------
// Si le téléphone est verrouillé en portrait mais tenu à l'horizontale, la page se tourne d'un quart
// de tour vers le haut indiqué par la gravité, et chaque toucher est ramené dans la surface.
const L = { W: 0, H: 0, u: 3.6, angle: 0, vw: 0, vh: 0 };
function layout() {
  const vv = window.visualViewport, vw = Math.round(vv?.width || innerWidth), vh = Math.round(vv?.height || innerHeight);
  const portrait = vh > vw * 1.02;
  const auto = tilt.uprightTurn() || 90;
  const angle = portrait ? (S.turned ? -auto : auto) : 0;
  const W = portrait ? vh : vw, H = portrait ? vw : vh, u = Math.min(H, 560) / 100;
  if (W === L.W && H === L.H && angle === L.angle) return;
  Object.assign(L, { W, H, u, angle, vw, vh });
  const st = getComputedStyle($('#probe'));
  const [top, right, bottom, left] = ['Top', 'Right', 'Bottom', 'Left'].map((s) => parseFloat(st['padding' + s]) || 0);
  // Encoche et barre d'accueil, vus depuis la surface : gauche, droite, haut, bas.
  const [sl, sr, stp, sb] = angle === 90 ? [top, bottom, right, left] : angle === -90 ? [bottom, top, left, right] : [left, right, top, bottom];
  const r = ui.style;
  r.setProperty('--W', W + 'px'); r.setProperty('--H', H + 'px'); r.setProperty('--u', u + 'px');
  r.setProperty('--sl', sl + 'px'); r.setProperty('--sr', sr + 'px'); r.setProperty('--st', stp + 'px'); r.setProperty('--sb', sb + 'px');
  r.transform = angle === 90 ? `translate(${vw}px, 0) rotate(90deg)` : angle === -90 ? `translate(0, ${vh}px) rotate(-90deg)` : '';
  Object.assign(L, { sl, sr, stp, sb });
  sizeMap();
  releaseAll();
}
// Cadre de la carte : la place à gauche des deux boutons, aux proportions de la carte du PC.
let mapAspect = 16 / 9;
function sizeMap() {
  const { u } = L, w = L.W - (L.sl || 0) - (L.sr || 0) - u * 38, h = L.H - (L.stp || 0) - (L.sb || 0) - u * 16;
  const fit = fitMap(w, h, mapAspect);
  ui.style.setProperty('--mapw', fit.w + 'px'); ui.style.setProperty('--maph', fit.h + 'px');
}
// Un point de la page -> un point de la surface ; et pareil pour un déplacement.
const toUI = (x, y) => (L.angle === 90 ? [y, L.vw - x] : L.angle === -90 ? [L.vh - y, x] : [x, y]);
const toUIDelta = (dx, dy) => (L.angle === 90 ? [dy, -dx] : L.angle === -90 ? [-dy, dx] : [dx, dy]);
addEventListener('resize', layout);
visualViewport?.addEventListener('resize', layout);
addEventListener('orientationchange', () => setTimeout(layout, 60));
setInterval(layout, 500);

// ---- Mode : celui du jeu ; toucher la pastille le change à la main, en secours ---------------
let mode = 'foot', heli = false;
const DRIVING = ['car', 'boat', 'air'];
function relabel() {
  const t = labels(mode, heli), ok = okLabels(mode);
  $('#b-gas').innerHTML = t.gas; $('#b-brake').innerHTML = t.brake;
  $('#b-up').textContent = t.up; $('#b-down').textContent = t.down;
  $('#b-ok').textContent = ok.ok; $('#b-back').textContent = ok.back;
}
function setMode(m) {
  if (!MODES.some((x) => x[0] === m)) return;
  mode = m; ui.dataset.mode = m;
  $('#mode').textContent = MODES.find((x) => x[0] === m)[1];
  const dead = m === 'dead';
  $('#banner-t').textContent = dead ? 'MORT' : 'MiniVilleAuto';
  $('#banner-p').textContent = dead ? 'Tu réapparais dans quelques secondes' : 'Prêt à jouer';
  if (m !== 'map') { P.pt = null; $('#mappad').classList.remove('dot', 'live'); }
  openMore(false);
  relabel();
  releaseAll();
  if (DRIVING.includes(m)) drawWheel();
}
let manual = false, gameMode = null;  // le choix à la main tient jusqu'à ce que le jeu change de mode
$('#mode').addEventListener('click', () => { manual = true; setMode(MODES[(MODES.findIndex((x) => x[0] === mode) + 1) % MODES.length][0]); });

// ---- Ce qui est tenu ---------------------------------------------------------------------------
const held = new Set();
// Touches brèves (boutons proposés, autres actions, carte) : envoyées une fois, puis oubliées. Le
// jeu compte un appui même s'il ne dure qu'un paquet.
const once = new Set();
const P = { mx: 0, my: 0, lx: 0, ly: 0, scroll: 0, throttle: 0, brake: 0, up: 0, down: 0, touchSteer: null, pt: null };
let weaponWheelTimer = 0, weaponWheelHeld = false, weaponPending = false;
let started = false;
const buzz = (p) => { if (S.buzz && started && navigator.vibrate) { try { navigator.vibrate(p); } catch { /* refusé */ } } };

function releaseAll() {
  clearTimeout(weaponWheelTimer); weaponWheelTimer = 0; weaponWheelHeld = false; weaponPending = false;
  ui.classList.remove('wheel-open');
  held.clear(); Object.assign(P, { mx: 0, my: 0, lx: 0, ly: 0, scroll: 0, throttle: 0, brake: 0, up: 0, down: 0, touchSteer: null });
  document.querySelectorAll('.btn.on').forEach((b) => b.classList.remove('on'));
  $('#stick').classList.remove('live', 'sprint');
  stickPtr = null; lookPtrs.clear();
  send();
}

// ---- Connexion ---------------------------------------------------------------------------------
const CODE = new URLSearchParams(location.search).get('c') || '';
const CID = Array.from(crypto.getRandomValues(new Uint8Array(8)), (b) => b.toString(16).padStart(2, '0')).join('');
let late = new Set(); // appuis du paquet d'avant : redits une fois, si les paquets se doublent
let seq = 0, inflight = 0, stopped = false, ping = 0;
const statusEl = $('#status');
const r3 = (v) => Math.round(v * 1000) / 1000;
const steerNow = () => (!DRIVING.includes(mode) ? 0 : P.touchSteer !== null ? P.touchSteer : S.by === 'tilt' ? tilt.read(performance.now()) : 0);
// Une touche brève : partie avec le prochain paquet, tout de suite.
function tap(name) { once.add(name); buzz(12); send(); }

async function send() {
  if (stopped || inflight >= 3 || !started) return;
  const my = mode === 'air' ? airStick(heli, P.up, P.down) : P.my;
  const packet = {
    cid: CID, seq: ++seq, mx: r3(P.mx), my: r3(my), lx: Math.round(P.lx), ly: Math.round(P.ly), scroll: P.scroll,
    steer: r3(steerNow()), throttle: P.throttle, brake: P.brake, btn: buttonsToSend(held, new Set([...once, ...late])),
  };
  if (mode === 'map' && P.pt) packet.pt = P.pt;
  const body = JSON.stringify(packet);
  late = new Set(once); once.clear(); P.lx = P.ly = 0; P.scroll = 0; inflight++;
  // Sans délai, trois requêtes perdues (Wi-Fi coupé) bloqueraient la manette pour de bon.
  const t0 = performance.now();
  try {
    const r = await fetch('/s?c=' + encodeURIComponent(CODE), { method: 'POST', body, signal: AbortSignal.timeout(1500) });
    if (r.status === 409) { stopped = true; statusEl.textContent = 'Remplacé par un autre téléphone. Recharge la page pour reprendre.'; }
    else if (r.status === 403) statusEl.textContent = 'Code d’appairage refusé. Rouvre l’adresse affichée sur le PC.';
    else if (!r.ok) statusEl.textContent = 'Erreur ' + r.status;
    else {
      statusEl.textContent = '';
      applyFeedback(await r.json().catch(() => null));
      ping = ping ? ping * 0.8 + (performance.now() - t0) * 0.2 : performance.now() - t0;
      $('#ping').textContent = Math.round(ping) + ' ms'; $('#ping').classList.toggle('bad', ping > 150);
    }
  } catch { statusEl.textContent = 'PC injoignable'; $('#ping').textContent = '— ms'; }
  inflight--;
}
setInterval(send, 33);

// ---- Retour du jeu : mode, vie, étoiles, vitesse, vibrations (P54) ---------------------------
const setGauge = (id, v) => { $(id).textContent = v === undefined ? '—' : v; };
const flag = (el, v) => { el.classList.toggle('ready', v === true); el.classList.toggle('dim', v === false); };
function applyFeedback(fb) {
  if (!fb) return;
  const s = fb.game ? fb.state : null;
  if (!s) { // jeu absent : jauges vides, mode laissé tel quel
    for (const id of ['#life-v', '#stars-v', '#speed-v']) setGauge(id); gameMode = null; showActs([]); showList([]); return;
  }
  if (s.mode !== gameMode) { gameMode = s.mode; manual = false; }
  if (s.heli !== undefined && !!s.heli !== heli) { heli = !!s.heli; relabel(); }
  if (!manual && s.mode !== mode) setMode(s.mode);
  setGauge('#life-v', s.hp); setGauge('#stars-v', s.stars); setGauge('#speed-v', s.kmh);
  if (s.mode === 'dead' && s.word) $('#banner-t').textContent = s.word;
  ui.classList.toggle('guns', s.guns === true);
  if (s.aspect && s.aspect !== mapAspect) { mapAspect = s.aspect; sizeMap(); }
  mapClose = s.close === 'back' ? 'back' : 'map';
  showActs(s.acts || []); showList(s.list || []);
  flag($('#b-enter'), (s.acts || []).some((a) => a[0] === 'interact') || s.enter === true || undefined); flag($('#b-exit'), s.exit);
  const ammo = s.weapon === 'Mains nues' ? 'mains nues' : s.ammo === undefined ? 'corps à corps' : s.ammo + ' + ' + (s.reserve || 0) + (/roquette/i.test(s.weapon) ? ' roquettes' : /grenade/i.test(s.weapon) ? ' grenades' : ' balles');
  $('#b-weapon').innerHTML = s.weapon ? s.weapon + '<br><small>' + ammo + '</small>' : 'Arme<br><small>suivante</small>';
  for (const pattern of fb.vibrate || []) buzz(pattern);
}

// ---- Boutons -----------------------------------------------------------------------------------
// Lecture du regard : pixels de surface -> pixels de souris du jeu. Un glissé rapide va un peu plus
// loin que sa longueur (un coup de pouce fait faire demi-tour), un lent vise finement ; viser ralentit.
function lookBy(dux, duy, dtMs) {
  const v = Math.hypot(dux, duy) / L.u / Math.max(dtMs, 4) * 1000;
  const gain = (9 / L.u) * S.look * (1 + 0.5 * clamp((v - 120) / 400, 0, 1)) * (mode === 'foot' && held.has('aim') ? 0.55 : 1);
  P.lx += dux * gain; P.ly += duy * gain * 0.8;
  learn('look');
}
for (const b of document.querySelectorAll('.btn[data-b]:not([data-once]), .btn[data-axis], .btn[data-scroll], #b-weapon, #open-settings, #bar [data-b]')) {
  const name = b.dataset.b, axis = b.dataset.axis;
  let last = null;
  const set = (on) => {
    if (axis) P[axis] = on ? 1 : 0; else if (name) {
      // `once` : un appui plus bref que l'intervalle entre deux paquets part quand même.
      if (on) { held.add(name); once.add(name); } else held.delete(name);
    }
    b.classList.toggle('on', on); send();
  };
  b.addEventListener('pointerdown', (e) => {
    e.preventDefault(); try { b.setPointerCapture(e.pointerId); } catch { /* pointeur déjà fini */ } buzz(10);
    last = [e.clientX, e.clientY, e.timeStamp];
    if (b.id === 'b-weapon') {
      weaponWheelHeld = false; weaponPending = true;
      clearTimeout(weaponWheelTimer);
      b.classList.add('on');
      weaponWheelTimer = setTimeout(() => {
        weaponWheelHeld = true; held.add('weapon_wheel'); ui.classList.add('wheel-open'); send();
      }, 420);
    } else if (b.dataset.scroll) { P.scroll += 1; b.classList.add('on'); send(); } else if (name || axis) set(true);
  });
  const up = (cancelled = false) => {
    last = null;
    if (b.id === 'b-weapon') {
      clearTimeout(weaponWheelTimer); weaponWheelTimer = 0;
      if (weaponWheelHeld) {
        weaponWheelHeld = false; held.delete('weapon_wheel'); ui.classList.remove('wheel-open'); b.classList.remove('on'); send();
      } else {
        // Tout relâché entre-temps (changement de mode) : ce doigt ne change plus d'arme.
        if (!cancelled && weaponPending) P.scroll += 1;
        weaponPending = false;
        b.classList.remove('on'); send();
      }
      return;
    }
    b.classList.remove('on');
    if (!b.dataset.scroll && (name || axis)) set(false);
  };
  b.addEventListener('pointerup', () => up(false)); b.addEventListener('pointercancel', () => up(true));
  if ('look' in b.dataset) { // glisser sur Tir vise aussi
    b.addEventListener('pointermove', (e) => {
      if (!last) return;
      const [dx, dy] = toUIDelta(e.clientX - last[0], e.clientY - last[1]);
      lookBy(dx, dy, e.timeStamp - last[2]); last = [e.clientX, e.clientY, e.timeStamp];
    });
  }
}

// ---- Boutons proposés par le jeu, choix du téléphone du jeu, autres actions -------------------
// Un appui suffit : le jeu attend un appui (porte, comptoir, montée…), pas une touche tenue. Ainsi
// un bouton qui disparaît sous le doigt ne laisse jamais une touche enfoncée.
const actsEl = $('#acts');
let actsKey = '[]';
function showActs(acts) {
  const key = pairsKey(acts);
  if (key === actsKey) return;
  const wasEmpty = actsKey === '[]';
  actsKey = key; actsEl.replaceChildren();
  for (const [name, text] of acts) {
    const b = document.createElement('button');
    b.className = 'btn act'; b.innerHTML = '<svg><use href="#i-door"/></svg>';
    const span = document.createElement('span'); span.textContent = text; b.append(span);
    b.addEventListener('pointerdown', (e) => {
      e.preventDefault(); b.classList.add('on'); setTimeout(() => b.classList.remove('on'), 150); tap(name);
    });
    actsEl.append(b);
  }
  if (wasEmpty && acts.length) buzz(15); // un bouton vient d'apparaître : on le sent sans regarder
}
let listKey = '[]';
function showList(list) {
  const key = pairsKey(list);
  if (key === listKey) return;
  listKey = key;
  const rows = $('#list-rows'); rows.replaceChildren();
  for (const [name, text] of list) {
    const b = document.createElement('button');
    b.className = 'btn';
    const n = document.createElement('b'); n.textContent = name.replace('slot', ''); b.append(n, text);
    b.addEventListener('click', () => tap(name));
    rows.append(b);
  }
  ui.classList.toggle('listing', list.length > 0);
}
$('#b-list-close').addEventListener('click', () => tap('phone'));
const more = $('#more');
function openMore(on) { more.hidden = !on; }
$('#open-more').addEventListener('click', () => { releaseAll(); openMore(more.hidden); });
$('#close-more').addEventListener('click', () => openMore(false));
for (const b of document.querySelectorAll('#more [data-once]')) {
  b.addEventListener('click', () => { tap(b.dataset.b); openMore(false); });
}

// ---- Carte : le doigt promène une croix sur la carte du PC, le lever pose la destination -------
const pad = $('#mappad');
let mapPtr = null, mapClose = 'map';
function padPoint(e) {
  const [x, y] = toUI(e.clientX, e.clientY);
  const pt = mapPoint(x, y, pad.offsetLeft, pad.offsetTop, pad.offsetWidth, pad.offsetHeight);
  P.pt = pt;
  $('#mapdot').style.left = pt[0] * 100 + '%'; $('#mapdot').style.top = pt[1] * 100 + '%';
  pad.classList.add('dot', 'live');
  send();
}
pad.addEventListener('pointerdown', (e) => { if (mapPtr !== null) return; mapPtr = e.pointerId; pad.setPointerCapture(e.pointerId); padPoint(e); });
pad.addEventListener('pointermove', (e) => { if (e.pointerId === mapPtr) padPoint(e); });
pad.addEventListener('pointerup', (e) => { if (e.pointerId !== mapPtr) return; mapPtr = null; padPoint(e); tap('pick'); });
pad.addEventListener('pointercancel', (e) => { if (e.pointerId === mapPtr) mapPtr = null; });
$('#b-clear').addEventListener('pointerdown', (e) => { e.preventDefault(); tap('clear'); });
$('#b-mapclose').addEventListener('pointerdown', (e) => { e.preventDefault(); tap(mapClose); });

// ---- Joystick flottant (à pied) ----------------------------------------------------------------
const stickEl = $('#stick'), ring = $('#ring'), knob = $('#knob');
let stickPtr = null;
function stickMove(e) {
  const R = 14 * L.u, [x, y] = toUI(e.clientX, e.clientY), [x0, y0] = stickPtr.o;
  const dx = x - x0, dy = y - y0, len = Math.hypot(dx, dy), dead = 0.12 * R;
  const mag = len <= dead ? 0 : Math.min(1, (len - dead) / (R - dead)), nx = len ? dx / len : 0, ny = len ? dy / len : 0;
  P.mx = nx * mag; P.my = -ny * mag;
  // Bien au-delà de l'anneau : on court, jusqu'à ce que le pouce revienne dedans.
  if (len > 1.5 * R) held.add('sprint'); else if (len < R) held.delete('sprint');
  stickEl.classList.toggle('sprint', held.has('sprint'));
  knob.style.transform = `translate(${nx * Math.min(len, R)}px, ${ny * Math.min(len, R)}px)`;
  learn('move'); send();
}
stickEl.addEventListener('pointerdown', (e) => {
  if (stickPtr) return;
  const o = toUI(e.clientX, e.clientY);
  stickPtr = { id: e.pointerId, o }; stickEl.setPointerCapture(e.pointerId);
  ring.style.left = o[0] - stickEl.offsetLeft + 'px'; ring.style.top = o[1] - stickEl.offsetTop + 'px';
  knob.style.transform = ''; stickEl.classList.add('live'); stickMove(e);
});
stickEl.addEventListener('pointermove', (e) => { if (stickPtr && e.pointerId === stickPtr.id) stickMove(e); });
const stickEnd = (e) => {
  if (!stickPtr || e.pointerId !== stickPtr.id) return;
  stickPtr = null; P.mx = P.my = 0; held.delete('sprint'); stickEl.classList.remove('live', 'sprint'); send();
};
stickEl.addEventListener('pointerup', stickEnd); stickEl.addEventListener('pointercancel', stickEnd);

// ---- Zone de regard ----------------------------------------------------------------------------
const lookEl = $('#look'), lookPtrs = new Map();
lookEl.addEventListener('pointerdown', (e) => { lookEl.setPointerCapture(e.pointerId); lookPtrs.set(e.pointerId, [e.clientX, e.clientY, e.timeStamp]); });
lookEl.addEventListener('pointermove', (e) => {
  const p = lookPtrs.get(e.pointerId); if (!p) return;
  const [dx, dy] = toUIDelta(e.clientX - p[0], e.clientY - p[1]);
  lookBy(dx, dy, e.timeStamp - p[2]); lookPtrs.set(e.pointerId, [e.clientX, e.clientY, e.timeStamp]);
});
const lookEnd = (e) => lookPtrs.delete(e.pointerId);
lookEl.addEventListener('pointerup', lookEnd); lookEl.addEventListener('pointercancel', lookEnd);

// ---- Volant : dessin et glissé de secours ------------------------------------------------------
const wheel = $('#wheel'), wctx = wheel.getContext('2d');
function drawWheel() {
  const w = wheel.width, h = wheel.height, cx = w / 2, cy = h * 0.5, r = h * 0.36; // place sous le volant pour l'aide
  const steer = steerNow(), live = S.by === 'tilt' && tilt.live && P.touchSteer === null;
  wctx.clearRect(0, 0, w, h);
  // Horizon : suit l'inclinaison réelle du téléphone.
  wctx.save(); wctx.translate(cx, cy); if (live) wctx.rotate(-tilt.bank * Math.PI / 180);
  wctx.strokeStyle = '#4a3d2b'; wctx.lineWidth = 3; wctx.beginPath(); wctx.moveTo(-w * 0.48, 0); wctx.lineTo(w * 0.48, 0); wctx.stroke(); wctx.restore();
  // Arc de braquage en haut : plein à gauche ou à droite = braquage complet.
  wctx.strokeStyle = '#f2a93b'; wctx.lineWidth = 8; wctx.lineCap = 'round'; wctx.beginPath();
  wctx.arc(cx, cy, r + 14, -Math.PI / 2, -Math.PI / 2 + steer * Math.PI * 0.45, steer < 0); wctx.stroke();
  // Volant : anneau et trois branches, tourné de ±100° à fond.
  wctx.save(); wctx.translate(cx, cy); wctx.rotate(steer * 100 * Math.PI / 180);
  wctx.strokeStyle = '#f3ead9'; wctx.lineWidth = 9; wctx.beginPath(); wctx.arc(0, 0, r, 0, Math.PI * 2); wctx.stroke();
  wctx.lineWidth = 7; wctx.beginPath(); wctx.moveTo(-r, 0); wctx.lineTo(r, 0); wctx.moveTo(0, 0); wctx.lineTo(0, r); wctx.stroke();
  wctx.fillStyle = '#f2a93b'; wctx.beginPath(); wctx.arc(0, -r, 7, 0, Math.PI * 2); wctx.fill(); wctx.restore();
  if (!live && S.by === 'tilt' && P.touchSteer === null) { wctx.fillStyle = '#9b8c75'; wctx.font = '600 16px system-ui'; wctx.textAlign = 'center'; wctx.fillText('Incline le téléphone, ou glisse ici', cx, h - 6); }
}
(function frame() { if (DRIVING.includes(mode)) drawWheel(); requestAnimationFrame(frame); })();
const steerFrom = (e) => { const [x] = toUI(e.clientX, e.clientY); return clamp((x - (wheel.offsetLeft + wheel.offsetWidth / 2)) / (wheel.offsetWidth * 0.4), -1, 1); };
wheel.addEventListener('pointerdown', (e) => { wheel.setPointerCapture(e.pointerId); P.touchSteer = S.flip ? -steerFrom(e) : steerFrom(e); send(); });
wheel.addEventListener('pointermove', (e) => { if (P.touchSteer !== null) { P.touchSteer = S.flip ? -steerFrom(e) : steerFrom(e); send(); } });
const wheelEnd = () => { P.touchSteer = null; send(); };
wheel.addEventListener('pointerup', wheelEnd); wheel.addEventListener('pointercancel', wheelEnd);
$('#b-centre').addEventListener('pointerdown', () => { tilt.recentre(); buzz(10); });

// ---- Réglages ----------------------------------------------------------------------------------
const sheet = $('#sheet');
function syncSheet() {
  $('#s-look').value = S.look; $('#o-look').textContent = '×' + S.look.toFixed(1);
  document.querySelector(`input[name=steer][value="${S.steer}"]`).checked = true;
  document.querySelector(`input[name=by][value="${S.by}"]`).checked = true;
  $('#s-flip').checked = S.flip; $('#s-buzz').checked = S.buzz; $('#s-turned').checked = S.turned;
}
function openSheet(on) { sheet.hidden = !on; openMore(false); releaseAll(); if (on) syncSheet(); }
$('#open-settings').addEventListener('click', () => openSheet(sheet.hidden));
$('#close-settings').addEventListener('click', () => openSheet(false));
const save = (k, v) => { S[k] = v; store.set(k, typeof v === 'boolean' ? +v : v); tilt.flip = S.flip; tilt.level = S.steer; };
$('#s-look').addEventListener('input', (e) => { save('look', +e.target.value); $('#o-look').textContent = '×' + S.look.toFixed(1); });
document.querySelectorAll('input[name=steer]').forEach((i) => i.addEventListener('change', () => save('steer', +i.value)));
document.querySelectorAll('input[name=by]').forEach((i) => i.addEventListener('change', () => save('by', i.value)));
$('#s-flip').addEventListener('change', (e) => save('flip', e.target.checked));
$('#s-buzz').addEventListener('change', (e) => { save('buzz', e.target.checked); buzz(30); });
$('#s-turned').addEventListener('change', (e) => { save('turned', e.target.checked); L.W = 0; layout(); });

// ---- Départ : le geste du joueur autorise inclinaison, plein écran, écran allumé, vibration -----
let wake = null;
async function keepAwake() { try { wake = await navigator.wakeLock?.request('screen'); } catch { /* refusé ou absent */ } }
document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible' && started) keepAwake(); else releaseAll(); });
async function enableTilt() {
  try { if (typeof DeviceOrientationEvent !== 'undefined' && typeof DeviceOrientationEvent.requestPermission === 'function') await DeviceOrientationEvent.requestPermission(); } catch { /* refusé : le glissé reste possible */ }
  addEventListener('deviceorientation', (e) => { if (e.beta != null && e.gamma != null) tilt.sample(gravityFromEuler(e.beta, e.gamma), performance.now()); });
}
$('#start-btn').addEventListener('click', async () => {
  started = true;
  try { await document.documentElement.requestFullscreen?.({ navigationUI: 'hide' }); } catch { /* iPhone : pas de plein écran */ }
  keepAwake(); await enableTilt();
  $('#start').classList.add('gone'); layout(); buzz(15); send();
});
document.addEventListener('contextmenu', (e) => e.preventDefault());
if (!CODE) $('#start-note').textContent = 'Adresse sans code : rouvre celle affichée sur le PC.';
layout(); syncSheet(); setMode('foot');
