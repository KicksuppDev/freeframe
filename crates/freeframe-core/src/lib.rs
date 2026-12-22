//! FreeFrame core: GPU upscaling and frame generation on captured frames.
//!
//! The pipeline for every captured frame is:
//! 1. upload the frame into [`Processor::input`],
//! 2. upscale it (FSR 1 EASU, bilinear or nearest) and optionally sharpen (RCAS),
//! 3. build a luma pyramid and estimate motion against the previous frame in
//!    both directions (hierarchical block matching),
//! 4. synthesise `multiplier - 1` in-between frames with motion-compensated
//!    interpolation.
//!
//! The caller then presents [`Processor::frame`] `0..count` in order.
// SPDX-License-Identifier: GPL-3.0-or-later

mod nis;
mod nis_coef;
#[cfg(any(target_os = "linux", windows))]
pub mod nvof;
pub mod settings;

use anyhow::{anyhow, Result};
use bytemuck::{Pod, Zeroable};
pub use settings::{FlowQuality, FrameGenMode, ScalingMode, Settings};
use wgpu::util::DeviceExt;

/// A wgpu device and queue. The overlay builds one that can present to a
/// window; tools and tests can build a headless one.
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Set when the NVIDIA optical flow engine can be used on this device.
    #[cfg(any(target_os = "linux", windows))]
    pub nvof: Option<nvof::NvOfCaps>,
}

/// PCI vendor id of NVIDIA.
pub const NVIDIA: u32 = 0x10DE;

/// Picks the graphics card to use. `preferred` is a card name from
/// [`list_gpus`]; when it's empty or not found, an NVIDIA card comes first,
/// then any other dedicated card, then integrated graphics.
pub fn pick_adapter(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>, preferred: &str, prefer_vulkan: bool) -> Result<wgpu::Adapter> {
    let mut adapters: Vec<wgpu::Adapter> = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY))
        .into_iter()
        .filter(|a| surface.map(|s| a.is_surface_supported(s)).unwrap_or(true))
        .collect();
    if adapters.is_empty() {
        return Err(anyhow!("no graphics card with Vulkan (Linux) or DirectX 12 (Windows) support was found"));
    }
    if !preferred.is_empty() {
        let backend_ok = |a: &wgpu::Adapter| !prefer_vulkan || a.get_info().backend == wgpu::Backend::Vulkan;
        if let Some(i) = adapters.iter().position(|a| a.get_info().name == preferred && backend_ok(a)) {
            return Ok(adapters.swap_remove(i));
        }
        if let Some(i) = adapters.iter().position(|a| a.get_info().name == preferred) {
            return Ok(adapters.swap_remove(i));
        }
        log::warn!("graphics card \"{preferred}\" not found; choosing automatically");
    }
    adapters.sort_by_key(|a| {
        let (vendor, kind) = adapter_rank(a);
        let backend = (prefer_vulkan && a.get_info().backend != wgpu::Backend::Vulkan) as u8;
        (vendor, kind, backend)
    });
    Ok(adapters.remove(0))
}

/// NVIDIA first, then dedicated, integrated, virtual and software adapters.
fn adapter_rank(a: &wgpu::Adapter) -> (u8, u8) {
    let i = a.get_info();
    let kind = match i.device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::Cpu => 3,
    };
    (if i.vendor == NVIDIA { 0 } else { 1 }, kind)
}

/// Names of the graphics cards FreeFrame can use, best first.
pub fn list_gpus() -> Vec<String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
    adapters.sort_by_key(adapter_rank);
    let mut out: Vec<String> = Vec::new();
    for a in adapters {
        let name = a.get_info().name;
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

impl Gpu {
    pub fn headless() -> Result<Gpu> {
        Self::headless_with("")
    }

    pub fn headless_with(preferred: &str) -> Result<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pick_adapter(&instance, None, preferred, false)?;
        Self::from_adapter(instance, adapter)
    }

    pub fn is_nvidia(&self) -> bool {
        self.adapter.get_info().vendor == NVIDIA
    }

    pub fn from_adapter(instance: wgpu::Instance, adapter: wgpu::Adapter) -> Result<Gpu> {
        let desc = wgpu::DeviceDescriptor {
            label: Some("freeframe"),
            required_features: wgpu::Features::empty(),
            required_limits: {
                let have = adapter.limits();
                let mut l = wgpu::Limits::default().using_resolution(have.clone());
                // NIS keeps about 22 KB per workgroup in shared memory.
                l.max_compute_workgroup_storage_size = have.max_compute_workgroup_storage_size.max(l.max_compute_workgroup_storage_size);
                l
            },
            ..Default::default()
        };
        #[cfg(any(target_os = "linux", windows))]
        {
            match nvof::probe(&adapter) {
                Ok(caps) => match nvof::open_device(&adapter, caps, &desc) {
                    Ok((device, queue)) => {
                        log::info!("NVIDIA optical flow engine available");
                        return Ok(Gpu { instance, adapter, device, queue, nvof: Some(caps) });
                    }
                    Err(e) => log::warn!("optical flow engine unavailable: {e:#}"),
                },
                Err(e) => log::debug!("optical flow engine unavailable: {e:#}"),
            }
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&desc))?;
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
            #[cfg(any(target_os = "linux", windows))]
            nvof: None,
        })
    }

    pub fn adapter_name(&self) -> String {
        let i = self.adapter.get_info();
        format!("{} ({:?})", i.name, i.backend)
    }
}

