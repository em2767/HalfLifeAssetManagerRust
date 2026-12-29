//! GPU renderer using Rune's `rune-gpu` stack (D3D12 on Windows, Vulkan on Linux) with WGSL
//! shaders compiled through `rune-wgsl-gpu` (same pinned Rune rev).
//!
//! Mirrors the CPU reference feature set: skinned model triangles (1/4 weights), textures with
//! palette remap/masked/fullbright/chrome/additive, flat/smooth/wireframe modes, unlit ground and
//! overlay line geometry, offscreen depth-tested rendering and RGBA8 PNG readback.

use glam::Mat4;
use hlam_core::bones::MAXSTUDIOBONES;
use hlam_core::flags::*;

use crate::image::RenderImage;
use crate::render::{RenderModel, RenderTriangle, skin_vertex_normal, skin_vertex_position};
use crate::scene::{RenderMode, SceneState};
use crate::texture::TextureImage;

const VERTEX_STRIDE: u64 = 84;
const FLAG_UNLIT: u32 = 256;
const TARGET_FORMAT: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Depth32Float;

const SHADER: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> bones: array<mat4x4<f32>>;
@group(0) @binding(2) var tex: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) bones: vec4<u32>,
    @location(4) weights: vec4<f32>,
    @location(5) color: vec4<f32>,
    @location(6) flags: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) flags: u32,
};

@vertex
fn vs(in: VsIn) -> VsOut {
    var out: VsOut;
    if ((in.flags & 256u) != 0u) {
        out.clip = globals.view_proj * vec4<f32>(in.pos, 1.0);
        out.normal = in.normal;
    } else {
        var wp = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        var wn = vec3<f32>(0.0, 0.0, 0.0);
        var used = 0.0;
        for (var i = 0u; i < 4u; i = i + 1u) {
            let w = in.weights[i];
            if (w > 0.0) {
                let m = bones[in.bones[i]];
                wp += (m * vec4<f32>(in.pos, 1.0)) * w;
                wn += (m * vec4<f32>(in.normal, 0.0)).xyz * w;
                used += w;
            }
        }
        if (used > 0.0) {
            wp = wp / used;
            out.clip = globals.view_proj * wp;
            out.normal = wn;
        } else {
            out.clip = globals.view_proj * vec4<f32>(in.pos, 1.0);
            out.normal = in.normal;
        }
    }
    out.uv = in.uv;
    out.color = in.color;
    out.flags = in.flags;
    return out;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(tex, samp, in.uv) * in.color;
    if ((in.flags & 64u) != 0u && texel.a < 0.5) {
        discard;
    }
    if ((in.flags & 256u) != 0u) {
        return texel;
    }
    let n = normalize(in.normal);
    var color = texel.rgb;
    if ((in.flags & 2u) != 0u) {
        color = color * vec3<f32>(0.5 + 0.5 * n.x, 0.5 + 0.5 * n.y, 0.5 + 0.5 * n.z);
    }
    if ((in.flags & 4u) == 0u) {
        let ndl = max(dot(n, -normalize(globals.light_dir.xyz)), 0.0);
        let l = globals.params.x + globals.params.y * ndl;
        color = color * globals.light_color.rgb * l;
    }
    return vec4<f32>(color, texel.a);
}
"#;

struct VertexBytes(Vec<u8>);

impl VertexBytes {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn push_f32(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn push_u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        pos: [f32; 3],
        normal: [f32; 3],
        uv: [f32; 2],
        bones: [u32; 4],
        weights: [f32; 4],
        color: [f32; 4],
        flags: u32,
    ) {
        for v in pos {
            self.push_f32(v);
        }
        for v in normal {
            self.push_f32(v);
        }
        for v in uv {
            self.push_f32(v);
        }
        for v in bones {
            self.push_u32(v);
        }
        for v in weights {
            self.push_f32(v);
        }
        for v in color {
            self.push_f32(v);
        }
        self.push_u32(flags);
    }

    fn len_vertices(&self) -> u32 {
        (self.0.len() as u64 / VERTEX_STRIDE) as u32
    }
}

