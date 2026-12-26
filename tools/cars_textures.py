"""Prépare les textures des voitures importées (à lancer après `cars_mesh.py`).

Une voiture = un atlas de 3072 × 2048 : caisse à gauche, roue et optiques à droite.
- `<id>_color.ktx2`  : couleur (BC7). Là où l'alpha vaut 1, c'est de la peinture : la couleur n'est
  plus que l'ombrage (gris), et le jeu la multiplie par la teinte de chaque voiture ;
- `<id>_surface.ktx2`: V = rugosité, B = métal (BC7, demi-taille).

Usage : python3 -I tools/cars_textures.py <dossier du lot décompressé> [id…]
Modules PyPI : pillow, numpy, etcpak, zstandard (dossier en plus : variable PEOPLE_PYLIB).
"""

import json
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from people_textures import BC7, BC7_SRGB, bc7, ktx2, mips  # noqa: E402  (ajoute PEOPLE_PYLIB)

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

OUT = HERE.parent / "assets" / "models" / "cars"
BODY, SIDE = 2048, 1024
# Pastilles unies (habitacle), en fractions de la case de la roue : voir PATCH dans `cars_mesh.py`.
PATCHES = [((0.0, 0.95, 0.0375, 1.0), (30, 30, 32)), ((0.0375, 0.95, 0.075, 1.0), (52, 50, 50))]
# Rugosité de la peinture et des optiques.
PAINT_ROUGH, LENS_ROUGH = 0.35, 0.12
# Part du métal d'origine gardée : sans carte de reflets, un métal pur serait noir en jeu.
METAL = 0.4


def linear(a):
    a = a.astype(np.float32) / 255
    return np.where(a <= 0.04045, a / 12.92, ((a + 0.055) / 1.055) ** 2.4)


def srgb(a):
    return np.where(a <= 0.0031308, a * 12.92, 1.055 * a.clip(1e-9) ** (1 / 2.4) - 0.055) * 255


def split_paint(color, surface):
    """(ombrage, masque, teinte d'origine) de la peinture : la zone vernie de l'original (rugosité
    0,1), sauf ce qui y est gris clair sur une carrosserie colorée (poignées, lettres)."""
    lin = linear(color)
    glossy = abs(surface[..., 1].astype(int) - 27) < 9
    value = lin.max(axis=-1)
    low, high = np.percentile(value[glossy], [84, 97])
    paint = np.median(lin[glossy & (value >= low) & (value <= high)], axis=0)
    shade = lin.mean(axis=-1) / paint.mean()
    colorful = lambda c: (c.max(axis=-1) - c.min(axis=-1)) / c.max(axis=-1).clip(1e-3)
    odd = (colorful(lin) < 0.4 * colorful(paint)) & (shade > 0.25)
    return shade.clip(0, 1), glossy & ~odd, paint


def images(folder):
    g = json.loads((folder / "scene.gltf").read_text())
    name = lambda t: g["images"][g["textures"][t["index"]]["source"]]["uri"]
    out = {}

    def walk(i, chain):
        n = g["nodes"][i]
        if "mesh" in n:
            for p in g["meshes"][n["mesh"]]["primitives"]:
                q = g["materials"][p["material"]]["pbrMetallicRoughness"]
                if "baseColorTexture" in q:
                    mr = q.get("metallicRoughnessTexture")
                    out[(n["name"], p["material"])] = (name(q["baseColorTexture"]), mr and name(mr), np.array(chain))
        for c in n.get("children", []):
            walk(c, g["nodes"][c].get("matrix", chain))

    for r in g["scenes"][0]["nodes"]:
        walk(r, np.eye(4).reshape(-1).tolist())
    return out


