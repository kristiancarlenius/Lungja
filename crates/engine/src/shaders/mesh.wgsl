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
    light_pos: array<vec4<f32>, 16>,
    light_col: array<vec4<f32>, 16>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;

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

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let model = model_of(v);
    let world = model * vec4<f32>(v.pos, 1.0);
    var o: VsOut;
    o.clip = g.view_proj * world;
    o.rel = world.xyz;
    o.normal = (model * vec4<f32>(v.normal, 0.0)).xyz;
    o.color = v.color * v.tint.rgb;
    o.light = light_of(v.light, v.m0.w);
    o.local = v.pos;
    o.material = v.material;
    o.lnormal = v.normal;
    return o;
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
    o.local = posed.xyz;
    o.material = v.material;
    o.lnormal = (skin * vec4<f32>(v.normal, 0.0)).xyz;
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
};

fn surface(mat: u32, base: vec3<f32>, world: vec3<f32>, local: vec3<f32>, n: vec3<f32>, ln: vec3<f32>) -> Surf {
    var s: Surf;
    s.color = base;
    s.spec = 0.0;
    s.glow = vec3<f32>(0.0);
    let uv = planar(local, ln);
    switch mat {
        case 1u: { // grass: mottled with patches of darker and yellower blades and the odd flower
            let m = fbm(world.xz * 0.35);
            s.color = base * (0.82 + 0.32 * m) * mix(vec3<f32>(1.0), vec3<f32>(1.08, 1.04, 0.85), smoothstep(0.55, 0.8, vnoise(world.xz * 0.07)));
            // The odd tiny flower: a round dot in a few cells.
            let fp = world.xz * 6.0;
            let cell = floor(fp);
            let centre = cell + 0.5 + (vec2<f32>(hash2(cell + 1.7), hash2(cell + 9.1)) - 0.5) * 0.5;
            if (hash2(cell) > 0.985 && length(fp - centre) < 0.16) {
                s.color = mix(vec3<f32>(0.95, 0.9, 0.55), vec3<f32>(0.85, 0.6, 0.85), hash2(cell + 5.0));
            }
        }
        case 2u: { // dirt with pebbles
            s.color = base * (0.8 + 0.35 * fbm(world.xz * 0.9));
            if (hash2(floor(world.xz * 7.0)) > 0.94) {
                s.color *= 0.7;
            }
        }
        case 3u: { // sand with wind ripples
            let r = sin(dot(world.xz, vec2<f32>(0.8, 0.6)) * 5.0 + fbm(world.xz * 0.3) * 6.0);
            s.color = base * (0.94 + 0.06 * r) * (0.92 + 0.12 * vnoise(world.xz * 2.0));
        }
        case 4u: { // snow: bright, glittering
            s.color = base * (0.95 + 0.08 * fbm(world.xz * 0.5));
            s.spec = 0.25;
            if (hash3(floor(world * 30.0)) > 0.996) {
                s.glow = vec3<f32>(0.6) * max(g.sun_dir.y, 0.0);
            }
        }
        case 5u: { // swamp mud with puddles and slimy patches
            let wet = smoothstep(0.55, 0.62, fbm(world.xz * 0.12));
            s.color = base * (0.7 + 0.35 * fbm(world.xz * 0.6));
            s.color = mix(s.color, vec3<f32>(0.2, 0.28, 0.1), smoothstep(0.6, 0.75, vnoise(world.xz * 0.4 + 9.0)) * 0.6);
            s.color = mix(s.color, vec3<f32>(0.05, 0.08, 0.06), wet);
            s.spec = 0.15 + wet * 0.85;
        }
        case 6u: { // rock: strata along the height and cracks
            let band = sin(world.y * 2.3 + fbm(world.xz * 0.08) * 5.0) * 0.5 + 0.5;
            let crack = cells(planar(world, n) * 1.3);
            s.color = base * (0.78 + 0.3 * band) * (0.9 + 0.2 * crack.y) * (0.9 + 0.15 * vnoise(world.xz * 0.5 + world.y));
            let broken = smoothstep(0.45, 0.7, vnoise(world.xz * 0.35 + world.y * 0.2));
            s.color *= mix(1.0 - 0.14 * broken, 1.0, smoothstep(0.0, 0.035, crack.x));
        }
        case 7u: { // bricks in running bond
            var b = uv / vec2<f32>(0.26, 0.085);
            let row = floor(b.y);
            b.x += row * 0.5;
            let f = fract(b);
            let mortar = f.x < 0.06 || f.y < 0.14;
            let id = hash2(floor(b));
            if (mortar) {
                s.color = vec3<f32>(0.68, 0.64, 0.57) * (0.9 + 0.1 * vnoise(uv * 20.0));
            } else {
                s.color = base * (0.78 + 0.38 * id) * vec3<f32>(1.0, 0.94 + 0.1 * hash2(floor(b) + 7.0), 0.92) * (0.92 + 0.1 * vnoise(uv * 30.0));
            }
        }
        case 8u: { // stone wall: irregular blocks set in mortar
            let c = cells(uv * vec2<f32>(2.2, 3.4));
            s.color = base * (0.72 + 0.45 * c.y) * (0.9 + 0.15 * vnoise(uv * 12.0));
            s.color = mix(vec3<f32>(0.28, 0.26, 0.23), s.color, smoothstep(0.02, 0.07, c.x));
        }
        case 9u: { // wood: grain and plank seams
            var w = uv;
            if (abs(ln.y) <= 0.7) {
                w = uv.yx;
            }
            let grain = sin(w.x * 3.0 + fbm(vec2<f32>(w.x * 2.0, w.y * 26.0)) * 7.0) * 0.5 + 0.5;
            s.color = base * (0.8 + 0.3 * grain) * (0.9 + 0.15 * vnoise(vec2<f32>(w.x * 0.8, w.y * 40.0)));
            if (fract(w.y / 0.2) < 0.04) {
                s.color *= 0.6;
            }
        }
        case 10u: { // thatch: straws running down the roof
            let straw = hash2(vec2<f32>(floor(uv.x * 40.0), floor(uv.y * 2.0)));
            s.color = base * (0.72 + 0.45 * straw) * (0.85 + 0.2 * fbm(uv * 3.0));
            if (fract(uv.y * 2.5) < 0.12) {
                s.color *= 0.75;
            }
        }
        case 11u: { // slate shingles in rows
            var t = uv / vec2<f32>(0.3, 0.2);
            t.x += floor(t.y) * 0.5;
            let f = fract(t);
            s.color = base * (0.8 + 0.3 * hash2(floor(t))) * mix(0.55, 1.0, smoothstep(0.0, 0.25, f.y));
            if (f.x < 0.04) {
                s.color *= 0.6;
            }
            s.spec = 0.2;
        }
        case 12u: { // cloth weave
            let wv = sin(uv.x * 260.0) * sin(uv.y * 260.0);
            s.color = base * (0.92 + 0.08 * wv) * (0.93 + 0.1 * vnoise(uv * 4.0));
        }
        case 13u: { // metal
            s.color = base * (0.85 + 0.2 * vnoise(uv * 6.0));
            s.spec = 0.9;
        }
        case 14u: { // glass: reflects the sky, glows warm at night as if lit inside
            let v = normalize(-(world - g.camera.xyz));
            let fres = 0.08 + 0.92 * pow(1.0 - abs(dot(n, v)), 4.0);
            s.color = mix(base * 0.35, sky_color(reflect(-v, n)), fres);
            s.spec = 1.0;
            let night = smoothstep(0.15, -0.1, g.sun_dir.y);
            s.glow = vec3<f32>(1.0, 0.66, 0.3) * night * (0.55 + 0.35 * hash2(floor(world.xz * 0.5)));
        }
        case 15u: { // bark: vertical furrows, birch gets dark marks
            let furrow = fbm(vec2<f32>(atan2(local.z, local.x) * 3.0, local.y * 1.2));
            s.color = base * (0.68 + 0.5 * furrow);
            if (luma(base) > 0.55 && vnoise(vec2<f32>(atan2(local.z, local.x) * 2.0, local.y * 9.0)) > 0.72) {
                s.color = vec3<f32>(0.12, 0.11, 0.1);
            }
        }
        case 16u: { // leaves: clumps of lighter and darker green
            s.color = base * (0.78 + 0.4 * vnoise(local.xz * 2.5 + local.y * 1.7));
        }
        case 17u: { // moss on the ground
            s.color = base * (0.75 + 0.45 * fbm(world.xz * 1.6));
        }
        case 18u: { // plaster: mottled, dirtier near the ground
            s.color = base * (0.93 + 0.08 * fbm(uv * 1.5)) * mix(0.82, 1.0, smoothstep(0.0, 1.2, local.y + 1.5));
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
                col = mix(col, col * 1.22, 1.0 - smoothstep(0.0, 0.03, abs(d - 0.3)));
                s.color = mix(col * 0.45, col, smoothstep(0.0, 0.03, joint));
            } else {
                var b = uv / vec2<f32>(1.5, 0.75);
                let row = floor(b.y);
                b.x += row * 0.5;
                let f = fract(b);
                let id = floor(b);
                var col = base * (0.84 + 0.2 * hash2(id)) * (0.92 + 0.1 * vnoise(uv * 4.0));
                if (fract(row / 4.0) > 0.7) {
                    let zig = abs(fract(uv.x / 0.75) - 0.5) * 2.0;
                    let groove = 1.0 - smoothstep(0.0, 0.06, abs(f.y - (0.2 + 0.6 * zig)));
                    col *= 1.0 - 0.38 * groove;
                }
                let joint = min(min(f.x, 1.0 - f.x) * 2.0, min(f.y, 1.0 - f.y));
                s.color = mix(col * 0.5, col, smoothstep(0.0, 0.035, joint));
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
        }
        case 22u: { // marble: faint mottling, thin grey veins, a soft polish
            let q = uv * 0.9;
            let v = abs(sin(q.x * 2.3 + q.y * 1.1 + fbm(q * 1.4) * 6.0));
            let vein = 1.0 - smoothstep(0.0, 0.05, v);
            s.color = base * (0.95 + 0.06 * fbm(q * 3.0)) * (1.0 - 0.22 * vein);
            s.spec = 0.25;
        }
        case 23u: { // hide: skins of different tones sewn together, dark stitched seams
            let c = cells(uv * 0.8);
            s.color = base * (0.82 + 0.3 * c.y) * (0.86 + 0.22 * fbm(uv * 3.5 + c.y * 9.0));
            let seam = 1.0 - smoothstep(0.02, 0.07, c.x);
            let stitch = step(0.5, fract((uv.x + uv.y) * 10.0));
            s.color *= 1.0 - seam * (0.3 + 0.3 * stitch);
            s.spec = 0.06;
        }
        case 24u: { // logs: rough bark furrowed along the log, paler where it is worn
            let furrow = fbm(vec2<f32>(uv.x * 7.0, uv.y * 0.7));
            s.color = base * (0.6 + 0.55 * furrow) * (0.92 + 0.12 * vnoise(uv * 2.0));
        }
        case 25u: { // rusty tin: dull metal eaten by orange rust in patches and streaks
            let r = smoothstep(0.4, 0.7, fbm(uv * 2.5) + 0.25 * fbm(vec2<f32>(uv.x * 8.0, uv.y * 1.5)));
            s.color = mix(base * (0.85 + 0.2 * vnoise(uv * 6.0)), vec3<f32>(0.42, 0.2, 0.09), r);
            s.spec = 0.5 * (1.0 - r);
        }
        case 19u: { // cobblestones: rounded setts of varied tone with dark, dirty joints
            var p = uv;
            if (abs(n.y) > 0.7) {
                p = world.xz;
            }
            p *= 6.0;
            let c = cells(p);
            let rounded = smoothstep(0.0, 0.18, c.x);
            let tone = (0.72 + 0.42 * c.y) * vec3<f32>(1.0, 0.97 + 0.06 * hash2(floor(p) + 3.0), 0.94 + 0.08 * c.y);
            s.color = base * tone * (0.86 + 0.14 * rounded) * (0.9 + 0.14 * vnoise(p * 5.0));
            s.color = mix(base * vec3<f32>(0.38, 0.35, 0.3), s.color, smoothstep(0.02, 0.07, c.x));
            s.spec = 0.06 * rounded;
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
    }
    if ((flags & 2u) == 2u) {
        let amount = smoothstep(0.3, 0.6, n.y + (fbm(world.xz * 1.3) - 0.5) * 0.4);
        s.color = mix(s.color, vec3<f32>(0.92, 0.94, 0.98), amount);
        s.spec = mix(s.spec, 0.25, amount);
    }
    return s;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    if (i.light > 1.5) {
        return vec4<f32>(apply_fog(i.color * 1.4, i.rel), 1.0);
    }
    let n = normalize(i.normal);
    let world = i.rel + g.camera.xyz;
    let m = u32(i.material + 0.5);
    var surf = surface(m & 31u, i.color, world, i.local, n, normalize(i.lnormal));
    surf = overlays(surf, m >> 5u, world, n);
    let indoor = i.light < 0.5;
    var sun = 0.0;
    if (i.light > -0.1) {
        sun = max(dot(n, g.sun_dir.xyz), 0.0) * sun_visibility(i.rel, n);
    }
    let hemi = mix(mix(g.ground.rgb, g.horizon.rgb, smoothstep(-1.0, 0.0, n.y)), g.zenith.rgb, smoothstep(0.0, 1.0, n.y));
    let ambient = hemi * g.fog.y * mix(0.3, 1.0, i.light);
    var c = surf.color * (g.sun_color.rgb * sun + ambient + point_lights(i.rel, n, indoor));
    if (surf.spec > 0.0) {
        let v = normalize(-i.rel);
        let h = normalize(g.sun_dir.xyz + v);
        c += g.sun_color.rgb * pow(max(dot(n, h), 0.0), 60.0) * surf.spec * sun;
    }
    c += surf.glow;
    c = apply_fog(c, i.rel);
    return vec4<f32>(c, 1.0);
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
    return vec4<f32>(c, alpha);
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

@fragment
fn fs_sky(i: SkyOut) -> @location(0) vec4<f32> {
    let p = g.inv_view_proj * vec4<f32>(i.ndc, 0.5, 1.0);
    let dir = normalize(p.xyz / p.w);
    var c = sky_color(dir);
    let s = dot(dir, g.sun_dir.xyz);
    c += g.sun_color.rgb * smoothstep(0.9994, 0.9997, s) * 4.0;
    return vec4<f32>(c, 1.0);
}
