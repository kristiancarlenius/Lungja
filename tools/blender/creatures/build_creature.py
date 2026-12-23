"""Builds the game's animals and monsters as skinned glb models, from code, for assets/models/creatures.

    blender -b --python tools/blender/creatures/build_creature.py -- <name> <out.glb> [preview.png]

Names: wolf, dire_wolf, bear, polar_bear, rat, giant_rat, dragon_ruby, dragon_emerald, dragon_sapphire,
dragon_golden, serpent. (tools/blender/creatures/build_all.sh builds them all.)

How the game uses them (crates/game/src/beasts.rs): the creature puppet still works out a pose every frame (a trot,
a lunge, a bear rearing, wing beats), but instead of drawing its own parts it moves the bones of the same names.
So every bone here is named after a puppet part (torso, head, jaw, leg_front_n_0, tail_2, wing_p_1, ring_4...) and
its head stands where the puppet puts that part in its rest pose, with every part unturned: legs straight down,
tails and necks straight. Coordinates below are the puppet's (x right, y up, z forward, meters before the kind's
scale) and are turned into Blender's (z up, -y forward) by P().

Bodies are sculpted from metaballs (ellipsoids and capsules melting into each other like muscle groups), turned
into a mesh, voxel remeshed, smoothed, roughened a little and decimated. Eyes, nose, ears, jaw, teeth, claws and
horns are separate pieces. Each vertex is weighted to the bone segments near it; pieces go to one bone. Surfaces are
tagged by material name for the game's photo materials (mat_FUR, mat_SKIN, mat_BONE, mat_HIDE, mat_GLOW) and
colored by vertex colors (darker back, lighter belly, dark muzzle and paws...), which tint the photos.
"""

import math
import os
import random
import sys

import bmesh
import bpy
from mathutils import Matrix, Quaternion, Vector, noise

argv = sys.argv[sys.argv.index("--") + 1:]
NAME, OUT = argv[0], argv[1]
PREVIEW = argv[2] if len(argv) > 2 else None


def P(x, y, z):
    """Puppet coordinates (y up, z forward) to Blender's (z up, -y forward)."""
    return Vector((x, -z, y))


def V(t):
    return P(*t)


def lerp(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(len(a)))


bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
random.seed(NAME)

# --- building blocks ---------------------------------------------------------------------------------------------


# A lone metaball element at this threshold and stiffness reaches about 0.575 of its radius (measured), so radii
# are scaled up to make sizes mean what they say.
K = 1.0 / 0.575


class Body:
    """Metaball elements for one continuous body. Sizes are the surface's half extents, in meters."""

    def __init__(self, resolution=0.018, threshold=0.6):
        self.mb = bpy.data.metaballs.new("body")
        self.mb.resolution = resolution
        self.mb.render_resolution = resolution
        self.mb.threshold = threshold
        self.ob = bpy.data.objects.new("body_meta", self.mb)
        scene.collection.objects.link(self.ob)

    def ellipsoid(self, at, size, stiff=2.0, turn=None):
        """`size` are half extents along puppet x, y, z."""
        e = self.mb.elements.new(type="ELLIPSOID")
        e.co = V(at)
        r = max(size)
        e.radius = r * K
        e.size_x, e.size_y, e.size_z = size[0] / r, size[2] / r, size[1] / r
        e.stiffness = stiff
        if turn is not None:
            e.rotation = turn
        return e

    def capsule(self, a, b, r, stiff=2.0):
        """A rounded rod from a to b."""
        pa, pb = V(a), V(b)
        d = pb - pa
        e = self.mb.elements.new(type="CAPSULE")
        e.co = (pa + pb) / 2
        e.radius = r * K
        # A capsule's length is in meters (half of it), not relative to its radius.
        e.size_x = max(d.length / 2, 1e-4)
        e.rotation = Vector((1, 0, 0)).rotation_difference(d.normalized())
        e.stiffness = stiff
        return e

    def limb(self, pts, radii, stiff=2.0):
        """A tapering chain of capsules through `pts`."""
        for k in range(len(pts) - 1):
            n = max(2, int((V(pts[k + 1]) - V(pts[k])).length / (min(radii[k], radii[k + 1]) * 0.9)))
            for i in range(n):
                t0, t1 = i / n, (i + 1) / n
                a, b = lerp(pts[k], pts[k + 1], t0), lerp(pts[k], pts[k + 1], t1)
                r = radii[k] + (radii[k + 1] - radii[k]) * (t0 + t1) / 2
                self.capsule(a, b, r, stiff)

    def mesh(self, voxel=0.012, smooth=6, rough=0.004, tris=18000):
        dg = bpy.context.evaluated_depsgraph_get()
        me = bpy.data.meshes.new_from_object(self.ob.evaluated_get(dg))
        ob = bpy.data.objects.new("body", me)
        scene.collection.objects.link(ob)
        bpy.data.objects.remove(self.ob)
        remesh = ob.modifiers.new("remesh", "REMESH")
        remesh.mode = "VOXEL"
        remesh.voxel_size = voxel
        sm = ob.modifiers.new("smooth", "SMOOTH")
        sm.iterations = smooth
        sm.factor = 0.6
        apply_all(ob)
        if rough > 0:
            # Clumps and lumps under the coat: a little noise along the normals.
            for v in ob.data.vertices:
                n = noise.noise(v.co * 18.0) * 0.6 + noise.noise(v.co * 55.0) * 0.4
                v.co += v.normal * n * rough
        decimate(ob, tris)
        return ob


def apply_all(ob):
    dg = bpy.context.evaluated_depsgraph_get()
    me = bpy.data.meshes.new_from_object(ob.evaluated_get(dg))
    ob.modifiers.clear()
    old = ob.data
    ob.data = me
    bpy.data.meshes.remove(old)


def decimate(ob, tris):
    count = sum(len(p.vertices) - 2 for p in ob.data.polygons)
    if count > tris:
        d = ob.modifiers.new("dec", "DECIMATE")
        d.ratio = tris / count
        apply_all(ob)
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bmesh.ops.triangulate(bm, faces=bm.faces[:])
    bm.to_mesh(ob.data)
    bm.free()
    for p in ob.data.polygons:
        p.use_smooth = True


def piece(name, make, at, scale=(1, 1, 1), turn=Quaternion(), bone=None, material="FUR", color=(1, 1, 1)):
    """A separate part from a bmesh primitive: placed at `at` (puppet), scaled along puppet x, y, z."""
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    make(bm)
    bmesh.ops.scale(bm, vec=Vector((scale[0], scale[2], scale[1])), verts=bm.verts)
    bmesh.ops.rotate(bm, cent=Vector(), matrix=turn.to_matrix(), verts=bm.verts)
    bmesh.ops.translate(bm, vec=V(at), verts=bm.verts)
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    scene.collection.objects.link(ob)
    for p in me.polygons:
        p.use_smooth = True
    ob["bone"] = bone
    ob["material"] = material
    ob["color"] = color
    return ob


def sphere(r=1.0, seg=10, rings=7):
    return lambda bm: bmesh.ops.create_uvsphere(bm, u_segments=seg, v_segments=rings, radius=r)


def cone(r1, r2, depth, seg=8):
    """Along +z (Blender), base at 0."""

    def make(bm):
        bmesh.ops.create_cone(bm, cap_ends=True, segments=seg, radius1=r1, radius2=r2, depth=depth)
        bmesh.ops.translate(bm, vec=Vector((0, 0, depth / 2)), verts=bm.verts)

    return make


def turn_to(d):
    """A turn taking Blender +z onto puppet direction d."""
    return Vector((0, 0, 1)).rotation_difference(V(d).normalized())


# --- materials, colors, skinning, export ---------------------------------------------------------------------------

MATS = {}


def material(tag):
    if tag not in MATS:
        m = bpy.data.materials.new("mat_" + tag)
        m.use_nodes = True
        bsdf = m.node_tree.nodes["Principled BSDF"]
        attr = m.node_tree.nodes.new("ShaderNodeVertexColor")
        attr.layer_name = "Col"
        m.node_tree.links.new(attr.outputs["Color"], bsdf.inputs["Base Color"])
        bsdf.inputs["Roughness"].default_value = 0.85
        if tag == "GLOW":
            m.node_tree.links.new(attr.outputs["Color"], bsdf.inputs["Emission Color"])
            bsdf.inputs["Emission Strength"].default_value = 2.0
        MATS[tag] = m
    return MATS[tag]


def srgb(h):
    c = ((h >> 16) & 255, (h >> 8) & 255, h & 255)
    return tuple(((v / 255) ** 2.2) for v in c)


