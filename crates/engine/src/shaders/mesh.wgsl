const MAX_LIGHTS: u32 = 16u;
const SHADOW_SIZE: f32 = 4096.0;

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    zenith: vec4<f32>,
    horizon: vec4<f32>,
    ground: vec4<f32>,
    fog: vec4<f32>,
    params: vec4<f32>,
    camera: vec4<f32>,
    sky: vec4<f32>,
    moon: vec4<f32>,
    sky2: vec4<f32>,
    light_pos: array<vec4<f32>, 16>,
    light_col: array<vec4<f32>, 16>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;

/// Photo textures for materials (see engine::textures): per material its first layer (or -1), how many, how they are laid
/// and how much of the photos' own hue to keep; then per layer its average color and tile size in meters.
struct TexTable {
    mat: array<vec4<f32>, 32>,
    layer: array<vec4<f32>, 96>,
};
@group(1) @binding(2) var mat_tex: texture_2d_array<f32>;
@group(1) @binding(3) var mat_sampler: sampler;
@group(1) @binding(4) var pixel_sampler: sampler;
@group(1) @binding(5) var<uniform> tex_table: TexTable;
const TEX_SIZE: f32 = 1024.0;
/// Texels per meter in the pixel art style.
const PIXELS_PER_M: f32 = 16.0;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) light: f32,
    @location(4) m0: vec4<f32>,
    @location(5) m1: vec4<f32>,
    @location(6) m2: vec4<f32>,
    @location(7) m3: vec4<f32>,
    @location(8) tint: vec4<f32>,
    @location(9) material: f32,
    @location(12) mark: vec4<f32>,
    @location(13) mark2: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) light: f32,
    @location(4) local: vec3<f32>,
    @location(5) material: f32,
    @location(6) lnormal: vec3<f32>,
    @location(7) mark: vec4<f32>,
    @location(8) mark2: vec4<f32>,
    /// 0 to 1, the same over one placed object: picks its bricks, planks or roof tiles.
    @location(9) @interpolate(flat) seed: f32,
    /// Texture coordinates and 1 + the layer to read the color from; 0 for none.
    @location(10) uv: vec3<f32>,
};

fn model_of(v: VsIn) -> mat4x4<f32> {
    return mat4x4<f32>(vec4<f32>(v.m0.xyz, 0.0), v.m1, v.m2, v.m3);
}

/// A draw can override its vertices' light (carried as light + 10 in the model matrix's spare element); glowing
/// vertices keep theirs.
fn light_of(vertex_light: f32, m0w: f32) -> f32 {
    if (m0w > 5.0 && vertex_light < 1.5) {
        return m0w - 10.0;
    }
    return vertex_light;
}

/// Things that move on their own: grass bends in gusts of wind, flames lick upwards and waver.
fn animate(v: VsIn, world: vec4<f32>) -> vec4<f32> {
    let m = u32(v.material + 0.5) % 32u;
    let t = g.params.x;
    var p = world;
    if (m == 26u) {
        let w = v.mark.x;
        let ph = dot(world.xz, vec2<f32>(0.21, 0.17));
        // Gusts roll across the field as slow waves.
        let gust = 0.55 + 0.45 * sin(t * 0.8 - world.x * 0.045 - world.z * 0.03);
        p.x += w * gust * (0.22 * sin(t * 1.9 + ph) + 0.06 * sin(t * 4.3 + ph * 2.7) + 0.12);
        p.z += w * gust * (0.12 * cos(t * 1.6 + ph * 1.3) + 0.05 * sin(t * 3.7 + ph) + 0.06);
        p.y -= w * gust * 0.08;
    } else if (m == 27u) {
        let up = v.mark.x;
        let ph = v.mark.y * 6.2832;
        let size = v.mark.z;
        let k = up * up * size;
        p.x += k * (0.16 * sin(t * 8.3 + ph) + 0.09 * sin(t * 13.1 + ph * 1.7));
        p.z += k * (0.16 * cos(t * 7.1 + ph * 1.3) + 0.09 * sin(t * 11.9 + ph));
        p.y += up * size * (0.22 * sin(t * 9.7 + ph * 2.1) + 0.1 * sin(t * 17.3 + ph));
    }
    return p;
}

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let model = model_of(v);
    let world = animate(v, model * vec4<f32>(v.pos, 1.0));
    var o: VsOut;
    o.clip = g.view_proj * world;
    o.rel = world.xyz;
    o.normal = (model * vec4<f32>(v.normal, 0.0)).xyz;
    o.color = v.color * v.tint.rgb;
    o.light = light_of(v.light, v.m0.w);
    o.local = v.pos;
    o.material = v.material;
    o.lnormal = v.normal;
    o.mark = v.mark;
    o.mark2 = v.mark2;
    o.seed = object_seed(v.m3.xyz);
    return o;
}

/// From where an object stands (its model's translation, relative to the camera).
fn object_seed(t: vec3<f32>) -> f32 {
    return hash3(floor((t + g.camera.xyz) * 0.5) + vec3<f32>(0.31, 0.17, 0.73));
}

/// Rain and snow: a box of drops around the camera, each falling through it and wrapping around, anchored to the
/// world so they stream past as you move. The model's diagonal carries the box width, its height and 1 for rain or
/// 2 for snow; the tint is the lit color and, in alpha, how much of it falls (drops above that are dropped).
@vertex
fn vs_precip(v: VsIn) -> VsOut {
    var o: VsOut;
    let w = v.m0.x;
    let h = v.m1.y;
    let snow = v.m2.z > 1.5;
    let r = v.color.x;
    let t = g.params.x;
    o.material = v.material;
    o.lnormal = v.normal;
    o.mark = vec4<f32>(0.0);
    o.mark2 = vec4<f32>(0.0);
    o.local = v.pos;
    o.normal = vec3<f32>(0.0, 1.0, 0.0);
    if (r > v.tint.w) {
        o.clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        o.rel = vec3<f32>(0.0);
        o.color = vec3<f32>(0.0);
        o.light = 0.0;
        return o;
    }
    let size = vec3<f32>(w, h, w);
    let wind = vec2<f32>(sin(t * 0.05) * 1.5 + 1.0, cos(t * 0.04) * 1.2);
    let speed = select(8.5, 1.1, snow) * (0.85 + 0.3 * fract(r * 13.7));
    var p = v.pos * size + vec3<f32>(r * 37.0, 0.0, r * 91.0);
    p.y -= t * speed;
    // Rain falls straight down; snow drifts with the wind.
    if (snow) {
        p.x += t * wind.x * 0.8;
        p.z += t * wind.y * 0.8;
        p.x += sin(t * 1.3 + r * 40.0) * 0.5;
        p.z += cos(t * 1.1 + r * 30.0) * 0.5;
    }
    // Wrap into the box around the camera, so each drop keeps its place in the world.
    let lo = g.camera.xyz - size * 0.5;
    let rel = lo + (p - lo - floor((p - lo) / size) * size) - g.camera.xyz;
    let corner = v.normal.xy;
    let to_cam = normalize(-rel + vec3<f32>(0.0001));
    var off: vec3<f32>;
    if (snow) {
        let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), to_cam));
        let up = cross(to_cam, right);
        off = (right * corner.x + up * corner.y) * 0.03;
    } else {
        // A vertical streak, turned to face you.
        let fall = vec3<f32>(0.0, -1.0, 0.0);
        let right = normalize(cross(fall, to_cam) + vec3<f32>(0.0001, 0.0, 0.0));
        off = right * corner.x * 0.011 + fall * corner.y * 0.32;
    }
    let pos = rel + off;
    o.clip = g.view_proj * vec4<f32>(pos, 1.0);
    o.rel = pos;
    o.color = v.tint.rgb;
    // Thin out close to the eye and toward the sides of the box, so its edges never show.
    let edge = max(abs(rel.x), abs(rel.z)) / (w * 0.5);
    let near = select(smoothstep(0.4, 1.6, length(rel)), smoothstep(1.0, 3.5, length(rel)), snow);
    let fade = near * (1.0 - smoothstep(0.75, 1.0, edge)) * (1.0 - smoothstep(0.8, 1.0, abs(rel.y) / (h * 0.5)));
    o.light = select(0.32, 0.9, snow) * fade;
    o.mark = vec4<f32>(select(0.0, 1.0, snow), 0.0, 0.0, 0.0);
    return o;
}

@fragment
fn fs_precip(i: VsOut) -> @location(0) vec4<f32> {
    // Flakes are soft round dots, streaks fade toward their sides.
    let c = i.lnormal.xy;
    var a = i.light;
    if (i.mark.x > 0.5) {
        a *= 1.0 - smoothstep(0.35, 1.0, length(c));
    } else {
        a *= 1.0 - abs(c.x) * 0.6;
    }
    return vec4<f32>(apply_fog(i.color, i.rel), a);
}

/// Light added over the scene (see `Renderer::draw_glow`): the tint's alpha is its strength, carried in `light`.
@vertex
fn vs_glow(v: VsIn) -> VsOut {
    let model = model_of(v);
    let world = model * vec4<f32>(v.pos, 1.0);
    var o: VsOut;
    o.clip = g.view_proj * world;
    o.rel = world.xyz;
    o.normal = (model * vec4<f32>(v.normal, 0.0)).xyz;
    o.color = v.color * v.tint.rgb;
    o.light = v.tint.a;
    o.local = v.pos;
    o.material = v.material;
    o.lnormal = v.normal;
    o.mark = v.mark;
    o.mark2 = v.mark2;
    o.seed = 0.0;
    o.uv = vec3<f32>(0.0);
    return o;
}

/// Brightest where the surface faces the camera, nothing at the silhouette, fading into the fog with distance and
/// close to the eye.
@fragment
fn fs_glow(i: VsOut) -> @location(0) vec4<f32> {
    let dist = length(i.rel);
    let facing = abs(dot(normalize(i.normal), -i.rel / max(dist, 0.0001)));
    let fog = clamp(1.0 - exp(-dist * g.fog.x), 0.0, 1.0);
    // Faded right at the eye, so a mote drifting past the camera does not white out the view.
    let near = smoothstep(0.3, 2.0, dist);
    return vec4<f32>(i.color * i.light * facing * facing * (1.0 - fog) * near, 0.0);
}

