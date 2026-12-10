"""Builds one character with MPFB (MakeHuman for Blender) and exports it as a glb for the game.

Run headless, with MPFB installed in the Blender profile given by BLENDER_USER_RESOURCES:

    blender -b --python tools/blender/build_person.py -- <spec.json> <kaykit Knight.glb> <out.glb>

The spec (see tools/blender/people/) gives the MakeHuman phenotype, skin, hair, eyebrows and clothes, plus:
  targets       MakeHuman targets; values above 1 are allowed for face targets, and names are first looked up as
                .target files in tools/blender/targets/
  height_m      scale the whole build so the body is this tall
  eyes          eye color (blue, brown, green, grey, ice, ...)
  hair_color    rgb that hair, eyebrows, beards and moustaches are recolored to (hair_amount, hair_contrast)
  skin_tint     {"color": rgb, "amount": 0..1, "contrast"}, recolors the skin keeping its detail
  textures      {"<asset>": [ops]} image edits: recolor, paint, grime, multiply, fill (see edit_pixels)
  cut           [{"item", "z_min", "z_max", "ragged", "holes", "seed"}], heights as fractions of body height
  parts         [{"type": "tusks" | "horns" | "crown", "scale", "color", "texture"}], meshes on the head bone
  teeth         include the teeth mesh (default false, the mouth stays closed)
  max_tris      {"<asset>": n} decimation caps (default 3600 per asset, 30000 for the body)
The body is posed into the T-pose the KayKit animations were made for and that pose made its rest pose, so the game
can play those animations on it (see crates/game/src/character.rs). Hand slots like KayKit's are added for held things.
Skin hidden under clothes is deleted. Textures are 1024 pixels at most (hair 512, eyes 256), JPEG unless they need
alpha, and cached by source and edits so models share identical images.
"""

import hashlib
import json
import math
import os
import random
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector, noise
from mathutils.bvhtree import BVHTree

import bl_ext.user_default.mpfb as mpfb

S = mpfb.MPFB_CONTEXTUAL_INFORMATION["SERVICES"]
HS, RS, ES, TS = S["HumanService"], S["RigService"], S["ExportService"], S["TargetService"]

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
TARGET_DIR = os.path.join(HERE, "targets")
CACHE = os.environ.get("LUNGJA_TEXCACHE", os.path.expanduser("~/.cache/lungja-people-tex"))
MAX_TEX = 1024
JPEG_QUALITY = 88

argv = sys.argv[sys.argv.index("--") + 1:]
spec_path, kaykit_path, out_path = argv[0], argv[1], argv[2]
with open(spec_path, encoding="utf-8") as f:
    spec = json.load(f)
name = spec["name"]

_target_full_path = TS.target_full_path


def _local_target(target_name):
    p = os.path.join(TARGET_DIR, target_name + ".target")
    return p if os.path.exists(p) else _target_full_path(target_name)


TS.target_full_path = staticmethod(_local_target)


def clear_scene():
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    for coll in (bpy.data.meshes, bpy.data.materials, bpy.data.armatures, bpy.data.images):
        for d in list(coll):
            if d.users == 0:
                coll.remove(d)


def stem(path):
    return os.path.splitext(os.path.basename(path))[0]


def human_info():
    info = {
        "phenotype": spec["phenotype"],
        "rig": "game_engine",
        "eyes": "high-poly/high-poly.mhclo",
        "eyes_material_type": "GAMEENGINE",
        "eyebrows": spec.get("eyebrows", "eyebrow001/eyebrow001.mhclo"),
        "eyelashes": spec.get("eyelashes", "eyelashes01/eyelashes01.mhclo"),
        "hair": spec.get("hair", ""),
        "clothes": list(spec.get("clothes", [])),
        "clothes_material_type": "GAMEENGINE",
        "skin_mhmat": spec["skin"],
        "skin_material_type": "GAMEENGINE",
        "targets": spec.get("targets", []),
        "name": name,
    }
    if spec.get("teeth", False):
        info["teeth"] = "teeth_base/teeth_base.mhclo"
    return info


def evaluated_coords(obj):
    dg = bpy.context.evaluated_depsgraph_get()
    ev = obj.evaluated_get(dg)
    m = ev.to_mesh()
    co = np.empty(len(m.vertices) * 3, dtype=np.float64)
    m.vertices.foreach_get("co", co)
    ev.to_mesh_clear()
    mw = np.array(obj.matrix_world)
    return co.reshape(-1, 3) @ mw[:3, :3].T + mw[:3, 3]


