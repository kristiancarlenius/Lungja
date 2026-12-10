"""Builds the held item models (weapons, shields, props) as glb files for the game.

    blender -b --python tools/blender/weapons/build_weapons.py -- <sources dir> <out dir> [Name ...]

<sources dir> is what tools/blender/weapons/fetch_sources.sh downloads (see SOURCES there):

    polyhaven/<id>/<id>_1k.gltf (+ textures/)   ornate_medieval_dagger, ornate_medieval_mace, ornate_war_hammer,
                                                kite_shield, wooden_axe, wooden_axe_02, wooden_axe_03
    oga/historical_swords_set.blend, oga/Short_Sword_0.zip, oga/Heavy_Sword.zip, oga/spear_0.zip,
    oga/twohandedaxe.zip, oga/Battleaxe_0.zip, oga/Round_Shield_1.zip, oga/Round_Shield_2.zip, oga/Kite_Shield_1.zip
    polyhaven_tex/*_diff_1k.jpg, ambientcg/Paper001_1K-JPG_Color.jpg   (textures for model_props.py)

Zips are unpacked into <sources dir>/_x, baked textures go to <sources dir>/_work. Items with no source asset (bow,
crossbow, blowpipe, staff, arrow, bolt, mug, spellbook) are modelled in model_props.py and textured from
assets/textures and the textures above. Preview a result with preview_weapon.py.

Every item is one mesh in meters, glTF axes, with the grip at the origin (see ITEMS for each item's pose).
In Blender (Z up) the glTF axes map as: glTF +Y = Blender +Z, glTF -Z = Blender +Y.
"""

import math
import os
import sys
import zipfile

import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
TEXTURES = os.path.join(REPO, "assets", "textures")
MAX_TEX = 1024


def ph(name):
    return ("gltf", f"polyhaven/{name}/{name}_1k.gltf")


