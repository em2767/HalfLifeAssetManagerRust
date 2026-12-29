//! Legacy-parity StudioModel renderer on `rune-gpu` (WGSL, D3D12/Vulkan).
//!
//! The CPU side mirrors the legacy C++ `StudioModelRenderer`, entities and fixed-function
//! state machine (camera, skinning, per-mesh lighting, chrome UVs, sorting, culling, overlays,
//! ground, shadows) and hands final clip-space vertices to the GPU, which performs rasterization,
//! depth testing, blending and perspective-correct interpolation.

use glam::{Mat4, Vec3, Vec4};

use hlam_core::bones::compute_skin_matrix;
use hlam_core::editable::{EditableStudioModel, StudioMesh, StudioSubModel};
use hlam_core::extensions::BONE_INFO_SIZE;
use hlam_core::flags::*;
use hlam_core::half::half_to_float;

use crate::background::{BackgroundFit, BackgroundImage, fit_background_rect};
use crate::camera::StudioCamera;
use crate::image::RenderImage;
use crate::scene::{Light, RenderMode, SceneState};
use crate::texture::{TextureImage, convert_all_textures};

const TARGET_FORMAT: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Depth24PlusStencil8;
const VERTEX_STRIDE: usize = 48;
const LAMBERT: f32 = 1.5;
const FLAG_MASKED: u32 = 1;

const SHADER: &str = r#"
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct VsIn {
    @location(0) clip: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) flags: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) flags: u32,
};

@vertex
fn vs(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = in.clip;
    out.color = in.color;
    out.uv = in.uv;
    out.flags = in.flags;
    return out;
}

@fragment
fn fs_color(in: VsOut) -> @location(0) vec4<f32> {
    if ((in.flags & 1u) != 0u && in.color.a <= 0.5) {
        discard;
    }
    return in.color;
}

@fragment
fn fs_tex(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, in.uv) * in.color;
    // GL_GREATER 0.5 on 8-bit filtered alpha after the GL sampler's quantization; D3D12's
    // linear sampler sits just above 0.5 for the 128/255 boundary, so compensate slightly.
    if ((in.flags & 1u) != 0u && c.a <= 0.502) {
        discard;
    }
    return c;
}
"#;

/// Entity placement/transparency applied to the rendered model (legacy `SetupPosition`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPlacement {
    pub origin: Vec3,
    pub angles: Vec3,
    pub transparency: f32,
    pub bodygroup: i32,
    pub skin: i32,
}

