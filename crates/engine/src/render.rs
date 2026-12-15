use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Quat, Vec3, Vec4};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::camera::Camera;
use crate::mesh::{MeshData, SkinVertex, SkinnedMeshData, Vertex};

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SHADOW_SIZE: u32 = 4096;
const SHADOW_DEPTH: f32 = 400.0;
pub const MAX_LIGHTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MeshId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    Caster,
    Opaque,
    /// Skinned meshes: cast shadows, drawn with their joint palette.
    Skinned,
    Water,
    /// Rain and snow around the camera.
    Precip,
    /// Light added over the scene (fire, spells): soft-edged, never hiding what is behind.
    Glow,
    Overlay,
    /// A skinned (or image textured) mesh drawn like `Overlay`.
    SkinnedOverlay,
}

#[derive(Clone, Debug)]
pub struct Lighting {
    pub sun_dir: Vec3,
    pub sun_color: Vec3,
    pub zenith: Vec3,
    pub horizon: Vec3,
    pub ground: Vec3,
    pub ambient: f32,
    pub fog_density: f32,
    /// Strength of outdoor point lights; 0 in daylight, 1 at night.
    pub outdoor_lights: f32,
    /// Where the moon is, and its phase: 0 new, 0.5 full.
    pub moon_dir: Vec3,
    pub moon_phase: f32,
    /// How much the stars show (0 by day, 1 on a dark night), and how far the sky has turned (radians).
    pub stars: f32,
    pub star_turn: f32,
    /// Cloud cover drawn in the sky: 0 clear, about 0.3 fair weather clouds, 1 overcast.
    pub cloud: f32,
    /// How far the clouds have drifted (meters, x and z).
    pub cloud_drift: [f32; 2],
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            sun_dir: Vec3::new(0.4, 0.6, -0.3).normalize(),
            sun_color: Vec3::new(1.0, 0.95, 0.85),
            zenith: Vec3::new(0.18, 0.36, 0.72),
            horizon: Vec3::new(0.62, 0.74, 0.86),
            ground: Vec3::new(0.25, 0.22, 0.18),
            ambient: 0.55,
            fog_density: 0.0006,
            outdoor_lights: 0.0,
            moon_dir: Vec3::new(-0.4, -0.6, 0.3).normalize(),
            moon_phase: 0.5,
            stars: 0.0,
            star_turn: 0.0,
            cloud: 0.0,
            cloud_drift: [0.0; 2],
        }
    }
}