# Each item: src, keep (object names), rot (Blender XYZ degrees), size (length along axis), axis, grip, tex, tris.
# grip: ("frac", f) puts the origin at that fraction of the length, centred on the cross section there;
# ("point", (x, y, z)) is a point after rotation and scaling.
ITEMS = {
    "Sword": dict(src=("blend", "oga/historical_swords_set.blend"), keep=["ArmingSword"], rot=(90, 0, 0),
                  size=0.96, grip=("frac", 0.1),
                  tex={"LeatherDark": "blend:leather_darker.png", "Steel": "blend:steel_diffuse.png"}),
    "Sword_2": dict(src=("blend", "oga/historical_swords_set.blend"), keep=["BastardSword"], rot=(90, 0, 0),
                    size=1.08, grip=("frac", 0.135),
                    tex={"LeatherDark": "blend:leather_darker.png", "Steel": "blend:steel_diffuse.png"}),
    "Sword_3": dict(src=("blend", "oga/historical_swords_set.blend"), keep=["LongSword"], rot=(90, 0, 0),
                    size=1.22, grip=("frac", 0.148),
                    tex={"LeatherDark": "blend:leather_darker.png", "Steel": "blend:steel_diffuse.png"}),
    "Greatsword": dict(src=("blend", "oga/historical_swords_set.blend"), keep=["ClaymoreSword"], rot=(90, 0, 0),
                       size=1.39, grip=("frac", 0.155),
                       tex={"LeatherDark": "blend:leather_darker.png", "Steel": "blend:steel_diffuse.png"}),
    "Greatsword_2": dict(src=("fbx", "_x/Heavy_Sword/Heavy Sword.fbx"), rot=(0, 0, 0), size=1.4,
                         grip=("frac", 0.14),
                         tex={"*": ("_x/Heavy_Sword/Textures/Heavy Sword.png",
                                    "_x/Heavy_Sword/Textures/Heavy Sword_AO.png")}),
    "ShortSword": dict(src=("fbx", "_x/Short_Sword_0/Short Sword.fbx"), rot=(0, 0, 0), size=0.7,
                       grip=("frac", 0.127), tex={"*": "_x/Short_Sword_0/Textures/Short Sword.png"}),
    "Dagger": dict(src=ph("ornate_medieval_dagger"), keep=["ornate_medieval_dagger"], rot=(0, 0, 0), size=0.35,
                   grip=("frac", 0.22)),
    "Axe": dict(src=ph("wooden_axe"), rot=(0, 0, 90), size=0.65, grip=("frac", 0.18)),
    "Axe_2": dict(src=ph("wooden_axe_02"), rot=(0, 0, 90), size=0.7, grip=("frac", 0.18)),
    "Axe_3": dict(src=ph("wooden_axe_03"), rot=(0, 0, 90), size=0.62, grip=("frac", 0.27)),
    "BattleAxe": dict(src=("obj", "_x/twohandedaxe/TwoHandedAxe/TwoHandedAxe.obj"), rot=(0, 0, 0), size=1.1,
                      grip=("frac", 0.3), tex={"*": ("_x/twohandedaxe/TwoHandedAxe/Mat_Base_Color.png",
                                                     "_x/twohandedaxe/TwoHandedAxe/Mat_Mixed_AO.png")}),
    "Spear": dict(src=("obj", "_x/spear_0/Spear/Spear.obj"), rot=(0, 0, 0), size=2.0, grip=("frac", 0.4),
                  tex={"*": ("_x/spear_0/Spear/Mat_Base_Color.png", "_x/spear_0/Spear/Mat_Mixed_AO.png")}),
    "BattleAxe_2": dict(src=("obj", "_x/Battleaxe_0/Battleaxe.obj"), rot=(0, 0, 0), size=1.1, grip=("frac", 0.3),
                      tex={"*": "_x/Battleaxe_0/battleaxe_diffuse.png"},
                      metal_fill=("_x/Battleaxe_0/battleaxe_metallic mask.png", "repo:metal_3.jpg")),
    "Mace": dict(src=ph("ornate_medieval_mace"), rot=(0, 0, 0), size=0.7, grip=("frac", 0.2), tris=7500),
    "Warhammer": dict(src=ph("ornate_war_hammer"), rot=(0, 0, 0), size=0.88, grip=("frac", 0.11)),
    "Shield": dict(src=("fbx", "_x/Round_Shield_1/Round Shield 1.fbx"), rot=(0, 0, 180), size=0.75, axis="x",
                   grip=("handle", ((0.1, 0.3), (-0.2, 0.2))),
                   tex={"*": ("_x/Round_Shield_1/Round Shield 1/Textures 2/Wooden Shield 1.png",
                              "_x/Round_Shield_1/Round Shield 1/Textures 2/Wooden Shield 1_AO.png")}),
    "Shield_2": dict(src=("fbx", "_x/Round_Shield_1/Round Shield 1.fbx"), rot=(0, 0, 180), size=0.75, axis="x",
                     grip=("handle", ((0.1, 0.3), (-0.2, 0.2))),
                     tex={"*": ("_x/Round_Shield_1/Round Shield 1/Textures 1/Round Shield 1.png",
                                "_x/Round_Shield_1/Round Shield 1/Textures 1/Round Shield 1_AO.png")}),
    "Shield_3": dict(src=("fbx", "_x/Round_Shield_2/Round Shield 2.fbx"), rot=(0, 0, 180), size=0.72, axis="x",
                     grip=("handle", ((-0.03, 0.03), (-0.1, 0.1))),
                     tex={"*": ("_x/Round_Shield_2/Round Shield 2/Textures 2/Round Shield 2.png",
                                "_x/Round_Shield_2/Round Shield 2/Textures 2/Round Shield 2_AO.png")}),
    "KiteShield": dict(src=ph("kite_shield"), rot=(0, 0, 180), size=1.05, grip=("back", 0.23), tris=7500),
    "KiteShield_2": dict(src=("fbx", "_x/Kite_Shield_1/Kite Shield 1.fbx"), rot=(0, 0, 180), size=0.95,
                         grip=("handle", ((-0.04, 0.04), (-0.1, 0.4))),
                         tex={"*": ("_x/Kite_Shield_1/Kite Shield 1/Textures 1/Kite Shield 1.png",
                                    "_x/Kite_Shield_1/Kite Shield 1/Textures 1/Kite Shield 1_AO.png")}),
    "KiteShield_3": dict(src=("fbx", "_x/Kite_Shield_1/Kite Shield 1.fbx"), rot=(0, 0, 180), size=0.95,
                         grip=("handle", ((-0.04, 0.04), (-0.1, 0.4))),
                         tex={"*": ("_x/Kite_Shield_1/Kite Shield 1/Textures 2/Kite Shield 1.png",
                                    "_x/Kite_Shield_1/Kite Shield 1/Textures 2/Kite Shield 1_AO.png")}),
}