/// Joint matrices for skinned draws; each draw's palette starts at the index carried in its tint's alpha.
@group(2) @binding(0) var<storage, read> joints: array<mat4x4<f32>>;

struct SkinIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) light: f32,
    @location(4) m0: vec4<f32>,
    @location(5) m1: vec4<f32>,
    @location(6) m2: vec4<f32>,
    @location(7) m3: vec4<f32>,
    @location(8) tint: vec4<f32>,
    @location(9) material: f32,
    @location(10) joint: vec4<f32>,
    @location(11) weight: vec4<f32>,
    @location(12) uv: vec3<f32>,
};

fn skin_matrix(v: SkinIn) -> mat4x4<f32> {
    let base = u32(v.tint.w + 0.5);
    let j = vec4<u32>(v.joint + vec4<f32>(0.5));
    return joints[base + j.x] * v.weight.x + joints[base + j.y] * v.weight.y + joints[base + j.z] * v.weight.z + joints[base + j.w] * v.weight.w;
}

@vertex
fn vs_skin(v: SkinIn) -> VsOut {
    let skin = skin_matrix(v);
    let model = mat4x4<f32>(vec4<f32>(v.m0.xyz, 0.0), v.m1, v.m2, v.m3);
    let posed = skin * vec4<f32>(v.pos, 1.0);
    let world = model * posed;
    var o: VsOut;
    o.clip = g.view_proj * world;
    o.rel = world.xyz;
    o.normal = (model * (skin * vec4<f32>(v.normal, 0.0))).xyz;
    o.color = v.color * v.tint.rgb;
    o.light = light_of(v.light, v.m0.w);
    // Photos are laid out over the body at rest, so they stay put on a moving limb.
    o.local = v.pos;
    o.material = v.material;
    o.lnormal = v.normal;
    o.seed = object_seed(v.m3.xyz);
    o.uv = v.uv;
    o.mark = vec4<f32>(0.0);
    o.mark2 = vec4<f32>(0.0);
    return o;
}

@vertex
fn vs_skin_shadow(v: SkinIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(vec4<f32>(v.m0.xyz, 0.0), v.m1, v.m2, v.m3);
    return g.light_vp * (model * (skin_matrix(v) * vec4<f32>(v.pos, 1.0)));
}

@vertex
fn vs_shadow(v: VsIn) -> @builtin(position) vec4<f32> {
    let world = model_of(v) * vec4<f32>(v.pos, 1.0);
    return g.light_vp * world;
}

fn sky_color(dir: vec3<f32>) -> vec3<f32> {
    let up = clamp(dir.y, -1.0, 1.0);
    var c = mix(g.horizon.rgb, g.zenith.rgb, pow(max(up, 0.0), 0.45));
    c = mix(c, g.horizon.rgb * 0.8, smoothstep(0.0, -0.4, up));
    let s = max(dot(dir, g.sun_dir.xyz), 0.0);
    c += g.sun_color.rgb * (pow(s, 8.0) * 0.15 + pow(s, 64.0) * 0.3);
    return c;
}

fn apply_fog(c: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    let dist = length(rel);
    let dir = rel / max(dist, 0.0001);
    let f = clamp(1.0 - exp(-dist * g.fog.x), 0.0, 1.0);
    return mix(c, sky_color(dir), f);
}

fn sun_visibility(rel: vec3<f32>, n: vec3<f32>) -> f32 {
    let p = g.light_vp * vec4<f32>(rel + n * 0.06, 1.0);
    let uv = vec2<f32>(p.x * 0.5 + 0.5, -p.y * 0.5 + 0.5);
    if (uv.x <= 0.0 || uv.x >= 1.0 || uv.y <= 0.0 || uv.y >= 1.0 || p.z >= 1.0 || p.z <= 0.0) {
        return 1.0;
    }
    let texel = 1.0 / SHADOW_SIZE;
    var s = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            s += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2<f32>(f32(x), f32(y)) * texel, p.z - 0.00006);
        }
    }
    let edge = smoothstep(0.85, 1.0, max(abs(uv.x * 2.0 - 1.0), abs(uv.y * 2.0 - 1.0)));
    return mix(s / 9.0, 1.0, edge);
}

fn point_lights(rel: vec3<f32>, n: vec3<f32>, indoor: bool) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let count = min(u32(g.params.y), MAX_LIGHTS);
    let t = g.params.x;
    for (var k = 0u; k < count; k++) {
        let lp = g.light_pos[k];
        let lc = g.light_col[k];
        let flags = u32(lc.w);
        let everywhere = (flags & 4u) == 4u;
        if (!everywhere && ((flags & 1u) == 1u) != indoor) {
            continue;
        }
        let d = lp.xyz - rel;
        let dist = length(d);
        if (dist >= lp.w) {
            continue;
        }
        let l = d / max(dist, 0.001);
        let r = dist / lp.w;
        let att = (1.0 - r * r) * (1.0 - r * r);
        var flick = 1.0;
        if ((flags & 2u) == 2u) {
            let fk = f32(k) * 3.7;
            flick = 0.85 + 0.1 * sin(t * 9.0 + fk) + 0.05 * sin(t * 23.0 + fk * 2.0);
        }
        var strength = 1.0;
        if (!indoor && !everywhere) {
            strength = g.params.z;
        }
        sum += lc.rgb * att * flick * strength * (max(dot(n, l), 0.0) * 0.9 + 0.2);
    }
    return sum * 0.9;
}

// --- procedural surface detail ----------------------------------------------------------------------------

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn hash3(p: vec3<f32>) -> f32 {
    return hash2(p.xy + vec2<f32>(p.z * 17.13, p.z * 5.71));
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    return vnoise(p) * 0.55 + vnoise(p * 2.03 + 7.1) * 0.3 + vnoise(p * 4.1 + 3.3) * 0.15;
}

/// Cells for stones and cracks: x is distance to the nearest edge, y a value per cell.
fn cells(p: vec2<f32>) -> vec2<f32> {
    let i = floor(p);
    let f = fract(p);
    var d1 = 9.0;
    var d2 = 9.0;
    var id = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let o = vec2<f32>(f32(x), f32(y));
            let c = i + o;
            let pt = o + vec2<f32>(hash2(c), hash2(c + 19.7)) * 0.8 + 0.1 - f;
            let d = dot(pt, pt);
            if (d < d1) {
                d2 = d1;
                d1 = d;
                id = hash2(c + 3.3);
            } else if (d < d2) {
                d2 = d;
            }
        }
    }
    return vec2<f32>(sqrt(d2) - sqrt(d1), id);
}

/// Coordinates on the face a point lies on: horizontal faces use x and z, walls run along the wall and up.
fn planar(p: vec3<f32>, n: vec3<f32>) -> vec2<f32> {
    let a = abs(n);
    if (a.y > 0.7) {
        return p.xz;
    }
    if (a.x > a.z) {
        return vec2<f32>(p.z, p.y);
    }
    return vec2<f32>(p.x, p.y);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.3, 0.59, 0.11));
}

struct Surf {
    color: vec3<f32>,
    spec: f32,
    glow: vec3<f32>,
    /// Height of the surface detail in meters, turned into lighting relief after the material is worked out.
    h: f32,
};

/// Running bond of bricks or blocks: x is the distance to the nearest joint in meters, y an id per brick, z its row.
fn bond(uv: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    var b = uv / size;
    let row = floor(b.y);
    b.x += row * 0.5 + (hash2(vec2<f32>(row, 3.1)) - 0.5) * 0.2;
    let f = fract(b);
    let e = min(min(f.x, 1.0 - f.x) * size.x, min(f.y, 1.0 - f.y) * size.y);
    return vec3<f32>(e, hash2(floor(b)), row);
}

/// `smoothstep(a, b, x)` for the edge of a thin line or joint about `b` wide, safe at any distance. `pxs` is the
/// size of a pixel in x's units. The edge is never made sharper than a pixel, and as the line gets thinner than a
/// pixel it fades towards 1 (no line) in step with how little of the pixel it still covers, which is what the
/// pixel would average to. Without this, thin lines break into dotted trails up close and into crawling dark
/// streaks in the distance.
fn aa_step(a: f32, b: f32, x: f32, pxs: f32) -> f32 {
    let w = max(b - a, pxs);
    let s = smoothstep(a, a + w, x);
    return mix(1.0, s, clamp(b * 2.0 / max(pxs, 1e-6), 0.0, 1.0));
}

/// A thin wandering crack where `p` crosses a noise contour; 1 on the crack. `pxs` is the size of a pixel in `p`'s
/// units.
fn crack(p: vec2<f32>, width: f32, pxs: f32) -> f32 {
    let v = abs(vnoise(p) + vnoise(p * 2.1 + 3.7) * 0.5 - 0.75);
    return 1.0 - aa_step(0.0, width, v, pxs * 2.0);
}

/// Moss growing on top of things and in hollows: 0 to 1.
fn moss_amount(world: vec3<f32>, n: vec3<f32>, hollow: f32) -> f32 {
    let spots = smoothstep(0.52, 0.72, fbm(world.xz * 0.6 + world.y * 0.9));
    return clamp(spots * (smoothstep(0.1, 0.7, n.y) * 0.8 + hollow), 0.0, 1.0);
}

fn moss_color(world: vec3<f32>) -> vec3<f32> {
    return mix(vec3<f32>(0.16, 0.26, 0.07), vec3<f32>(0.3, 0.38, 0.12), vnoise(world.xz * 6.0 + world.y * 3.0));
}

/// Weathering for building surfaces: broad uneven tone, rain streaks running down, grime near the ground.
fn weather(c: vec3<f32>, world: vec3<f32>, local: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var out = c * (0.92 + 0.16 * fbm(world.xz * 0.15 + world.y * 0.2));
    if (abs(n.y) < 0.6) {
        let streak = smoothstep(0.55, 0.85, vnoise(vec2<f32>((world.x + world.z) * 3.0, world.y * 0.25)));
        out *= 1.0 - 0.13 * streak;
        out *= mix(0.72, 1.0, smoothstep(-0.1, 1.1, local.y + 0.25 * fbm(world.xz * 2.0)));
    }
    return out;
}