#[derive(Clone, Debug)]
pub struct PointLight {
    pub pos: DVec3,
    pub color: Vec3,
    pub radius: f32,
    /// Indoor lights only light interior surfaces and outdoor lights only exterior ones.
    pub indoor: bool,
    pub flicker: bool,
    /// Lights both indoor and outdoor surfaces, for things like spells the player carries.
    pub everywhere: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    light_vp: [[f32; 4]; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    zenith: [f32; 4],
    horizon: [f32; 4],
    ground: [f32; 4],
    fog: [f32; 4],
    params: [f32; 4],
    /// Camera position in world space, for patterns that must stay put as you move.
    camera: [f32; 4],
    /// Stars, cloud cover, moon phase, how far the sky has turned.
    sky: [f32; 4],
    /// Moon direction, and cloud drift x (w).
    moon: [f32; 4],
    /// Cloud drift z.
    sky2: [f32; 4],
    light_pos: [[f32; 4]; MAX_LIGHTS],
    light_col: [[f32; 4]; MAX_LIGHTS],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    model: [[f32; 4]; 4],
    tint: [f32; 4],
}

struct GpuMesh {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    index_count: u32,
    /// Bounding sphere in the mesh's own space, for culling.
    center: Vec3,
    radius: f32,
}

/// Room for this many joint matrices to start with; the buffer grows as needed.
const JOINTS_START: usize = 4096;

/// What the last frame drew, for the debug panel and performance checks.
#[derive(Debug, Default, Clone, Copy)]
pub struct RenderStats {
    /// Meshes drawn in the main pass.
    pub drawn: u32,
    /// Meshes skipped because they were off screen or too small to see.
    pub culled: u32,
    /// Meshes drawn into the shadow map.
    pub shadow_drawn: u32,
    pub triangles: u64,
    pub shadow_triangles: u64,
}

/// Things smaller than this share of their distance (about a pixel) are not drawn.
const MIN_SIZE: f32 = 0.0009;
/// Shadow casters smaller than this (meters) are left out of the shadow map; they would be under a texel.
const MIN_SHADOW_RADIUS: f32 = 0.08;

/// The planes of a view volume from its matrix (normals point inwards). `depth` adds near and far planes,
/// for the sun's box; the camera's far plane is at infinity and its near plane is covered by the side planes.
fn frustum_planes(m: &Mat4, depth: bool) -> Vec<Vec4> {
    let (r0, r1, r2, r3) = (m.row(0), m.row(1), m.row(2), m.row(3));
    let mut planes = vec![r3 + r0, r3 - r0, r3 + r1, r3 - r1];
    if depth {
        planes.push(r2);
        planes.push(r3 - r2);
    }
    planes.into_iter().map(|p| p / p.truncate().length().max(1e-6)).collect()
}

fn sphere_inside(planes: &[Vec4], c: Vec3, r: f32) -> bool {
    planes.iter().all(|p| p.truncate().dot(c) + p.w >= -r)
}

pub struct EguiFrame {
    pub primitives: Vec<egui::ClippedPrimitive>,
    pub textures: egui::TexturesDelta,
    pub pixels_per_point: f32,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    scene_format: wgpu::TextureFormat,
    msaa: u32,
    msaa_view: Option<wgpu::TextureView>,
    depth_view: wgpu::TextureView,
    shadow_view: wgpu::TextureView,
    globals_buf: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    shadow_bg: wgpu::BindGroup,
    shadow_layout: wgpu::BindGroupLayout,
    shadow_sampler: wgpu::Sampler,
    tex_sampler: wgpu::Sampler,
    pixel_sampler: wgpu::Sampler,
    textures: crate::textures::Bank,
    tex_table: wgpu::Buffer,
    /// How materials are drawn: 0 painted in the shader, 1 photo textures, 2 pixel art.
    pub texture_style: u32,
    mesh_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    precip_pipeline: wgpu::RenderPipeline,
    glow_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    skin_pipeline: wgpu::RenderPipeline,
    skin_shadow_pipeline: wgpu::RenderPipeline,
    joints_layout: wgpu::BindGroupLayout,
    joints_buf: wgpu::Buffer,
    joints_bg: wgpu::BindGroup,
    joints_cap: usize,
    /// Joint matrices of this frame's skinned draws, one palette after another.
    joints: Vec<[[f32; 4]; 4]>,
    empty_bg: wgpu::BindGroup,
    instance_buf: wgpu::Buffer,
    instance_cap: usize,
    meshes: Vec<Option<GpuMesh>>,
    free_ids: Vec<u32>,
    draws: Vec<(Pass, MeshId, Instance)>,
    started: std::time::Instant,
    pub egui: egui_wgpu::Renderer,
    pub lighting: Lighting,
    pub lights: Vec<PointLight>,
    pub shadow_extent: f32,
    pub adapter_name: String,
    pub triangles_last_frame: u64,
    pub stats: RenderStats,
    /// Skip what is off screen, too small, or outside the shadow box. Off only for comparing performance.
    pub culling: bool,
    /// Lighting for first person overlays (held weapons), like `Vertex::light`; set from where the player stands.
    pub overlay_light: Option<f32>,
    /// Where to save the next frame as a PNG.
    capture: Option<std::path::PathBuf>,
    can_capture: bool,
}

fn vertex_layouts<'a>(v: &'a [wgpu::VertexAttribute], i: &'a [wgpu::VertexAttribute]) -> [Option<wgpu::VertexBufferLayout<'a>>; 2] {
    [
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: v,
        }),
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: i,
        }),
    ]
}