def color_mips(a):
    """Niveaux de détail de la couleur. L'alpha n'est pas une opacité : Pillow, qui réduit une image
    RGBA en pondérant par l'alpha, noircirait tout ce qui n'est pas peint. On le réduit à part."""
    a = a.clip(0, 255).astype(np.uint8)
    rgb = mips(Image.fromarray(a[..., :3]), lambda v, _: v)
    mask = mips(Image.fromarray(a[..., 3]), lambda v, _: v)
    return [(w, h, np.dstack([c, m])) for (w, h, c), (_, _, m) in zip(rgb, mask)]


def make(job):
    folder, who = Path(job[0]), job[1]
    all_images = images(folder)
    at = lambda v: v[2][12:15:2]
    body = next(v for (n, _), v in all_images.items() if n.lower().startswith(who["from"].lower() + " body") and "_Body_" in n)
    # La roue la plus proche de la caisse (toutes celles d'une voiture ont la même texture).
    wheel = min((v for (n, _), v in all_images.items() if n.startswith("Wheel") and "_Body_" not in n),
                key=lambda v: np.linalg.norm(at(v) - at(body)))
    rgb = lambda f, size: np.asarray(Image.open(folder / f).convert("RGB").resize((size, size), Image.LANCZOS if size < 2048 else Image.NEAREST))

    c, s = rgb(body[0], BODY), rgb(body[1], BODY).copy()
    shade, mask, paint = split_paint(c, s)
    grey = np.repeat(srgb(shade)[..., None], 3, axis=-1)
    color = np.zeros((BODY, BODY + SIDE, 4), np.float32)
    color[:, :BODY, :3] = np.where(mask[..., None], grey, c)
    color[:, :BODY, 3] = mask * 255
    surface = np.zeros_like(color)
    surface[..., 3] = 255
    s[mask] = (0, round(PAINT_ROUGH * 255), 0)
    surface[:, :BODY, :3] = s
    color[:SIDE, BODY:, :3], surface[:SIDE, BODY:, :3] = rgb(wheel[0], SIDE), rgb(wheel[1], SIDE)
    color[SIDE:, BODY:, :3] = rgb("textures/Optics_baseColor.jpeg", SIDE)
    surface[SIDE:, BODY:, :3] = (0, round(LENS_ROUGH * 255), 0)
    for (x0, y0, x1, y1), tone in PATCHES:
        spot = (slice(int(y0 * SIDE), int(y1 * SIDE)), slice(BODY + int(x0 * SIDE), BODY + int(x1 * SIDE)))
        color[spot] = (*tone, 0)
        surface[spot] = (0, 220, 0, 255)

    surface[..., 2] *= METAL

    base = OUT / who["id"]
    to = lambda a: Image.fromarray(a.clip(0, 255).astype(np.uint8), "RGBA")
    ktx2(Path(f"{base}_color.ktx2"), bc7(color_mips(color)), BC7_SRGB)
    half = to(surface).resize(((BODY + SIDE) // 2, BODY // 2), Image.BOX)
    ktx2(Path(f"{base}_surface.ktx2"), bc7(mips(half, lambda a, _: a)), BC7)
    parts = HERE.parent / "target" / "cars"
    parts.mkdir(parents=True, exist_ok=True)
    to(color).convert("RGB").resize((1536, 1024)).save(parts / f"{who['id']}.png")
    Image.fromarray((mask * 255).astype(np.uint8)).resize((1024, 1024)).save(parts / f"{who['id']}_mask.png")
    total = sum(Path(f"{base}_{k}.ktx2").stat().st_size for k in ("color", "surface"))
    return f"OK {who['id']} peinture {srgb(paint).round()} {mask.mean():.0%} roue {wheel[0]} {total / 1e6:.1f} Mo"


def main():
    folder, only = sys.argv[1], set(sys.argv[2:])
    cast = json.loads((HERE / "cars_cast.json").read_text())
    with ProcessPoolExecutor(max_workers=3) as pool:
        for line in pool.map(make, [(folder, w) for w in cast if not only or w["id"] in only]):
            print(line, flush=True)


if __name__ == "__main__":
    main()