def paint(ob, fn):
    """Vertex colors from fn(puppet position, puppet normal) -> linear rgb."""
    me = ob.data
    if "Col" not in me.color_attributes:
        me.color_attributes.new("Col", "FLOAT_COLOR", "POINT")
    col = me.color_attributes["Col"]
    for v in me.vertices:
        p = (v.co.x, v.co.z, -v.co.y)
        n = (v.normal.x, v.normal.z, -v.normal.y)
        c = fn(p, n)
        col.data[v.index].color = (c[0], c[1], c[2], 1.0)


def solid(ob, c):
    paint(ob, lambda p, n: c)


def seg_dist(p, a, b):
    ab = b - a
    t = max(0.0, min(1.0, (p - a).dot(ab) / max(ab.length_squared, 1e-9)))
    return (p - (a + ab * t)).length


def skin(objects, bones, segments, blend=0.05, keep=None):
    """Joins the pieces, weights them and binds them to a new armature. `bones` is [(name, head, tail)] in
    puppet coordinates; `segments` {bone: [(a, b), ...]} where each bone pulls on the body."""
    arm = bpy.data.armatures.new("rig")
    rig = bpy.data.objects.new("rig", arm)
    scene.collection.objects.link(rig)
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")
    for name, head, tail in bones:
        b = arm.edit_bones.new(name)
        b.head = V(head)
        b.tail = V(tail)
    bpy.ops.object.mode_set(mode="OBJECT")
    segs = {k: [(V(a), V(b)) for a, b in v] for k, v in segments.items()}
    for ob in objects:
        if ob.get("custom"):
            continue
        for name, _, _ in bones:
            ob.vertex_groups.new(name=name)
        fixed = ob.get("bone")
        for v in ob.data.vertices:
            if fixed:
                ob.vertex_groups[fixed].add([v.index], 1.0, "REPLACE")
                continue
            ds = sorted((min(seg_dist(v.co, a, b) for a, b in s), name) for name, s in segs.items())
            near = ds[0][0]
            picks = [(name, math.exp(-((d - near) / blend) ** 2)) for d, name in ds[:3] if d - near < blend * 2.5]
            total = sum(w for _, w in picks)
            for name, w in picks:
                ob.vertex_groups[name].add([v.index], w / total, "REPLACE")
    # One mesh, one material slot per tag (a scan keeps its own).
    for ob in objects:
        if keep and ob.name in keep:
            continue
        ob.data.materials.clear()
        ob.data.materials.append(material(ob.get("material", "FUR")))
    bpy.ops.object.select_all(action="DESELECT")
    for ob in objects:
        ob.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    bpy.ops.object.join()
    body = bpy.context.view_layer.objects.active
    body.name = NAME
    body.parent = rig
    mod = body.modifiers.new("armature", "ARMATURE")
    mod.object = rig
    return rig, body


def export(rig, body):
    bpy.ops.object.select_all(action="DESELECT")
    rig.select_set(True)
    body.select_set(True)
    bpy.ops.export_scene.gltf(
        filepath=OUT,
        export_format="GLB",
        use_selection=True,
        export_animations=False,
        export_skins=True,
        export_yup=True,
        export_apply=False,
        export_normals=True,
        export_tangents=False,
        export_morph=False,
        export_vertex_color="ACTIVE",
        export_materials="EXPORT",
    )
    tris = sum(len(p.vertices) - 2 for p in body.data.polygons)
    print(f"BUILT {NAME}: {tris} tris, {len(rig.data.bones)} bones -> {OUT}")


def preview(body, size):
    """Side, front three quarter and top views in one image, colored by the vertex colors."""
    if not PREVIEW:
        return
    scene.render.engine = "BLENDER_EEVEE_NEXT"
    scene.render.resolution_x, scene.render.resolution_y = 1500, 500
    world = bpy.data.worlds.new("w")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (0.55, 0.58, 0.62, 1)
    scene.world = world
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 3.0
    sun.rotation_euler = (0.8, 0.2, 0.6)
    scene.collection.objects.link(sun)
    lo = Vector([min(v.co[i] for v in body.data.vertices) for i in range(3)])
    hi = Vector([max(v.co[i] for v in body.data.vertices) for i in range(3)])
    c = (lo + hi) / 2
    tiles = []
    # From the right side, three quarters from the front, and head on (the model faces Blender -y).
    for k, (yaw, pitch) in enumerate([(0, 5), (-50, 15), (-90, 8)]):
        cam = bpy.data.objects.new(f"cam{k}", bpy.data.cameras.new(f"cam{k}"))
        cam.data.type = "ORTHO"
        cam.data.ortho_scale = size
        scene.collection.objects.link(cam)
        y, p = math.radians(yaw), math.radians(pitch)
        d = Vector((math.cos(y) * math.cos(p), math.sin(y) * math.cos(p), math.sin(p)))
        cam.location = c + d * 20
        cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
        scene.camera = cam
        scene.render.resolution_x = scene.render.resolution_y = 500
        tile = PREVIEW + f".{k}.png"
        scene.render.filepath = tile
        bpy.ops.render.render(write_still=True)
        tiles.append(tile)
    imgs = [bpy.data.images.load(t) for t in tiles]
    out = bpy.data.images.new("sheet", 1500, 500)
    import numpy as np

    px = np.zeros((500, 1500, 4), dtype=np.float32)
    for k, im in enumerate(imgs):
        a = np.array(im.pixels[:], dtype=np.float32).reshape(500, 500, 4)
        px[:, k * 500 : (k + 1) * 500] = a
    out.pixels = px.ravel()
    out.filepath_raw = PREVIEW
    out.file_format = "PNG"
    out.save()
    for t in tiles:
        os.remove(t)


# --- quadrupeds ----------------------------------------------------------------------------------------------------


def quadruped_rig(L):
    """Bones at the puppet's quad pivots (beasts.rs, QuadLook)."""
    bones = [("torso", (0, 0, 0), (0, L["hip"][1], 0)), ("head", L["neck"], tuple(L["neck"][i] + (0, 0.05, 0.2)[i] for i in range(3)))]
    jaw = tuple(L["neck"][i] + L["jaw_at"][i] for i in range(3))
    bones.append(("jaw", jaw, (jaw[0], jaw[1], jaw[2] + 0.15)))
    for front, joint in (("front", L["shoulder"]), ("back", L["hip"])):
        for side, s in (("n", -1), ("p", 1)):
            root = (s * joint[0], joint[1], joint[2])
            knee = (root[0], root[1] - L["thigh"], root[2])
            foot = (root[0], knee[1] - L["shin"], root[2])
            bones.append((f"leg_{front}_{side}_0", root, knee))
            bones.append((f"leg_{front}_{side}_1", knee, foot))
    t = L["tail"]
    for k in range(L["tail_n"]):
        a = (t[0], t[1], t[2] - k * L["tail_seg"])
        b = (t[0], t[1], t[2] - (k + 1) * L["tail_seg"])
        bones.append((f"tail_{k}", a, b))
    return bones


def quad_segments(L, spine, head, jaw):
    """Where each bone pulls on the body."""
    segs = {"torso": spine, "head": head, "jaw": jaw}
    for front, joint in (("front", L["shoulder"]), ("back", L["hip"])):
        for side, s in (("n", -1), ("p", 1)):
            root = (s * joint[0], joint[1], joint[2])
            knee = (root[0], root[1] - L["thigh"], root[2])
            foot = (root[0], knee[1] - L["shin"], root[2] + 0.05)
            segs[f"leg_{front}_{side}_0"] = [(root, knee)]
            segs[f"leg_{front}_{side}_1"] = [(knee, foot)]
    t = L["tail"]
    for k in range(L["tail_n"]):
        segs[f"tail_{k}"] = [((t[0], t[1], t[2] - k * L["tail_seg"]), (t[0], t[1], t[2] - (k + 1) * L["tail_seg"]))]
    return segs


