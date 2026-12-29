"""Modélise dans Blender le kit de façade haussmannienne du jeu, et y cuit l'occlusion ambiante.

Méthode des villes « Blender + three.js » : Blender ne modélise que ce qui se répète (encadrements,
frontons, garde-corps, consoles, modillons), et le jeu pose ces pièces par milliers en instances
(`crates/game/src/map/kit.rs`). Chaque pièce a deux niveaux : `<nom>` de près, `<nom>_far` de loin.

Repère des pièces dans Blender : X le long du mur, Z vers le haut, -Y vers la rue ; l'export glTF en
fait X, Y vers le haut, Z vers la rue. L'origine est au plancher, au milieu de la travée. Les cotes
sont celles de `upper_storey` dans `assets/shaders/facade.wesl` (travée de 2,7 m, étage de 3 m).

Couleur de sommet : rouge, vert, bleu = matière (blanc : pierre, teintée par immeuble dans le jeu) ;
alpha = occlusion ambiante cuite par Cycles, avec le mur derrière la pièce.

Usage (Python avec le module `bpy` de Blender) : python -I tools/blender_kit.py [--preview <image>]
"""

import math
import sys
from pathlib import Path

import bpy  # avant bmesh, qui en fait partie
import bmesh
from mathutils import Vector
from mathutils.bvhtree import BVHTree

OUT = Path(__file__).resolve().parent.parent / "assets" / "models" / "kit" / "facade.glb"
STONE = (1.0, 1.0, 1.0)
IRON = (0.020, 0.021, 0.024)
GILT = (0.34, 0.22, 0.07)
# Baie de l'étage courant : demi-largeur, appui, linteau (m).
HALF, SILL, LINTEL = 0.56, 0.26, 2.54
AO_SAMPLES = 96
AO_REACH = 0.6
# Part de l'occlusion prise aux faces voisines, voir `soften`.
AO_BLEND = 0.75


class Piece:
    """Un maillage en construction : sommets en (x, hauteur, saillie)."""

    def __init__(self):
        self.verts, self.faces, self.colors, self.smooth = [], [], [], []

    def face(self, pts, color=STONE, smooth=False):
        base = len(self.verts)
        self.verts += [(x, -out, up) for x, up, out in pts]
        self.faces.append(tuple(range(base, base + len(pts))))
        self.colors.append(color)
        self.smooth.append(smooth)

    def strip(self, a, b, color=STONE, smooth=False, closed=False):
        """Bande de quads entre deux lignes de même longueur."""
        n = len(a)
        for i in range(n if closed else n - 1):
            j = (i + 1) % n
            self.face([a[i], a[j], b[j], b[i]], color, smooth)

    def box(self, x0, x1, y0, y1, z0, z1, color=STONE, back=False):
        """Bloc : x le long du mur, y en hauteur, z en saillie. Le dos, contre le mur, est omis."""
        q = self.face
        q([(x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)], color)
        q([(x0, y0, z0), (x0, y0, z1), (x0, y1, z1), (x0, y1, z0)], color)
        q([(x1, y0, z1), (x1, y0, z0), (x1, y1, z0), (x1, y1, z1)], color)
        q([(x0, y1, z1), (x1, y1, z1), (x1, y1, z0), (x0, y1, z0)], color)
        q([(x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1)], color)
        if back:
            q([(x1, y0, z0), (x0, y0, z0), (x0, y1, z0), (x1, y1, z0)], color)

    def slab(self, outline, x0, x1, color=STONE, smooth=False):
        """Silhouette vue de profil, points (hauteur, saillie), extrudée de x0 à x1."""
        a = [(x0, y, z) for y, z in outline]
        b = [(x1, y, z) for y, z in outline]
        self.strip(a, b, color, smooth, closed=True)
        self.face(a, color)
        self.face(b[::-1], color)

    def ribbon(self, pts, width, depth, z, color=IRON, flat=False):
        """Fer plat suivant une ligne (x, hauteur), `width` de large, `depth` d'épaisseur."""
        left, right = [], []
        for i, p in enumerate(pts):
            a, b = Vector(pts[max(i - 1, 0)]), Vector(pts[min(i + 1, len(pts) - 1)])
            t = (b - a).normalized()
            n = Vector((-t.y, t.x)) * width / 2
            left.append((p[0] + n.x, p[1] + n.y))
            right.append((p[0] - n.x, p[1] - n.y))
        at = lambda line, out: [(x, y, out) for x, y in line]
        self.strip(at(right, z), at(left, z), color)
        if not flat:
            self.strip(at(left, z), at(left, z - depth), color)
            self.strip(at(right, z - depth), at(right, z), color)

    def add(self, other, dx=0.0, dy=0.0, dz=0.0, mirror=False):
        base = len(self.verts)
        s = -1 if mirror else 1
        self.verts += [(x * s + dx, y - dz, z + dy) for x, y, z in other.verts]
        self.faces += [tuple(base + i for i in (f[::-1] if mirror else f)) for f in other.faces]
        self.colors += other.colors
        self.smooth += other.smooth


