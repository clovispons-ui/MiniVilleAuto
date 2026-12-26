"""Convertit les personnages Microsoft Rocketbox (FBX) en modèles du jeu (glTF binaire).

Le jeu anime ses personnages par le calcul, avec 19 os. Rocketbox en a 80 : ce script regroupe
leurs poids sur les 19 nôtres, referme un peu les doigts, réunit corps, tête et cheveux dans un
seul maillage et note, pour chaque os, comment passer de la pose d'origine (bras écartés) à la
pose de repos du jeu (bras le long du corps).

Usage : <python avec le module bpy> -I tools/people_mesh.py <clone de microsoft-rocketbox>
Les textures sont préparées par `people_textures.py`. Distribution : `people_cast.json`.
"""

import json
import math
import struct
import sys
from pathlib import Path

import bpy
import numpy as np

HERE = Path(__file__).resolve().parent
OUT = HERE.parent / "assets" / "models" / "people"
PARTS = HERE.parent / "target" / "people"

# Os du jeu, dans l'ordre de `player/rig/skeleton.rs`, avec leur os Rocketbox.
JOINTS = [
    "Pelvis", "Spine", "Spine1", "Neck", "Head",
    "L UpperArm", "L Forearm", "L Hand", "R UpperArm", "R Forearm", "R Hand",
    "L Thigh", "L Calf", "L Foot", "L Toe0", "R Thigh", "R Calf", "R Foot", "R Toe0",
]
PARENT = [None, 0, 1, 2, 3, 2, 5, 6, 2, 8, 9, 0, 11, 12, 13, 0, 15, 16, 17]
ALIAS = {"Spine2": 2, "L Clavicle": 2, "R Clavicle": 2}
# Flexion des phalanges (degrés) : main détendue, qui referme aussi sur une poignée.
CURL = [26.0, 38.0, 26.0]
THUMB_CURL = [6.0, 14.0, 16.0]


def unit(v):
    return v / max(np.linalg.norm(v), 1e-9)


def axis_angle(axis, angle):
    x, y, z = unit(axis)
    c, s, t = math.cos(angle), math.sin(angle), 1 - math.cos(angle)
    return np.array([
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ])


def arc(a, b):
    """Plus courte rotation qui amène la direction `a` sur `b`."""
    a, b = unit(a), unit(b)
    axis = np.cross(a, b)
    if np.linalg.norm(axis) < 1e-6:
        return np.eye(3)
    return axis_angle(axis, math.acos(np.clip(a @ b, -1, 1)))


def quat(m):
    """Quaternion (x, y, z, w) d'une matrice de rotation."""
    k = np.array([
        [m[0, 0] - m[1, 1] - m[2, 2], 0, 0, 0],
        [m[1, 0] + m[0, 1], m[1, 1] - m[0, 0] - m[2, 2], 0, 0],
        [m[2, 0] + m[0, 2], m[2, 1] + m[1, 2], m[2, 2] - m[0, 0] - m[1, 1], 0],
        [m[2, 1] - m[1, 2], m[0, 2] - m[2, 0], m[1, 0] - m[0, 1], m.trace()],
    ]) / 3
    values, vectors = np.linalg.eigh(k)
    q = vectors[:, np.argmax(values)]
    return q if q[3] >= 0 else -q


def to_game(v):
    """Blender (Z en haut, regard vers -Y) -> jeu (Y en haut, regard vers +Z)."""
    v = np.asarray(v, dtype=np.float64)
    return np.stack([v[..., 0], v[..., 2], -v[..., 1]], axis=-1)


