//! GPU renderer: background, compute particles, SDF UI primitives, text,
//! HDR bloom chain and final composite (with glitch / scanlines / vignette).
#![allow(dead_code)]

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::fonts::TextSystem;

pub const SDF_FLAG_GRAD_V: u32 = 1;
pub const SDF_FLAG_GRAD_H: u32 = 2;
pub const SDF_FLAG_ARC: u32 = 4;
pub const SDF_FLAG_GLOW_BOX: u32 = 8;
pub const SDF_FLAG_GLOW_RADIAL: u32 = 16;
/// Rotated box: `rect` is the axis-aligned bounding box, the real half extents
/// are passed in params2.yz (used by rotated lines / icons).
pub const SDF_FLAG_ROT_BOX: u32 = 32;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct SdfInst {
    pub rect: [f32; 4],
    pub fill: [f32; 4],
    pub fill2: [f32; 4],
    pub border: [f32; 4],
    pub params: [f32; 4],
    pub params2: [f32; 4],
    pub clip: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, Default)]
pub struct TextInst {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub clip: [f32; 4],
}

/// Draw list split into up to three layers (0 = main UI, 1 = modal, 2 = toasts).
/// Each layer is rendered as: SDF alpha -> text -> additive glows, so a higher
/// layer always covers everything below it.
#[derive(Default)]
pub struct DrawList {
    pub sdf: Vec<SdfInst>,
    pub sdf_add: Vec<SdfInst>,
    pub text: Vec<TextInst>,
    mark: [[usize; 3]; 4],
    pub layers_used: usize,
}

impl DrawList {
    pub fn clear(&mut self) {
        self.sdf.clear();
        self.sdf_add.clear();
        self.text.clear();
        self.mark = [[0; 3]; 4];
        self.layers_used = 1;
    }

    /// Begin a new layer (must be called with increasing values: 1, 2, ...).
    pub fn set_layer(&mut self, layer: usize) {
        if layer < 4 {
            self.mark[layer] = [self.sdf.len(), self.sdf_add.len(), self.text.len()];
            self.layers_used = self.layers_used.max(layer + 1);
        }
    }