/// `far` is 0 close up and 1 in the distance: fine detail fades out there so it does not shimmer. `px` is the size
/// of a pixel on the surface in meters, for drawing thin lines without aliasing (see `aa_step`).
fn surface(mat: u32, base: vec3<f32>, world: vec3<f32>, local: vec3<f32>, n: vec3<f32>, ln: vec3<f32>, far: f32, px: f32) -> Surf {
    let near = 1.0 - far;
    var s: Surf;
    s.color = base;
    s.spec = 0.0;
    s.glow = vec3<f32>(0.0);
    s.h = 0.0;
    let uv = planar(local, ln);
    switch mat {
        case 1u: { // grass: tufts, tones at several scales, dry patches, clover, bare spots, the odd flower
            let p = world.xz;
            let broad = fbm(p * 0.045);
            let meso = fbm(p * 0.35);
            let micro = vnoise(p * 7.0);
            let blades = vnoise(vec2<f32>(p.x * 31.0 + p.y * 13.0, p.y * 29.0 - p.x * 11.0));
            var c = base * (0.8 + 0.26 * broad) * (0.86 + 0.22 * meso) * (1.0 + (blades - 0.5) * 0.18 * near);
            let dry = smoothstep(0.58, 0.78, vnoise(p * 0.08 + 4.0));
            c = mix(c, c * vec3<f32>(1.25, 1.12, 0.62), dry * 0.75);
            let clover = smoothstep(0.62, 0.72, vnoise(p * 0.9 + 11.0));
            c = mix(c, base * vec3<f32>(0.62, 0.8, 0.55), clover * 0.6);
            let bare = smoothstep(0.72, 0.82, fbm(p * 0.25 + 7.0) * 0.75 + micro * 0.25 * near);
            c = mix(c, vec3<f32>(0.33, 0.27, 0.18) * (0.85 + 0.3 * micro * near), bare * 0.8);
            s.h = (meso * 0.05 + blades * 0.025) * (1.0 - bare) + micro * 0.01;
            let fp = p * 6.0;
            let cell = floor(fp);
            let centre = cell + 0.5 + (vec2<f32>(hash2(cell + 1.7), hash2(cell + 9.1)) - 0.5) * 0.5;
            if (hash2(cell) > 0.985 && length(fp - centre) < 0.16 && bare < 0.3 && far < 0.5) {
                c = mix(vec3<f32>(0.95, 0.9, 0.55), vec3<f32>(0.85, 0.6, 0.85), hash2(cell + 5.0));
                s.h += 0.02;
            }
            s.color = c;
        }
        case 2u: { // dirt: pebbles poking out, ruts and clods, damp darker patches
            let p = world.xz;
            let pebbles = cells(p * 4.0);
            let stone = step(0.78, pebbles.y) * smoothstep(0.0, 0.25, pebbles.x) * near;
            let lumps = fbm(p * 1.3);
            var c = base * (0.75 + 0.4 * lumps) * (1.0 + (vnoise(p * 9.0) - 0.5) * 0.15 * near);
            c = mix(c, mix(base, vec3<f32>(0.4, 0.38, 0.35), 0.5) * (0.85 + 0.3 * pebbles.y), stone * 0.8);
            let damp = smoothstep(0.6, 0.75, vnoise(p * 0.2 + 2.0));
            c *= 1.0 - 0.25 * damp;
            s.color = c;
            s.h = lumps * 0.04 + stone * 0.02 + vnoise(p * 9.0) * 0.008;
        }
        case 3u: { // sand: wind ripples, finer grains, shells and pebbles here and there
            let p = world.xz;
            let r = sin(dot(p, vec2<f32>(0.8, 0.6)) * 5.0 + fbm(p * 0.3) * 6.0);
            s.color = base * (0.93 + 0.07 * r) * (0.9 + 0.14 * vnoise(p * 2.0)) * (0.95 + 0.08 * hash2(floor(p * 40.0)));
            s.h = r * 0.012 + fbm(p * 0.5) * 0.04;
            if (hash2(floor(p * 3.0)) > 0.985) {
                s.color *= vec3<f32>(1.1, 1.05, 1.0);
                s.h += 0.01;
            }
        }
        case 4u: { // snow: soft drifts, glittering
            let p = world.xz;
            s.color = base * (0.94 + 0.08 * fbm(p * 0.5));
            s.h = fbm(p * 0.4) * 0.12 + vnoise(p * 3.0) * 0.01;
            s.spec = 0.25;
            if (hash3(floor(world * 30.0)) > 0.996 && far < 0.3) {
                s.glow = vec3<f32>(0.6) * max(g.sun_dir.y, 0.0);
            }
        }
        case 5u: { // swamp mud: lumpy, puddles lying flat and shining, slime
            let p = world.xz;
            let wet = smoothstep(0.55, 0.62, fbm(p * 0.12));
            let lumps = fbm(p * 0.8);
            s.color = base * (0.7 + 0.35 * fbm(p * 0.6));
            s.color = mix(s.color, vec3<f32>(0.2, 0.28, 0.1), smoothstep(0.6, 0.75, vnoise(p * 0.4 + 9.0)) * 0.6);
            s.color = mix(s.color, vec3<f32>(0.05, 0.08, 0.06), wet);
            s.spec = 0.15 + wet * 0.85;
            s.h = lumps * 0.05 * (1.0 - wet);
        }
        case 6u: { // rock: strata, blocky fractures, chips, lichen and moss
            let pp = planar(world, n);
            let band = sin(world.y * 2.3 + fbm(world.xz * 0.08) * 5.0) * 0.5 + 0.5;
            let c = cells(pp * 1.3);
            var col = base * (0.76 + 0.3 * band) * (0.88 + 0.22 * c.y) * (0.9 + 0.15 * vnoise(world.xz * 0.5 + world.y));
            let joint = aa_step(0.0, 0.06, c.x, px * 1.3);
            col *= mix(0.55, 1.0, joint);
            let fine = crack(pp * 3.0, 0.03, px * 3.0) * near;
            col *= 1.0 - 0.3 * fine;
            let lichen = smoothstep(0.7, 0.78, vnoise(pp * 2.5 + 5.0)) * near;
            col = mix(col, vec3<f32>(0.62, 0.62, 0.38), lichen * 0.5);
            let m = moss_amount(world, n, 0.0);
            s.color = mix(col, moss_color(world), m * 0.85);
            s.h = joint * (0.08 + 0.06 * c.y) + band * 0.03 + fbm(pp * 4.0) * 0.02 - fine * 0.015 + m * 0.01;
        }
        case 7u: { // bricks: proud and sunken bricks, chipped edges, burnt and pale ones, salt stains, moss in the joints
            let b = bond(uv, vec2<f32>(0.26, 0.085));
            let face = aa_step(0.004, 0.014, b.x, px);
            let chip = step(0.78, vnoise(uv * 35.0)) * (1.0 - smoothstep(0.01, 0.03, b.x));
            var brick = base * (0.74 + 0.42 * b.y);
            brick *= mix(vec3<f32>(1.0), vec3<f32>(0.62, 0.5, 0.45), step(0.9, hash2(vec2<f32>(b.y * 31.0, 1.0))));
            brick *= mix(vec3<f32>(1.0), vec3<f32>(1.2, 1.12, 1.0), step(0.85, hash2(vec2<f32>(b.y * 17.0, 2.0))));
            brick *= 0.9 + 0.12 * vnoise(uv * 30.0);
            let salt = smoothstep(0.62, 0.8, fbm(vec2<f32>(uv.x * 2.0, uv.y * 0.8)));
            brick = mix(brick, vec3<f32>(0.85, 0.82, 0.76), salt * 0.35);
            let mortar = vec3<f32>(0.62, 0.58, 0.52) * (0.85 + 0.15 * vnoise(uv * 25.0));
            var c = mix(mortar * 0.8, brick, face);
            c *= 1.0 - 0.35 * chip;
            let m = moss_amount(world, n, (1.0 - face) * 0.6);
            c = mix(c, moss_color(world), m * 0.7);
            s.color = weather(c, world, local, n);
            s.h = face * (0.012 + (hash2(vec2<f32>(b.y * 7.0, 5.0)) - 0.4) * 0.012) - chip * 0.008 + vnoise(uv * 40.0) * 0.002;
        }
        case 8u: { // stone wall: irregular stones bulging out of deep mortar, each its own tint, some cracked, lichen, moss
            let c = cells(uv * vec2<f32>(2.0, 3.0));
            let bulge = smoothstep(0.0, 0.3, c.x);
            let tint = mix(vec3<f32>(1.06, 1.0, 0.92), vec3<f32>(0.92, 0.97, 1.05), hash2(vec2<f32>(c.y * 13.0, 1.0)));
            var stone = base * tint * (0.68 + 0.5 * c.y) * (0.88 + 0.18 * vnoise(uv * 11.0));
            let cracked = step(0.75, hash2(vec2<f32>(c.y * 5.0, 2.0)));
            let fine = crack(uv * 5.0 + c.y * 10.0, 0.025, px * 5.0) * cracked;
            stone *= 1.0 - 0.45 * fine;
            let lichen = smoothstep(0.74, 0.8, vnoise(uv * 4.0 + c.y * 3.0));
            stone = mix(stone, vec3<f32>(0.7, 0.7, 0.5), lichen * 0.5);
            let mortar = vec3<f32>(0.3, 0.28, 0.25) * (0.8 + 0.3 * vnoise(uv * 20.0));
            var col = mix(mortar, stone, aa_step(0.02, 0.08, c.x, px * 3.0));
            let m = moss_amount(world, n, (1.0 - bulge) * 0.5 + smoothstep(0.6, 0.0, local.y) * 0.5);
            col = mix(col, moss_color(world), m * 0.75);
            s.color = weather(col, world, local, n);
            s.h = bulge * (0.035 + 0.03 * hash2(vec2<f32>(c.y * 3.0, 4.0))) + vnoise(uv * 14.0) * 0.006 - fine * 0.01;
        }
        case 9u: { // wood: raised grain, sunken plank seams, knots, nail heads, grey weathering
            var w = uv;
            if (abs(ln.y) <= 0.7) {
                w = uv.yx;
            }
            let plank = floor(w.y / 0.2);
            let along = w.x + hash2(vec2<f32>(plank, 1.0)) * 7.0;
            let grain = sin(along * 3.0 + fbm(vec2<f32>(along * 2.0, w.y * 26.0)) * 7.0) * 0.5 + 0.5;
            var c = base * (0.78 + 0.3 * grain) * (0.9 + 0.15 * vnoise(vec2<f32>(along * 0.8, w.y * 40.0)));
            c *= 0.9 + 0.2 * hash2(vec2<f32>(plank, 4.0));
            let fy = fract(w.y / 0.2);
            let seam = 1.0 - aa_step(0.0, 0.05, min(fy, 1.0 - fy), px * 5.0);
            let kp = vec2<f32>(along * 1.5, w.y * 5.0);
            let kc = floor(kp);
            let kd = length((fract(kp) - 0.5) * vec2<f32>(1.0, 2.2));
            let knot = step(0.88, hash2(kc)) * (1.0 - smoothstep(0.08, 0.22, kd));
            c *= 1.0 - 0.45 * knot;
            let grey = smoothstep(0.5, 0.75, fbm(world.xz * 0.3 + world.y * 0.5));
            c = mix(c, vec3<f32>(luma(c)) * vec3<f32>(1.0, 0.98, 0.95) * 1.1, grey * 0.35);
            c *= 1.0 - 0.5 * seam;
            let nail = 1.0 - smoothstep(0.012, 0.02, length(vec2<f32>(fract(along * 1.25) - 0.5, (fy - 0.5) * 0.2) * vec2<f32>(0.8, 1.0)));
            c = mix(c, vec3<f32>(0.18, 0.17, 0.16), nail * step(0.7, hash2(vec2<f32>(floor(along * 1.25), plank))));
            s.color = c;
            s.h = grain * 0.002 - seam * 0.006 + knot * 0.002;
        }
        case 10u: { // thatch: layered clumps of straw, darker wet streaks, moss
            let row = floor(uv.y * 2.5);
            let fy = fract(uv.y * 2.5);
            let straw = hash2(vec2<f32>(floor(uv.x * 40.0 + hash2(vec2<f32>(row, 1.0)) * 10.0), row));
            var c = base * (0.7 + 0.45 * straw) * (0.82 + 0.25 * fbm(uv * 3.0));
            c *= mix(0.68, 1.0, smoothstep(0.0, 0.3, fy));
            let wet = smoothstep(0.6, 0.85, vnoise(vec2<f32>(uv.x * 1.5, uv.y * 0.3)));
            c *= 1.0 - 0.25 * wet;
            let m = moss_amount(world, vec3<f32>(0.0, 1.0, 0.0), 0.0) * 0.4;
            s.color = mix(c, moss_color(world) * 0.9, m);
            s.h = fy * 0.04 + straw * 0.008 + fbm(uv * 6.0) * 0.01;
        }
        case 11u: { // slate shingles: overlapping rows, chipped corners, lichen and moss
            var t = uv / vec2<f32>(0.3, 0.2);
            t.x += floor(t.y) * 0.5;
            let f = fract(t);
            let id = hash2(floor(t));
            var c = base * (0.78 + 0.32 * id) * mix(0.5, 1.0, smoothstep(0.0, 0.25, f.y));
            let side = 1.0 - aa_step(0.0, 0.04, min(f.x, 1.0 - f.x), px / 0.3);
            c *= 1.0 - 0.4 * side;
            let chip = step(0.8, hash2(floor(t) + 3.0)) * step(0.85, f.y) * step(0.7, f.x);
            let lichen = smoothstep(0.7, 0.78, vnoise(uv * 3.0 + id * 4.0));
            c = mix(c, vec3<f32>(0.64, 0.66, 0.44), lichen * 0.5);
            let m = moss_amount(world, vec3<f32>(0.0, 1.0, 0.0), 0.0) * 0.25;
            s.color = mix(c, moss_color(world), m);
            s.spec = 0.2 * (1.0 - m);
            s.h = f.y * 0.012 - side * 0.004 - chip * 0.012;
        }
        case 12u: { // cloth: weave, folds, a little grime
            let wv = sin(uv.x * 260.0) * sin(uv.y * 260.0);
            let fold = fbm(vec2<f32>(uv.x * 1.5, uv.y * 4.0));
            s.color = base * (0.92 + 0.08 * wv) * (0.88 + 0.2 * fold) * (0.93 + 0.1 * vnoise(uv * 4.0));
            s.h = fold * 0.02 + wv * 0.0006;
        }
        case 13u: { // metal: dents, scratches, a duller patina in places
            let dents = cells(uv * 3.0);
            let scratch = crack(vec2<f32>(uv.x * 20.0, uv.y * 3.0), 0.02, px * 20.0);
            s.color = base * (0.85 + 0.2 * vnoise(uv * 6.0)) * (1.0 + 0.25 * scratch);
            s.color = mix(s.color, s.color * vec3<f32>(0.8, 0.85, 0.82), smoothstep(0.6, 0.8, fbm(uv * 1.5)));
            s.spec = 0.9;
            s.h = smoothstep(0.0, 0.3, dents.x) * 0.002 - scratch * 0.0008;
        }
        case 14u: { // glass: reflects the sky, glows warm at night as if lit inside
            let v = normalize(-(world - g.camera.xyz));
            let fres = 0.08 + 0.92 * pow(1.0 - abs(dot(n, v)), 4.0);
            s.color = mix(base * 0.35, sky_color(reflect(-v, n)), fres);
            s.spec = 1.0;
            let night = smoothstep(0.15, -0.1, g.sun_dir.y);
            s.glow = vec3<f32>(1.0, 0.66, 0.3) * night * (0.55 + 0.35 * hash2(floor(world.xz * 0.5)));
        }
        case 15u: { // bark: deep furrows running up the trunk, ridges, birch gets dark marks
            // Face coordinates, not the mesh origin: trees merged into terrain meshes share one origin.
            let furrow = fbm(vec2<f32>(uv.x * 5.0, uv.y * 0.6));
            let ridges = abs(sin(uv.x * 18.0 + fbm(vec2<f32>(uv.x * 2.0, uv.y * 0.4)) * 4.0));
            var c = base * (0.62 + 0.5 * furrow) * (0.8 + 0.25 * ridges * near);
            if (luma(base) > 0.55 && vnoise(vec2<f32>(uv.x * 3.0, uv.y * 9.0)) > 0.72) {
                c = vec3<f32>(0.12, 0.11, 0.1);
            }
            s.color = c;
            s.h = ridges * 0.02 * near + furrow * 0.02;
        }
        case 16u: { // leaves: clumps of lighter and darker leaves, sunlit tips
            let p = local.xz * 2.5 + local.y * 1.7;
            let clump = vnoise(p);
            let leaf = vnoise(p * 4.0 + 1.3);
            s.color = base * (0.72 + 0.4 * clump) * (0.85 + 0.25 * leaf) * mix(vec3<f32>(1.0), vec3<f32>(1.12, 1.1, 0.8), smoothstep(0.7, 0.9, leaf) * 0.6);
            s.h = clump * 0.12 + leaf * 0.04;
        }
        case 17u: { // moss on the ground
            s.color = base * (0.72 + 0.45 * fbm(world.xz * 1.6)) * (0.9 + 0.15 * vnoise(world.xz * 12.0));
            s.h = fbm(world.xz * 1.6) * 0.04 + vnoise(world.xz * 12.0) * 0.008;
        }
        case 18u: { // plaster: uneven, cracked, stained by rain, fallen away in patches to show the bricks behind
            let fall = smoothstep(0.75, 0.78, fbm(uv * 1.3 + 3.0) + smoothstep(0.8, 0.0, local.y) * 0.1);
            var c = base * (0.92 + 0.09 * fbm(uv * 1.5)) * (0.95 + 0.05 * vnoise(uv * 30.0));
            let cr = crack(uv * 1.8, 0.018, px * 1.8) * smoothstep(0.45, 0.6, vnoise(uv * 0.7 + 8.0));
            c *= 1.0 - 0.4 * cr;
            var hh = fbm(uv * 2.0) * 0.006 - cr * 0.004;
            if (fall > 0.0) {
                let b = bond(uv, vec2<f32>(0.26, 0.085));
                let brick = vec3<f32>(0.6, 0.32, 0.23) * (0.75 + 0.4 * b.y);
                let brick_face = aa_step(0.004, 0.012, b.x, px);
                let under = mix(vec3<f32>(0.5, 0.46, 0.4), brick, brick_face);
                c = mix(c, under, fall);
                hh = mix(hh, -0.012 + brick_face * 0.006, fall);
                c *= mix(1.0, 0.75, (1.0 - smoothstep(0.75, 0.82, fbm(uv * 1.3 + 3.0))) * fall);
            }
            s.color = weather(c, world, local, n);
            s.h = hh;
        }
        case 20u: { // dwarven stonework: inlaid tiles on floors, big ashlar with carved chevron bands on walls
            if (abs(ln.y) > 0.7) {
                let t = world.xz / 1.6;
                let f = fract(t);
                let id = floor(t);
                let joint = min(min(f.x, 1.0 - f.x), min(f.y, 1.0 - f.y));
                var col = base * (0.86 + 0.18 * hash2(id)) * (0.92 + 0.1 * vnoise(world.xz * 3.0));
                col *= mix(0.93, 1.07, step(0.5, fract((id.x + id.y) * 0.5)));
                let d = abs(f.x - 0.5) + abs(f.y - 0.5);
                col = mix(col, col * 1.22, 1.0 - aa_step(0.0, 0.03, abs(d - 0.3), px / 1.6));
                let wear = crack(world.xz * 1.2, 0.02, px * 1.2) * 0.6;
                let tile = aa_step(0.0, 0.03, joint, px / 1.6);
                s.color = mix(col * 0.45, col, tile) * (1.0 - 0.25 * wear);
                s.h = tile * 0.01 - wear * 0.003;
            } else {
                var b = uv / vec2<f32>(1.5, 0.75);
                let row = floor(b.y);
                b.x += row * 0.5;
                let f = fract(b);
                let id = floor(b);
                var col = base * (0.84 + 0.2 * hash2(id)) * (0.92 + 0.1 * vnoise(uv * 4.0));
                var groove = 0.0;
                if (fract(row / 4.0) > 0.7) {
                    let zig = abs(fract(uv.x / 0.75) - 0.5) * 2.0;
                    groove = 1.0 - aa_step(0.0, 0.06, abs(f.y - (0.2 + 0.6 * zig)), px / 0.75);
                    col *= 1.0 - 0.38 * groove;
                }
                let joint = min(min(f.x, 1.0 - f.x) * 2.0, min(f.y, 1.0 - f.y));
                let chips = crack(uv * 2.0 + id, 0.02, px * 2.0);
                let block = aa_step(0.0, 0.035, joint, px / 0.75);
                s.color = mix(col * 0.5, col, block) * (1.0 - 0.3 * chips);
                s.h = block * 0.02 - groove * 0.01 - chips * 0.004;
            }
        }
        case 21u: { // lava: a dark crust broken by glowing cracks, creeping along; falls run downwards
            let t = g.params.x;
            var p = world.xz * 0.6 + vec2<f32>(t * 0.05, t * 0.03);
            if (abs(n.y) < 0.5) {
                p = vec2<f32>((world.x + world.z) * 0.8, world.y * 0.5 + t * 0.9);
            }
            let crust = fbm(p * 1.3 + vec2<f32>(fbm(p * 0.7 - t * 0.04)) * 1.5);
            let hot = smoothstep(0.35, 0.7, crust);
            let glow = mix(vec3<f32>(1.0, 0.22, 0.02), vec3<f32>(1.0, 0.75, 0.25), smoothstep(0.65, 0.95, crust));
            s.color = vec3<f32>(0.1, 0.04, 0.03);
            s.glow = glow * (0.35 + 1.7 * hot) * (0.88 + 0.12 * sin(t * 2.0 + crust * 6.0));
            s.h = (1.0 - hot) * 0.05;
        }
        case 22u: { // marble: faint mottling, thin grey veins, a soft polish, the odd chip
            let q = uv * 0.9;
            let v = abs(sin(q.x * 2.3 + q.y * 1.1 + fbm(q * 1.4) * 6.0));
            let vein = 1.0 - aa_step(0.0, 0.05, v, px * 2.7);
            let chip = step(0.86, vnoise(uv * 6.0)) * 0.5;
            s.color = base * (0.95 + 0.06 * fbm(q * 3.0)) * (1.0 - 0.22 * vein) * (1.0 - 0.08 * chip);
            s.spec = 0.25;
            s.h = -vein * 0.0008 - chip * 0.003;
        }
        case 23u: { // hide: skins of different tones sewn together, raised seams, wrinkles
            let c = cells(uv * 0.8);
            let wr = fbm(uv * 3.5 + c.y * 9.0);
            s.color = base * (0.82 + 0.3 * c.y) * (0.86 + 0.22 * wr);
            let seam = 1.0 - aa_step(0.02, 0.07, c.x, px * 0.8);
            let stitch = step(0.5, fract((uv.x + uv.y) * 10.0));
            s.color *= 1.0 - seam * (0.3 + 0.3 * stitch);
            s.spec = 0.06;
            s.h = wr * 0.012 + seam * 0.004;
        }
        case 24u: { // logs: rough bark furrowed along the log, paler where it is worn, knots
            let furrow = fbm(vec2<f32>(uv.x * 7.0, uv.y * 0.7));
            let knot = step(0.9, hash2(floor(vec2<f32>(uv.x * 3.0, uv.y * 1.2)))) * (1.0 - smoothstep(0.1, 0.3, length(fract(vec2<f32>(uv.x * 3.0, uv.y * 1.2)) - 0.5)));
            s.color = base * (0.58 + 0.55 * furrow) * (0.92 + 0.12 * vnoise(uv * 2.0)) * (1.0 - 0.4 * knot);
            s.h = furrow * 0.025 + knot * 0.01;
        }
        case 25u: { // rusty tin: dull metal eaten by orange rust in patches and streaks, flaking
            let r = smoothstep(0.4, 0.7, fbm(uv * 2.5) + 0.25 * fbm(vec2<f32>(uv.x * 8.0, uv.y * 1.5)));
            s.color = mix(base * (0.85 + 0.2 * vnoise(uv * 6.0)), vec3<f32>(0.42, 0.2, 0.09) * (0.8 + 0.4 * vnoise(uv * 20.0)), r);
            s.spec = 0.5 * (1.0 - r);
            s.h = r * 0.002 + vnoise(uv * 20.0) * r * 0.002;
        }
        case 19u: { // cobblestones: rounded setts of varied tone with dark, dirty joints, moss between them
            var p = uv;
            if (abs(n.y) > 0.7) {
                p = world.xz;
            }
            p *= 6.0;
            let c = cells(p);
            let rounded = smoothstep(0.0, 0.22, c.x);
            let tone = (0.7 + 0.44 * c.y) * vec3<f32>(1.0, 0.97 + 0.06 * hash2(floor(p) + 3.0), 0.94 + 0.08 * c.y);
            var col = base * tone * (0.86 + 0.14 * rounded) * (0.9 + 0.14 * vnoise(p * 5.0));
            col = mix(base * vec3<f32>(0.34, 0.31, 0.27), col, aa_step(0.02, 0.08, c.x, px * 6.0));
            let between = (1.0 - smoothstep(0.02, 0.1, c.x)) * smoothstep(0.55, 0.7, vnoise(p * 0.3));
            s.color = mix(col, moss_color(world), between * 0.7);
            s.spec = 0.06 * rounded;
            s.h = rounded * 0.025 + c.y * 0.008;
        }
        default: {}
    }
    return s;
}

