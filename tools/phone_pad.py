#!/usr/bin/env python3
"""Relais manette téléphone pour MiniVilleAuto (P52).

Sert la page de tools/phone/ au téléphone en HTTPS (certificat auto-signé créé avec openssl),
derrière un code d'appairage, et transmet ses entrées au jeu en UDP sur 127.0.0.1.
Seul ce relais est exposé au Wi-Fi local ; le jeu n'écoute que sur la boucle locale.

Usage : python3 tools/phone_pad.py [--port 8765] [--game-port 47821] [--dry-run]
Bibliothèque standard seulement (+ openssl et, au choix, qrencode pour le QR).
"""

import argparse
import json
import os
import secrets
import shutil
import socket
import ssl
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

# Réglages
PORT = 8765
GAME_PORT = 47821  # même valeur que GAME_PORT dans crates/game/src/input/remote.rs
RELAY_PORT = 47822  # le jeu y envoie son état et ses vibrations (RELAY_PORT côté Rust)
PAIR_EVERY_S = 5.0  # le relais annonce son adresse et son code au jeu (touche K)
STATE_FRESH_S = 3.0  # un état plus vieux que ça : le jeu n'est plus là
MAX_VIBRATIONS = 8
TIMEOUT_S = 0.45  # sans paquet du téléphone : le relais envoie « tout relâché »
MAX_BODY = 2048
MAX_LOOK = 500
MAX_SCROLL = 3
MAX_BUTTONS = 32
CODE_LEN = 8
CODE_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"  # sans O, I, 0, 1
CERT_DAYS = 365
STATE_DIR = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "minivilleauto"
STATIC_DIR = Path(__file__).parent / "phone"
CONTENT_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".svg": "image/svg+xml",
}

# Noms d'actions acceptés (liste blanche, voir Action::from_name côté jeu).
BUTTONS = frozenset(
    "move_up move_down move_left move_right sprint jump crouch view interact confirm pause back map phone "
    "fire aim pick clear melee kick medkit snack mask greet taunt reload weapon_wheel slot0 slot1 slot2 slot3 slot4 "
    "slot5 slot6 slot7 slot8 handbrake horn rescue garage radio".split()
)


def clamp(v, lo, hi):
    """Borne un nombre ; tout ce qui n'est pas un nombre fini vaut 0."""
    if isinstance(v, bool) or not isinstance(v, (int, float)) or v != v or abs(v) == float("inf"):
        return 0.0
    return max(lo, min(hi, float(v)))


def build_packet(data, seq):
    """Instantané du téléphone (dict) -> paquet pour le jeu. Bornes et liste blanche ici."""
    mx, my = clamp(data.get("mx"), -1, 1), clamp(data.get("my"), -1, 1)
    length = (mx * mx + my * my) ** 0.5
    if length > 1:
        mx, my = mx / length, my / length
    buttons = data.get("btn", [])
    if not isinstance(buttons, list):
        buttons = []
    packet = {
        "seq": seq,
        "mx": round(mx, 3),
        "my": round(my, 3),
        "lx": round(clamp(data.get("lx"), -MAX_LOOK, MAX_LOOK), 1),
        "ly": round(clamp(data.get("ly"), -MAX_LOOK, MAX_LOOK), 1),
        "scroll": round(clamp(data.get("scroll"), -MAX_SCROLL, MAX_SCROLL), 1),
        "steer": round(clamp(data.get("steer"), -1, 1), 3),
        "throttle": round(clamp(data.get("throttle"), 0, 1), 3),
        "brake": round(clamp(data.get("brake"), 0, 1), 3),
        "btn": sorted({b for b in buttons[:MAX_BUTTONS] if isinstance(b, str) and b in BUTTONS}),
    }
    # Carte ouverte : point touché, de 0 à 1 (absent sinon).
    point = data.get("pt")
    if isinstance(point, list) and len(point) == 2:
        packet["pt"] = [round(clamp(v, 0, 1), 4) for v in point]
    return packet


