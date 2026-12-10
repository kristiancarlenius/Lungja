"""Hand modelled items with no good CC0 source: bow, crossbow, blowpipe, staff, arrow, bolt, mug, spellbook.

Built from lofted rings and bevelled boxes in one bmesh per item, in Blender axes (Z up, +Y is glTF -Z), already
posed: the caller exports them as they are. Textures are CC0 photos from assets/textures and the sources dir
(polyhaven_tex/, ambientcg/), some tinted or generated here.
"""

import math
import os

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector

TAU = 2 * math.pi


class Ctx:
    def __init__(self, textures, src_dir, work):
        self.textures, self.src_dir, self.work = textures, src_dir, work
        self.cache = {}

    def path(self, ref):
        kind, rel = ref.split(":", 1)
        base = {"repo": self.textures, "ph": os.path.join(self.src_dir, "polyhaven_tex"),
                "acg": os.path.join(self.src_dir, "ambientcg")}[kind]
        return os.path.join(base, rel)

    def image(self, ref, tint=None, gain=1.0, name=None):
        key = (ref, tint, gain)
        if key in self.cache:
            return self.cache[key]
        im = bpy.data.images.load(self.path(ref), check_existing=True)
        if tint or gain != 1.0:
            w, h = im.size
            a = np.array(im.pixels[:], dtype=np.float32).reshape(h, w, -1)[:, :, :3]
            if tint:
                lum = a.mean(axis=2, keepdims=True)
                a = lum * np.array(tint, dtype=np.float32)
            im = save_image(self, name or f"tex_{len(self.cache)}", np.clip(a * gain, 0, 1))
        self.cache[key] = im
        return im


def save_image(ctx, name, rgb):
    h, w = rgb.shape[:2]
    out = np.ones((h, w, 4), dtype=np.float32)
    out[:, :, :3] = rgb
    im = bpy.data.images.new(name, w, h)
    im.pixels = out.ravel()
    path = os.path.join(ctx.work, name + ".jpg")
    im.filepath_raw = path
    im.file_format = "JPEG"
    im.save()
    bpy.data.images.remove(im)
    return bpy.data.images.load(path)


def material(name, image=None, color=(0.8, 0.8, 0.8), metallic=0.0, rough=0.6):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = rough
    if image is not None:
        t = nt.nodes.new("ShaderNodeTexImage")
        t.name = "tex"
        t.image = image
        nt.links.new(t.outputs["Color"], bsdf.inputs["Base Color"])
    else:
        bsdf.inputs["Base Color"].default_value = (*[c ** 2.2 for c in color], 1)
    return m


class Mesh:
    def __init__(self):
        self.bm = bmesh.new()
        self.uv = self.bm.loops.layers.uv.new("UVMap")
        self.mats = []

    def mat(self, m):
        if m not in self.mats:
            self.mats.append(m)
        return self.mats.index(m)

    def face(self, verts, uvs, mat, smooth=True, out=None):
        f = self.bm.faces.new(verts)
        for loop, uv in zip(f.loops, uvs):
            loop[self.uv].uv = uv
        f.material_index = self.mat(mat)
        f.smooth = smooth
        if out is not None:
            f.normal_update()
            if f.normal.dot(out) < 0:
                f.normal_flip()
        return f

    def loft(self, rings, mat, u_scale=1.0, v_scale=1.0, closed=True, cap0=False, cap1=False, loop_path=False,
             mat_fn=None, smooth=True, cap_mat=None, swap=False):
        """Joins rings of points into a tube. U runs along the tube (meters * u_scale), V around it."""
        n = len(rings[0])
        vs = [[self.bm.verts.new(p) for p in r] for r in rings]
        cent = [sum(r, Vector()) / n for r in rings]
        along = [0.0]
        for i in range(1, len(rings)):
            along.append(along[-1] + (cent[i] - cent[i - 1]).length)
        if loop_path:
            vs.append(vs[0])
            along.append(along[-1] + (cent[0] - cent[-1]).length)
        around = []
        for r in rings[:1]:
            acc = [0.0]
            for k in range(1, n + (1 if closed else 0)):
                acc.append(acc[-1] + (r[k % n] - r[k - 1]).length)
            around = acc
        segs = n if closed else n - 1
        made = []
        for i in range(len(vs) - 1):
            for k in range(segs):
                k2 = (k + 1) % n
                quad = [vs[i][k], vs[i + 1][k], vs[i + 1][k2], vs[i][k2]]
                uvs = [(along[i] * u_scale, around[k] * v_scale), (along[i + 1] * u_scale, around[k] * v_scale),
                       (along[i + 1] * u_scale, around[k + 1] * v_scale), (along[i] * u_scale, around[k + 1] * v_scale)]
                if swap:
                    uvs = [(b, a) for a, b in uvs]
                made.append(self.face(quad, uvs, mat_fn(k, i) if mat_fn else mat, smooth))
        votes = 0.0
        for f in made:
            f.normal_update()
        for i in range(len(vs) - 1):
            c = (cent[i] + cent[(i + 1) % len(cent)]) / 2
            for f in made[i * segs:(i + 1) * segs]:
                votes += f.normal.dot(f.calc_center_median() - c) * f.calc_area()
        if votes < 0:
            for f in made:
                f.normal_flip()
        for flag, ring, c, other in ((cap0, vs[0], cent[0], cent[1]), (cap1, vs[-1], cent[-1], cent[-2])):
            if flag:
                uvs = [((v.co - c).x * u_scale + 0.5, (v.co - c).y * u_scale + (v.co - c).z * u_scale + 0.5) for v in ring]
                self.face(list(ring), uvs, cap_mat or mat, smooth=False, out=c - other)
        return vs

    def box(self, center, size, mat, bevel=0.002, rot=None, uv_scale=2.0, segments=1):
        before = set(self.bm.faces)
        m = Matrix.Translation(center) @ (rot.to_4x4() if rot else Matrix()) @ Matrix.Diagonal((*size, 1))
        res = bmesh.ops.create_cube(self.bm, size=1.0, matrix=m)
        if bevel > 0:
            edges = list({e for v in res["verts"] for e in v.link_edges})
            bmesh.ops.bevel(self.bm, geom=edges + res["verts"], offset=bevel, segments=segments, affect="EDGES",
                            profile=0.5)
        faces = [f for f in self.bm.faces if f not in before]
        idx = self.mat(mat)
        for f in faces:
            f.material_index = idx
            f.smooth = False
            box_uv(f, self.uv, uv_scale)
        return faces

    def to_object(self, name):
        me = bpy.data.meshes.new(name)
        bmesh.ops.remove_doubles(self.bm, verts=self.bm.verts, dist=1e-6)
        self.bm.normal_update()
        self.bm.to_mesh(me)
        self.bm.free()
        for m in self.mats:
            me.materials.append(m)
        ob = bpy.data.objects.new(name, me)
        bpy.context.scene.collection.objects.link(ob)
        return ob