// ---------------------------------------------------------------------------
// Small helpers for building compute pipelines.

#[derive(Clone, Copy)]
enum Slot {
    Tex { filterable: bool },
    Storage(wgpu::TextureFormat),
    Uniform,
    Sampler,
    /// Storage buffer; `true` = read-only.
    Buf(bool),
}

struct Kernel {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

impl Kernel {
    fn new(device: &wgpu::Device, name: &str, src: &str, entry: &str, slots: &[Slot]) -> Kernel {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(name),
            source: wgpu::ShaderSource::Wgsl(src.into()),
        });
        let entries: Vec<_> = slots
            .iter()
            .enumerate()
            .map(|(i, s)| wgpu::BindGroupLayoutEntry {
                binding: i as u32,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: match *s {
                    Slot::Tex { filterable } => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    Slot::Storage(format) => wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    Slot::Uniform => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    Slot::Sampler => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    Slot::Buf(read_only) => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                },
                count: None,
            })
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(name),
            entries: &entries,
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(name),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(name),
            layout: Some(&pl),
            module: &module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        });
        Kernel { pipeline, layout }
    }

    fn bind(&self, device: &wgpu::Device, res: &[wgpu::BindingResource]) -> wgpu::BindGroup {
        let entries: Vec<_> = res
            .iter()
            .enumerate()
            .map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &entries,
        })
    }
}

/// One recorded dispatch: kernel index, bind group and workgroup counts.
struct Pass {
    kernel: usize,
    bind: wgpu::BindGroup,
    groups: (u32, u32),
}

fn groups(w: u32, h: u32) -> (u32, u32) {
    (w.div_ceil(8), h.div_ceil(8))
}

fn tex(device: &wgpu::Device, label: &str, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

trait AsBinding {
    fn as_binding(&self) -> wgpu::BindingResource<'_>;
}

impl AsBinding for wgpu::TextureView {
    fn as_binding(&self) -> wgpu::BindingResource<'_> {
        wgpu::BindingResource::TextureView(self)
    }
}

fn view(t: &wgpu::Texture) -> wgpu::TextureView {
    t.create_view(&Default::default())
}

fn uniform<T: Pod>(device: &wgpu::Device, v: &T) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::bytes_of(v),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    })
}