MODES = frozenset(["title", "menu", "shop", "map", "foot", "car", "boat", "air", "dead"])
STATE_INTS = {"hp": 9999, "hpmax": 9999, "stars": 9, "kmh": 9999, "ammo": 99999, "reserve": 99999}
STATE_BOOLS = ("exit", "enter", "heli", "guns")
STATE_TEXTS = ("weapon", "word")
MAX_ACTS = 3  # boutons d'action proposés par le jeu (MAX_OFFERS côté Rust)
MAX_LIST = 8  # choix du téléphone du jeu
MAX_LABEL = 48


def clean_pairs(raw, limit):
    """[[action, libellé], …] -> liste sûre : actions de la liste blanche, libellés imprimables."""
    if not isinstance(raw, list):
        return []
    out = []
    for item in raw[:limit]:
        if (
            isinstance(item, list)
            and len(item) == 2
            and item[0] in BUTTONS
            and isinstance(item[1], str)
        ):
            out.append([item[0], "".join(c for c in item[1] if c.isprintable())[:MAX_LABEL]])
    return out


def clean_state(raw):
    """État envoyé par le jeu -> dict sûr pour la page : champs connus, bornés. None si invalide."""
    if not isinstance(raw, dict) or raw.get("mode") not in MODES:
        return None
    out = {"mode": raw["mode"]}
    for key, top in STATE_INTS.items():
        v = raw.get(key)
        if isinstance(v, int) and not isinstance(v, bool):
            out[key] = max(0, min(top, v))
    for key in STATE_BOOLS:
        if isinstance(raw.get(key), bool):
            out[key] = raw[key]
    for key in STATE_TEXTS:
        v = raw.get(key)
        if isinstance(v, str):
            out[key] = "".join(c for c in v if c.isprintable())[:40]
    aspect = raw.get("aspect")
    if isinstance(aspect, (int, float)) and not isinstance(aspect, bool) and 0.2 <= aspect <= 5:
        out["aspect"] = float(aspect)
    if raw.get("close") in ("map", "back"):
        out["close"] = raw["close"]
    for key, limit in (("acts", MAX_ACTS), ("list", MAX_LIST)):
        pairs = clean_pairs(raw.get(key), limit)
        if pairs:
            out[key] = pairs
    return out


def clean_vibration(raw):
    """Motif de vibration (ms, alternant vibre et pause) -> liste d'entiers bornés, ou None."""
    if not isinstance(raw, list) or not 0 < len(raw) <= 8:
        return None
    if not all(isinstance(v, int) and not isinstance(v, bool) for v in raw):
        return None
    return [max(0, min(500, v)) for v in raw]


def make_code():
    return "".join(secrets.choice(CODE_ALPHABET) for _ in range(CODE_LEN))


def valid_code(code):
    return len(code) == CODE_LEN and all(c in CODE_ALPHABET for c in code)


