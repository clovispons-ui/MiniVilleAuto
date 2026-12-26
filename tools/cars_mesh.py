"""Convertit le lot « Generic passenger car pack » (Comrade1280, CC BY 4.0) en voitures du jeu.

Pour chaque voiture de `cars_cast.json` : remise à l'échelle et dans notre repère (avant +Z, gauche
+X, origine au sol), portières avant découpées dans la caisse, vrai plancher et assises à l'avant,
places des feux et des plaques, trois niveaux de détail. Écrit `assets/models/cars/<id>.glb` et
`assets/models/cars/cars.json`. Les textures sont faites par `cars_textures.py`.

Usage (Python avec le module `bpy` de Blender) :
python -I tools/cars_mesh.py <dossier du lot décompressé> [id…]
"""

import json
import struct
import sys
from pathlib import Path

import bpy
import numpy as np

HERE = Path(__file__).resolve().parent
OUT = HERE.parent / "assets" / "models" / "cars"
KINDS = {5121: "u1", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
WIDTHS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
# Atlas (voir `cars_textures.py`) : caisse à gauche, roue en haut à droite, optiques en bas à droite.
TILES = {"body": (0, 0, 2 / 3, 1), "wheel": (2 / 3, 0, 1 / 3, 0.5), "optics": (2 / 3, 0.5, 1 / 3, 0.5)}
# Pastilles unies peintes par `cars_textures.py` dans un coin libre de la case de la roue.
PATCH = {"dark": (0.02, 0.97), "seat": (0.055, 0.97)}
# Part des triangles gardés aux niveaux simple et moyen.
KEEP = (0.16, 0.6)
# Du volant au bassin du conducteur (m) : la pose des mains du jeu est réglée pour ça.
REACH, RISE = 0.36, 0.36
MESHES = ["far", "far_glass", "mid", "mid_glass", "near", "near_glass",
          "door_l", "door_l_glass", "door_r", "door_r_glass", "wheel", "plates"]


def load(folder):
    """Morceaux de la scène : (nom, matériau, matrice, sommets [position, normale, uv], triangles)."""
    g = json.loads((folder / "scene.gltf").read_text())
    data = (folder / "scene.bin").read_bytes()

    def read(i):
        a = g["accessors"][i]
        v = g["bufferViews"][a["bufferView"]]
        n, t = WIDTHS[a["type"]], np.dtype(KINDS[a["componentType"]])
        start, step = v.get("byteOffset", 0) + a.get("byteOffset", 0), v.get("byteStride", t.itemsize * n)
        rows = [np.frombuffer(data, t, n, start + k * step) for k in range(a["count"])]
        return np.array(rows)

    parts = []

    def walk(i, above):
        node = g["nodes"][i]
        m = above @ (np.array(node["matrix"]).reshape(4, 4).T if "matrix" in node else np.eye(4))
        for p in g["meshes"][node["mesh"]]["primitives"] if "mesh" in node else []:
            at = p["attributes"]
            table = np.hstack([read(at[k]).astype(float) for k in ("POSITION", "NORMAL", "TEXCOORD_0")])
            name = g["materials"][p["material"]]["name"].split("_")[0].replace("Wheek", "Wheel").lower()
            parts.append((node["name"], name, m, table, read(p["indices"]).reshape(-1, 3).astype(int)))
        for c in node.get("children", []):
            walk(c, m)

    for r in g["scenes"][0]["nodes"]:
        walk(r, np.eye(4))
    return parts


def soup(table, tris, a, scale, tile):
    """Triangles séparés (n × 3 × 8) dans le repère du jeu, uv placés dans la case de l'atlas."""
    p = (table[:, :3] @ a[:3, :3].T + a[:3, 3]) * scale / 1000
    n = table[:, 3:6] @ a[:3, :3].T
    n /= np.linalg.norm(n, axis=1, keepdims=True).clip(1e-9)
    uv = table[:, 6:8].clip(0, 1)
    if tile:
        x, y, w, h = TILES[tile]
        uv = uv * [w, h] + [x, y]
    out = np.hstack([p[:, [0, 2, 1]] * [1, 1, -1], n[:, [0, 2, 1]] * [1, 1, -1], uv])
    return out[tris]


def pieces(t):
    """Numéro de pièce d'un seul tenant pour chaque triangle."""
    _, w = np.unique(np.round(t[:, :, :3].reshape(-1, 3), 4), axis=0, return_inverse=True)
    w = w.reshape(-1, 3)
    up = np.arange(w.max() + 1)

    def top(i):
        while up[i] != i:
            up[i] = up[up[i]]
            i = up[i]
        return i

    for a, b, c in w:
        up[top(b)] = top(a)
        up[top(c)] = top(a)
    return np.array([top(i) for i in w[:, 0]])


def cut(t, normal, offset):
    """Coupe des triangles par le plan `normal · p = offset` : (devant, derrière)."""
    side = t[:, :, :3] @ np.asarray(normal, float) - offset
    keep = ([t[(side >= -1e-6).all(1)]], [t[(side <= 1e-6).all(1) & (side < -1e-6).any(1)]])
    for tri, s in zip(t[(side > 1e-6).any(1) & (side < -1e-6).any(1)], side[(side > 1e-6).any(1) & (side < -1e-6).any(1)]):
        for sign, bag in ((1, keep[0]), (-1, keep[1])):
            poly = []
            for i in range(3):
                a, b, sa, sb = tri[i], tri[(i + 1) % 3], s[i] * sign, s[(i + 1) % 3] * sign
                if sa >= 0:
                    poly.append(a)
                if sa * sb < 0:
                    poly.append(a + (b - a) * sa / (sa - sb))
            if len(poly) >= 3:
                bag.append(np.array([[poly[0], poly[i], poly[i + 1]] for i in range(1, len(poly) - 1)]))
    return [np.concatenate(k) if k else np.zeros((0, 3, 8)) for k in keep]


def carve(t, outline):
    """Sépare ce qui est dans le contour convexe `outline` [(z, y)…], vu de côté."""
    mid = np.mean(outline, axis=0)
    rest = []
    for a, b in zip(outline, outline[1:] + outline[:1]):
        n = np.array([0, -(b[0] - a[0]), b[1] - a[1]], float)
        d = n[1] * a[1] + n[2] * a[0]
        if n[1] * mid[1] + n[2] * mid[0] < d:
            n, d = -n, -d
        t, out = cut(t, n, d)
        rest.append(out)
    return t, np.concatenate(rest)


def patch_uv(name):
    x, y, w, h = TILES["wheel"]
    return [x + PATCH[name][0] * w, y + PATCH[name][1] * h]


def box(lo, hi, name, inward=False, skip=()):
    """Boîte unie ; `inward` : vue de l'intérieur ; `skip` : faces absentes, par exemple "+x"."""
    out = []
    for axis in range(3):
        for sign in (1, -1):
            if ("+" if sign > 0 else "-") + "xyz"[axis] in skip:
                continue
            u, v = (axis + 1) % 3, (axis + 2) % 3
            quad = []
            for du, dv in ((0, 0), (1, 0), (1, 1), (0, 1)):
                p = [0.0] * 3
                p[axis] = (hi if sign > 0 else lo)[axis]
                p[u], p[v] = (hi if du else lo)[u], (hi if dv else lo)[v]
                n = [0.0] * 3
                n[axis] = float(-sign if inward else sign)
                quad.append(p + n + patch_uv(name))
            order = [(0, 1, 2), (0, 2, 3)] if (sign > 0) != inward else [(0, 2, 1), (0, 3, 2)]
            out += [[quad[i] for i in o] for o in order]
    return np.array(out)


def lining(t, side):
    """Garniture : l'envers de la tôle d'une portière, sombre, un centimètre en dedans."""
    inner = t[:, ::-1].copy()
    inner[:, :, 0] -= side * 0.012
    inner[:, :, 3:6] *= -1
    inner[:, :, 6:8] = patch_uv("dark")
    return inner


def simplify(t, keep):
    """Réduit le nombre de triangles (Blender), puis recalcule des normales lisses par morceaux."""
    pos, inv = np.unique(np.round(t[:, :, :3].reshape(-1, 3), 5), axis=0, return_inverse=True)
    tris = inv.reshape(-1, 3)
    solid = (tris[:, 0] != tris[:, 1]) & (tris[:, 1] != tris[:, 2]) & (tris[:, 0] != tris[:, 2])
    t, tris = t[solid], tris[solid]
    me = bpy.data.meshes.new("m")
    me.from_pydata(pos.tolist(), [], tris.tolist())
    me.uv_layers.new().data.foreach_set("uv", t[:, :, 6:8].reshape(-1))
    ob = bpy.data.objects.new("m", me)
    bpy.context.scene.collection.objects.link(ob)
    mod = ob.modifiers.new("d", "DECIMATE")
    mod.ratio, mod.use_collapse_triangulate = keep, True
    low = ob.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
    low.calc_loop_triangles()
    p = np.array([v.co[:] for v in low.vertices])
    uv = np.array([d.uv[:] for d in low.uv_layers[0].data])
    corner = np.array([lt.loops[:] for lt in low.loop_triangles])
    vert = np.array([lt.vertices[:] for lt in low.loop_triangles])
    bpy.data.objects.remove(ob)
    face = np.cross(p[vert[:, 1]] - p[vert[:, 0]], p[vert[:, 2]] - p[vert[:, 0]])
    unit = face / np.linalg.norm(face, axis=1, keepdims=True).clip(1e-12)
    around = [[] for _ in p]
    for f, tri in enumerate(vert):
        for v in tri:
            around[v].append(f)
    out = np.zeros((len(vert), 3, 8))
    for f, tri in enumerate(vert):
        for k, v in enumerate(tri):
            near = [g for g in around[v] if unit[g] @ unit[f] > 0.75]
            n = face[near].sum(axis=0)
            out[f, k] = [*p[v], *(n / max(np.linalg.norm(n), 1e-12)), *uv[corner[f, k]]]
    return out


def ray(t, origin, axis, sign):
    """Coordonnée du premier triangle touché depuis `origin` le long de ±`axis`, ou None."""
    u, v = (axis + 1) % 3, (axis + 2) % 3
    p = t[:, :, :3]
    a, b, c = (p[:, i][:, [u, v]] - [origin[u], origin[v]] for i in range(3))
    cross = lambda s, r: s[:, 0] * r[:, 1] - s[:, 1] * r[:, 0]
    w = np.stack([cross(b, c), cross(c, a), cross(a, b)], axis=1)
    area = w.sum(axis=1)
    hit = (np.abs(area) > 1e-9) & ((w >= 0).all(1) | (w <= 0).all(1))
    at = (w[hit] * p[hit][:, :, axis]).sum(1) / area[hit]
    at = at[(at - origin[axis]) * sign > 0]
    return None if len(at) == 0 else float(at.min() if sign > 0 else at.max())


def plate(shell, x, y, end):
    """Plaque de 52 × 11 cm posée sur la caisse, à l'avant (`end` = 1) ou à l'arrière."""
    zs = []
    for dy in (-0.05, 0.05):
        hits = [ray(shell, [x + dx, y + dy, 9.0 * end], 2, -end) for dx in (-0.22, 0.0, 0.22)]
        zs.append(max(h * end for h in hits if h is not None) * end + 0.012 * end)
    dy, dz = 0.055, (zs[1] - zs[0]) * 0.55
    mid = sum(zs) / 2
    n = np.array([0, -dz * end, dy * end]) * 1.0
    n = n / np.linalg.norm(n) * (1 if n[2] * end > 0 else -1)
    corner = lambda sx, sy, u, v: [x + sx * 0.26 * end, y + sy * dy, mid + sy * dz, *n, u, v]
    q = [corner(-1, -1, 0, 1), corner(1, -1, 1, 1), corner(1, 1, 1, 0), corner(-1, 1, 0, 0)]
    return np.array([[q[0], q[1], q[2]], [q[0], q[2], q[3]]])


def lamps(t, image):
    """Centre de chaque feu, [gauche, droite], d'après la couleur de la texture des optiques."""
    h, w = image.shape[:2]
    x, y, tw, th = TILES["optics"]
    uv = (t[:, :, 6:8].mean(axis=1) - [x, y]) / [tw, th]
    rgb = np.zeros((len(t), 3))
    for k in range(3):
        some = (t[:, :, 6:8].mean(axis=1) * 0.5 + t[:, k, 6:8] * 0.5 - [x, y]) / [tw, th]
        px = (some.clip(0, 0.999) * [w, h]).astype(int)
        rgb += image[px[:, 1], px[:, 0]] / 3
    del uv
    p = t[:, :, :3]
    area = np.linalg.norm(np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0]), axis=1)
    mid = p.mean(axis=1)
    r, g, b = rgb.T
    red, amber = (r > 2.2 * g) & (r > 0.12), (r > 1.6 * b) & (g > 0.3 * r) & (r > 0.25)
    amber &= ~red | (g > 0.35 * r)
    red &= ~amber
    white = ~red & ~amber & (rgb.mean(axis=1) > 0.2)
    front = mid[:, 2] > 0

    def pair(mask, spare):
        out = []
        for s in (1, -1):
            m = mask & (mid[:, 0] * s > 0)
            if front[m].any():  # phares : la paire du haut, pas les antibrouillards
                m &= mid[:, 1] > mid[m][:, 1].max() - 0.22
            out.append(None if area[m].sum() < 1e-5 else (mid[m] * area[m, None]).sum(0) / area[m].sum())
        if out[0] is None or out[1] is None:
            return spare
        x, y, z = (out[0] * [1, 1, 1] + out[1] * [-1, 1, 1]) / 2
        return [[x, y, z], [-x, y, z]]

    head = pair(front, None)
    tail = pair(~front, None)
    spot = {"head": pair(front & white, head), "tail": pair(~front & red, tail)}
    spot["brake"] = spot["tail"]
    spot["reverse"] = pair(~front & white, tail)
    spot["ind_front"] = pair(front & amber, head)
    spot["ind_rear"] = pair(~front & amber, tail)
    return spot


