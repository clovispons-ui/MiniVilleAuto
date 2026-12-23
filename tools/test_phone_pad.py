"""Tests de la logique pure de phone_pad.py : python3 -m unittest tools/test_phone_pad.py"""

import json
import re
import sys
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.request
from http.server import ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import phone_pad  # noqa: E402
from phone_pad import BUTTONS, Pad, build_packet, clean_state, clean_vibration, load_code, make_code, valid_code  # noqa: E402


class PacketTest(unittest.TestCase):
    def test_clamp_and_whitelist(self):
        p = build_packet(
            {"mx": 3, "my": 4, "lx": 9999, "ly": -4, "scroll": 99, "steer": "x", "throttle": 7, "brake": -1,
             "btn": ["fire", "KEY_DELETE", 3, "slot1", "fire"]},
            9,
        )
        self.assertEqual(p["seq"], 9)
        self.assertAlmostEqual((p["mx"] ** 2 + p["my"] ** 2) ** 0.5, 1.0, places=2)
        self.assertEqual((p["lx"], p["ly"], p["scroll"]), (500, -4, 3))
        self.assertEqual((p["steer"], p["throttle"], p["brake"]), (0, 1, 0))
        self.assertEqual(p["btn"], ["fire", "slot1"])

    def test_garbage_is_neutral(self):
        p = build_packet({"mx": float("nan"), "my": float("inf"), "btn": "fire", "lx": True}, 1)
        self.assertEqual((p["mx"], p["my"], p["lx"], p["btn"]), (0, 0, 0, []))

    def test_map_point_is_clamped_or_dropped(self):
        self.assertEqual(build_packet({"pt": [1.7, 0.25], "btn": ["pick"]}, 1)["pt"], [1, 0.25])
        self.assertEqual(build_packet({"pt": [0.5, 0.5], "btn": ["pick"]}, 1)["btn"], ["pick"])
        for bad in ([0.5], "0.5,0.5", [0.1, 0.2, 0.3], None):
            self.assertNotIn("pt", build_packet({"pt": bad}, 1), bad)
        self.assertEqual(build_packet({"pt": ["x", float("nan")]}, 1)["pt"], [0, 0])

    def test_buttons_match_game_names(self):
        # Même liste que Action::from_name côté Rust (crates/game/src/input/actions.rs).
        rust = (Path(__file__).parent.parent / "crates/game/src/input/actions.rs").read_text()
        for name in BUTTONS:
            self.assertIn(f'("{name}", Action::', rust, name)
        self.assertEqual(rust.count('", Action::'), len(BUTTONS), "pas de nom en plus côté Rust")

    def test_every_page_button_is_accepted(self):
        page = (phone_pad.STATIC_DIR / "index.html").read_text()
        script = (phone_pad.STATIC_DIR / "phone.js").read_text()
        names = (
            set(re.findall(r'data-b="(\w+)"', page))
            | set(re.findall(r"held\.add\('(\w+)'\)", script))
            | set(re.findall(r"tap\('(\w+)'\)", script))
        )
        self.assertTrue({"jump", "weapon_wheel", "pick", "clear", "map", "view"} <= names)
        self.assertEqual(names - BUTTONS, set())


class CodeTest(unittest.TestCase):
    def test_code_shape_and_persistence(self):
        self.assertTrue(valid_code(make_code()))
        self.assertFalse(valid_code("abc"))
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "sub" / "code"
            first = load_code(path)
            self.assertEqual(load_code(path), first)
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)


class PadTest(unittest.TestCase):
    def setUp(self):
        self.sent = []
        self.pad = Pad(self.sent.append)

    def test_sequence_is_monotonic_and_stale_ignored(self):
        self.assertEqual(self.pad.apply("aaaa", 5, {"steer": 1}), "ok")
        self.assertEqual(self.pad.apply("aaaa", 4, {"steer": -1}), "stale")
        self.assertEqual(self.pad.apply("aaaa", 6, {}), "ok")
        self.assertEqual([p["seq"] for p in self.sent], [1, 2])

    def test_latest_phone_wins(self):
        self.pad.apply("aaaa", 1, {})
        self.assertEqual(self.pad.apply("bbbb", 1, {}), "ok")
        self.assertEqual(self.pad.apply("aaaa", 2, {}), "replaced")
        self.assertEqual(self.pad.apply("bbbb", 2, {}), "ok")
        self.assertEqual([p["seq"] for p in self.sent], [1, 2, 3], "numéros croissants d'un téléphone à l'autre")

    def test_silence_sends_release_once(self):
        self.pad.apply("aaaa", 1, {"btn": ["fire"]})
        self.pad.release_if_silent()
        self.assertEqual(len(self.sent), 1, "trop tôt")
        time.sleep(phone_pad.TIMEOUT_S + 0.05)
        self.pad.release_if_silent()
        self.pad.release_if_silent()
        self.assertEqual(len(self.sent), 2)
        self.assertEqual(self.sent[-1]["btn"], [])


