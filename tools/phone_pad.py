#!/usr/bin/env python3
"""Manette sur téléphone pour MiniVilleAuto.

Sert une page web (joystick + boutons) au téléphone, sur le Wi-Fi local, et
rejoue ce qu'il envoie comme un vrai clavier et une vraie souris virtuels
(/dev/uinput). Le jeu n'est pas modifié : il croit recevoir du clavier/souris.

Usage : python3 tools/phone_pad.py [--port 8765] [--dry-run]
Bibliothèque standard seulement. Linux uniquement (uinput).
"""

import argparse
import fcntl
import json
import os
import secrets
import socket
import struct
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

# Réglages
PORT = 8765
TIMEOUT_S = 0.3  # sans nouvelle du téléphone : tout est relâché
DEAD_ZONE = 0.3  # zone morte du joystick (rayon 0..1)
MAX_BODY = 2048

# Codes evdev (linux/input-event-codes.h). Scancodes physiques : la disposition
# AZERTY ne compte pas, comme dans Bevy (KeyCode = touche physique).
KEYS = {
    "W": 17, "A": 30, "S": 31, "D": 32,
    "E": 18, "SPACE": 57, "SHIFT": 42, "F": 33, "X": 45, "R": 19,
    "H": 35, "J": 36, "G": 34, "Q": 16, "P": 25, "M": 50,
    "ESC": 1, "ENTER": 28,
    "1": 2, "2": 3, "3": 4, "4": 5, "5": 6, "0": 11,
    "LMB": 0x110, "RMB": 0x111,
}
EV_SYN, EV_KEY, EV_REL = 0, 1, 2
REL_X, REL_Y = 0, 1
UI_SET_EVBIT, UI_SET_KEYBIT, UI_SET_RELBIT = 0x40045564, 0x40045565, 0x40045566
UI_DEV_CREATE, UI_DEV_DESTROY = 0x5501, 0x5502


def stick_keys(x, y):
    """Joystick (x vers la droite, y vers le bas, -1..1) -> touches WASD, 8 directions."""
    if x * x + y * y < DEAD_ZONE * DEAD_ZONE:
        return set()
    keys = set()
    # tan(22,5°) ≈ 0,414 : une diagonale n'est prise qu'entre deux axes.
    if y < 0 and abs(x) < -y / 0.414:
        keys.add("W")
    if y > 0 and abs(x) < y / 0.414:
        keys.add("S")
    if x > 0 and abs(y) < x / 0.414:
        keys.add("D")
    if x < 0 and abs(y) < -x / 0.414:
        keys.add("A")
    return keys


def diff(prev, new):
    """Touches à relâcher puis à appuyer pour passer de `prev` à `new`."""
    return sorted(prev - new), sorted(new - prev)


def parse_snapshot(body):
    """JSON du téléphone -> (touches tenues filtrées, dx, dy). Lève ValueError si invalide."""
    data = json.loads(body)
    keys = {k for k in data.get("keys", []) if isinstance(k, str) and k in KEYS}
    keys |= stick_keys(float(data.get("sx", 0)), float(data.get("sy", 0)))
    clamp = lambda v: max(-500, min(500, int(v)))
    return keys, clamp(data.get("dx", 0)), clamp(data.get("dy", 0))


class Device:
    """Clavier + souris virtuels via /dev/uinput (ou affichage seul en dry-run)."""

    def __init__(self, dry_run):
        self.fd = None
        if dry_run:
            return
        self.fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
        fcntl.ioctl(self.fd, UI_SET_EVBIT, EV_KEY)
        fcntl.ioctl(self.fd, UI_SET_EVBIT, EV_REL)
        for code in KEYS.values():
            fcntl.ioctl(self.fd, UI_SET_KEYBIT, code)
        fcntl.ioctl(self.fd, UI_SET_RELBIT, REL_X)
        fcntl.ioctl(self.fd, UI_SET_RELBIT, REL_Y)
        # struct uinput_user_dev : nom[80], input_id (bus, vendor, product, version),
        # ff_effects_max, absmax/absmin/absfuzz/absflat[64].
        dev = struct.pack("80sHHHHI", b"MiniVilleAuto phone pad", 0x06, 1, 1, 1, 0)
        os.write(self.fd, dev + bytes(4 * 64 * 4))
        fcntl.ioctl(self.fd, UI_DEV_CREATE)

    def emit(self, events):
        if not events:
            return
        if self.fd is None:
            print("evdev", events, flush=True)
            return
        data = b"".join(struct.pack("llHHi", 0, 0, t, c, v) for t, c, v in events)
        os.write(self.fd, data + struct.pack("llHHi", 0, 0, EV_SYN, 0, 0))

    def close(self):
        if self.fd is not None:
            fcntl.ioctl(self.fd, UI_DEV_DESTROY)
            os.close(self.fd)