fn overlays(s_in: Surf, flags: u32, world: vec3<f32>, n: vec3<f32>) -> Surf {
    var s = s_in;
    if ((flags & 1u) == 1u) {
        let amount = smoothstep(0.15, 0.6, n.y) * smoothstep(0.25, 0.5, fbm(world.xz * 0.9 + world.y * 0.7));
        let moss = vec3<f32>(0.24, 0.36, 0.11) * (0.75 + 0.5 * vnoise(world.xz * 5.0 + world.y));
        s.color = mix(s.color, moss, amount);
        s.spec *= 1.0 - amount;
        s.h += amount * 0.01;
    }
    if ((flags & 2u) == 2u) {
        let amount = smoothstep(0.3, 0.6, n.y + (fbm(world.xz * 1.3) - 0.5) * 0.4);
        s.color = mix(s.color, vec3<f32>(0.92, 0.94, 0.98), amount);
        s.spec = mix(s.spec, 0.25, amount);
        s.h = mix(s.h, fbm(world.xz * 2.0) * 0.02, amount);
    }
    return s;
}

/// Screen derivatives of the world and model positions, taken up front where control flow is still uniform.
struct Grads {
    wx: vec3<f32>,
    wy: vec3<f32>,
    lx: vec3<f32>,
    ly: vec3<f32>,
};

