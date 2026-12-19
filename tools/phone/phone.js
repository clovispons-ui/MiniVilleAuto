// Page manette (P52, version simple ; P53 refait le design).
// Protocole : POST /s?c=CODE avec {cid, seq, mx, my, lx, ly, steer, throttle, brake, btn:[noms d'actions]}.
const q = new URLSearchParams(location.search), CODE = q.get('c') || '', SENS = +(q.get('s') || 2);
const cid = Array.from(crypto.getRandomValues(new Uint8Array(8)), b => b.toString(16).padStart(2, '0')).join('');
const held = new Set(), axes = {throttle: 0, brake: 0};
let mx = 0, my = 0, lx = 0, ly = 0, seq = 0, inflight = 0, stopped = false;
const st = document.getElementById('st');
document.body.addEventListener('pointerdown', () => document.documentElement.requestFullscreen?.().catch(() => {}), {once: true});
document.addEventListener('contextmenu', e => e.preventDefault());

// Joystick analogique : centre = premier point touché, rayon R pixels.
const stick = document.getElementById('stick'), knob = document.getElementById('knob');
let sid = null, ox = 0, oy = 0; const R = 60;
stick.addEventListener('pointerdown', e => { sid = e.pointerId; ox = e.clientX; oy = e.clientY;
  stick.setPointerCapture(sid); knob.style.display = 'block'; move(e); });
stick.addEventListener('pointermove', e => { if (e.pointerId === sid) move(e); });
function move(e) { let x = (e.clientX - ox) / R, y = (e.clientY - oy) / R; const l = Math.hypot(x, y);
  if (l > 1) { x /= l; y /= l; } mx = x; my = -y; // écran : y vers le bas ; jeu : y vers l'avant
  knob.style.left = (ox + x * R) + 'px'; knob.style.top = (oy + y * R) + 'px'; }
const endStick = e => { if (e.pointerId === sid) { sid = null; mx = my = 0; knob.style.display = 'none'; send(); } };
stick.addEventListener('pointerup', endStick); stick.addEventListener('pointercancel', endStick);

// Zone caméra : glissement relatif, envoyé en pixels de souris.
const look = document.getElementById('look'), last = new Map();
look.addEventListener('pointerdown', e => { if (e.target.tagName === 'BUTTON') return;
  look.setPointerCapture(e.pointerId); last.set(e.pointerId, [e.clientX, e.clientY]); });
look.addEventListener('pointermove', e => { const p = last.get(e.pointerId); if (!p) return;
  lx += (e.clientX - p[0]) * SENS; ly += (e.clientY - p[1]) * SENS; last.set(e.pointerId, [e.clientX, e.clientY]); });
const endLook = e => last.delete(e.pointerId);
look.addEventListener('pointerup', endLook); look.addEventListener('pointercancel', endLook);

// Boutons : tenus tant que le doigt est dessus ; « Courir » bascule. Envoi immédiat à chaque changement.
for (const b of document.querySelectorAll('button')) {
  const name = b.dataset.b, axis = b.dataset.axis, toggle = 'toggle' in b.dataset;
  const set = on => { if (axis) axes[axis] = on ? 1 : 0; else on ? held.add(name) : held.delete(name);
    b.classList.toggle('on', on); send(); };
  const isOn = () => axis ? axes[axis] === 1 : held.has(name);
  b.addEventListener('pointerdown', e => { e.stopPropagation(); set(toggle ? !isOn() : true); navigator.vibrate?.(10); });
  if (!toggle) for (const ev of ['pointerup', 'pointercancel', 'pointerleave']) b.addEventListener(ev, () => isOn() && set(false));
}

// Un paquet numéroté : le jeu ignore tout paquet plus vieux que le dernier reçu.
async function send() {
  if (stopped || inflight >= 3) return;
  const body = JSON.stringify({cid, seq: ++seq, mx, my, lx: Math.round(lx), ly: Math.round(ly), steer: 0,
    throttle: axes.throttle, brake: axes.brake, btn: [...held]});
  lx = ly = 0; inflight++;
  try {
    const r = await fetch('/s?c=' + encodeURIComponent(CODE), {method: 'POST', body});
    if (r.status === 409) { stopped = true; st.textContent = 'Remplacé par un autre téléphone. Recharge la page.'; }
    else st.textContent = r.ok ? '' : 'Refusé (' + r.status + ')';
  } catch { st.textContent = 'PC injoignable'; }
  inflight--;
}
setInterval(send, 33);
