#!/usr/bin/env python3
"""Fabrique les sons calculés du jeu, sans enregistrement : tonnerre, plongeon, brassée, et la valse
de guitare des musiciens de rue (écrite pour le jeu).

Usage : python3 tools/noises.py        (demande numpy et ffmpeg)

Du bruit filtré et mis en forme ; des cordes pincées (Karplus-Strong) pour la guitare. Les graines sont fixes : les mêmes fichiers à chaque fois.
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
# Valse, 16 mesures à trois temps. Par mesure : la basse, trois notes d'accord (numéros MIDI : 69 =
# la du diapason), et le chant : (temps de départ, note).
BEAT = 0.44
AM, DM, E7 = (45, (57, 60, 64)), (50, (57, 62, 65)), (40, (56, 59, 62))
F, C, G = (41, (57, 60, 65)), (48, (55, 60, 64)), (43, (55, 59, 62))
WALTZ = [
    (AM, [(0, 76), (2, 74)]),
    (AM, [(0, 72), (1, 74), (2, 76)]),
    (DM, [(0, 77), (2, 76)]),
    (DM, [(0, 74)]),
    (E7, [(0, 71), (1, 74), (2, 76)]),
    (E7, [(0, 80), (2, 76)]),
    (AM, [(0, 81), (1.5, 79), (2, 76)]),
    (AM, [(0, 72)]),
    (F, [(0, 77), (1, 81), (2, 77)]),
    (C, [(0, 79), (2, 76)]),
    (G, [(0, 74), (1, 79), (2, 74)]),
    (C, [(0, 76)]),
    (DM, [(0, 77), (1, 76), (2, 74)]),
    (AM, [(0, 76), (1, 72), (2, 69)]),
    (E7, [(0, 71), (1.5, 72), (2, 71)]),
    (AM, [(0, 69)]),
]


def low_pass(noise, cutoff):
    """Bruit filtré par transformée de Fourier : pente douce au-dessus de `cutoff`."""
    spectrum = np.fft.rfft(noise)
    freq = np.fft.rfftfreq(noise.size, 1 / RATE)
    # Les graves sous 28 Hz ne feraient que saturer un haut-parleur.
    spectrum *= 1 / (1 + (freq / cutoff) ** 3) * (freq / (freq + 28.0)) ** 2
    out = np.fft.irfft(spectrum, noise.size)
    return out / np.abs(out).max()


def pluck(note, secs, bright, rng):
    """Une corde pincée : un bruit bref qui tourne dans une boucle amortie (Karplus-Strong)."""
    period = RATE / (440.0 * 2 ** ((note - 69) / 12)) - 0.5
    n = int(period)
    frac = period - n
    string = rng.uniform(-1, 1, n + 2)
    for _ in range(int(3 * (1 - bright)) + 1):
        string = 0.5 * (string + np.roll(string, 1))
    string -= string.mean()
    out = np.zeros(int(RATE * secs))
    out[: n + 2] = string
    # Les graves tiennent plus longtemps que les aigus.
    loss = 0.996 if note < 55 else 0.9925
    for i in range(n + 2, out.size):
        # Retard fractionnaire : la note est juste.
        a = (1 - frac) * out[i - n] + frac * out[i - n - 1]
        b = (1 - frac) * out[i - n - 1] + frac * out[i - n - 2]
        out[i] = loss * 0.5 * (a + b)
    return out * np.minimum(1.0, np.arange(out.size)[::-1] / (0.05 * RATE))


def guitar(name, seed):
    """La valse, bouclée : la fin des dernières notes sonne sur le début."""
    rng = np.random.default_rng(seed)
    total = int(RATE * BEAT * 3 * len(WALTZ))
    sound = np.zeros(total)

    def add(beat, note, force, secs, bright):
        # Personne ne joue comme une horloge.
        start = int(RATE * (beat * BEAT + rng.uniform(0, 0.012)))
        wave = pluck(note, secs, bright, rng) * force * rng.uniform(0.85, 1.0)
        np.add.at(sound, (start + np.arange(wave.size)) % total, wave)

    for bar, ((bass, chord), tune) in enumerate(WALTZ):
        at = bar * 3
        add(at, bass, 0.85, 1.9, 0.35)
        for k, note in enumerate((*chord, chord[1], chord[2])):
            add(at + 0.5 * (k + 1), note, 0.34, 1.0, 0.5)
        for beat, note in tune:
            add(at + beat, note, 0.80, 1.5, 0.9)
    # La caisse : un peu de rondeur autour de 110 et 220 Hz, moins d'aigus.
    spectrum = np.fft.rfft(sound)
    freq = np.fft.rfftfreq(sound.size, 1 / RATE)
    body = 1 + 0.9 * np.exp(-(((freq - 112) / 30) ** 2)) + 0.7 * np.exp(-(((freq - 225) / 50) ** 2))
    spectrum *= body / (1 + (freq / 4200.0) ** 2) * (freq / (freq + 40.0)) ** 2
    write(name, np.fft.irfft(spectrum, sound.size), 0.8)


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
    write(name, sound, 0.92)


def ding(name):
    """Une balle sur une plaque de tôle : quelques partiels qui ne sont pas harmoniques."""
    t = np.arange(int(RATE * 0.7)) / RATE
    partials = [(1180, 1.0, 0.16), (2310, 0.7, 0.11), (3640, 0.5, 0.07), (5270, 0.35, 0.04)]
    sound = sum(f * np.sin(2 * np.pi * hz * t) * np.exp(-t / fade) for hz, f, fade in partials)
    sound += 0.8 * np.random.default_rng(5).normal(size=t.size) * np.exp(-t / 0.004)
    sound *= np.minimum(1.0, (0.7 - t) / 0.1)
    write(name, sound, 0.8)


def write(name, sound, level):
    pcm = (sound / np.abs(sound).max() * level * 32767).astype("<i2").tobytes()
    out = OUT / f"{name}.ogg"
    raw = ["-f", "s16le", "-ar", str(RATE), "-ac", "1", "-i", "-"]
    subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", *raw, "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:a", "+bitexact", "-c:a", "libvorbis", "-q:a", "3", str(out)],
        input=pcm,
        check=True,
    )
    print(f"{out.name} : {out.stat().st_size // 1024} Ko, {sound.size / RATE:.1f} s")


if __name__ == "__main__":
    make("thunder", THUNDER, 7.5, 5.0, 20261229)
    make("splash", SPLASH, 1.6, 18.0, 20261230)
    make("stroke", STROKE, 0.9, 12.0, 20261231)
    guitar("waltz", 20270101)
    ding("ding")