def load(path):
    """Sommets, triangles, poids par os et position des os d'un FBX, dans le repère du jeu."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=str(path))
    arm = next(o for o in bpy.data.objects if o.type == "ARMATURE")
    obj = next(o for o in bpy.data.objects if o.type == "MESH")
    short = lambda n: n.removeprefix("Bip01").strip()
    heads = {short(b.name): to_game(arm.matrix_world @ b.head_local) for b in arm.data.bones}
    parents = {short(b.name): short(b.parent.name) if b.parent else None for b in arm.data.bones}
    mesh = obj.data
    mesh.calc_tangents(uvmap=mesh.uv_layers[0].name)
    mesh.calc_loop_triangles()
    m = np.array(obj.matrix_world)
    rot = m[:3, :3] / np.cbrt(np.linalg.det(m[:3, :3]))
    nl, nv = len(mesh.loops), len(mesh.vertices)

    def attr(coll, name, n, width, dtype=np.float32):
        out = np.empty(n * width, dtype=dtype)
        coll.foreach_get(name, out)
        return out.reshape(n, width) if width > 1 else out

    co = attr(mesh.vertices, "co", nv, 3) @ m[:3, :3].T + m[:3, 3]
    tris = np.array([t.loops[:] for t in mesh.loop_triangles])
    groups = [short(g.name) for g in obj.vertex_groups]
    weights = np.zeros((nv, len(groups)))
    for v in mesh.vertices:
        for g in v.groups:
            weights[v.index, g.group] = g.weight
    return {
        "heads": heads,
        "parents": parents,
        "groups": groups,
        "vertex": attr(mesh.loops, "vertex_index", nl, 1, np.int32),
        "co": to_game(co),
        "normal": to_game(attr(mesh.loops, "normal", nl, 3) @ rot.T),
        "tangent": to_game(attr(mesh.loops, "tangent", nl, 3) @ rot.T),
        "sign": attr(mesh.loops, "bitangent_sign", nl, 1),
        "uv": attr(mesh.uv_layers[0].data, "uv", nl, 2),
        "tris": tris,
        "tri_material": np.array([t.material_index for t in mesh.loop_triangles]),
        "materials": [x.name.split(".")[0] for x in mesh.materials],
        "weights": weights / weights.sum(axis=1, keepdims=True).clip(1e-6),
    }


def part(material):
    """« m014_body » -> « body »."""
    return material.split("_", 1)[1].lower()


def curl_fingers(d):
    """Referme un peu les doigts : renvoie, par groupe, la matrice 4×4 à appliquer aux sommets."""
    heads, out = d["heads"], {}
    for side, sign in (("L", 1.0), ("R", -1.0)):
        hand = heads[f"{side} Hand"]
        down = unit(heads[f"{side} Finger2"] - hand)
        thumb = heads[f"{side} Finger0"] - hand
        palm = unit(sign * np.cross(down, thumb))
        for f in range(5):
            total = np.eye(4)
            chain = [f"{side} Finger{f}", f"{side} Finger{f}1", f"{side} Finger{f}2"]
            for k, name in enumerate(chain):
                if name not in heads:
                    continue
                along = heads.get(chain[min(k + 1, 2)], heads[name]) - heads[chain[min(k, 1)]]
                axis = np.cross(unit(along), palm)
                angle = math.radians((THUMB_CURL if f == 0 else CURL)[k])
                r = axis_angle(axis, angle)
                local = np.eye(4)
                local[:3, :3] = r
                local[:3, 3] = heads[name] - r @ heads[name]
                total = total @ local
                out[name] = total.copy()
    return out


def joint_of(d, name):
    while name is not None:
        if name in JOINTS:
            return JOINTS.index(name)
        if name in ALIAS:
            return ALIAS[name]
        name = d["parents"].get(name)
    return 0


def rest_pose(heads):
    """Position des os dans la pose de repos du jeu, et rotation d'alignement de chacun."""
    p = np.array([heads[n] for n in JOINTS])
    down = np.array([0.0, -1.0, 0.0])
    align = [np.eye(3) for _ in JOINTS]
    rest = p.copy()
    for thigh in (11, 15):
        shin, foot, toe = thigh + 1, thigh + 2, thigh + 3
        align[thigh] = arc(p[shin] - p[thigh], down)
        align[shin] = arc(p[foot] - p[shin], down)
        out = p[toe] - p[foot]
        align[foot] = align[toe] = axis_angle([0, 1, 0], -math.atan2(out[0], out[2]))
        rest[shin] = rest[thigh] + down * np.linalg.norm(p[shin] - p[thigh])
        rest[foot] = rest[shin] + down * np.linalg.norm(p[foot] - p[shin])
        rest[toe] = rest[foot] + align[foot] @ out
    for arm, side, sign in ((5, "L", 1.0), (8, "R", -1.0)):
        fore, hand = arm + 1, arm + 2
        align[arm] = arc(p[fore] - p[arm], down)
        straight = arc(p[hand] - p[fore], down)
        # Main : doigts vers le bas, pouce devant.
        y = -unit(heads[f"{side} Finger2"] - p[hand])
        thumb = heads[f"{side} Finger0"] - p[hand]
        z = unit(thumb - y * (thumb @ y))
        align[hand] = np.stack([np.cross(y, z), y, z])
        # L'avant-bras prend la moitié de la torsion du poignet.
        front = straight.T @ np.array([0.0, 0.0, 1.0])
        seen = align[hand] @ front
        align[fore] = axis_angle([0, 1, 0], 0.5 * math.atan2(seen[0], seen[2])) @ straight
        rest[fore] = rest[arm] + down * np.linalg.norm(p[fore] - p[arm])
        rest[hand] = rest[fore] + down * np.linalg.norm(p[hand] - p[fore])
    # Les jambes redressées sont un peu plus longues : tout le corps monte d'autant.
    lift = p[13][1] - rest[13][1]
    rest[:, 1] += lift
    return p, rest, align