    /// Index ranges (sdf, sdf_add, text) for a layer.
    pub fn ranges_for(&self, layer: usize) -> [(usize, usize); 3] {
        let start_for = |l: usize, stream: usize| -> usize {
            if l == 0 {
                0
            } else if l >= self.layers_used {
                match stream {
                    0 => self.sdf.len(),
                    1 => self.sdf_add.len(),
                    _ => self.text.len(),
                }
            } else {
                self.mark[l][stream]
            }
        };
        [
            (start_for(layer, 0), start_for(layer + 1, 0)),
            (start_for(layer, 1), start_for(layer + 1, 1)),
            (start_for(layer, 2), start_for(layer + 1, 2)),
        ]
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct Globals {
    viewport: [f32; 2],
    time: f32,
    scale: f32,
    phys: [f32; 2],
    bloom: f32,
    glitch: f32,
    dim: f32,
    _pad0: f32,
    mouse: [f32; 2],
    /// Localized title-bar pixel-glitch: x = intensity 0..1, y = region width
    /// in logical px, z = region height in logical px, w = reserved.
    fx: [f32; 4],
    /// Ambient local glitch rect [x, y, w, h] in logical pixels.
    fx2: [f32; 4],
    /// Ambient local glitch params [intensity, progress, seed, 0].
    fx3: [f32; 4],
    /// One-shot CRT params [envelope, progress, mode (0 title / 1 full), seed].
    crt: [f32; 4],
    /// CRT region rect [x, y, w, h] in logical pixels.
    crt_rect: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuParticle {
    pos: [f32; 2],
    vel: [f32; 2],
    life: f32,
    max_life: f32,
    seed: f32,
    kind: f32,
    col: f32,
    size: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct PParams {
    dt: f32,
    time: f32,
    mouse_active: f32,
    pad0: f32,
    mouse: [f32; 2],
    pad1: [f32; 2],
    burst0: [f32; 4],
    burst0b: [f32; 4],
    burst1: [f32; 4],
    burst1b: [f32; 4],
}

pub const PARTICLE_TOTAL: u32 = 8192;
const BURST0: usize = 5120;
const BURST1: usize = 6656;
const SLOT: usize = 1536;

#[derive(Clone, Debug)]
pub struct BurstRequest {
    pub x: f32,
    pub y: f32,
    pub count: u32,
    pub power: f32,
    /// 0 cyan, 1 magenta, 2 acid, 3 white
    pub color: f32,
    pub radius: f32,
}

pub struct FrameInfo<'a> {
    pub time: f32,
    pub dt: f32,
    pub mouse: [f32; 2],
    pub mouse_active: bool,
    pub glitch: f32,
    /// Localized title-bar pixel-glitch: [intensity, region_w, region_h, reserved].
    pub fx: [f32; 4],
    /// Ambient local glitch rect [x, y, w, h] (logical px) and params.
    pub fx2: [f32; 4],
    pub fx3: [f32; 4],
    /// One-shot CRT params + region rect.
    pub crt: [f32; 4],
    pub crt_rect: [f32; 4],
    pub bloom: f32,
    pub dim: f32,
    pub bursts: &'a [BurstRequest],
}

#[derive(Clone, Debug)]
pub struct GpuInfo {
    pub name: String,
    pub backend: String,
}

struct BloomLevel {
    size: (u32, u32),
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
    _tmp_tex: wgpu::Texture,
    tmp_view: wgpu::TextureView,
    bg_h: wgpu::BindGroup,
    bg_v: wgpu::BindGroup,
}

const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const BLOOM_LEVELS: usize = 4;

pub struct Gfx {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pub scale: f32,
    pub phys_w: u32,
    pub phys_h: u32,
    pub info: GpuInfo,
    pub has_surface: bool,

    globals: Globals,
    globals_buf: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    sampler: wgpu::Sampler,

    hdr_tex: wgpu::Texture,
    hdr_view: wgpu::TextureView,
    bloom_levels: Vec<BloomLevel>,
    bright_bg: wgpu::BindGroup,
    composite_bg: wgpu::BindGroup,

    bg_pipeline: wgpu::RenderPipeline,
    sdf_pipeline: wgpu::RenderPipeline,
    sdf_add_pipeline: wgpu::RenderPipeline,
    text_pipeline: wgpu::RenderPipeline,
    particle_pipeline: wgpu::RenderPipeline,
    particle_compute: wgpu::ComputePipeline,
    particle_compute_bg: wgpu::BindGroup,
    particle_render_bg: wgpu::BindGroup,
    pparams_buf: wgpu::Buffer,
    _particle_buf: wgpu::Buffer,

    bright_pipeline: wgpu::RenderPipeline,
    blur_h_pipeline: wgpu::RenderPipeline,
    blur_v_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,

    sdf_buf: wgpu::Buffer,
    sdf_cap: u64,
    sdf_add_buf: wgpu::Buffer,
    sdf_add_cap: u64,
    text_buf: wgpu::Buffer,
    text_cap: u64,
    atlas_bg: wgpu::BindGroup,
    blur_bgl: wgpu::BindGroupLayout,
    composite_bgl: wgpu::BindGroupLayout,
}

fn make_particles() -> Vec<GpuParticle> {
    let mut rng: u32 = 0x1357_9BDF;
    let mut next = || -> f32 {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        ((rng >> 8) as f32) / 16_777_216.0
    };
    let mut v = Vec::with_capacity(PARTICLE_TOTAL as usize);
    for i in 0..PARTICLE_TOTAL as usize {
        if i < 4096 {
            v.push(GpuParticle {
                pos: [next() * 1920.0, next() * 1080.0],
                vel: [0.0, 0.0],
                life: 0.0,
                max_life: 0.0,
                seed: next().max(0.001),
                kind: 0.0,
                col: if next() > 0.74 { 1.0 } else { 0.0 },
                size: 1.1 + next() * 2.0,
            });
        } else if i < BURST0 {
            v.push(GpuParticle {
                pos: [next() * 1920.0, next() * 1080.0],
                vel: [0.0, 0.0],
                life: 0.0,
                max_life: 0.0,
                seed: next().max(0.001),
                kind: 1.0,
                col: 0.0,
                size: 1.0,
            });
        } else {
            v.push(GpuParticle {
                pos: [-5000.0, -5000.0],
                vel: [0.0, 0.0],
                life: 0.0,
                max_life: 0.0,
                seed: next().max(0.001),
                kind: 2.0,
                col: 0.0,
                size: 2.0,
            });
        }
    }
    v
}

fn make_inst_buf(device: &wgpu::Device, cap: u64, label: &str) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: cap,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_target(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat, label: &str) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn tex_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("tex-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

fn tex_bg(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, view: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tex-bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(view),
            },
        ],
    })
}