def canine(dire=False):
    """A wolf: deep chest, narrow waist, long legs, long muzzle, pricked ears, bushy tail."""
    L = dict(shoulder=(0.14, 0.62, 0.42), hip=(0.14, 0.62, -0.42), thigh=0.3, shin=0.32, neck=(0.0, 0.8, 0.6), jaw_at=(0.0, -0.01, 0.2), tail=(0.0, 0.7, -0.62), tail_seg=0.17, tail_n=3)
    b = Body()
    # Trunk: deep chest and shoulders, tucked belly, rump.
    b.ellipsoid((0, 0.66, 0.3), (0.15, 0.2, 0.24))
    b.ellipsoid((0, 0.74, 0.42), (0.12, 0.12, 0.14))  # withers
    b.ellipsoid((0, 0.66, -0.05), (0.13, 0.14, 0.27))
    b.ellipsoid((0, 0.68, -0.4), (0.13, 0.14, 0.16))  # rump
    b.ellipsoid((0, 0.54, 0.32), (0.11, 0.1, 0.16))  # brisket
    # Neck and ruff.
    b.limb([(0, 0.72, 0.45), (0, 0.8, 0.58), (0, 0.86, 0.7)], [0.12, 0.1, 0.085])
    b.ellipsoid((0, 0.75, 0.55), (0.13, 0.14, 0.11))
    # Shoulders and thighs: muscle where the legs meet the body.
    for s in (-1, 1):
        b.ellipsoid((s * 0.1, 0.6, 0.4), (0.07, 0.14, 0.09))
        b.ellipsoid((s * 0.1, 0.58, -0.43), (0.075, 0.15, 0.11))
        # Front leg: forearm straight, slim pastern, paw.
        b.limb([(s * 0.13, 0.56, 0.42), (s * 0.135, 0.33, 0.43), (s * 0.135, 0.1, 0.44), (s * 0.135, 0.035, 0.46)], [0.055, 0.035, 0.026, 0.028])
        b.ellipsoid((s * 0.135, 0.025, 0.475), (0.033, 0.022, 0.045))
        # Back leg: thigh, gaskin, hock, long rear pastern, paw.
        b.limb([(s * 0.14, 0.52, -0.44), (s * 0.14, 0.33, -0.43), (s * 0.14, 0.17, -0.5), (s * 0.14, 0.04, -0.47)], [0.06, 0.04, 0.026, 0.026])
        b.ellipsoid((s * 0.14, 0.025, -0.45), (0.033, 0.022, 0.045))
    # Head: broad skull, stop, long tapering muzzle (upper jaw).
    b.ellipsoid((0, 0.9, 0.76), (0.085, 0.075, 0.09))
    b.limb([(0, 0.88, 0.84), (0, 0.86, 0.98), (0, 0.85, 1.07)], [0.05, 0.036, 0.024], stiff=2.5)
    for s in (-1, 1):
        b.ellipsoid((s * 0.055, 0.86, 0.79), (0.035, 0.04, 0.05))  # cheeks
    # Tail: straight back in the rest pose, bushy.
    b.limb([(0, 0.7, -0.58), (0, 0.7, -0.75), (0, 0.7, -0.95), (0, 0.7, -1.12)], [0.045, 0.06, 0.055, 0.025])
    body = b.mesh(tris=16000)

    fur, dark, light = (srgb(0x7a746a), srgb(0x4a4540), srgb(0xb8b0a2)) if not dire else (srgb(0x3e3c3a), srgb(0x22201e), srgb(0x6a6662))

    def coat(p, n):
        x, y, z = p
        top = max(0.0, n[1]) * 0.6 + max(0.0, (y - 0.7) / 0.2) * 0.5
        under = max(0.0, -n[1]) * 0.8 + max(0.0, (0.55 - y) / 0.2) * 0.4 if z > -0.5 else 0.0
        c = [fur[i] + (dark[i] - fur[i]) * min(1, top) for i in range(3)]
        c = [c[i] + (light[i] - c[i]) * min(1, under) for i in range(3)]
        # Pale chest and throat, dark saddle, lighter legs, dark muzzle tip and tail tip.
        if z > 0.45 and y < 0.8:
            c = [c[i] + (light[i] - c[i]) * 0.6 for i in range(3)]
        if y < 0.3:
            c = [c[i] + (light[i] - c[i]) * 0.35 for i in range(3)]
        if z > 0.98:
            c = [c[i] * 0.55 for i in range(3)]
        if z < -1.0:
            c = [c[i] * 0.45 for i in range(3)]
        v = 0.9 + 0.2 * noise.noise(Vector(p) * 9.0)
        return tuple(ci * v for ci in c)

    paint(body, coat)
    parts = [body]
    # Lower jaw, nose, eyes, ears, teeth, claws.
    jaw = piece("jaw", sphere(1.0, 12, 8), (0, 0.815, 0.94), (0.035, 0.022, 0.12), bone="jaw")
    solid(jaw, tuple(c * 0.85 for c in light))
    nose = piece("nose", sphere(1.0), (0, 0.865, 1.085), (0.022, 0.017, 0.016), bone="head", material="SKIN")
    solid(nose, srgb(0x141210))
    parts += [jaw, nose]
    for s in (-1, 1):
        eye = piece(f"eye{s}", sphere(1.0), (s * 0.045, 0.905, 0.86), (0.014, 0.012, 0.012), bone="head", material="GLOW" if dire else "SKIN")
        solid(eye, srgb(0xff5a2a) if dire else srgb(0x8a6a20))
        ear = piece(f"ear{s}", cone(0.035, 0.0, 0.1, 6), (s * 0.055, 0.96, 0.72), (1.0, 1.0, 0.45), turn=turn_to((s * 0.35, 1.0, -0.1)), bone="head")
        solid(ear, dark)
        parts += [eye, ear]
        for k in (0, 1):
            fang = piece(f"fang{s}{k}", cone(0.006, 0.0, 0.028, 5), (s * 0.018, 0.835 if k == 0 else 0.83, 1.03 - k * 0.015), turn=turn_to((0, -1 if k == 0 else 1, 0.1)), bone="head" if k == 0 else "jaw", material="BONE")
            solid(fang, srgb(0xe8e0c8))
            parts.append(fang)
        for front, z in (("front", 0.5), ("back", -0.41)):
            for t in (-1, 1):
                claw = piece(f"claw{s}{front}{t}", cone(0.006, 0.0, 0.02, 4), (s * 0.135 + t * 0.012, 0.012, z), turn=turn_to((0, -0.4, 1)), bone=f"leg_{front}_{'n' if s < 0 else 'p'}_1", material="BONE")
                solid(claw, srgb(0x2a2420))
                parts.append(claw)
    spine = [((0, 0.67, -0.55), (0, 0.68, 0.5))]
    head = [((0, 0.86, 0.66), (0, 0.86, 1.08))]
    jawseg = [((0, 0.815, 0.82), (0, 0.815, 1.05))]
    rig, body = skin(parts, quadruped_rig(L), quad_segments(L, spine, head, jawseg))
    export(rig, body)
    preview(body, 1.6)