def box_uv(f, uvl, scale):
    n = f.normal
    ax = max(range(3), key=lambda i: abs(n[i]))
    a, b = [(1, 2), (0, 2), (0, 1)][ax]
    for loop in f.loops:
        loop[uvl].uv = (loop.vert.co[a] * scale, loop.vert.co[b] * scale)


def frames(path, hint):
    """Tangent frames along a polyline: A follows the hint direction, B = T x A."""
    out = []
    for i, p in enumerate(path):
        t = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
        a = (hint - hint.dot(t) * t).normalized()
        out.append((p, a, t.cross(a)))
    return out


def ellipse(rx, ry, n, phase=0.0):
    return [(rx * math.cos(TAU * k / n + phase), ry * math.sin(TAU * k / n + phase)) for k in range(n)]


def sweep(path, hint, profile_fn):
    """Rings along a path; profile_fn(i, t) gives 2D points (along A, along B) for ring i at fraction t."""
    rings = []
    fr = frames(path, hint)
    for i, (p, a, b) in enumerate(fr):
        t = i / (len(path) - 1)
        rings.append([p + a * x + b * y for x, y in profile_fn(i, t)])
    return rings


def lathe(profile, n, center=Vector(), axis_mat=None):
    """Rings around Z from (radius, z) pairs."""
    rings = []
    for r, z in profile:
        ring = [Vector((r * math.cos(TAU * k / n), r * math.sin(TAU * k / n), z)) for k in range(n)]
        if axis_mat:
            ring = [axis_mat @ v for v in ring]
        rings.append([v + center for v in ring])
    return rings


def line(a, b, n):
    return [a.lerp(b, i / (n - 1)) for i in range(n)]


def rod(m, a, b, r, mat, n=8, segs=2, caps=True, u_scale=2.0, v_scale=2.0, hint=Vector((0, 0, 1))):
    path = line(a, b, segs)
    if abs((b - a).normalized().dot(hint)) > 0.9:
        hint = Vector((1, 0, 0))
    rings = sweep(path, hint, lambda i, t: ellipse(r, r, n))
    m.loft(rings, mat, u_scale, v_scale, cap0=caps, cap1=caps)


# bow