def build(d, keep, slots):
    """Sommets uniques des triangles dont le matériau est dans `keep`, UV placés dans l'atlas."""
    parts = [part(m) for m in d["materials"]]
    curl = curl_fingers(d)
    vert = d["vertex"]
    pos, nor, tan = d["co"][vert], d["normal"].copy(), d["tangent"].copy()
    mats = np.stack([curl.get(g, np.eye(4)) for g in d["groups"]])
    blend = np.einsum("vg,gij->vij", d["weights"], mats)[vert]
    pos = np.einsum("vij,vj->vi", blend[:, :3, :3], pos) + blend[:, :3, 3]
    nor = np.einsum("vij,vj->vi", blend[:, :3, :3], nor)
    tan = np.einsum("vij,vj->vi", blend[:, :3, :3], tan)
    merged = np.zeros((len(d["co"]), len(JOINTS)))
    for g, name in enumerate(d["groups"]):
        merged[:, joint_of(d, name)] += d["weights"][:, g]
    order = np.argsort(-merged, axis=1)[:, :4]
    top = np.take_along_axis(merged, order, axis=1)
    top /= top.sum(axis=1, keepdims=True)
    order[top == 0] = 0

    uv = np.stack([d["uv"][:, 0], 1.0 - d["uv"][:, 1]], axis=1)
    chosen = np.array([parts[m] in keep for m in d["tri_material"]])
    tris, used = d["tris"][chosen], d["tri_material"][chosen]
    placed = uv.copy()
    for m in np.unique(used):
        x, y, w, h = slots[parts[m]]
        t = tris[used == m]
        ids = np.unique(t)
        tile = uv[ids] - np.floor(uv[t].mean(axis=1).min(axis=0))
        placed[ids] = np.array([x, y]) + np.clip(tile, 0.002, 0.998) * np.array([w, h])
    table = np.concatenate([
        pos, nor, tan, d["sign"][:, None], placed, order[vert], top[vert],
    ], axis=1).astype(np.float32)
    flat = tris.reshape(-1)
    uniq, inverse = np.unique(np.round(table[flat], 5), axis=0, return_inverse=True)
    return uniq, inverse.reshape(-1, 3)


def write_glb(path, table, tris):
    norm = lambda v: v / np.linalg.norm(v, axis=1, keepdims=True).clip(1e-6)
    pos = table[:, 0:3].astype("<f4")
    chunks = [
        (pos, "VEC3", 5126, "POSITION"),
        (norm(table[:, 3:6]).astype("<f4"), "VEC3", 5126, "NORMAL"),
        (np.concatenate([norm(table[:, 6:9]), table[:, 9:10]], axis=1).astype("<f4"), "VEC4", 5126, "TANGENT"),
        (table[:, 10:12].astype("<f4"), "VEC2", 5126, "TEXCOORD_0"),
        (table[:, 12:16].astype("<u1"), "VEC4", 5121, "JOINTS_0"),
        (table[:, 16:20].astype("<f4"), "VEC4", 5126, "WEIGHTS_0"),
        (tris.astype("<u2").reshape(-1), "SCALAR", 5123, None),
    ]
    assert len(table) < 65536
    blob, views, accessors, attributes = b"", [], [], {}
    for i, (data, kind, component, name) in enumerate(chunks):
        raw = data.tobytes()
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(raw),
                      "target": 34962 if name else 34963})
        accessor = {"bufferView": i, "componentType": component, "count": len(data), "type": kind}
        if name == "POSITION":
            accessor |= {"min": pos.min(axis=0).tolist(), "max": pos.max(axis=0).tolist()}
        accessors.append(accessor)
        if name:
            attributes[name] = i
        blob += raw + b"\0" * (-len(raw) % 4)
    # Les nœuds des os ne servent qu'à déclarer un maillage articulé : le jeu a son squelette.
    n = len(JOINTS)
    doc = {
        "asset": {"version": "2.0", "generator": "MiniVilleAuto tools/people_mesh.py"},
        "scene": 0,
        "scenes": [{"nodes": [0, 1]}],
        "nodes": [{"name": "Corps", "mesh": 0, "skin": 0}]
        + [{"name": JOINTS[i], "children": [k + 1 for k in range(n) if PARENT[k] == i]} for i in range(n)],
        "skins": [{"joints": [i + 1 for i in range(n)]}],
        "meshes": [{"primitives": [{"attributes": attributes, "indices": len(chunks) - 1}]}],
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accessors,
    }
    for node in doc["nodes"]:
        if not node.get("children", True):
            del node["children"]
    text = json.dumps(doc, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    path.write_bytes(
        struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(blob))
        + struct.pack("<I4s", len(text), b"JSON") + text
        + struct.pack("<I4s", len(blob), b"BIN\0") + blob
    )