settings = HS.get_default_deserialization_settings()
settings["subdiv_levels"] = 0

if spec.get("height_m"):
    clear_scene()
    probe = HS.create_human(True, True, True, True, 0.1, spec["phenotype"])
    if spec.get("targets"):
        TS.bulk_load_targets(probe, spec["targets"])
    z = evaluated_coords(probe)[:, 2]
    settings["scale"] = 0.1 * spec["height_m"] / (z.max() - z.min())

clear_scene()
basemesh = HS.deserialize_from_dict(human_info(), settings)
armature = basemesh.parent
assert armature is not None and armature.type == "ARMATURE", "no rig"

# Targets beyond 1.0 (MPFB clamps them on load); only for parts no clothes are fitted to, like the face.
for t in spec.get("targets", []):
    if t["value"] > 1.0:
        key = basemesh.data.shape_keys.key_blocks.get(TS.filename_to_shapekey_name(TS.target_full_path(t["target"])))
        if key is not None:
            key.slider_max = max(key.slider_max, t["value"])
            key.value = t["value"]

# Cut clothes no longer hide what MPFB's delete groups assume they do.
if spec.get("cut"):
    for m in [m for m in basemesh.modifiers if m.type == "MASK" and m.name != "Hide helpers"]:
        basemesh.modifiers.remove(m)

# Into the KayKit T-pose, then make it the rest pose (this also applies it to the body and clothes).
pose_path = os.path.join(os.path.dirname(mpfb.__file__), "data", "poses", "game_engine_fk", "t-pose.json")
bpy.ops.object.select_all(action="DESELECT")
armature.select_set(True)
bpy.context.view_layer.objects.active = armature
bpy.ops.object.mode_set(mode="POSE")
with open(pose_path, encoding="utf-8") as f:
    RS.set_pose_from_dict(armature, json.load(f))
bpy.ops.object.mode_set(mode="OBJECT")
RS.apply_pose_as_rest_pose(armature)

# Landmarks from helper geometry, before the helpers go.
mask_mods = [m for m in basemesh.modifiers if m.type == "MASK"]
for m in mask_mods:
    m.show_viewport = False
all_co = evaluated_coords(basemesh)
for m in mask_mods:
    m.show_viewport = True
group_index = {vg.name: vg.index for vg in basemesh.vertex_groups}
members = {}
for v in basemesh.data.vertices:
    for g in v.groups:
        if g.weight > 0.5:
            members.setdefault(g.group, []).append(v.index)


def group_co(gname):
    return all_co[members.get(group_index.get(gname, -1), [])]


eyes_co = np.concatenate([group_co("helper-l-eye"), group_co("helper-r-eye")])
teeth_lo = group_co("helper-lower-teeth")
body_co = group_co("body")
EYE = eyes_co.mean(0)
head_pts = body_co[body_co[:, 2] > EYE[2] - 0.1]
FWD = 1.0 if EYE[1] > head_pts[:, 1].mean() else -1.0
TOP = body_co[:, 2].max()

ES.bake_modifiers_remove_helpers(basemesh, bake_masks=True, bake_subdiv=False, remove_helpers=True, also_proxy=True)

# MPFB grounds the body by its helpers, which leg targets do not move; put the feet on the floor.
dz = float(body_co[:, 2].min())
if abs(dz) > 0.001:
    shift = Matrix.Translation((0, 0, -dz))
    for o in [o for o in bpy.data.objects if o.type == "MESH" and o.parent == armature]:
        o.data.transform(shift)
    bpy.context.view_layer.objects.active = armature
    bpy.ops.object.mode_set(mode="EDIT")
    for b in armature.data.edit_bones:
        if b.name != "Root":
            b.translate(Vector((0, 0, -dz)))
    bpy.ops.object.mode_set(mode="OBJECT")
    for arr in (all_co, eyes_co, teeth_lo, body_co):
        arr[:, 2] -= dz
    EYE = eyes_co.mean(0)
    TOP -= dz
    print(f"grounded by {dz:.3f} m")

children = [o for o in bpy.data.objects if o.type == "MESH" and o.parent == armature]


def find_part(key):
    for o in children:
        if o.name.endswith("." + key) or o.name.split(".", 1)[-1].startswith(key):
            return o
    return None