def arc(cx, cy, r, a0, a1, n):
    """Arc de cercle, angles en degrés."""
    return [
        (cx + r * math.cos(math.radians(a0 + (a1 - a0) * i / n)), cy + r * math.sin(math.radians(a0 + (a1 - a0) * i / n)))
        for i in range(n + 1)
    ]


def spiral(cx, cy, r0, r1, a0, turns, n):
    """Volute : de r0 (dehors) à r1 (dedans) en `turns` tours, à partir de l'angle a0 (degrés)."""
    out = []
    for i in range(n + 1):
        t = i / n
        r = r0 + (r1 - r0) * t ** 0.8
        a = math.radians(a0 + 360 * turns * t)
        out.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return out


# --- Pierre ---------------------------------------------------------------------------------------


def surround(p, far):
    """Chambranle mouluré autour de la baie, à onglets : profil (distance à la baie, saillie)."""
    profile = [(0, 0), (0, 0.05), (0.05, 0.05), (0.058, 0.036), (0.082, 0.036)]
    profile += [(0.082 + 0.046 * math.sin(t), 0.082 - 0.046 * math.cos(t)) for t in (0.5, 1.05, 1.57)]
    profile += [(0.150, 0.082), (0.156, 0.095), (0.176, 0.095), (0.176, 0)]
    if far:
        profile = [(0, 0), (0, 0.05), (0.09, 0.05), (0.176, 0.095), (0.176, 0)]
    lines = [
        [(-HALF - d, SILL, o), (-HALF - d, LINTEL + d, o), (HALF + d, LINTEL + d, o), (HALF + d, SILL, o)]
        for d, o in profile
    ]
    for a, b in zip(lines, lines[1:]):
        p.strip(a, b)


def moulding(p, half, profile, y, color=STONE):
    """Corniche droite de demi-largeur `half`, retournée au mur à ses deux bouts.
    `profile` : points (hauteur, saillie) de bas en haut."""
    lines = [
        [(-half - o, y + h, 0), (-half - o, y + h, o), (half + o, y + h, o), (half + o, y + h, 0)]
        for h, o in profile
    ]
    for a, b in zip(lines, lines[1:]):
        p.strip(a, b, color)


def sill(p, far):
    if far:
        moulding(p, 0.70, [(0, 0), (0, 0.10), (0.10, 0.14), (0.11, 0)], SILL - 0.11)
        return
    moulding(p, 0.70, [(0, 0), (0, 0.07), (0.02, 0.09), (0.05, 0.10), (0.055, 0.135), (0.10, 0.14), (0.11, 0.12), (0.11, 0)], SILL - 0.11)
    for x in (-0.62, 0.62):
        p.slab([(SILL - 0.21, 0), (SILL - 0.20, 0.05), (SILL - 0.16, 0.06), (SILL - 0.11, 0.10), (SILL - 0.11, 0)], x - 0.055, x + 0.055)


def console(p, x, top, height, out, width, far):
    """Console en S : une grosse volute en haut, une petite en bas, une feuille sur le devant."""
    if far:
        p.slab([(top - height, 0), (top - height, out * 0.3), (top - height * 0.45, out * 0.5), (top - height * 0.2, out), (top, out), (top, 0)], x - width / 2, x + width / 2)
        return
    big, small = height * 0.20, height * 0.12
    front = [(top, out)]
    front += [(top - big + big * math.sin(math.radians(a)), out - big + big * math.cos(math.radians(a))) for a in range(75, -100, -25)]
    front += [(top - 2.0 * big - height * 0.08, out * 0.50), (top - height + 2.6 * small, out * 0.34)]
    front += [(top - height + small + small * math.sin(math.radians(a)), out * 0.38 - small * 0.4 + small * math.cos(math.radians(a))) for a in range(60, -100, -30)]
    p.slab([(top, 0)] + front + [(top - height, 0)], x - width / 2, x + width / 2)
    # Joues : l'œil des volutes ressort de quelques millimètres.
    for side in (-1, 1):
        cx = x + side * width / 2
        ring = [(cx + side * 0.008, top - big + 0.55 * big * math.sin(t), out - big + 0.55 * big * math.cos(t)) for t in (i / 8 * math.tau for i in range(8))]
        foot = [(cx, a[1], a[2]) for a in ring]
        p.strip(foot, ring, closed=True)
        p.face(ring[::side])
    # Feuille : une nervure bombée devant.
    p.slab([(top - big * 1.2, out - 0.01), (top - big * 1.8, out + 0.010), (top - height * 0.62, out * 0.55), (top - height * 0.80, out * 0.42)], x - width * 0.16, x + width * 0.16)


