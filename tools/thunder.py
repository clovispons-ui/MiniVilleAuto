#!/usr/bin/env python3
"""Fabrique `assets/sounds/thunder.ogg` : un coup de tonnerre calculé, sans enregistrement.

Usage : python3 tools/thunder.py        (demande numpy et ffmpeg)

Un craquement sec, puis plusieurs roulements de plus en plus sourds. La graine est fixe : le même
fichier à chaque fois.
"""

import subprocess
from pathlib import Path

import numpy as np

RATE = 22_050
SECS = 7.5
OUT = Path(__file__).resolve().parent.parent / "assets/sounds/thunder.ogg"
# Roulements : début (s), montée (s), extinction (s), force, fréquence de coupure (Hz).
ROLLS = [
    (0.00, 0.004, 0.10, 0.80, 5200.0),
    (0.05, 0.03, 0.55, 1.00, 900.0),
    (0.55, 0.12, 0.90, 0.75, 340.0),
    (1.35, 0.20, 1.10, 0.62, 230.0),
    (2.40, 0.30, 1.40, 0.42, 160.0),
    (3.70, 0.40, 1.60, 0.24, 120.0),
]


def low_pass(noise, cutoff):
    """Bruit filtré par transformée de Fourier : pente douce au-dessus de `cutoff`."""
    spectrum = np.fft.rfft(noise)
    freq = np.fft.rfftfreq(noise.size, 1 / RATE)
    # Les graves sous 28 Hz ne feraient que saturer un haut-parleur.
    spectrum *= 1 / (1 + (freq / cutoff) ** 3) * (freq / (freq + 28.0)) ** 2
    out = np.fft.irfft(spectrum, noise.size)
    return out / np.abs(out).max()


def main():
    rng = np.random.default_rng(20261229)
    t = np.arange(int(RATE * SECS)) / RATE
    sound = np.zeros_like(t)
    for start, rise, fade, force, cutoff in ROLLS:
        age = np.maximum(t - start, 0.0)
        shape = (1 - np.exp(-age / rise)) * np.exp(-age / fade)
        # Un roulement n'est pas régulier : sa force ondule.
        wobble = 0.65 + 0.35 * low_pass(rng.normal(size=t.size), 5.0)
        sound += force * shape * wobble * low_pass(rng.normal(size=t.size), cutoff)
    sound = np.tanh(1.6 * sound / np.abs(sound).max())
    sound *= np.minimum(1.0, (SECS - t) / 0.8)
    pcm = (sound / np.abs(sound).max() * 0.92 * 32767).astype("<i2").tobytes()
    raw = ["-f", "s16le", "-ar", str(RATE), "-ac", "1", "-i", "-"]
    subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", *raw, "-map_metadata", "-1", "-c:a", "libvorbis", "-q:a", "3", str(OUT)],
        input=pcm,
        check=True,
    )
    print(f"{OUT.name} : {OUT.stat().st_size // 1024} Ko, {SECS} s")


if __name__ == "__main__":
    main()