# Cut clothes: loincloths from robes, ragged hems, moth holes.
for cut in spec.get("cut", []):
    o = find_part(cut["item"])
    if o is None:
        print("WARNING cut: no", cut["item"])
        continue
    rnd = random.Random(cut.get("seed", 1))
    strips = [rnd.random() for _ in range(48)]
    z_min, z_max = cut.get("z_min", -1.0) * TOP, cut.get("z_max", 2.0) * TOP
    ragged, holes = cut.get("ragged", 0.0) * TOP, cut.get("holes", 0.0)
    seed = Vector((cut.get("seed", 1) * 7.31, 3.7, 1.3))
    bm = bmesh.new()
    bm.from_mesh(o.data)
    doomed = []
    for face in bm.faces:
        c = face.calc_center_median()
        a = (math.atan2(c.x, c.y) / (2 * math.pi) + 0.5) * len(strips)
        jag = strips[int(a) % len(strips)] * 0.7 + 0.3 * (0.5 + 0.5 * math.sin(a * 2.1))
        if c.z < z_min + ragged * jag or c.z > z_max:
            doomed.append(face)
        elif holes > 0 and noise.noise(c * 14.0 + seed) > 0.55 - holes:
            doomed.append(face)
    bmesh.ops.delete(bm, geom=doomed, context="FACES")
    loose = [v for v in bm.verts if not v.link_faces]
    bmesh.ops.delete(bm, geom=loose, context="VERTS")
    bm.to_mesh(o.data)
    bm.free()


def image_of(mat):
    for n in mat.node_tree.nodes:
        if n.type == "TEX_IMAGE" and n.image is not None:
            return n.image
    return None


def uv_alpha_fraction(obj, img):
    """How much of the mesh samples the image where alpha is below 0.5."""
    if img is None or img.channels < 4 or not obj.data.uv_layers:
        return 0.0
    w, h = img.size
    px = np.empty(w * h * 4, dtype=np.float32)
    img.pixels.foreach_get(px)
    alpha = px.reshape(h, w, 4)[:, :, 3]
    uv = np.empty(len(obj.data.uv_layers.active.data) * 2, dtype=np.float32)
    obj.data.uv_layers.active.data.foreach_get("uv", uv)
    uv = uv.reshape(-1, 2) % 1.0
    xs = np.clip((uv[:, 0] * w).astype(int), 0, w - 1)
    ys = np.clip((uv[:, 1] * h).astype(int), 0, h - 1)
    return float((alpha[ys, xs] < 0.5).mean())


cutout = {}
for o in children:
    mat = o.active_material
    cutout[o.name] = mat is not None and uv_alpha_fraction(o, image_of(mat)) > 0.03

# Delete skin hidden under opaque clothes, which also stops it poking through.
hair_like = ("hair", "beard", "moustache", "eyebrow", "eyelash")
covers = [o for o in children if o is not basemesh and not cutout[o.name] and "high-poly" not in o.name
          and not any(k in o.name for k in hair_like) and o.name.split(".", 1)[-1] != spec.get("hair", "/").split("/")[0]]
if covers:
    dg = bpy.context.evaluated_depsgraph_get()
    trees = [BVHTree.FromObject(o, dg) for o in covers]
    me = basemesh.data
    head_groups = {basemesh.vertex_groups[n].index for n in ("head", "neck_01") if n in basemesh.vertex_groups}

    def hits(p, d):
        return any(t.ray_cast(p, d, 0.3)[0] is not None for t in trees)

    covered = np.zeros(len(me.vertices), dtype=bool)
    for v in me.vertices:
        if sum(g.weight for g in v.groups if g.group in head_groups) > 0.4:
            continue
        n = v.normal
        p = v.co + n * 0.002
        if not hits(p, n):
            continue
        t1 = n.orthogonal().normalized()
        t2 = n.cross(t1)
        side = sum(hits(p, (n + t * 0.6).normalized()) for t in (t1, -t1, t2, -t2))
        covered[v.index] = side >= 3
    bm = bmesh.new()
    bm.from_mesh(me)
    doomed = [f for f in bm.faces if all(covered[v.index] for v in f.verts)]
    bmesh.ops.delete(bm, geom=doomed, context="FACES")
    loose = [v for v in bm.verts if not v.link_faces]
    bmesh.ops.delete(bm, geom=loose, context="VERTS")
    bm.to_mesh(me)
    bm.free()
    print(f"hidden skin: removed {len(doomed)} faces")


def make_material(mname, color, rough=0.6, image=None):
    mat = bpy.data.materials.new(mname)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*color, 1.0)
    bsdf.inputs["Roughness"].default_value = rough
    if image:
        tex = mat.node_tree.nodes.new("ShaderNodeTexImage")
        tex.image = bpy.data.images.load(os.path.join(ROOT, image), check_existing=True)
        mat.node_tree.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
    return mat