fn is_ground(mat: u32) -> bool {
    return mat <= 6u || mat == 17u || mat == 19u || mat == 26u;
}

/// One texture lookup, `uv` in repeats. The pixel art style reads a coarse mip without filtering, so texels show as
/// square pixels.
fn tex_at(layer: i32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, tile: f32) -> vec3<f32> {
    if (g.params.w > 1.5) {
        let natural = log2(max(max(length(dx), length(dy)) * TEX_SIZE, 1.0));
        let coarse = clamp(round(log2(TEX_SIZE / (PIXELS_PER_M * tile))), 0.0, 10.0);
        return textureSampleLevel(mat_tex, pixel_sampler, uv, layer, max(coarse, ceil(natural))).rgb;
    }
    return textureSampleGrad(mat_tex, mat_sampler, uv, layer, dx, dy).rgb;
}

fn hex_corner(layer: i32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, tile: f32, v: vec2<f32>, turn: bool) -> vec3<f32> {
    let shift = vec2<f32>(hash2(v + 0.37), hash2(v + 9.13));
    var r = mat2x2<f32>(1.0, 0.0, 0.0, 1.0);
    if (turn) {
        let a = hash2(v + 4.71) * 6.2831853;
        r = mat2x2<f32>(cos(a), sin(a), -sin(a), cos(a));
    }
    return tex_at(layer, r * uv + shift, r * dx, r * dy, tile);
}

/// Hex tiling: the plane split into hexagons a little under a repeat across, each with its own shift (and turn) of
/// the texture, blended at their edges, so the repeat never lines up into a grid.
fn hex_tex(layer: i32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, tile: f32, turn: bool) -> vec3<f32> {
    let p = uv * 1.6;
    let sk = vec2<f32>(p.x - 0.57735027 * p.y, 1.15470054 * p.y);
    let b = floor(sk);
    let f = fract(sk);
    let z = 1.0 - f.x - f.y;
    var w: vec3<f32>;
    var v1: vec2<f32>;
    var v2: vec2<f32>;
    var v3: vec2<f32>;
    if (z > 0.0) {
        w = vec3<f32>(z, f.y, f.x);
        v1 = b;
        v2 = b + vec2<f32>(0.0, 1.0);
        v3 = b + vec2<f32>(1.0, 0.0);
    } else {
        w = vec3<f32>(-z, 1.0 - f.y, 1.0 - f.x);
        v1 = b + vec2<f32>(1.0, 1.0);
        v2 = b + vec2<f32>(1.0, 0.0);
        v3 = b + vec2<f32>(0.0, 1.0);
    }
    w = pow(w, vec3<f32>(6.0));
    w /= w.x + w.y + w.z;
    var c = vec3<f32>(0.0);
    if (w.x > 0.01) {
        c += hex_corner(layer, uv, dx, dy, tile, v1, turn) * w.x;
    }
    if (w.y > 0.01) {
        c += hex_corner(layer, uv, dx, dy, tile, v2, turn) * w.y;
    }
    if (w.z > 0.01) {
        c += hex_corner(layer, uv, dx, dy, tile, v3, turn) * w.z;
    }
    return c / max(w.x * f32(w.x > 0.01) + w.y * f32(w.y > 0.01) + w.z * f32(w.z > 0.01), 1e-4);
}