CORNICE = [(0, 0), (0, 0.045), (0.035, 0.05), (0.05, 0.075), (0.08, 0.085), (0.085, 0.165), (0.13, 0.17), (0.145, 0.19), (0.165, 0.205), (0.17, 0.215), (0.185, 0.215), (0.20, 0)]


def hood(p, far):
    """Corniche de fenêtre sur deux consoles, avec denticules et agrafe."""
    y = 2.73
    moulding(p, 0.80, CORNICE if not far else [(0, 0), (0, 0.05), (0.08, 0.085), (0.085, 0.165), (0.17, 0.215), (0.20, 0)], y)
    for x in (-0.80, 0.80):
        console(p, x, y, 0.42, 0.155, 0.12, far)
    if not far:
        for i in range(15):
            x = -0.77 + i * 0.11
            p.box(x - 0.03, x + 0.03, y + 0.036, y + 0.082, 0.05, 0.125)
        keystone(p)


def keystone(p):
    """Agrafe : clé moulurée au milieu du linteau."""
    for w, y0, y1, o in ((0.11, 2.47, 2.73, 0.115), (0.07, 2.52, 2.70, 0.14)):
        top, low = w * 1.15, w * 0.72
        front = [(-low, y0, o * 0.85), (low, y0, o * 0.85), (top, y1, o), (-top, y1, o)]
        back = [(x, y, 0) for x, y, _ in front]
        p.face(front)
        p.strip(back, front, closed=True)


def pediment(p, far, curved):
    """Fronton de l'étage noble : rampants (ou arc) sur la corniche, tympan et rosace."""
    y, half, rise = 2.93, 0.98, 0.17
    n = 1 if not curved else (10 if not far else 4)
    if curved:
        r = (half * half + rise * rise) / (2 * rise)
        a = math.degrees(math.asin(half / r))
        mid = [(x, h + y + rise - r) for x, h in arc(0, 0, r, 90 + a, 90 - a, 2 * n)]
    else:
        mid = [(-half, y), (0, y + rise), (half, y)]
    profile = [(-0.075, 0.03), (-0.07, 0.10), (-0.03, 0.11), (-0.025, 0.18), (0.03, 0.215), (0.05, 0.215), (0.055, 0)]
    if far:
        profile = [(-0.07, 0.03), (-0.03, 0.18), (0.05, 0.215), (0.055, 0)]
    lines = [[(x, h + d * 1.05, o) for x, h in mid] for d, o in profile]
    for a, b in zip(lines, lines[1:]):
        p.strip(a, b)
    # Tympan : la surface entre les rampants, légèrement en saillie.
    p.face([(x, max(h - 0.06, y), 0.03) for x, h in reversed(mid)])
    if not far:
        ring = [(0.055 * math.cos(t), y + 0.075 + 0.055 * math.sin(t), 0.03) for t in (i / 12 * math.tau for i in range(12))]
        dome = [(x * 0.55, y + 0.075 + (h - y - 0.075) * 0.55, 0.075) for x, h, _ in ring]
        p.strip(ring, dome, closed=True, smooth=True)
        p.face(dome)
        for s in (-1, 1):
            leaf = spiral(s * 0.22, y + 0.055, 0.045, 0.012, 0 if s > 0 else 180, 1.2 * s, 9)
            p.ribbon(leaf, 0.018, 0.03, 0.055, STONE)


def window(kind):
    def build(far):
        p = Piece()
        surround(p, far)
        sill(p, far)
        if kind != "plain":
            hood(p, far)
        if kind in ("triangle", "arch"):
            pediment(p, far, kind == "arch")
        return p

    return build