def add_head_part(pname, bm, color, smooth=True, rough=0.6, image=None):
    me = bpy.data.meshes.new(name + "." + pname)
    bm.to_mesh(me)
    bm.free()
    if smooth is not None:
        for p in me.polygons:
            p.use_smooth = smooth
    o = bpy.data.objects.new(name + "." + pname, me)
    bpy.context.scene.collection.objects.link(o)
    o.parent = armature
    vg = o.vertex_groups.new(name="head")
    vg.add(range(len(me.vertices)), 1.0, "REPLACE")
    o.modifiers.new("Armature", "ARMATURE").object = armature
    me.materials.append(make_material(name + "." + pname, color, rough, image))
    children.append(o)
    cutout[o.name] = False


def horn_bm(bm, base, direction, bend, length, radius, rings=10, segs=10):
    """A tapering cone swept along a curve from base towards direction, bending towards bend."""
    direction = direction.normalized()
    prev = None
    for i in range(rings + 1):
        t = i / rings
        c = base + direction * (length * t) + bend * (length * t * t)
        tan = (direction + bend * (2 * t)).normalized()
        a = tan.orthogonal().normalized()
        b = tan.cross(a)
        r = radius * (1 - t) ** 0.8 + 0.0008
        ring = [bm.verts.new(c + (a * math.cos(2 * math.pi * k / segs) + b * math.sin(2 * math.pi * k / segs)) * r)
                for k in range(segs)]
        if prev is not None:
            for k in range(segs):
                bm.faces.new((prev[k], prev[(k + 1) % segs], ring[(k + 1) % segs], ring[k]))
        else:
            bm.faces.new(list(reversed(ring)))
        prev = ring
    bm.faces.new(prev)


body_now = np.array([v.co[:] for v in basemesh.data.vertices])


def surface_front(x, z, tol=0.008):
    """The most forward body point near (x, z)."""
    sel = body_now[(np.abs(body_now[:, 0] - x) < tol) & (np.abs(body_now[:, 2] - z) < tol)]
    if len(sel) == 0:
        return None
    return sel[np.argmax(sel[:, 1] * FWD)]


# Crown atlas (uv): band v 0.14..0.45, points v 0.47..1, a bottom strip of cells for rivets and three stones.
CROWN_CELLS = {"rivet": (0.0, 0.25), "stone0": (0.25, 0.5), "stone1": (0.5, 0.75), "stone2": (0.75, 1.0)}