def bear(polar=False):
    """A bear: heavy, shoulder hump, short thick legs, big paws, round ears, dished face, stub tail."""
    L = dict(shoulder=(0.26, 0.85, 0.5), hip=(0.26, 0.82, -0.5), thigh=0.42, shin=0.42, neck=(0.0, 1.05, 0.8), jaw_at=(0.0, -0.03 * 1.55, 0.08 * 1.55), tail=(0.0, 1.0, -0.85), tail_seg=0.1, tail_n=1)
    b = Body(resolution=0.026)
    b.ellipsoid((0, 1.05, 0.45), (0.36, 0.42, 0.4))
    b.ellipsoid((0, 1.32, 0.5), (0.24, 0.18, 0.26))  # hump
    b.ellipsoid((0, 1.02, -0.05), (0.38, 0.4, 0.45))
    b.ellipsoid((0, 1.0, -0.5), (0.34, 0.38, 0.3))
    b.ellipsoid((0, 0.78, 0.0), (0.3, 0.2, 0.5))  # belly hangs
    b.limb([(0, 1.12, 0.7), (0, 1.12, 0.85)], [0.24, 0.2])
    for s in (-1, 1):
        b.ellipsoid((s * 0.24, 0.9, 0.5), (0.13, 0.25, 0.17))
        b.ellipsoid((s * 0.24, 0.88, -0.52), (0.14, 0.27, 0.2))
        b.limb([(s * 0.26, 0.75, 0.5), (s * 0.26, 0.43, 0.5), (s * 0.26, 0.1, 0.52)], [0.12, 0.095, 0.085])
        b.ellipsoid((s * 0.26, 0.05, 0.57), (0.1, 0.055, 0.13))
        b.limb([(s * 0.26, 0.72, -0.52), (s * 0.26, 0.42, -0.5), (s * 0.26, 0.1, -0.52)], [0.13, 0.1, 0.085])
        b.ellipsoid((s * 0.26, 0.05, -0.47), (0.1, 0.055, 0.14))
    # Head: big round skull, short broad muzzle.
    b.ellipsoid((0, 1.14, 0.98), (0.2, 0.18, 0.2))
    b.limb([(0, 1.1, 1.08), (0, 1.07, 1.22), (0, 1.06, 1.3)], [0.11, 0.085, 0.065], stiff=2.5)
    b.ellipsoid((0, 1.0, -0.82), (0.07, 0.07, 0.06))
    body = b.mesh(voxel=0.016, tris=18000)
    if polar:
        fur, dark, light = srgb(0xeee8da), srgb(0xd0c8b8), srgb(0xfaf6ec)
    else:
        fur, dark, light = srgb(0x5a3e2a), srgb(0x3a2818), srgb(0x7e5e40)

    def coat(p, n):
        x, y, z = p
        c = [fur[i] + (dark[i] - fur[i]) * min(1, max(0.0, -n[1]) * 0.5 + max(0.0, (0.45 - y) / 0.4)) for i in range(3)]
        if z > 1.18:
            c = [c[i] + (light[i] - c[i]) * 0.6 for i in range(3)]
        v = 0.88 + 0.24 * noise.noise(Vector(p) * 6.0)
        return tuple(ci * v for ci in c)

    paint(body, coat)
    parts = [body]
    jaw = piece("jaw", sphere(1.0, 12, 8), (0, 1.0, 1.2), (0.075, 0.04, 0.12), bone="jaw")
    solid(jaw, light)
    nose = piece("nose", sphere(1.0), (0, 1.07, 1.355), (0.045, 0.032, 0.025), bone="head", material="SKIN")
    solid(nose, srgb(0x141210))
    parts += [jaw, nose]
    for s in (-1, 1):
        eye = piece(f"eye{s}", sphere(1.0), (s * 0.085, 1.18, 1.14), (0.016, 0.014, 0.012), bone="head", material="SKIN")
        solid(eye, srgb(0x1a1210))
        ear = piece(f"ear{s}", sphere(1.0), (s * 0.15, 1.3, 0.95), (0.055, 0.055, 0.025), bone="head")
        solid(ear, dark)
        parts += [eye, ear]
        for front, z in (("front", 0.68), ("back", -0.33)):
            for t in (-1.5, -0.5, 0.5, 1.5):
                claw = piece(f"claw{s}{front}{t}", cone(0.012, 0.0, 0.06, 5), (s * 0.26 + t * 0.035, 0.03, z), turn=turn_to((0, -0.5, 1)), bone=f"leg_{front}_{'n' if s < 0 else 'p'}_1", material="BONE")
                solid(claw, srgb(0x3a3028) if not polar else srgb(0x2a2420))
                parts.append(claw)
    spine = [((0, 1.0, -0.75), (0, 1.1, 0.75))]
    head = [((0, 1.1, 0.88), (0, 1.08, 1.35))]
    jawseg = [((0, 1.0, 1.05), (0, 1.0, 1.3))]
    rig, body = skin(parts, quadruped_rig(L), quad_segments(L, spine, head, jawseg), blend=0.08)
    export(rig, body)
    preview(body, 2.8)


# The horse's (and donkey's) pivots, shared with the puppet (beasts.rs, quad_look). The head bone sits at the base of
# the neck, so turning it lowers the whole neck and head to graze. The donkey is the same rig drawn at 0.78 scale.
EQUINE = dict(shoulder=(0.2, 1.2, 0.62), hip=(0.2, 1.2, -0.62), thigh=0.6, shin=0.6, neck=(0.0, 1.45, 0.72), jaw_at=(0.0, 0.3, 0.86), tail=(0.0, 1.45, -0.92), tail_seg=0.22, tail_n=3)


def equine(donkey=False):
    """A horse: deep barrel, long legs with hooves, a long arched neck, long head, mane and a long tail. The donkey:
    stockier, a bigger head, long ears, an upright mane, a thin tail with a tuft, pale muzzle and belly."""
    L = EQUINE
    b = Body(resolution=0.028)
    w = 1.08 if donkey else 1.0
    # Trunk.
    b.ellipsoid((0, 1.3, 0.0), (0.29 * w, 0.32, 0.6))
    b.ellipsoid((0, 1.3, 0.48), (0.27 * w, 0.35, 0.3))  # chest and shoulders
    b.ellipsoid((0, 1.52, 0.52), (0.13, 0.12, 0.22))  # withers
    b.ellipsoid((0, 1.38, -0.52), (0.29 * w, 0.3, 0.3))  # rump
    b.ellipsoid((0, 1.1, 0.0), (0.25 * w, 0.18, 0.5))  # belly
    # Neck: deep from below, narrow from the side, arching up and forward.
    neck = [(0, 1.42, 0.62), (0, 1.68, 0.86), (0, 1.92, 1.04), (0, 2.06, 1.14)] if not donkey else [(0, 1.42, 0.62), (0, 1.64, 0.84), (0, 1.84, 1.0), (0, 1.96, 1.1)]
    b.limb(neck, [0.2, 0.18, 0.155, 0.13])
    b.ellipsoid((0, 1.62, 0.78), (0.13, 0.24, 0.16))
    # Head: from the poll down to the muzzle.
    k = 1.15 if donkey else 1.0
    top = neck[-1]
    muzzle = (0, top[1] - 0.3 * k, top[2] + 0.5 * k)
    b.limb([top, (0, top[1] - 0.12 * k, top[2] + 0.25 * k), muzzle], [0.115 * k, 0.095 * k, 0.088 * k], stiff=2.5)
    b.ellipsoid((0, top[1] - 0.08 * k, top[2] + 0.1 * k), (0.1 * k, 0.14 * k, 0.15 * k))  # jowls
    b.ellipsoid((0, muzzle[1] - 0.02, muzzle[2] - 0.02), (0.085 * k, 0.08 * k, 0.09 * k))  # soft muzzle
    for s in (-1, 1):
        # Shoulders and haunches.
        b.ellipsoid((s * 0.17 * w, 1.12, 0.6), (0.09, 0.22, 0.12))
        b.ellipsoid((s * 0.17 * w, 1.15, -0.6), (0.12, 0.28, 0.2))
        # Front leg: forearm, knee, cannon, fetlock, pastern.
        b.limb([(s * 0.19, 1.05, 0.62), (s * 0.19, 0.62, 0.63), (s * 0.19, 0.25, 0.63), (s * 0.19, 0.1, 0.66)], [0.075, 0.05, 0.04, 0.045])
        # Back leg: gaskin back to the hock, then the cannon down.
        b.limb([(s * 0.19, 1.0, -0.62), (s * 0.19, 0.68, -0.72), (s * 0.19, 0.5, -0.74), (s * 0.19, 0.25, -0.68), (s * 0.19, 0.1, -0.64)], [0.09, 0.06, 0.05, 0.04, 0.045])
    # The tail, straight back in the rest pose along its bones (the puppet lets it hang): the dock and a long fall
    # of hair for the horse, a thin switch for the donkey (its tuft is added below).
    t0 = EQUINE["tail"]
    seg = EQUINE["tail_seg"]
    pts = [(0, t0[1], t0[2] + 0.06)] + [(0, t0[1] - 0.01 * k, t0[2] - seg * k) for k in range(1, 4)]
    b.limb(pts, [0.03, 0.025, 0.022, 0.02] if donkey else [0.07, 0.085, 0.09, 0.06])
    body = b.mesh(voxel=0.02, tris=18000)
    if donkey:
        coat_c, dark, pale = srgb(0x7c7166), srgb(0x3e3630), srgb(0xd8d0c4)
    else:
        coat_c, dark, pale = srgb(0x6e4226), srgb(0x1e1612), srgb(0xb08a68)

    def coat(p, n):
        x, y, z = p
        c = list(coat_c)
        shade = 0.85 + 0.15 * max(0.0, n[1])
        if donkey:
            # Pale belly, inner legs and muzzle; a dark stripe down the back.
            if n[1] < -0.65 and y < 1.12:
                c = [c[i] + (pale[i] - c[i]) * 0.7 for i in range(3)]
            if z > top[2] + 0.3 and y < top[1] - 0.05:
                c = list(pale)
            if abs(x) < 0.05 and n[1] > 0.6 and z < 0.6:
                c = [ci * 0.45 for ci in c]
            if z < -0.95:
                c = list(dark)
        else:
            # Black points: lower legs, muzzle; black mane and tail.
            if z < -0.9:
                c = list(dark)
            if y < 0.55:
                c = list(dark)
            if z > muzzle[2] - 0.12:
                c = [c[i] + (dark[i] - c[i]) * 0.6 for i in range(3)]
        v = (0.92 + 0.12 * noise.noise(Vector(p) * 5.0)) * shade
        return tuple(ci * v for ci in c)

    paint(body, coat)
    parts = [body]
    jaw = piece("jaw", sphere(1.0, 12, 8), (0, muzzle[1] - 0.05 * k, muzzle[2] - 0.1 * k), (0.06 * k, 0.035 * k, 0.1 * k), bone="jaw")
    solid(jaw, pale if donkey else coat_c)
    parts.append(jaw)
    hair = dark
    for s in (-1, 1):
        eye = piece(f"eye{s}", sphere(1.0), (s * 0.075 * k, top[1] - 0.03, top[2] + 0.12 * k), (0.02, 0.022, 0.026), bone="head", material="SKIN")
        solid(eye, srgb(0x100c0a))
        nostril = piece(f"nostril{s}", sphere(1.0), (s * 0.035 * k, muzzle[1] + 0.01, muzzle[2] + 0.06 * k), (0.016, 0.02, 0.012), bone="head", material="SKIN")
        solid(nostril, srgb(0x0e0a08))
        ear_len = 0.24 if donkey else 0.13
        ear = piece(f"ear{s}", cone(0.04 if donkey else 0.03, 0.0, ear_len, 6), (s * 0.05 * k, top[1] + 0.06, top[2] - 0.02), (1.0, 1.0, 0.5), turn=turn_to((s * 0.3, 1.0, -0.15)), bone="head")
        solid(ear, coat_c if not donkey else srgb(0x5a5048))
        parts += [eye, nostril, ear]
        for front, z in (("front", 0.66), ("back", -0.62)):
            hoof = piece(f"hoof{s}{front}", cone(0.065, 0.052, 0.1, 10), (s * 0.19, 0.0, z), bone=f"leg_{front}_{'n' if s < 0 else 'p'}_1", material="HIDE")
            solid(hoof, srgb(0x2a2420))
            parts.append(hoof)
    # Mane along the crest of the neck (bound to the head bone, so it follows a lowered neck), and the forelock.
    d = Vector(neck[-1]) - Vector(neck[0])
    up = Vector((0, d.z, -d.y)).normalized()
    radii = [0.2, 0.18, 0.155, 0.13]
    for i in range(12):
        t = i / 11
        a = Vector(lerp(neck[0], neck[-1], t))
        r = radii[min(int(t * 3), 2)] + (radii[min(int(t * 3), 2) + 1] - radii[min(int(t * 3), 2)]) * (t * 3 - min(int(t * 3), 2))
        at = tuple(a + up * (r * 0.92))
        m = piece(f"mane{i}", sphere(1.0, 8, 6), at, (0.03, 0.08, 0.06) if donkey else (0.05, 0.075, 0.09), bone="head" if t > 0.3 else "torso")
        solid(m, hair)
        parts.append(m)
    if not donkey:
        lock = piece("forelock", sphere(1.0, 8, 6), (0, top[1] + 0.02, top[2] + 0.1), (0.05, 0.04, 0.07), bone="head")
        solid(lock, hair)
        parts.append(lock)
    # Tail: straight back in the rest pose (the puppet lets it hang); a long switch for the horse, a tuft for the donkey.
    if donkey:
        t = L["tail"]
        tuft = piece("tuft", sphere(1.0, 8, 6), (0, t[1] - 0.03, t[2] - 3 * L["tail_seg"] + 0.04), (0.055, 0.055, 0.11), bone="tail_2")
        solid(tuft, hair)
        parts.append(tuft)
    spine = [((0, 1.3, -0.85), (0, 1.35, 0.6))]
    head = [((0, 1.5, 0.72), top), (top, muzzle)]
    jawseg = [((0, muzzle[1] - 0.05, muzzle[2] - 0.2), (0, muzzle[1] - 0.06, muzzle[2]))]
    rig, body = skin(parts, quadruped_rig(L), quad_segments(L, spine, head, jawseg), blend=0.08)
    export(rig, body)
    preview(body, 3.4)