/// One layer over a plane: `uv` in meters with its screen derivatives.
fn plane_tex(layer: i32, lay: u32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, far: bool) -> vec3<f32> {
    let tile = tex_table.layer[layer].w;
    if (lay >= 2u || far) {
        return tex_at(layer, uv / tile, dx / tile, dy / tile, tile);
    }
    return hex_tex(layer, uv / tile, dx / tile, dy / tile, tile, lay == 0u);
}

/// One layer over a surface. `how`: 0 the ground from above (world), 1 world blended from three sides (cliffs),
/// 2 model space blended from three sides (roofs), 3 model space along the face (walls, furniture, bodies).
fn layer_tex(layer: i32, lay: u32, how: u32, world: vec3<f32>, local: vec3<f32>, n: vec3<f32>, ln: vec3<f32>, d: Grads, far: bool) -> vec3<f32> {
    let down = vec2<f32>(1.0, -1.0);
    if (how == 0u) {
        return plane_tex(layer, lay, world.xz, d.wx.xz, d.wy.xz, far);
    }
    if (how == 1u || how == 2u) {
        var p = world;
        var px = d.wx;
        var py = d.wy;
        var nn = n;
        if (how == 2u) {
            p = local;
            px = d.lx;
            py = d.ly;
            nn = ln;
        }
        var w = pow(abs(nn), vec3<f32>(4.0));
        w /= w.x + w.y + w.z;
        var c = vec3<f32>(0.0);
        if (w.x > 0.02) {
            c += plane_tex(layer, lay, p.zy * down, px.zy * down, py.zy * down, far) * w.x;
        }
        if (w.y > 0.02) {
            c += plane_tex(layer, lay, p.xz, px.xz, py.xz, far) * w.y;
        }
        if (w.z > 0.02) {
            c += plane_tex(layer, lay, p.xy * down, px.xy * down, py.xy * down, far) * w.z;
        }
        return c / max(w.x * f32(w.x > 0.02) + w.y * f32(w.y > 0.02) + w.z * f32(w.z > 0.02), 1e-4);
    }
    var flip = vec2<f32>(1.0, 1.0);
    if (abs(ln.y) <= 0.7) {
        flip.y = -1.0;
    }
    return plane_tex(layer, lay, planar(local, ln) * flip, planar(d.lx, ln) * flip, planar(d.ly, ln) * flip, far);
}

/// A material drawn from its photos. Ground and other natural surfaces take patches of each of their photos,
/// meeting along the photos' own bumps rather than a soft fade; built things take one photo per object. The photos'
/// light and dark is laid over the game's color for the surface, keeping as much of their own hue as the material
/// asks for, with a broad wash of lighter and darker over it all so no two stretches look alike.
fn photo(mat_in: u32, base: vec3<f32>, world: vec3<f32>, local: vec3<f32>, n: vec3<f32>, ln: vec3<f32>, d: Grads, seed: f32, dist: f32) -> Surf {
    var mat = mat_in;
    if (mat == 26u) {
        mat = 1u;
    }
    let entry = tex_table.mat[mat];
    let first = i32(entry.x);
    let count = i32(entry.y);
    let lay = u32(entry.z + 0.5);
    var hue = entry.w;
    if (mat_in == 26u) {
        hue = 0.0;
    }
    var how = 3u;
    if (is_ground(mat)) {
        how = select(0u, 1u, mat == 6u && abs(n.y) < 0.85);
    } else if (mat == 10u || mat == 11u) {
        how = 2u;
    }
    let far = dist > 110.0;

    var i0 = 0;
    var i1 = 0;
    var t = 0.0;
    if (lay >= 2u) {
        var span = count;
        var start = 0;
        if (lay == 3u && count >= 2) {
            span = count / 2;
            if (base.r > base.b * 1.35 && base.r > base.g * 1.15) {
                start = span;
            }
        }
        i0 = start + min(i32(fract(seed * 7.31 + f32(mat) * 0.137) * f32(span)), span - 1);
        i1 = i0;
    } else if (count > 1) {
        var q = world.xz;
        if (abs(n.y) < 0.7 && how != 0u) {
            q = vec2<f32>(world.x + world.z, world.y);
        }
        q = q / 11.0 + vec2<f32>(f32(mat) * 17.3, f32(mat) * 5.1);
        q += (vec2<f32>(vnoise(q * 0.7 + 3.1), vnoise(q * 0.7 + 8.4)) - 0.5) * 1.6;
        let x = clamp((fbm(q) - 0.3) / 0.4, 0.0, 0.9999) * f32(count);
        i0 = i32(floor(x));
        i1 = min(i0 + 1, count - 1);
        t = smoothstep(0.78, 1.0, fract(x)) * f32(i1 != i0);
    }
    let l0 = first + i0;
    let l1 = first + i1;
    var c = layer_tex(l0, lay, how, world, local, n, ln, d, far);
    var m = tex_table.layer[l0].xyz;
    var tile = tex_table.layer[l0].w;
    if (t > 0.001) {
        let c1 = layer_tex(l1, lay, how, world, local, n, ln, d, far);
        let m1 = tex_table.layer[l1].xyz;
        // Height blend: the taller of the two (by its brightness against its average) wins near the seam.
        let a = (1.0 - t) + (luma(c) / max(luma(m), 0.01)) * 0.5;
        let b = t + (luma(c1) / max(luma(m1), 0.01)) * 0.5;
        let top = max(a, b) - 0.18;
        let wa = max(a - top, 0.0);
        let wb = max(b - top, 0.0);
        let k = wb / max(wa + wb, 1e-4);
        c = mix(c, c1, k);
        m = mix(m, m1, k);
        tile = mix(tile, tex_table.layer[l1].w, k);
    }
    m = max(m, vec3<f32>(0.01));
    var rel = c / m;
    if (mat == 28u) {
        // The fur photo is a shag rug, much starker than a pelt.
        rel = mix(vec3<f32>(1.0), rel, 0.5);
    }
    var s: Surf;
    s.color = mix(rel * base, c * (luma(base) / luma(m)), hue);
    // Broad, slow changes in tone: damp and dry ground, sun-bleached and grimy walls.
    var wash = world.xz;
    if (abs(n.y) < 0.7) {
        wash = vec2<f32>(world.x + world.z, world.y * 1.7);
    }
    let broad = fbm(wash / 37.0 + vec2<f32>(seed * 9.0)) - 0.5;
    let mid = vnoise(wash / 6.0 + vec2<f32>(f32(mat) * 3.3)) - 0.5;
    s.color *= 1.0 + broad * 0.32 + mid * 0.1 + (seed - 0.5) * 0.1 * f32(lay >= 2u);
    s.spec = 0.0;
    if (mat == 4u) {
        s.spec = 0.25;
    } else if (mat == 5u) {
        s.spec = 0.35;
    } else if (mat == 13u) {
        s.spec = 0.45;
    } else if (mat == 22u || mat == 30u) {
        s.spec = 0.15;
    }
    s.glow = vec3<f32>(0.0);
    s.h = (luma(c) / luma(m) - 1.0) * 0.012 * min(tile, 3.0);
    return s;
}

fn snap(p: vec3<f32>) -> vec3<f32> {
    return (floor(p * PIXELS_PER_M) + 0.5) / PIXELS_PER_M;
}

/// A surface in the chosen style: painted by `surface`, from a photo texture, or as pixel art.
fn shade(mat: u32, base: vec3<f32>, world: vec3<f32>, local: vec3<f32>, n: vec3<f32>, ln: vec3<f32>, far: f32, px: f32, d: Grads, seed: f32, dist: f32) -> Surf {
    let style = g.params.w;
    let slot = select(mat, 1u, mat == 26u);
    if (style > 0.5 && slot < 32u && tex_table.mat[slot].x >= 0.0) {
        return photo(mat, base, world, local, n, ln, d, seed, dist);
    }
    if (style > 1.5) {
        return surface(mat, base, snap(world), snap(local), n, ln, far, max(px, 1.0 / PIXELS_PER_M));
    }
    return surface(mat, base, world, local, n, ln, far, px);
}

/// The photo style's grade: less saturated, as daylight looks next to photographed surfaces.
fn grade(c: vec3<f32>) -> vec3<f32> {
    if (g.params.w < 0.5 || g.params.w > 1.5) {
        return c;
    }
    return mix(vec3<f32>(luma(c)), c, 0.75);
}

/// Fewer shades per channel, for the pixel art style.
fn posterize(c: vec3<f32>) -> vec3<f32> {
    if (g.params.w < 1.5) {
        return c;
    }
    return pow(round(pow(c, vec3<f32>(1.0 / 2.2)) * 18.0) / 18.0, vec3<f32>(2.2));
}

/// Tilts a face's normal by the slope of a height field over it, from screen space derivatives (the surface
/// gradient method), so carved and raised detail catches the light. Must run in uniform control flow.
fn bump(n: vec3<f32>, p: vec3<f32>, h: f32) -> vec3<f32> {
    let dpx = dpdx(p);
    let dpy = dpdy(p);
    let dhx = dpdx(h);
    let dhy = dpdy(h);
    let r1 = cross(dpy, n);
    let r2 = cross(n, dpx);
    let det = dot(dpx, r1);
    let grad = sign(det) * (dhx * r1 + dhy * r2);
    let b = abs(det) * n - grad;
    return select(n, normalize(b), dot(b, b) > 1e-12);
}

struct Mark {
    cover: f32,
    material: u32,
    color: vec3<f32>,
};

fn lin(r: f32, g: f32, b: f32) -> vec3<f32> {
    return pow(vec3<f32>(r, g, b) / 255.0, vec3<f32>(2.2));
}