import model_props  # noqa: E402

for _name in model_props.BUILDERS:
    ITEMS[_name] = dict(src=("model", _name))


def clear():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def src_path(src_dir, rel):
    parts = rel.split("/")
    if parts[0] == "_x":
        dest = os.path.join(src_dir, "_x", parts[1])
        if not os.path.isdir(dest):
            with zipfile.ZipFile(os.path.join(src_dir, "oga", parts[1] + ".zip")) as z:
                z.extractall(dest)
    return os.path.join(src_dir, rel)


def load(src_dir, spec, keep):
    kind, rel = spec
    path = src_path(src_dir, rel)
    before = set(bpy.data.objects)
    if kind == "gltf":
        bpy.ops.import_scene.gltf(filepath=path)
    elif kind == "fbx":
        bpy.ops.import_scene.fbx(filepath=path)
    elif kind == "obj":
        bpy.ops.wm.obj_import(filepath=path)
    elif kind == "blend":
        with bpy.data.libraries.load(path) as (src, dst):
            dst.objects = [n for n in src.objects if n in keep]
        for o in dst.objects:
            bpy.context.scene.collection.objects.link(o)
    objs = [o for o in bpy.data.objects if o not in before]
    for o in objs:
        if o.type != "MESH" or (keep and o.name not in keep):
            bpy.data.objects.remove(o)
    return [o for o in bpy.data.objects if o.type == "MESH"]


def join(objs):
    bpy.ops.object.select_all(action="DESELECT")
    for o in objs:
        o.hide_set(False)
        o.select_set(True)
        o.parent = None
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.object.convert(target="MESH")
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    if len(objs) > 1:
        bpy.ops.object.join()
    ob = bpy.context.view_layer.objects.active
    for v in ob.data.vertices:
        v.select = False
    return ob


def bounds(ob):
    co = np.array([v.co[:] for v in ob.data.vertices])
    return co.min(0), co.max(0), co