SOURCES = os.environ.get("LUNGJA_SOURCES", os.path.expanduser("~/.local/share/lungja-assets/sources"))


def rat(giant=False):
    """Poly Haven's Street Rat (CC0, Sean Buckley), scaled to the game's big rats and rigged to the rat puppet.
    Its tail, which droops to the ground, is straightened onto the tail bones."""
    L = dict(shoulder=(0.12, 0.3, 0.32), hip=(0.14, 0.3, -0.12), thigh=0.14, shin=0.15, neck=(0.0, 0.42, 0.5), jaw_at=(0.0, -0.03 * 0.95, 0.14 * 0.95), tail=(0.0, 0.34, -0.34), tail_seg=0.16, tail_n=6)
    path = os.path.join(SOURCES, "polyhaven", "street_rat", "street_rat_2k.gltf")
    bpy.ops.import_scene.gltf(filepath=path)
    src = [o for o in bpy.data.objects if o.type == "MESH"][0]
    src.data.transform(src.matrix_world)
    src.matrix_world = Matrix()
    src.parent = None
    me = src.data
    # Puppet z from the scan's y: nose (y -0.041) to 0.88, tail root (y 0.038) to -0.335.
    s = (0.88 + 0.335) / (0.041 + 0.038)
    c = 0.88 - 0.041 * s
    for v in me.vertices:
        x, y, z = v.co
        pz = -y * s + c
        v.co = P(x * s, z * s, pz)
    # Straighten the tail: behind its root, move each slice so its middle runs straight and level, at the height of
    # the first slice that is only tail (narrow), easing in from the rump. It need not sit on the bones' line, only be
    # straight like the chain of tail bones.
    root = L["tail"][2]
    back = lambda v: root - -v.co.y  # meters behind the tail's root
    tail = [v for v in me.vertices if back(v) > 0]
    slices = {}
    for v in tail:
        slices.setdefault(int(back(v) / 0.04), []).append(v)
    centre = {k: (sum(v.co.x for v in vs) / len(vs), sum(v.co.z for v in vs) / len(vs)) for k, vs in slices.items()}
    width = {k: max(abs(v.co.x) for v in vs) for k, vs in slices.items()}
    first = min(k for k in slices if width[k] < 0.05)
    level = centre[first][1]
    for v in tail:
        k = int(back(v) / 0.04)
        if k < first:
            continue
        cx, cz = centre[k]
        f = min(1.0, (k - first + 1) / 3.0)
        v.co.x -= cx * f
        v.co.z += (level - cz) * f
    decimate(src, 10000)
    # Keep only the color photo, at 1k.
    mat = src.material_slots[0].material
    nt = mat.node_tree
    bsdf = next(n for n in nt.nodes if n.type == "BSDF_PRINCIPLED")
    img = None
    for link in list(nt.links):
        if link.to_node == bsdf and link.to_socket.name == "Base Color":
            img = link.from_node.image
    for n in list(nt.nodes):
        if n.type == "TEX_IMAGE" and n.image != img:
            nt.nodes.remove(n)
        elif n.type == "NORMAL_MAP":
            nt.nodes.remove(n)
    if img is not None and img.size[0] > 1024:
        img.scale(1024, 1024)
    mat.name = "rat"
    src["material"] = None
    tint = (0.62, 0.55, 0.5) if giant else (1.0, 1.0, 1.0)
    solid(src, tint)
    parts = [src]
    if giant:
        for side in (-1, 1):
            eye = piece(f"eye{side}", sphere(1.0), (side * 0.085, 0.29, 0.715), (0.02, 0.02, 0.02), bone="head", material="GLOW")
            solid(eye, srgb(0xff3a2a))
            parts.append(eye)
    spine = [((0, 0.3, -0.33), (0, 0.32, 0.45))]
    head = [((0, 0.32, 0.52), (0, 0.27, 0.88))]
    jawseg = [((0, 0.2, 0.62), (0, 0.22, 0.86))]
    keep = {o: o.data.materials[0] if o.data.materials else None for o in parts}
    rig, body = skin_keep(parts, quadruped_rig(L), quad_segments(L, spine, head, jawseg), blend=0.05)
    export(rig, body)
    preview(body, 2.4)


def skin_keep(objects, bones, segments, blend):
    """`skin` for pieces that bring their own material (a scan): only the added pieces get tagged materials."""
    own = [o for o in objects if o.get("material") is None]
    for o in own:
        o["bone"] = None
    mats = {o.name: list(o.data.materials) for o in own}
    rig, body = skin(objects, bones, segments, blend, keep=mats)
    return rig, body


# --- dragon --------------------------------------------------------------------------------------------------------

DRAGONS = {
    "ruby": (0x8a1e1e, 0xd8a060, 0x2a1a14),
    "emerald": (0x2a6a3a, 0xb8c870, 0x2a2a1a),
    "sapphire": (0x2a4a8a, 0xa8c8e0, 0xe8e8f0),
    "golden": (0xc89a30, 0xf0d890, 0x6a4a1a),
}