class Pad:
    """État partagé : touches tenues et date du dernier instantané."""

    def __init__(self, device):
        self.device = device
        self.held = set()
        self.last = 0.0
        self.lock = threading.Lock()

    def apply(self, keys, dx, dy):
        with self.lock:
            self.last = time.monotonic()
            self._set(keys)
            rel = [(EV_REL, REL_X, dx)] if dx else []
            rel += [(EV_REL, REL_Y, dy)] if dy else []
            self.device.emit(rel)

    def _set(self, keys):
        up, down = diff(self.held, keys)
        self.device.emit([(EV_KEY, KEYS[k], 0) for k in up] + [(EV_KEY, KEYS[k], 1) for k in down])
        self.held = set(keys)

    def watchdog(self):
        while True:
            time.sleep(0.1)
            with self.lock:
                if self.held and time.monotonic() - self.last > TIMEOUT_S:
                    self._set(set())


def make_handler(pad, token):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *args):
            pass

        def reply(self, code, body=b"", ctype="text/plain"):
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def authorized(self):
            url = urlparse(self.path)
            given = parse_qs(url.query).get("t", [""])[0]
            return url.path, secrets.compare_digest(given, token)

        def do_GET(self):
            path, ok = self.authorized()
            if path != "/" or not ok:
                return self.reply(403, b"jeton invalide")
            self.reply(200, PAGE.encode(), "text/html; charset=utf-8")

        def do_POST(self):
            path, ok = self.authorized()
            length = int(self.headers.get("Content-Length", 0))
            body = self.rfile.read(min(length, MAX_BODY))
            if path != "/s" or not ok or length > MAX_BODY:
                return self.reply(403)
            try:
                pad.apply(*parse_snapshot(body))
            except (ValueError, TypeError, AttributeError):
                return self.reply(400)
            self.reply(204)

    return Handler


