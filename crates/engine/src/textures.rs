//! Photo textures for materials: one texture array, mipmapped on load, and a table saying which layers each material
//! uses and how they are laid out (see `photo` in mesh.wgsl).

/// One photo. `tile` is the size in meters of one repeat.
pub struct Layer {
    pub image: image::RgbaImage,
    pub tile: f32,
}

/// How a material's layers are laid over a surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Patches of each layer, every repeat turned and shifted at random so no grid shows (ground, plaster, leather).
    Scatter = 0,
    /// Like `Scatter` but never turned, for things with a grain (bark, cloth, thatch).
    Shift = 1,
    /// One layer per object, laid straight (bricks, planks, roof tiles).
    PerObject = 2,
    /// Like `PerObject`, choosing from the first half of the layers for grey and brown surfaces and from the second
    /// half for red ones (slate or clay roof tiles).
    PerObjectByHue = 3,
}

/// A material's run of layers `first..first + count` and how much of the photo's own hue it keeps (0: only its
/// light and dark over the surface's color, 1: the photo's colors).
pub struct Material {
    pub material: u32,
    pub first: u32,
    pub count: u32,
    pub layout: Layout,
    pub hue: f32,
}

/// Side of every layer, in pixels.
pub const SIZE: u32 = 1024;
/// Materials the table has room for.
pub const SLOTS: usize = 32;
/// Layers the table has room for.
pub const MAX_LAYERS: usize = 96;

/// Per material: first layer (or -1), count, layout, hue; then per layer: average color (linear) and tile size.
pub type Table = [[f32; 4]; SLOTS + MAX_LAYERS];

pub fn empty_table() -> Table {
    let mut t = [[0.0; 4]; SLOTS + MAX_LAYERS];
    for slot in t.iter_mut().take(SLOTS) {
        slot[0] = -1.0;
    }
    t
}

fn to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn mean(img: &image::RgbaImage) -> [f32; 3] {
    let small = image::imageops::thumbnail(img, 64, 64);
    let mut sum = [0.0f32; 3];
    for p in small.pixels() {
        for k in 0..3 {
            sum[k] += to_linear(p[k]);
        }
    }
    let n = (small.width() * small.height()).max(1) as f32;
    sum.map(|s| s / n)
}

/// Uploads the layers (at least one, so the binding is always valid) and fills in the table.
pub(crate) fn upload(device: &wgpu::Device, queue: &wgpu::Queue, layers: &[Layer], materials: &[Material]) -> (wgpu::TextureView, Table) {
    let layers = &layers[..layers.len().min(MAX_LAYERS)];
    let count = layers.len().max(1) as u32;
    let size = if layers.is_empty() { 1 } else { SIZE };
    let levels = 32 - size.leading_zeros();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("material textures"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: count },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut table = empty_table();
    if layers.is_empty() {
        write(queue, &texture, 0, 0, &image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 128, 255])));
    }
    // Mip chains in parallel: they are the slow part.
    let chains: Vec<Vec<image::RgbaImage>> = std::thread::scope(|s| {
        let jobs: Vec<_> = layers
            .iter()
            .map(|l| {
                s.spawn(move || {
                    let mut img = if l.image.dimensions() == (size, size) {
                        l.image.clone()
                    } else {
                        image::imageops::resize(&l.image, size, size, image::imageops::FilterType::Triangle)
                    };
                    let mut chain = Vec::with_capacity(levels as usize);
                    for level in 0..levels {
                        if level > 0 {
                            let s = (size >> level).max(1);
                            img = image::imageops::resize(&img, s, s, image::imageops::FilterType::Triangle);
                        }
                        chain.push(img.clone());
                    }
                    chain
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().expect("mip chain")).collect()
    });
    for (layer, (l, chain)) in layers.iter().zip(&chains).enumerate() {
        for (level, img) in chain.iter().enumerate() {
            write(queue, &texture, level as u32, layer as u32, img);
        }
        let m = mean(&l.image);
        table[SLOTS + layer] = [m[0], m[1], m[2], l.tile];
    }
    for m in materials {
        let slot = m.material as usize;
        if slot < SLOTS && m.count > 0 && (m.first + m.count) as usize <= layers.len() {
            table[slot] = [m.first as f32, m.count as f32, m.layout as u32 as f32, m.hue];
        }
    }
    let view = texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
    (view, table)
}

fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, level: u32, layer: u32, img: &image::RgbaImage) {
    let (w, h) = img.dimensions();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture, mip_level: level, origin: wgpu::Origin3d { x: 0, y: 0, z: layer }, aspect: wgpu::TextureAspect::All },
        img.as_raw(),
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}
