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
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) light: f32,
};

fn model_of(v: VsIn) -> mat4x4<f32> {
    return mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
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
    o.light = v.light;
    return o;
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

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    if (i.light > 1.5) {
        return vec4<f32>(apply_fog(i.color * 1.4, i.rel), 1.0);
    }
    let n = normalize(i.normal);
    let indoor = i.light < 0.5;
    var sun = 0.0;
    if (i.light > -0.1) {
        sun = max(dot(n, g.sun_dir.xyz), 0.0) * sun_visibility(i.rel, n);
    }
    let hemi = mix(mix(g.ground.rgb, g.horizon.rgb, smoothstep(-1.0, 0.0, n.y)), g.zenith.rgb, smoothstep(0.0, 1.0, n.y));
    let ambient = hemi * g.fog.y * mix(0.3, 1.0, i.light);
    var c = i.color * (g.sun_color.rgb * sun + ambient + point_lights(i.rel, n, indoor));
    c = apply_fog(c, i.rel);
    return vec4<f32>(c, 1.0);
}

@fragment
fn fs_water(i: VsOut) -> @location(0) vec4<f32> {
    let n = vec3<f32>(0.0, 1.0, 0.0);
    let v = normalize(-i.rel);
    let ndv = abs(dot(n, v));
    let fresnel = 0.03 + 0.97 * pow(1.0 - ndv, 5.0);
    let refl = sky_color(reflect(-v, n));
    let lit = i.color * (g.sun_color.rgb * max(g.sun_dir.y, 0.0) * 0.6 + g.zenith.rgb * g.fog.y);
    let h = normalize(g.sun_dir.xyz + v);
    let spec = pow(max(dot(n, h), 0.0), 300.0) * g.sun_color.rgb * 2.0;
    var c = mix(lit, refl, fresnel) + spec;
    c = apply_fog(c, i.rel);
    let alpha = mix(0.72, 1.0, fresnel);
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