def local_ip():
    """IP du PC sur le réseau local (aucun paquet envoyé : UDP non connecté)."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        try:
            s.connect(("192.168.0.1", 9))
            return s.getsockname()[0]
        except OSError:
            return "127.0.0.1"


def main():
    parser = argparse.ArgumentParser(description="Manette sur téléphone pour MiniVilleAuto")
    parser.add_argument("--port", type=int, default=PORT)
    parser.add_argument("--dry-run", action="store_true", help="affiche les évènements sans uinput")
    args = parser.parse_args()
    try:
        device = Device(args.dry_run)
    except PermissionError:
        raise SystemExit(
            "Pas le droit d'écrire dans /dev/uinput. Lance une fois les commandes sudo "
            "de la section « Manette sur téléphone » du README, puis réessaie."
        )
    pad = Pad(device)
    threading.Thread(target=pad.watchdog, daemon=True).start()
    token = secrets.token_urlsafe(8)
    server = ThreadingHTTPServer(("0.0.0.0", args.port), make_handler(pad, token))
    print(f"Sur le téléphone (même Wi-Fi), ouvre : http://{local_ip()}:{args.port}/?t={token}")
    print("Ctrl+C pour arrêter.", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        with pad.lock:
            pad._set(set())
        device.close()


PAGE = r"""<!DOCTYPE html>
<html lang="fr"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,user-scalable=no">
<title>Manette MiniVilleAuto</title>
<style>
*{box-sizing:border-box;margin:0;-webkit-user-select:none;user-select:none;-webkit-touch-callout:none}
html,body{height:100%;background:#111;color:#eee;font:600 14px system-ui,sans-serif;overflow:hidden;touch-action:none}
#stick{position:fixed;left:0;top:0;width:40%;height:100%;border-right:1px solid #333}
#look{position:fixed;right:0;top:0;width:60%;height:100%}
#knob{position:absolute;width:70px;height:70px;margin:-35px 0 0 -35px;border-radius:50%;background:#4a8;opacity:.8;display:none}
.help{position:absolute;bottom:8px;width:100%;text-align:center;color:#666;font-size:12px}
#btns{position:absolute;right:6px;top:6px;display:grid;grid-template-columns:repeat(4,64px);gap:6px}
button{height:52px;border:0;border-radius:10px;background:#2a2a2a;color:#eee;font:inherit;touch-action:none}
button.on{background:#4a8;color:#000}
#rot{display:none;position:fixed;inset:0;background:#111;align-items:center;justify-content:center;font-size:18px}
@media (orientation:portrait){#rot{display:flex}}
#st{position:fixed;left:6px;top:6px;font-size:12px;color:#c55}
</style></head><body>
<div id="stick"><div id="knob"></div><div class="help">Joystick : marcher / conduire</div></div>
<div id="look"><div class="help">Glisse ici : caméra</div>
<div id="btns">
<button data-k="E">E<br>Entrer</button><button data-k="SPACE">Frein</button><button data-k="SHIFT" data-toggle>Courir</button><button data-k="ESC">Pause</button>
<button data-k="LMB">Tir</button><button data-k="RMB">Viser</button><button data-k="F">Frapper</button><button data-k="ENTER">Valider</button>
<button data-k="H">Klaxon<br>Soins</button><button data-k="R">Replacer</button><button data-k="Q">Radio</button><button data-k="M">Carte</button>
<button data-k="P">Tél.</button><button data-k="1">1</button><button data-k="2">2</button><button data-k="3">3</button>
</div></div>
<div id="st"></div>
<div id="rot">Tourne le téléphone en paysage</div>
<script>
const q = new URLSearchParams(location.search), T = q.get('t'), SENS = +(q.get('s') || 2);
const held = new Set(); let sx = 0, sy = 0, dx = 0, dy = 0, busy = false;
document.body.addEventListener('pointerdown', () => document.documentElement.requestFullscreen?.().catch(() => {}), {once: true});
document.addEventListener('contextmenu', e => e.preventDefault());

// Joystick : centre = premier point touché.
const stick = document.getElementById('stick'), knob = document.getElementById('knob');
let sid = null, ox = 0, oy = 0; const R = 60;
stick.addEventListener('pointerdown', e => { sid = e.pointerId; ox = e.clientX; oy = e.clientY;
  stick.setPointerCapture(sid); knob.style.display = 'block'; move(e); });
stick.addEventListener('pointermove', e => { if (e.pointerId === sid) move(e); });
function move(e) { let x = (e.clientX - ox) / R, y = (e.clientY - oy) / R, l = Math.hypot(x, y);
  if (l > 1) { x /= l; y /= l; } sx = x; sy = y;
  knob.style.left = (ox + x * R) + 'px'; knob.style.top = (oy + y * R) + 'px'; }
const endStick = e => { if (e.pointerId === sid) { sid = null; sx = sy = 0; knob.style.display = 'none'; } };
stick.addEventListener('pointerup', endStick); stick.addEventListener('pointercancel', endStick);

// Zone caméra : glissement relatif -> mouvement de souris.
const look = document.getElementById('look'), last = new Map();
look.addEventListener('pointerdown', e => { if (e.target.tagName === 'BUTTON') return;
  look.setPointerCapture(e.pointerId); last.set(e.pointerId, [e.clientX, e.clientY]); });
look.addEventListener('pointermove', e => { const p = last.get(e.pointerId); if (!p) return;
  dx += (e.clientX - p[0]) * SENS; dy += (e.clientY - p[1]) * SENS; last.set(e.pointerId, [e.clientX, e.clientY]); });
const endLook = e => last.delete(e.pointerId);
look.addEventListener('pointerup', endLook); look.addEventListener('pointercancel', endLook);

// Boutons : maintenus tant que le doigt est dessus ; « Courir » bascule.
for (const b of document.querySelectorAll('button')) {
  const k = b.dataset.k, set = on => { on ? held.add(k) : held.delete(k); b.classList.toggle('on', on); };
  b.addEventListener('pointerdown', e => { e.stopPropagation(); b.releasePointerCapture?.(e.pointerId);
    set('toggle' in b.dataset ? !held.has(k) : true); navigator.vibrate?.(10); });
  if (!('toggle' in b.dataset)) for (const ev of ['pointerup', 'pointercancel', 'pointerleave']) b.addEventListener(ev, () => set(false));
}

// Instantané complet ~30 fois par seconde.
const st = document.getElementById('st');
setInterval(async () => { if (busy) return; busy = true;
  const body = JSON.stringify({keys: [...held], sx, sy, dx: Math.round(dx), dy: Math.round(dy)}); dx = dy = 0;
  try { const r = await fetch('/s?t=' + encodeURIComponent(T), {method: 'POST', body});
    st.textContent = r.ok ? '' : 'Refusé (' + r.status + ')'; }
  catch { st.textContent = 'PC injoignable'; }
  busy = false; }, 33);
</script></body></html>
"""

if __name__ == "__main__":
    main()