def horn(name, base, mid, tip, r, bone, color):
    """A curved horn, spike or claw: a tapering tube along a bezier through base, mid and tip (puppet)."""
    pts = []
    for i in range(7):
        t = i / 6
        pts.append(V([(1 - t) ** 2 * base[k] + 2 * (1 - t) * t * mid[k] + t * t * tip[k] for k in range(3)]))
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    seg = 7
    rings = []
    for i, p in enumerate(pts):
        d = (pts[min(i + 1, 6)] - pts[max(i - 1, 0)]).normalized()
        q = Vector((0, 0, 1)).rotation_difference(d)
        rr = r * (1 - i / 6) + 0.002
        rings.append([bm.verts.new(p + q @ Vector((math.cos(a) * rr, math.sin(a) * rr, 0))) for a in [j / seg * math.tau for j in range(seg)]])
    for i in range(6):
        for j in range(seg):
            bm.faces.new([rings[i][j], rings[i][(j + 1) % seg], rings[i + 1][(j + 1) % seg], rings[i + 1][j]])
    bm.faces.new(list(reversed(rings[0])))
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    scene.collection.objects.link(ob)
    for p in me.polygons:
        p.use_smooth = True
    ob["bone"] = bone
    ob["material"] = "BONE"
    solid(ob, color)
    return ob


def sheet(name, tris_pts, bone, color, material="HIDE"):
    """A two sided membrane from triangles (puppet points), subdivided and sagging a little."""
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    for a, b, c in tris_pts:
        bm.faces.new([bm.verts.new(V(a)), bm.verts.new(V(b)), bm.verts.new(V(c))])
    bmesh.ops.remove_doubles(bm, verts=bm.verts[:], dist=1e-4)
    bmesh.ops.subdivide_edges(bm, edges=bm.edges[:], cuts=4, use_grid_fill=True)
    for v in bm.verts:
        v.co.z -= 0.08 * (noise.noise(v.co * 0.7) + 0.6)
    back = bmesh.ops.duplicate(bm, geom=bm.faces[:])["geom"]
    bmesh.ops.reverse_faces(bm, faces=[g for g in back if isinstance(g, bmesh.types.BMFace)])
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    scene.collection.objects.link(ob)
    ob["bone"] = bone
    ob["material"] = material
    solid(ob, color)
    return ob


def dragon(breed):
    """A four legged winged dragon on the puppet's dragon bones (beasts.rs, draw_dragon), straight in the rest pose:
    neck and tail level, wings spread flat."""
    scale_c, belly_c, horn_c = (srgb(c) for c in DRAGONS[breed])
    b = Body(resolution=0.07)
    # Body: deep chest, powerful shoulders and haunches, belly, withers under the wings.
    b.ellipsoid((0, 2.05, 0.95), (0.9, 0.95, 1.1))
    b.ellipsoid((0, 2.1, -0.35), (0.95, 0.9, 1.15))
    b.ellipsoid((0, 1.7, 0.3), (0.75, 0.55, 1.45))
    b.ellipsoid((0, 2.55, 0.9), (0.55, 0.35, 0.6))
    # Neck, thick at the shoulders.
    b.limb([(0, 2.4, 1.6), (0, 2.45, 2.5), (0, 2.45, 3.5), (0, 2.45, 4.6)], [0.62, 0.48, 0.4, 0.34])
    # Head: skull with brow ridges and cheekbones, a long snout.
    b.ellipsoid((0, 2.55, 4.95), (0.42, 0.36, 0.45))
    for s in (-1, 1):
        b.ellipsoid((s * 0.24, 2.72, 5.05), (0.14, 0.1, 0.25))
        b.ellipsoid((s * 0.3, 2.45, 4.95), (0.12, 0.16, 0.3))
    b.limb([(0, 2.5, 5.2), (0, 2.47, 5.7), (0, 2.45, 6.1)], [0.3, 0.22, 0.16])
    # Tail, tapering.
    b.limb([(0, 1.95, -1.3 - k * 0.8) for k in range(8)], [0.62, 0.5, 0.42, 0.34, 0.26, 0.19, 0.12, 0.06])
    # Legs: heavy thighs, scaled shins, splayed feet.
    legs = (("front", 1.75, 1.2), ("back", 1.65, -0.85))
    for s in (-1, 1):
        for _, y, z in legs:
            b.ellipsoid((s * 0.78, y - 0.25, z), (0.35, 0.6, 0.45))
            b.limb([(s * 0.85, y - 0.3, z), (s * 0.85, y - 0.8, z + 0.05), (s * 0.85, y - 1.55, z + 0.1)], [0.3, 0.22, 0.17])
            b.ellipsoid((s * 0.85, y - 1.62, z + 0.28), (0.24, 0.1, 0.34))
    body = b.mesh(voxel=0.04, smooth=5, rough=0.012, tris=26000)

    def hide(p, n):
        x, y, z = p
        under = max(0.0, -n[1]) * 0.9 if abs(x) < 0.7 and y < 2.6 else 0.0
        c = [scale_c[i] + (belly_c[i] - scale_c[i]) * min(1, under) for i in range(3)]
        c = [ci * (1 - max(0.0, n[1]) * 0.35) for ci in c]
        v = 0.85 + 0.3 * abs(noise.noise(Vector(p) * 3.0))
        return tuple(ci * v for ci in c)

    paint(body, hide)
    body["material"] = "HIDE"
    parts = [body]
    # A crest of spikes from the neck to the tail.
    for k in range(16):
        z = 4.4 - k * 0.55
        y = 2.82 if z > 1.5 else (2.95 - (z - 0.5) ** 2 * 0.03 if z > -1.3 else 2.5 - (-1.3 - z) * 0.08)
        if z >= 1.85:
            bone = "neck_%d" % min(2, int((z - 1.85) / 1.0))
        elif z > -1.5:
            bone = "torso"
        else:
            bone = "tail_%d" % min(5, int((-1.5 - z) / 0.8))
        size = 0.32 if -1.5 < z < 1.85 else 0.2
        parts.append(horn(f"spike{k}", (0, y - 0.1, z), (0, y + size * 0.6, z - 0.08), (0, y + size, z - 0.25), size * 0.35, bone, horn_c))
    spade = piece("spade", sphere(1.0, 8, 6), (0, 1.95, -6.75), (0.45, 0.06, 0.6), bone="tail_5", material="HIDE")
    solid(spade, scale_c)
    parts.append(spade)
    # Horns, glowing eyes, nostrils, teeth, the lower jaw.
    for s in (-1, 1):
        parts.append(horn(f"horn{s}", (s * 0.25, 2.82, 4.85), (s * 0.45, 3.05, 4.4), (s * 0.5, 3.15, 3.8), 0.12, "head", horn_c))
        parts.append(horn(f"horn2{s}", (s * 0.36, 2.65, 4.7), (s * 0.55, 2.7, 4.4), (s * 0.62, 2.62, 4.05), 0.07, "head", horn_c))
        eye = piece(f"eye{s}", sphere(1.0), (s * 0.3, 2.72, 5.32), (0.07, 0.06, 0.07), bone="head", material="GLOW")
        solid(eye, srgb(0xffc83a))
        nostril = piece(f"nostril{s}", sphere(1.0), (s * 0.1, 2.6, 6.12), (0.04, 0.03, 0.04), bone="head", material="SKIN")
        solid(nostril, srgb(0x1a1010))
        parts += [eye, nostril]
        for k in range(6):
            z = 5.5 + k * 0.12
            up = piece(f"tooth{s}{k}", cone(0.035, 0.0, 0.12, 4), (s * (0.17 - k * 0.012), 2.3, z), turn=turn_to((0, -1, 0.15)), bone="head", material="BONE")
            lo = piece(f"ltooth{s}{k}", cone(0.03, 0.0, 0.1, 4), (s * (0.15 - k * 0.012), 2.27, z + 0.05), turn=turn_to((0, 1, 0.1)), bone="jaw", material="BONE")
            solid(up, srgb(0xf0ead8))
            solid(lo, srgb(0xf0ead8))
            parts += [up, lo]
    jaw = piece("jaw", sphere(1.0, 14, 9), (0, 2.22, 5.65), (0.24, 0.1, 0.55), bone="jaw", material="HIDE")
    solid(jaw, belly_c)
    parts.append(jaw)
    for s in (-1, 1):
        for front, y, z in legs:
            for t in (-1, 0, 1):
                parts.append(horn(f"claw{s}{front}{t}", (s * 0.85 + t * 0.14, y - 1.62, z + 0.55), (s * 0.85 + t * 0.15, y - 1.64, z + 0.75), (s * 0.85 + t * 0.16, y - 1.72, z + 0.85), 0.05, f"leg_{front}_{'n' if s < 0 else 'p'}_1", horn_c))
    # Wings: an arm along x, then three fingers with the membrane between them and back to the body.
    for s, side in ((-1, "n"), (1, "p")):
        root, wrist = (s * 0.6, 2.75, 0.8), (s * 2.4, 2.75, 0.8)
        arm = Body(resolution=0.05)
        arm.limb([root, wrist], [0.17, 0.11])
        arm_ob = arm.mesh(voxel=0.035, smooth=3, rough=0.0, tris=1500)
        arm_ob["bone"], arm_ob["material"] = f"wing_{side}_0", "HIDE"
        solid(arm_ob, scale_c)
        tips = [(wrist[0] + s * 2.6, wrist[1] + 0.2, wrist[2] - 0.6), (wrist[0] + s * 2.4, wrist[1], wrist[2] - 1.6), (wrist[0] + s * 1.6, wrist[1] - 0.1, wrist[2] - 2.4)]
        fingers = Body(resolution=0.04)
        for t in tips:
            fingers.limb([wrist, t], [0.07, 0.025])
        f_ob = fingers.mesh(voxel=0.03, smooth=3, rough=0.0, tris=2500)
        f_ob["bone"], f_ob["material"] = f"wing_{side}_1", "HIDE"
        solid(f_ob, scale_c)
        anchor = (s * 0.8, 2.45, -0.4)
        tri = [(wrist, (wrist[0], wrist[1], wrist[2] + 0.1), tips[0]), (wrist, tips[0], tips[1]), (wrist, tips[1], tips[2]), (wrist, tips[2], anchor)]
        parts += [arm_ob, f_ob, sheet(f"membrane{side}", tri, f"wing_{side}_1", tuple(c * 0.7 for c in scale_c))]
    # Bones, straight in the rest pose.
    bones = [("torso", (0, 0, 0), (0, 2.0, 0))]
    segs = {"torso": [((0, 2.0, -1.4), (0, 2.1, 1.7))], "head": [((0, 2.5, 4.8), (0, 2.45, 6.2))], "jaw": [((0, 2.25, 5.2), (0, 2.25, 6.1))]}
    for k in range(3):
        bones.append((f"neck_{k}", (0, 2.45, 1.85 + k), (0, 2.45, 2.85 + k)))
        segs[f"neck_{k}"] = [((0, 2.45, 1.85 + k), (0, 2.45, 2.85 + k))]
    bones += [("head", (0, 2.45, 4.85), (0, 2.45, 5.6)), ("jaw", (0, 2.37, 5.1), (0, 2.3, 5.9))]
    for k in range(6):
        bones.append((f"tail_{k}", (0, 1.95, -1.5 - 0.8 * k), (0, 1.95, -2.3 - 0.8 * k)))
        segs[f"tail_{k}"] = [((0, 1.95, -1.5 - 0.8 * k), (0, 1.95, -2.3 - 0.8 * k))]
    for s, side in ((-1, "n"), (1, "p")):
        for front, y, z in legs:
            root, knee, foot = (s * 0.85, y, z), (s * 0.85, y - 0.8, z), (s * 0.85, y - 1.65, z)
            bones += [(f"leg_{front}_{side}_0", root, knee), (f"leg_{front}_{side}_1", knee, foot)]
            segs[f"leg_{front}_{side}_0"] = [(root, knee)]
            segs[f"leg_{front}_{side}_1"] = [(knee, (s * 0.85, y - 1.7, z + 0.3))]
        bones += [(f"wing_{side}_0", (s * 0.6, 2.75, 0.8), (s * 2.4, 2.75, 0.8)), (f"wing_{side}_1", (s * 2.4, 2.75, 0.8), (s * 4.0, 2.75, 0.2))]
    rig, body = skin(parts, bones, segs, blend=0.18)
    export(rig, body)
    preview(body, 15.0)