// Uniform layouts; must match the WGSL structs.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct EasuParams { in_size: [f32; 2], out_size: [f32; 2] }
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RcasParams { size: [f32; 2], sharpness: f32, denoise: f32 }
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SimpleParams { in_size: [f32; 2], out_size: [f32; 2], mode: u32, pad: [u32; 3] }
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SizeParams { src: [u32; 2], dst: [u32; 2] }
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FlowParams {
    level_size: [i32; 2],
    grid_size: [i32; 2],
    parent_grid: [i32; 2],
    coarse: u32,
    radius: i32,
    lambda: f32,
    refine_steps: u32,
    pad: [u32; 2],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MedianParams { level: [i32; 2], grid: [i32; 2] }
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct InterpParams {
    out_size: [f32; 2],
    level_size: [f32; 2],
    grid_size: [f32; 2],
    t: f32,
    sigma: f32,
    debug: u32,
    keep_static: u32,
    pad: [u32; 2],
}

const BLOCK: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PackParams { size: [u32; 2], pitch_words: u32, pad: u32 }
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct UnpackParams { grid: [u32; 2], pad: [u32; 2] }

#[cfg(any(target_os = "linux", windows))]
type HwEngine = nvof::NvOf;

/// Motion estimation on the NVIDIA optical flow engine instead of shaders.
struct HwFlow {
    #[cfg(any(target_os = "linux", windows))]
    engine: HwEngine,
    luma: wgpu::Buffer,
    out_fwd: wgpu::Buffer,
    out_bwd: wgpu::Buffer,
    /// Before the engine runs: luma and packing, per ring slot.
    pre: [Vec<Pass>; 2],
    /// After it: unpacking the motion vectors, per ring slot.
    post: [Vec<Pass>; 2],
}
const K_EASU: usize = 0;
const K_RCAS: usize = 1;
const K_SIMPLE: usize = 2;
const K_LUMA: usize = 3;
const K_DOWN: usize = 4;
const K_FLOW: usize = 5;
const K_MEDIAN: usize = 6;
const K_INTERP: usize = 7;
const K_PACK: usize = 8;
const K_UNPACK: usize = 9;
const K_NIS: usize = 10;

/// Everything needed to turn captured frames into displayed frames.
/// Rebuild it when the settings, the input size or the output size change.
pub struct Processor {
    kernels: Vec<Kernel>,
    pub in_size: (u32, u32),
    pub out_size: (u32, u32),
    input: wgpu::Texture,
    real: [wgpu::Texture; 2],
    interp: Vec<wgpu::Texture>,
    real_views: [wgpu::TextureView; 2],
    interp_views: Vec<wgpu::TextureView>,
    /// Passes for the real frame, indexed by ring slot.
    upscale_passes: [Vec<Pass>; 2],
    /// Passes that need the previous frame, indexed by ring slot.
    gen_passes: [Vec<Pass>; 2],
    /// One interpolation pass per in-between frame, indexed by ring slot.
    interp_passes: [Vec<Pass>; 2],
    /// The interpolation passes' settings; `t` is rewritten when the number
    /// of frames per capture changes.
    interp_u: Vec<wgpu::Buffer>,
    slot: usize,
    have_prev: bool,
    multiplier: u32,
    /// Frames to show per captured frame (at most `multiplier`).
    per_capture: u32,
    /// The `per_capture` that the `t` values were last written for.
    written_for: u32,
    /// Summary of the last captured frame, for spotting scene cuts.
    signature: Option<Signature>,
    /// How many scene cuts were seen (no frames are generated across them).
    pub scene_cuts: u64,
    hw: Option<HwFlow>,
}

/// A cheap summary of a frame: a brightness histogram and a coarse
/// brightness grid, used to tell a scene cut from ordinary motion.
#[derive(Clone)]
struct Signature {
    hist: [f32; 32],
    grid: [f32; 16 * 9],
}

impl Signature {
    fn of(data: &[u8], bytes_per_row: u32, size: (u32, u32)) -> Signature {
        let (w, h) = (size.0.max(1) as usize, size.1.max(1) as usize);
        let bpr = bytes_per_row as usize;
        let mut hist = [0f32; 32];
        let mut grid = [0f32; 16 * 9];
        let mut cells = [0f32; 16 * 9];
        // About 200x112 samples whatever the size: well under a millisecond.
        let sx = (w / 200).max(1);
        let sy = (h / 112).max(1);
        let mut n = 0f32;
        for y in (0..h).step_by(sy) {
            let row = y * bpr;
            for x in (0..w).step_by(sx) {
                let i = row + x * 4;
                let Some(px) = data.get(i..i + 3) else { continue };
                // (r + 2g + b) / 4 reads the same for RGBA and BGRA.
                let l = (px[0] as f32 + 2.0 * px[1] as f32 + px[2] as f32) / (4.0 * 255.0);
                hist[((l * 31.999) as usize).min(31)] += 1.0;
                let c = (y * 9 / h) * 16 + x * 16 / w;
                grid[c] += l;
                cells[c] += 1.0;
                n += 1.0;
            }
        }
        for v in hist.iter_mut() {
            *v /= n.max(1.0);
        }
        for (g, c) in grid.iter_mut().zip(cells) {
            *g /= c.max(1.0);
        }
        Signature { hist, grid }
    }

    /// True when `next` looks like a different shot, not the same scene moving:
    /// both the overall brightness mix and the layout changed a lot.
    fn is_cut(&self, next: &Signature) -> bool {
        let hist: f32 = self.hist.iter().zip(next.hist).map(|(a, b)| (a - b).abs()).sum();
        let grid: f32 = self.grid.iter().zip(next.grid).map(|(a, b)| (a - b).abs()).sum::<f32>() / self.grid.len() as f32;
        hist > 0.6 && grid > 0.08
    }
}

impl Processor {
    pub fn new(gpu: &Gpu, settings: &Settings, in_size: (u32, u32), out_size: (u32, u32), input_format: wgpu::TextureFormat) -> Processor {
        let d = &gpu.device;
        use wgpu::TextureFormat as F;
        let tf = Slot::Tex { filterable: true };
        let tu = Slot::Tex { filterable: false };
        let kernels = vec![
            Kernel::new(d, "easu", include_str!("shaders/easu.wgsl"), "main", &[tu, Slot::Storage(F::Rgba8Unorm), Slot::Uniform]),
            Kernel::new(d, "rcas", include_str!("shaders/rcas.wgsl"), "main", &[tu, Slot::Storage(F::Rgba8Unorm), Slot::Uniform]),
            Kernel::new(d, "simple", include_str!("shaders/simple.wgsl"), "main", &[tf, Slot::Storage(F::Rgba8Unorm), Slot::Uniform, Slot::Sampler]),
            Kernel::new(d, "luma", include_str!("shaders/luma.wgsl"), "from_color", &[tu, Slot::Storage(F::R32Float), Slot::Uniform]),
            Kernel::new(d, "down", include_str!("shaders/down.wgsl"), "main", &[tu, Slot::Storage(F::R32Float), Slot::Uniform]),
            Kernel::new(d, "flow", include_str!("shaders/flow.wgsl"), "search", &[tu, tu, tu, Slot::Storage(F::Rgba16Float), Slot::Uniform]),
            Kernel::new(d, "propagate", include_str!("shaders/median.wgsl"), "main", &[tu, tu, tu, Slot::Storage(F::Rgba16Float), Slot::Uniform]),
            Kernel::new(d, "interp", include_str!("shaders/interp.wgsl"), "main", &[tf, tf, tf, tf, Slot::Storage(F::Rgba8Unorm), Slot::Uniform, Slot::Sampler]),
            Kernel::new(d, "pack", include_str!("shaders/pack.wgsl"), "main", &[tu, Slot::Buf(false), Slot::Uniform]),
            Kernel::new(d, "unpack", include_str!("shaders/unpack.wgsl"), "main", &[Slot::Buf(true), Slot::Storage(F::Rgba16Float), Slot::Uniform]),
        ];
        let mut kernels = kernels;
        // NIS needs more workgroup memory than some GPUs offer; only build it if it fits.
        let nis_ok = gpu.device.limits().max_compute_workgroup_storage_size >= 22 * 1024;
        if nis_ok {
            kernels.push(Kernel::new(d, "nis", include_str!("shaders/nis.wgsl"), "main", &[Slot::Uniform, Slot::Sampler, tf, Slot::Storage(F::Rgba8Unorm), tu, tu]));
        }
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let input = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("input"),
            size: wgpu::Extent3d { width: in_size.0, height: in_size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: input_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let input_view = view(&input);
        let real = [tex(d, "real0", out_size, F::Rgba8Unorm), tex(d, "real1", out_size, F::Rgba8Unorm)];
        let real_views = [view(&real[0]), view(&real[1])];
        let stage = tex(d, "stage", out_size, F::Rgba8Unorm);
        let stage_view = view(&stage);

        let multiplier = settings.frame_gen.multiplier();
        let interp: Vec<_> = (1..multiplier).map(|i| tex(d, &format!("interp{i}"), out_size, F::Rgba8Unorm)).collect();
        let interp_views: Vec<_> = interp.iter().map(view).collect();

        // --- Upscaling -----------------------------------------------------
        // NIS covers 1x to 2x and sharpens by itself; outside that range, or
        // if the GPU can't run it, fall back to FSR 1.
        let use_nis = settings.scaling == ScalingMode::Nis && nis_ok && out_size != in_size && nis::supports(in_size, out_size);
        let scaling = if settings.scaling == ScalingMode::Nis && !use_nis && out_size != in_size {
            log::warn!("NIS can't do {in_size:?} -> {out_size:?} here; using FSR 1");
            ScalingMode::Fsr1
        } else {
            settings.scaling
        };
        let sharpen = !use_nis && settings.sharpness > 0.001 && matches!(scaling, ScalingMode::Fsr1 | ScalingMode::Bilinear);
        let nis_res = if use_nis {
            let coef = |name: &str, table: &[[f32; 8]; 64]| {
                d.create_texture_with_data(
                    &gpu.queue,
                    &wgpu::TextureDescriptor {
                        label: Some(name),
                        size: wgpu::Extent3d { width: 2, height: 64, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: F::Rgba32Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    },
                    wgpu::util::TextureDataOrder::LayerMajor,
                    bytemuck::cast_slice(table),
                )
            };
            let cs = view(&coef("nis coef scale", &nis_coef::COEF_SCALE));
            let cu = view(&coef("nis coef usm", &nis_coef::COEF_USM));
            let u = uniform(d, &nis::scaler_config(settings.sharpness, in_size, out_size));
            Some((cs, cu, u))
        } else {
            None
        };
        let easu_u = uniform(d, &EasuParams { in_size: [in_size.0 as f32, in_size.1 as f32], out_size: [out_size.0 as f32, out_size.1 as f32] });
        let simple_u = uniform(d, &SimpleParams {
            in_size: [in_size.0 as f32, in_size.1 as f32],
            out_size: [out_size.0 as f32, out_size.1 as f32],
            mode: if scaling == ScalingMode::Bilinear { 1 } else { 0 },
            pad: [0; 3],
        });
        let rcas_u = uniform(d, &RcasParams { size: [out_size.0 as f32, out_size.1 as f32], sharpness: settings.rcas_constant(), denoise: 1.0 });
        let og = groups(out_size.0, out_size.1);
        let upscale_passes = [0, 1].map(|s| {
            let target = if sharpen { &stage_view } else { &real_views[s] };
            let mut v = Vec::new();
            if let Some((cs, cu, u)) = &nis_res {
                v.push(Pass {
                    kernel: K_NIS,
                    bind: kernels[K_NIS].bind(d, &[
                        u.as_entire_binding(),
                        wgpu::BindingResource::Sampler(&sampler),
                        input_view.as_binding(),
                        real_views[s].as_binding(),
                        cs.as_binding(),
                        cu.as_binding(),
                    ]),
                    groups: (out_size.0.div_ceil(nis::BLOCK_WIDTH), out_size.1.div_ceil(nis::BLOCK_HEIGHT)),
                });
            } else if scaling == ScalingMode::Fsr1 && out_size != in_size {
                v.push(Pass {
                    kernel: K_EASU,
                    bind: kernels[K_EASU].bind(d, &[input_view.as_binding(), target.as_binding(), easu_u.as_entire_binding()]),
                    groups: og,
                });
            } else {
                v.push(Pass {
                    kernel: K_SIMPLE,
                    bind: kernels[K_SIMPLE].bind(d, &[input_view.as_binding(), target.as_binding(), simple_u.as_entire_binding(), wgpu::BindingResource::Sampler(&sampler)]),
                    groups: og,
                });
            }
            if sharpen {
                v.push(Pass {
                    kernel: K_RCAS,
                    bind: kernels[K_RCAS].bind(d, &[stage_view.as_binding(), real_views[s].as_binding(), rcas_u.as_entire_binding()]),
                    groups: og,
                });
            }
            v
        });

        // --- Motion estimation and interpolation ----------------------------
        let mut gen_passes: [Vec<Pass>; 2] = [Vec::new(), Vec::new()];
        let mut interp_passes: [Vec<Pass>; 2] = [Vec::new(), Vec::new()];
        let mut interp_u: Vec<wgpu::Buffer> = Vec::new();
        let mut hw: Option<HwFlow> = None;
        if multiplier > 1 {
            let fine = match settings.flow_quality {
                FlowQuality::Quality => 0,
                FlowQuality::Balanced => 1,
                FlowQuality::Performance => 1,
            };
            // Pyramid sizes: level 0 is half the input resolution.
            let mut sizes = vec![(in_size.0.div_ceil(2).max(1), in_size.1.div_ceil(2).max(1))];
            while sizes.len() < 7 && sizes.last().unwrap().0 > 96 && sizes.last().unwrap().1 > 48 {
                let (w, h) = *sizes.last().unwrap();
                sizes.push((w.div_ceil(2), h.div_ceil(2)));
            }
            let fine = fine.min(sizes.len() - 1);
            let coarsest = sizes.len() - 1;
            #[cfg(any(target_os = "linux", windows))]
            let engine = match (settings.hardware_flow, gpu.nvof) {
                (true, Some(caps)) => match nvof::NvOf::new(&gpu.device, caps, sizes[0], settings.flow_quality) {
                    Ok(e) => {
                        log::info!("using the NVIDIA optical flow engine");
                        Some(e)
                    }
                    Err(e) => {
                        log::warn!("optical flow engine unavailable, using shaders: {e:#}");
                        None
                    }
                },
                (true, None) => {
                    log::warn!("this graphics card or driver has no optical flow engine; using shaders");
                    None
                }
                _ => None,
            };
            #[cfg(not(any(target_os = "linux", windows)))]
            let engine: Option<()> = None;
            // The engine gives one vector per 4x4 block of level 0.
            let fine = if engine.is_some() { 0 } else { fine };
            let pyr: Vec<Vec<wgpu::TextureView>> = (0..2)
                .map(|r| sizes.iter().enumerate().map(|(l, &s)| view(&tex(d, &format!("pyr{r}_{l}"), s, F::R32Float))).collect())
                .collect();
            let grid = |l: usize| (sizes[l].0.div_ceil(BLOCK), sizes[l].1.div_ceil(BLOCK));
            // [direction][level] -> (search output, median output)
            let flows: Vec<Vec<(wgpu::TextureView, wgpu::TextureView)>> = (0..2)
                .map(|dir| {
                    (0..sizes.len())
                        .map(|l| (view(&tex(d, &format!("flow{dir}_{l}a"), grid(l), F::Rgba16Float)), view(&tex(d, &format!("flow{dir}_{l}b"), grid(l), F::Rgba16Float))))
                        .collect()
                })
                .collect();
            let dummy = view(&tex(d, "dummy", (1, 1), F::Rgba16Float));

            let luma_u = uniform(d, &SizeParams { src: [in_size.0, in_size.1], dst: [sizes[0].0, sizes[0].1] });
            let down_u: Vec<_> = (1..sizes.len()).map(|l| uniform(d, &SizeParams { src: [sizes[l - 1].0, sizes[l - 1].1], dst: [sizes[l].0, sizes[l].1] })).collect();
            let flow_u: Vec<_> = (0..sizes.len())
                .map(|l| {
                    let g = grid(l);
                    let pg = if l < coarsest { grid(l + 1) } else { (1, 1) };
                    uniform(d, &FlowParams {
                        level_size: [sizes[l].0 as i32, sizes[l].1 as i32],
                        grid_size: [g.0 as i32, g.1 as i32],
                        parent_grid: [pg.0 as i32, pg.1 as i32],
                        coarse: (l == coarsest) as u32,
                        radius: 6,
                        lambda: 0.004,
                        refine_steps: if settings.flow_quality == FlowQuality::Performance { 1 } else { 3 },
                        pad: [0; 2],
                    })
                })
                .collect();
            let med_u: Vec<_> = (0..sizes.len()).map(|l| uniform(d, &MedianParams { level: [sizes[l].0 as i32, sizes[l].1 as i32], grid: [grid(l).0 as i32, grid(l).1 as i32] })).collect();
            let gf = grid(fine);
            interp_u = (1..multiplier)
                .map(|i| uniform(d, &InterpParams {
                    out_size: [out_size.0 as f32, out_size.1 as f32],
                    level_size: [sizes[fine].0 as f32, sizes[fine].1 as f32],
                    grid_size: [gf.0 as f32, gf.1 as f32],
                    t: i as f32 / multiplier as f32,
                    sigma: 2.0 * (out_size.0 as f32 / sizes[fine].0 as f32),
                    debug: settings.debug_flow as u32,
                    keep_static: settings.keep_hud_sharp as u32,
                    pad: [0; 2],
                }))
                .collect();

            if let Some(engine) = engine {
                let pitch = sizes[0].0.div_ceil(4) * 4;
                let g0 = grid(0);
                let buf = |label: &str, size: u64, usage: wgpu::BufferUsages| {
                    let b = d.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false });
                    // Written once so wgpu treats the contents as initialised and
                    // never clears what the optical flow engine copies in.
                    gpu.queue.write_buffer(&b, 0, &vec![0u8; size as usize]);
                    b
                };
                let luma = buf("of luma", (pitch * sizes[0].1) as u64, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST);
                let out_fwd = buf("of fwd", (g0.0 * g0.1 * 4) as u64, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
                let out_bwd = buf("of bwd", (g0.0 * g0.1 * 4) as u64, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
                let pack_u = uniform(d, &PackParams { size: [sizes[0].0, sizes[0].1], pitch_words: pitch / 4, pad: 0 });
                let unpack_u = uniform(d, &UnpackParams { grid: [g0.0, g0.1], pad: [0; 2] });
                let mut pre: [Vec<Pass>; 2] = [Vec::new(), Vec::new()];
                let mut post: [Vec<Pass>; 2] = [Vec::new(), Vec::new()];
                for s in 0..2 {
                    pre[s].push(Pass {
                        kernel: K_LUMA,
                        bind: kernels[K_LUMA].bind(d, &[input_view.as_binding(), pyr[s][0].as_binding(), luma_u.as_entire_binding()]),
                        groups: groups(sizes[0].0, sizes[0].1),
                    });
                    pre[s].push(Pass {
                        kernel: K_PACK,
                        bind: kernels[K_PACK].bind(d, &[pyr[s][0].as_binding(), luma.as_entire_binding(), pack_u.as_entire_binding()]),
                        groups: groups(pitch / 4, sizes[0].1),
                    });
                    for (dir, src) in [&out_fwd, &out_bwd].into_iter().enumerate() {
                        post[s].push(Pass {
                            kernel: K_UNPACK,
                            bind: kernels[K_UNPACK].bind(d, &[src.as_entire_binding(), flows[dir][0].1.as_binding(), unpack_u.as_entire_binding()]),
                            groups: groups(g0.0, g0.1),
                        });
                    }
                }
                #[cfg(any(target_os = "linux", windows))]
                {
                    hw = Some(HwFlow { engine, luma, out_fwd, out_bwd, pre, post });
                }
                #[cfg(not(any(target_os = "linux", windows)))]
                {
                    let _ = (engine, luma, out_fwd, out_bwd, pre, post);
                }
            }
            for s in 0..2 {
                let prev = 1 - s;
                let mut v = Vec::new();
                // Pyramid of the new frame (slot s).
                v.push(Pass {
                    kernel: K_LUMA,
                    bind: kernels[K_LUMA].bind(d, &[input_view.as_binding(), pyr[s][0].as_binding(), luma_u.as_entire_binding()]),
                    groups: groups(sizes[0].0, sizes[0].1),
                });
                for l in 1..sizes.len() {
                    v.push(Pass {
                        kernel: K_DOWN,
                        bind: kernels[K_DOWN].bind(d, &[pyr[s][l - 1].as_binding(), pyr[s][l].as_binding(), down_u[l - 1].as_entire_binding()]),
                        groups: groups(sizes[l].0, sizes[l].1),
                    });
                }
                // Flow in both directions, coarse to fine.
                for dir in 0..2 {
                    let (a, b) = if dir == 0 { (prev, s) } else { (s, prev) };
                    for l in (fine..=coarsest).rev() {
                        let parent = if l == coarsest { &dummy } else { &flows[dir][l + 1].1 };
                        let g = grid(l);
                        v.push(Pass {
                            kernel: K_FLOW,
                            bind: kernels[K_FLOW].bind(d, &[pyr[a][l].as_binding(), pyr[b][l].as_binding(), parent.as_binding(), flows[dir][l].0.as_binding(), flow_u[l].as_entire_binding()]),
                            groups: groups(g.0, g.1),
                        });
                        v.push(Pass {
                            kernel: K_MEDIAN,
                            bind: kernels[K_MEDIAN].bind(d, &[pyr[a][l].as_binding(), pyr[b][l].as_binding(), flows[dir][l].0.as_binding(), flows[dir][l].1.as_binding(), med_u[l].as_entire_binding()]),
                            groups: groups(g.0, g.1),
                        });
                    }
                }
                // In-between frames from the upscaled previous and current frames.
                for (i, u) in interp_u.iter().enumerate() {
                    interp_passes[s].push(Pass {
                        kernel: K_INTERP,
                        bind: kernels[K_INTERP].bind(d, &[
                            real_views[prev].as_binding(),
                            real_views[s].as_binding(),
                            flows[0][fine].1.as_binding(),
                            flows[1][fine].1.as_binding(),
                            interp_views[i].as_binding(),
                            u.as_entire_binding(),
                            wgpu::BindingResource::Sampler(&sampler),
                        ]),
                        groups: og,
                    });
                }
                gen_passes[s] = v;
            }
        }

        Processor {
            kernels,
            in_size,
            out_size,
            input,
            real,
            interp,
            real_views,
            interp_views,
            upscale_passes,
            gen_passes,
            interp_passes,
            interp_u,
            slot: 1,
            have_prev: false,
            multiplier,
            per_capture: multiplier,
            written_for: multiplier,
            signature: None,
            scene_cuts: 0,
            hw,
        }
    }

    /// The texture to copy each captured frame into before [`Processor::process`].
    pub fn input(&self) -> &wgpu::Texture {
        &self.input
    }

    /// Upload a tightly or loosely packed 4-bytes-per-pixel frame.
    /// It also checks for a scene cut: frames are never blended across one.
    pub fn upload(&mut self, queue: &wgpu::Queue, data: &[u8], bytes_per_row: u32) {
        if self.multiplier > 1 {
            let sig = Signature::of(data, bytes_per_row, self.in_size);
            if self.signature.as_ref().is_some_and(|old| old.is_cut(&sig)) {
                self.have_prev = false;
                self.scene_cuts += 1;
            }
            self.signature = Some(sig);
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.input, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(self.in_size.1) },
            wgpu::Extent3d { width: self.in_size.0, height: self.in_size.1, depth_or_array_layers: 1 },
        );
    }

    /// Records the work for the frame currently in [`Processor::input`].
    /// Returns how many frames are now ready to show, in order, via [`Processor::frame`].
    pub fn process(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder) -> u32 {
        self.slot = 1 - self.slot;
        let s = self.slot;
        let generate = self.multiplier > 1;
        let per = self.per_capture;
        if per != self.written_for {
            // InterpParams.t sits after three vec2<f32>.
            for (i, u) in self.interp_u.iter().enumerate().take(per as usize - 1) {
                gpu.queue.write_buffer(u, 24, bytemuck::bytes_of(&((i + 1) as f32 / per as f32)));
            }
            self.written_for = per;
        }
        let interps = (per as usize).saturating_sub(1);
        if let Some(hw) = self.hw.as_mut() {
            // Upscale and pack luma, submit, let the optical flow engine run,
            // then unpack and interpolate in the caller's encoder.
            let mut pre = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("freeframe pre") });
            run_passes(&self.kernels, &mut pre, self.upscale_passes[s].iter().chain(hw.pre[s].iter()));
            gpu.queue.submit(Some(pre.finish()));
            #[cfg(any(target_os = "linux", windows))]
            let ok = match hw.engine.run(&hw.luma, s, self.have_prev, &hw.out_fwd, &hw.out_bwd) {
                Ok(()) => true,
                Err(e) => {
                    log::warn!("optical flow engine failed: {e:#}");
                    false
                }
            };
            #[cfg(not(any(target_os = "linux", windows)))]
            let ok = false;
            let count = if ok && self.have_prev && per > 1 {
                run_passes(&self.kernels, encoder, hw.post[s].iter().chain(self.interp_passes[s][..interps].iter()));
                per
            } else {
                1
            };
            self.have_prev = ok;
            return count;
        }
        let mut passes: Vec<&Pass> = self.upscale_passes[s].iter().collect();
        if generate {
            // The pyramid must be built even for the first frame, so the next
            // frame has something to compare against.
            let gp = &self.gen_passes[s];
            if self.have_prev && per > 1 {
                passes.extend(gp.iter());
                passes.extend(self.interp_passes[s][..interps].iter());
            } else {
                passes.extend(gp.iter().filter(|p| p.kernel == K_LUMA || p.kernel == K_DOWN));
            }
        }
        run_passes(&self.kernels, encoder, passes.into_iter());
        let count = if generate && self.have_prev && per > 1 { per } else { 1 };
        self.have_prev = true;
        count
    }

    /// The most frames this processor can show per captured frame.
    pub fn max_per_capture(&self) -> u32 {
        self.multiplier
    }

    /// Show `n` frames per captured frame from now on (clamped to
    /// 1..=[`Processor::max_per_capture`]); used by the automatic mode.
    pub fn set_per_capture(&mut self, n: u32) {
        self.per_capture = n.clamp(1, self.multiplier.max(1));
    }

    pub fn per_capture(&self) -> u32 {
        self.per_capture
    }

    /// True when motion is estimated on the NVIDIA optical flow engine.
    pub fn uses_hardware_flow(&self) -> bool {
        self.hw.is_some()
    }

    /// Frame `i` of the last [`Processor::process`] call: generated frames first,
    /// then the real (upscaled) frame last.
    pub fn frame(&self, i: u32, count: u32) -> &wgpu::TextureView {
        if i + 1 >= count {
            &self.real_views[self.slot]
        } else {
            &self.interp_views[i as usize]
        }
    }

    pub fn frame_texture(&self, i: u32, count: u32) -> &wgpu::Texture {
        if i + 1 >= count {
            &self.real[self.slot]
        } else {
            &self.interp[i as usize]
        }
    }

    /// Forget the previous frame (for example after a scene cut or a resize).
    pub fn reset_history(&mut self) {
        self.have_prev = false;
    }
}

fn run_passes<'a>(kernels: &[Kernel], encoder: &mut wgpu::CommandEncoder, passes: impl Iterator<Item = &'a Pass>) {
    let mut cp = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("freeframe"), timestamp_writes: None });
    for p in passes {
        cp.set_pipeline(&kernels[p.kernel].pipeline);
        cp.set_bind_group(0, &p.bind, &[]);
        cp.dispatch_workgroups(p.groups.0, p.groups.1, 1);
    }
}

/// Reads an rgba8 texture back to the CPU (for tools and tests).
pub fn read_rgba(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
    let (w, h) = (texture.width(), texture.height());
    let row = (w * 4).div_ceil(256) * 256;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    gpu.queue.submit(Some(enc.finish()));
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok();
    let data = slice.get_mapped_range().expect("map readback buffer");
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let start = (y * row) as usize;
        out.extend_from_slice(&data[start..start + (w * 4) as usize]);
    }
    drop(data);
    buf.unmap();
    out
}
