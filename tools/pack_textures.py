#!/usr/bin/env python3
"""Prépare les textures du décor (P84) : assets/textures/<nom>.png et <nom>_nrm.png.

Usage : tools/pack_textures.py <dossier des sources>
        tools/pack_textures.py --cinema <dossier des sources>
Les sources sont des textures CC0 en 1K (URL dans assets/CREDITS.md), un dossier par texture.
Avec --cinema : le jeu de la qualité Cinéma, en 2K, écrit dans assets/textures/cinema/ (les
sources Poly Haven en 2K : diff.jpg, nor_gl.jpg, rough.jpg).
<nom>.png      couleur (sRGB), teinte et luminosité réglées ici.
<nom>_nrm.png  valeurs linéaires : R, V = relief (normale, convention OpenGL), B = rugosité,
               A = couleur en gris, centrée sur 128 (variations de la pierre).
Demande Pillow (python3-pil).
"""
import glob
import sys
from pathlib import Path

from PIL import Image, ImageStat

OUT = Path(__file__).resolve().parent.parent / "assets/textures"
# nom : (dossier, saturation, couleur moyenne visée en sRGB ou None, écrire la couleur)
SETS = {
    "asphalt": ("asphalt_pit_lane", 0.18, 106, True),
    "sidewalk": ("ph_concrete_pavement", 0.12, 148, True),
    "ground": ("ph_floor_pattern_02", 0.35, 120, True),
    "grass": ("Grass004", 0.75, 92, True),
    "stone": ("Plaster003", 0.0, 128, False),
}
# Qualité Cinéma (hors plan) : textures scannées en 2K, couleurs moins désaturées.
CINEMA_SETS = {
    "asphalt": ("asphalt_pit_lane", 0.18, 106, True),
    "sidewalk": ("granite_tile_04", 0.35, 150, True),
    "ground": ("cobblestone_floor_08", 0.45, 124, True),
    "stone": ("plaster_grey_04", 0.0, 128, False),
}


def pick(folder, *patterns):
    for p in patterns:
        found = sorted(glob.glob(f"{folder}/{p}"))
        if found:
            return Image.open(found[0])
    raise SystemExit(f"{folder} : aucun fichier parmi {patterns}")


def main():
    cinema = sys.argv[1] == "--cinema"
    src = Path(sys.argv[-1])
    sets, out = (CINEMA_SETS, OUT / "cinema") if cinema else (SETS, OUT)
    out.mkdir(exist_ok=True)
    for name, (folder, sat, mean, colour) in sets.items():
        d = src / folder
        rgb = pick(d, "*_Color.jpg", "diff.jpg").convert("RGB")
        nor = pick(d, "*_NormalGL.jpg", "nor_gl.jpg").convert("RGB")
        rough = pick(d, "*_Roughness.jpg", "rough.jpg").convert("L")
        grey = rgb.convert("L")
        rgb = Image.blend(Image.merge("RGB", [grey] * 3), rgb, sat)
        k = mean / ImageStat.Stat(rgb.convert("L")).mean[0]
        if colour:
            rgb.point(lambda v: min(255, int(v * k + 0.5))).save(out / f"{name}.png", optimize=True)
        g = 128 / ImageStat.Stat(grey).mean[0]
        r, v, _ = nor.split()
        packed = Image.merge("RGBA", [r, v, rough, grey.point(lambda p: min(255, int(p * g + 0.5)))])
        packed.save(out / f"{name}_nrm.png", optimize=True)
        print(name, rgb.size)


if __name__ == "__main__":
    main()