def load_code(path):
    """Code d'appairage gardé entre deux lancements (fichier lisible par moi seul)."""
    try:
        code = path.read_text().strip()
        if valid_code(code):
            return code
    except OSError:
        pass
    code = make_code()
    path.parent.mkdir(parents=True, exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(code + "\n")
    return code


def local_ips():
    """IP du PC sur le réseau local (aucun paquet envoyé : UDP non connecté), plus la boucle locale."""
    ips = []
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        try:
            s.connect(("192.168.0.1", 9))
            ips.append(s.getsockname()[0])
        except OSError:
            pass
    return ips + ["127.0.0.1"] if ips else ["127.0.0.1"]


def ensure_cert(state_dir, ips):
    """Certificat auto-signé couvrant `ips` ; refait si l'IP change ou s'il expire bientôt."""
    cert, key, stamp = state_dir / "cert.pem", state_dir / "key.pem", state_dir / "cert.ips"
    wanted = ",".join(sorted(ips))
    fresh = (
        cert.exists()
        and key.exists()
        and stamp.exists()
        and stamp.read_text() == wanted
        and time.time() - cert.stat().st_mtime < (CERT_DAYS - 30) * 86400
    )
    if not fresh:
        if not shutil.which("openssl"):
            raise SystemExit("openssl est introuvable : sudo apt install openssl")
        state_dir.mkdir(parents=True, exist_ok=True)
        san = ",".join(["DNS:localhost"] + [f"IP:{ip}" for ip in ips])
        subprocess.run(
            [
                "openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1",
                "-nodes", "-days", str(CERT_DAYS), "-subj", "/CN=MiniVilleAuto",
                "-addext", f"subjectAltName={san}", "-keyout", str(key), "-out", str(cert),
            ],
            check=True,
            capture_output=True,
        )
        os.chmod(key, 0o600)
        stamp.write_text(wanted)
    return cert, key


class Pad:
    """Un seul téléphone à la fois : le plus récent gagne. Numérote les paquets vers le jeu."""

    def __init__(self, send):
        self.send = send  # fonction(dict) : envoie un paquet au jeu
        self.lock = threading.Lock()
        self.active = None  # identifiant du téléphone actif
        self.retired = set()  # téléphones remplacés : ils reçoivent « remplacé » et se taisent
        self.phone_seq = 0  # dernier numéro vu du téléphone actif
        self.out_seq = 0  # numéros croissants vers le jeu, tous téléphones confondus
        self.last = 0.0
        self.idle = True
        self.game_state = None  # dernier état du jeu (dict nettoyé)
        self.game_at = 0.0
        self.vibrations = []  # motifs en attente d'être livrés au téléphone

    def feed(self, message):
        """Message du jeu (déjà décodé en JSON) : état ou vibration."""
        with self.lock:
            if not isinstance(message, dict):
                return
            state = clean_state(message.get("state"))
            if state:
                self.game_state, self.game_at = state, time.monotonic()
            pattern = clean_vibration(message.get("vibrate"))
            if pattern and self.active is not None:
                self.vibrations = (self.vibrations + [pattern])[-MAX_VIBRATIONS:]

    def feedback(self):
        """Ce que le téléphone reçoit en réponse à son POST : l'état du jeu et les vibrations en attente."""
        with self.lock:
            fresh = self.game_state is not None and time.monotonic() - self.game_at < STATE_FRESH_S
            body = {"game": fresh, "state": self.game_state if fresh else None, "vibrate": self.vibrations}
            self.vibrations = []
            return body

    def apply(self, cid, phone_seq, data):
        """Rend 'ok', 'stale' (paquet plus vieux : ignoré) ou 'replaced' (un autre téléphone a pris la main)."""
        with self.lock:
            if cid in self.retired:
                return "replaced"
            if cid != self.active:  # nouveau téléphone : il prend la place de l'ancien
                if self.active is not None:
                    self.retired.add(self.active)
                self.active, self.phone_seq = cid, 0
            if phone_seq <= self.phone_seq:
                return "stale"
            self.phone_seq, self.last, self.idle = phone_seq, time.monotonic(), False
            self.out_seq += 1
            self.send(build_packet(data, self.out_seq))
            return "ok"

    def release_if_silent(self):
        with self.lock:
            if not self.idle and time.monotonic() - self.last > TIMEOUT_S:
                self.idle = True
                self.out_seq += 1
                self.send(build_packet({}, self.out_seq))

    def watchdog(self):
        while True:
            time.sleep(0.1)
            self.release_if_silent()


def make_handler(pad, code):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        timeout = 10  # un client qui se tait ne garde pas un fil
        disable_nagle_algorithm = True  # sinon la réponse (en-têtes puis corps) attend 40 ms

        def log_message(self, *args):
            pass

        def reply(self, status, body=b"", ctype="text/plain; charset=utf-8"):
            self.send_response(status)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.end_headers()
            self.wfile.write(body)

        def parsed(self):
            url = urlparse(self.path)
            given = parse_qs(url.query).get("c", [""])[0]
            return url.path, secrets.compare_digest(given.upper().encode(), code.encode())

        def do_GET(self):
            path, ok = self.parsed()
            if path == "/favicon.ico":
                return self.reply(204)
            name = "index.html" if path == "/" else path.lstrip("/")
            # Seuls les fichiers de tools/phone/ sont servis : un nom, jamais un chemin.
            if "/" in name or name.startswith(".") or Path(name).suffix not in CONTENT_TYPES or not (STATIC_DIR / name).is_file():
                return self.reply(404)
            if name == "index.html" and not ok:
                return self.reply(403, "Code d'appairage invalide.".encode())
            ctype = CONTENT_TYPES.get(Path(name).suffix, "application/octet-stream")
            self.reply(200, (STATIC_DIR / name).read_bytes(), ctype)

        def do_POST(self):
            path, ok = self.parsed()
            try:
                length = int(self.headers.get("Content-Length", 0))
            except ValueError:
                length = MAX_BODY + 1
            if path != "/s" or not ok or not 0 < length <= MAX_BODY:
                self.close_connection = True
                return self.reply(403)
            try:
                data = json.loads(self.rfile.read(length))
                cid, seq = data["cid"], data["seq"]
                if not isinstance(cid, str) or not 4 <= len(cid) <= 32 or not isinstance(seq, int):
                    raise ValueError
            except (ValueError, KeyError, TypeError):
                return self.reply(400)
            if pad.apply(cid, seq, data) == "replaced":
                return self.reply(409, b'{"replaced":true}', "application/json")
            self.reply(200, json.dumps(pad.feedback(), separators=(",", ":")).encode(), "application/json")

    return Handler


class QuietServer(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, request, client_address):
        pass  # poignées de main TLS refusées, téléphones qui coupent : rien à dire


def start_game_link(pad, send, relay_port, url, code):
    """Écoute le jeu (UDP, boucle locale) et lui annonce l'adresse et le code d'appairage."""
    listener = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        listener.bind(("127.0.0.1", relay_port))
    except OSError as e:
        print(f"Retour du jeu désactivé : UDP 127.0.0.1:{relay_port} ({e})")
    else:
        def listen():
            while True:
                data = listener.recv(4096)
                try:
                    pad.feed(json.loads(data))
                except ValueError:
                    pass

        threading.Thread(target=listen, daemon=True).start()

    def announce():
        while True:
            send({"pair": {"url": url, "code": code}})
            time.sleep(PAIR_EVERY_S)

    threading.Thread(target=announce, daemon=True).start()


def main():
    parser = argparse.ArgumentParser(description="Relais manette téléphone pour MiniVilleAuto")
    parser.add_argument("--port", type=int, default=PORT)
    parser.add_argument("--game-port", type=int, default=GAME_PORT)
    parser.add_argument("--relay-port", type=int, default=RELAY_PORT, help="port UDP où le jeu envoie son état")
    parser.add_argument("--dry-run", action="store_true", help="affiche les paquets au lieu de les envoyer")
    args = parser.parse_args()

    if args.dry_run:
        send = lambda p: print("paquet", json.dumps(p), flush=True)
    else:
        udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        send = lambda p: udp.sendto(json.dumps(p, separators=(",", ":")).encode(), ("127.0.0.1", args.game_port))
    pad = Pad(send)
    threading.Thread(target=pad.watchdog, daemon=True).start()

    ips = local_ips()
    cert, key = ensure_cert(STATE_DIR, ips)
    code = load_code(STATE_DIR / "code")
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.load_cert_chain(cert, key)
    server = QuietServer(("0.0.0.0", args.port), make_handler(pad, code))
    # Poignée de main dans le fil de la requête, pas dans la boucle d'acceptation.
    server.socket = ctx.wrap_socket(server.socket, server_side=True, do_handshake_on_connect=False)

    url = f"https://{ips[0]}:{args.port}/?c={code}"
    start_game_link(pad, send, args.relay_port, url, code)
    print(f"Code d'appairage : {code}")
    print(f"Sur le téléphone (même Wi-Fi), ouvre : {url}")
    print("Le navigateur prévient que le certificat n'est pas reconnu : c'est normal (auto-signé), accepte.")
    if shutil.which("qrencode"):
        subprocess.run(["qrencode", "-t", "ANSIUTF8", url])
    else:
        print("(sudo apt install qrencode pour afficher un QR code ici)")
    print("Ctrl+C pour arrêter.", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        pad.send(build_packet({}, pad.out_seq + 1))


if __name__ == "__main__":
    main()