/// How much of a ground mark (road, path, plaza, yard) covers this point, and what it is made of. `f` is the
/// mark's frame interpolated from the terrain's vertices (see worldgen::marks), `aa` its change per pixel.
fn ground_mark(f: vec4<f32>, world: vec3<f32>, aa: f32) -> Mark {
    var o: Mark;
    o.cover = 0.0;
    o.material = 0u;
    o.color = vec3<f32>(0.0);
    let kind = floor(f.w / 16.0 + 0.001);
    if (kind < 0.5) {
        return o;
    }
    let hw = f.w - kind * 16.0;
    var d: f32;
    if (f.z < 0.0) {
        d = f.x;
    } else {
        // Square ends that reach a half width past each end, so the pieces of a bending road overlap.
        d = max(abs(f.x) - hw, max(-f.y, f.y - f.z) - hw);
    }
    let k = u32(kind);
    var rough = 0.0;
    switch k {
        case 1u: { o.color = lin(138.0, 130.0, 118.0); o.material = 19u; rough = 0.06; }
        case 2u: { o.color = lin(138.0, 115.0, 80.0); o.material = 2u; rough = 0.5; }
        case 3u: { o.color = lin(110.0, 90.0, 68.0); o.material = 2u; rough = 0.7; }
        case 4u: { o.color = lin(207.0, 201.0, 186.0); o.material = 19u; rough = 0.04; }
        case 5u: { o.color = lin(74.0, 66.0, 50.0); o.material = 2u; rough = 0.6; }
        case 7u: { o.color = lin(104.0, 82.0, 56.0); o.material = 2u; rough = 0.9; }
        default: { o.color = lin(140.0, 118.0, 84.0); o.material = 2u; rough = 0.22; }
    }
    let edge = (vnoise(world.xz * 1.1) - 0.5) * rough + (vnoise(world.xz * 3.7) - 0.5) * rough * 0.45;
    let w = max(aa, 0.025);
    o.cover = 1.0 - smoothstep(-w, w, d + edge);
    if (k == 2u && f.z >= 0.0) {
        // Dirt roads: two worn wheel ruts and a grassy hump between them.
        let x = abs(f.x) / max(hw, 0.1);
        let rut = 1.0 - smoothstep(0.07, 0.15, abs(x - 0.45));
        o.color *= 1.0 - 0.2 * rut;
        let hump = (1.0 - smoothstep(0.1, 0.2, x)) * (0.5 + 0.5 * vnoise(world.xz * 2.3));
        o.color = mix(o.color, lin(96.0, 112.0, 62.0), hump * 0.45);
    }
    if ((k == 1u || k == 4u) && f.z >= 0.0) {
        // Paved streets: a border of darker setts along each side.
        let border = smoothstep(-0.45, -0.3, d) * (1.0 - smoothstep(-0.05, 0.0, d));
        o.color *= 1.0 - 0.22 * border;
    }
    if (k == 5u) {
        o.color *= 0.9 + 0.2 * vnoise(world.xz * 0.7);
    }
    if (k == 7u && f.z >= 0.0) {
        // Ploughed rows along the field, a crop on each ridge: ripe wheat, young green, barley or a fallow
        // field of bare earth, by field (from a slow noise over the land).
        let row = abs(fract(f.x / 1.3) - 0.5) * 2.0;
        let ridge = 1.0 - smoothstep(0.35, 0.75, row);
        let pick = vnoise(world.xz * 0.004 + vec2<f32>(3.1, 7.7));
        var crop = lin(196.0, 160.0, 76.0);
        if (pick < 0.3) {
            crop = lin(108.0, 136.0, 52.0);
        } else if (pick < 0.45) {
            crop = lin(170.0, 150.0, 96.0);
        } else if (pick > 0.85) {
            crop = lin(112.0, 88.0, 60.0);
        }
        let speck = 0.85 + 0.3 * vnoise(world.xz * vec2<f32>(5.3, 4.1));
        // Rows narrower than a few pixels blur into their average, so far fields do not shimmer.
        let detail = 1.0 - smoothstep(0.12, 0.4, aa);
        let rows = mix(0.55, ridge, detail);
        o.color = mix(o.color * mix(0.92, 0.85 + 0.15 * row, detail), crop * mix(1.0, speck, detail), rows * 0.9);
        // Furrows fade into the soil toward the field's edge, so it ends in a headland.
        let edge = smoothstep(-1.6, -0.2, d);
        o.color = mix(o.color, lin(110.0, 90.0, 62.0), edge * 0.6);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let flat_n = normalize(i.normal);
    let world = i.rel + g.camera.xyz;
    let m = u32(i.material + 0.5);
    let dist = length(i.rel);
    // Derivatives must be taken before any branching.
    let aa1 = fwidth(i.mark.x) + fwidth(i.mark.y);
    let px = max(length(fwidth(world)), 1e-4);
    let aa2 = fwidth(i.mark2.x) + fwidth(i.mark2.y);
    let duvx = dpdx(i.uv.xy);
    let duvy = dpdy(i.uv.xy);
    var d: Grads;
    d.wx = dpdx(world);
    d.wy = dpdy(world);
    d.lx = dpdx(i.local);
    d.ly = dpdy(i.local);
    var surf: Surf;
    if (i.uv.z > 0.5) {
        // An image texture (faces, eyes, hair): its alpha cuts out hair strands and lashes.
        let layer = i32(i.uv.z - 0.5);
        var t: vec4<f32>;
        if (g.params.w > 1.5) {
            t = textureSampleLevel(mat_tex, pixel_sampler, i.uv.xy, layer, 3.0);
        } else {
            t = textureSampleGrad(mat_tex, mat_sampler, i.uv.xy, layer, duvx, duvy);
        }
        if (t.a < 0.5) {
            discard;
        }
        surf.color = t.rgb * i.color;
        let tm = m & 31u;
        surf.spec = select(select(0.0, 0.12, tm == 31u), 0.5, tm == 13u);
        surf.glow = vec3<f32>(0.0);
        surf.h = (luma(t.rgb) - 0.4) * 0.0015;
    } else {
        surf = shade(m & 31u, i.color, world, i.local, flat_n, normalize(i.lnormal), smoothstep(12.0, 60.0, dist), px, d, i.seed, dist);
    }
    surf = overlays(surf, m >> 5u, world, flat_n);
    // Roads, paths, plazas and yards painted onto the ground: the two nearest, the stronger one on top.
    var mk = ground_mark(i.mark, world, aa1);
    let mk2 = ground_mark(i.mark2, world, aa2);
    if (mk2.cover > mk.cover) {
        mk = mk2;
    }
    if (mk.cover > 0.001) {
        let ms = shade(mk.material, mk.color, world, i.local, flat_n, normalize(i.lnormal), smoothstep(12.0, 60.0, dist), px, d, i.seed, dist);
        surf.color = mix(surf.color, ms.color, mk.cover);
        surf.spec = mix(surf.spec, ms.spec, mk.cover);
        surf.h = mix(surf.h, ms.h, mk.cover);
    }
    surf.color = posterize(surf.color);
    // Relief fades out with distance, where it would only shimmer.
    let relief = surf.h * (1.0 - smoothstep(30.0, 75.0, dist));
    let n = bump(flat_n, i.rel, relief);
    // Cavities are a little darker: a cheap hint of occlusion.
    surf.color *= 1.0 - clamp(-relief * 6.0, 0.0, 0.25);
    let indoor = i.light < 0.5;
    var sun = 0.0;
    if (i.light > -0.1) {
        sun = max(dot(n, g.sun_dir.xyz), 0.0) * sun_visibility(i.rel, flat_n);
    }
    let hemi = mix(mix(g.ground.rgb, g.horizon.rgb, smoothstep(-1.0, 0.0, n.y)), g.zenith.rgb, smoothstep(0.0, 1.0, n.y));
    // Sky light in the shade, toned halfway to grey: at full saturation it paints the shaded tops of ledges and
    // stones bright blue, which reads as dark blue streaks from a distance.
    let soft_hemi = mix(vec3<f32>(luma(hemi)), hemi, 0.5);
    let ambient = soft_hemi * g.fog.y * mix(0.3, 1.0, i.light);
    var c = surf.color * (g.sun_color.rgb * sun + ambient + point_lights(i.rel, n, indoor));
    if (surf.spec > 0.0) {
        let v = normalize(-i.rel);
        let h = normalize(g.sun_dir.xyz + v);
        c += g.sun_color.rgb * pow(max(dot(n, h), 0.0), 60.0) * surf.spec * sun;
    }
    c += surf.glow;
    c = apply_fog(c, i.rel);
    // Glowing parts (flames, lantern glass) skip all of the above.
    if (i.light > 1.5) {
        var bright = 1.4;
        if (u32(i.material + 0.5) % 32u == 27u) {
            let t = g.params.x;
            let ph = i.mark.y * 40.0;
            bright *= 0.82 + 0.14 * sin(t * 15.0 + ph) + 0.1 * sin(t * 23.0 + ph * 1.7) + 0.12 * i.mark.x;
        }
        c = apply_fog(i.color * bright, i.rel);
    }
    return vec4<f32>(grade(c), 1.0);
}

/// Water. Vertex color carries the flow direction (red and green, 0.5 is still) and closeness to the shore (blue).
@fragment
fn fs_water(i: VsOut) -> @location(0) vec4<f32> {
    let world = i.rel + g.camera.xyz;
    let t = g.params.x;
    let flow = (i.color.xy - vec2<f32>(0.5)) * 2.0;
    let shore = i.color.z;
    let p = world.xz;
    // Small waves: a sum of sine waves in several directions, carried along by the current. Smooth everywhere,
    // so no grid shows at glancing angles.
    let q = p - flow * t * 1.4;
    var dx = 0.0;
    var dz = 0.0;
    for (var k = 0; k < 6; k++) {
        let fk = f32(k);
        let a = fk * 2.39996 + 0.7;
        let d = vec2<f32>(cos(a), sin(a));
        let freq = 0.9 + fk * 0.55;
        let amp = 0.05 / (1.0 + fk * 0.6);
        let phase = dot(q, d) * freq + t * (1.2 + fk * 0.35);
        let c = cos(phase) * amp * freq;
        dx += d.x * c;
        dz += d.y * c;
    }
    // Calmer further away so distant water does not shimmer.
    let calm = clamp(1.0 - length(i.rel) / 150.0, 0.15, 1.0);
    let n = normalize(vec3<f32>(-dx * calm, 1.0, -dz * calm));
    let v = normalize(-i.rel);
    let ndv = abs(dot(n, v));
    let fresnel = 0.03 + 0.97 * pow(1.0 - ndv, 5.0);
    let refl = sky_color(reflect(-v, n));
    let deep = vec3<f32>(0.04, 0.17, 0.23);
    let shallow = vec3<f32>(0.14, 0.4, 0.42);
    let body = mix(deep, shallow, shore);
    let lit = body * (g.sun_color.rgb * max(g.sun_dir.y, 0.0) * 0.6 + g.zenith.rgb * g.fog.y);
    let hv = normalize(g.sun_dir.xyz + v);
    let spec = pow(max(dot(n, hv), 0.0), 220.0) * g.sun_color.rgb * 2.0;
    var c = mix(lit, refl, fresnel) + spec;
    // Foam along the shore and where the current is quick.
    let speed = length(flow);
    let foam_n = vnoise(q * 3.0);
    let foam = smoothstep(0.62, 0.9, shore + (foam_n - 0.5) * 0.5) + smoothstep(0.75, 0.95, foam_n) * smoothstep(0.4, 0.9, speed) * 0.6;
    c = mix(c, vec3<f32>(0.9, 0.94, 0.95) * (g.sun_color.rgb * 0.6 + g.zenith.rgb * g.fog.y * 1.5), clamp(foam, 0.0, 1.0) * 0.85);
    c = apply_fog(c, i.rel);
    let alpha = mix(mix(0.78, 0.55, shore), 1.0, fresnel);
    return vec4<f32>(grade(c), alpha);
}

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) id: u32) -> SkyOut {
    let uv = vec2<f32>(f32((id << 1u) & 2u), f32(id & 2u));
    let p = uv * 2.0 - 1.0;
    var o: SkyOut;
    o.clip = vec4<f32>(p, 0.0, 1.0);
    o.ndc = p;
    return o;
}

