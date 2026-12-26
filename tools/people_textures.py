"""Prépare les textures des personnages (à lancer après `people_mesh.py`).

Pour chaque personnage : réunit ses textures Rocketbox dans un atlas de 1536 × 1024 (× `scale`),
calcule les mipmaps et compresse pour la carte graphique (KTX2) :
- `<id>_color.ktx2`  : couleur et transparence des cheveux (BC7) ;
- `<id>_normal.ktx2` : relief (BC5) ;
- `<id>_surface.ktx2`: R = peau, V = rugosité, B = métal (BC7, demi-taille).

Usage : python3 -I tools/people_textures.py <clone de microsoft-rocketbox> [id…]
Modules PyPI : pillow, numpy, etcpak, zstandard (dossier en plus : variable PEOPLE_PYLIB).
"""

import json
import os
import struct
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

if os.environ.get("PEOPLE_PYLIB"):
    sys.path.insert(0, os.environ["PEOPLE_PYLIB"])

import etcpak
import numpy as np
import zstandard
from PIL import Image

HERE = Path(__file__).resolve().parent
OUT = HERE.parent / "assets" / "models" / "people"
PARTS = HERE.parent / "target" / "people"
WIDTH, HEIGHT = 1536, 1024

# Formats : numéro Vulkan, modèle de couleur du descripteur KTX2, canaux décrits.
BC7_SRGB = (146, 134, [0], 2)
BC7 = (145, 134, [0], 1)
BC5 = (141, 132, [0, 1], 1)


def find(folder, name):
    """Texture `name` du dossier, malgré les fautes de frappe et suffixes de l'original."""
    name = name.lower().replace("equpiment", "equipment")
    files = {f.stem.lower(): f for f in folder.glob("*.tga")}
    for stem in (name, name + "_acu"):
        if stem in files:
            return Image.open(files[stem])
    return None


def ktx2(path, levels, kind):
    vk, model, channels, transfer = kind
    samples = b"".join(
        struct.pack("<HBBIII", i * 64, 127 if len(channels) == 1 else 63, c, 0, 0, 0xFFFFFFFF)
        for i, c in enumerate(channels)
    )
    block = struct.pack("<IHH", 0, 2, 24 + len(samples)) + bytes(
        [model, 1, transfer, 0, 3, 3, 0, 0, 0 if transfer else 16, 0, 0, 0, 0, 0, 0, 0]
    ) + samples
    dfd = struct.pack("<I", 4 + len(block)) + block
    start = 80 + 24 * len(levels)
    packed = [zstandard.ZstdCompressor(level=19).compress(data) for _, _, data in levels]
    offset, index = start + len(dfd), [None] * len(levels)
    body = b""
    for i in reversed(range(len(levels))):
        index[i] = struct.pack("<QQQ", offset + len(body), len(packed[i]), len(levels[i][2]))
        body += packed[i]
    header = b"\xabKTX 20\xbb\r\n\x1a\n" + struct.pack(
        "<IIIIIIIII", vk, 1, levels[0][0], levels[0][1], 0, 0, 1, len(levels), 2
    ) + struct.pack("<IIIIQQ", start, len(dfd), 0, 0, 0, 0)
    path.write_bytes(header + b"".join(index) + dfd + body)


def mips(image, fix):
    """Niveaux de détail jusqu'à 4 pixels ; `fix(tableau, niveau)` corrige chaque niveau."""
    out, level = [], 0
    w, h = image.size
    while w >= 4 and h >= 4 and w % 4 == 0 and h % 4 == 0:
        small = image if level == 0 else image.resize((w, h), Image.BOX)
        out.append((w, h, np.asarray(small).astype(np.float32)))
        w, h, level = w // 2, h // 2, level + 1
    return [(w, h, np.clip(fix(a, i), 0, 255).astype(np.uint8)) for i, (w, h, a) in enumerate(out)]


def bc7(levels):
    params = etcpak.BC7CompressBlockParams()
    return [(w, h, etcpak.compress_bc7(a.tobytes(), w, h, params)) for w, h, a in levels]


def renormal(a, _):
    n = a[..., :3] / 127.5 - 1
    n /= np.linalg.norm(n, axis=-1, keepdims=True).clip(1e-3)
    out = a.copy()
    out[..., :3] = n * 127.5 + 127.5
    return out


def chroma(rgb):
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    total = (r + g + b).clip(24)
    return np.stack([r / total, g / total], axis=-1)


def tinted(rgb, skin, tint):
    """Reteint le tissu sombre d'un costume : garde les ombres, le blanc de la chemise et la peau."""
    grey = rgb.mean(axis=-1, keepdims=True) / 255
    cloth = np.clip((0.42 - grey) / 0.10, 0, 1) * (1 - skin[..., None])
    lit = np.clip(grey * 3.2 + 0.10, 0, 1.15)
    return rgb * (1 - cloth) + np.array(tint) * 255 * lit * cloth


def erase(image, zones):
    """Efface un marquage (« S.W.A.T. », drapeau) : copie par-dessus le tissu juste à côté.

    Zone : [x, y, largeur, hauteur, décalage x, décalage y de la copie], en fractions de texture."""
    w, h = image.size
    for x, y, zw, zh, dx, dy in zones:
        box = [round(v) for v in ((x + dx) * w, (y + dy) * h, (x + dx + zw) * w, (y + dy + zh) * h)]
        image.paste(image.crop(box), (round(x * w), round(y * h)))
    return image