impl Renderer {
    pub fn new(window: Arc<Window>, display: winit::event_loop::OwnedDisplayHandle, vsync: bool, msaa: u32) -> anyhow::Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)));
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))?;
        let adapter_name = adapter.get_info().name;
        log::info!("GPU: {adapter_name} ({:?})", adapter.get_info().backend);

        // Block compressed textures where the GPU has them (all desktop GPUs do): a quarter of the memory.
        let bc = adapter.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("device"),
            required_features: if bc { wgpu::Features::TEXTURE_COMPRESSION_BC } else { wgpu::Features::empty() },
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))?;

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]).remove_srgb_suffix();
        let scene_format = format.add_srgb_suffix();
        let can_capture = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        let config = wgpu::SurfaceConfiguration {
            usage: if can_capture { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC } else { wgpu::TextureUsages::RENDER_ATTACHMENT },
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync },
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: if scene_format != format { vec![scene_format] } else { vec![] },
            color_space: Default::default(),
        };
        surface.configure(&device, &config);

        let msaa = if msaa >= 4 { 4 } else { 1 };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh.wgsl").into()),
        });

        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() }],
        });

        let shadow_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("shadow map"),
                size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let tex_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("materials"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let pixel_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("materials, pixel art"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let textures = crate::textures::upload(&device, &queue, &[], &[], bc);
        let tex_table = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("material texture table"),
            size: std::mem::size_of::<crate::textures::Table>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&tex_table, 0, bytemuck::cast_slice(&textures.table));
        let shadow_bg = Self::make_shadow_bg(&device, &shadow_layout, &shadow_view, &shadow_sampler, &textures.view, &tex_sampler, &pixel_sampler, &tex_table);

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main"),
            bind_group_layouts: &[Some(&globals_layout), Some(&shadow_layout)],
            immediate_size: 0,
        });
        let shadow_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });
        let joints_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("joints"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let empty_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("empty"), entries: &[] });
        let skin_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("skin"),
            bind_group_layouts: &[Some(&globals_layout), Some(&shadow_layout), Some(&joints_layout)],
            immediate_size: 0,
        });
        let skin_shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("skin shadow"),
            bind_group_layouts: &[Some(&globals_layout), Some(&empty_layout), Some(&joints_layout)],
            immediate_size: 0,
        });
        let (joints_buf, joints_bg) = Self::make_joints(&device, &joints_layout, JOINTS_START);

        let vertex_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32, 9 => Float32, 12 => Float32x4, 13 => Float32x4];
        let instance_attrs = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4];
        let buffers = vertex_layouts(&vertex_attrs, &instance_attrs);
        let multisample = wgpu::MultisampleState { count: msaa, ..Default::default() };
        let target = |blend| [Some(wgpu::ColorTargetState { format: scene_format, blend, write_mask: wgpu::ColorWrites::ALL })];
        let opaque_target = target(None);
        let water_target = target(Some(wgpu::BlendState::ALPHA_BLENDING));
        let depth = |write: bool, compare| {
            Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias: Default::default(),
            })
        };

        let pipeline = |label, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout>], cull, depth_stencil, targets: &[Option<wgpu::ColorTargetState>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil,
                multisample,
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), compilation_options: Default::default(), targets }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mesh_pipeline = pipeline("mesh", "vs_main", "fs_main", &buffers, Some(wgpu::Face::Back), depth(true, wgpu::CompareFunction::Greater), &opaque_target);
        let sky_pipeline = pipeline("sky", "vs_sky", "fs_sky", &[], None, depth(false, wgpu::CompareFunction::Always), &opaque_target);
        let water_pipeline = pipeline("water", "vs_main", "fs_water", &buffers, None, depth(false, wgpu::CompareFunction::Greater), &water_target);
        let precip_pipeline = pipeline("precip", "vs_precip", "fs_precip", &buffers, None, depth(false, wgpu::CompareFunction::Greater), &water_target);
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let keep = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let glow_target = target(Some(wgpu::BlendState { color: add, alpha: keep }));
        let glow_pipeline = pipeline("glow", "vs_glow", "fs_glow", &buffers, Some(wgpu::Face::Back), depth(false, wgpu::CompareFunction::Greater), &glow_target);

        let skin_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32, 9 => Float32, 10 => Float32x4, 11 => Float32x4, 12 => Float32x3];
        let skin_buffers = [
            Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<SkinVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &skin_attrs }),
            buffers[1].clone(),
        ];
        let skin_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("skin"),
            layout: Some(&skin_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_skin"), compilation_options: Default::default(), buffers: &skin_buffers },
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: depth(true, wgpu::CompareFunction::Greater),
            multisample,
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_main"), compilation_options: Default::default(), targets: &opaque_target }),
            multiview_mask: None,
            cache: None,
        });
        let skin_shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("skin shadow"),
            layout: Some(&skin_shadow_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_skin_shadow"), compilation_options: Default::default(), buffers: &skin_buffers },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let empty_bg = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("empty"), layout: &empty_layout, entries: &[] });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_shadow"), compilation_options: Default::default(), buffers: &buffers },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });

        let egui = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
        let instance_cap = 1024;
        let instance_buf = Self::make_instance_buf(&device, instance_cap);
        let (msaa_view, depth_view) = Self::make_targets(&device, &config, scene_format, msaa);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            scene_format,
            msaa,
            msaa_view,
            depth_view,
            shadow_view,
            globals_buf,
            globals_bg,
            shadow_bg,
            shadow_layout,
            shadow_sampler,
            tex_sampler,
            pixel_sampler,
            textures,
            tex_table,
            texture_style: 0,
            mesh_pipeline,
            sky_pipeline,
            water_pipeline,
            precip_pipeline,
            glow_pipeline,
            shadow_pipeline,
            skin_pipeline,
            skin_shadow_pipeline,
            joints_layout,
            joints_buf,
            joints_bg,
            joints_cap: JOINTS_START,
            joints: Vec::new(),
            empty_bg,
            instance_buf,
            instance_cap,
            meshes: Vec::new(),
            free_ids: Vec::new(),
            draws: Vec::new(),
            started: std::time::Instant::now(),
            egui,
            lighting: Lighting::default(),
            lights: Vec::new(),
            shadow_extent: 90.0,
            adapter_name,
            triangles_last_frame: 0,
            stats: RenderStats::default(),
            culling: true,
            overlay_light: None,
            capture: None,
            can_capture,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn make_shadow_bg(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        shadow: &wgpu::TextureView,
        shadow_sampler: &wgpu::Sampler,
        tex: &wgpu::TextureView,
        tex_sampler: &wgpu::Sampler,
        pixel_sampler: &wgpu::Sampler,
        table: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow and materials"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(shadow) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(shadow_sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(tex) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(tex_sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(pixel_sampler) },
                wgpu::BindGroupEntry { binding: 5, resource: table.as_entire_binding() },
            ],
        })
    }

    /// Replaces the material textures (see `textures`).
    pub fn set_material_textures(&mut self, layers: &[crate::textures::Layer], materials: &[crate::textures::Material]) {
        let bank = crate::textures::upload(&self.device, &self.queue, layers, materials, self.textures.bc);
        self.use_textures(bank);
    }

    /// Adds image layers (character skins, hair) after the material photos; returns the first one's index. Draw
    /// them through a skinned vertex's `uv`.
    pub fn append_texture_layers(&mut self, layers: &[crate::textures::Layer]) -> u32 {
        let first = self.textures.count;
        let bank = crate::textures::append(&self.device, &self.queue, &self.textures, layers);
        self.use_textures(bank);
        first
    }

    fn use_textures(&mut self, bank: crate::textures::Bank) {
        self.queue.write_buffer(&self.tex_table, 0, bytemuck::cast_slice(&bank.table));
        self.textures = bank;
        self.shadow_bg = Self::make_shadow_bg(&self.device, &self.shadow_layout, &self.shadow_view, &self.shadow_sampler, &self.textures.view, &self.tex_sampler, &self.pixel_sampler, &self.tex_table);
    }

    fn make_joints(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, cap: usize) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("joints"),
            size: (cap * 64) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("joints"),
            layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }],
        });
        (buf, bg)
    }

    fn make_instance_buf(device: &wgpu::Device, cap: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (cap * std::mem::size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn make_targets(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration, color: wgpu::TextureFormat, msaa: u32) -> (Option<wgpu::TextureView>, wgpu::TextureView) {
        let size = wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 };
        let tex = |label, format, samples| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let msaa_view = (msaa > 1).then(|| tex("msaa", color, msaa));
        (msaa_view, tex("depth", DEPTH_FORMAT, msaa))
    }

    /// Saves the next rendered frame (with the UI) to a PNG. Returns false if this GPU cannot read back the screen.
    pub fn capture(&mut self, path: impl Into<std::path::PathBuf>) -> bool {
        self.capture = Some(path.into());
        self.can_capture
    }

    fn save_capture(&self, path: &std::path::Path, buf: &wgpu::Buffer, row: u32, w: u32, h: u32) {
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        if let Err(e) = self.device.poll(wgpu::PollType::wait_indefinitely()) {
            log::warn!("capture failed: {e}");
            return;
        }
        let data = match slice.get_mapped_range() {
            Ok(d) => d,
            Err(e) => {
                log::warn!("capture failed: {e}");
                return;
            }
        };
        let bgra = matches!(self.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            for px in data[y * row as usize..y * row as usize + w as usize * 4].chunks_exact(4) {
                if bgra {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                } else {
                    rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
            }
        }
        drop(data);
        buf.unmap();
        match image::save_buffer(path, &rgba, w, h, image::ExtendedColorType::Rgba8) {
            Ok(()) => log::info!("saved {}", path.display()),
            Err(e) => log::warn!("could not save {}: {e}", path.display()),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        (self.msaa_view, self.depth_view) = Self::make_targets(&self.device, &self.config, self.scene_format, self.msaa);
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.config.present_mode = if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
        self.surface.configure(&self.device, &self.config);
    }

    pub fn aspect(&self) -> f32 {
        self.config.width as f32 / self.config.height as f32
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn upload_mesh(&mut self, data: &MeshData) -> MeshId {
        let vbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh vb"),
            contents: bytemuck::cast_slice(&data.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh ib"),
            contents: bytemuck::cast_slice(&data.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let (lo, hi) = data.vertices.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| (lo.min(Vec3::from(v.pos)), hi.max(Vec3::from(v.pos))));
        let center = if data.vertices.is_empty() { Vec3::ZERO } else { (lo + hi) / 2.0 };
        let radius = data.vertices.iter().map(|v| Vec3::from(v.pos).distance(center)).fold(0.0f32, f32::max);
        let mesh = Some(GpuMesh { vbuf, ibuf, index_count: data.indices.len() as u32, center, radius });
        if let Some(id) = self.free_ids.pop() {
            self.meshes[id as usize] = mesh;
            MeshId(id)
        } else {
            self.meshes.push(mesh);
            MeshId(self.meshes.len() as u32 - 1)
        }
    }

    /// Uploads a mesh to be drawn with `draw_skinned`.
    pub fn upload_skinned_mesh(&mut self, data: &SkinnedMeshData) -> MeshId {
        let vbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("skin vb"),
            contents: bytemuck::cast_slice(&data.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("skin ib"),
            contents: bytemuck::cast_slice(&data.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let (lo, hi) = data.vertices.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| (lo.min(Vec3::from(v.pos)), hi.max(Vec3::from(v.pos))));
        let center = if data.vertices.is_empty() { Vec3::ZERO } else { (lo + hi) / 2.0 };
        // Animation moves limbs out of the rest pose, so leave room around it.
        let radius = data.vertices.iter().map(|v| Vec3::from(v.pos).distance(center)).fold(0.0f32, f32::max) * 1.4;
        let mesh = Some(GpuMesh { vbuf, ibuf, index_count: data.indices.len() as u32, center, radius });
        if let Some(id) = self.free_ids.pop() {
            self.meshes[id as usize] = mesh;
            MeshId(id)
        } else {
            self.meshes.push(mesh);
            MeshId(self.meshes.len() as u32 - 1)
        }
    }

    /// Queues a skinned mesh posed by `joints`: one matrix per joint, in the mesh's own space (joint world
    /// transform times inverse bind matrix). It casts shadows.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_skinned(&mut self, camera: &Camera, mesh: MeshId, pos: DVec3, rot: Quat, scale: Vec3, tint: Vec4, joints: &[Mat4], light: Option<f32>) {
        let offset = self.joints.len();
        self.joints.extend(joints.iter().map(|m| m.to_cols_array_2d()));
        let mut inst = Self::instance(camera, pos, rot, scale, tint);
        inst.tint[3] = offset as f32;
        Self::light_override(&mut inst, light);
        self.draws.push((Pass::Skinned, mesh, inst));
    }

    pub fn free_mesh(&mut self, id: MeshId) {
        if self.meshes[id.0 as usize].take().is_some() {
            self.free_ids.push(id.0);
        }
    }

    pub fn mesh_count(&self) -> usize {
        self.meshes.len() - self.free_ids.len()
    }

    fn instance(camera: &Camera, pos: DVec3, rot: Quat, scale: Vec3, tint: Vec4) -> Instance {
        let model = Mat4::from_scale_rotation_translation(scale, rot, camera.relative(pos));
        Instance { model: model.to_cols_array_2d(), tint: tint.into() }
    }

    /// Queue an opaque mesh that casts shadows. Position is in world space; it is made camera relative here.
    pub fn draw(&mut self, camera: &Camera, mesh: MeshId, pos: DVec3, rot: Quat, scale: Vec3, tint: Vec4) {
        self.draws.push((Pass::Caster, mesh, Self::instance(camera, pos, rot, scale, tint)));
    }

    /// `draw` with the lighting of the whole mesh set to outdoor (1), indoor (0) or underground (below 0).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_lit(&mut self, camera: &Camera, mesh: MeshId, pos: DVec3, rot: Quat, scale: Vec3, tint: Vec4, light: Option<f32>) {
        let mut inst = Self::instance(camera, pos, rot, scale, tint);
        Self::light_override(&mut inst, light);
        self.draws.push((Pass::Caster, mesh, inst));
    }

    /// Opaque mesh that receives shadows but does not cast them (distant terrain).
    pub fn draw_no_shadow(&mut self, camera: &Camera, mesh: MeshId, pos: DVec3, rot: Quat, scale: Vec3, tint: Vec4) {
        self.draws.push((Pass::Opaque, mesh, Self::instance(camera, pos, rot, scale, tint)));
    }

    /// Drawn last with its own depth, so it never clips into the world. For first person weapons.
    pub fn draw_overlay(&mut self, camera: &Camera, mesh: MeshId, pos: DVec3, rot: Quat, scale: Vec3) {
        let mut inst = Self::instance(camera, pos, rot, scale, Vec4::ONE);
        Self::light_override(&mut inst, self.overlay_light);
        self.draws.push((Pass::Overlay, mesh, inst));
    }

    /// Like `draw_overlay`, for a skinned mesh posed by `joints` (one identity joint for a rigid textured one).
    pub fn draw_skinned_overlay(&mut self, camera: &Camera, mesh: MeshId, pos: DVec3, rot: Quat, scale: Vec3, joints: &[Mat4]) {
        let offset = self.joints.len();
        self.joints.extend(joints.iter().map(|m| m.to_cols_array_2d()));
        let mut inst = Self::instance(camera, pos, rot, scale, Vec4::ONE);
        inst.tint[3] = offset as f32;
        Self::light_override(&mut inst, self.overlay_light);
        self.draws.push((Pass::SkinnedOverlay, mesh, inst));
    }

    /// Lights a whole draw as outdoor (1), indoor (0) or underground (below 0) instead of by its vertices'
    /// `light`, leaving glowing parts alone. It rides in the model matrix's unused bottom row.
    fn light_override(inst: &mut Instance, light: Option<f32>) {
        if let Some(l) = light {
            inst.model[0][3] = l + 10.0;
        }
    }

    /// Rain or snow (a mesh from `mesh::MeshData::precipitation`) around the camera: `box_size` (width, height) in
    /// meters, `snow` for flakes rather than streaks, `amount` 0 to 1 of the drops falling, `color` already lit.
    pub fn draw_precipitation(&mut self, camera: &Camera, mesh: MeshId, box_size: (f32, f32), snow: bool, amount: f32, color: Vec3) {
        let mut inst = Self::instance(camera, camera.pos, Quat::IDENTITY, Vec3::ONE, color.extend(amount));
        inst.model[0][0] = box_size.0;
        inst.model[1][1] = box_size.1;
        inst.model[2][2] = if snow { 2.0 } else { 1.0 };
        self.draws.push((Pass::Precip, mesh, inst));
    }

    /// Light added over the scene: `color` times `strength`, brightest where the mesh faces the camera and fading
    /// to nothing at its silhouette, so a sphere is a soft ball of light. For fire, sparks and spells.
    pub fn draw_glow(&mut self, camera: &Camera, mesh: MeshId, pos: DVec3, rot: Quat, scale: Vec3, color: Vec3, strength: f32) {
        self.draws.push((Pass::Glow, mesh, Self::instance(camera, pos, rot, scale, color.extend(strength))));
    }

    /// Transparent water surface, drawn after all opaque geometry.
    pub fn draw_water(&mut self, camera: &Camera, mesh: MeshId, pos: DVec3, tint: Vec4) {
        self.draws.push((Pass::Water, mesh, Self::instance(camera, pos, Quat::IDENTITY, Vec3::ONE, tint)));
    }

    fn light_matrix(&self, camera: &Camera) -> Mat4 {
        let dir = -self.lighting.sun_dir.normalize();
        let up = if dir.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
        let view = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, dir, up);
        let r = self.shadow_extent;
        let texel = 2.0 * r / SHADOW_SIZE as f32;
        let cam = view.transform_vector3(camera.pos.as_vec3());
        let snapped = Vec3::new((cam.x / texel).floor() * texel, (cam.y / texel).floor() * texel, 0.0);
        let offset = Vec3::new(snapped.x - cam.x, snapped.y - cam.y, 0.0);
        let proj = glam::camera::rh::proj::directx::orthographic(-r, r, -r, r, -SHADOW_DEPTH, SHADOW_DEPTH);
        proj * Mat4::from_translation(-offset) * view
    }

    pub fn render(&mut self, camera: &Camera, mut egui_frame: Option<EguiFrame>) {
        if let Some(e) = &egui_frame {
            for (id, deltas) in &e.textures.set {
                for delta in deltas {
                    self.egui.update_texture(&self.device, &self.queue, *id, delta);
                }
            }
        }
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Some(f),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                None
            }
            other => {
                log::debug!("skipping frame: {other:?}");
                None
            }
        };
        if let Some(frame) = frame {
            self.render_frame(camera, frame, egui_frame.as_ref());
        }
        if let Some(e) = &mut egui_frame {
            for id in &e.textures.free {
                self.egui.free_texture(id);
            }
            e.textures.clear();
        }
        self.draws.clear();
        self.joints.clear();
    }

    fn globals(&self, camera: &Camera) -> Globals {
        let l = &self.lighting;
        let view_proj = camera.projection(self.aspect()) * camera.view_rotation();
        let mut light_pos = [[0.0; 4]; MAX_LIGHTS];
        let mut light_col = [[0.0; 4]; MAX_LIGHTS];
        let count = self.lights.len().min(MAX_LIGHTS);
        for (k, pl) in self.lights.iter().take(MAX_LIGHTS).enumerate() {
            let rel = camera.relative(pl.pos);
            light_pos[k] = [rel.x, rel.y, rel.z, pl.radius];
            let flags = pl.indoor as u32 | (pl.flicker as u32) << 1 | (pl.everywhere as u32) << 2;
            light_col[k] = [pl.color.x, pl.color.y, pl.color.z, flags as f32];
        }
        Globals {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            light_vp: self.light_matrix(camera).to_cols_array_2d(),
            sun_dir: l.sun_dir.normalize().extend(0.0).into(),
            sun_color: l.sun_color.extend(0.0).into(),
            zenith: l.zenith.extend(0.0).into(),
            horizon: l.horizon.extend(0.0).into(),
            ground: l.ground.extend(0.0).into(),
            fog: [l.fog_density, l.ambient, 0.0, 0.0],
            params: [self.started.elapsed().as_secs_f32(), count as f32, l.outdoor_lights, self.texture_style as f32],
            camera: [camera.pos.x as f32, camera.pos.y as f32, camera.pos.z as f32, 0.0],
            sky: [l.stars, l.cloud, l.moon_phase, l.star_turn],
            moon: l.moon_dir.normalize_or_zero().extend(l.cloud_drift[0]).into(),
            sky2: [l.cloud_drift[1], 0.0, 0.0, 0.0],
            light_pos,
            light_col,
        }
    }

    fn render_frame(&mut self, camera: &Camera, frame: wgpu::SurfaceTexture, egui_frame: Option<&EguiFrame>) {
        let view = frame.texture.create_view(&Default::default());
        let scene_view = frame.texture.create_view(&wgpu::TextureViewDescriptor { format: Some(self.scene_format), ..Default::default() });

        let globals = self.globals(camera);
        self.queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));

        // Culling: the main pass only gets what is in view and big enough to see; the shadow pass only gets
        // casters inside the sun's shadow box. Positions are camera relative, like the matrices.
        let view_planes = frustum_planes(&(camera.projection(self.aspect()) * camera.view_rotation()), false);
        let light_planes = frustum_planes(&self.light_matrix(camera), true);
        let mut main: Vec<(Pass, MeshId, Instance)> = Vec::with_capacity(self.draws.len());
        let mut shadow: Vec<(Pass, MeshId, Instance)> = Vec::new();
        let mut culled = 0u32;
        for &(pass, id, inst) in &self.draws {
            let Some(mesh) = self.meshes.get(id.0 as usize).and_then(|m| m.as_ref()) else { continue };
            let model = Mat4::from_cols_array_2d(&inst.model);
            let c = model.transform_point3(mesh.center);
            let s = model.x_axis.truncate().length().max(model.y_axis.truncate().length()).max(model.z_axis.truncate().length());
            let r = mesh.radius * s;
            let seen = match pass {
                _ if !self.culling => true,
                Pass::Overlay | Pass::SkinnedOverlay => true,
                Pass::Water => sphere_inside(&view_planes, c, r),
                Pass::Precip => true,
                Pass::Glow => sphere_inside(&view_planes, c, r),
                _ => sphere_inside(&view_planes, c, r) && r > c.length() * MIN_SIZE,
            };
            if seen {
                main.push((pass, id, inst));
            } else {
                culled += 1;
            }
            if matches!(pass, Pass::Caster | Pass::Skinned) && (!self.culling || (r > MIN_SHADOW_RADIUS && sphere_inside(&light_planes, c, r))) {
                shadow.push((pass, id, inst));
            }
        }
        main.sort_unstable_by_key(|d| (d.0, d.1));
        shadow.sort_unstable_by_key(|d| (d.0, d.1));
        if self.joints.len() > self.joints_cap {
            self.joints_cap = self.joints.len().next_power_of_two();
            let (buf, bg) = Self::make_joints(&self.device, &self.joints_layout, self.joints_cap);
            self.joints_buf = buf;
            self.joints_bg = bg;
        }
        if !self.joints.is_empty() {
            self.queue.write_buffer(&self.joints_buf, 0, bytemuck::cast_slice(&self.joints));
        }
        let total = main.len() + shadow.len();
        if total > self.instance_cap {
            self.instance_cap = total.next_power_of_two();
            self.instance_buf = Self::make_instance_buf(&self.device, self.instance_cap);
        }
        let instances: Vec<Instance> = main.iter().chain(&shadow).map(|d| d.2).collect();
        self.queue.write_buffer(&self.instance_buf, 0, bytemuck::cast_slice(&instances));

        let batch = |list: &[(Pass, MeshId, Instance)], offset: usize| {
            let mut out: Vec<(Pass, MeshId, u32, u32)> = Vec::new();
            let mut start = 0usize;
            while start < list.len() {
                let (kind, id, _) = list[start];
                let end = start + list[start..].iter().take_while(|d| d.0 == kind && d.1 == id).count();
                out.push((kind, id, (offset + start) as u32, (offset + end) as u32));
                start = end;
            }
            out
        };
        let batches = batch(&main, 0);
        let shadow_batches = batch(&shadow, main.len());
        let mut shadow_triangles = 0u64;

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut egui_cmds = Vec::new();
        let screen = egui_frame.map(|e| egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: e.pixels_per_point,
        });
        if let (Some(e), Some(screen)) = (egui_frame, &screen) {
            egui_cmds = self.egui.update_buffers(&self.device, &self.queue, &mut encoder, &e.primitives, screen);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.shadow_pipeline);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_vertex_buffer(1, self.instance_buf.slice(..));
            let mut skinned = false;
            for &(kind, id, a, b) in &shadow_batches {
                if kind == Pass::Skinned && !skinned {
                    skinned = true;
                    pass.set_pipeline(&self.skin_shadow_pipeline);
                    pass.set_bind_group(1, &self.empty_bg, &[]);
                    pass.set_bind_group(2, &self.joints_bg, &[]);
                }
                if let Some(mesh) = &self.meshes[id.0 as usize] {
                    pass.set_vertex_buffer(0, mesh.vbuf.slice(..));
                    pass.set_index_buffer(mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..mesh.index_count, 0, a..b);
                    shadow_triangles += (mesh.index_count / 3) as u64 * (b - a) as u64;
                }
            }
        }

        let mut triangles = 0u64;
        {
            let (target, resolve) = match &self.msaa_view {
                Some(m) => (m, Some(&scene_view)),
                None => (&scene_view, None),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: resolve,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_bind_group(1, &self.shadow_bg, &[]);
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);

            pass.set_vertex_buffer(1, self.instance_buf.slice(..));
            let mut current = None;
            for &(kind, id, a, b) in batches.iter().filter(|b| !matches!(b.0, Pass::Overlay | Pass::SkinnedOverlay)) {
                let pipe = match kind {
                    Pass::Water => 1,
                    Pass::Skinned => 2,
                    Pass::Precip => 3,
                    Pass::Glow => 4,
                    _ => 0,
                };
                if current != Some(pipe) {
                    current = Some(pipe);
                    match pipe {
                        1 => pass.set_pipeline(&self.water_pipeline),
                        3 => pass.set_pipeline(&self.precip_pipeline),
                        4 => pass.set_pipeline(&self.glow_pipeline),
                        2 => {
                            pass.set_pipeline(&self.skin_pipeline);
                            pass.set_bind_group(2, &self.joints_bg, &[]);
                        }
                        _ => pass.set_pipeline(&self.mesh_pipeline),
                    }
                }
                if let Some(mesh) = &self.meshes[id.0 as usize] {
                    pass.set_vertex_buffer(0, mesh.vbuf.slice(..));
                    pass.set_index_buffer(mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..mesh.index_count, 0, a..b);
                    triangles += (mesh.index_count / 3) as u64 * (b - a) as u64;
                }
            }
        }

        if batches.iter().any(|b| matches!(b.0, Pass::Overlay | Pass::SkinnedOverlay)) {
            let (target, resolve) = match &self.msaa_view {
                Some(m) => (m, Some(&scene_view)),
                None => (&scene_view, None),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: resolve,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_bind_group(1, &self.shadow_bg, &[]);
            pass.set_vertex_buffer(1, self.instance_buf.slice(..));
            let mut current = None;
            for &(kind, id, a, b) in batches.iter().filter(|b| matches!(b.0, Pass::Overlay | Pass::SkinnedOverlay)) {
                if current != Some(kind) {
                    current = Some(kind);
                    if kind == Pass::SkinnedOverlay {
                        pass.set_pipeline(&self.skin_pipeline);
                        pass.set_bind_group(2, &self.joints_bg, &[]);
                    } else {
                        pass.set_pipeline(&self.mesh_pipeline);
                    }
                }
                if let Some(mesh) = &self.meshes[id.0 as usize] {
                    pass.set_vertex_buffer(0, mesh.vbuf.slice(..));
                    pass.set_index_buffer(mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..mesh.index_count, 0, a..b);
                }
            }
        }

        if let (Some(e), Some(screen)) = (egui_frame, &screen) {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.egui.render(&mut pass.forget_lifetime(), &e.primitives, screen);
        }

        let readback = self.capture.take().filter(|_| self.can_capture).map(|path| {
            let (w, h) = (self.config.width, self.config.height);
            let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("capture"),
                size: row as u64 * h as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: &frame.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            (path, buf, row, w, h)
        });

        self.queue.submit(egui_cmds.into_iter().chain(std::iter::once(encoder.finish())));
        if let Some((path, buf, row, w, h)) = readback {
            self.save_capture(&path, &buf, row, w, h);
        }
        self.queue.present(frame);
        self.triangles_last_frame = triangles;
        self.stats = RenderStats { drawn: main.len() as u32, culled, shadow_drawn: shadow.len() as u32, triangles, shadow_triangles };
    }
}

#[cfg(test)]
mod tests {
    /// The mesh shader parses and validates, so a mistake shows up in the tests rather than at startup.
    #[test]
    fn mesh_shader_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("shaders/mesh.wgsl")).unwrap_or_else(|e| panic!("{}", e.emit_to_string(include_str!("shaders/mesh.wgsl"))));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap_or_else(|e| panic!("{e:?}"));
    }
}