# --- serpent -------------------------------------------------------------------------------------------------------


def serpent():
    """A great burrowing worm: a ringed, plated body and a round maw lined with teeth. Built as a straight column; the
    puppet bends it along its strike (beasts.rs, draw_worm)."""
    rings = 9
    step = 3.4 / rings
    skin_c, plate_c = srgb(0x8a6a4a), srgb(0x5a4030)
    b = Body(resolution=0.035)
    b.limb([(0, k * step, 0) for k in range(rings + 1)], [0.62 - k * 0.025 for k in range(rings + 1)])
    for k in range(rings):
        r = 0.62 - k * 0.025
        b.ellipsoid((0, k * step + step * 0.8, 0), (r * 1.07, 0.07, r * 1.07))
    b.ellipsoid((0, 3.5, 0), (0.5, 0.2, 0.5))
    body = b.mesh(voxel=0.025, smooth=4, rough=0.01, tris=20000)

    def color(p, n):
        ridge = 1.0 if (p[1] / step) % 1.0 > 0.7 else 0.0
        c = [skin_c[i] + (plate_c[i] - skin_c[i]) * ridge for i in range(3)]
        v = 0.85 + 0.3 * abs(noise.noise(Vector(p) * 4.0))
        return tuple(ci * v for ci in c)

    paint(body, color)
    body["material"] = "HIDE"
    parts = [body]
    throat = piece("throat", cone(0.38, 0.0, 0.5, 14), (0, 3.62, 0), turn=turn_to((0, -1, 0)), bone="head", material="SKIN")
    solid(throat, srgb(0x4a1414))
    parts.append(throat)
    for ring, (r, y) in enumerate(((0.44, 3.6), (0.32, 3.5))):
        for k in range(14):
            a = k / 14 * math.tau + ring * 0.2
            tooth = piece(f"tooth{ring}_{k}", cone(0.04, 0.0, 0.18, 4), (math.cos(a) * r, y, math.sin(a) * r), turn=turn_to((-math.cos(a), 0.6, -math.sin(a))), bone="head", material="BONE")
            solid(tooth, srgb(0xf0e6c8))
            parts.append(tooth)
    for k in range(3):
        a = k / 3 * math.tau
        parts.append(horn(f"mandible{k}", (math.cos(a) * 0.5, 3.45, math.sin(a) * 0.5), (math.cos(a) * 0.85, 3.85, math.sin(a) * 0.85), (math.cos(a) * 0.3, 4.2, math.sin(a) * 0.3), 0.09, "head", plate_c))
    for k in range(rings):
        r = 0.62 - k * 0.025
        for j in range(4):
            a = j / 4 * math.tau + k * 0.4
            spike = piece(f"spine{k}_{j}", cone(0.06, 0.0, 0.2, 4), (math.cos(a) * r, k * step + step * 0.8, math.sin(a) * r), turn=turn_to((math.cos(a), 0.3, math.sin(a))), bone=f"ring_{k}", material="BONE")
            solid(spike, plate_c)
            parts.append(spike)
    bones = [(f"ring_{k}", (0, k * step, 0), (0, (k + 1) * step, 0)) for k in range(rings)]
    bones.append(("head", (0, 3.4, 0), (0, 3.9, 0)))
    segs = {f"ring_{k}": [((0, k * step, 0), (0, (k + 1) * step, 0))] for k in range(rings)}
    segs["head"] = [((0, 3.4, 0), (0, 3.7, 0))]
    rig, body = skin(parts, bones, segs, blend=0.12)
    export(rig, body)
    preview(body, 5.0)


# --- pixie ---------------------------------------------------------------------------------------------------------

PIXIE_CENTER = (0.0, 1.55, 0.0)


def wing(name, root, length, width, bone, seed):
    """An insect wing along +x from `root` (puppet): a long rounded membrane, two sided, with darker veins."""
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    nu, nv = 14, 6
    rows = []
    for i in range(nu + 1):
        u = i / nu
        # Narrow at the root, widest past the middle, rounded tip.
        half = width * math.sin(math.pi * min(1.0, u * 1.05)) ** 0.7 * (0.35 + 0.65 * u ** 0.5)
        sweep = -0.25 * width * u * u
        row = []
        for j in range(nv + 1):
            v = j / nv * 2 - 1
            p = (root[0] + u * length, root[1] + 0.004 * math.sin(u * 3 + v), root[2] + sweep + v * half)
            row.append(bm.verts.new(V(p)))
        rows.append(row)
    for i in range(nu):
        for j in range(nv):
            bm.faces.new([rows[i][j], rows[i + 1][j], rows[i + 1][j + 1], rows[i][j + 1]])
    back = bmesh.ops.duplicate(bm, geom=bm.faces[:])["geom"]
    bmesh.ops.reverse_faces(bm, faces=[g for g in back if isinstance(g, bmesh.types.BMFace)])
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    scene.collection.objects.link(ob)
    ob["bone"] = bone
    ob["material"] = "GLOW"
    rnd = random.Random(seed)
    lines = [rnd.uniform(-0.8, 0.8) for _ in range(4)]

    def veins(p, n):
        u = max(0.0, (p[0] - root[0]) / length)
        v = (p[2] - root[2]) / max(width, 1e-6)
        near = min(abs(v - l * (0.3 + 0.7 * u)) for l in lines + [0.0])
        dark = 1.0 if near < 0.05 else 0.0
        edge = 1.0 if abs(v) > 0.85 * (0.35 + 0.65 * u ** 0.5) else 0.0
        c = (0.72, 0.86, 0.95)
        k = 1.0 - 0.45 * max(dark, edge)
        return (c[0] * k, c[1] * k, c[2] * k)

    paint(ob, veins)
    return ob


