"""Tests de la logique pure de phone_pad.py : python3 -m unittest tools/test_phone_pad.py"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from phone_pad import diff, parse_snapshot, stick_keys  # noqa: E402


class StickTest(unittest.TestCase):
    def test_dead_zone(self):
        self.assertEqual(stick_keys(0.1, -0.1), set())

    def test_axes(self):
        self.assertEqual(stick_keys(0, -1), {"W"})
        self.assertEqual(stick_keys(0, 1), {"S"})
        self.assertEqual(stick_keys(1, 0), {"D"})
        self.assertEqual(stick_keys(-1, 0), {"A"})

    def test_diagonals(self):
        self.assertEqual(stick_keys(0.7, -0.7), {"W", "D"})
        self.assertEqual(stick_keys(-0.7, 0.7), {"S", "A"})

    def test_almost_straight_is_not_diagonal(self):
        self.assertEqual(stick_keys(0.2, -0.95), {"W"})


class SnapshotTest(unittest.TestCase):
    def test_diff(self):
        self.assertEqual(diff({"W", "E"}, {"W", "SPACE"}), (["E"], ["SPACE"]))

    def test_whitelist_and_clamp(self):
        keys, dx, dy = parse_snapshot(b'{"keys":["E","KEY_DELETE",3],"sx":0,"sy":-1,"dx":9999,"dy":-4}')
        self.assertEqual(keys, {"E", "W"})
        self.assertEqual((dx, dy), (500, -4))

    def test_invalid_json(self):
        with self.assertRaises(ValueError):
            parse_snapshot(b"pas du json")


if __name__ == "__main__":
    unittest.main()