def place(ob, rot, size, axis, grip):
    ob.data.transform(Euler([math.radians(a) for a in rot]).to_matrix().to_4x4())
    lo, hi, co = bounds(ob)
    ax = "xyz".index(axis)
    ob.data.transform(Matrix.Scale(size / (hi[ax] - lo[ax]), 4))
    lo, hi, co = bounds(ob)
    kind, val = grip
    if kind == "frac":
        h = lo[2] + val * (hi[2] - lo[2])
        sl = co[np.abs(co[:, 2] - h) < 0.006]
        c = (sl.min(0) + sl.max(0)) / 2 if len(sl) else (lo + hi) / 2
        p = Vector((c[0], c[1], h))
    elif kind == "back":
        # shield handle: the rearmost point near the centre line (Blender -Y is the back), val shifts it up
        near = co[np.abs(co[:, 0]) < 0.15]
        z0 = (lo[2] + hi[2]) / 2 + val
        near = near[np.abs(near[:, 2] - z0) < 0.06]
        p = Vector((0.0, near[:, 1].min() + 0.02, z0))
    elif kind == "handle":
        # the rearmost part inside an x, z window around the centre: the grip bar on the back of a shield
        (x0, x1), (z0, z1) = val
        c = (lo + hi) / 2
        w = co[(co[:, 0] - c[0] > x0) & (co[:, 0] - c[0] < x1) & (co[:, 2] - c[2] > z0) & (co[:, 2] - c[2] < z1)]
        bar = w[w[:, 1] < w[:, 1].min() + 0.012]
        p = Vector(((bar[:, 0].min() + bar[:, 0].max()) / 2, w[:, 1].min() + 0.008,
                    (bar[:, 2].min() + bar[:, 2].max()) / 2))
    else:
        p = Vector(val)
    ob.data.transform(Matrix.Translation(-p))
    ob.data.update()