def crown_bm(part, k):
    """A crude forged crown: hammered bevelled band, uneven hand cut points, rivets and rough stones."""
    rnd = random.Random(part.get("seed", 7))
    bm = bmesh.new()
    uvl = bm.loops.layers.uv.new()
    zc = TOP - part.get("drop", 0.055) * k
    hb, th = 0.03 * k, 0.007 * k
    skull = body_now[np.abs(body_now[:, 2] - zc) < 0.006 * k]
    cx, cy = skull[:, 0].mean(), skull[:, 1].mean()
    ang = np.arctan2(skull[:, 0] - cx, (skull[:, 1] - cy) * FWD)
    rad = np.hypot(skull[:, 0] - cx, skull[:, 1] - cy)
    n = 40

    def skull_r(a):
        d = np.abs((ang - a + math.pi) % (2 * math.pi) - math.pi)
        sel = rad[d < 2 * math.pi / n * 1.5]
        return (float(sel.max()) if len(sel) else float(rad.mean())) + 0.0015 * k

    def at(a, r, z):
        return Vector((cx + r * math.sin(a), cy + FWD * r * math.cos(a), z))

    def face(verts, uvs, smooth=False):
        f = bm.faces.new(verts)
        f.smooth = smooth
        for loop, uv in zip(f.loops, uvs):
            loop[uvl].uv = uv

    # Band: a closed bevelled profile swept around the skull, dented per segment.
    prof = [(0, 0), (0.75, 0), (1, 0.25), (1, -0.25), (0.75, -0.001), (0, -0.001)]
    pv = [0.0, 0.1, 0.2, 0.8, 0.9, 1.0]
    cols = []
    for i in range(n):
        a = 2 * math.pi * i / n
        r0 = skull_r(a)
        dent = (rnd.random() - 0.5) * 0.0025 * k
        dz = (rnd.random() - 0.5) * 0.0015 * k
        col = []
        for pr, pz in prof:
            z = zc + dz + (pz * th if pz >= 0 else hb + pz * th)
            col.append(bm.verts.new(at(a, r0 + pr * th + (dent if pr > 0.5 else 0), z)))
        cols.append(col)
    for i in range(n):
        j = (i + 1) % n
        u0, u1 = i / n, (i + 1) / n
        for q in range(len(prof)):
            r = (q + 1) % len(prof)
            v0 = 0.14 + 0.31 * pv[q]
            v1 = 0.14 + 0.31 * (pv[r] if r else 1.0)
            face((cols[i][q], cols[j][q], cols[j][r], cols[i][r]), ((u0, v0), (u1, v0), (u1, v1), (u0, v1)))

    # Points: 5 to 7 uneven blades rising from the band, some bent.
    count = part.get("points", rnd.choice((5, 6, 7)))
    spacing = 2 * math.pi / count
    point_angles = []
    rows = 6
    for p_i in range(count):
        a = p_i * spacing + (rnd.random() - 0.5) * spacing * 0.2
        point_angles.append(a)
        h = (0.035 + 0.03 * rnd.random()) * k
        half = spacing * (0.27 + 0.08 * rnd.random())
        bend_out = (rnd.random() - 0.35) * 0.014 * k if rnd.random() < 0.5 else 0.002 * k
        bend_side = (rnd.random() - 0.5) * 0.25 * half if rnd.random() < 0.4 else 0.0
        base_r = skull_r(a) + th * 0.55
        outer, inner = [], []
        for t_i in range(rows + 1):
            t = t_i / rows
            w = half * (1 - t) ** 0.9 + 0.004 * (1 - t)
            z = zc + hb - 0.006 * k + t * h
            tt = th * 0.45 * (1 - 0.6 * t)
            row_o, row_i = [], []
            for c in (-1, 0, 1):
                aa = a + c * w + bend_side * t * t
                rr = base_r + bend_out * t * t + (0.0012 * k * (1 - t) if c == 0 else 0)
                row_o.append(bm.verts.new(at(aa, rr, z)))
                row_i.append(bm.verts.new(at(aa, rr - tt, z)))
            outer.append(row_o)
            inner.append(row_i)
        u_c = (p_i + 0.5) / count

        def puv(t_i, c):
            return (u_c + c * 0.4 / count * (1 - t_i / rows), 0.47 + 0.53 * t_i / rows)

        for t_i in range(rows):
            for c in range(2):
                face((outer[t_i][c], outer[t_i][c + 1], outer[t_i + 1][c + 1], outer[t_i + 1][c]),
                     (puv(t_i, c - 1), puv(t_i, c), puv(t_i + 1, c), puv(t_i + 1, c - 1)))
                face((inner[t_i + 1][c], inner[t_i + 1][c + 1], inner[t_i][c + 1], inner[t_i][c]),
                     (puv(t_i + 1, c - 1), puv(t_i + 1, c), puv(t_i, c), puv(t_i, c - 1)))
            for c in (0, 2):
                face((outer[t_i][c], inner[t_i][c], inner[t_i + 1][c], outer[t_i + 1][c]),
                     (puv(t_i, -1), puv(t_i, 0), puv(t_i + 1, 0), puv(t_i + 1, -1)))
        for c in range(2):
            face((outer[rows][c], outer[rows][c + 1], inner[rows][c + 1], inner[rows][c]),
                 (puv(rows, -1), puv(rows, 0), puv(rows, 0), puv(rows, -1)))
            face((inner[0][c], inner[0][c + 1], outer[0][c + 1], outer[0][c]),
                 (puv(0, -1), puv(0, 0), puv(0, 0), puv(0, -1)))

    def blob(centre, radius, squash, cell, rough_amt, segs, rings):
        verts = bmesh.ops.create_uvsphere(bm, u_segments=segs, v_segments=rings, radius=radius)["verts"]
        for v in verts:
            v.co = Vector((v.co.x * squash[0], v.co.y * squash[1], v.co.z * squash[2])) * \
                (1 + (rnd.random() - 0.5) * rough_amt) + centre
        u0, u1 = CROWN_CELLS[cell]
        for f in {f for v in verts for f in v.link_faces}:
            f.smooth = True
            for loop in f.loops:
                d = (loop.vert.co - centre).normalized()
                loop[uvl].uv = (u0 + (u1 - u0) * (0.5 + 0.45 * d.x), 0.01 + 0.1 * (0.5 + 0.5 * d.z))

    # Rivets in the gaps, rough stones at the bases of the three front points.
    for p_i, a in enumerate(point_angles):
        nxt = point_angles[(p_i + 1) % count] + (2 * math.pi if p_i == count - 1 else 0)
        for f_ in (0.33, 0.67):
            ra = a + (nxt - a) * f_
            blob(at(ra, skull_r(ra) + th * 0.95, zc + hb * 0.5), 0.0032 * k, (1, 1, 1), "rivet", 0.1, 6, 4)
    front = sorted(range(count), key=lambda i: abs((point_angles[i] + math.pi) % (2 * math.pi) - math.pi))
    for s_i, p_i in enumerate(front[:3]):
        a = point_angles[p_i]
        sx, sy = abs(math.sin(a)), abs(math.cos(a))
        squash = (sy * 0.85 + sx * 0.5 + 0.1, sx * 0.85 + sy * 0.5 + 0.1, 0.75)
        blob(at(a, skull_r(a) + th * 1.15, zc + hb * 0.5), (0.0075 + 0.003 * rnd.random()) * k, squash,
             "stone%d" % s_i, 0.35, 8, 6)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return bm