def atlas_slots(parts):
    """Place de chaque texture dans l'atlas 3 × 2 : corps, tête, puis le reste."""
    extra = [p for p in parts if p not in ("body", "head")]
    slots = {"body": (0, 0, 2 / 3, 1), "head": (2 / 3, 0, 1 / 3, 1 / 2)}
    if len(extra) == 1:
        slots[extra[0]] = (2 / 3, 1 / 2, 1 / 3, 1 / 2)
    for i, p in enumerate(extra if len(extra) > 1 else []):
        slots[p] = (2 / 3 + (i % 2) / 6, 1 / 2 + (i // 2) / 4, 1 / 6, 1 / 4)
    return slots


def main():
    clone = Path(sys.argv[1])
    only = set(sys.argv[2:])
    cast = json.loads((HERE / "people_cast.json").read_text())
    OUT.mkdir(parents=True, exist_ok=True)
    catalog_file = OUT / "people.json"
    old = json.loads(catalog_file.read_text()) if catalog_file.is_file() else []
    catalog = {e["id"]: e for e in old}
    for who in cast:
        if only and who["id"] not in only:
            continue
        load_one = lambda rel: load(clone / "Assets/Avatars" / rel / "Export" / f"{rel.split('/')[1]}.fbx")
        body = load_one(who["body"])
        head = load_one(who["head"]) if "head" in who else body
        names = [(part(m), m, who["body"]) for m in body["materials"]]
        if head is not body:
            # Tenue du joueur : le corps d'un modèle, la tête et les cheveux d'un autre.
            names = [n for n in names if n[0] == "body"]
            names += [(part(m), m, who["head"]) for m in head["materials"] if part(m) != "body"]
        names = [n for n in names if n[0] not in who.get("drop", [])]
        slots = atlas_slots([n[0] for n in names])
        if head is body:
            table, tris = build(body, [n[0] for n in names], slots)
        else:
            a, ta = build(body, ["body"], slots)
            b, tb = build(head, [n[0] for n in names if n[0] != "body"], slots)
            table, tris = np.concatenate([a, b]), np.concatenate([ta, tb + len(a)])
        p, rest, align = rest_pose(body["heads"])
        write_glb(OUT / f"{who['id']}.glb", table, tris)
        top, floor = table[:, 1].max(), table[:, 1].min()
        catalog[who["id"]] = {
            "id": who["id"],
            "roles": who["roles"],
            "female": who.get("female", False),
            "stature": round(float(who.get("stature", top)), 3),
            "bind": [[round(float(x), 5) for x in v] for v in p],
            "rest": [[round(float(x), 5) for x in v] for v in rest],
            "align": [[round(float(x), 6) for x in quat(m)] for m in align],
        }
        PARTS.mkdir(parents=True, exist_ok=True)
        (PARTS / f"{who['id']}.json").write_text(json.dumps([
            {"slot": slots[n[0]], "material": n[1], "part": n[0], "from": n[2]} for n in names
        ]))
        print("OK", who["id"], len(tris), "triangles,", len(table), "sommets, taille",
              round(top, 3), "sol", round(floor, 3), [n[0] for n in names])
    ids = [w["id"] for w in cast]
    text = ",\n".join(json.dumps(catalog[i], ensure_ascii=False) for i in ids if i in catalog)
    catalog_file.write_text(f"[\n{text}\n]\n")


main()
