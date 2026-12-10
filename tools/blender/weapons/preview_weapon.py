"""Renders a weapon glb from the front (glTF +Z) and the side (glTF +X) into one png, with the origin marked.

    blender -b --python tools/blender/weapons/preview_weapon.py -- <model.glb> <out.png>

Red, green and blue rods are the glTF +X, +Y and +Z axes, 10 cm long; the white ball is the origin (the grip).
"""

import math
import sys

import bpy
import numpy as np
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:]
model, out = argv[0], argv[1]
res = int(argv[2]) if len(argv) > 2 else 900

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=model)
meshes = [o for o in bpy.data.objects if o.type == "MESH"]
pts = [o.matrix_world @ Vector(c) for o in meshes for c in o.bound_box]
lo = Vector([min(p[i] for p in pts) for i in range(3)])
hi = Vector([max(p[i] for p in pts) for i in range(3)])
lo2 = Vector([min(lo[i], -0.1) for i in range(3)])
hi2 = Vector([max(hi[i], 0.1) for i in range(3)])
centre = (lo2 + hi2) / 2
size = max(hi2 - lo2)
tris = sum(sum(len(p.vertices) - 2 for p in o.data.polygons) for o in meshes)


def marker(name, color, loc, rot, length, radius):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    em = nt.nodes.new("ShaderNodeEmission")
    em.inputs[0].default_value = color
    o = nt.nodes.new("ShaderNodeOutputMaterial")
    nt.links.new(em.outputs[0], o.inputs[0])
    if length:
        bpy.ops.mesh.primitive_cylinder_add(radius=radius, depth=length, location=loc, rotation=rot)
    else:
        bpy.ops.mesh.primitive_uv_sphere_add(radius=radius, location=loc)
    ob = bpy.context.active_object
    ob.data.materials.append(mat)
    ob.show_in_front = True


r = max(size * 0.006, 0.002)
marker("x", (1, 0, 0, 1), (0.05, 0, 0), (0, math.pi / 2, 0), 0.1, r)
marker("y", (0, 1, 0, 1), (0, 0, 0.05), (0, 0, 0), 0.1, r)
marker("z", (0, 0.2, 1, 1), (0, -0.05, 0), (math.pi / 2, 0, 0), 0.1, r)
marker("o", (1, 1, 1, 1), (0, 0, 0), (0, 0, 0), 0, r * 2.2)

scene = bpy.context.scene
scene.render.engine = "BLENDER_EEVEE_NEXT"
scene.render.resolution_x = res
scene.render.resolution_y = res
scene.view_settings.view_transform = "Standard"
world = bpy.data.worlds.new("w")
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value = (0.5, 0.53, 0.58, 1)
world.node_tree.nodes["Background"].inputs[1].default_value = 1.0
scene.world = world
for rot, e in (((50, 0, -30), 3.0), ((-40, 0, 150), 1.2)):
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = e
    sun.rotation_euler = [math.radians(a) for a in rot]
    scene.collection.objects.link(sun)

cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
cam.data.type = "ORTHO"
cam.data.ortho_scale = size * 1.1
cam.data.clip_end = 100
scene.collection.objects.link(cam)
scene.camera = cam

views = []
for name, d in (("front", Vector((0, -1, 0))), ("side", Vector((1, 0, 0)))):
    cam.location = centre + d * 10
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    path = out.replace(".png", f"_{name}.png")
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(path)
    views.append(np.array(img.pixels[:]).reshape(res, res, 4))

combo = np.concatenate(views, axis=1)
img = bpy.data.images.new("combo", res * 2, res)
img.pixels = combo.ravel()
img.filepath_raw = out
img.file_format = "PNG"
img.save()
ext = hi - lo
print(f"PREVIEW {out} tris={tris} size_gltf=({ext.x:.3f}, {ext.z:.3f}, {ext.y:.3f}) "
      f"y=[{lo.z:.3f},{hi.z:.3f}] z=[{-hi.y:.3f},{-lo.y:.3f}] x=[{lo.x:.3f},{hi.x:.3f}]")