K = (TOP - EYE[2]) / 0.12
for part in spec.get("parts", []):
    kind, sc = part["type"], part.get("scale", 1.0) * K
    bm = bmesh.new()
    if kind == "tusks":
        width = teeth_lo[:, 0].max() - teeth_lo[:, 0].min()
        z0 = teeth_lo[:, 2].max()
        for side in (-1, 1):
            x = side * width * part.get("spread", 0.25)
            front = surface_front(x, z0 - 0.01 * K, 0.008 * K)
            front = front if front is not None else teeth_lo.mean(0)
            base = Vector((x, front[1] - FWD * 0.011 * K, z0 - 0.016 * K))
            horn_bm(bm, base, Vector((side * 0.2, FWD * 0.75, 1.0)), Vector((side * 0.05, FWD * 0.1, 0.1)),
                    0.032 * sc, 0.0058 * sc, rings=8, segs=10)
        add_head_part("tusks", bm, part.get("color", (0.86, 0.80, 0.64)), rough=0.4)
    elif kind == "horns":
        for side in (-1, 1):
            x = side * 0.042 * K * part.get("spread", 1.0)
            z = EYE[2] + 0.075 * K
            front = surface_front(x, z, 0.01 * K)
            y = (front[1] if front is not None else EYE[1]) - FWD * 0.03 * K
            base = Vector((x, y, z))
            horn_bm(bm, base - Vector((0, 0, 0.01 * K)), Vector((side * 0.45, -FWD * 0.35, 1.0)),
                    Vector((side * 0.1, -FWD * 0.9, -0.2)), 0.085 * sc, 0.016 * sc)
        add_head_part("horns", bm, part.get("color", (0.16, 0.12, 0.11)), rough=0.35)
    elif kind == "crown":
        bm.free()
        bm = crown_bm(part, K * part.get("scale", 1.0))
        add_head_part("crown", bm, part.get("color", (0.4, 0.31, 0.17)), smooth=None, rough=0.5,
                      image=part.get("texture"))
    else:
        bm.free()
        print("WARNING unknown part", kind)

# Hand slots: KayKit's orientation, in the palm.
before = set(bpy.data.objects)
bpy.ops.import_scene.gltf(filepath=kaykit_path)
kaykit = [o for o in bpy.data.objects if o not in before and o.type == "ARMATURE"][0]
slots = {n: kaykit.data.bones[n].matrix_local.copy() for n in ("handslot.l", "handslot.r")}
for o in [o for o in bpy.data.objects if o not in before]:
    bpy.data.objects.remove(o, do_unlink=True)

bpy.context.view_layer.objects.active = armature
bpy.ops.object.mode_set(mode="EDIT")
eb = armature.data.edit_bones
for side, slot in (("l", "handslot.l"), ("r", "handslot.r")):
    hand = eb["hand_" + side]
    middle = eb.get("middle_01_" + side)
    palm_end = middle.head if middle is not None else hand.tail
    centre = hand.head.lerp(palm_end, 0.7) + Vector((0.0, 0.0, -0.035)) * (TOP / 1.8)
    b = eb.new(slot)
    b.parent = hand
    b.use_deform = False
    rot = slots[slot].to_3x3()
    b.head = centre
    b.tail = centre + rot @ Vector((0.0, 0.1, 0.0))
    b.matrix = Matrix.Translation(centre) @ rot.to_4x4()
bpy.ops.object.mode_set(mode="OBJECT")


# Textures.
def lum(px):
    return px[..., 0] * 0.299 + px[..., 1] * 0.587 + px[..., 2] * 0.114


def box(a, r):
    p = np.pad(a, r, mode="edge")
    c = np.pad(p.cumsum(0).cumsum(1), ((1, 0), (1, 0)))
    k = 2 * r + 1
    return (c[k:, k:] - c[:-k, k:] - c[k:, :-k] + c[:-k, :-k]) / (k * k)