def make(job):
    clone, who, parts = job
    scale = who.get("scale", 1)
    size = (WIDTH * scale, HEIGHT * scale)
    color = Image.new("RGBA", size, (90, 80, 75, 255))
    normal = Image.new("RGBA", size, (128, 128, 255, 255))
    surface = Image.new("RGBA", size, (0, 215, 0, 255))
    folder = lambda p: Path(clone) / "Assets/Avatars" / p["from"] / "Textures"

    head = next(p for p in parts if p["part"] == "head")
    face = np.asarray(find(folder(head), head["material"] + "_color").convert("RGB").resize((256, 256))).astype(np.float32)
    lum = face.mean(axis=-1)
    middle = face[(lum > np.percentile(lum, 45)) & (lum < np.percentile(lum, 92))]
    skin_ref = np.median(chroma(middle), axis=0)
    skin_lum = np.median(middle.mean(axis=-1))

    for p in parts:
        x, y, w, h = p["slot"]
        box = (round(x * size[0]), round(y * size[1]))
        dim = (round(w * size[0]), round(h * size[1]))
        c = find(folder(p), p["material"] + "_color")
        if c is None:
            raise SystemExit(f"{who['id']} : texture {p['material']} introuvable")
        zones = who.get("erase", []) if p["part"] == "body" else []
        c = erase(c, zones)
        hairy = p["part"] == "opacity"
        c = c.convert("RGBA").resize(dim, Image.LANCZOS)
        rgba = np.asarray(c).astype(np.float32).copy()
        if not hairy:
            rgba[..., 3] = 255
        n = find(folder(p), p["material"] + "_normal")
        s = find(folder(p), p["material"] + "_specular")
        shine = np.asarray(s.convert("L").resize(dim, Image.LANCZOS)).astype(np.float32) if s else np.full(dim[::-1], 10.0, np.float32)
        rough = np.clip(0.86 - shine / 255 * 2.0, 0.42, 0.95)
        skin = np.zeros(dim[::-1], np.float32)
        if p["part"] in ("body", "head"):
            far = np.linalg.norm(chroma(rgba[..., :3]) - skin_ref, axis=-1)
            level = rgba[..., :3].mean(axis=-1)
            loose = 1.6 if p["part"] == "head" else 1.0
            skin = np.clip((0.034 * loose - far) / 0.012, 0, 1) * np.clip((level - skin_lum * 0.45) / (skin_lum * 0.15), 0, 1)
            rough = rough * (1 - skin) + np.clip(rough - 0.22, 0.40, 0.62) * skin
        if hairy:
            rough = np.full_like(rough, 0.55)
        if p["part"] == "body" and "tint" in who:
            rgba[..., :3] = tinted(rgba[..., :3], skin, who["tint"])
        color.paste(Image.fromarray(np.clip(rgba, 0, 255).astype(np.uint8)), box)
        if n:
            normal.paste(erase(n, zones).convert("RGB").resize(dim, Image.LANCZOS).convert("RGBA"), box)
        full = np.full_like(rough, 255.0)
        surface.paste(Image.fromarray(np.stack([skin * 255, rough * 255, 0 * rough, full], axis=-1).astype(np.uint8)), box)

    def cover(a, level):
        # Les cheveux fins disparaissent au loin si la transparence n'est pas renforcée.
        a = a.copy()
        a[..., 3] = a[..., 3] * (1 + 0.22 * level)
        return a

    base = OUT / who["id"]
    ktx2(Path(f"{base}_color.ktx2"), bc7(mips(color, cover)), BC7_SRGB)
    levels = [(w, h, etcpak.compress_bc5(a.tobytes(), w, h)) for w, h, a in mips(normal, renormal)]
    ktx2(Path(f"{base}_normal.ktx2"), levels, BC5)
    half = surface.resize((size[0] // 2, size[1] // 2), Image.BOX)
    ktx2(Path(f"{base}_surface.ktx2"), bc7(mips(half, lambda a, _: a)), BC7)
    preview = Image.new("RGB", (WIDTH // 2 * 3, HEIGHT // 2))
    for i, im in enumerate((color, normal, surface)):
        preview.paste(im.convert("RGB").resize((WIDTH // 2, HEIGHT // 2)), (i * WIDTH // 2, 0))
    preview.save(PARTS / f"{who['id']}.png")
    total = sum(Path(f"{base}_{k}.ktx2").stat().st_size for k in ("color", "normal", "surface"))
    return f"OK {who['id']} {total / 1e6:.1f} Mo"


def main():
    clone, only = sys.argv[1], set(sys.argv[2:])
    cast = json.loads((HERE / "people_cast.json").read_text())
    jobs = [
        (clone, who, json.loads((PARTS / f"{who['id']}.json").read_text()))
        for who in cast if not only or who["id"] in only
    ]
    with ProcessPoolExecutor(max_workers=3) as pool:
        for line in pool.map(make, jobs):
            print(line, flush=True)


if __name__ == "__main__":
    main()