def modillions(far):
    """Une travée (2,7 m) de modillons et d'oves sous la corniche du toit ; dessus en y = 0."""
    p = Piece()
    for i in range(4):
        x = -1.2275 + i * 0.675
        console(p, x, 0.0, 0.24, 0.30, 0.15, far)
        if not far:
            p.box(x + 0.16, x + 0.515, -0.14, -0.02, 0, 0.022)
            p.box(x + 0.20, x + 0.475, -0.115, -0.045, 0.022, 0.036)
    return p


def balcony_console(far):
    """Grosse console sous un balcon filant ; dessus en y = 0."""
    p = Piece()
    console(p, 0.0, 0.0, 0.62, 0.58, 0.20, far)
    return p


# --- Fonte ----------------------------------------------------------------------------------------

RAIL_BASE, RAIL_TOP, RAIL_HALF, RAIL_OUT = 0.27, 1.16, 0.60, 0.10


def frame(p, half, far, out):
    """Main courante, lisses et montants d'un garde-corps."""
    b, t = RAIL_BASE, RAIL_TOP
    p.box(-half, half, t - 0.035, t, out - 0.045, out + 0.012, IRON, back=True)
    p.box(-half, half, t - 0.155, t - 0.140, out - 0.014, out, IRON, back=not far)
    p.box(-half, half, b + 0.03, b + 0.05, out - 0.014, out, IRON, back=not far)
    if not far:
        p.box(-half, half, t - 0.050, t - 0.035, out - 0.030, out, IRON)
        p.box(-half, half, b + 0.115, b + 0.127, out - 0.012, out, IRON)


def bays_of_iron(p, half, far, out, panels, flowers):
    """Panneaux de volutes en C et en S autour d'un médaillon ovale, répétés `panels` fois."""
    b, t = RAIL_BASE + 0.127, RAIL_TOP - 0.155
    w = 2 * half / panels
    mid = (b + t) / 2
    n = 5 if far else 12
    put = lambda pts, width=0.013: p.ribbon(pts, width, 0.014, out - 0.001, IRON, flat=far)
    for k in range(panels):
        cx = -half + (k + 0.5) * w
        h = t - b
        # Médaillon et losange de bout en bout.
        put([(cx + 0.21 * w * math.cos(a), mid + 0.27 * h * math.sin(a)) for a in (i / (2 * n) * math.tau for i in range(2 * n + 1))], 0.016)
        if not far:
            put([(cx + 0.12 * w * math.cos(a), mid + 0.17 * h * math.sin(a)) for a in (i / 14 * math.tau for i in range(15))])
        for s in (-1, 1):
            # Grande volute en S : du bas, contre le montant, vers le haut du médaillon.
            low = spiral(cx + s * 0.33 * w, b + 0.17 * h, 0.13 * w, 0.03 * w, 90 if s > 0 else 90, -1.15 * s, n + 2)
            high = spiral(cx + s * 0.33 * w, t - 0.17 * h, 0.13 * w, 0.03 * w, -90, 1.15 * s, n + 2)
            put(low)
            put(high)
            x = cx + s * 0.33 * w
            put([(x, b + 0.17 * h + 0.13 * w), (x + s * 0.05 * w, mid), (x, t - 0.17 * h - 0.13 * w)])
            if not far:
                put([(cx, t), (cx + s * 0.09 * w, t - 0.13 * h), (cx + s * 0.19 * w, t - 0.17 * h)])
                put([(cx, b), (cx + s * 0.09 * w, b + 0.13 * h), (cx + s * 0.19 * w, b + 0.17 * h)])
        # Montants entre panneaux.
        x = cx - w / 2
        p.box(x - 0.007, x + 0.007, RAIL_BASE, RAIL_TOP - 0.035, out - 0.014, out, IRON, back=not far)
        if flowers and not far:
            petals = [(cx + (0.030 if i % 2 else 0.014) * math.cos(i / 16 * math.tau), mid + (0.030 if i % 2 else 0.014) * math.sin(i / 16 * math.tau), out + 0.004) for i in range(16)]
            p.face(petals, GILT)
            p.strip([(x, y, out - 0.012) for x, y, _ in petals], petals, GILT, closed=True)
    # Petits anneaux de la frise du haut.
    if not far:
        rings = round(2 * half / 0.12)
        for i in range(rings):
            x = -half + (i + 0.5) * 2 * half / rings
            y = RAIL_TOP - 0.095
            put([(x + 0.040 * math.cos(a), y + 0.040 * math.sin(a)) for a in (j / 8 * math.tau for j in range(9))], 0.010)
    x = half
    p.box(x - 0.007, x + 0.007, RAIL_BASE, RAIL_TOP - 0.035, out - 0.014, out, IRON, back=not far)