def bow(ctx):
    m = Mesh()
    heart = material("bow_heartwood", ctx.image("ph:dark_wood_diff_1k.jpg", gain=0.85))
    sap = material("bow_sapwood", ctx.image("ph:european_walnut_veneer_04_diff_1k.jpg", gain=1.05))
    leather = material("bow_leather", ctx.image("repo:hide_1.jpg", gain=1.3))
    horn = material("bow_horn", ctx.image("repo:ceramic_1.jpg", tint=(0.95, 0.82, 0.6), gain=1.45, name="horn"))
    string = material("bow_string", color=(0.62, 0.57, 0.46))
    serving = material("bow_serving", color=(0.16, 0.12, 0.09))

    half, sag = 0.78, 0.13
    R = (half ** 2 + sag ** 2) / (2 * sag)

    def centre(z):
        return Vector((0.0, -(R - math.sqrt(R * R - z * z)), z))

    zs = np.concatenate([np.linspace(-half, -0.09, 16), np.linspace(-0.07, 0.07, 6), np.linspace(0.09, half, 16)])
    path = [centre(z) for z in zs]

    def size(z):
        f = max(0.0, (abs(z) - 0.07) / (half - 0.07))
        w = 0.031 * (1 - f) + 0.012 * f
        d = 0.036 * (1 - f) + 0.013 * f
        return w, d

    n = 12

    def prof(i, t):
        w, d = size(zs[i])
        pts = []
        for k in range(n):
            a = TAU * k / n
            x, y = math.cos(a), math.sin(a)
            if y > 0:
                y = math.copysign(abs(y) ** 0.45, y) * 0.55
            pts.append((x * w / 2, y * d / 2 + d * 0.12))
        return pts

    rings = sweep(path, Vector((1, 0, 0)), prof)
    m.loft(rings, heart, u_scale=0.6, v_scale=4.0, mat_fn=lambda k, i: sap if 0 < k < n // 2 else heart)

    # horn nocks with a string groove
    for s in (-1, 1):
        z0 = s * half
        tan = (centre(z0) - centre(z0 - s * 0.02)).normalized()
        base = centre(z0)
        w, d = size(z0)
        pts = [base + tan * l for l in (0.0, 0.006, 0.012, 0.016, 0.03, 0.045)]
        rr = [(w / 2 + 0.002, d / 2 + 0.002), (w / 2 + 0.002, d / 2 + 0.002), (w / 2 - 0.002, d / 2 - 0.002),
              (w / 2 + 0.001, d / 2 + 0.001), (w / 3, d / 3), (0.0015, 0.0015)]
        rings = sweep(pts, Vector((1, 0, 0)), lambda i, t: ellipse(rr[i][0], rr[i][1], 10))
        m.loft(rings, horn, 2.0, 2.0, cap0=True, cap1=True)

    # leather grip with cord ridges at both ends
    gz = np.linspace(-0.075, 0.055, 7)
    gpath = [centre(z) for z in gz]

    def gprof(i, t):
        w, d = size(gz[i])
        bump = 0.0025 if i in (0, len(gz) - 1) else 0.0017
        return [(x, y + d * 0.06) for x, y in ellipse(w / 2 + bump, d / 2 + bump, 14)]

    m.loft(sweep(gpath, Vector((1, 0, 0)), gprof), leather, 3.0, 3.0)
    # arrow plate (horn) above the grip on the arrow side
    m.box(centre(0.07) + Vector((-0.016, 0.004, 0.0)), (0.003, 0.02, 0.028), horn, bevel=0.001)

    # string loops sit in the nock grooves; the string runs straight between them on the belly side
    ends = []
    for s in (1, -1):
        z0 = s * half
        tan = (centre(z0) - centre(z0 - s * 0.02)).normalized()
        g = centre(z0) + tan * 0.012
        w, d = size(z0)
        up = tan * s
        _, a, b = frames([g - up * 0.001, g, g + up * 0.001], Vector((1, 0, 0)))[1]
        loop = [g + a * (w / 2 + 0.0005) * math.cos(t) + b * (d / 2 + 0.0005) * math.sin(t) + b * d * 0.12
                for t in np.linspace(0, TAU, 13)[:-1]]
        m.loft(sweep(loop, tan, lambda i, t: ellipse(0.0014, 0.0014, 5)), string, 2, 2, loop_path=True)
        ends.append(g + b * (-(d / 2) + d * 0.12 - 0.0015))
    top, bot = ends
    top.y = bot.y = min(top.y, bot.y)
    rod(m, bot, top, 0.0013, string, n=6, segs=2, caps=False)
    rod(m, Vector((0, top.y, -0.07)), Vector((0, top.y, 0.09)), 0.0019, serving, n=6, caps=True)

    ob = m.to_object("Bow")
    shift = -centre(-0.01)
    ob.data.transform(Matrix.Translation(shift))
    return ob


# arrows

def feather_texture(ctx, name, base, bars=None):
    """Barbs along a vane: u runs nock to head, v quill (0) to edge (0.5) and back to the quill (1)."""
    h, w = 128, 256
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u, v = xx / w, yy / h
    e = 1 - np.abs(v - 0.5) * 2
    rng = np.random.default_rng(len(name))
    barbs = 0.85 + 0.15 * np.sin(TAU * (u * 46 - e * 9)) ** 2
    shade = (0.72 + 0.28 * e) * barbs
    col = np.array(base, dtype=np.float32)[None, None, :] * shade[:, :, None]
    if bars:
        band = (np.sin(TAU * (u * 5 - e * 0.9)) > 0.55).astype(np.float32)
        col = col * (1 - 0.45 * band[:, :, None])
    for _ in range(4):
        x0 = rng.uniform(0.1, 0.9)
        gap = (np.abs(u - x0 + e * 0.15) < 0.004) & (e > 0.45)
        col[gap] *= 0.6
    quill = (e < 0.08).astype(np.float32)[:, :, None]
    col = col * (1 - quill) + np.array((0.9, 0.87, 0.8), dtype=np.float32) * quill
    return save_image(ctx, name, np.clip(col, 0, 1))


def arrow_like(ctx, name, length, radius, head_len, fletch_len, fletch_h, vanes, bodkin):
    m = Mesh()
    shaft = material(f"{name}_shaft", ctx.image("ph:european_walnut_veneer_04_diff_1k.jpg", tint=(0.9, 0.72, 0.5),
                                                gain=1.15, name="ash"))
    iron = material(f"{name}_iron", ctx.image("repo:metal_3.jpg", gain=0.9), metallic=0.5)
    if vanes == 3:
        feather = material(f"{name}_feather", feather_texture(ctx, "goose_grey", (0.78, 0.76, 0.72)))
        cock = material(f"{name}_cock", feather_texture(ctx, "goose_barred", (0.5, 0.38, 0.27), bars=True))
    else:
        feather = cock = material(f"{name}_vane", ctx.image("repo:hide_1.jpg", gain=1.6))
    thread = material(f"{name}_thread", color=(0.38, 0.07, 0.05))
    nockm = material(f"{name}_nock", color=(0.22, 0.18, 0.14))

    y0, y1 = 0.012, length - head_len + 0.012
    rings = sweep(line(Vector((0, y0, 0)), Vector((0, y1, 0)), 4), Vector((1, 0, 0)),
                  lambda i, t: ellipse(radius, radius, 8))
    m.loft(rings, shaft, 1.5, 2.0)
    # nock: slightly swollen horn insert with a notch suggested by two lobes
    prof = [(radius * 0.95, 0.012), (radius * 1.15, 0.008), (radius * 1.05, 0.002), (radius * 0.6, 0.0)]
    m.loft(lathe(prof, 8, axis_mat=Matrix.Rotation(-math.pi / 2, 3, "X")), nockm, 4, 4, cap1=True)
    for sx in (-1, 1):
        m.box(Vector((sx * radius * 0.55, -0.002, 0)), (radius * 0.7, 0.005, radius * 1.6), nockm, bevel=0.0006)
    # thread bindings at both ends of the fletching and behind the head
    for yc in (0.018, 0.022 + fletch_len, y1 - 0.004):
        prof = [(radius, yc - 0.003), (radius * 1.12, yc - 0.0025), (radius * 1.12, yc + 0.0025), (radius, yc + 0.003)]
        m.loft(lathe(prof, 8, axis_mat=Matrix.Rotation(-math.pi / 2, 3, "X")), thread, 4, 4)
    # fletching: thin slabs, shield cut
    fy0, fy1 = 0.02, 0.02 + fletch_len
    for j in range(vanes):
        ang = TAU * j / vanes + math.pi / 2
        out = Vector((math.cos(ang), 0, math.sin(ang)))
        side = Vector((0, 1, 0)).cross(out)
        ys = np.linspace(fy0, fy1, 7)
        top, bot = [], []
        for y in ys:
            t = (y - fy0) / (fy1 - fy0)
            h = fletch_h * (0.25 + 0.75 * min(1.0, t * 1.6)) * (1 - max(0.0, (t - 0.8) / 0.2) * 0.9)
            p0 = Vector((0, y, 0)) + out * radius * 0.9
            p1 = p0 + out * h + Vector((0, -h * 0.25, 0))
            top.append(p1)
            bot.append(p0)
        th = 0.0005
        rings = [[b + side * th, p + side * th, p - side * th, b - side * th] for b, p in zip(bot, top)]
        m.loft(rings, cock if j == 0 else feather, 1 / fletch_len, 0.5 / (fletch_h * 1.02), cap0=True, cap1=True,
               smooth=False)
    # head
    hy0, hy1 = y1 - 0.012, length
    if bodkin:
        prof = [(radius * 1.05, hy0), (radius * 1.25, hy0 + 0.012), (radius * 1.1, hy0 + 0.02),
                (radius * 1.25, hy0 + 0.035), (0.0006, hy1)]
        m.loft(lathe(prof, 4, axis_mat=Matrix.Rotation(-math.pi / 2, 3, "X")), iron, 8, 8, cap0=True, smooth=False)
    else:
        prof = [(radius * 1.05, hy0), (radius * 1.2, hy0 + 0.018)]
        m.loft(lathe(prof, 8, axis_mat=Matrix.Rotation(-math.pi / 2, 3, "X")), iron, 8, 8, cap0=True)
        ys = np.linspace(hy0 + 0.014, hy1, 8)
        rings = []
        for y in ys:
            t = (y - ys[0]) / (ys[-1] - ys[0])
            w = 0.014 * math.sin(math.pi * min(1.0, t * 1.25) * 0.85) * (1 - t) ** 0.35 + 0.0005
            th = radius * 0.8 * (1 - t) + 0.0004
            rings.append([Vector((w, y, 0)), Vector((0, y, th)), Vector((-w, y, 0)), Vector((0, y, -th))])
        m.loft(rings, iron, 8, 8, smooth=False)
    return m.to_object(name)


def arrow(ctx):
    return arrow_like(ctx, "Arrow", 0.75, 0.0045, 0.075, 0.12, 0.013, 3, False)


def bolt(ctx):
    return arrow_like(ctx, "Bolt", 0.35, 0.0065, 0.05, 0.06, 0.01, 2, True)


# crossbow

def crossbow(ctx):
    m = Mesh()
    wood = material("xbow_wood", ctx.image("ph:dark_wood_diff_1k.jpg", gain=0.75))
    iron = material("xbow_iron", ctx.image("repo:metal_3.jpg", gain=0.75), metallic=0.5)
    steel = material("xbow_steel", ctx.image("repo:metal_2.jpg", gain=0.5), metallic=0.6)
    bone = material("xbow_bone", ctx.image("repo:ceramic_1.jpg", tint=(0.96, 0.9, 0.76), gain=1.7, name="bone"))
    cord = material("xbow_cord", ctx.image("repo:cloth_2.jpg", tint=(0.72, 0.6, 0.42), name="cord"))
    string = material("xbow_string", color=(0.6, 0.55, 0.44))

    # stock: rounded rectangle lofted from butt (-y) to the front; top stays level, the butt drops
    ys = np.linspace(-0.44, 0.34, 18)

    def stock_dims(y):
        if y < -0.12:
            t = (y + 0.44) / 0.32
            h = 0.11 * (1 - t) + 0.05 * t
            w = 0.05 * (1 - t) + 0.036 * t
        elif y < 0.2:
            h, w = 0.05, 0.036
        else:
            t = (y - 0.2) / 0.14
            h, w = 0.05 - 0.008 * t, 0.036 + 0.008 * t
        return w, h

    def rrect(w, h, n=16, r=0.35):
        pts = []
        for k in range(n):
            a = TAU * (k + 0.5) / n
            x, y = math.cos(a), math.sin(a)
            x = math.copysign(abs(x) ** r, x)
            y = math.copysign(abs(y) ** r, y)
            pts.append((x * w / 2, y * h / 2))
        return pts

    rings = []
    for y in ys:
        w, h = stock_dims(y)
        rings.append([Vector((x, y, 0.025 - h / 2 + z)) for x, z in rrect(w, h)])
    m.loft(rings, wood, 1.2, 3.0, cap0=True, cap1=True)
    # bolt groove: a dark inlay strip on top
    m.box(Vector((0, 0.17, 0.0255)), (0.006, 0.34, 0.002), iron, bevel=0.0)

    # steel prod, tips pulled back by the string
    span, pull = 0.34, 0.075
    xs = np.linspace(-span, span, 21)
    path = [Vector((x, 0.30 - pull * (x / span) ** 2, 0.01)) for x in xs]

    def pprof(i, t):
        f = abs(xs[i]) / span
        hz = 0.034 * (1 - f) + 0.018 * f
        dy = 0.016 * (1 - f) + 0.008 * f
        return ellipse(dy / 2, hz / 2, 8)

    m.loft(sweep(path, Vector((0, 1, 0)), pprof), steel, 2.0, 4.0, cap0=True, cap1=True)
    # string loops on the tips and the string drawn back to the nut
    nut_y = 0.04
    for s in (-1, 1):
        tip = path[0 if s < 0 else -1]
        m.loft(lathe([(0.012, -0.004), (0.012, 0.004)], 8, tip + Vector((-s * 0.004, -0.004, 0))), string, 4, 4)
        rod(m, tip + Vector((-s * 0.006, -0.006, 0)), Vector((s * 0.008, nut_y, 0.032)), 0.0016, string, n=6)
    # cord bridle binding the prod to the stock
    for x in (-0.042, -0.036, -0.03, 0.03, 0.036, 0.042):
        c = Vector((x, 0.30 - pull * (x / span) ** 2, 0.01))
        pts = [c + Vector((0, 0.0115 * math.cos(a), 0.02 * math.sin(a))) for a in np.linspace(0, TAU, 13)[:-1]]
        rings = sweep(pts, Vector((1, 0, 0)), lambda i, t: ellipse(0.0028, 0.0028, 6))
        m.loft(rings, cord, 6, 6, loop_path=True)
    for yc in (0.262, 0.27, 0.278):
        w, h = stock_dims(yc)
        pts = [Vector((x, yc, 0.025 - h / 2 + z)) for x, z in rrect(w + 0.006, h + 0.006, 14, 0.5)]
        rings = sweep(pts, Vector((0, 1, 0)), lambda i, t: ellipse(0.0028, 0.0028, 6))
        m.loft(rings, cord, 6, 6, loop_path=True)
    # stirrup in front
    st = []
    for a in np.linspace(math.pi, 0, 13):
        st.append(Vector((0.055 * math.cos(a), 0.36 + 0.075 * math.sin(a), 0.01 - 0.02 * math.sin(a))))
    st = [Vector((-0.055, 0.33, 0.01))] + st + [Vector((0.055, 0.33, 0.01))]
    m.loft(sweep(st, Vector((0, 0, 1)), lambda i, t: ellipse(0.005, 0.0055, 8)), iron, 3, 3, cap0=True, cap1=True)
    m.box(Vector((0, 0.335, 0.01)), (0.12, 0.012, 0.012), iron, bevel=0.002)
    # rolling nut (bone) with iron side plates and rivets
    nut_rings = lathe([(0.0, -0.02), (0.014, -0.02), (0.016, -0.017), (0.016, 0.017), (0.014, 0.02), (0.0, 0.02)], 14,
                      Vector((0, nut_y, 0.022)), Matrix.Rotation(math.pi / 2, 3, "Y"))
    m.loft(nut_rings, bone, 4, 4)
    for s in (-1, 1):
        m.box(Vector((s * 0.0195, nut_y - 0.01, 0.006)), (0.003, 0.09, 0.034), iron, bevel=0.001)
        for yy in (nut_y - 0.045, nut_y + 0.025):
            m.loft(lathe([(0.0, 0.0), (0.0035, 0.0), (0.0035, 0.002), (0.0, 0.0025)], 8, Vector((s * 0.021, yy, 0.004)),
                         Matrix.Rotation(s * math.pi / 2, 3, "Y")), steel, 4, 4)
    # long trigger lever under the stock
    lev = [Vector((0, nut_y + 0.01, -0.005)), Vector((0, nut_y - 0.02, -0.03)), Vector((0, -0.05, -0.042)),
           Vector((0, -0.12, -0.05)), Vector((0, -0.2, -0.05)), Vector((0, -0.24, -0.045))]
    m.loft(sweep(lev, Vector((1, 0, 0)), lambda i, t: ellipse(0.004, 0.006 * (1 - 0.4 * t), 8)), iron, 3, 3,
           cap0=True, cap1=True)
    # iron butt plate and a front band
    m.box(Vector((0, -0.442, -0.005)), (0.052, 0.004, 0.112), iron, bevel=0.0012)
    m.box(Vector((0, 0.245, 0.0)), (0.04, 0.012, 0.054), iron, bevel=0.002)

    ob = m.to_object("Crossbow")
    ob.data.transform(Matrix.Translation(Vector((0, 0.07, 0.0))))
    return ob


# blowpipe

def blowpipe(ctx):
    m = Mesh()
    cane = material("pipe_cane", ctx.image("ph:bamboo_veneer_diff_1k.jpg", tint=(0.9, 0.72, 0.42), gain=0.8,
                                           name="cane"))
    node = material("pipe_node", ctx.image("ph:bamboo_veneer_diff_1k.jpg", tint=(0.7, 0.55, 0.32), gain=0.7,
                                           name="cane_node"))
    cord = material("pipe_cord", ctx.image("repo:cloth_2.jpg", tint=(0.55, 0.4, 0.25), name="rattan"))
    bone = material("pipe_bone", ctx.image("repo:ceramic_1.jpg", tint=(0.96, 0.9, 0.76), gain=1.7, name="bone"))
    bore = material("pipe_bore", color=(0.03, 0.025, 0.02))

    y0, y1, r = -0.15, 0.65, 0.0115
    to_y = Matrix.Rotation(-math.pi / 2, 3, "X")
    nodes = [0.07, 0.29, 0.5]
    prof = []
    for y in np.linspace(y0 + 0.04, y1 - 0.02, 33):
        rr = r * (1 - 0.08 * (y - y0) / (y1 - y0))
        for ny in nodes:
            d = abs(y - ny)
            if d < 0.012:
                rr += 0.0012 * (1 - d / 0.012)
        prof.append((rr, y))
    rings = lathe(prof, 12, axis_mat=to_y)
    ys = [p[1] for p in prof]
    m.loft(rings, cane, 1.4, 4.0,
           mat_fn=lambda k, i: node if any(abs(ys[i] - ny) < 0.006 for ny in nodes) else cane)
    # mouthpiece (bone), flared, with a dark bore
    mp = [(r * 0.98, y0 + 0.04), (r * 1.15, y0 + 0.035), (r * 1.05, y0 + 0.02), (r * 1.25, y0 + 0.004),
          (r * 1.3, y0), (0.0045, y0)]
    m.loft(lathe(mp, 12, axis_mat=to_y), bone, 6, 6)
    m.loft(lathe([(0.0045, y0), (0.0, y0 + 0.002)], 12, axis_mat=to_y), bore, 6, 6)
    # muzzle ring and bore
    mz = [(prof[-1][0], y1 - 0.02), (r * 1.15, y1 - 0.018), (r * 1.15, y1), (0.0042, y1)]
    m.loft(lathe(mz, 12, axis_mat=to_y), bone, 6, 6)
    m.loft(lathe([(0.0042, y1), (0.0, y1 - 0.002)], 12, axis_mat=to_y), bore, 6, 6)
    # rattan bindings
    for yc, h in ((y0 + 0.07, 0.03), (0.0, 0.05), (y1 - 0.06, 0.025), (0.19, 0.012), (0.4, 0.012)):
        rr = r * 1.03
        k = max(2, int(h / 0.004))
        pf = []
        for j in range(k + 1):
            yy = yc - h / 2 + h * j / k
            pf.append((rr + (0.0014 if j % 2 else 0.0008), yy))
        pf = [(rr - 0.0005, yc - h / 2 - 0.001)] + pf + [(rr - 0.0005, yc + h / 2 + 0.001)]
        m.loft(lathe(pf, 12, axis_mat=to_y), cord, 5, 5)
    return m.to_object("Blowpipe")


# staff

def staff(ctx):
    m = Mesh()
    wood = material("staff_wood", ctx.image("ph:fine_grained_wood_diff_1k.jpg", gain=1.25))
    leather = material("staff_leather", ctx.image("ph:brown_leather_diff_1k.jpg", gain=1.0))
    iron = material("staff_iron", ctx.image("repo:metal_3.jpg", gain=0.8), metallic=0.5)
    brass = material("staff_brass", ctx.image("repo:metal_1.jpg", tint=(1.0, 0.76, 0.4), gain=0.9, name="brass"),
                     metallic=0.6)
    gem = material("staff_gem", color=(0.3, 0.75, 0.95))
    cord = material("staff_cord", color=(0.3, 0.2, 0.13))

    z0, z1 = -0.68, 0.88
    zs = np.linspace(z0, z1, 40)

    def ctr(z):
        t = (z - z0) / (z1 - z0)
        x = 0.005 * math.sin(t * 5.1 + 0.4) + 0.003 * math.sin(t * 13.0)
        y = 0.004 * math.sin(t * 4.2 + 1.9) + 0.0025 * math.cos(t * 11.0)
        return Vector((x, y, z))

    path = [ctr(z) for z in zs]
    knots = [(-0.35, 0.4), (0.33, 2.2), (0.6, 4.1), (-0.52, 5.3)]

    def prof(i, t):
        z = zs[i]
        r = 0.0155 + 0.003 * (z - z0) / (z1 - z0)
        pts = []
        for k in range(12):
            a = TAU * k / 12
            rr = r * (1 + 0.06 * math.sin(3 * a + z * 9) + 0.04 * math.sin(5 * a - z * 17))
            for kz, ka in knots:
                d = abs(z - kz)
                da = abs((a - ka + math.pi) % TAU - math.pi)
                if d < 0.035 and da < 0.8:
                    rr += 0.006 * (1 - d / 0.035) * (1 - da / 0.8)
            pts.append((rr * math.cos(a), rr * math.sin(a)))
        return pts

    m.loft(sweep(path, Vector((1, 0, 0)), prof), wood, 0.7, 3.0, cap0=True)
    # iron ferrule
    fe = [(0.0, z0 - 0.045), (0.009, z0 - 0.04), (0.0165, z0 - 0.0), (0.0175, z0 + 0.04), (0.0168, z0 + 0.045)]
    m.loft(lathe(fe, 12, ctr(z0) * Vector((1, 1, 0))), iron, 4, 4)
    # leather grip with cord ends
    gz = np.linspace(-0.11, 0.13, 9)
    m.loft(sweep([ctr(z) for z in gz], Vector((1, 0, 0)),
                 lambda i, t: ellipse(0.0195 + (0.0012 if i % 2 else 0.0), 0.0195 + (0.0012 if i % 2 else 0.0), 14)),
           leather, 3, 3)
    for z in (-0.115, 0.135):
        m.loft(lathe([(0.019, -0.005), (0.0215, -0.004), (0.0215, 0.004), (0.019, 0.005)], 14, ctr(z)), cord, 5, 5)
    # brass collar below the head
    top = ctr(z1)
    m.loft(lathe([(0.018, -0.03), (0.0215, -0.026), (0.0215, -0.018), (0.0195, -0.012), (0.0205, 0.0),
                  (0.0225, 0.006), (0.0215, 0.014), (0.012, 0.02)], 14, top + Vector((0, 0, -0.005))), brass, 4, 4)
    # three twisting tines cradling a crystal
    gc = top + Vector((0, 0, 0.1))
    for j in range(3):
        ph = TAU * j / 3
        pts = []
        for t in np.linspace(0, 1, 14):
            rad = 0.012 + 0.03 * math.sin(math.pi * min(1.0, t * 1.05)) ** 0.8 - 0.008 * t
            a = ph + 1.3 * t
            pts.append(top + Vector((rad * math.cos(a), rad * math.sin(a), 0.005 + 0.17 * t)))
        m.loft(sweep(pts, Vector((0, 0, 1)), lambda i, t: ellipse(0.0075 * (1 - 0.6 * t), 0.0075 * (1 - 0.6 * t), 8)),
               wood, 2, 3, cap1=True)
    gp = [(0.0, -0.05), (0.02, -0.01), (0.022, 0.01), (0.0, 0.06)]
    m.loft(lathe(gp, 6, gc), gem, 4, 4, smooth=False)
    return m.to_object("Staff")


# mug

def mug(ctx):
    m = Mesh()
    staves = material("mug_staves", ctx.image("repo:wood_2.jpg", gain=1.25))
    inner = material("mug_inner", ctx.image("repo:wood_2.jpg", gain=0.7, name="mug_inner"))
    iron = material("mug_iron", ctx.image("repo:metal_3.jpg", gain=0.7), metallic=0.5)
    handle_wood = material("mug_handle", ctx.image("ph:dark_wood_diff_1k.jpg", gain=0.9))

    rb, rt, h, wall = 0.05, 0.045, 0.135, 0.007
    n = 20
    outer = [(rb * 0.97, 0.0), (rb, 0.004)] + [(rb + (rt - rb) * t, h * t) for t in np.linspace(0.05, 1, 6)]
    outer[-1] = (rt, h)
    m.loft(lathe(outer, n), staves, 4.0, 2.4, cap0=True, cap_mat=inner, swap=True)
    rim = [(rt, h), (rt - wall, h)]
    m.loft(lathe(rim, n), staves, 4, 4)
    inside = [(rt - wall, h), (rb - wall, 0.014), (0.0, 0.014)]
    m.loft(lathe(inside, n), inner, 4.0, 2.4, swap=True)
    for zc in (0.022, 0.112):
        r = rb + (rt - rb) * zc / h
        m.loft(lathe([(r, zc - 0.009), (r + 0.003, zc - 0.008), (r + 0.003, zc + 0.008), (r, zc + 0.009)], n),
               iron, 4, 4)
    # handle: a D shaped bar on +X
    pts = []
    for a in np.linspace(-math.pi / 2, math.pi / 2, 11):
        pts.append(Vector((rb - 0.004 + 0.035 * math.cos(a) + 0.006, 0, 0.068 + 0.042 * math.sin(a))))
    pts = [Vector((rb - 0.012, 0, 0.026))] + pts + [Vector((rt - 0.012, 0, 0.11))]
    m.loft(sweep(pts, Vector((0, 1, 0)), lambda i, t: ellipse(0.0075, 0.009, 10)), handle_wood, 2.5, 3.0,
           cap0=True, cap1=True)
    ob = m.to_object("Mug")
    ob.data.transform(Matrix.Translation(Vector((-(rb + 0.037), 0, -0.068))))
    return ob


# spellbook

def page_textures(ctx):
    paper = bpy.data.images.load(ctx.path("acg:Paper001_1K-JPG_Color.jpg"), check_existing=True)
    w, h = paper.size
    a = np.array(paper.pixels[:], dtype=np.float32).reshape(h, w, -1)[:, :, :3]
    a = a[:512, :1024] if h >= 512 else np.resize(a, (512, 1024, 3))
    lum = a.mean(axis=2, keepdims=True)
    col = lum * np.array((0.98, 0.88, 0.68), dtype=np.float32)
    yy, xx = np.mgrid[0:512, 0:1024].astype(np.float32)
    rng = np.random.default_rng(3)
    # stains and darker edges
    u = (xx % 512) / 512.0
    v = yy / 512.0
    edge = np.minimum.reduce([u, 1 - u, v, 1 - v])
    col *= (0.78 + 0.22 * np.clip(edge / 0.08, 0, 1))[:, :, None]
    for _ in range(6):
        cx, cy, rr = rng.uniform(0, 1024), rng.uniform(0, 512), rng.uniform(20, 70)
        d = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2) / rr
        col *= (1 - 0.08 * np.clip(1 - d, 0, 1))[:, :, None]
    ink = np.array((0.12, 0.08, 0.06), dtype=np.float32)
    red = np.array((0.55, 0.08, 0.05), dtype=np.float32)
    mask = np.zeros((512, 1024), dtype=np.float32)
    redm = np.zeros((512, 1024), dtype=np.float32)
    for page in range(2):
        x0 = page * 512 + 60
        x1 = page * 512 + 452
        if page == 1:
            cx, cy = page * 512 + 256, 170
            d = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2)
            redm += ((np.abs(d - 95) < 3) | (np.abs(d - 80) < 1.5)).astype(np.float32)
            for k in range(5):
                a0 = TAU * k / 5 - math.pi / 2
                a1 = TAU * ((k + 2) % 5) / 5 - math.pi / 2
                p0 = np.array((cx + 80 * math.cos(a0), cy + 80 * math.sin(a0)))
                p1 = np.array((cx + 80 * math.cos(a1), cy + 80 * math.sin(a1)))
                dd = p1 - p0
                t = np.clip(((xx - p0[0]) * dd[0] + (yy - p0[1]) * dd[1]) / dd.dot(dd), 0, 1)
                dist = np.hypot(xx - (p0[0] + t * dd[0]), yy - (p0[1] + t * dd[1]))
                redm += (dist < 2.0).astype(np.float32)
            for k in range(12):
                ang = TAU * k / 12
                gx, gy = cx + 88 * math.cos(ang), cy + 88 * math.sin(ang)
                mask += (np.hypot(xx - gx, yy - gy) < 3.5).astype(np.float32)
            lines = range(300, 470, 18)
        else:
            mask[60:110, x0:x0 + 46] += 1.0
            redm[64:106, x0 + 4:x0 + 42] += 1.0
            lines = list(range(66, 470, 18))
        for ly in lines:
            x = x0 + (56 if page == 0 and ly < 110 else 0)
            end = x1 - (rng.uniform(0, 160) if rng.random() < 0.2 else rng.uniform(0, 12))
            while x < end:
                wl = rng.uniform(14, 52)
                xe = min(x + wl, end)
                for g in np.arange(x, xe, 6.5):
                    gh = rng.uniform(5, 9)
                    gx = int(g)
                    gy = int(ly - gh)
                    mask[gy:ly, gx:gx + 2] += 1.0
                    if rng.random() < 0.3:
                        mask[ly - 3:ly - 1, gx:gx + 5] += 1.0
                x = xe + rng.uniform(6, 10)
    mask = np.clip(mask, 0, 1)[:, :, None] * 0.85
    redm = np.clip(redm, 0, 1)[:, :, None] * 0.9
    col = col * (1 - mask) + ink * mask
    col = col * (1 - redm) + red * redm
    pages = save_image(ctx, "book_pages", np.clip(col, 0, 1)[::-1])
    # page edges: thin stripes
    e = np.ones((64, 256, 3), dtype=np.float32) * np.array((0.86, 0.78, 0.6), dtype=np.float32)
    stripes = 0.82 + 0.18 * rng.random(64)
    e *= stripes[:, None, None]
    edges = save_image(ctx, "book_edges", e)
    return pages, edges