class FeedbackTest(unittest.TestCase):
    def test_state_is_cleaned(self):
        raw = {"mode": "car", "hp": 5000000, "kmh": -4, "stars": True, "exit": True, "weapon": "Pisto\nlet" * 20,
               "inconnu": 1, "reserve": 120}
        s = clean_state(raw)
        self.assertEqual((s["mode"], s["hp"], s["kmh"], s["exit"]), ("car", 9999, 0, True))
        self.assertNotIn("stars", s, "un booléen n'est pas un nombre")
        self.assertNotIn("inconnu", s)
        self.assertEqual(s["reserve"], 120)
        self.assertLessEqual(len(s["weapon"]), 40)
        self.assertNotIn("\n", s["weapon"])
        self.assertIsNone(clean_state({"mode": "hack"}))
        self.assertIsNone(clean_state("foot"))

    def test_new_modes_offers_and_lists(self):
        for mode in ("shop", "map", "boat", "air"):
            self.assertEqual(clean_state({"mode": mode})["mode"], mode)
        s = clean_state({
            "mode": "foot",
            "acts": [["interact", "Entrer · PHARMACIE"], ["rm -rf", "x"], ["garage", 3], "x",
                     ["map", "a"], ["phone", "b"]],
            "list": [["slot1", "Mission\n : " + "x" * 90]],
            "heli": True, "guns": "oui", "aspect": 1.78, "close": "back",
        })
        self.assertEqual(s["acts"], [["interact", "Entrer · PHARMACIE"]], "3 au plus, liste blanche")
        self.assertEqual(len(s["list"][0][1]), 48)
        self.assertNotIn("\n", s["list"][0][1])
        self.assertEqual((s["heli"], s["aspect"], s["close"]), (True, 1.78, "back"))
        self.assertNotIn("guns", s)
        bad = clean_state({"mode": "map", "aspect": 99, "close": "quit", "acts": "interact"})
        self.assertEqual(bad, {"mode": "map"})

    def test_vibration_is_cleaned(self):
        self.assertEqual(clean_vibration([180, 70, 99999]), [180, 70, 500])
        for bad in ([], "x", [1, "a"], [True], list(range(20)), None):
            self.assertIsNone(clean_vibration(bad))

    def test_reply_carries_state_once_and_drains_vibrations(self):
        sent = []
        pad = Pad(sent.append)
        pad.apply("aaaa", 1, {})
        pad.feed({"state": {"mode": "foot", "hp": 80}})
        pad.feed({"vibrate": [20]})
        pad.feed({"vibrate": [180, 70, 180]})
        r = pad.feedback()
        self.assertEqual((r["game"], r["state"]["hp"], r["vibrate"]), (True, 80, [[20], [180, 70, 180]]))
        self.assertEqual(pad.feedback()["vibrate"], [], "livrées une seule fois")

    def test_stale_state_means_game_gone(self):
        pad = Pad(lambda p: None)
        pad.feed({"state": {"mode": "foot"}})
        pad.game_at -= phone_pad.STATE_FRESH_S + 1
        self.assertEqual((pad.feedback()["game"], pad.feedback()["state"]), (False, None))

    def test_no_vibration_without_phone(self):
        pad = Pad(lambda p: None)
        pad.feed({"vibrate": [20]})
        self.assertEqual(pad.feedback()["vibrate"], [])


class ServerTest(unittest.TestCase):
    """Serveur HTTP réel (sans TLS, le chiffrement ne change pas la logique)."""

    @classmethod
    def setUpClass(cls):
        cls.sent = []
        cls.pad = Pad(cls.sent.append)
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), phone_pad.make_handler(cls.pad, "ABCD2345"))
        cls.base = f"http://127.0.0.1:{cls.server.server_address[1]}"
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()

    def get(self, path):
        try:
            with urllib.request.urlopen(self.base + path) as r:
                return r.status, r.read()
        except urllib.error.HTTPError as e:
            return e.code, b""

    def post_json(self, path, body):
        req = urllib.request.Request(self.base + path, data=json.dumps(body).encode(), method="POST")
        with urllib.request.urlopen(req) as r:
            return json.loads(r.read())

    def post(self, path, body):
        req = urllib.request.Request(self.base + path, data=json.dumps(body).encode(), method="POST")
        try:
            with urllib.request.urlopen(req) as r:
                return r.status
        except urllib.error.HTTPError as e:
            return e.code

    def test_page_needs_code(self):
        self.assertEqual(self.get("/")[0], 403)
        self.assertEqual(self.get("/?c=WRONG234")[0], 403)
        status, body = self.get("/?c=abcd2345")
        self.assertEqual(status, 200)
        self.assertIn(b"<html", body)

    def test_only_static_files_of_phone_dir(self):
        for name in ("/phone.js", "/phone.css", "/tilt.js"):
            self.assertEqual(self.get(name)[0], 200, name)
        for bad in ("/../phone_pad.py", "/%2e%2e/phone_pad.py", "/test_phone_pad.py", "/tilt.test.mjs", "/.git", "//etc/passwd"):
            self.assertEqual(self.get(bad)[0], 404, bad)

    def test_post_rules(self):
        ok = {"cid": "phone-1", "seq": 1, "mx": 1}
        self.assertEqual(self.post("/s", ok), 403, "sans code")
        self.assertEqual(self.post("/s?c=ABCD2345", {"seq": 1}), 400, "sans cid")
        self.assertEqual(self.post("/s?c=ABCD2345", ok), 200)
        self.pad.feed({"state": {"mode": "car", "kmh": 42}})
        self.assertEqual(self.post_json("/s?c=ABCD2345", {**ok, "seq": 2})["state"]["kmh"], 42)
        self.assertEqual(self.sent[-1]["mx"], 1)
        self.assertEqual(self.post("/s?c=ABCD2345", {**ok, "cid": "phone-2", "seq": 1}), 200)
        self.assertEqual(self.post("/s?c=ABCD2345", {**ok, "seq": 3}), 409, "ancien téléphone remplacé")
        big = {"cid": "phone-2", "seq": 9, "pad": "x" * 5000}
        self.assertEqual(self.post("/s?c=ABCD2345", big), 403, "corps trop gros")


if __name__ == "__main__":
    unittest.main()