impl Default for ModelPlacement {
    fn default() -> Self {
        Self {
            origin: Vec3::ZERO,
            angles: Vec3::ZERO,
            transparency: 1.0,
            bodygroup: 0,
            skin: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PipelineId {
    TriColorOpaque,
    TriColorAlpha,
    TriColorAdditive,
    TriColorAlphaNoWrite,
    TriColorAlphaLess,
    TriColorAlphaLessNoWrite,
    TriColorNoDepth,
    LineColorOpaque,
    LineColorAlpha,
    LineColorAdditive,
    LineColorLessAlpha,
    LineColorNoDepth,
    TriTexOpaque,
    TriTexAlpha,
    TriTexAdditive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CullMode {
    None,
    /// Legacy default: `glCullFace(GL_FRONT)` with `GL_CCW` front faces.
    Front,
}

struct DrawCommand {
    start: u32,
    end: u32,
    pipeline: PipelineId,
    texture: Option<usize>,
}

struct VertexBuf {
    bytes: Vec<u8>,
}

impl VertexBuf {
    fn vertex_count(&self) -> u32 {
        (self.bytes.len() / VERTEX_STRIDE) as u32
    }

    fn push(&mut self, clip: [f32; 4], color: [f32; 4], uv: [f32; 2], flags: u32) {
        for value in clip {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in color {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in uv {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }
        self.bytes.extend_from_slice(&flags.to_le_bytes());
        self.bytes.extend_from_slice(&0u32.to_le_bytes());
    }
}

#[derive(Clone, Copy)]
struct WorldVertex {
    world: Vec3,
    color: [f32; 4],
    uv: [f32; 2],
    flags: u32,
}

fn remap_clip(clip: Vec4) -> [f32; 4] {
    // OpenGL clip z [-w, w] -> D3D12/WebGPU clip z [0, w].
    [clip.x, clip.y, 0.5 * clip.z + 0.5 * clip.w, clip.w]
}

fn signed_area(clip: &[Vec4; 3]) -> f32 {
    let a = glam::Vec2::new(clip[0].x / clip[0].w, clip[0].y / clip[0].w);
    let b = glam::Vec2::new(clip[1].x / clip[1].w, clip[1].y / clip[1].w);
    let c = glam::Vec2::new(clip[2].x / clip[2].w, clip[2].y / clip[2].w);
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn culled(mode: CullMode, clip: &[Vec4; 3]) -> bool {
    match mode {
        CullMode::None => false,
        _ => {
            if clip.iter().any(|v| v.w <= 0.0) {
                return false;
            }
            let area = signed_area(clip);
            // GL front face is CCW (positive area in y-up NDC / window coords).
            matches!(mode, CullMode::Front) && area > 0.0
        }
    }
}

struct Builder {
    vbuf: VertexBuf,
    cmds: Vec<DrawCommand>,
    view_proj: Mat4,
    width: f32,
    height: f32,
    drawn_polygons: u32,
}

impl Builder {
    fn new(
        view_proj: Mat4,
        width: u32,
        height: u32,
        mut vertex_bytes: Vec<u8>,
        mut cmds: Vec<DrawCommand>,
    ) -> Self {
        vertex_bytes.clear();
        cmds.clear();
        Self {
            vbuf: VertexBuf {
                bytes: vertex_bytes,
            },
            cmds,
            view_proj,
            width: width.max(1) as f32,
            height: height.max(1) as f32,
            drawn_polygons: 0,
        }
    }

    fn clip_world(&self, world: Vec3) -> Vec4 {
        self.view_proj * Vec4::new(world.x, world.y, world.z, 1.0)
    }

    fn push_clip(&mut self, clip: Vec4, color: [f32; 4], uv: [f32; 2], flags: u32) {
        self.vbuf.push(remap_clip(clip), color, uv, flags);
    }

    fn push_world(&mut self, v: WorldVertex) -> Vec4 {
        let clip = self.clip_world(v.world);
        self.push_clip(clip, v.color, v.uv, v.flags);
        clip
    }

    fn begin(&self) -> u32 {
        self.vbuf.vertex_count()
    }

    fn finish(&mut self, start: u32, pipeline: PipelineId, texture: Option<usize>) {
        let end = self.vbuf.vertex_count();
        if end > start {
            self.cmds.push(DrawCommand {
                start,
                end,
                pipeline,
                texture,
            });
        }
    }

    fn push_triangle_world(&mut self, v: [WorldVertex; 3], cull: CullMode) {
        if cull != CullMode::None {
            let c = [
                self.clip_world(v[0].world),
                self.clip_world(v[1].world),
                self.clip_world(v[2].world),
            ];
            if culled(cull, &c) {
                return;
            }
        }
        for vertex in v {
            self.push_world(vertex);
        }
    }

    fn line_world(&mut self, a: WorldVertex, b: WorldVertex) {
        self.line_world_bias(a, b, 0.0);
    }

    fn line_world_bias(&mut self, a: WorldVertex, b: WorldVertex, depth_bias: f32) {
        // A perfectly horizontal line lying exactly on an integer screen row is an exact tie
        // between D3D12's top-left line rule (upper row) and GL's diamond-exit rule (lower
        // row). Nudge only that exact case; all other lines keep their exact clip coordinates.
        let mut clip_a = self.clip_world(a.world);
        let mut clip_b = self.clip_world(b.world);
        if clip_a.w > 0.0 && clip_b.w > 0.0 {
            let sy_a = (1.0 - ((clip_a.y / clip_a.w) * 0.5 + 0.5)) * self.height;
            let sy_b = (1.0 - ((clip_b.y / clip_b.w) * 0.5 + 0.5)) * self.height;
            if (sy_a - sy_b).abs() < 1e-4 && (sy_a - sy_a.round()).abs() < 1e-4 {
                clip_a.y -= 2.0 * 0.02 / self.height * clip_a.w;
                clip_b.y -= 2.0 * 0.02 / self.height * clip_b.w;
            }
        }
        if depth_bias != 0.0 {
            // Bias GL clip z by `depth_bias` in NDC depth (positive moves toward the near plane).
            clip_a.z -= 2.0 * depth_bias * clip_a.w;
            clip_b.z -= 2.0 * depth_bias * clip_b.w;
        }
        self.push_clip(clip_a, a.color, a.uv, a.flags);
        self.push_clip(clip_b, b.color, b.uv, b.flags);
    }

    fn screen_clip(&self, x: f32, y: f32) -> Vec4 {
        let nx = x / self.width * 2.0 - 1.0;
        let ny = 1.0 - y / self.height * 2.0;
        Vec4::new(nx, ny, 0.0, 1.0)
    }

    fn screen_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 4]) {
        let a = self.screen_clip(x0, y0);
        let b = self.screen_clip(x1, y0);
        let c = self.screen_clip(x1, y1);
        let d = self.screen_clip(x0, y1);
        for clip in [a, b, c, a, c, d] {
            self.push_clip(clip, color, [0.0, 0.0], 0);
        }
    }
}

struct UploadedTexture {
    _texture: rune_gpu::Texture,
    bind: rune_gpu::BindGroup,
}

struct UploadedBackground {
    id: u64,
    width: u32,
    height: u32,
    _texture: rune_gpu::Texture,
    bind: rune_gpu::BindGroup,
}

struct TargetCache {
    width: u32,
    height: u32,
    color_texture: rune_gpu::Texture,
    color_view: rune_gpu::TextureView,
    _depth_texture: rune_gpu::Texture,
    depth_view: rune_gpu::TextureView,
    readback: rune_gpu::Buffer,
    padded_bytes_per_row: u32,
}

#[derive(Default)]
struct FrameScratch {
    world_transforms: Vec<Mat4>,
    xformnorms: Vec<Vec3>,
    blightvec: Vec<Vec3>,
    chrome_cache: Vec<Option<(Vec3, Vec3)>>,
}

pub struct LegacyGpuRenderer {
    device: rune_gpu::Device,
    queue: rune_gpu::Queue,
    bind_group_layout: rune_gpu::BindGroupLayout,
    sampler: rune_gpu::Sampler,
    white_texture: rune_gpu::Texture,
    white_view: rune_gpu::TextureView,
    white_group: rune_gpu::BindGroup,
    tri_color_opaque: rune_gpu::RenderPipeline,
    tri_color_alpha: rune_gpu::RenderPipeline,
    tri_color_additive: rune_gpu::RenderPipeline,
    tri_color_alpha_nw: rune_gpu::RenderPipeline,
    tri_color_alpha_less: rune_gpu::RenderPipeline,
    tri_color_alpha_less_nw: rune_gpu::RenderPipeline,
    tri_color_nodepth: rune_gpu::RenderPipeline,
    line_color_opaque: rune_gpu::RenderPipeline,
    line_color_alpha: rune_gpu::RenderPipeline,
    line_color_additive: rune_gpu::RenderPipeline,
    line_color_less_alpha: rune_gpu::RenderPipeline,
    line_color_nodepth: rune_gpu::RenderPipeline,
    tri_tex_opaque: rune_gpu::RenderPipeline,
    tri_tex_alpha: rune_gpu::RenderPipeline,
    tri_tex_additive: rune_gpu::RenderPipeline,
    tri_tex_nodepth: rune_gpu::RenderPipeline,
    bg_sampler: rune_gpu::Sampler,
    background: Option<UploadedBackground>,
    background_enabled: bool,
    background_fit: BackgroundFit,
    // Steady-state caches and reusable CPU scratch storage (T4.10).
    vertex_buffer: Option<(rune_gpu::Buffer, u64)>,
    targets: Option<TargetCache>,
    texture_cache: Option<(u64, Vec<UploadedTexture>)>,
    vertex_bytes: Vec<u8>,
    commands: Vec<DrawCommand>,
    frames: Vec<ModelFrame>,
    frame_scratch: FrameScratch,
    world_bones: Vec<Mat4>,
    mesh_order: Vec<(usize, i32)>,
    last_frame_key: Option<u64>,
    drawn_polygons: u32,
    target_generation: u64,
}

fn vertex_attributes() -> [rune_gpu::VertexAttribute; 4] {
    use rune_gpu::VertexFormat as F;
    [
        rune_gpu::VertexAttribute {
            format: F::Float32x4,
            offset: 0,
            shader_location: 0,
        },
        rune_gpu::VertexAttribute {
            format: F::Float32x4,
            offset: 16,
            shader_location: 1,
        },
        rune_gpu::VertexAttribute {
            format: F::Float32x2,
            offset: 32,
            shader_location: 2,
        },
        rune_gpu::VertexAttribute {
            format: F::Uint32,
            offset: 40,
            shader_location: 3,
        },
    ]
}

fn gl_alpha_blend() -> rune_gpu::BlendState {
    let component = rune_gpu::BlendComponent {
        src_factor: rune_gpu::BlendFactor::SrcAlpha,
        dst_factor: rune_gpu::BlendFactor::OneMinusSrcAlpha,
        operation: rune_gpu::BlendOperation::Add,
    };
    rune_gpu::BlendState {
        color: component,
        alpha: component,
    }
}

fn gl_additive_blend() -> rune_gpu::BlendState {
    let component = rune_gpu::BlendComponent {
        src_factor: rune_gpu::BlendFactor::SrcAlpha,
        dst_factor: rune_gpu::BlendFactor::One,
        operation: rune_gpu::BlendOperation::Add,
    };
    rune_gpu::BlendState {
        color: component,
        alpha: component,
    }
}

#[derive(Clone, Copy)]
enum DepthMode {
    None,
    LessWrite,
    LessNoWrite,
    LequalWrite,
    LequalNoWrite,
}

impl LegacyGpuRenderer {
    pub fn new() -> Result<Self, String> {
        rune_wgsl_gpu::install();
        let instance = rune_gpu::Instance::default();
        let adapter = pollster::block_on(
            instance.request_adapter(&rune_gpu::RequestAdapterOptions::default()),
        )
        .map_err(|err| format!("no GPU adapter: {err:?}"))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&rune_gpu::DeviceDescriptor::default()))
                .map_err(|err| format!("no GPU device: {err:?}"))?;

        let module = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("hlam-legacy-model"),
            source: rune_gpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let fs = rune_gpu::ShaderStages::FRAGMENT;
        let bind_group_layout =
            device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
                label: Some("hlam-legacy-bgl"),
                entries: &[
                    rune_gpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: fs,
                        ty: rune_gpu::BindingType::Texture {
                            sample_type: rune_gpu::TextureSampleType::Float { filterable: true },
                            view_dimension: rune_gpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    rune_gpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: fs,
                        ty: rune_gpu::BindingType::Sampler(rune_gpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let pipeline_layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
            label: Some("hlam-legacy-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let attributes = vertex_attributes();
        let vertex_layout = rune_gpu::VertexBufferLayout {
            array_stride: VERTEX_STRIDE as u64,
            step_mode: rune_gpu::VertexStepMode::Vertex,
            attributes: &attributes,
        };
        let make_pipeline = |label: &str,
                             topology: rune_gpu::PrimitiveTopology,
                             fs_entry: &str,
                             blend: Option<rune_gpu::BlendState>,
                             depth: DepthMode| {
            let target = rune_gpu::ColorTargetState {
                format: TARGET_FORMAT,
                blend,
                write_mask: rune_gpu::ColorWrites::ALL,
            };
            let depth_stencil = match depth {
                DepthMode::None => None,
                DepthMode::LessWrite => Some(rune_gpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(rune_gpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                DepthMode::LessNoWrite => Some(rune_gpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(rune_gpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                DepthMode::LequalWrite => Some(rune_gpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(rune_gpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                DepthMode::LequalNoWrite => Some(rune_gpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(rune_gpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
            };
            device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: rune_gpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                fragment: Some(rune_gpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs_entry),
                    compilation_options: Default::default(),
                    targets: &[Some(target)],
                }),
                primitive: rune_gpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        use rune_gpu::PrimitiveTopology::{LineList, TriangleList};
        let alpha = Some(gl_alpha_blend());
        let additive = Some(gl_additive_blend());
        let tri_color_opaque = make_pipeline(
            "tri-color-opaque",
            TriangleList,
            "fs_color",
            None,
            DepthMode::LequalWrite,
        );
        let tri_color_alpha = make_pipeline(
            "tri-color-alpha",
            TriangleList,
            "fs_color",
            alpha,
            DepthMode::LequalWrite,
        );
        let tri_color_additive = make_pipeline(
            "tri-color-add",
            TriangleList,
            "fs_color",
            additive,
            DepthMode::LequalNoWrite,
        );
        let tri_color_alpha_nw = make_pipeline(
            "tri-color-alpha-nw",
            TriangleList,
            "fs_color",
            alpha,
            DepthMode::LequalNoWrite,
        );
        let tri_color_alpha_less = make_pipeline(
            "tri-color-alpha-less",
            TriangleList,
            "fs_color",
            alpha,
            DepthMode::LessWrite,
        );
        let tri_color_alpha_less_nw = make_pipeline(
            "tri-color-alpha-less-nw",
            TriangleList,
            "fs_color",
            alpha,
            DepthMode::LessNoWrite,
        );
        let tri_color_nodepth = make_pipeline(
            "tri-color-nodepth",
            TriangleList,
            "fs_color",
            None,
            DepthMode::None,
        );
        let line_color_opaque = make_pipeline(
            "line-color-opaque",
            LineList,
            "fs_color",
            None,
            DepthMode::LequalWrite,
        );
        let line_color_alpha = make_pipeline(
            "line-color-alpha",
            LineList,
            "fs_color",
            alpha,
            DepthMode::LequalWrite,
        );
        let line_color_additive = make_pipeline(
            "line-color-add",
            LineList,
            "fs_color",
            additive,
            DepthMode::LequalNoWrite,
        );
        let line_color_less_alpha = make_pipeline(
            "line-color-less-alpha",
            LineList,
            "fs_color",
            alpha,
            DepthMode::LessWrite,
        );
        let line_color_nodepth = make_pipeline(
            "line-color-nodepth",
            LineList,
            "fs_color",
            None,
            DepthMode::None,
        );
        let tri_tex_opaque = make_pipeline(
            "tri-tex-opaque",
            TriangleList,
            "fs_tex",
            None,
            DepthMode::LequalWrite,
        );
        let tri_tex_alpha = make_pipeline(
            "tri-tex-alpha",
            TriangleList,
            "fs_tex",
            alpha,
            DepthMode::LequalWrite,
        );
        let tri_tex_additive = make_pipeline(
            "tri-tex-add",
            TriangleList,
            "fs_tex",
            additive,
            DepthMode::LequalNoWrite,
        );
        let tri_tex_nodepth = make_pipeline(
            "tri-tex-nodepth",
            TriangleList,
            "fs_tex",
            None,
            DepthMode::None,
        );

        let bg_sampler = device.create_sampler(&rune_gpu::SamplerDescriptor {
            label: Some("hlam-legacy-bg-sampler"),
            address_mode_u: rune_gpu::AddressMode::ClampToEdge,
            address_mode_v: rune_gpu::AddressMode::ClampToEdge,
            address_mode_w: rune_gpu::AddressMode::ClampToEdge,
            mag_filter: rune_gpu::FilterMode::Linear,
            min_filter: rune_gpu::FilterMode::Linear,
            ..Default::default()
        });
        let sampler = device.create_sampler(&rune_gpu::SamplerDescriptor {
            label: Some("hlam-legacy-sampler"),
            address_mode_u: rune_gpu::AddressMode::Repeat,
            address_mode_v: rune_gpu::AddressMode::Repeat,
            address_mode_w: rune_gpu::AddressMode::Repeat,
            mag_filter: rune_gpu::FilterMode::Linear,
            min_filter: rune_gpu::FilterMode::Linear,
            ..Default::default()
        });
        let white_texture = device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("hlam-legacy-white"),
            size: rune_gpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: rune_gpu::TextureUsages::TEXTURE_BINDING | rune_gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            rune_gpu::TexelCopyTextureInfo {
                texture: &white_texture,
                mip_level: 0,
                origin: rune_gpu::Origin3d::ZERO,
                aspect: rune_gpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            rune_gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            rune_gpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let white_view = white_texture.create_view(&Default::default());
        let white_group = device.create_bind_group(&rune_gpu::BindGroupDescriptor {
            label: Some("hlam-legacy-white-bind"),
            layout: &bind_group_layout,
            entries: &[
                rune_gpu::BindGroupEntry {
                    binding: 0,
                    resource: rune_gpu::BindingResource::TextureView(&white_view),
                },
                rune_gpu::BindGroupEntry {
                    binding: 1,
                    resource: rune_gpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Ok(Self {
            device,
            queue,
            bind_group_layout,
            sampler,
            white_texture,
            white_view,
            white_group,
            tri_color_opaque,
            tri_color_alpha,
            tri_color_additive,
            tri_color_alpha_nw,
            tri_color_alpha_less,
            tri_color_alpha_less_nw,
            tri_color_nodepth,
            line_color_opaque,
            line_color_alpha,
            line_color_additive,
            line_color_less_alpha,
            line_color_nodepth,
            tri_tex_opaque,
            tri_tex_alpha,
            tri_tex_additive,
            tri_tex_nodepth,
            bg_sampler,
            background: None,
            background_enabled: false,
            background_fit: BackgroundFit::default(),
            vertex_buffer: None,
            targets: None,
            texture_cache: None,
            vertex_bytes: Vec::new(),
            commands: Vec::new(),
            frames: Vec::new(),
            frame_scratch: FrameScratch::default(),
            world_bones: Vec::new(),
            mesh_order: Vec::new(),
            last_frame_key: None,
            drawn_polygons: 0,
            target_generation: 0,
        })
    }

    fn upload_texture(&self, texture: &TextureImage) -> UploadedTexture {
        let width = texture.width.max(1);
        let height = texture.height.max(1);
        let gpu_texture = self.device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("hlam-legacy-tex"),
            size: rune_gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: rune_gpu::TextureUsages::TEXTURE_BINDING | rune_gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let bytes_per_row = width * 4;
        self.queue.write_texture(
            rune_gpu::TexelCopyTextureInfo {
                texture: &gpu_texture,
                mip_level: 0,
                origin: rune_gpu::Origin3d::ZERO,
                aspect: rune_gpu::TextureAspect::All,
            },
            &texture.rgba,
            rune_gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
            rune_gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = gpu_texture.create_view(&Default::default());
        let bind = self
            .device
            .create_bind_group(&rune_gpu::BindGroupDescriptor {
                label: Some("hlam-legacy-tex-bind"),
                layout: &self.bind_group_layout,
                entries: &[
                    rune_gpu::BindGroupEntry {
                        binding: 0,
                        resource: rune_gpu::BindingResource::TextureView(&view),
                    },
                    rune_gpu::BindGroupEntry {
                        binding: 1,
                        resource: rune_gpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
        UploadedTexture {
            _texture: gpu_texture,
            bind,
        }
    }

    fn pipeline(&self, id: PipelineId) -> &rune_gpu::RenderPipeline {
        match id {
            PipelineId::TriColorOpaque => &self.tri_color_opaque,
            PipelineId::TriColorAlpha => &self.tri_color_alpha,
            PipelineId::TriColorAdditive => &self.tri_color_additive,
            PipelineId::TriColorAlphaNoWrite => &self.tri_color_alpha_nw,
            PipelineId::TriColorAlphaLess => &self.tri_color_alpha_less,
            PipelineId::TriColorAlphaLessNoWrite => &self.tri_color_alpha_less_nw,
            PipelineId::TriColorNoDepth => &self.tri_color_nodepth,
            PipelineId::LineColorOpaque => &self.line_color_opaque,
            PipelineId::LineColorAlpha => &self.line_color_alpha,
            PipelineId::LineColorAdditive => &self.line_color_additive,
            PipelineId::LineColorLessAlpha => &self.line_color_less_alpha,
            PipelineId::LineColorNoDepth => &self.line_color_nodepth,
            PipelineId::TriTexOpaque => &self.tri_tex_opaque,
            PipelineId::TriTexAlpha => &self.tri_tex_alpha,
            PipelineId::TriTexAdditive => &self.tri_tex_additive,
        }
    }

    /// Sets the background image drawn behind the model (legacy `BackgroundEntity`).
    /// The GPU texture is cached by content fingerprint and only re-uploaded when it changes.
    /// Transparent backgrounds skip the image at draw time.
    pub fn set_background_image(
        &mut self,
        image: Option<&BackgroundImage>,
        enabled: bool,
        fit: BackgroundFit,
    ) {
        self.background_enabled = enabled;
        self.background_fit = fit;
        let Some(image) = image else {
            self.background = None;
            return;
        };
        let width = image.width().max(1);
        let height = image.height().max(1);
        let expected = width as usize * height as usize * 4;
        if image.pixels().len() < expected {
            self.background = None;
            return;
        }
        if self
            .background
            .as_ref()
            .is_some_and(|bg| bg.id == image.id())
        {
            return;
        }
        let gpu_texture = self.device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("hlam-legacy-background"),
            size: rune_gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: rune_gpu::TextureUsages::TEXTURE_BINDING | rune_gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            rune_gpu::TexelCopyTextureInfo {
                texture: &gpu_texture,
                mip_level: 0,
                origin: rune_gpu::Origin3d::ZERO,
                aspect: rune_gpu::TextureAspect::All,
            },
            &image.pixels()[..expected],
            rune_gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            rune_gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = gpu_texture.create_view(&Default::default());
        let bind = self
            .device
            .create_bind_group(&rune_gpu::BindGroupDescriptor {
                label: Some("hlam-legacy-background-bind"),
                layout: &self.bind_group_layout,
                entries: &[
                    rune_gpu::BindGroupEntry {
                        binding: 0,
                        resource: rune_gpu::BindingResource::TextureView(&view),
                    },
                    rune_gpu::BindGroupEntry {
                        binding: 1,
                        resource: rune_gpu::BindingResource::Sampler(&self.bg_sampler),
                    },
                ],
            });
        self.background = Some(UploadedBackground {
            id: image.id(),
            width,
            height,
            _texture: gpu_texture,
            bind,
        });
    }

    /// Number of model triangles drawn by the last rendered frame (legacy `Drawn Polygons`).
    pub fn drawn_polygons(&self) -> u32 {
        self.drawn_polygons
    }

    pub fn render(
        &mut self,
        editable: &EditableStudioModel,
        bones: &[Mat4],
        camera: &StudioCamera,
        scene: &SceneState,
        width: u32,
        height: u32,
    ) -> Result<RenderImage, String> {
        let width = width.max(1);
        let height = height.max(1);
        let mut out = RenderImage::new(width, height);
        self.render_into(editable, bones, camera, scene, width, height, &mut out)?;
        Ok(out)
    }

    /// Renders into a caller-owned image (reusing its pixel buffer) for steady-state frames.
    #[allow(clippy::too_many_arguments)]
    pub fn render_into(
        &mut self,
        editable: &EditableStudioModel,
        bones: &[Mat4],
        camera: &StudioCamera,
        scene: &SceneState,
        width: u32,
        height: u32,
        out: &mut RenderImage,
    ) -> Result<(), String> {
        self.render_into_with_placement(
            editable,
            bones,
            camera,
            scene,
            ModelPlacement::default(),
            width,
            height,
            out,
        )
    }

    /// Renders the model with the legacy entity origin/angles/transparency applied.
    #[allow(clippy::too_many_arguments)]
    pub fn render_into_with_placement(
        &mut self,
        editable: &EditableStudioModel,
        bones: &[Mat4],
        camera: &StudioCamera,
        scene: &SceneState,
        placement: ModelPlacement,
        width: u32,
        height: u32,
        out: &mut RenderImage,
    ) -> Result<(), String> {
        let width = width.max(1);
        let height = height.max(1);
        self.render_targets(editable, bones, camera, scene, placement, width, height)?;
        let targets = self
            .targets
            .as_ref()
            .ok_or_else(|| "missing render targets".to_string())?;
        let slice = targets.readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(rune_gpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        let _ = self.device.poll(rune_gpu::PollType::wait_indefinitely());
        match receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(format!("map_async failed: {err:?}")),
            Err(err) => return Err(format!("map_async channel closed: {err}")),
        }
        let mapped = slice
            .get_mapped_range()
            .map_err(|err| format!("get_mapped_range: {err}"))?;
        let bytes_per_row = width as usize * 4;
        let padded = targets.padded_bytes_per_row as usize;
        let needed = bytes_per_row * height as usize;
        out.width = width;
        out.height = height;
        out.pixels.clear();
        if out.pixels.capacity() < needed {
            out.pixels.reserve_exact(needed - out.pixels.capacity());
        }
        for y in 0..height as usize {
            let start = y * padded;
            out.pixels
                .extend_from_slice(&mapped[start..start + bytes_per_row]);
        }
        drop(mapped);
        targets.readback.unmap();
        if !scene.transparent_background {
            for px in out.pixels.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
        Ok(())
    }

    /// Renders into the internal color texture without reading pixels back. The live viewport
    /// compositor samples this texture directly on the GPU, avoiding a GPU->CPU->GPU round trip.
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_texture(
        &mut self,
        editable: &EditableStudioModel,
        bones: &[Mat4],
        camera: &StudioCamera,
        scene: &SceneState,
        placement: ModelPlacement,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let width = width.max(1);
        let height = height.max(1);
        self.render_targets(editable, bones, camera, scene, placement, width, height)
    }

    /// Color texture view of the last rendered target (valid after `render_to_texture`).
    pub fn color_view(&self) -> Option<&rune_gpu::TextureView> {
        self.targets.as_ref().map(|targets| &targets.color_view)
    }

    /// Increments whenever the internal render targets are recreated (size change).
    pub fn target_generation(&self) -> u64 {
        self.target_generation
    }

    #[allow(clippy::too_many_arguments)]
    fn render_targets(
        &mut self,
        editable: &EditableStudioModel,
        bones: &[Mat4],
        camera: &StudioCamera,
        scene: &SceneState,
        placement: ModelPlacement,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let width = width.max(1);
        let height = height.max(1);
        let mut cam = *camera;
        cam.set_window_size(width, height);
        let view_proj = cam.view_projection();
        let bone_count = editable.bones.len().min(MAXSTUDIOBONES);
        let bone_matrix = |index: usize| -> Mat4 {
            if index < bone_count {
                bones.get(index).copied().unwrap_or(Mat4::IDENTITY)
            } else {
                Mat4::IDENTITY
            }
        };
        let model_matrix = Mat4::from_translation(placement.origin)
            * Mat4::from_rotation_z(placement.angles.y.to_radians())
            * Mat4::from_rotation_y(placement.angles.x.to_radians())
            * Mat4::from_rotation_x(placement.angles.z.to_radians());
        let mut world_bones = std::mem::take(&mut self.world_bones);
        world_bones.clear();
        world_bones.reserve(bone_count);
        for index in 0..bone_count {
            world_bones.push(model_matrix * bone_matrix(index));
        }
        let world_bone_matrix = |index: usize| -> Mat4 {
            if index < bone_count {
                world_bones.get(index).copied().unwrap_or(Mat4::IDENTITY)
            } else {
                Mat4::IDENTITY
            }
        };
        let sky = &scene.sky_light;
        let transparency = placement.transparency.clamp(0.0, 1.0);

        // Reuse bodypart frame vectors across frames.
        let mut frames = std::mem::take(&mut self.frames);
        frames.resize_with(editable.bodyparts.len(), ModelFrame::default);
        let mut frame_scratch = std::mem::take(&mut self.frame_scratch);
        for (index, bodypart) in editable.bodyparts.iter().enumerate() {
            if let Some(model) = bodypart_model(bodypart, placement.bodygroup) {
                build_frame_into(
                    editable,
                    model,
                    &bone_matrix,
                    bone_count,
                    model_matrix,
                    camera.origin,
                    camera.right(),
                    sky,
                    placement.skin,
                    &mut frames[index],
                    &mut frame_scratch,
                );
            }
        }
        let mut builder = Builder::new(
            view_proj,
            width,
            height,
            std::mem::take(&mut self.vertex_bytes),
            std::mem::take(&mut self.commands),
        );
        let mut mesh_order = std::mem::take(&mut self.mesh_order);

        let cull_model = if scene.enable_backface_culling {
            CullMode::Front
        } else {
            CullMode::None
        };

        for (bodypart_index, bodypart) in editable.bodyparts.iter().enumerate() {
            let Some(model) = bodypart_model(bodypart, placement.bodygroup) else {
                continue;
            };
            let frame = &frames[bodypart_index];
            match scene.render_mode {
                RenderMode::Wireframe => {
                    emit_model_wireframe(
                        &mut builder,
                        editable,
                        model,
                        frame,
                        scene,
                        transparency,
                        None,
                        placement.skin,
                        &mut mesh_order,
                    );
                }
                RenderMode::FlatShaded | RenderMode::SmoothShaded | RenderMode::TextureShaded => {
                    emit_model_fill(
                        &mut builder,
                        editable,
                        model,
                        frame,
                        scene,
                        cull_model,
                        transparency,
                        placement.skin,
                        &mut mesh_order,
                    );
                }
            }
            if scene.show_shadow
                && (editable.flags & EF_NOSHADELIGHT) == 0
                && scene.ground_origin[2] <= placement.origin.z
            {
                emit_shadow(&mut builder, model, frame, scene, transparency, cull_model);
            }
        }

        if scene.show_wireframe_overlay {
            for (bodypart_index, bodypart) in editable.bodyparts.iter().enumerate() {
                let Some(model) = bodypart_model(bodypart, placement.bodygroup) else {
                    continue;
                };
                let frame = &frames[bodypart_index];
                let color = [
                    scene.wireframe_color[0],
                    scene.wireframe_color[1],
                    scene.wireframe_color[2],
                    transparency,
                ];
                emit_model_wireframe(
                    &mut builder,
                    editable,
                    model,
                    frame,
                    scene,
                    transparency,
                    Some(color),
                    placement.skin,
                    &mut mesh_order,
                );
                if scene.show_shadow
                    && (editable.flags & EF_NOSHADELIGHT) == 0
                    && scene.ground_origin[2] <= placement.origin.z
                {
                    emit_shadow_wireframe(&mut builder, model, frame, color, scene);
                }
            }
        }

        emit_model_overlays(
            &mut builder,
            editable,
            &world_bones,
            &world_bone_matrix,
            camera,
            scene,
            transparency,
            placement.bodygroup,
        );
        emit_ground(&mut builder, scene);
        emit_scene_overlays(&mut builder, editable, scene);

        // Background image vertices live after the model vertices; the render pass draws this
        // range first with the no-depth textured pipeline so the model renders on top of it.
        let background_range = if !scene.transparent_background && self.background_enabled {
            self.background.as_ref().map(|bg| {
                let [x, y, w, h] = fit_background_rect(
                    self.background_fit,
                    bg.width,
                    bg.height,
                    width as f32,
                    height as f32,
                );
                let (x1, y1) = (x + w, y + h);
                let tl = builder.screen_clip(x, y);
                let tr = builder.screen_clip(x1, y);
                let br = builder.screen_clip(x1, y1);
                let bl = builder.screen_clip(x, y1);
                let start = builder.begin();
                for (clip, uv) in [
                    (tl, [0.0, 0.0]),
                    (tr, [1.0, 0.0]),
                    (br, [1.0, 1.0]),
                    (tl, [0.0, 0.0]),
                    (br, [1.0, 1.0]),
                    (bl, [0.0, 1.0]),
                ] {
                    builder.push_clip(clip, [1.0, 1.0, 1.0, 1.0], uv, 0);
                }
                start..builder.vbuf.vertex_count()
            })
        } else {
            None
        };

        self.mesh_order = mesh_order;
        self.frame_scratch = frame_scratch;

        // Textures are cached by a content fingerprint so model edits invalidate them.
        let texture_key = texture_cache_key(editable);
        let need_upload = self
            .texture_cache
            .as_ref()
            .is_none_or(|(key, _)| *key != texture_key);
        if need_upload {
            let texture_images = convert_all_textures(editable);
            let uploaded: Vec<UploadedTexture> = texture_images
                .iter()
                .map(|texture| self.upload_texture(texture))
                .collect();
            self.texture_cache = Some((texture_key, uploaded));
        }

        // Reuse the vertex buffer when it is large enough.
        let needed_size = builder.vbuf.bytes.len().max(1) as u64;
        if self
            .vertex_buffer
            .as_ref()
            .is_none_or(|(_, capacity)| *capacity < needed_size)
        {
            let capacity = needed_size.next_multiple_of(64 * 1024).max(64 * 1024);
            let buffer = self.device.create_buffer(&rune_gpu::BufferDescriptor {
                label: Some("hlam-legacy-vb"),
                size: capacity,
                usage: rune_gpu::BufferUsages::VERTEX | rune_gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.vertex_buffer = Some((buffer, capacity));
        }
        let vertex_buffer = &self.vertex_buffer.as_ref().expect("vertex buffer").0;
        if !builder.vbuf.bytes.is_empty() {
            self.queue
                .write_buffer(vertex_buffer, 0, &builder.vbuf.bytes);
        }

        let padded_bytes_per_row = (width * 4).div_ceil(256) * 256;
        let need_targets = self
            .targets
            .as_ref()
            .is_none_or(|t| t.width != width || t.height != height);
        if need_targets {
            let color_texture = self.device.create_texture(&rune_gpu::TextureDescriptor {
                label: Some("hlam-legacy-color"),
                size: rune_gpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: rune_gpu::TextureDimension::D2,
                format: TARGET_FORMAT,
                usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT
                    | rune_gpu::TextureUsages::COPY_SRC
                    | rune_gpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let color_view = color_texture.create_view(&Default::default());
            let depth_texture = self.device.create_texture(&rune_gpu::TextureDescriptor {
                label: Some("hlam-legacy-depth"),
                size: rune_gpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: rune_gpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let depth_view = depth_texture.create_view(&Default::default());
            let buffer_size = u64::from(padded_bytes_per_row) * u64::from(height);
            let readback = self.device.create_buffer(&rune_gpu::BufferDescriptor {
                label: Some("hlam-legacy-readback"),
                size: buffer_size,
                usage: rune_gpu::BufferUsages::MAP_READ | rune_gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.targets = Some(TargetCache {
                width,
                height,
                color_texture,
                color_view,
                _depth_texture: depth_texture,
                depth_view,
                readback,
                padded_bytes_per_row,
            });
            self.target_generation = self.target_generation.wrapping_add(1);
        }

        let targets = self.targets.as_ref().expect("targets");
        let uploaded = &self.texture_cache.as_ref().expect("textures").1;
        let clear = if scene.transparent_background {
            [0.0f32, 0.0, 0.0, 0.0]
        } else {
            scene.background_color
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let color_attachment = Some(rune_gpu::RenderPassColorAttachment {
                view: &targets.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: rune_gpu::Operations {
                    load: rune_gpu::LoadOp::Clear(rune_gpu::Color {
                        r: f64::from(clear[0]),
                        g: f64::from(clear[1]),
                        b: f64::from(clear[2]),
                        a: f64::from(clear[3]),
                    }),
                    store: rune_gpu::StoreOp::Store,
                },
            });
            let depth_attachment = Some(rune_gpu::RenderPassDepthStencilAttachment {
                view: &targets.depth_view,
                depth_ops: Some(rune_gpu::Operations {
                    load: rune_gpu::LoadOp::Clear(1.0),
                    store: rune_gpu::StoreOp::Store,
                }),
                stencil_ops: None,
            });
            let mut pass = encoder.begin_render_pass(&rune_gpu::RenderPassDescriptor {
                label: Some("hlam-legacy-pass"),
                color_attachments: &[color_attachment],
                depth_stencil_attachment: depth_attachment,
                ..Default::default()
            });
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            if let (Some(range), Some(bg)) = (&background_range, self.background.as_ref()) {
                pass.set_pipeline(&self.tri_tex_nodepth);
                pass.set_bind_group(0, &bg.bind, &[]);
                pass.draw(range.clone(), 0..1);
            }
            for cmd in &builder.cmds {
                pass.set_pipeline(self.pipeline(cmd.pipeline));
                let group = cmd
                    .texture
                    .and_then(|index| uploaded.get(index))
                    .map(|texture| &texture.bind)
                    .unwrap_or(&self.white_group);
                pass.set_bind_group(0, group, &[]);
                pass.draw(cmd.start..cmd.end, 0..1);
            }
        }
        encoder.copy_texture_to_buffer(
            rune_gpu::TexelCopyTextureInfo {
                texture: &targets.color_texture,
                mip_level: 0,
                origin: rune_gpu::Origin3d::ZERO,
                aspect: rune_gpu::TextureAspect::All,
            },
            rune_gpu::TexelCopyBufferInfo {
                buffer: &targets.readback,
                layout: rune_gpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(targets.padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            rune_gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        self.frames = frames;
        self.world_bones = world_bones;
        self.drawn_polygons = builder.drawn_polygons;
        self.vertex_bytes = std::mem::take(&mut builder.vbuf.bytes);
        self.commands = std::mem::take(&mut builder.cmds);
        let _ = (&self.white_texture, &self.white_view);
        Ok(())
    }

    /// Idle-friendly entry point: skips rendering and leaves `out` untouched when `key`
    /// matches the last rendered frame key.
    #[allow(clippy::too_many_arguments)]
    pub fn render_into_if_dirty(
        &mut self,
        key: u64,
        editable: &EditableStudioModel,
        bones: &[Mat4],
        camera: &StudioCamera,
        scene: &SceneState,
        width: u32,
        height: u32,
        out: &mut RenderImage,
    ) -> Result<bool, String> {
        if self.last_frame_key == Some(key) {
            return Ok(false);
        }
        self.render_into(editable, bones, camera, scene, width, height, out)?;
        self.last_frame_key = Some(key);
        Ok(true)
    }
}

fn texture_cache_key(editable: &EditableStudioModel) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    editable.top_color.hash(&mut hasher);
    editable.bottom_color.hash(&mut hasher);
    editable.textures.len().hash(&mut hasher);
    for texture in &editable.textures {
        texture.name.hash(&mut hasher);
        texture.flags.hash(&mut hasher);
        texture.data.width.hash(&mut hasher);
        texture.data.height.hash(&mut hasher);
        texture.data.pixels.hash(&mut hasher);
        for entry in &texture.data.palette.entries {
            hasher.write_u8(entry.r);
            hasher.write_u8(entry.g);
            hasher.write_u8(entry.b);
        }
    }
    hasher.finish()
}

#[derive(Default)]
struct ModelFrame {
    xformverts: Vec<Vec3>,
    light_values: Vec<[f32; 3]>,
    chrome: Vec<[f32; 2]>,
}

fn bone_matrix_of(bones: &[Mat4], index: usize) -> Mat4 {
    bones.get(index).copied().unwrap_or(Mat4::IDENTITY)
}

fn bodypart_model(
    bodypart: &hlam_core::editable::StudioBodypart,
    bodygroup: i32,
) -> Option<&StudioSubModel> {
    if bodypart.models.is_empty() {
        return None;
    }
    let base = bodypart.base.max(1);
    let index = (bodygroup.max(0) / base) as usize % bodypart.models.len();
    bodypart.models.get(index)
}

fn parse_pose_to_bone(bytes: &[u8; BONE_INFO_SIZE]) -> Mat4 {
    let value = |i: usize| -> f32 {
        f32::from_le_bytes([
            bytes[i * 4],
            bytes[i * 4 + 1],
            bytes[i * 4 + 2],
            bytes[i * 4 + 3],
        ])
    };
    // StudioBoneInfo::poseToBone[3][4] row-major -> mathematical affine matrix.
    Mat4::from_cols(
        Vec4::new(value(0), value(4), value(8), 0.0),
        Vec4::new(value(1), value(5), value(9), 0.0),
        Vec4::new(value(2), value(6), value(10), 0.0),
        Vec4::new(value(3), value(7), value(11), 1.0),
    )
}

fn texture_index_for_mesh(
    editable: &EditableStudioModel,
    mesh: &StudioMesh,
    skin: i32,
) -> Option<usize> {
    let skin_index = if editable.skin_families.is_empty() {
        return None;
    } else {
        (skin.max(0) as usize).min(editable.skin_families.len() - 1)
    };
    let family = editable.skin_families.get(skin_index)?;
    let index = usize::try_from(mesh.skin_ref).ok()?;
    let texture_index = *family.get(index)?;
    let texture_index = usize::try_from(texture_index).ok()?;
    (texture_index < editable.textures.len()).then_some(texture_index)
}

fn lighting_with_light_vector(flags: i32, normal: Vec3, light_vector: Vec3, sky: &Light) -> Vec3 {
    let ambient = (f32::from(sky.ambient) / 255.0).max(0.0);
    let shade = f32::from(sky.shade) / 255.0;
    let mut illum = Vec3::splat(ambient);
    if (flags & STUDIO_NF_FULLBRIGHT) != 0 {
        return Vec3::ONE;
    } else if (flags & STUDIO_NF_FLATSHADE) != 0 {
        illum += 0.8 * shade;
    } else {
        let mut lightcos = normal.dot(light_vector);
        if lightcos > 1.0 {
            lightcos = 1.0;
        }
        illum += shade;
        let mut r = LAMBERT;
        if r < 1.0 {
            r = 1.0;
        }
        lightcos = (lightcos + (r - 1.0)) / r;
        if lightcos > 0.0 {
            illum -= lightcos * shade;
        }
        illum.x = illum.x.max(0.0);
        illum.y = illum.y.max(0.0);
        illum.z = illum.z.max(0.0);
    }
    let max = illum.x.max(illum.y).max(illum.z);
    let mut lv = if max > 1.0 {
        illum * (1.0 / max)
    } else {
        illum
    };
    lv *= sky.color;
    lv
}

#[allow(clippy::too_many_arguments)]
fn build_frame_into(
    editable: &EditableStudioModel,
    model: &StudioSubModel,
    bone_matrix: &impl Fn(usize) -> Mat4,
    bone_count: usize,
    model_matrix: Mat4,
    viewer_origin: Vec3,
    viewer_right: Vec3,
    sky: &Light,
    skin: i32,
    frame: &mut ModelFrame,
    scratch: &mut FrameScratch,
) {
    let has_weights = (editable.flags as u32 & STUDIO_HEADER_HAS_BONE_WEIGHTS) != 0
        && !model.vertex_weights.is_empty()
        && model.vertex_weights.len() == model.vertices.len()
        && model.normal_weights.len() == model.normals.len();
    let has_bone_info = (editable.flags as u32 & STUDIO_HEADER_HAS_BONE_INFO) != 0
        && editable.extended_data.bone_info.len() == editable.bones.len();

    scratch.world_transforms.clear();
    for i in 0..bone_count {
        let base = bone_matrix(i);
        if has_bone_info && let Some(info) = editable.extended_data.bone_info.get(i) {
            scratch
                .world_transforms
                .push(base * parse_pose_to_bone(info));
            continue;
        }
        scratch.world_transforms.push(base);
    }

    frame.xformverts.clear();
    if has_weights {
        for (i, vertex) in model.vertices.iter().enumerate() {
            let weights = model.vertex_weights[i];
            let skin = compute_skin_matrix(&weights, bone_count, &scratch.world_transforms);
            let p = skin * Vec4::new(vertex.vertex.x, vertex.vertex.y, vertex.vertex.z, 1.0);
            let world = model_matrix * Vec4::new(p.x, p.y, p.z, 1.0);
            frame.xformverts.push(world.truncate());
        }
    } else {
        for vertex in &model.vertices {
            let m = model_matrix * bone_matrix(vertex.bone.index());
            let p = m * Vec4::new(vertex.vertex.x, vertex.vertex.y, vertex.vertex.z, 1.0);
            frame.xformverts.push(p.truncate());
        }
    }

    scratch.xformnorms.clear();
    if has_weights {
        for (i, normal) in model.normals.iter().enumerate() {
            let weights = model.normal_weights[i];
            let skin = compute_skin_matrix(&weights, bone_count, &scratch.world_transforms);
            let mut n = glam::Mat3::from_mat4(skin) * normal.vertex;
            let len_sq = n.dot(n);
            if len_sq > 0.0 {
                n *= 1.0 / len_sq.sqrt();
            }
            scratch.xformnorms.push(n);
        }
    }

    // _blightvec for non-weighted normals (legacy clears the translation column, inverts,
    // then multiplies vec4(direction, 1)).
    scratch.blightvec.clear();
    for i in 0..bone_count {
        let mut m = bone_matrix(i);
        m.w_axis = Vec4::new(0.0, 0.0, 0.0, 1.0);
        m = m.inverse();
        let v = m * Vec4::new(sky.direction.x, sky.direction.y, sky.direction.z, 1.0);
        scratch.blightvec.push(v.truncate());
    }

    frame.light_values.clear();
    frame.chrome.clear();
    scratch.chrome_cache.clear();
    scratch.chrome_cache.resize(bone_count, None);
    let mut normals_cursor = 0usize;
    let mut lv_index = 0usize;

    for mesh in &model.meshes {
        let flags = texture_index_for_mesh(editable, mesh, skin)
            .map(|index| editable.textures[index].flags)
            .unwrap_or(0);
        let count = mesh.num_norms.max(0) as usize;
        for _ in 0..count {
            let base = [0.0f32, 0.0, 0.0];
            if frame.light_values.len() <= lv_index {
                frame.light_values.resize(lv_index + 1, base);
            }
            if frame.chrome.len() <= lv_index {
                frame.chrome.resize(lv_index + 1, [0.0, 0.0]);
            }
            if let Some(normal) = model.normals.get(normals_cursor) {
                let lv = if has_weights {
                    let n = scratch
                        .xformnorms
                        .get(normals_cursor)
                        .copied()
                        .unwrap_or(Vec3::ZERO);
                    lighting_with_light_vector(flags, n, sky.direction, sky)
                } else {
                    let bone = normal.bone.index();
                    let light_vec = scratch
                        .blightvec
                        .get(bone)
                        .copied()
                        .unwrap_or(sky.direction);
                    lighting_with_light_vector(flags, normal.vertex, light_vec, sky)
                };
                frame.light_values[lv_index] = lv.to_array();
                if (flags & STUDIO_NF_CHROME) != 0 {
                    let bone = normal.bone.index();
                    let bone_m = bone_matrix(bone);
                    let cached = if let Some(Some(entry)) = scratch.chrome_cache.get(bone) {
                        Some(*entry)
                    } else {
                        let translation = bone_m.w_axis.truncate();
                        let tmp = (translation - viewer_origin).normalize_or_zero();
                        let chromeup = tmp.cross(viewer_right).normalize_or_zero();
                        let chromeright = tmp.cross(chromeup).normalize_or_zero();
                        let mut inv = bone_m;
                        inv.w_axis = Vec4::new(0.0, 0.0, 0.0, 1.0);
                        inv = inv.inverse();
                        let up_bone = inv.transform_vector3(-chromeup);
                        let right_bone = inv.transform_vector3(chromeright);
                        if let Some(slot) = scratch.chrome_cache.get_mut(bone) {
                            *slot = Some((up_bone, right_bone));
                        }
                        Some((up_bone, right_bone))
                    };
                    if let Some((up_bone, right_bone)) = cached {
                        let s = (normal.vertex.dot(right_bone) + 1.0) * 0.5;
                        let t = (normal.vertex.dot(up_bone) + 1.0) * 0.5;
                        frame.chrome[lv_index] = [s, t];
                    }
                }
            }
            normals_cursor += 1;
            lv_index += 1;
        }
    }
}

#[derive(Clone, Copy)]
struct TriVertex {
    vertex_index: i16,
    normal_index: i16,
    s: i16,
    t: i16,
}

fn parse_primitives(triangles: &[i16], mut emit: impl FnMut([TriVertex; 3])) {
    let vertex_at = |base: usize| TriVertex {
        vertex_index: triangles[base],
        normal_index: triangles[base + 1],
        s: triangles[base + 2],
        t: triangles[base + 3],
    };
    let mut i = 0usize;
    while i < triangles.len() {
        let cmd = triangles[i];
        i += 1;
        if cmd == 0 {
            break;
        }
        let count = i32::from(cmd).unsigned_abs() as usize;
        if count == 0 || i + count * 4 > triangles.len() {
            break;
        }
        if cmd < 0 {
            if count >= 3 {
                let first = vertex_at(i);
                for j in 1..count - 1 {
                    emit([first, vertex_at(i + j * 4), vertex_at(i + (j + 1) * 4)]);
                }
            }
        } else {
            for j in 0..count.saturating_sub(2) {
                let (a, b, c) = if j % 2 == 0 {
                    (j, j + 1, j + 2)
                } else {
                    (j + 1, j, j + 2)
                };
                emit([
                    vertex_at(i + a * 4),
                    vertex_at(i + b * 4),
                    vertex_at(i + c * 4),
                ]);
            }
        }
        i += count * 4;
    }
}

fn fill_sorted_meshes(
    editable: &EditableStudioModel,
    model: &StudioSubModel,
    skin: i32,
    meshes: &mut Vec<(usize, i32)>,
) {
    meshes.clear();
    for (index, mesh) in model.meshes.iter().enumerate() {
        let flags = texture_index_for_mesh(editable, mesh, skin)
            .map(|ti| editable.textures[ti].flags)
            .unwrap_or(0);
        meshes.push((index, flags));
    }
    // Legacy CompareSortedMeshes: non-additive before additive; masked before non-masked.
    meshes.sort_by_key(|&(_, flags)| {
        (
            i32::from((flags & STUDIO_NF_ADDITIVE) != 0),
            i32::from((flags & STUDIO_NF_MASKED) == 0),
        )
    });
}

fn vertex_for_mesh_tri(
    editable: &EditableStudioModel,
    _model: &StudioSubModel,
    frame: &ModelFrame,
    texture_index: Option<usize>,
    flags: i32,
    vertex: TriVertex,
    transparency: f32,
) -> WorldVertex {
    let v_idx = usize::try_from(vertex.vertex_index).unwrap_or(usize::MAX);
    let n_idx = usize::try_from(vertex.normal_index).unwrap_or(usize::MAX);
    let world = frame.xformverts.get(v_idx).copied().unwrap_or(Vec3::ZERO);
    let color = if (flags & STUDIO_NF_ADDITIVE) != 0 {
        [1.0, 1.0, 1.0, transparency]
    } else {
        let lv = frame
            .light_values
            .get(n_idx)
            .copied()
            .unwrap_or([0.0, 0.0, 0.0]);
        [lv[0], lv[1], lv[2], transparency]
    };
    let mut uv = [0.0f32, 0.0];
    if let Some(texture_index) = texture_index {
        if (flags & STUDIO_NF_CHROME) != 0 {
            uv = frame.chrome.get(n_idx).copied().unwrap_or([0.0, 0.0]);
        } else if (flags as u32 & STUDIO_NF_UV_COORDS) != 0 {
            uv = [
                half_to_float(vertex.s as u16),
                half_to_float(vertex.t as u16),
            ];
        } else {
            let texture = &editable.textures[texture_index];
            let w = texture.data.width;
            let h = texture.data.height;
            uv = [
                if w > 0 {
                    f32::from(vertex.s) / w as f32
                } else {
                    0.0
                },
                if h > 0 {
                    f32::from(vertex.t) / h as f32
                } else {
                    0.0
                },
            ];
        }
    }
    WorldVertex {
        world,
        color,
        uv,
        flags: if (flags & STUDIO_NF_MASKED) != 0 {
            FLAG_MASKED
        } else {
            0
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_model_fill(
    builder: &mut Builder,
    editable: &EditableStudioModel,
    model: &StudioSubModel,
    frame: &ModelFrame,
    scene: &SceneState,
    cull: CullMode,
    transparency: f32,
    skin: i32,
    mesh_order: &mut Vec<(usize, i32)>,
) {
    let textured = scene.render_mode == RenderMode::TextureShaded;
    let flat = scene.render_mode == RenderMode::FlatShaded;
    fill_sorted_meshes(editable, model, skin, mesh_order);
    for &(mesh_index, flags) in mesh_order.iter() {
        let mesh = &model.meshes[mesh_index];
        let texture_index = texture_index_for_mesh(editable, mesh, skin);
        let additive = (flags & STUDIO_NF_ADDITIVE) != 0;
        let pipeline = if textured {
            if additive {
                PipelineId::TriTexAdditive
            } else if transparency < 1.0 {
                PipelineId::TriTexAlpha
            } else {
                PipelineId::TriTexOpaque
            }
        } else if additive {
            PipelineId::TriColorAdditive
        } else if transparency < 1.0 {
            PipelineId::TriColorAlpha
        } else {
            PipelineId::TriColorOpaque
        };
        let start = builder.begin();
        parse_primitives(&mesh.triangles, |tri| {
            builder.drawn_polygons += 1;
            let mut verts = [
                vertex_for_mesh_tri(
                    editable,
                    model,
                    frame,
                    texture_index,
                    flags,
                    tri[0],
                    transparency,
                ),
                vertex_for_mesh_tri(
                    editable,
                    model,
                    frame,
                    texture_index,
                    flags,
                    tri[1],
                    transparency,
                ),
                vertex_for_mesh_tri(
                    editable,
                    model,
                    frame,
                    texture_index,
                    flags,
                    tri[2],
                    transparency,
                ),
            ];
            if flat {
                let flat_color = verts[2].color;
                verts[0].color = flat_color;
                verts[1].color = flat_color;
                verts[2].color = flat_color;
            }
            builder.push_triangle_world(verts, cull);
        });
        builder.finish(start, pipeline, if textured { texture_index } else { None });
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_model_wireframe(
    builder: &mut Builder,
    editable: &EditableStudioModel,
    model: &StudioSubModel,
    frame: &ModelFrame,
    scene: &SceneState,
    transparency: f32,
    override_color: Option<[f32; 4]>,
    skin: i32,
    mesh_order: &mut Vec<(usize, i32)>,
) {
    fill_sorted_meshes(editable, model, skin, mesh_order);
    for &(mesh_index, flags) in mesh_order.iter() {
        let mesh = &model.meshes[mesh_index];
        let texture_index = texture_index_for_mesh(editable, mesh, skin);
        let additive = (flags & STUDIO_NF_ADDITIVE) != 0;
        let pipeline = if override_color.is_some() {
            if transparency < 1.0 {
                PipelineId::LineColorAlpha
            } else {
                PipelineId::LineColorOpaque
            }
        } else if additive {
            PipelineId::LineColorAdditive
        } else if transparency < 1.0 {
            PipelineId::LineColorAlpha
        } else {
            PipelineId::LineColorOpaque
        };
        let start = builder.begin();
        parse_primitives(&mesh.triangles, |tri| {
            builder.drawn_polygons += 1;
            let mut verts = [
                vertex_for_mesh_tri(
                    editable,
                    model,
                    frame,
                    texture_index,
                    flags,
                    tri[0],
                    transparency,
                ),
                vertex_for_mesh_tri(
                    editable,
                    model,
                    frame,
                    texture_index,
                    flags,
                    tri[1],
                    transparency,
                ),
                vertex_for_mesh_tri(
                    editable,
                    model,
                    frame,
                    texture_index,
                    flags,
                    tri[2],
                    transparency,
                ),
            ];
            if let Some(color) = override_color {
                for v in &mut verts {
                    v.color = color;
                }
            }
            let bias = 0.0;
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                builder.line_world_bias(verts[a], verts[b], bias);
            }
        });
        builder.finish(start, pipeline, None);
        let _ = scene;
    }
}

fn shadow_points(
    _model: &StudioSubModel,
    frame: &ModelFrame,
    sky: &Light,
    floor_height: f32,
) -> Vec<Vec3> {
    let shadow_height = floor_height + 1.0;
    let shade = -sky.direction;
    frame
        .xformverts
        .iter()
        .map(|v| {
            let light_distance = v.z - floor_height;
            Vec3::new(
                v.x - shade.x * light_distance,
                v.y - shade.y * light_distance,
                shadow_height,
            )
        })
        .collect()
}

fn emit_shadow(
    builder: &mut Builder,
    model: &StudioSubModel,
    frame: &ModelFrame,
    scene: &SceneState,
    transparency: f32,
    cull: CullMode,
) {
    let points = shadow_points(model, frame, &scene.sky_light, scene.ground_origin[2]);
    let color = [0.0, 0.0, 0.0, 0.5 * transparency];
    let pipeline = if scene.fix_shadow_z_fighting {
        PipelineId::TriColorAlphaLessNoWrite
    } else {
        PipelineId::TriColorAlphaLess
    };
    for mesh in &model.meshes {
        let start = builder.begin();
        parse_primitives(&mesh.triangles, |tri| {
            builder.drawn_polygons += 1;
            let mut verts = [WorldVertex {
                world: Vec3::ZERO,
                color,
                uv: [0.0, 0.0],
                flags: 0,
            }; 3];
            for (i, tv) in tri.iter().enumerate() {
                let idx = usize::try_from(tv.vertex_index).unwrap_or(usize::MAX);
                verts[i].world = points.get(idx).copied().unwrap_or(Vec3::ZERO);
            }
            builder.push_triangle_world(verts, cull);
        });
        builder.finish(start, pipeline, None);
    }
    let _ = scene.render_mode;
}

fn emit_shadow_wireframe(
    builder: &mut Builder,
    model: &StudioSubModel,
    frame: &ModelFrame,
    color: [f32; 4],
    scene: &SceneState,
) {
    let points = shadow_points(model, frame, &scene.sky_light, scene.ground_origin[2]);
    let start = builder.begin();
    for mesh in &model.meshes {
        parse_primitives(&mesh.triangles, |tri| {
            builder.drawn_polygons += 1;
            let mut verts = [WorldVertex {
                world: Vec3::ZERO,
                color,
                uv: [0.0, 0.0],
                flags: 0,
            }; 3];
            for (i, tv) in tri.iter().enumerate() {
                let idx = usize::try_from(tv.vertex_index).unwrap_or(usize::MAX);
                verts[i].world = points.get(idx).copied().unwrap_or(Vec3::ZERO);
            }
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                builder.line_world_bias(verts[a], verts[b], 0.0);
            }
        });
    }
    builder.finish(start, PipelineId::LineColorLessAlpha, None);
}

#[allow(clippy::too_many_arguments)]
fn emit_model_overlays(
    builder: &mut Builder,
    editable: &EditableStudioModel,
    bones: &[Mat4],
    bone_matrix: &impl Fn(usize) -> Mat4,
    camera: &StudioCamera,
    scene: &SceneState,
    transparency: f32,
    bodygroup: i32,
) {
    let _ = editable;
    let _ = camera;
    let _ = transparency;
    // Bones overlay.
    if scene.show_bones {
        let start = builder.begin();
        for (i, bone) in editable.bones.iter().enumerate() {
            let transform = bone_matrix_of(bones, i);
            let head = transform.w_axis.truncate();
            if let Some(parent) = bone.parent {
                let parent_transform = bone_matrix_of(bones, parent.index());
                let tail = parent_transform.w_axis.truncate();
                builder.line_world(
                    WorldVertex {
                        world: tail,
                        color: [1.0, 0.7, 0.0, 1.0],
                        uv: [0.0, 0.0],
                        flags: 0,
                    },
                    WorldVertex {
                        world: head,
                        color: [1.0, 0.7, 0.0, 1.0],
                        uv: [0.0, 0.0],
                        flags: 0,
                    },
                );
            }
        }
        builder.finish(start, PipelineId::LineColorNoDepth, None);
        // Points are emitted after all bone lines? Legacy emits per bone interleaved; keep
        // interleaving by emitting point squares in a second screen-space batch per bone order.
        // (We rebuild interleaved below via screen quads.)
        let point_start = builder.begin();
        for (i, bone) in editable.bones.iter().enumerate() {
            let transform = bone_matrix_of(bones, i);
            let head = transform.w_axis.truncate();
            if let Some(parent) = bone.parent {
                let parent_transform = bone_matrix_of(bones, parent.index());
                let tail = parent_transform.w_axis.truncate();
                push_screen_point(builder, tail, [0.0, 0.0, 0.8, 1.0], 3.0);
                push_screen_point(builder, head, [0.0, 0.0, 0.8, 1.0], 3.0);
            } else {
                push_screen_point(builder, head, [0.8, 0.0, 0.0, 1.0], 5.0);
            }
        }
        builder.finish(point_start, PipelineId::TriColorNoDepth, None);
    }
    // Attachments.
    if scene.show_attachments {
        let start = builder.begin();
        for attachment in &editable.attachments {
            let transform = bone_matrix(attachment.bone.index());
            let origin = transform
                * Vec4::new(
                    attachment.origin.x,
                    attachment.origin.y,
                    attachment.origin.z,
                    1.0,
                );
            let origin = origin.truncate();
            for vec in attachment.vectors {
                let endpoint = transform * Vec4::new(vec.x, vec.y, vec.z, 1.0);
                let endpoint = endpoint.truncate();
                builder.line_world(
                    WorldVertex {
                        world: origin,
                        color: [1.0, 0.0, 0.0, 1.0],
                        uv: [0.0, 0.0],
                        flags: 0,
                    },
                    WorldVertex {
                        world: endpoint,
                        color: [1.0, 1.0, 1.0, 1.0],
                        uv: [0.0, 0.0],
                        flags: 0,
                    },
                );
            }
        }
        builder.finish(start, PipelineId::LineColorNoDepth, None);
        let start = builder.begin();
        for attachment in &editable.attachments {
            let transform = bone_matrix(attachment.bone.index());
            let origin = transform
                * Vec4::new(
                    attachment.origin.x,
                    attachment.origin.y,
                    attachment.origin.z,
                    1.0,
                );
            push_screen_point(builder, origin.truncate(), [0.0, 1.0, 0.0, 1.0], 5.0);
        }
        builder.finish(start, PipelineId::TriColorNoDepth, None);
    }
    // Eye position.
    if scene.show_eye_position {
        let start = builder.begin();
        push_screen_point(builder, editable.eye_position, [1.0, 0.0, 1.0, 1.0], 7.0);
        builder.finish(start, PipelineId::TriColorNoDepth, None);
    }
    // Hitboxes.
    if scene.show_hitboxes {
        let depth_test = transparency >= 1.0;
        for hitbox in &editable.hitboxes {
            let transform = bone_matrix(hitbox.bone.index());
            let points = box_points(transform, hitbox.min, hitbox.max);
            emit_outlined_box(
                builder,
                &points,
                [128.0 / 255.0, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 128.0 / 255.0],
                depth_test,
                scene,
            );
        }
    }
    // Normals.
    if scene.show_normals {
        let start = builder.begin();
        for bodypart in &editable.bodyparts {
            let Some(model) = bodypart_model(bodypart, bodygroup) else {
                continue;
            };
            let mut xformverts = Vec::with_capacity(model.vertices.len());
            for vertex in &model.vertices {
                let m = bone_matrix(vertex.bone.index());
                let p = m * Vec4::new(vertex.vertex.x, vertex.vertex.y, vertex.vertex.z, 1.0);
                xformverts.push(p.truncate());
            }
            let mut xformnorms = Vec::with_capacity(model.normals.len());
            for normal in &model.normals {
                let mut m = bone_matrix(normal.bone.index());
                m.w_axis = Vec4::new(0.0, 0.0, 0.0, 1.0);
                let n = m * Vec4::new(normal.vertex.x, normal.vertex.y, normal.vertex.z, 1.0);
                xformnorms.push(n.truncate());
            }
            for mesh in &model.meshes {
                parse_primitives(&mesh.triangles, |tri| {
                    for tv in tri {
                        let vi = usize::try_from(tv.vertex_index).unwrap_or(usize::MAX);
                        let ni = usize::try_from(tv.normal_index).unwrap_or(usize::MAX);
                        let vertex = xformverts.get(vi).copied().unwrap_or(Vec3::ZERO);
                        let normal = xformnorms.get(ni).copied().unwrap_or(Vec3::ZERO);
                        builder.line_world(
                            WorldVertex {
                                world: vertex,
                                color: [1.0, 1.0, 1.0, 1.0],
                                uv: [0.0, 0.0],
                                flags: 0,
                            },
                            WorldVertex {
                                world: vertex + normal,
                                color: [1.0, 1.0, 1.0, 1.0],
                                uv: [0.0, 0.0],
                                flags: 0,
                            },
                        );
                    }
                });
            }
        }
        builder.finish(start, PipelineId::LineColorOpaque, None);
    }
}

fn screen_pos(builder: &Builder, world: Vec3) -> Option<(f32, f32)> {
    let clip = builder.clip_world(world);
    if clip.w <= 0.0 {
        return None;
    }
    let nx = clip.x / clip.w;
    let ny = clip.y / clip.w;
    let x = (nx * 0.5 + 0.5) * builder.width;
    let y = (1.0 - (ny * 0.5 + 0.5)) * builder.height;
    Some((x, y))
}

fn push_pixel_point(builder: &mut Builder, col: f32, row: f32, size: f32, color: [f32; 4]) {
    let half = (size - 1.0) * 0.5;
    builder.screen_rect(
        col - half,
        row - half,
        col + half + 1.0,
        row + half + 1.0,
        color,
    );
}

fn push_window_point(builder: &mut Builder, x_tl: f32, y_tl: f32, color: [f32; 4], size: f32) {
    // GL snaps point centers to the nearest integer window coordinate (window origin is
    // bottom-left, and framebuffer rows are flipped back to top-left for the image).
    let col = x_tl.round();
    let win_y = (builder.height - y_tl).round();
    let row = builder.height - 1.0 - win_y;
    push_pixel_point(builder, col, row, size, color);
}

fn push_screen_point(builder: &mut Builder, world: Vec3, color: [f32; 4], size: f32) {
    let Some((x, y)) = screen_pos(builder, world) else {
        return;
    };
    push_window_point(builder, x, y, color, size);
}

fn box_points(transform: Mat4, min: Vec3, max: Vec3) -> [Vec3; 8] {
    let corners = [
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(max.x, max.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(min.x, min.y, max.z),
    ];
    let mut out = [Vec3::ZERO; 8];
    for (i, corner) in corners.iter().enumerate() {
        let p = transform * Vec4::new(corner.x, corner.y, corner.z, 1.0);
        out[i] = p.truncate();
    }
    out
}

fn emit_outlined_box(
    builder: &mut Builder,
    points: &[Vec3; 8],
    face_color: [f32; 4],
    border_color: [f32; 4],
    depth_test: bool,
    scene: &SceneState,
) {
    let _ = scene;
    // DrawBox emits three GL_QUAD_STRIP sequences.
    let strips: [[usize; 10]; 1] = [[0, 1, 2, 3, 4, 5, 6, 7, 0, 1]];
    let extra_strips: [[usize; 4]; 2] = [[6, 0, 4, 2], [1, 7, 3, 5]];
    let mut quads: Vec<[usize; 4]> = Vec::new();
    let strip = strips[0];
    for i in 0..4 {
        let a = strip[i * 2];
        let b = strip[i * 2 + 1];
        let c = strip[i * 2 + 2];
        let d = strip[i * 2 + 3];
        quads.push([a, b, c, d]);
    }
    for s in extra_strips {
        quads.push(s);
    }
    if !depth_test {
        // Legacy disables depth test for hitboxes when transparency < 1; not used with default.
    }
    // Fill faces (depth write disabled, blend alpha, cull front).
    let fill_pipe = PipelineId::TriColorAlphaNoWrite;
    let start = builder.begin();
    for [a, b, c, d] in &quads {
        // GL_QUAD_STRIP quad boundary order a,b,d,c.
        let pa = points[*a];
        let pb = points[*b];
        let pc = points[*c];
        let pd = points[*d];
        let v = |world: Vec3| WorldVertex {
            world,
            color: face_color,
            uv: [0.0, 0.0],
            flags: 0,
        };
        builder.push_triangle_world([v(pa), v(pb), v(pd)], CullMode::Front);
        builder.push_triangle_world([v(pa), v(pd), v(pc)], CullMode::Front);
    }
    builder.finish(start, fill_pipe, None);
    // Edge lines (blend alpha, depth write enabled, cull disabled). For QUAD_STRIP polygon
    // mode line, each quad emits its four boundary edges.
    let start = builder.begin();
    for [a, b, c, d] in &quads {
        let mut edge = |i: usize, j: usize| {
            builder.line_world_bias(
                WorldVertex {
                    world: points[i],
                    color: border_color,
                    uv: [0.0, 0.0],
                    flags: 0,
                },
                WorldVertex {
                    world: points[j],
                    color: border_color,
                    uv: [0.0, 0.0],
                    flags: 0,
                },
                1e-6,
            );
        };
        // boundary order a,b,d,c
        edge(*a, *b);
        edge(*b, *d);
        edge(*d, *c);
        edge(*c, *a);
    }
    builder.finish(start, PipelineId::LineColorAlpha, None);
}

fn emit_ground(builder: &mut Builder, scene: &SceneState) {
    if !scene.show_ground {
        return;
    }
    let vertex_coord = scene.ground_length / 2.0;
    let [ox, oy, z] = scene.ground_origin;
    let color = [
        f32::from(scene.ground_color[0]) / 255.0,
        f32::from(scene.ground_color[1]) / 255.0,
        f32::from(scene.ground_color[2]) / 255.0,
        scene.ground_alpha,
    ];
    // DrawGroundQuad GL_TRIANGLE_STRIP order: (-x,+y),(-x,-y),(+x,+y),(+x,-y).
    let corners = [
        Vec3::new(ox - vertex_coord, oy + vertex_coord, z),
        Vec3::new(ox - vertex_coord, oy - vertex_coord, z),
        Vec3::new(ox + vertex_coord, oy + vertex_coord, z),
        Vec3::new(ox + vertex_coord, oy - vertex_coord, z),
    ];
    let v = |world: Vec3| WorldVertex {
        world,
        color,
        uv: [0.0, 0.0],
        flags: 0,
    };
    let start = builder.begin();
    // GL_TRIANGLE_STRIP: triangles (0,1,2) and (2,1,3).
    builder.push_triangle_world(
        [v(corners[0]), v(corners[1]), v(corners[2])],
        CullMode::None,
    );
    builder.push_triangle_world(
        [v(corners[2]), v(corners[1]), v(corners[3])],
        CullMode::None,
    );
    builder.finish(start, PipelineId::TriColorAlpha, None);
}

fn emit_scene_overlays(builder: &mut Builder, editable: &EditableStudioModel, scene: &SceneState) {
    // Axes overlay.
    if scene.show_axes {
        let start = builder.begin();
        let axes = [
            (Vec3::new(50.0, 0.0, 0.0), [1.0, 0.0, 0.0, 1.0]),
            (Vec3::new(0.0, 50.0, 0.0), [0.0, 1.0, 0.0, 1.0]),
            (Vec3::new(0.0, 0.0, 50.0), [0.0, 0.0, 1.0, 1.0]),
        ];
        for (end, color) in axes {
            builder.line_world(
                WorldVertex {
                    world: Vec3::ZERO,
                    color,
                    uv: [0.0, 0.0],
                    flags: 0,
                },
                WorldVertex {
                    world: end,
                    color,
                    uv: [0.0, 0.0],
                    flags: 0,
                },
            );
        }
        builder.finish(start, PipelineId::LineColorNoDepth, None);
    }
    if scene.show_player_hitbox {
        let pts = box_points(
            Mat4::IDENTITY,
            Vec3::new(-16.0, -16.0, 0.0),
            Vec3::new(16.0, 16.0, 72.0),
        );
        emit_outlined_box(
            builder,
            &pts,
            [0.0, 1.0, 0.0, 0.5],
            [0.0, 0.5, 0.0, 1.0],
            true,
            scene,
        );
    }
    if scene.show_bbox {
        let pts = box_points(Mat4::IDENTITY, editable.bounding_min, editable.bounding_max);
        emit_outlined_box(
            builder,
            &pts,
            [1.0, 1.0, 0.0, 0.5],
            [0.5, 0.5, 0.0, 1.0],
            true,
            scene,
        );
    }
    if scene.show_cbox {
        let pts = box_points(Mat4::IDENTITY, editable.clipping_min, editable.clipping_max);
        emit_outlined_box(
            builder,
            &pts,
            [1.0, 0.5, 0.0, 0.5],
            [0.5, 0.25, 0.0, 1.0],
            true,
            scene,
        );
    }
    emit_2d_overlays(builder, scene);
}

fn emit_2d_overlays(builder: &mut Builder, scene: &SceneState) {
    if scene.show_crosshair {
        let cx = (builder.width * 0.5).floor();
        let cy = (builder.height * 0.5).floor();
        let color = [1.0, 0.0, 0.0, 1.0];
        let start = builder.begin();
        // GL_POINTS size 3 at (cx - 1, cy + 1) per legacy integer math.
        push_window_point(builder, cx - 1.0, cy + 1.0, color, 3.0);
        builder.finish(start, PipelineId::TriColorNoDepth, None);
        let start = builder.begin();
        // GL width-3 crosshair arms: horizontal arms cover rows cy-1..cy+1 and x from the
        // first endpoint up to (not including) the second; vertical arms cover cols cx-2..cx.
        let h = 3.0f32;
        let half_f = (h - 1.0) * 0.5;
        let segments = [
            ((cx - 5.0, cy), (cx - 15.0, cy)),
            ((cx + 5.0, cy), (cx + 15.0, cy)),
            ((cx, cy - 5.0), (cx, cy - 15.0)),
            ((cx, cy + 5.0), (cx, cy + 15.0)),
        ];
        for ((x0, y0), (x1, y1)) in segments {
            if y0 == y1 {
                builder.screen_rect(
                    x0.min(x1),
                    y0 - half_f,
                    x0.max(x1),
                    y0 + half_f + 1.0,
                    color,
                );
            } else {
                builder.screen_rect(
                    x0 - half_f - 1.0,
                    y0.min(y1),
                    x0 + half_f,
                    y0.max(y1),
                    color,
                );
            }
        }
        builder.finish(start, PipelineId::TriColorNoDepth, None);
    }
    if scene.show_guidelines {
        let color = [1.0, 0.0, 0.0, 1.0];
        let cx = (builder.width * 0.5).floor() - 1.0;
        let cy_limit = (builder.height * 0.5).floor() + 15.0;
        let start = builder.begin();
        let mut y_pos = builder.height - 5.0;
        while y_pos >= cy_limit {
            builder.screen_rect(cx - 0.5, y_pos - 0.5, cx + 0.5, y_pos + 0.5, color);
            y_pos -= 10.0;
        }
        builder.finish(start, PipelineId::TriColorNoDepth, None);
        let start = builder.begin();
        let mut y_pos = builder.height - 8.0;
        while y_pos >= (builder.height * 0.5).floor() + 20.0 {
            let x0 = (builder.width * 0.5).floor();
            builder.screen_rect(x0 - 0.5, y_pos - 5.0, x0 + 0.5, y_pos, color);
            y_pos -= 10.0;
        }
        builder.finish(start, PipelineId::TriColorNoDepth, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hlam_core::bones::{BoneTransformInfo, BoneTransformer};

    #[test]
    fn legacy_shader_is_valid_wgsl() {
        let result =
            rune_wgsl::parse_and_validate_with_caps(SHADER, rune_wgsl::WgslCapabilities::all());
        assert!(result.is_ok(), "legacy shader invalid: {:?}", result.err());
    }

    #[test]
    fn legacy_gpu_renders_visual_fixture_headlessly() {
        let Ok(mut gpu) = LegacyGpuRenderer::new() else {
            return;
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("visual")
            .join("models");
        let path = root.join("visual").join("visual.mdl");
        let model = hlam_core::load_from_path(&path).expect("fixture");
        let editable = hlam_core::convert_to_editable(&model).expect("editable");
        let seq = if editable.sequences.is_empty() { -1 } else { 0 };
        let info = BoneTransformInfo::with_sequence(seq, 0.0);
        let mut transformer = BoneTransformer::new();
        let bones = transformer.set_up_bones(&editable, &info);
        let mut camera = StudioCamera::centered_x(Vec3::splat(-4.0), Vec3::splat(4.0));
        camera.set_window_size(320, 180);
        let scene = SceneState {
            show_ground: false,
            ..SceneState::default()
        };
        let image = gpu
            .render(&editable, &bones[..], &camera, &scene, 320, 180)
            .expect("render");
        assert_eq!(image.width, 320);
        let bg = image.get_pixel(0, 0);
        assert_eq!(bg, [63, 127, 127, 255]);
        let non_bg = image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| **px != bg)
            .count();
        assert!(non_bg > 100, "rendered {non_bg} non-background pixels");
    }

    #[test]
    fn legacy_gpu_draws_background_image_stretch_contain_and_transparency() {
        let Ok(mut gpu) = LegacyGpuRenderer::new() else {
            return;
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("visual")
            .join("models");
        let path = root.join("visual").join("visual.mdl");
        let model = hlam_core::load_from_path(&path).expect("fixture");
        let mut editable = hlam_core::convert_to_editable(&model).expect("editable");
        editable.bodyparts.clear();
        let seq = if editable.sequences.is_empty() { -1 } else { 0 };
        let info = BoneTransformInfo::with_sequence(seq, 0.0);
        let mut transformer = BoneTransformer::new();
        let bones = transformer.set_up_bones(&editable, &info)[..].to_vec();
        let mut camera = StudioCamera::centered_x(Vec3::splat(-4.0), Vec3::splat(4.0));
        camera.set_window_size(64, 64);
        let scene = SceneState {
            show_ground: false,
            ..SceneState::default()
        };
        let mut image = RenderImage::new(2, 1);
        image.clear([200, 30, 60, 255]);
        let background = BackgroundImage::from_render_image(image);

        gpu.set_background_image(Some(&background), true, BackgroundFit::Stretch);
        let stretched = gpu
            .render(&editable, &bones, &camera, &scene, 64, 64)
            .expect("render stretch");
        assert_eq!(stretched.get_pixel(1, 1), [200, 30, 60, 255]);
        assert_eq!(stretched.get_pixel(62, 62), [200, 30, 60, 255]);

        gpu.set_background_image(Some(&background), true, BackgroundFit::Contain);
        let contained = gpu
            .render(&editable, &bones, &camera, &scene, 64, 64)
            .expect("render contain");
        assert_eq!(contained.get_pixel(1, 1), [63, 127, 127, 255]);
        assert_eq!(contained.get_pixel(32, 15), [63, 127, 127, 255]);
        assert_eq!(contained.get_pixel(32, 20), [200, 30, 60, 255]);
        assert_eq!(contained.get_pixel(32, 62), [63, 127, 127, 255]);

        let mut transparent = scene.clone();
        transparent.transparent_background = true;
        gpu.set_background_image(Some(&background), true, BackgroundFit::Stretch);
        let clear = gpu
            .render(&editable, &bones, &camera, &transparent, 64, 64)
            .expect("render transparent");
        assert_eq!(clear.get_pixel(1, 1)[3], 0);

        gpu.set_background_image(Some(&background), false, BackgroundFit::Stretch);
        let hidden = gpu
            .render(&editable, &bones, &camera, &scene, 64, 64)
            .expect("render hidden");
        assert_eq!(hidden.get_pixel(1, 1), [63, 127, 127, 255]);
    }
}