def rail(far):
    """Garde-corps d'une fenêtre, bombé vers la rue, scellé dans le chambranle."""
    p = Piece()
    frame(p, RAIL_HALF, far, RAIL_OUT)
    bays_of_iron(p, RAIL_HALF, far, RAIL_OUT, 2, True)
    for s in (-1, 1):
        for y in (RAIL_BASE + 0.04, RAIL_TOP - 0.02):
            p.box(s * RAIL_HALF - 0.012, s * RAIL_HALF + 0.012, y - 0.012, y + 0.012, -0.02, RAIL_OUT, IRON)
    return p


def long_rail(far):
    """Une travée (2,7 m) de garde-corps de balcon filant ; la saillie est donnée par le jeu."""
    p = Piece()
    frame(p, 1.35, far, 0.0)
    bays_of_iron(p, 1.35, far, 0.0, 5, False)
    return p


PIECES = {
    "window_plain": window("plain"),
    "window_hood": window("hood"),
    "window_triangle": window("triangle"),
    "window_arch": window("arch"),
    "rail": rail,
    "long_rail": long_rail,
    "modillions": modillions,
    "balcony_console": balcony_console,
}


# --- Blender --------------------------------------------------------------------------------------


def wall_distance(name):
    """Distance du mur derrière l'origine : un balcon filant est posé sur la rampe elle-même."""
    return 0.7 if name.startswith("long_rail") else 0.0


def orient(bm, wall_y):
    """Tourne chaque face vers le côté d'où on la voit : celui où le plus de rayons s'échappent. Le jeu
    ne dessine pas les faces vues de dos, et l'occlusion d'une face à l'envers serait noire."""
    bm.normal_update()
    tree = BVHTree.FromBMesh(bm)
    # Directions réparties sur une sphère (spirale de Fibonacci).
    golden = math.pi * (3 - math.sqrt(5))
    rays = []
    for i in range(96):
        z = 1 - (i + 0.5) / 48
        r = math.sqrt(1 - z * z)
        rays.append(Vector((r * math.cos(golden * i), r * math.sin(golden * i), z)))

    def escapes(start, ray):
        if ray.y > 1e-6 and (wall_y - start.y) / ray.y < AO_REACH:
            return False
        return tree.ray_cast(start, ray, AO_REACH)[0] is None

    flipped = []
    for face in bm.faces:
        n, c = face.normal, face.calc_center_median()
        score = 0
        for ray in rays:
            side = 1 if ray.dot(n) > 0 else -1
            if escapes(c + n * side * 2e-4, ray):
                score += side
        if score < 0:
            flipped.append(face)
    bmesh.ops.reverse_faces(bm, faces=flipped)


def to_object(name, piece):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(piece.verts, [], piece.faces)
    paint = mesh.color_attributes.new("Color", "FLOAT_COLOR", "CORNER")
    for poly, color, smooth in zip(mesh.polygons, piece.colors, piece.smooth):
        poly.use_smooth = smooth
        for i in poly.loop_indices:
            paint.data[i].color = (*color, 1.0)
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.triangulate(bm, faces=bm.faces[:])
    bmesh.ops.dissolve_degenerate(bm, dist=1e-5, edges=bm.edges[:])
    orient(bm, wall_distance(name))
    bm.to_mesh(mesh)
    bm.free()
    mesh.validate()
    ob = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(ob)
    return ob


def soften(me, values):
    """Mélange l'occlusion d'un coin avec celle des faces qui s'y touchent, selon leur surface. Sans
    cela, les ressauts de 1 cm du chambranle sont noirs, et scintillent en pointillés de loin."""
    def place(i):
        return tuple(round(c, 3) for c in me.vertices[me.loops[i].vertex_index].co)

    total = {}
    for poly in me.polygons:
        for i in poly.loop_indices:
            light, area = total.get(place(i), (0.0, 0.0))
            total[place(i)] = (light + values[i] * poly.area, area + poly.area)
    out = []
    for i, v in enumerate(values):
        light, area = total[place(i)]
        out.append(v + AO_BLEND * (light / max(area, 1e-9) - v))
    return out


