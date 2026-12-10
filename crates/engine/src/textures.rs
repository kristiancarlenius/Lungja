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
pub const MAX_LAYERS: usize = 256;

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

/// The texture array on the GPU, how many layers it holds and its table. With `bc` set the layers are BC3 block
/// compressed, a quarter of the memory.
pub(crate) struct Bank {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub count: u32,
    pub table: Table,
    pub bc: bool,
}

fn levels(size: u32) -> u32 {
    32 - size.leading_zeros()
}

/// Side of a mip level as stored: block compressed levels are whole 4x4 blocks.
fn physical(size: u32, level: u32, bc: bool) -> u32 {
    let s = (size >> level).max(1);
    if bc { s.div_ceil(4) * 4 } else { s }
}

fn create(device: &wgpu::Device, size: u32, count: u32, bc: bool) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("material textures"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: count.max(1) },
        mip_level_count: levels(size),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if bc { wgpu::TextureFormat::Bc3RgbaUnormSrgb } else { wgpu::TextureFormat::Rgba8UnormSrgb },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn view_of(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
}

/// One layer's mip chain as it is uploaded: raw RGBA, or BC3 blocks.
fn chain(image: &image::RgbaImage, bc: bool) -> Vec<Vec<u8>> {
    let mut img = if image.dimensions() == (SIZE, SIZE) {
        image.clone()
    } else {
        image::imageops::resize(image, SIZE, SIZE, image::imageops::FilterType::Triangle)
    };
    let mut out = Vec::with_capacity(levels(SIZE) as usize);
    for level in 0..levels(SIZE) {
        if level > 0 {
            let s = (SIZE >> level).max(1);
            img = image::imageops::resize(&img, s, s, image::imageops::FilterType::Triangle);
        }
        if bc {
            let (w, h) = (img.width() as usize, img.height() as usize);
            let format = texpresso::Format::Bc3;
            let mut blocks = vec![0u8; format.compressed_size(w, h)];
            let params = texpresso::Params { algorithm: texpresso::Algorithm::RangeFit, ..Default::default() };
            format.compress(img.as_raw(), w, h, params, &mut blocks);
            out.push(blocks);
        } else {
            out.push(img.as_raw().clone());
        }
    }
    out
}

/// Writes the layers, mipmapped, from layer `start` on, and their averages and tile sizes into the table.
fn fill(queue: &wgpu::Queue, texture: &wgpu::Texture, table: &mut Table, start: u32, layers: &[Layer], bc: bool) {
    // Mip chains and compression in parallel: they are the slow part.
    let chains: Vec<Vec<Vec<u8>>> = std::thread::scope(|s| {
        let jobs: Vec<_> = layers.iter().map(|l| s.spawn(move || chain(&l.image, bc))).collect();
        jobs.into_iter().map(|j| j.join().expect("mip chain")).collect()
    });
    for (k, (l, chain)) in layers.iter().zip(&chains).enumerate() {
        let layer = start + k as u32;
        for (level, data) in chain.iter().enumerate() {
            write(queue, texture, level as u32, layer, data, bc);
        }
        let m = mean(&l.image);
        table[SLOTS + layer as usize] = [m[0], m[1], m[2], l.tile];
    }
}

/// Uploads the layers (at least one, so the binding is always valid) and fills in the table.
pub(crate) fn upload(device: &wgpu::Device, queue: &wgpu::Queue, layers: &[Layer], materials: &[Material], bc: bool) -> Bank {
    let layers = &layers[..layers.len().min(MAX_LAYERS)];
    let mut table = empty_table();
    if layers.is_empty() {
        let texture = create(device, 4, 1, bc);
        let blank = image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 128, 255]));
        for (level, data) in chain_small(&blank, bc).iter().enumerate() {
            write(queue, &texture, level as u32, 0, data, bc);
        }
        return Bank { view: view_of(&texture), texture, count: 0, table, bc };
    }
    let texture = create(device, SIZE, layers.len() as u32, bc);
    fill(queue, &texture, &mut table, 0, layers, bc);
    for m in materials {
        let slot = m.material as usize;
        if slot < SLOTS && m.count > 0 && (m.first + m.count) as usize <= layers.len() {
            table[slot] = [m.first as f32, m.count as f32, m.layout as u32 as f32, m.hue];
        }
    }
    Bank { view: view_of(&texture), texture, count: layers.len() as u32, table, bc }
}

/// A 4x4 placeholder's levels.
fn chain_small(img: &image::RgbaImage, bc: bool) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for level in 0..levels(4) {
        let s = (4u32 >> level).max(1);
        let small = image::imageops::resize(img, s, s, image::imageops::FilterType::Nearest);
        if bc {
            let format = texpresso::Format::Bc3;
            let mut blocks = vec![0u8; format.compressed_size(s as usize, s as usize)];
            format.compress(small.as_raw(), s as usize, s as usize, texpresso::Params::default(), &mut blocks);
            out.push(blocks);
        } else {
            out.push(small.as_raw().clone());
        }
    }
    out
}

/// A bank holding `old`'s layers followed by `layers`; the new layers start at `old.count`.
pub(crate) fn append(device: &wgpu::Device, queue: &wgpu::Queue, old: &Bank, layers: &[Layer]) -> Bank {
    let room = MAX_LAYERS.saturating_sub(old.count as usize);
    if layers.len() > room {
        log::warn!("texture layers full: {} images left out", layers.len() - room);
    }
    let layers = &layers[..layers.len().min(room)];
    let bc = old.bc;
    if old.count == 0 {
        let mut bank = upload(device, queue, layers, &[], bc);
        bank.table[..SLOTS].copy_from_slice(&old.table[..SLOTS]);
        return bank;
    }
    let count = old.count + layers.len() as u32;
    let texture = create(device, SIZE, count, bc);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("grow material textures") });
    for level in 0..levels(SIZE) {
        let s = physical(SIZE, level, bc);
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo { texture: &old.texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::Extent3d { width: s, height: s, depth_or_array_layers: old.count },
        );
    }
    queue.submit([encoder.finish()]);
    let mut table = old.table;
    fill(queue, &texture, &mut table, old.count, layers, bc);
    Bank { view: view_of(&texture), texture, count, table, bc }
}

fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, level: u32, layer: u32, data: &[u8], bc: bool) {
    let size = texture.width();
    let s = physical(size, level, bc);
    let (row, rows) = if bc { ((s / 4) * 16, s / 4) } else { (4 * s, s) };
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture, mip_level: level, origin: wgpu::Origin3d { x: 0, y: 0, z: layer }, aspect: wgpu::TextureAspect::All },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(rows) },
        wgpu::Extent3d { width: s, height: s, depth_or_array_layers: 1 },
    );
}