def pixie():
    """A pixie: a tiny MakeHuman woman (tools/blender/people/pixie_body.json, 45 cm) with her arms lowered, on the
    puppet's pixie bones (beasts.rs, draw_pixie): body, head (moving with the body, so hitboxes know the head), arm_n
    and arm_p, and four glowing insect wings."""
    src = os.environ.get("LUNGJA_PIXIE_BODY", os.path.join(SOURCES, "build", "pixie_body.glb"))
    bpy.ops.import_scene.gltf(filepath=src)
    rig = next(o for o in bpy.data.objects if o.type == "ARMATURE")
    # Skin under the suit, found in the rest pose (a ray out along the normal meets the suit): deleted, so it
    # cannot poke through once the arms are lowered.
    from mathutils.bvhtree import BVHTree
    dg = bpy.context.evaluated_depsgraph_get()
    meshes = [o for o in bpy.data.objects if o.type == "MESH" and o.parent == rig]
    suits = [o for o in meshes if "suit" in o.name]
    trees = []
    for o in suits:
        me = bpy.data.meshes.new_from_object(o.evaluated_get(dg))
        me.transform(o.matrix_world)
        trees.append(BVHTree.FromPolygons([v.co.copy() for v in me.vertices], [list(p.vertices) for p in me.polygons]))
    covered = set()
    body_ob = next(o for o in meshes if o.name.endswith(".body"))
    me = bpy.data.meshes.new_from_object(body_ob.evaluated_get(dg))
    me.transform(body_ob.matrix_world)
    for v in me.vertices:
        n = v.normal
        if any(t.ray_cast(v.co + n * 1e-5, n, 0.012)[0] is not None for t in trees):
            covered.add(v.index)
    print("PIXIE covered skin", len(covered), "of", len(me.vertices))
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="POSE")
    # Arms down at the sides, a little out from the body: turn each upper arm about the forward axis.
    for side in ("l", "r"):
        pb = rig.pose.bones[f"upperarm_{side}"]
        head = pb.head.copy()
        out = 1.0 if (rig.matrix_world @ head).x > 0 else -1.0
        turn = Matrix.Translation(head) @ Matrix.Rotation(math.radians(80) * out, 4, "Y") @ Matrix.Translation(-head)
        pb.matrix = turn @ pb.matrix
        bpy.context.view_layer.update()
        for bone in (f"lowerarm_{side}",):
            p2 = rig.pose.bones[bone]
            p2.rotation_mode = "XYZ"
    bpy.ops.object.mode_set(mode="OBJECT")
    bpy.context.view_layer.update()
    shoulders = {}
    for side in ("l", "r"):
        h = rig.matrix_world @ rig.pose.bones[f"upperarm_{side}"].head
        shoulders["p" if h.x > 0 else "n"] = h
    # The puppet's center (where the body hangs between the wings) is at her waist.
    lift = PIXIE_CENTER[1] - 0.27
    arm_groups = {side: {f"{b}_{s}" for b in ("upperarm", "lowerarm", "hand") for s in (side,)} | {f"{f}_0{k}_{side}" for f in ("index", "middle", "ring", "pinky", "thumb") for k in (1, 2, 3)} for side in ("l", "r")}
    dg = bpy.context.evaluated_depsgraph_get()
    parts = []
    for o in [o for o in bpy.data.objects if o.type == "MESH" and o.parent == rig]:
        names = {g.index: g.name for g in o.vertex_groups}
        weights = []
        for v in o.data.vertices:
            w = {"l": 0.0, "r": 0.0, "head": 0.0}
            for g in v.groups:
                n = names.get(g.group)
                if n == "head":
                    w["head"] += g.weight
                for side in ("l", "r"):
                    if n in arm_groups[side]:
                        w[side] += g.weight
            weights.append(w)
        me = bpy.data.meshes.new_from_object(o.evaluated_get(dg))
        me.transform(o.matrix_world)
        me.transform(Matrix.Translation((0, 0, lift)))
        new = bpy.data.objects.new(o.name + ".pixie", me)
        scene.collection.objects.link(new)
        new.data.materials.clear()
        for m in o.data.materials:
            if o.name.endswith(".body"):
                m.name = "mat_SKIN"
            new.data.materials.append(m)
        for g in ("body", "head", "arm_n", "arm_p", "wing_n_0", "wing_n_1", "wing_p_0", "wing_p_1"):
            new.vertex_groups.new(name=g)
        for i, w in enumerate(weights):
            # Which side's "l" is depends on where it stands: +x is arm_p.
            wl, wr = w["l"], w["r"]
            pl = "arm_p" if shoulders.get("p") is not None and (rig.matrix_world @ rig.pose.bones["upperarm_l"].head).x > 0 else "arm_n"
            pr = "arm_n" if pl == "arm_p" else "arm_p"
            arm = min(1.0, wl + wr)
            head = min(w["head"], 1.0 - arm)
            if head > 0:
                new.vertex_groups["head"].add([i], head, "REPLACE")
            if wl > 0:
                new.vertex_groups[pl].add([i], min(1.0, wl), "REPLACE")
            if wr > 0:
                new.vertex_groups[pr].add([i], min(1.0, wr), "REPLACE")
            new.vertex_groups["body"].add([i], 1.0 - arm - head, "REPLACE")
        if o is body_ob and covered:
            bm = bmesh.new()
            bm.from_mesh(new.data)
            bm.verts.ensure_lookup_table()
            bmesh.ops.delete(bm, geom=[bm.verts[i] for i in covered], context="VERTS")
            bm.to_mesh(new.data)
            bm.free()
        new["custom"] = True
        new["material"] = None
        for p in new.data.polygons:
            p.use_smooth = True
        parts.append(new)
    for o in [o for o in bpy.data.objects if o not in parts]:
        bpy.data.objects.remove(o)
    keep = {o.name: list(o.data.materials) for o in parts}
    c = PIXIE_CENTER
    roots = {}
    for side, s in (("n", -1), ("p", 1)):
        for k, (y, length, width) in enumerate(((0.06, 0.2, 0.06), (-0.02, 0.15, 0.045))):
            root = (c[0] + s * 0.02, c[1] + y, c[2] - 0.05)
            roots[(side, k)] = root
            parts.append(wing(f"wing{side}{k}", root, length, width, f"wing_{side}_{k}", hash((side, k)) & 0xffff))
    sh = {side: (v.x, v.z + lift, -v.y) for side, v in shoulders.items()}
    print("PIXIE shoulders", {k: tuple(round(x, 4) for x in v) for k, v in sh.items()}, "relative", {k: tuple(round(v[i] - c[i], 4) for i in range(3)) for k, v in sh.items()})
    # The head turns about the body's pivot: the puppet poses both alike.
    bones = [("body", c, (c[0], c[1] + 0.2, c[2])), ("head", c, (c[0], c[1] + 0.1, c[2] + 0.05))]
    for side in ("n", "p"):
        a = sh[side]
        bones.append((f"arm_{side}", a, (a[0], a[1] - 0.12, a[2])))
        for k in (0, 1):
            r = roots[(side, k)]
            bones.append((f"wing_{side}_{k}", r, (r[0] + 0.15, r[1], r[2])))
    rig2, body = skin(parts, bones, {}, keep=keep)
    export(rig2, body)
    preview(body, 0.7)


BUILDERS = {
    "wolf": lambda: canine(),
    "dire_wolf": lambda: canine(dire=True),
    "bear": lambda: bear(),
    "polar_bear": lambda: bear(polar=True),
    "rat": lambda: rat(),
    "giant_rat": lambda: rat(giant=True),
    "serpent": serpent,
    "pixie": pixie,
    "horse": lambda: equine(),
    "donkey": lambda: equine(donkey=True),
}
for _breed in DRAGONS:
    BUILDERS[f"dragon_{_breed}"] = (lambda b: lambda: dragon(b))(_breed)

if NAME not in BUILDERS:
    raise SystemExit(f"unknown creature {NAME}; known: {', '.join(BUILDERS)}")
BUILDERS[NAME]()