def bake_ao(ob):
    """Cuit l'occlusion dans l'alpha des couleurs, avec le mur en place derrière la pièce."""
    wall = bpy.data.meshes.new("wall")
    s = 6.0
    y = wall_distance(ob.name)
    wall.from_pydata([(-s, y, -s), (s, y, -s), (s, y, s), (-s, y, s)], [], [(0, 1, 2, 3)])
    wall_ob = bpy.data.objects.new("wall", wall)
    bpy.context.collection.objects.link(wall_ob)
    me = ob.data
    ao = me.color_attributes.new("AO", "FLOAT_COLOR", "CORNER")
    me.color_attributes.active_color = ao
    bpy.ops.object.select_all(action="DESELECT")
    ob.select_set(True)
    bpy.context.view_layer.objects.active = ob
    bpy.ops.object.bake(type="AO", target="VERTEX_COLORS")
    ao, paint = me.color_attributes["AO"], me.color_attributes["Color"]
    values = soften(me, [d.color[0] for d in ao.data])
    for d, v in zip(paint.data, values):
        d.color = (*d.color[:3], min(max(v, 0.0), 1.0))
    me.color_attributes.remove(ao)
    me.color_attributes.active_color = me.color_attributes["Color"]
    me.color_attributes.render_color_index = me.color_attributes.find("Color")
    bpy.data.objects.remove(wall_ob)
    return sum(values) / len(values)


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = AO_SAMPLES
    world = bpy.data.worlds.new("world")
    scene.world = world
    world.light_settings.distance = AO_REACH
    material = bpy.data.materials.new("kit")
    objects = []
    for name, build in PIECES.items():
        for far in (False, True):
            ob = to_object(name + ("_far" if far else ""), build(far))
            ob.data.materials.append(material)
            mean = bake_ao(ob)
            objects.append(ob)
            print(f"{ob.name:22} {len(ob.data.polygons):5} triangles, lumière moyenne {mean:.2f}")
            ob.hide_render = True
    for ob in objects:
        ob.hide_render = False
        ob.select_set(True)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.export_scene.gltf(
        filepath=str(OUT),
        export_format="GLB",
        use_selection=True,
        export_yup=True,
        export_materials="NONE",
        export_vertex_color="ACTIVE",
        export_all_vertex_colors=False,
        export_animations=False,
    )
    print(f"{OUT} : {OUT.stat().st_size / 1024:.0f} Ko")
    if "--preview" in sys.argv:
        preview(objects, sys.argv[sys.argv.index("--preview") + 1])


def preview(objects, path):
    """Rendu Cycles de contrôle : les pièces proches, côte à côte sur un mur."""
    scene = bpy.context.scene
    material = bpy.data.materials["kit"]
    material.use_nodes = True
    nodes, links = material.node_tree.nodes, material.node_tree.links
    colour = nodes.new("ShaderNodeVertexColor")
    colour.layer_name = "Color"
    links.new(colour.outputs["Color"], nodes["Principled BSDF"].inputs["Base Color"])
    near = [o for o in objects if not o.name.endswith("_far")]
    for o in objects:
        o.hide_render = o.name.endswith("_far")
    for i, o in enumerate(near):
        o.location = ((i % 4) * 2.9, -0.3 if o.name == "long_rail" else 0, 0 if i < 4 else -2.2 + (0.9 if "rail" not in o.name else 0.0))
    s = 30
    wall = bpy.data.meshes.new("mur")
    wall.from_pydata([(-s, 0, -s), (s, 0, -s), (s, 0, s), (-s, 0, s)], [], [(0, 1, 2, 3)])
    bpy.context.collection.objects.link(bpy.data.objects.new("mur", wall))
    sun = bpy.data.objects.new("soleil", bpy.data.lights.new("soleil", "SUN"))
    sun.data.energy, sun.data.angle = 3.5, 0.01
    sun.rotation_euler = (math.radians(48), 0, math.radians(-38))
    bpy.context.collection.objects.link(sun)
    scene.world.use_nodes = True
    scene.world.node_tree.nodes["Background"].inputs[0].default_value = (0.55, 0.7, 1.0, 1)
    scene.world.node_tree.nodes["Background"].inputs[1].default_value = 0.7
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
    cam.data.type, cam.data.ortho_scale = "ORTHO", 12.4
    cam.location = (4.35 - 2.0, -12, 0.85 + 1.4)
    cam.rotation_euler = (math.radians(84), 0, math.radians(-10))
    bpy.context.collection.objects.link(cam)
    scene.camera = cam
    scene.cycles.samples = 48
    scene.render.resolution_x, scene.render.resolution_y = 1800, 1000
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    main()