/// Turns a direction about the sky's pole (tilted 35 degrees from straight up), as the stars wheel through the night.
fn star_frame(dir: vec3<f32>, turn: f32) -> vec3<f32> {
    let ct = 0.819;
    let st = 0.574;
    let d = vec3<f32>(dir.x, dir.y * ct + dir.z * st, -dir.y * st + dir.z * ct);
    let c = cos(turn);
    let s = sin(turn);
    return vec3<f32>(d.x * c - d.z * s, d.y, d.x * s + d.z * c);
}

/// Stars in one layer of cells on a sphere of radius `scale`: a few cells hold a star near their middle.
fn star_layer(d: vec3<f32>, scale: f32, share: f32, px: f32) -> vec3<f32> {
    let p = d * scale;
    let cell = floor(p);
    let h = hash3(cell);
    if (h > share) {
        return vec3<f32>(0.0);
    }
    let jitter = vec3<f32>(hash3(cell + 11.1), hash3(cell + 23.7), hash3(cell + 37.3)) * 0.5 + 0.25;
    let dist = length(p - (cell + jitter));
    let size = max(px * scale, 0.03);
    let core = 1.0 - smoothstep(0.0, size * 1.3, dist);
    let k = 1.0 - h / share;
    // Brightness spread like magnitudes: most faint, a few bright; colors from blue white to orange.
    let bright = pow(k, 4.0) * 2.6 + 0.2;
    let tint = mix(vec3<f32>(0.75, 0.85, 1.0), vec3<f32>(1.0, 0.82, 0.62), hash3(cell + 5.3));
    let twinkle = 0.75 + 0.25 * sin(g.params.x * (2.0 + 5.0 * hash3(cell + 2.9)) + h * 400.0);
    return tint * core * bright * twinkle;
}

/// The cloud layer along a direction: x its density (0 to 1), y how lit it is (0 to 1).
fn cloud_at(dir: vec3<f32>) -> vec2<f32> {
    let cover = g.sky.y;
    if (cover < 0.01 || dir.y < 0.0) {
        return vec2<f32>(0.0, 0.0);
    }
    // A layer 1.2 km up, seen across a curved world so it meets the horizon.
    let t = 1200.0 / (dir.y + 0.06);
    let p = (dir.xz * t + g.camera.xz * 0.15 + vec2<f32>(g.moon.w, g.sky2.x)) / 2600.0;
    let n = fbm(p) * 0.62 + fbm(p * 3.1 + 4.7) * 0.28 + vnoise(p * 11.0) * 0.1;
    // Fair weather clouds are scattered heaps; overcast is one grey sheet with lumps.
    let edge = mix(0.74, 0.2, cover);
    let soft = mix(0.06, 0.3, cover);
    var dens = smoothstep(edge - soft * 0.5, edge + soft, n);
    dens = mix(dens, 1.0, smoothstep(0.7, 1.0, cover) * 0.9);
    // Thinner toward the horizon, where the haze takes over.
    dens *= smoothstep(0.0, 0.12, dir.y);
    // Light: the edges of heaps and the sunward side are bright, the thick middles grey.
    let toward = max(dot(dir, g.sun_dir.xyz), 0.0);
    let lit = clamp(0.5 + 0.5 * (1.0 - smoothstep(edge, edge + 0.25, n)) + 0.35 * pow(toward, 6.0) - cover * 0.3, 0.0, 1.0);
    return vec2<f32>(clamp(dens, 0.0, 1.0), lit);
}

@fragment
fn fs_sky(i: SkyOut) -> @location(0) vec4<f32> {
    let p = g.inv_view_proj * vec4<f32>(i.ndc, 0.5, 1.0);
    let dir = normalize(p.xyz / p.w);
    // How wide a pixel is, in radians.
    let px = length(dpdx(dir)) + length(dpdy(dir));
    var c = sky_color(dir);
    let cloud = cloud_at(dir);
    let clear = 1.0 - cloud.x;
    let above = smoothstep(-0.02, 0.06, dir.y);
    let night = g.sky.x;
    // Stars and the milky way, wheeling about the pole, fading into the haze low down.
    if (night > 0.01) {
        let d = star_frame(dir, g.sky.w);
        var stars = star_layer(d, 140.0, 0.035, px) + star_layer(d, 320.0, 0.02, px) * 0.6;
        // The milky way: a band of faint light along a great circle, with dark lanes.
        let band = exp(-pow(d.x * 0.9 + d.z * 0.42, 2.0) * 22.0);
        let lanes = fbm(vec2<f32>(atan2(d.y, d.z) * 3.0, d.x * 6.0)) * fbm(vec2<f32>(d.y * 14.0, d.z * 14.0) + 3.0);
        let milky = band * (0.35 + 1.4 * lanes) * vec3<f32>(0.11, 0.12, 0.16);
        stars += star_layer(d, 520.0, 0.06, px) * band * 0.5;
        let low = smoothstep(0.0, 0.35, dir.y);
        c += (stars + milky) * night * low * clear * above;
    }
    // The moon: a disc with its phase, grey seas and a soft halo; hidden behind clouds.
    let md = g.moon.xyz;
    let mc = dot(dir, md);
    let moon_r = 0.026;
    if (mc > 0.99 && md.y > -0.05) {
        let right = normalize(cross(md, vec3<f32>(0.0, 1.0, 0.0)));
        let up = cross(right, md);
        let q = vec2<f32>(dot(dir, right), dot(dir, up)) / moon_r;
        let r2 = dot(q, q);
        let disc = 1.0 - smoothstep(1.0 - px / moon_r * 1.5, 1.0, sqrt(r2));
        if (disc > 0.0) {
            let n = vec3<f32>(q, sqrt(max(1.0 - r2, 0.0)));
            let ph = g.sky.z * 6.2831853;
            let light = normalize(vec3<f32>(sin(ph), 0.15, -cos(ph)));
            let lit = smoothstep(-0.05, 0.08, dot(n, light));
            let seas = 1.0 - 0.32 * smoothstep(0.45, 0.7, fbm(q * 2.2 + 1.7)) - 0.12 * vnoise(q * 9.0);
            let moon = vec3<f32>(0.96, 0.95, 0.88) * seas * (0.04 + 1.5 * lit);
            let show = clamp(night * 1.2 + 0.25, 0.0, 1.0) * mix(1.0, 0.08, cloud.x) * above;
            c = mix(c, moon, disc * show);
        }
        let halo = pow(max(mc, 0.0), 2200.0) * 0.12 + pow(max(mc, 0.0), 300.0) * 0.04;
        let full = 1.0 - abs(g.sky.z - 0.5) * 2.0;
        c += vec3<f32>(0.6, 0.66, 0.8) * halo * night * (0.3 + 0.7 * full) * (1.0 - cloud.x * 0.6) * above;
    }
    // The sun's disc, behind the clouds.
    let s = dot(dir, g.sun_dir.xyz);
    c += g.sun_color.rgb * smoothstep(0.9994, 0.9997, s) * 4.0 * (1.0 - cloud.x * 0.95);
    // The clouds over everything: white heaps lit by the sun by day, grey underneath; dark by night, pale by the moon.
    if (cloud.x > 0.0) {
        let day = clamp(length(g.sun_color.rgb) * 1.4 * (1.0 - night), 0.0, 1.0);
        let sunlit = mix(vec3<f32>(0.62, 0.64, 0.68), vec3<f32>(1.0, 0.98, 0.95), cloud.y) * (g.sun_color.rgb * 0.6 + g.horizon.rgb * 0.7);
        let grey = g.horizon.rgb * mix(0.75, 1.05, cloud.y);
        var col = mix(grey, sunlit, day * (1.0 - g.sky.y * 0.7));
        let moonlit = vec3<f32>(0.07, 0.08, 0.11) * (0.5 + 0.7 * cloud.y);
        col = mix(col, max(col, moonlit), night);
        c = mix(c, col, cloud.x);
    }
    return vec4<f32>(grade(c), 1.0);
}
