"""Cuts first person arms out of a people model: the gloved hand curled around a grip and the sleeve back to the
middle of the forearm, for assets/models/arms.

    blender -b --python tools/blender/build_arms.py -- <person.glb> <out_dir> <race> [preview.png]

Writes <race>_l.glb and <race>_r.glb. The meshes stay in the person model's own space, in its rest pose with the
fingers curled; the game puts them in the frame of the model's hand slot (`handslot.l` / `handslot.r`, where held
things are gripped), so an arm holds the realistic weapons exactly as the people do (crates/game/src/character.rs).
"""

import math
import os
import sys

import bmesh
import bpy
from mathutils import Euler, Vector

argv = sys.argv[sys.argv.index("--") + 1:]
SRC, OUT_DIR, RACE = argv[0], argv[1], argv[2]
PREVIEW = argv[3] if len(argv) > 3 else None

# How far each finger joint curls (degrees), base to tip; the thumb wraps across.
CURL = {"index": (65, 85, 55), "middle": (70, 90, 55), "ring": (75, 90, 55), "pinky": (80, 90, 55)}
THUMB = (25, 30, 35)
KEEP = ("body", "gloves", "tunic", "robe", "suit", "sleeve")
FOREARM = 0.24


def build(side):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=SRC)
    rig = next(o for o in bpy.data.objects if o.type == "ARMATURE")
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="POSE")
    for finger, angles in CURL.items():
        for k, a in enumerate(angles):
            pb = rig.pose.bones.get(f"{finger}_0{k + 1}_{side}")
            if pb:
                pb.rotation_mode = "XYZ"
                pb.rotation_euler = Euler((math.radians(a), 0, 0))
    for k, a in enumerate(THUMB):
        pb = rig.pose.bones.get(f"thumb_0{k + 1}_{side}")
        if pb:
            pb.rotation_mode = "XYZ"
            pb.rotation_euler = Euler((math.radians(a), 0, math.radians(-15 if side == "r" else 15)))
    bpy.ops.object.mode_set(mode="OBJECT")
    bpy.context.view_layer.update()
    wrist = rig.matrix_world @ rig.pose.bones[f"hand_{side}"].head
    elbow = rig.matrix_world @ rig.pose.bones[f"lowerarm_{side}"].head
    along = (elbow - wrist).normalized()
    groups = {f"lowerarm_{side}", f"hand_{side}"} | {f"{f}_0{k}_{side}" for f in list(CURL) + ["thumb"] for k in (1, 2, 3)}
    dg = bpy.context.evaluated_depsgraph_get()
    kept = []
    for o in [o for o in bpy.data.objects if o.type == "MESH"]:
        if not any(k in o.name.lower() for k in KEEP):
            bpy.data.objects.remove(o)
            continue
        names = {g.index: g.name for g in o.vertex_groups}
        weights = [sum(g.weight for g in v.groups if names.get(g.group) in groups) for v in o.data.vertices]
        me = bpy.data.meshes.new_from_object(o.evaluated_get(dg))
        me.transform(o.matrix_world)
        bm = bmesh.new()
        bm.from_mesh(me)
        bm.verts.ensure_lookup_table()
        drop = [v for v in bm.verts if weights[v.index] < 0.5 or (v.co - wrist).dot(along) > FOREARM]
        bmesh.ops.delete(bm, geom=drop, context="VERTS")
        bm.to_mesh(me)
        bm.free()
        if len(me.vertices) == 0:
            continue
        new = bpy.data.objects.new(o.name, me)
        bpy.context.scene.collection.objects.link(new)
        new.data.materials.clear()
        for m in o.data.materials:
            new.data.materials.append(m)
        kept.append(new)
    for o in [o for o in bpy.data.objects if o not in kept]:
        bpy.data.objects.remove(o)
    out = os.path.join(OUT_DIR, f"{RACE}_{side}.glb")
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", use_selection=True, export_animations=False, export_skins=False, export_yup=True, export_apply=True, export_normals=True, export_image_format="AUTO", export_image_quality=88)
    tris = sum(len(p.vertices) - 2 for o in kept for p in o.data.polygons)
    print(f"BUILT {out}: {tris} tris, {', '.join(o.name for o in kept)}")
    if PREVIEW and side == "r":
        preview(kept, wrist)


def preview(objs, wrist):
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_EEVEE_NEXT"
    scene.render.resolution_x = scene.render.resolution_y = 600
    world = bpy.data.worlds.new("w")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (0.55, 0.58, 0.62, 1)
    scene.world = world
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 3
    sun.rotation_euler = (0.7, 0.3, 0.4)
    scene.collection.objects.link(sun)
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
    cam.data.type = "ORTHO"
    cam.data.ortho_scale = 0.35
    scene.collection.objects.link(cam)
    lo = Vector([min((o.matrix_world @ v.co)[i] for o in objs for v in o.data.vertices) for i in range(3)])
    hi = Vector([max((o.matrix_world @ v.co)[i] for o in objs for v in o.data.vertices) for i in range(3)])
    c = (lo + hi) / 2
    d = Vector((0.4, -1.0, 0.5)).normalized()
    cam.location = c + d * 3
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam
    scene.render.filepath = PREVIEW
    bpy.ops.render.render(write_still=True)


os.makedirs(OUT_DIR, exist_ok=True)
for s in ("l", "r"):
    build(s)