def recolor(px, op):
    """Colorize keeping the texture's light and dark: the median maps to the color."""
    col = np.array(op["color"], dtype=np.float32)
    amt = op.get("amount", 1.0)
    l = lum(px)
    sel = (px[..., 3] > 0.5) & (l > 0.03) & (l < 0.97)
    used = l[sel] if sel.any() else l.ravel()
    med = float(np.median(used))
    mad = max(float(np.median(np.abs(used - med))) * 1.4826, 0.01)
    gain = min(1.0 / max(med, 0.02), 0.3 / mad) * op.get("contrast", 1.0)
    rel = np.clip(1.0 + (l - med) * gain, 0.15, 2.2)
    px[..., :3] = np.clip(px[..., :3] * (1 - amt) + (rel[..., None] * col) * amt, 0, 1)
    return px


def edit_pixels(px, ops):
    """px is rows from the top, rgba in 0..1."""
    h, w = px.shape[:2]
    for op in ops:
        kind = op["op"]
        if kind == "recolor":
            px[...] = recolor(px, op)
        elif kind == "paint":
            x0, y0, x1, y1 = op["rect"]
            sl = (slice(int(y0 * h), int(y1 * h)), slice(int(x0 * w), int(x1 * w)))
            px[sl] = recolor(px[sl].copy(), op)
        elif kind == "grime":
            # Darken with the light and dark of a second photo (rust spots, dirt).
            other = bpy.data.images.load(os.path.join(ROOT, op["image"]), check_existing=False)
            other.scale(w, h)
            o = np.empty(w * h * 4, dtype=np.float32)
            other.pixels.foreach_get(o)
            bpy.data.images.remove(other)
            lo = lum(o.reshape(h, w, 4)[::-1])
            f = np.clip(lo / max(float(np.median(lo)), 0.02), 0.3, 1.3)
            px[..., :3] *= (1 - op.get("amount", 0.5) + op.get("amount", 0.5) * f)[..., None]
            px[..., :3] = np.clip(px[..., :3], 0, 1)
        elif kind == "multiply":
            px[..., :3] = np.clip(px[..., :3] * np.array(op["color"], dtype=np.float32), 0, 1)
        elif kind == "fill":
            # Replace busy texture (chainmail, emblems) inside rects with rows tiled from a plain area.
            l = lum(px)
            std = np.sqrt(np.maximum(box(l * l, 3) - box(l, 3) ** 2, 0))
            mask = np.zeros((h, w), dtype=np.float32)
            for x0, y0, x1, y1 in op["rects"]:
                sl = (slice(int(y0 * h), int(y1 * h)), slice(int(x0 * w), int(x1 * w)))
                mask[sl] = std[sl] > op.get("busy", 0.06)
            mask = np.clip((box(mask, 6) - 0.15) * 4, 0, 1)
            mask = box(mask, 2)
            r0, r1 = int(op["rows"][0] * h), int(op["rows"][1] * h)
            src = r0 + (np.arange(h) - int(min(r[1] for r in op["rects"]) * h)) % (r1 - r0)
            fill = px[np.clip(src, 0, h - 1)]
            px[..., :3] = px[..., :3] * (1 - mask[..., None]) + fill[..., :3] * mask[..., None]
        else:
            print("WARNING unknown texture op", kind)
    return px


def processed_image(src_img, ops, alpha, max_size):
    src = bpy.path.abspath(src_img.filepath_raw)
    key = json.dumps([os.path.basename(src), os.path.getsize(src) if os.path.exists(src) else 0, ops, alpha, max_size,
                      JPEG_QUALITY], sort_keys=True)
    ext = ".png" if alpha else ".jpg"
    out = os.path.join(CACHE, f"{stem(src)}_{hashlib.sha1(key.encode()).hexdigest()[:8]}{ext}")
    if not os.path.exists(out):
        os.makedirs(CACHE, exist_ok=True)
        img = bpy.data.images.load(src, check_existing=False)
        w, h = img.size
        if max(w, h) > max_size:
            img.scale(min(w, max_size), min(h, max_size))
            w, h = img.size
        px = np.empty(w * h * 4, dtype=np.float32)
        img.pixels.foreach_get(px)
        px = px.reshape(h, w, 4)[::-1].copy()
        if img.channels < 4:
            px[..., 3] = 1.0
        px = edit_pixels(px, ops)
        res = bpy.data.images.new("tmp_" + stem(out), w, h, alpha=alpha)
        res.pixels.foreach_set(np.ascontiguousarray(px[::-1]).ravel())
        tmp = out + f".{os.getpid()}.tmp"
        res.filepath_raw = tmp
        res.file_format = "PNG" if alpha else "JPEG"
        if alpha:
            res.save()
        else:
            res.save(quality=JPEG_QUALITY)
        os.replace(tmp, out)
        bpy.data.images.remove(res)
        bpy.data.images.remove(img)
    return bpy.data.images.load(out, check_existing=True)