def spellbook(ctx):
    m = Mesh()
    pages_img, edges_img = page_textures(ctx)
    cover = material("book_cover", ctx.image("ph:brown_leather_diff_1k.jpg", gain=0.85))
    pages = material("book_pages", pages_img)
    edge = material("book_edges", edges_img)
    brass = material("book_brass", ctx.image("repo:metal_1.jpg", tint=(1.0, 0.76, 0.4), gain=0.9, name="brass"),
                     metallic=0.6)
    ribbon = material("book_ribbon", color=(0.45, 0.07, 0.06))

    pw, hz = 0.18, 0.13
    ct = 0.004
    tilt = math.radians(14)

    def block_top(x):
        t = x / pw
        return 0.006 + 0.016 * math.sin(math.pi * min(1.0, t * 3.2) / 2) - 0.004 * t

    for side in (1, -1):
        rot = Matrix.Rotation(side * tilt, 4, "Z")
        mir = Matrix.Diagonal((side, 1, 1, 1))
        xf = rot @ mir
        # page block: the top surface carries the page image, the rest the page edges
        xs = np.linspace(0.0, pw, 14)
        prof = [Vector((0.0, 0.0, 0))] + [Vector((x, block_top(x), 0)) for x in xs] + [Vector((pw, 0.0, 0))]
        n = len(prof)
        ring = [[m.bm.verts.new(xf @ (p + Vector((0, 0, z)))) for p in prof] for z in (-hz, hz)]
        mid = xf @ Vector((pw / 2, 0.004, 0))
        for k in range(n - 1):
            q = [ring[0][k], ring[0][k + 1], ring[1][k + 1], ring[1][k]]
            if 1 <= k < n - 2:
                uv = [(0.5 - 0.5 * side * prof[j].x / pw, zz) for j, zz in ((k, 0), (k + 1, 0), (k + 1, 1), (k, 1))]
                m.face(q, uv, pages, out=Vector((0, 1, 0)))
            else:
                m.face(q, [(0, 0), (1, 0), (1, 1), (0, 1)], edge, smooth=False, out=q[0].co + q[2].co - 2 * mid)
        for r, zo in ((ring[0], -1), (ring[1], 1)):
            m.face(list(r), [(v.co.x * 6, v.co.y * 6) for v in r], edge, smooth=False, out=Vector((0, 0, zo)))
        # cover board under the pages
        cx = (pw + 0.012) / 2 - 0.003
        m.box(xf @ Vector((cx, -ct / 2, 0)), (pw + 0.012, ct, 2 * hz + 0.014), cover, bevel=0.0012,
              rot=(rot @ mir).to_3x3() if side > 0 else rot.to_3x3(), uv_scale=4.0)
        # brass corners
        for zc in (-1, 1):
            m.box(xf @ Vector((pw + 0.003 - 0.012, -ct / 2 - 0.0002, zc * (hz + 0.007 - 0.012))),
                  (0.026, ct + 0.0016, 0.026), brass, bevel=0.0008, rot=rot.to_3x3(), uv_scale=8.0)
        # boss in the middle of the cover back
        m.loft(lathe([(0.0, -0.006), (0.012, -0.004), (0.014, 0.0)], 10, xf @ Vector((pw / 2 + 0.003, -ct, 0)),
                     rot.to_3x3() @ Matrix.Rotation(math.pi / 2, 3, "X")), brass, 8, 8)
    # rounded spine behind the gutter
    sp = [Vector((0.009 * math.cos(a), -ct - 0.004 * math.sin(a) - 0.002, 0)) for a in np.linspace(0, math.pi, 7)]
    rings = [[p + Vector((0, 0, z)) for p in sp] for z in (-hz - 0.007, hz + 0.007)]
    m.loft(rings, cover, 4, 4, closed=False)
    # ribbon bookmark lying in the gutter and hanging below
    rib = [Vector((0.002, 0.0045, hz - 0.01)), Vector((0.003, 0.0045, 0.0)), Vector((0.002, 0.0045, -hz)),
           Vector((0.004, 0.0, -hz - 0.02)), Vector((0.012, -0.004, -hz - 0.07))]
    rings = sweep(rib, Vector((0, 1, 0)), lambda i, t: [(-0.0005, -0.004), (-0.0005, 0.004), (0.0005, 0.004),
                                                         (0.0005, -0.004)])
    m.loft(rings, ribbon, 4, 4, cap0=True, cap1=True, smooth=False)
    return m.to_object("Spellbook")


BUILDERS = {
    "Bow": bow,
    "Arrow": arrow,
    "Bolt": bolt,
    "Crossbow": crossbow,
    "Blowpipe": blowpipe,
    "Staff": staff,
    "Mug": mug,
    "Spellbook": spellbook,
}