def write_glb(path, meshes):
    blob, views, accessors, out = b"", [], [], []

    def add(data, kind, component, target, **more):
        nonlocal blob
        raw = data.tobytes()
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(raw), "target": target})
        accessors.append({"bufferView": len(views) - 1, "componentType": component, "count": len(data), "type": kind, **more})
        blob += raw + b"\0" * (-len(raw) % 4)
        return len(accessors) - 1

    for name in MESHES:
        rows = np.round(meshes[name].reshape(-1, 8), 6)
        table, index = np.unique(rows, axis=0, return_inverse=True)
        assert 0 < len(table) < 65536, name
        pos = table[:, :3].astype("<f4")
        attributes = {
            "POSITION": add(pos, "VEC3", 5126, 34962, min=pos.min(0).tolist(), max=pos.max(0).tolist()),
            "NORMAL": add(table[:, 3:6].astype("<f4"), "VEC3", 5126, 34962),
            "TEXCOORD_0": add(table[:, 6:8].astype("<f4"), "VEC2", 5126, 34962),
        }
        tris = add(index.reshape(-1).astype("<u2"), "SCALAR", 5123, 34963)
        out.append({"name": name, "primitives": [{"attributes": attributes, "indices": tris}]})
    doc = {
        "asset": {"version": "2.0", "generator": "MiniVilleAuto tools/cars_mesh.py",
                  "copyright": "Comrade1280, CC BY 4.0, modifié"},
        "scene": 0, "scenes": [{"nodes": list(range(len(out)))}],
        "nodes": [{"name": m["name"], "mesh": i} for i, m in enumerate(out)],
        "meshes": out, "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": len(blob)}],
    }
    text = json.dumps(doc, separators=(",", ":"), ensure_ascii=False).encode()
    text += b" " * (-len(text) % 4)
    path.write_bytes(
        struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(blob))
        + struct.pack("<I4s", len(text), b"JSON") + text
        + struct.pack("<I4s", len(blob), b"BIN\0") + blob
    )