impl Gfx {
    /// Creates the renderer and the text system (which owns the glyph atlas).
    pub fn new(window: Arc<Window>) -> Result<(Self, TextSystem), String> {
        // Direct3D 12 first (native on Windows), then Vulkan.
        let mut candidates: Vec<wgpu::Backends> = vec![wgpu::Backends::DX12, wgpu::Backends::VULKAN];
        match std::env::var("WSM_BACKEND").as_deref() {
            Ok("dx12") => candidates = vec![wgpu::Backends::DX12],
            Ok("vulkan") => candidates = vec![wgpu::Backends::VULKAN],
            Ok("gl") => candidates = vec![wgpu::Backends::GL],
            _ => {}
        }
        let mut chosen: Option<(wgpu::Instance, wgpu::Surface<'static>, wgpu::Adapter)> = None;
        let mut last_err = String::new();
        for backends in candidates {
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends,
                flags: wgpu::InstanceFlags::default(),
                backend_options: Default::default(),
            });
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(e) => {
                    last_err = format!("创建渲染表面失败: {e}");
                    continue;
                }
            };
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })) {
                Some(adapter) => {
                    chosen = Some((instance, surface, adapter));
                    break;
                }
                None => {
                    last_err = format!("{backends:?}: 没有兼容的适配器");
                }
            }
        }
        let (_instance, surface, adapter) = chosen
            .ok_or_else(|| format!("找不到可用的 GPU 适配器（DX12 / Vulkan）{last_err}"))?;

        let info_raw = adapter.get_info();
        let info = GpuInfo {
            name: info_raw.name.clone(),
            backend: format!("{:?}", info_raw.backend),
        };
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("wsm-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|e| format!("创建设备失败: {e}"))?;
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let size = window.inner_size();
        let w = size.width.max(64);
        let h = size.height.max(64);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format,
            width: w,
            height: h,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear-clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        // ---- bind group layouts ----
        let globals_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals-bgl"),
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
        let atlas_bgl = tex_bgl(&device);
        let blur_bgl = tex_bgl(&device);
        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("composite-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pcompute_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle-compute-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let particle_storage_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle-storage-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        // ---- uniform buffers ----
        let globals = Globals::default();
        let globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("globals"),
            contents: bytemuck::bytes_of(&globals),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals-bg"),
            layout: &globals_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buf.as_entire_binding(),
            }],
        });
        let pparams_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pparams"),
            contents: bytemuck::bytes_of(&PParams::default()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let particles = make_particles();
        let particle_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("particles"),
            contents: bytemuck::cast_slice(&particles),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let particle_compute_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle-compute-bg"),
            layout: &pcompute_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pparams_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: particle_buf.as_entire_binding(),
                },
            ],
        });
        let particle_render_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle-render-bg"),
            layout: &particle_storage_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: particle_buf.as_entire_binding(),
            }],
        });

        // ---- shader modules ----
        let sdf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sdf"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("sdf.wgsl"))),
        });
        let text_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("text"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("text.wgsl"))),
        });
        let bg_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bg"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("bg.wgsl"))),
        });
        let particle_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particles"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("particles.wgsl"))),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("post.wgsl"))),
        });

        let alpha_blend = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        });
        let additive_blend = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        });

        let sdf_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sdf-layout"),
            bind_group_layouts: &[&globals_bgl],
            push_constant_ranges: &[],
        });
        let make_sdf_pipeline = |blend: Option<wgpu::BlendState>, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&sdf_layout),
                vertex: wgpu::VertexState {
                    module: &sdf_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<SdfInst>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &[
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 3 },
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 4 },
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 80, shader_location: 5 },
                        ],
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &sdf_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let sdf_pipeline = make_sdf_pipeline(alpha_blend, "sdf-alpha");
        let sdf_add_pipeline = make_sdf_pipeline(additive_blend, "sdf-add");

        let text_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("text-layout"),
            bind_group_layouts: &[&globals_bgl, &atlas_bgl],
            push_constant_ranges: &[],
        });
        let text_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("text-pipeline"),
            layout: Some(&text_layout),
            vertex: wgpu::VertexState {
                module: &text_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TextInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &text_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: alpha_blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let bg_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bg-layout"),
            bind_group_layouts: &[&globals_bgl],
            push_constant_ranges: &[],
        });
        let bg_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("bg-pipeline"),
            layout: Some(&bg_layout),
            vertex: wgpu::VertexState {
                module: &bg_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &bg_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let particle_compute_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("particle-compute-layout"),
            bind_group_layouts: &[&pcompute_bgl],
            push_constant_ranges: &[],
        });
        let particle_compute = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("particle-compute"),
            layout: Some(&particle_compute_layout),
            module: &particle_shader,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let particle_render_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("particle-render-layout"),
            bind_group_layouts: &[&globals_bgl, &particle_storage_bgl],
            push_constant_ranges: &[],
        });
        let particle_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("particle-render"),
            layout: Some(&particle_render_layout),
            vertex: wgpu::VertexState {
                module: &particle_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &particle_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: additive_blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        // ---- post processing pipelines ----
        let blur_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blur-layout"),
            bind_group_layouts: &[&blur_bgl],
            push_constant_ranges: &[],
        });
        let composite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("composite"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("composite.wgsl"))),
        });
        let make_post = |module: &wgpu::ShaderModule, entry: &str, label: &str, layout: &wgpu::PipelineLayout, blend: Option<wgpu::BlendState>, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let bright_pipeline = make_post(&post_shader, "fs_bright", "bright", &blur_layout, None, HDR_FORMAT);
        let blur_h_pipeline = make_post(&post_shader, "fs_blur_h", "blur-h", &blur_layout, None, HDR_FORMAT);
        let blur_v_pipeline = make_post(&post_shader, "fs_blur_v", "blur-v", &blur_layout, None, HDR_FORMAT);
        let composite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("composite-layout"),
            bind_group_layouts: &[&globals_bgl, &composite_bgl],
            push_constant_ranges: &[],
        });
        let composite_pipeline = make_post(&composite_shader, "fs_composite", "composite", &composite_layout, None, format);
        // ---- text system + atlas bind group ----
        let mut text_sys = TextSystem::new(&device);
        text_sys.scale = window.scale_factor() as f32;
        let atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas-bg"),
            layout: &atlas_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&text_sys.view),
                },
            ],
        });
        // The text pipeline layout expects the globals group first; store atlas group
        // by keeping it in a Box to avoid a permanently growing struct declaration.

        // ---- dynamic instance buffers ----
        let sdf_cap = 64 * 1024u64;
        let text_cap = 64 * 1024u64;
        let sdf_buf = make_inst_buf(&device, sdf_cap, "sdf-inst");
        let sdf_add_buf = make_inst_buf(&device, sdf_cap, "sdf-add-inst");
        let text_buf = make_inst_buf(&device, text_cap, "text-inst");

        // ---- HDR + bloom targets (placeholder sizes; resized right away) ----
        let (hdr_tex, hdr_view) = create_target(&device, w, h, HDR_FORMAT, "hdr");
        let dummy_bg = tex_bg(&device, &blur_bgl, &sampler, &hdr_view);
        let dummy_bg2 = tex_bg(&device, &blur_bgl, &sampler, &hdr_view);

        let mut gfx = Self {
            device,
            queue,
            surface,
            config,
            scale: window.scale_factor() as f32,
            phys_w: w,
            phys_h: h,
            info,
            has_surface: true,
            globals,
            globals_buf,
            globals_bg,
            sampler,
            hdr_tex,
            hdr_view,
            bloom_levels: Vec::new(),
            bright_bg: dummy_bg,
            composite_bg: dummy_bg2,
            bg_pipeline,
            sdf_pipeline,
            sdf_add_pipeline,
            text_pipeline,
            particle_pipeline,
            particle_compute,
            particle_compute_bg,
            particle_render_bg,
            pparams_buf,
            _particle_buf: particle_buf,
            bright_pipeline,
            blur_h_pipeline,
            blur_v_pipeline,
            composite_pipeline,
            sdf_buf,
            sdf_cap,
            sdf_add_buf,
            sdf_add_cap: sdf_cap,
            text_buf,
            text_cap,
            atlas_bg,
            blur_bgl,
            composite_bgl,
        };
        gfx.rebuild_targets();
        Ok((gfx, text_sys))
    }

    fn rebuild_targets(&mut self) {
        let d = &self.device;
        let (w, h) = (self.phys_w.max(1), self.phys_h.max(1));
        let (hdr_tex, hdr_view) = create_target(d, w, h, HDR_FORMAT, "hdr");
        let mut levels: Vec<BloomLevel> = Vec::new();
        for i in 0..BLOOM_LEVELS {
            let shift = (i + 1) as u32;
            let lw = (w >> shift).max(1);
            let lh = (h >> shift).max(1);
            let (tex, view) = create_target(d, lw, lh, HDR_FORMAT, "bloom");
            let (tmp_tex, tmp_view) = create_target(d, lw, lh, HDR_FORMAT, "bloom-tmp");
            // Level 0 is first written by the bright pass, so its horizontal blur
            // must read level 0 itself (previously it read the raw HDR scene, which
            // made every bright element bloom regardless of the threshold).
            let src_view = if i == 0 { &view } else { &levels[i - 1].view };
            let bg_h = tex_bg(d, &self.blur_bgl, &self.sampler, src_view);
            let bg_v = tex_bg(d, &self.blur_bgl, &self.sampler, &tmp_view);
            levels.push(BloomLevel {
                size: (lw, lh),
                _tex: tex,
                view,
                _tmp_tex: tmp_tex,
                tmp_view,
                bg_h,
                bg_v,
            });
        }
        let composite_bg = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("composite-bg"),
            layout: &self.composite_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&hdr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&levels[0].view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&levels[1].view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&levels[2].view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&levels[3].view),
                },
            ],
        });
        self.bright_bg = tex_bg(d, &self.blur_bgl, &self.sampler, &hdr_view);
        self.hdr_tex = hdr_tex;
        self.hdr_view = hdr_view;
        self.bloom_levels = levels;
        self.composite_bg = composite_bg;
    }

    pub fn resize(&mut self, phys_w: u32, phys_h: u32, scale: f32) {
        self.scale = scale.max(0.25);
        let w = phys_w.max(64);
        let h = phys_h.max(64);
        if self.config.width != w || self.config.height != h {
            self.config.width = w;
            self.config.height = h;
            self.phys_w = w;
            self.phys_h = h;
            self.surface.configure(&self.device, &self.config);
            self.rebuild_targets();
        }
    }

    /// Logical viewport size (physical pixels divided by the scale factor).
    pub fn logical_size(&self) -> (f32, f32) {
        (self.phys_w as f32 / self.scale, self.phys_h as f32 / self.scale)
    }

    fn ensure_buf(device: &wgpu::Device, buf: &mut wgpu::Buffer, cap: &mut u64, needed: u64, label: &str) {
        if needed > *cap {
            let new_cap = (needed * 3 / 2 + 4096).next_power_of_two();
            *buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: new_cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *cap = new_cap;
        }
    }

    fn update_frame(&mut self, text: &mut TextSystem, dl: &DrawList, frame: &FrameInfo) {
        let vp = self.logical_size();
        self.globals = Globals {
            viewport: [vp.0, vp.1],
            time: frame.time,
            scale: self.scale,
            phys: [self.phys_w as f32, self.phys_h as f32],
            bloom: frame.bloom,
            glitch: frame.glitch,
            dim: frame.dim,
            _pad0: 0.0,
            fx: frame.fx,
            fx2: frame.fx2,
            fx3: frame.fx3,
            crt: frame.crt,
            crt_rect: frame.crt_rect,
            mouse: frame.mouse,
        };
        self.queue
            .write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&self.globals));

        let mut pp = PParams {
            dt: frame.dt,
            time: frame.time,
            mouse_active: if frame.mouse_active { 1.0 } else { 0.0 },
            pad0: 0.0,
            mouse: frame.mouse,
            pad1: [0.0, 0.0],
            burst0: [0.0; 4],
            burst0b: [1.0, 0.0, 4.0, 0.0],
            burst1: [0.0; 4],
            burst1b: [1.0, 0.0, 4.0, 0.0],
        };
        if let Some(b) = frame.bursts.first() {
            pp.burst0 = [b.x, b.y, (b.count as usize).min(SLOT) as f32, (frame.time * 977.0).fract() * 100.0 + 1.0];
            pp.burst0b = [b.power, b.color, b.radius, 0.0];
        }
        if let Some(b) = frame.bursts.get(1) {
            pp.burst1 = [b.x, b.y, (b.count as usize).min(SLOT) as f32, (frame.time * 613.0).fract() * 100.0 + 7.0];
            pp.burst1b = [b.power, b.color, b.radius, 0.0];
        }
        // Touch the pool constants so they stay in sync with the shader.
        let _ = (BURST0, BURST1, SLOT);
        self.queue
            .write_buffer(&self.pparams_buf, 0, bytemuck::bytes_of(&pp));

        text.upload(&self.queue);

        let d = &self.device;
        let sdf_bytes = bytemuck::cast_slice::<SdfInst, u8>(&dl.sdf);
        Self::ensure_buf(d, &mut self.sdf_buf, &mut self.sdf_cap, sdf_bytes.len() as u64, "sdf-inst");
        if !sdf_bytes.is_empty() {
            self.queue.write_buffer(&self.sdf_buf, 0, sdf_bytes);
        }
        let add_bytes = bytemuck::cast_slice::<SdfInst, u8>(&dl.sdf_add);
        Self::ensure_buf(d, &mut self.sdf_add_buf, &mut self.sdf_add_cap, add_bytes.len() as u64, "sdf-add-inst");
        if !add_bytes.is_empty() {
            self.queue.write_buffer(&self.sdf_add_buf, 0, add_bytes);
        }
        let text_bytes = bytemuck::cast_slice::<TextInst, u8>(&dl.text);
        Self::ensure_buf(d, &mut self.text_buf, &mut self.text_cap, text_bytes.len() as u64, "text-inst");
        if !text_bytes.is_empty() {
            self.queue.write_buffer(&self.text_buf, 0, text_bytes);
        }
    }

    fn scissor_for(&self, clip: [f32; 4]) -> (u32, u32, u32, u32) {
        let s = self.scale;
        let x0 = (clip[0] * s).floor().max(0.0) as i64;
        let y0 = (clip[1] * s).floor().max(0.0) as i64;
        let x1 = ((clip[0] + clip[2]) * s).ceil().min(self.phys_w as f32) as i64;
        let y1 = ((clip[1] + clip[3]) * s).ceil().min(self.phys_h as f32) as i64;
        let x = x0.clamp(0, (self.phys_w as i64 - 1).max(0)) as u32;
        let y = y0.clamp(0, (self.phys_h as i64 - 1).max(0)) as u32;
        let w = (x1 - x0).clamp(1, (self.phys_w as i64 - x as i64).max(1)) as u32;
        let h = (y1 - y0).clamp(1, (self.phys_h as i64 - y as i64).max(1)) as u32;
        (x, y, w, h)
    }

    fn encode_scene(&self, text: &TextSystem, dl: &DrawList, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let _ = text;
        // Compute particles first.
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("particles-compute"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.particle_compute);
            cpass.set_bind_group(0, &self.particle_compute_bg, &[]);
            cpass.dispatch_workgroups(PARTICLE_TOTAL / 64, 1, 1);
        }

        // Scene pass: bg -> particles -> sdf alpha -> text -> sdf additive.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hdr-scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.hdr_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_viewport(0.0, 0.0, self.phys_w as f32, self.phys_h as f32, 0.0, 1.0);
            // Background
            pass.set_pipeline(&self.bg_pipeline);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.draw(0..3, 0..1);

            // Particles (additive)
            pass.set_pipeline(&self.particle_pipeline);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_bind_group(1, &self.particle_render_bg, &[]);
            pass.draw(0..6, 0..PARTICLE_TOTAL);

            // Layers: alpha SDF -> text -> additive glows, per layer.
            for layer in 0..dl.layers_used {
                let ranges = dl.ranges_for(layer);
                let (sdf_r, add_r, text_r) = (ranges[0], ranges[1], ranges[2]);

                // ---- SDF alpha runs ----
                if sdf_r.0 < sdf_r.1 {
                    pass.set_pipeline(&self.sdf_pipeline);
                    pass.set_bind_group(0, &self.globals_bg, &[]);
                    pass.set_vertex_buffer(0, self.sdf_buf.slice(..));
                    let mut start = sdf_r.0;
                    let mut cur = dl.sdf[start].clip;
                    for i in (start + 1)..=sdf_r.1 {
                        if i == sdf_r.1 || dl.sdf[i].clip != cur {
                            let (x, y, w, h) = self.scissor_for(cur);
                            pass.set_scissor_rect(x, y, w, h);
                            pass.draw(0..6, start as u32..i as u32);
                            if i < sdf_r.1 {
                                start = i;
                                cur = dl.sdf[i].clip;
                            }
                        }
                    }
                }

                // ---- Text runs ----
                if text_r.0 < text_r.1 {
                    pass.set_pipeline(&self.text_pipeline);
                    pass.set_bind_group(0, &self.globals_bg, &[]);
                    pass.set_bind_group(1, &self.atlas_bg, &[]);
                    pass.set_vertex_buffer(0, self.text_buf.slice(..));
                    let mut start = text_r.0;
                    let mut cur = dl.text[start].clip;
                    for i in (start + 1)..=text_r.1 {
                        if i == text_r.1 || dl.text[i].clip != cur {
                            let (x, y, w, h) = self.scissor_for(cur);
                            pass.set_scissor_rect(x, y, w, h);
                            pass.draw(0..6, start as u32..i as u32);
                            if i < text_r.1 {
                                start = i;
                                cur = dl.text[i].clip;
                            }
                        }
                    }
                }

                // ---- SDF additive glows ----
                if add_r.0 < add_r.1 {
                    pass.set_pipeline(&self.sdf_add_pipeline);
                    pass.set_bind_group(0, &self.globals_bg, &[]);
                    pass.set_vertex_buffer(0, self.sdf_add_buf.slice(..));
                    let mut start = add_r.0;
                    let mut cur = dl.sdf_add[start].clip;
                    for i in (start + 1)..=add_r.1 {
                        if i == add_r.1 || dl.sdf_add[i].clip != cur {
                            let (x, y, w, h) = self.scissor_for(cur);
                            pass.set_scissor_rect(x, y, w, h);
                            pass.draw(0..6, start as u32..i as u32);
                            if i < add_r.1 {
                                start = i;
                                cur = dl.sdf_add[i].clip;
                            }
                        }
                    }
                }
            }
        }

        // Bloom chain.
        let run_post = |encoder: &mut wgpu::CommandEncoder, label: &str, pipeline: &wgpu::RenderPipeline, bg: &wgpu::BindGroup, target: &wgpu::TextureView| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bg, &[]);
            pass.draw(0..3, 0..1);
        };
        run_post(encoder, "bright", &self.bright_pipeline, &self.bright_bg, &self.bloom_levels[0].view);
        for (i, lvl) in self.bloom_levels.iter().enumerate() {
            let _ = i;
            run_post(encoder, "bloom-h", &self.blur_h_pipeline, &lvl.bg_h, &lvl.tmp_view);
            run_post(encoder, "bloom-v", &self.blur_v_pipeline, &lvl.bg_v, &lvl.view);
        }

        // Composite.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_bind_group(1, &self.composite_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    pub fn render(&mut self, text: &mut TextSystem, dl: &DrawList, frame: &FrameInfo) -> Result<(), wgpu::SurfaceError> {
        let frame_tex = self.surface.get_current_texture()?;
        let view = frame_tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.update_frame(text, dl, frame);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("wsm-frame"),
            });
        self.encode_scene(text, dl, &mut encoder, &view);
        self.queue.submit(Some(encoder.finish()));
        frame_tex.present();
        Ok(())
    }

    /// Render one frame offscreen and save it as a PNG (used for visual verification).
    pub fn save_screenshot(&mut self, text: &mut TextSystem, dl: &DrawList, frame: &FrameInfo, path: &std::path::Path) -> Result<(), String> {
        let (w, h) = (self.phys_w, self.phys_h);
        let target_format = self.config.format;
        let bgra = matches!(
            target_format,
            wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Bgra8Unorm
        );
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screenshot"),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.update_frame(text, dl, frame);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("wsm-screenshot"),
            });
        self.encode_scene(text, dl, &mut encoder, &view);
        let padded = (w * 4 + 255) / 256 * 256;
        let buf_size = (padded as u64) * (h as u64);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot-readback"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = slice.get_mapped_range();
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let row = &data[(y * padded) as usize..(y * padded + w * 4) as usize];
            if bgra {
                for px in row.chunks_exact(4) {
                    pixels.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
            } else {
                pixels.extend_from_slice(row);
            }
        }
        drop(data);
        buf.unmap();
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&pixels).map_err(|e| e.to_string())?;
        Ok(())
    }
}