def node_image(mat, socket="Base Color"):
    if not mat or not mat.use_nodes:
        return None
    bsdf = next((n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
    if not bsdf:
        return None
    stack = [bsdf.inputs[socket]]
    while stack:
        s = stack.pop()
        for link in s.links:
            n = link.from_node
            if n.type == "TEX_IMAGE" and n.image:
                return n.image
            stack.extend(i for i in n.inputs if i.is_linked)
    return None


def find_ao(mat):
    if not mat or not mat.use_nodes:
        return None
    for n in mat.node_tree.nodes:
        if n.type == "TEX_IMAGE" and n.image and "_arm" in n.image.filepath:
            return n.image
    return None


def get_image(src_dir, ref, blend_path=None):
    if ref is None or isinstance(ref, bpy.types.Image):
        return ref
    if ref.startswith("blend:"):
        name = ref[6:]
        im = bpy.data.images.get(name)
        if im is None:
            with bpy.data.libraries.load(blend_path) as (src, dst):
                dst.images = [name]
            im = dst.images[0]
        return im
    if ref.startswith("repo:"):
        return bpy.data.images.load(os.path.join(TEXTURES, ref[5:]), check_existing=True)
    return bpy.data.images.load(src_path(src_dir, ref), check_existing=True)


def pixels(im, size):
    im = im.copy()
    if tuple(im.size) != size:
        im.scale(*size)
    a = np.array(im.pixels[:], dtype=np.float32).reshape(size[1], size[0], -1)
    bpy.data.images.remove(im)
    return a


def bake_texture(name, base, ao, work, fill=None):
    w, h = base.size
    s = min(1.0, MAX_TEX / max(w, h))
    size = (max(1, int(w * s)), max(1, int(h * s)))
    col = pixels(base, size)[:, :, :3]
    if fill is not None:
        # paint a metal photo into the masked (flat white) metal parts
        mask = pixels(fill[0], size)[:, :, 0:1]
        metal = pixels(fill[1], size)[:, :, :3]
        col = col * (1 - mask) + col * metal * 0.95 * mask
    if ao is not None:
        occ = pixels(ao, size)[:, :, 0:1]
        col = col * (0.35 + 0.65 * occ)
    out = np.ones((size[1], size[0], 4), dtype=np.float32)
    out[:, :, :3] = col
    im = bpy.data.images.new(name, *size)
    im.pixels = out.ravel()
    path = os.path.join(work, name + ".jpg")
    im.filepath_raw = path
    im.file_format = "JPEG"
    im.save()
    bpy.data.images.remove(im)
    return bpy.data.images.load(path)


def simple_material(name, image=None, color=(0.6, 0.6, 0.6, 1), metallic=0.0, rough=0.6):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = rough
    if image:
        t = nt.nodes.new("ShaderNodeTexImage")
        t.image = image
        nt.links.new(t.outputs["Color"], bsdf.inputs["Base Color"])
    else:
        bsdf.inputs["Base Color"].default_value = color
    return m


def rebuild_materials(item, ob, src_dir, spec, tex, work, fill=None):
    blend_path = os.path.join(src_dir, spec[1]) if spec[0] == "blend" else None
    done = {}
    for i, mat in enumerate(ob.data.materials):
        key = mat.name if mat else "none"
        if key in done:
            ob.data.materials[i] = done[key]
            continue
        ref = tex.get(key, tex.get("*")) if tex else None
        ao = None
        if isinstance(ref, tuple):
            ref, ao = ref
        base = get_image(src_dir, ref, blend_path) if ref else node_image(mat)
        ao = get_image(src_dir, ao, blend_path) if ao else find_ao(mat)
        metal = "steel" in key.lower() or "metal" in key.lower()
        if base is not None:
            if fill:
                fill = (get_image(src_dir, fill[0]), get_image(src_dir, fill[1]))
            img = bake_texture(f"{item}_{len(done)}", base, ao, work, fill)
            new = simple_material(f"{item}_{key}", img, metallic=0.3 if metal else 0.0)
        else:
            col = tuple(mat.diffuse_color) if mat else (0.6, 0.6, 0.6, 1)
            new = simple_material(f"{item}_{key}", color=col)
        done[key] = new
        ob.data.materials[i] = new


def decimate(ob, max_tris):
    tris = sum(len(p.vertices) - 2 for p in ob.data.polygons)
    if tris <= max_tris:
        return
    mod = ob.modifiers.new("dec", "DECIMATE")
    mod.ratio = max_tris / tris
    mod.use_collapse_triangulate = True
    bpy.context.view_layer.objects.active = ob
    bpy.ops.object.modifier_apply(modifier=mod.name)


def export(ob, path):
    bpy.ops.object.select_all(action="DESELECT")
    ob.select_set(True)
    bpy.ops.export_scene.gltf(filepath=path, export_format="GLB", use_selection=True, export_apply=True,
                              export_yup=True, export_animations=False, export_skins=False, export_morph=False,
                              export_cameras=False, export_lights=False, export_image_format="AUTO",
                              export_jpeg_quality=88, export_extras=False, export_tangents=False)


def build(item, src_dir, out_dir, work):
    r = ITEMS[item]
    clear()
    if r["src"][0] == "model":
        ob = model_props.BUILDERS[item](model_props.Ctx(TEXTURES, src_dir, work))
        ob.name = item
        ob.data.name = item
        for i, m in enumerate(ob.data.materials):
            base = node_image(m)
            if base is not None and max(base.size) > MAX_TEX:
                m.node_tree.nodes["tex"].image = bake_texture(f"{item}_{i}", base, None, work)
    else:
        objs = load(src_dir, r["src"], r.get("keep"))
        ob = join(objs)
        ob.name = item
        ob.data.name = item
        place(ob, r["rot"], r["size"], r.get("axis", "z"), r["grip"])
        decimate(ob, r.get("tris", 8000))
        rebuild_materials(item, ob, src_dir, r["src"], r.get("tex"), work, r.get("metal_fill"))
    for o in list(bpy.data.objects):
        if o is not ob:
            bpy.data.objects.remove(o)
    path = os.path.join(out_dir, item + ".glb")
    export(ob, path)
    tris = sum(len(p.vertices) - 2 for p in ob.data.polygons)
    print(f"BUILT {item} tris={tris} -> {path}")


def main():
    argv = sys.argv[sys.argv.index("--") + 1:]
    src_dir, out_dir = os.path.abspath(argv[0]), os.path.abspath(argv[1])
    names = argv[2:] or list(ITEMS)
    os.makedirs(out_dir, exist_ok=True)
    work = os.path.join(src_dir, "_work")
    os.makedirs(work, exist_ok=True)
    for n in names:
        build(n, src_dir, out_dir, work)


main()
