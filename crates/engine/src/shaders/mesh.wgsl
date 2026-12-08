struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    zenith: vec4<f32>,
    horizon: vec4<f32>,
    ground: vec4<f32>,
    fog: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) m0: vec4<f32>,
    @location(4) m1: vec4<f32>,
    @location(5) m2: vec4<f32>,
    @location(6) m3: vec4<f32>,
    @location(7) tint: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    let world = model * vec4<f32>(v.pos, 1.0);
    var o: VsOut;
    o.clip = g.view_proj * world;
    o.rel = world.xyz;
    o.normal = (model * vec4<f32>(v.normal, 0.0)).xyz;
    o.color = v.color * v.tint.rgb;
    return o;
}

fn sky_color(dir: vec3<f32>) -> vec3<f32> {
    let up = clamp(dir.y, -1.0, 1.0);
    var c = mix(g.horizon.rgb, g.zenith.rgb, pow(max(up, 0.0), 0.45));
    c = mix(c, g.ground.rgb * 0.6, smoothstep(0.0, -0.25, up));
    let s = max(dot(dir, g.sun_dir.xyz), 0.0);
    c += g.sun_color.rgb * (pow(s, 8.0) * 0.15 + pow(s, 64.0) * 0.3);
    return c;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(i.normal);
    let l = g.sun_dir.xyz;
    let diffuse = max(dot(n, l), 0.0);
    let hemi = mix(mix(g.ground.rgb, g.horizon.rgb, smoothstep(-1.0, 0.0, n.y)), g.zenith.rgb, smoothstep(0.0, 1.0, n.y));
    var c = i.color * (g.sun_color.rgb * diffuse + hemi * g.fog.y);

    let dist = length(i.rel);
    let dir = i.rel / max(dist, 0.0001);
    let fog_amount = 1.0 - exp(-dist * g.fog.x);
    c = mix(c, sky_color(dir), clamp(fog_amount, 0.0, 1.0));
    return vec4<f32>(c, 1.0);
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
