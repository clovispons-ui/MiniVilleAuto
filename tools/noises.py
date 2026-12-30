#!/usr/bin/env python3
"""Fabrique les sons calculés du jeu, sans enregistrement : tonnerre, plongeon, brassée.

Usage : python3 tools/noises.py        (demande numpy et ffmpeg)

Du bruit filtré et mis en forme. Les graines sont fixes : les mêmes fichiers à chaque fois.
"""

import subprocess
from pathlib import Path

import numpy as np

RATE = 22_050
OUT = Path(__file__).resolve().parent.parent / "assets/sounds"
# Tonnerre : début (s), montée (s), extinction (s), force, fréquence de coupure (Hz).
THUNDER = [
    (0.00, 0.004, 0.10, 0.80, 5200.0),
    (0.05, 0.03, 0.55, 1.00, 900.0),
    (0.55, 0.12, 0.90, 0.75, 340.0),
    (1.35, 0.20, 1.10, 0.62, 230.0),
    (2.40, 0.30, 1.40, 0.42, 160.0),
    (3.70, 0.40, 1.60, 0.24, 120.0),
]
# Plongeon : le choc, la gerbe, puis l'eau qui retombe. Brassée : un remous.
SPLASH = [
    (0.00, 0.006, 0.09, 1.00, 700.0),
    (0.02, 0.05, 0.28, 0.80, 3800.0),
    (0.30, 0.12, 0.40, 0.34, 5200.0),
]
STROKE = [
    (0.00, 0.10, 0.16, 0.80, 1500.0),
    (0.12, 0.10, 0.20, 0.45, 3400.0),
]


def low_pass(noise, cutoff):
    """Bruit filtré par transformée de Fourier : pente douce au-dessus de `cutoff`."""
    spectrum = np.fft.rfft(noise)
    freq = np.fft.rfftfreq(noise.size, 1 / RATE)
    # Les graves sous 28 Hz ne feraient que saturer un haut-parleur.
    spectrum *= 1 / (1 + (freq / cutoff) ** 3) * (freq / (freq + 28.0)) ** 2
    out = np.fft.irfft(spectrum, noise.size)
    return out / np.abs(out).max()


def make(name, layers, secs, wobble, seed):
    """Additionne les couches et écrit le fichier. `wobble` (Hz) : la force ondule."""
    rng = np.random.default_rng(seed)
    t = np.arange(int(RATE * secs)) / RATE
    sound = np.zeros_like(t)
    for start, rise, fade, force, cutoff in layers:
        age = np.maximum(t - start, 0.0)
        shape = (1 - np.exp(-age / rise)) * np.exp(-age / fade)
        wave = 0.65 + 0.35 * low_pass(rng.normal(size=t.size), wobble)
        sound += force * shape * wave * low_pass(rng.normal(size=t.size), cutoff)
    sound = np.tanh(1.6 * sound / np.abs(sound).max())
    sound *= np.minimum(1.0, (secs - t) / (0.1 * secs))
    pcm = (sound / np.abs(sound).max() * 0.92 * 32767).astype("<i2").tobytes()
    out = OUT / f"{name}.ogg"
    raw = ["-f", "s16le", "-ar", str(RATE), "-ac", "1", "-i", "-"]
    subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", *raw, "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:a", "+bitexact", "-c:a", "libvorbis", "-q:a", "3", str(out)],
        input=pcm,
        check=True,
    )
    print(f"{out.name} : {out.stat().st_size // 1024} Ko, {secs} s")


if __name__ == "__main__":
    make("thunder", THUNDER, 7.5, 5.0, 20261229)
    make("splash", SPLASH, 1.6, 18.0, 20261230)
    make("stroke", STROKE, 0.9, 12.0, 20261231)