def ops_for(o):
    key = o.name.split(".", 1)[-1]
    ops = []
    if o is basemesh and spec.get("skin_tint"):
        ops.append({"op": "recolor", **spec["skin_tint"]})
    if spec.get("hair_color") and (any(k in key for k in hair_like[:3] + ("eyebrow",))
                                   or key == spec.get("hair", "/").split("/")[0]):
        ops.append({"op": "recolor", "color": spec["hair_color"], "amount": spec.get("hair_amount", 0.9),
                    "contrast": spec.get("hair_contrast", 0.45)})
    for k, extra in spec.get("textures", {}).items():
        if key.startswith(k):
            ops.extend(extra)
    return ops


eye_dir = os.path.join(os.path.dirname(mpfb.__file__), "..", "..", ".user", "user_default", "mpfb", "data", "eyes",
                       "materials")
for o in children:
    mat = o.active_material
    if mat is None or not mat.use_nodes:
        continue
    nodes = mat.node_tree.nodes
    bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    texs = [n for n in nodes if n.type == "TEX_IMAGE" and n.image is not None]
    if not texs:
        continue
    src = texs[0].image
    if "high-poly" in o.name and spec.get("eyes"):
        eye_png = os.path.join(eye_dir, spec["eyes"] + "_eye.png")
        if os.path.exists(eye_png):
            src = bpy.data.images.load(eye_png, check_existing=True)
    alpha = cutout[o.name]
    key = o.name.split(".", 1)[-1]
    size = 256 if "high-poly" in key else 512 if alpha and key not in ("eyebrow", "eyelash") else MAX_TEX
    img = processed_image(src, ops_for(o), alpha, size)
    for n in texs:
        n.image = img
    for link in list(bsdf.inputs["Alpha"].links):
        mat.node_tree.links.remove(link)
    if alpha:
        rnd = nodes.new("ShaderNodeMath")
        rnd.operation = "ROUND"
        mat.node_tree.links.new(texs[-1].outputs["Alpha"], rnd.inputs[0])
        mat.node_tree.links.new(rnd.outputs[0], bsdf.inputs["Alpha"])
    else:
        bsdf.inputs["Alpha"].default_value = 1.0
for img in list(bpy.data.images):
    if img.users == 0:
        bpy.data.images.remove(img)

# Heavy meshes get decimated.
caps = {"body": 30000}
for o in children:
    tris = sum(len(p.vertices) - 2 for p in o.data.polygons)
    cap = spec.get("max_tris", {}).get(o.name.split(".", 1)[-1], caps.get(o.name.split(".", 1)[-1], 3600))
    if tris > cap:
        bpy.ops.object.select_all(action="DESELECT")
        bpy.context.view_layer.objects.active = o
        o.select_set(True)
        mod = o.modifiers.new("Decimate", "DECIMATE")
        mod.ratio = cap / tris
        bpy.ops.object.modifier_move_to_index(modifier=mod.name, index=0)
        bpy.ops.object.modifier_apply(modifier=mod.name)

meshes = [o for o in bpy.data.objects if o.type == "MESH" and o.parent == armature]
bpy.ops.object.select_all(action="DESELECT")
armature.select_set(True)
for o in meshes:
    o.select_set(True)
bpy.ops.export_scene.gltf(
    filepath=out_path,
    export_format="GLB",
    use_selection=True,
    export_animations=False,
    export_skins=True,
    export_yup=True,
    export_apply=True,
    export_image_format="AUTO",
    export_image_quality=JPEG_QUALITY,
    export_normals=True,
    export_tangents=False,
    export_morph=False,
)
lo = min((o.matrix_world @ Vector(c)).z for o in meshes for c in o.bound_box)
hi = max((o.matrix_world @ Vector(c)).z for o in meshes for c in o.bound_box)
tris = sum(sum(len(p.vertices) - 2 for p in o.data.polygons) for o in meshes)
print(f"BUILT {name}: {len(meshes)} meshes, {tris} tris, body {TOP:.2f} m, overall {hi - lo:.2f} m -> {out_path}")