def convert(who, parts, optics_image):
    bodies = [p for p in parts if p[1] == "body" and not p[0].startswith("Wheel")]
    centre = lambda p: p[2][:3, 3]
    mine = next(p for p in bodies if p[0].lower().startswith(who["from"].lower()))
    owner = lambda p: min(bodies, key=lambda b: np.linalg.norm(centre(b) - centre(p)))
    group = [p for p in parts if p[1] != "cylinder001" and "Cylinder" not in p[0] and owner(p) is mine]
    frame = mine[2].copy()
    if who.get("frame") == "wheel":  # caisse enregistrée de travers : le repère est celui des roues
        frame[:3, :3] = next(p for p in group if p[1] == "wheel")[2][:3, :3]
    back = np.linalg.inv(frame)
    half_turn = np.diag([-1.0, -1.0, 1.0, 1.0]) if who.get("turn") else np.eye(4)
    get = lambda p, tile: soup(p[3], p[4], half_turn @ back @ p[2], who["scale"], tile)
    hub = lambda p: ((half_turn @ back @ p[2])[:3, 3] * who["scale"] / 1000)[[0, 2, 1]] * [1, 1, -1]

    shell = get(mine, "body")
    glass = get(next(p for p in group if p[1] == "glass"), None)
    optics = get(next(p for p in group if p[1] == "optics"), "optics")
    wheels = {}
    for p in group:
        if p[0].startswith("Wheel"):
            wheels.setdefault(p[0].rsplit("_", 2)[0] + str(hub(p).round(2)), []).append(p)
    wheels = [(hub(w[0]), np.concatenate([get(p, "wheel" if p[1] == "wheel" else "body") for p in w])) for w in wheels.values()]
    assert len(wheels) == 4, (who["id"], len(wheels))

    # Recentrage : milieu de la caisse, sans les rétroviseurs.
    label = pieces(shell)
    main = shell[label == np.bincount(label).argmax()]
    lo, hi = main[:, :, :3].min((0, 1)), main[:, :, :3].max((0, 1))
    every = shell[:, :, :3].reshape(-1, 3)
    move = np.array([-(lo[0] + hi[0]) / 2, 0, -(every[:, 2].min() + every[:, 2].max()) / 2])
    for t in (shell, glass, optics):
        t[:, :, :3] += move
    half = (hi[0] - lo[0]) / 2
    wheels = [(c + move, np.concatenate([t[:, :, :3] - c, t[:, :, 3:]], axis=2)) for c, t in wheels]
    wheels.sort(key=lambda w: (w[0][2] < 0, w[0][0] < 0))  # AvG, AvD, ArG, ArD
    radius = [np.abs(t[:, :, 1]).max() for _, t in wheels]
    ground = min(c[1] - r for (c, _), r in zip(wheels, radius))

    # Volant (60 triangles) et dossiers avant (18 triangles), les mêmes sur toutes les voitures.
    count = {c: int((label == c).sum()) for c in np.unique(label)}
    mid = {c: shell[label == c][:, :, :3].reshape(-1, 3) for c in count}
    steer = next(c for c in count if count[c] == 60 and mid[c][:, 0].min() > 0)
    steer_at = (mid[steer].min(0) + mid[steer].max(0)) / 2
    backs = [c for c in count if count[c] == 18 and np.ptp(mid[c][:, 0]) < 0.85 * who["scale"] and mid[c][:, 1].min() > 0.4]
    front = sorted(backs, key=lambda c: abs(mid[c][:, 2].mean() - steer_at[2]))[:2]
    assert len(front) == 2, who["id"]
    seat_x = abs(mid[front[0]][:, 0].mean())
    hip = np.array([steer_at[0], steer_at[1] - RISE, steer_at[2] - REACH])
    # Les dossiers avancent derrière le conducteur ; dessous, assises et plancher.
    full = shell.copy()
    ahead = hip[2] - 0.14 - max(mid[c][:, 2].max() for c in front)
    base = who["scale"] * 0.24
    seats = []
    for c in front:
        shell[label == c, :, 2] += ahead
        b = mid[c].copy() + [0, 0, ahead]
        x0, x1 = b[:, 0].min() + 0.03, b[:, 0].max() - 0.03
        z1 = b[:, 2].max()
        seats.append(box([x0, base, z1 - 0.04], [x1, hip[1] - 0.10, z1 + 0.50], "seat"))
        seats.append(box([x0, base, z1 - 0.14], [x1, b[:, 1].min() + 0.04, z1], "seat"))
    del seat_x

    # Le faux plancher de l'original, à hauteur des vitres, s'ouvre au-dessus des places avant.
    z0, z1 = hip[2] - 0.30, steer_at[2] + 0.06
    q = shell[:, :, :3]
    face = np.cross(q[:, 1] - q[:, 0], q[:, 2] - q[:, 0])
    flat = face[:, 1] > 0.8 * np.linalg.norm(face, axis=1)
    top = max(q[label == c][:, :, 1].min() for c in front) + 0.24
    inside = flat & (label == np.bincount(label).argmax()) & (np.abs(q.mean(1)[:, 0]) < 0.86 * half) \
        & (q[:, :, 1].max(1) < top) & (q[:, :, 1].min(1) > hip[1] - 0.05) \
        & (q[:, :, 2].min(1) < z1) & (q[:, :, 2].max(1) > z0)
    slab = shell[inside]
    level = float(np.median(slab[:, :, 1])) if len(slab) else hip[1] + 0.3
    keep_a, rest = cut(slab, [0, 0, 1], z1)
    _, keep_b = cut(rest, [0, 0, 1], z0)
    shell, label = np.concatenate([shell[~inside], keep_a, keep_b]), np.concatenate([label[~inside], np.full(len(keep_a) + len(keep_b), -1)])

    # Portières avant.
    outline = [(z * who["scale"] + move[2], y * who["scale"]) for z, y in who["door"]]
    zs = [z for z, _ in outline]
    well = box([-half + 0.07, base, min(z0, min(zs))], [half - 0.07, level, max(z1, max(zs))], "dark", inward=True, skip=("+y", "+x", "-x"))
    door, glazed, hinge = {}, {}, {}
    for side, name in ((1, "door_l"), (-1, "door_r")):
        pick = np.zeros(len(shell), bool)
        for c in np.unique(label):
            m = label == c
            b = shell[m][:, :, :3].reshape(-1, 3)
            z, y = b[:, 2].mean(), b[:, 1].mean()
            small = np.ptp(b, axis=0).max() < 0.42 and b[:, 0].min() * side > 0.7 * half if side > 0 else np.ptp(b, axis=0).max() < 0.42 and b[:, 0].max() < -0.7 * half
            zs = [o[0] for o in outline]
            if small and min(zs) < z < max(zs) + 0.06 and y > 0.3:
                pick |= m  # rétroviseur, poignée
        whole, others, olabel = shell[pick], shell[~pick], label[~pick]
        # la tôle du flanc : tout ce qui est assez loin de l'axe (le pavillon rentre vers le haut)
        reach = lambda t: half * np.interp(t[:, :, 1].mean(1), [level, outline_top(outline)], [0.80, 0.58])
        outer = (others[:, :, 0].min(1) if side > 0 else -others[:, :, 0].max(1)) > reach(others)
        leaf, frame_rest = carve(others[outer], outline)
        shell = np.concatenate([others[~outer], frame_rest])
        label = np.concatenate([olabel[~outer], np.full(len(frame_rest), -1)])
        # une découpe garde la place des poignées déjà prises
        door[name] = np.concatenate([leaf, lining(leaf, side), whole])
        near = glass[:, :, 0].min(1) * 1.0 if side > 0 else -glass[:, :, 0].max(1)
        pane = near > reach(glass) * 0.92
        g, g_rest = carve(glass[pane], outline)
        glass = np.concatenate([glass[~pane], g_rest])
        glazed[name] = g if len(g) else glass[:1]
        edge = max(o[0] for o in outline)
        hinge[name] = [float(side * (np.abs(leaf[:, :, 0]).max() - 0.03)), 0.0, float(edge)]

    # Assemblage : optiques et roues dans le même atlas que la caisse.
    rolled = []
    flip = np.array([-1, 1, -1, -1, 1, -1, 1, 1])
    rim = wheels[0][1]
    for i, (c, _) in enumerate(wheels):
        t = rim * (flip if i % 2 else 1)
        t = t.copy()
        t[:, :, :3] = t[:, :, :3] * radius[i] / radius[0] + c
        rolled.append(t)
    whole_glass = np.concatenate([glass, glazed["door_l"], glazed["door_r"]])
    lump = np.concatenate([full, optics, *rolled])
    meshes = {
        "near": np.concatenate([shell, optics, well, *seats]), "near_glass": glass, "wheel": rim,
        "door_l": door["door_l"], "door_r": door["door_r"],
        "door_l_glass": glazed["door_l"], "door_r_glass": glazed["door_r"],
        "far": simplify(lump, KEEP[0]), "mid": simplify(lump, KEEP[1]),
        "far_glass": simplify(whole_glass, 0.6), "mid_glass": whole_glass,
    }
    x_front, y_front, x_rear, y_rear = who["plates"]
    s = who["scale"]
    meshes["plates"] = np.concatenate([plate(full, x_front * s, y_front * s, 1), plate(full, x_rear * s, y_rear * s, -1)])
    for name, t in meshes.items():
        if name != "wheel":
            t[:, :, 1] -= ground
    write_glb(OUT / f"{who['id']}.glb", meshes)

    roof = ray(full, [hip[0], hip[1] + 0.45, hip[2]], 1, 1)
    every = full[:, :, :3].reshape(-1, 3)
    entry = {
        "id": who["id"],
        "size": [2 * half, every[:, 1].max() - ground, np.ptp(every[:, 2])],
        "wheel_radius": radius[0],
        "wheels": [[*(c - [0, ground, 0]), r / radius[0]] for (c, _), r in zip(wheels, radius)],
        "hip": hip - [0, ground, 0],
        "roof": roof - 0.05 - ground,
        "hood": ray(full, [0, 3.0, wheels[0][0][2]], 1, -1) - ground,
        "hinges": [np.array(hinge["door_l"]), np.array(hinge["door_r"])],
        "lamps": {k: [np.array(p) - [0, ground, 0] for p in v] for k, v in lamps(optics, optics_image).items()},
    }
    print(who["id"], "taille", np.round(entry["size"], 2), "triangles", {k: len(meshes[k]) for k in ("near", "mid", "far", "door_l", "wheel")},
          "plancher", round(level, 2), "retiré", len(slab), "bassin", np.round(entry["hip"], 2), "toit", round(entry["roof"], 2), flush=True)
    return json.loads(json.dumps(entry, default=lambda v: v.tolist() if isinstance(v, np.ndarray) else float(v)))


def outline_top(outline):
    return max(o[1] for o in outline)


def rounded(v):
    if isinstance(v, float):
        return round(v, 4)
    if isinstance(v, list):
        return [rounded(x) for x in v]
    return {k: rounded(x) for k, x in v.items()} if isinstance(v, dict) else v


def main():
    folder, only = Path(sys.argv[1]), set(sys.argv[2:])
    bpy.ops.wm.read_factory_settings(use_empty=True)
    OUT.mkdir(parents=True, exist_ok=True)
    image = bpy.data.images.load(str(folder / "textures" / "Optics_baseColor.jpeg"))
    px = np.zeros(len(image.pixels), np.float32)
    image.pixels.foreach_get(px)
    px = px.reshape(image.size[1], image.size[0], -1)[::-1, :, :3]
    parts = load(folder)
    cast = json.loads((HERE / "cars_cast.json").read_text())
    done = [rounded(convert(who, parts, px)) for who in cast if not only or who["id"] in only]
    if not only:
        (OUT / "cars.json").write_text(json.dumps(done, indent=1) + "\n")


if __name__ == "__main__":
    main()