struct GpuTexture {
    _texture: rune_gpu::Texture,
    view: rune_gpu::TextureView,
}

pub struct GpuRenderer {
    device: rune_gpu::Device,
    queue: rune_gpu::Queue,
    bind_group_layout: rune_gpu::BindGroupLayout,
    opaque: rune_gpu::RenderPipeline,
    alpha: rune_gpu::RenderPipeline,
    additive: rune_gpu::RenderPipeline,
    line: rune_gpu::RenderPipeline,
    sampler: rune_gpu::Sampler,
    globals_buffer: rune_gpu::Buffer,
    bones_buffer: rune_gpu::Buffer,
    white: GpuTexture,
}

fn vertex_attributes() -> [rune_gpu::VertexAttribute; 7] {
    use rune_gpu::VertexFormat as F;
    [
        rune_gpu::VertexAttribute {
            format: F::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        rune_gpu::VertexAttribute {
            format: F::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        rune_gpu::VertexAttribute {
            format: F::Float32x2,
            offset: 24,
            shader_location: 2,
        },
        rune_gpu::VertexAttribute {
            format: F::Uint32x4,
            offset: 32,
            shader_location: 3,
        },
        rune_gpu::VertexAttribute {
            format: F::Float32x4,
            offset: 48,
            shader_location: 4,
        },
        rune_gpu::VertexAttribute {
            format: F::Float32x4,
            offset: 64,
            shader_location: 5,
        },
        rune_gpu::VertexAttribute {
            format: F::Uint32,
            offset: 80,
            shader_location: 6,
        },
    ]
}

impl GpuRenderer {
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
            label: Some("hlam-model"),
            source: rune_gpu::ShaderSource::Wgsl(SHADER.into()),
        });

        let vs = rune_gpu::ShaderStages::VERTEX;
        let fs = rune_gpu::ShaderStages::FRAGMENT;
        let bind_group_layout =
            device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
                label: Some("hlam-bgl"),
                entries: &[
                    rune_gpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: vs | fs,
                        ty: rune_gpu::BindingType::Buffer {
                            ty: rune_gpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    rune_gpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: vs,
                        ty: rune_gpu::BindingType::Buffer {
                            ty: rune_gpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    rune_gpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: fs,
                        ty: rune_gpu::BindingType::Texture {
                            sample_type: rune_gpu::TextureSampleType::Float { filterable: true },
                            view_dimension: rune_gpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    rune_gpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: fs,
                        ty: rune_gpu::BindingType::Sampler(rune_gpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let pipeline_layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
            label: Some("hlam-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let attributes = vertex_attributes();
        let vertex_layout = rune_gpu::VertexBufferLayout {
            array_stride: VERTEX_STRIDE,
            step_mode: rune_gpu::VertexStepMode::Vertex,
            attributes: &attributes,
        };
        let depth_state = |write: bool, compare: rune_gpu::CompareFunction| {
            Some(rune_gpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias: Default::default(),
            })
        };
        let make_pipeline =
            |label: &str,
             topology: rune_gpu::PrimitiveTopology,
             blend: Option<rune_gpu::BlendState>,
             depth: Option<rune_gpu::DepthStencilState>| {
                let target = rune_gpu::ColorTargetState {
                    format: TARGET_FORMAT,
                    blend,
                    write_mask: rune_gpu::ColorWrites::ALL,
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
                        entry_point: Some("fs"),
                        compilation_options: Default::default(),
                        targets: &[Some(target)],
                    }),
                    primitive: rune_gpu::PrimitiveState {
                        topology,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: depth,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let opaque = make_pipeline(
            "opaque",
            rune_gpu::PrimitiveTopology::TriangleList,
            None,
            depth_state(true, rune_gpu::CompareFunction::Less),
        );
        let alpha = make_pipeline(
            "alpha",
            rune_gpu::PrimitiveTopology::TriangleList,
            Some(rune_gpu::BlendState::ALPHA_BLENDING),
            depth_state(true, rune_gpu::CompareFunction::Less),
        );
        let additive = make_pipeline(
            "additive",
            rune_gpu::PrimitiveTopology::TriangleList,
            Some(rune_gpu::BlendState::ADDITIVE),
            depth_state(true, rune_gpu::CompareFunction::Less),
        );
        let line = make_pipeline(
            "overlay-line",
            rune_gpu::PrimitiveTopology::LineList,
            Some(rune_gpu::BlendState::ALPHA_BLENDING),
            depth_state(false, rune_gpu::CompareFunction::Always),
        );

        let sampler = device.create_sampler(&rune_gpu::SamplerDescriptor {
            label: Some("hlam-sampler"),
            address_mode_u: rune_gpu::AddressMode::Repeat,
            address_mode_v: rune_gpu::AddressMode::Repeat,
            address_mode_w: rune_gpu::AddressMode::Repeat,
            mag_filter: rune_gpu::FilterMode::Nearest,
            min_filter: rune_gpu::FilterMode::Nearest,
            ..Default::default()
        });
        let globals_buffer = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("hlam-globals"),
            size: 112,
            usage: rune_gpu::BufferUsages::UNIFORM | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bones_buffer = device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("hlam-bones"),
            size: (MAXSTUDIOBONES * 64) as u64,
            usage: rune_gpu::BufferUsages::STORAGE | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let white_texture = device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("hlam-white"),
            size: rune_gpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: rune_gpu::TextureFormat::Rgba8Unorm,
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
        let white = GpuTexture {
            _texture: white_texture,
            view: white_view,
        };
        Ok(Self {
            device,
            queue,
            bind_group_layout,
            opaque,
            alpha,
            additive,
            line,
            sampler,
            globals_buffer,
            bones_buffer,
            white,
        })
    }

    fn bind_group_for(&self, view: &rune_gpu::TextureView) -> rune_gpu::BindGroup {
        self.device
            .create_bind_group(&rune_gpu::BindGroupDescriptor {
                label: Some("hlam-bind"),
                layout: &self.bind_group_layout,
                entries: &[
                    rune_gpu::BindGroupEntry {
                        binding: 0,
                        resource: self.globals_buffer.as_entire_binding(),
                    },
                    rune_gpu::BindGroupEntry {
                        binding: 1,
                        resource: self.bones_buffer.as_entire_binding(),
                    },
                    rune_gpu::BindGroupEntry {
                        binding: 2,
                        resource: rune_gpu::BindingResource::TextureView(view),
                    },
                    rune_gpu::BindGroupEntry {
                        binding: 3,
                        resource: rune_gpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            })
    }

    fn upload_texture(&self, texture: &TextureImage) -> GpuTexture {
        let width = texture.width.max(1);
        let height = texture.height.max(1);
        let bytes_per_row = width * 4;
        let gpu_texture = self.device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("hlam-texture"),
            size: rune_gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: rune_gpu::TextureFormat::Rgba8Unorm,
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
        GpuTexture {
            _texture: gpu_texture,
            view,
        }
    }

    fn push_triangle(
        out: &mut VertexBytes,
        triangle: &RenderTriangle,
        bones: &[Mat4],
        bone_count: usize,
        white_tex: bool,
    ) {
        let face = (skin_vertex_position(&triangle.vertices[1], bones, bone_count)
            - skin_vertex_position(&triangle.vertices[0], bones, bone_count))
        .cross(
            skin_vertex_position(&triangle.vertices[2], bones, bone_count)
                - skin_vertex_position(&triangle.vertices[0], bones, bone_count),
        )
        .normalize_or_zero();
        let _ = face;
        for vertex in &triangle.vertices {
            let pos = skin_vertex_position(vertex, bones, bone_count);
            let normal = skin_vertex_normal(vertex, bones, bone_count);
            let mut vertex_bones = [0u32; 4];
            let mut weights = [0.0f32; 4];
            if let Some(vw) = vertex.vertex_weights {
                let mut total = 0.0f32;
                let mut first: Option<usize> = None;
                for i in 0..4 {
                    let bone = vw.bone[i];
                    if bone >= 0 && (bone as usize) < bone_count {
                        if first.is_none() {
                            first = Some(i);
                        }
                        vertex_bones[i] = bone as u32;
                        weights[i] = f32::from(vw.weight[i]) / 255.0;
                        total += weights[i];
                    }
                }
                if let Some(first) = first
                    && total < 1.0
                {
                    weights[first] += 1.0 - total;
                }
            } else {
                let bone = vertex.bone.index();
                vertex_bones[0] = if bone < bone_count { bone as u32 } else { 0 };
                weights[0] = 1.0;
            }
            let flags = triangle.flags as u32;
            out.push(
                pos.to_array(),
                normal.to_array(),
                if white_tex {
                    [0.5, 0.5]
                } else {
                    [vertex.u, vertex.v]
                },
                vertex_bones,
                weights,
                if white_tex {
                    [0.8, 0.8, 0.8, 1.0]
                } else {
                    [1.0, 1.0, 1.0, 1.0]
                },
                flags,
            );
        }
    }

    pub fn render(
        &mut self,
        model: &RenderModel,
        bones: &[Mat4],
        view_proj: Mat4,
        scene: &SceneState,
        width: u32,
        height: u32,
    ) -> Result<RenderImage, String> {
        let width = width.max(1);
        let height = height.max(1);
        let bone_count = model.bone_count.min(MAXSTUDIOBONES);
        let mut bone_bytes = vec![0u8; MAXSTUDIOBONES * 64];
        for i in 0..MAXSTUDIOBONES {
            let matrix = bones.get(i).copied().unwrap_or(Mat4::IDENTITY);
            let cols = matrix.to_cols_array();
            for (j, value) in cols.iter().enumerate() {
                bone_bytes[i * 64 + j * 4..i * 64 + j * 4 + 4]
                    .copy_from_slice(&value.to_le_bytes());
            }
        }
        self.queue.write_buffer(&self.bones_buffer, 0, &bone_bytes);

        let clear = if scene.transparent_background {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            scene.background_color
        };
        let light_dir = scene.sky_light.normalized_direction();
        let mut globals = [0f32; 28];
        let cols = view_proj.to_cols_array();
        globals[..16].copy_from_slice(&cols);
        globals[16..19].copy_from_slice(&light_dir.to_array());
        globals[20..23].copy_from_slice(&scene.sky_light.color.to_array());
        globals[24] = scene.sky_light.ambient_factor();
        globals[25] = scene.sky_light.shade_factor();
        globals[26] = match scene.render_mode {
            RenderMode::TextureShaded => 0.0,
            RenderMode::FlatShaded => 1.0,
            RenderMode::SmoothShaded => 2.0,
            RenderMode::Wireframe => 3.0,
        };
        let mut global_bytes = [0u8; 112];
        for (i, value) in globals.iter().enumerate() {
            global_bytes[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        self.queue
            .write_buffer(&self.globals_buffer, 0, &global_bytes);

        let mut textures: Vec<GpuTexture> = model
            .textures
            .iter()
            .map(|texture| self.upload_texture(texture))
            .collect();
        if textures.is_empty() {
            textures.push(self.upload_texture(&TextureImage {
                width: 1,
                height: 1,
                flags: 0,
                rgba: vec![255, 255, 255, 255],
            }));
        }
        let bind_groups: Vec<rune_gpu::BindGroup> = textures
            .iter()
            .map(|texture| self.bind_group_for(&texture.view))
            .collect();
        let white_group = self.bind_group_for(&self.white.view);

        // Model vertices: one draw per triangle (simple and correct for small fixtures).
        let mut draw_vertices = VertexBytes::new();
        let mut draw_ranges: Vec<(u32, u32, usize)> = Vec::new(); // (first, count, bind group index)
        let use_white = matches!(
            scene.render_mode,
            RenderMode::FlatShaded | RenderMode::SmoothShaded | RenderMode::Wireframe
        );
        for triangle in &model.triangles {
            let bind = if use_white {
                usize::MAX
            } else {
                triangle
                    .texture
                    .filter(|&index| index < bind_groups.len())
                    .unwrap_or(usize::MAX)
            };
            if scene.render_mode == RenderMode::Wireframe {
                continue;
            }
            let start = draw_vertices.len_vertices();
            Self::push_triangle(&mut draw_vertices, triangle, bones, bone_count, use_white);
            draw_ranges.push((start, 3, bind));
        }

        // Unlit ground + overlays (stored after model geometry).
        let mut overlay_vertices = VertexBytes::new();
        let ground_range: Option<(u32, u32)> = if scene.show_ground {
            let ground_y = model.bbox_min.y.min(model.cbox_min.y);
            let len = scene.ground_length.max(1.0);
            let color = [
                f32::from(scene.ground_color[0]) / 255.0,
                f32::from(scene.ground_color[1]) / 255.0,
                f32::from(scene.ground_color[2]) / 255.0,
                0.65,
            ];
            let start = overlay_vertices.len_vertices();
            let corners = [
                [-len, ground_y, -len],
                [len, ground_y, -len],
                [len, ground_y, len],
                [-len, ground_y, len],
            ];
            for corner in [
                corners[0], corners[1], corners[2], corners[0], corners[2], corners[3],
            ] {
                overlay_vertices.push(
                    corner,
                    [0.0, 1.0, 0.0],
                    [0.0, 0.0],
                    [0, 0, 0, 0],
                    [0.0; 4],
                    color,
                    FLAG_UNLIT,
                );
            }
            Some((start, 6))
        } else {
            None
        };

        let mut lines: Vec<([f32; 3], [f32; 3], [f32; 4])> = Vec::new();
        let project_world = |p: glam::Vec3| -> [f32; 3] { p.to_array() };
        let line_color = |c: [u8; 3]| -> [f32; 4] {
            [
                f32::from(c[0]) / 255.0,
                f32::from(c[1]) / 255.0,
                f32::from(c[2]) / 255.0,
                1.0,
            ]
        };
        if scene.show_wireframe_overlay || scene.render_mode == RenderMode::Wireframe {
            for triangle in &model.triangles {
                let p = [
                    skin_vertex_position(&triangle.vertices[0], bones, bone_count),
                    skin_vertex_position(&triangle.vertices[1], bones, bone_count),
                    skin_vertex_position(&triangle.vertices[2], bones, bone_count),
                ];
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    lines.push((
                        project_world(p[a]),
                        project_world(p[b]),
                        line_color([235, 235, 235]),
                    ));
                }
            }
        }
        let matrix_of = |i: usize| bones.get(i).copied().unwrap_or(Mat4::IDENTITY);
        if scene.show_axes {
            for (axis, color) in [
                (glam::Vec3::X * 20.0, [255, 60, 60]),
                (glam::Vec3::Y * 20.0, [60, 255, 60]),
                (glam::Vec3::Z * 20.0, [60, 60, 255]),
            ] {
                lines.push(([0.0; 3], project_world(axis), line_color(color)));
            }
        }
        if scene.show_bones {
            for (i, bone) in model.bones.iter().enumerate() {
                let head = matrix_of(i).w_axis.truncate();
                if let Some(parent) = bone.parent {
                    let tail = matrix_of(parent).w_axis.truncate();
                    lines.push((
                        project_world(head),
                        project_world(tail),
                        line_color([255, 220, 0]),
                    ));
                }
                lines.push((
                    project_world(head),
                    project_world(head + glam::Vec3::new(0.5, 0.0, 0.0)),
                    line_color([255, 220, 0]),
                ));
            }
        }
        if scene.show_hitboxes {
            for &(bone, min, max) in &model.hitboxes {
                let m = matrix_of(bone.index());
                let c = |x: f32, y: f32, z: f32| glam::Vec3::new(x, y, z);
                let corners = [
                    c(min.x, min.y, min.z),
                    c(max.x, min.y, min.z),
                    c(max.x, max.y, min.z),
                    c(min.x, max.y, min.z),
                    c(min.x, min.y, max.z),
                    c(max.x, min.y, max.z),
                    c(max.x, max.y, max.z),
                    c(min.x, max.y, max.z),
                ];
                let world: Vec<_> = corners
                    .iter()
                    .map(|&p| project_world(m.transform_point3(p)))
                    .collect();
                for (a, b) in [
                    (0, 1),
                    (1, 2),
                    (2, 3),
                    (3, 0),
                    (4, 5),
                    (5, 6),
                    (6, 7),
                    (7, 4),
                    (0, 4),
                    (1, 5),
                    (2, 6),
                    (3, 7),
                ] {
                    lines.push((world[a], world[b], line_color([255, 80, 80])));
                }
            }
        }
        if scene.show_attachments {
            for &(bone, origin) in &model.attachments {
                let m = matrix_of(bone.index());
                lines.push((
                    project_world(m.w_axis.truncate()),
                    project_world(m.transform_point3(origin)),
                    line_color([0, 255, 255]),
                ));
            }
        }
        if scene.show_bbox || scene.show_cbox {
            let (min, max, color) = if scene.show_cbox {
                (model.cbox_min, model.cbox_max, [80u8, 160, 255])
            } else {
                (model.bbox_min, model.bbox_max, [0u8, 255, 0])
            };
            let c = |x: f32, y: f32, z: f32| [x, y, z];
            let corners = [
                c(min.x, min.y, min.z),
                c(max.x, min.y, min.z),
                c(max.x, max.y, min.z),
                c(min.x, max.y, min.z),
                c(min.x, min.y, max.z),
                c(max.x, min.y, max.z),
                c(max.x, max.y, max.z),
                c(min.x, max.y, max.z),
            ];
            for (a, b) in [
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 0),
                (4, 5),
                (5, 6),
                (6, 7),
                (7, 4),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ] {
                lines.push((corners[a], corners[b], line_color(color)));
            }
        }
        if scene.show_normals {
            for triangle in &model.triangles {
                for vertex in &triangle.vertices {
                    let p = skin_vertex_position(vertex, bones, bone_count);
                    let n = skin_vertex_normal(vertex, bones, bone_count);
                    lines.push((
                        project_world(p),
                        project_world(p + n * 4.0),
                        line_color([255, 0, 255]),
                    ));
                }
            }
        }
        if scene.show_eye_position {
            let e = project_world(model.eye_position);
            lines.push((e, [e[0] + 1.0, e[1], e[2]], line_color([255, 40, 40])));
        }
        if scene.show_crosshair {
            lines.push(([0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0]));
        }
        let line_start = overlay_vertices.len_vertices();
        for (a, b, color) in &lines {
            overlay_vertices.push(
                *a,
                [0.0, 1.0, 0.0],
                [0.0, 0.0],
                [0, 0, 0, 0],
                [0.0; 4],
                *color,
                FLAG_UNLIT,
            );
            overlay_vertices.push(
                *b,
                [0.0, 1.0, 0.0],
                [0.0, 0.0],
                [0, 0, 0, 0],
                [0.0; 4],
                *color,
                FLAG_UNLIT,
            );
        }
        let line_count = overlay_vertices.len_vertices() - line_start;

        let vertex_buffer = self.device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("hlam-vb"),
            size: (draw_vertices.0.len() + overlay_vertices.0.len()).max(1) as u64,
            usage: rune_gpu::BufferUsages::VERTEX | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&vertex_buffer, 0, &draw_vertices.0);
        self.queue.write_buffer(
            &vertex_buffer,
            draw_vertices.0.len() as u64,
            &overlay_vertices.0,
        );

        let color_texture = self.device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("hlam-color"),
            size: rune_gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT | rune_gpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_texture.create_view(&Default::default());
        let depth_texture = self.device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("hlam-depth"),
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

        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let color_attachment = Some(rune_gpu::RenderPassColorAttachment {
                view: &color_view,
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
                view: &depth_view,
                depth_ops: Some(rune_gpu::Operations {
                    load: rune_gpu::LoadOp::Clear(1.0),
                    store: rune_gpu::StoreOp::Store,
                }),
                stencil_ops: None,
            });
            let mut pass = encoder.begin_render_pass(&rune_gpu::RenderPassDescriptor {
                label: Some("hlam-pass"),
                color_attachments: &[color_attachment],
                depth_stencil_attachment: depth_attachment,
                ..Default::default()
            });
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            // Ground (alpha blended, unlit).
            if let Some((start, count)) = ground_range {
                pass.set_pipeline(&self.alpha);
                pass.set_bind_group(0, &white_group, &[]);
                pass.draw(start..start + count, 0..1);
            }
            // Model triangles: group consecutive runs by bind group index.
            for &(start, count, bind) in &draw_ranges {
                let triangle_index = (start / 3) as usize;
                let flags = model
                    .triangles
                    .get(triangle_index)
                    .map_or(0, |triangle| triangle.flags as u32);
                let pipeline = if flags & (STUDIO_NF_ADDITIVE as u32) != 0 {
                    &self.additive
                } else {
                    &self.opaque
                };
                pass.set_pipeline(pipeline);
                let group = if bind == usize::MAX {
                    &white_group
                } else {
                    &bind_groups[bind]
                };
                pass.set_bind_group(0, group, &[]);
                pass.draw(start..start + count, 0..1);
            }
            if line_count > 0 {
                pass.set_pipeline(&self.line);
                pass.set_bind_group(0, &white_group, &[]);
                pass.draw(line_start..line_start + line_count, 0..1);
            }
        }

        let bytes_per_row = width * 4;
        let padded_bytes_per_row = bytes_per_row.div_ceil(256) * 256;
        let buffer_size = u64::from(padded_bytes_per_row) * u64::from(height);
        let readback = self.device.create_buffer(&rune_gpu::BufferDescriptor {
            label: Some("hlam-readback"),
            size: buffer_size,
            usage: rune_gpu::BufferUsages::MAP_READ | rune_gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            rune_gpu::TexelCopyTextureInfo {
                texture: &color_texture,
                mip_level: 0,
                origin: rune_gpu::Origin3d::ZERO,
                aspect: rune_gpu::TextureAspect::All,
            },
            rune_gpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: rune_gpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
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
        let slice = readback.slice(..);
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
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height as usize {
            let start = y * padded_bytes_per_row as usize;
            pixels.extend_from_slice(&mapped[start..start + bytes_per_row as usize]);
        }
        drop(mapped);
        readback.unmap();
        Ok(RenderImage {
            width,
            height,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use hlam_core::bones::BoneTransformInfo;

    #[test]
    fn shader_is_valid_wgsl() {
        let result =
            rune_wgsl::parse_and_validate_with_caps(SHADER, rune_wgsl::WgslCapabilities::all());
        assert!(result.is_ok(), "GPU shader invalid: {:?}", result.err());
    }

    #[test]
    fn gpu_renders_fixture_headlessly() {
        let Ok(mut gpu) = GpuRenderer::new() else {
            return;
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("models");
        let path = root.join("basic").join("basic.mdl");
        let model = hlam_core::load_from_path(&path).expect("fixture");
        let editable = hlam_core::convert_to_editable(&model).expect("editable");
        let render_model = RenderModel::from_editable(&editable);
        let mut transformer = hlam_core::bones::BoneTransformer::new();
        let info = BoneTransformInfo::with_sequence(0, 0.0);
        let bones = transformer.set_up_bones(&editable, &info);
        let scene = SceneState {
            show_ground: false,
            ..SceneState::default()
        };
        let mut camera = Camera {
            distance: 10.0,
            ..Camera::default()
        };
        camera.set_window_size(160, 120);
        let image = gpu
            .render(
                &render_model,
                &bones[..],
                camera.view_projection(),
                &scene,
                160,
                120,
            )
            .expect("gpu render");
        let background = image.get_pixel(0, 0);
        let non_background = image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| **px != background)
            .count();
        assert!(
            non_background > 0,
            "GPU output has {non_background} model pixels"
        );
    }
}
