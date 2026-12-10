"""Renders a glb into one png: body front, body side, body back, face front and face three quarter.

    blender -b --python tools/blender/preview.py -- <model.glb> <out.png>

Alpha is cut at 0.5 like the game does, so hair and brows look as they will in game.
"""

import math
import os
import sys

import bpy
import numpy as np
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:]
model, out = argv[0], argv[1]

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=model)
meshes = [o for o in bpy.data.objects if o.type == "MESH" and o.parent is not None]
dg = bpy.context.evaluated_depsgraph_get()


def world_verts(o):
    ev = o.evaluated_get(dg)
    m = ev.to_mesh()
    co = np.empty(len(m.vertices) * 3, dtype=np.float32)
    m.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3)
    mw = np.array(o.matrix_world)
    ev.to_mesh_clear()
    return co @ mw[:3, :3].T + mw[:3, 3]


allv = np.concatenate([world_verts(o) for o in meshes])
lo, hi = allv.min(0), allv.max(0)
height = hi[2] - lo[2]

# Facing: the eyes sit in front of the middle of the head.
eyes = [o for o in meshes if "eye" in o.name.lower() and "brow" not in o.name.lower() and "lash" not in o.name.lower()]
body = [o for o in meshes if o.name.endswith(".body")] or meshes
bv = np.concatenate([world_verts(o) for o in body])
if eyes:
    ev = np.concatenate([world_verts(o) for o in eyes])
    eye_c = ev.mean(0)
    head = bv[bv[:, 2] > eye_c[2] - 0.08]
    fwd = 1.0 if eye_c[1] > head[:, 1].mean() else -1.0
    face_c = Vector((eye_c[0], head[:, 1].mean(), eye_c[2] - 0.03))
else:
    fwd = -1.0
    face_c = Vector((0, 0, hi[2] - 0.12))
F = Vector((0, fwd, 0))

for mat in bpy.data.materials:
    if not mat.use_nodes:
        continue
    nt = mat.node_tree
    mat.surface_render_method = "DITHERED"
    for n in nt.nodes:
        if n.type != "BSDF_PRINCIPLED":
            continue
        a = n.inputs["Alpha"]
        if a.is_linked:
            src = a.links[0].from_socket
            gt = nt.nodes.new("ShaderNodeMath")
            gt.operation = "GREATER_THAN"
            gt.inputs[1].default_value = 0.5
            nt.links.new(src, gt.inputs[0])
            nt.links.new(gt.outputs[0], a)
        else:
            a.default_value = 1.0

scene = bpy.context.scene
scene.render.engine = "BLENDER_EEVEE_NEXT"
scene.render.film_transparent = False
scene.view_settings.view_transform = "Standard"
world = bpy.data.worlds.new("w")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value = (0.55, 0.58, 0.62, 1)
world.node_tree.nodes["Background"].inputs[1].default_value = 0.9
scene.world = world
sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
sun.data.energy = 3.0
scene.collection.objects.link(sun)

cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
cam.data.type = "ORTHO"
scene.collection.objects.link(cam)
scene.camera = cam

W, H = 520, 800
centre = Vector(((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, (lo[2] + hi[2]) / 2))
body_h = height * 1.06
face_h = max(0.42, (hi[2] - face_c.z) * 3.2)
shots = [
    ("front", F, centre, body_h, (W, H)),
    ("side", Vector((-1, 0, 0)), centre, body_h, (W, H)),
    ("back", -F, centre, body_h, (W, H)),
    ("face", F, face_c, face_h, (W, H)),
    ("face34", (F + Vector((-0.9, 0, 0))).normalized(), face_c, face_h, (W, H)),
]
tiles = []
for name, d, target, view_h, (rw, rh) in shots:
    scene.render.resolution_x, scene.render.resolution_y = rw, rh
    cam.data.sensor_fit = "VERTICAL"
    cam.data.ortho_scale = view_h
    cam.location = target + d * 8
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    sd = (d + Vector((0.6, 0, 0.9))).normalized()
    sun.rotation_euler = (-sd).to_track_quat("-Z", "Y").to_euler()
    path = out.replace(".png", f"_{name}.png")
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(path)
    px = np.array(img.pixels[:], dtype=np.float32).reshape(rh, rw, 4)
    tiles.append(px)
    bpy.data.images.remove(img)
    os.remove(path)

sheet = np.concatenate(tiles, axis=1)
img = bpy.data.images.new("sheet", sheet.shape[1], sheet.shape[0], alpha=False)
img.pixels[:] = sheet.ravel()
img.filepath_raw = out
img.file_format = "PNG"
img.save()
tris = sum(sum(len(p.vertices) - 2 for p in o.data.polygons) for o in meshes)
print(f"PREVIEW {out} height {height:.2f} m, {tris} tris")
