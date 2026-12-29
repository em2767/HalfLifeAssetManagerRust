//! StudioModel viewport compositor (T5.7): draws the active asset with the legacy-parity
//! `LegacyGpuRenderer` inside the Rune `El::effect` slot.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use hlam_app::render_views::render_texture_view;
use hlam_core::bones::BoneTransformer;
use hlam_render::{LegacyGpuRenderer, ModelPlacement, RenderImage};
use rune::compose::{Compositor, DeviceKey, Frame};

use super::ShellState;

/// Mark passed to `rune::effect(SLOT)` in the view.
pub const SLOT: u32 = 0x484C_414D;

const VIEWPORT_WGSL: &str = r#"
// Slot rect in target pixels, target size, sRGB flag (see cube compositor).
struct Place {
    rect: vec4<f32>,
    viewport: vec2<f32>,
    srgb: f32,
    pad: f32,
}
var<immediate> place: Place;

@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> Out {
    var uvs = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let uv = uvs[vi];
    let px = place.rect.xy + uv * place.rect.zw;
    let at = px / place.viewport * 2.0 - 1.0;
    return Out(vec4<f32>(at.x, -at.y, 0.0, 1.0), uv);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, in.uv);
    let encoded = place.srgb > 0.5;
    let rgb = select(pow(c.rgb, vec3<f32>(2.2)), c.rgb, encoded);
    return vec4<f32>(rgb, 1.0);
}
"#;

struct Engine {
    module: rune_gpu::ShaderModule,
    layout: rune_gpu::BindGroupLayout,
    sampler: rune_gpu::Sampler,
    pipelines: HashMap<rune_gpu::TextureFormat, rune_gpu::RenderPipeline>,
}

impl Engine {
    fn new(device: &rune_gpu::Device) -> Self {
        rune::gpu::register_wgsl_compiler();
        let module = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("hlam-viewport"),
            source: rune_gpu::ShaderSource::Wgsl(VIEWPORT_WGSL.into()),
        });
        let fs = rune_gpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&rune_gpu::BindGroupLayoutDescriptor {
            label: Some("hlam-viewport-bgl"),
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
        let sampler = device.create_sampler(&rune_gpu::SamplerDescriptor {
            label: Some("hlam-viewport-sampler"),
            address_mode_u: rune_gpu::AddressMode::ClampToEdge,
            address_mode_v: rune_gpu::AddressMode::ClampToEdge,
            mag_filter: rune_gpu::FilterMode::Linear,
            min_filter: rune_gpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            module,
            layout,
            sampler,
            pipelines: HashMap::new(),
        }
    }

    fn pipeline_for(
        &mut self,
        device: &rune_gpu::Device,
        format: rune_gpu::TextureFormat,
    ) -> &rune_gpu::RenderPipeline {
        let module = &self.module;
        let layout = &self.layout;
        self.pipelines.entry(format).or_insert_with(|| {
            let pipeline_layout =
                device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
                    label: Some("hlam-viewport-layout"),
                    bind_group_layouts: &[Some(layout)],
                    immediate_size: 32,
                });
            device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
                label: Some("hlam-viewport"),
                layout: Some(&pipeline_layout),
                vertex: rune_gpu::VertexState {
                    module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(rune_gpu::FragmentState {
                    module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(rune_gpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: rune_gpu::ColorWrites::ALL,
                    })],
                }),
                primitive: rune_gpu::PrimitiveState {
                    topology: rune_gpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        })
    }
}

struct GpuFrame {
    size: (u32, u32),
    _texture: rune_gpu::Texture,
    _view: rune_gpu::TextureView,
    bind: rune_gpu::BindGroup,
}

/// Shared viewport counters read by the shell (FPS, drawn polygons and last viewport size).
#[derive(Default)]
pub struct ViewportStats {
    pub frames: AtomicU64,
    pub drawn_polygons: AtomicU32,
    pub width: AtomicU32,
    pub height: AtomicU32,
}

pub struct ViewportCompositor {
    key: Option<DeviceKey>,
    engine: Option<Engine>,
    renderer: Option<LegacyGpuRenderer>,
    renderer_tried: bool,
    image: RenderImage,
    gpu_frame: Option<GpuFrame>,
    last_frame: Option<(u64, u32, u32)>,
    texture_uploaded: Option<(u64, u32, u32)>,
    scene_bind: Option<(u64, rune_gpu::BindGroup)>,
    stats: Arc<ViewportStats>,
}

impl Default for ViewportCompositor {
    fn default() -> Self {
        Self {
            key: None,
            engine: None,
            renderer: None,
            renderer_tried: false,
            image: RenderImage::new(1, 1),
            gpu_frame: None,
            last_frame: None,
            texture_uploaded: None,
            scene_bind: None,
            stats: Arc::new(ViewportStats::default()),
        }
    }
}

impl ViewportCompositor {
    pub fn with_stats(stats: Arc<ViewportStats>) -> Self {
        Self {
            stats,
            ..Self::default()
        }
    }
}

/// Renders the active view (3D scene or texture view) at `width` x `height` for screenshots.
pub fn render_asset_screenshot(state: &ShellState, width: u32, height: u32) -> Option<RenderImage> {
    let asset = state.app.active_asset()?;
    hlam_app::render_views::render_asset_view(
        asset,
        state.selected_texture,
        Some(state.app.settings.transparent_screenshots),
        width,
        height,
    )
    .ok()
}

fn f32s_to_bytes(values: &[f32; 8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, value) in values.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    out
}

impl ViewportCompositor {
    fn ensure_engine(&mut self, key: DeviceKey, device: &rune_gpu::Device) {
        if self.key != Some(key) {
            self.key = Some(key);
            self.engine = Some(Engine::new(device));
            self.gpu_frame = None;
        }
    }

    fn render_scene_texture(&mut self, state: &ShellState, width: u32, height: u32) -> bool {
        let Some(asset) = state.app.active_asset() else {
            return false;
        };
        if !self.renderer_tried {
            self.renderer_tried = true;
            self.renderer = LegacyGpuRenderer::new().ok();
            self.scene_bind = None;
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return false;
        };
        let frame_key = state.app.frame_key;
        if self.last_frame == Some((frame_key, width, height)) {
            return true;
        }
        let info = hlam_app::render_views::bone_transform_info(asset);
        let mut transformer = BoneTransformer::new();
        let bones = transformer.set_up_bones(&asset.editable, &info)[..].to_vec();
        let mut camera = asset.camera;
        camera.set_window_size(width, height);
        let mut origin = asset.entity.origin;
        if asset.camera_kind == hlam_app::CameraKind::FirstPerson {
            // Legacy view-model offset applied by StudioModelRenderer.
            origin.z -= 1.0;
        }
        let placement = ModelPlacement {
            origin,
            angles: asset.entity.angles,
            transparency: asset.entity.transparency,
            bodygroup: asset.entity.bodygroup,
            skin: asset.entity.skin,
        };
        renderer.set_background_image(
            asset.background.image.as_ref(),
            asset.background.show_background,
            asset.background.fit,
        );
        if renderer
            .render_to_texture(
                &asset.editable,
                &bones,
                &camera,
                &asset.scene,
                placement,
                width,
                height,
            )
            .is_ok()
        {
            self.last_frame = Some((frame_key, width, height));
            self.stats
                .drawn_polygons
                .store(renderer.drawn_polygons(), Ordering::Relaxed);
            true
        } else {
            false
        }
    }
}

fn upload_image(
    device: &rune_gpu::Device,
    queue: &rune_gpu::Queue,
    engine: &Engine,
    image: &RenderImage,
    gpu_frame: &mut Option<GpuFrame>,
) {
    let (w, h) = (image.width, image.height);
    let needs_create = gpu_frame.as_ref().is_none_or(|frame| frame.size != (w, h));
    if needs_create {
        let texture = device.create_texture(&rune_gpu::TextureDescriptor {
            label: Some("hlam-viewport-frame"),
            size: rune_gpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: rune_gpu::TextureDimension::D2,
            format: rune_gpu::TextureFormat::Rgba8Unorm,
            usage: rune_gpu::TextureUsages::TEXTURE_BINDING | rune_gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bind = device.create_bind_group(&rune_gpu::BindGroupDescriptor {
            label: Some("hlam-viewport-bind"),
            layout: &engine.layout,
            entries: &[
                rune_gpu::BindGroupEntry {
                    binding: 0,
                    resource: rune_gpu::BindingResource::TextureView(&view),
                },
                rune_gpu::BindGroupEntry {
                    binding: 1,
                    resource: rune_gpu::BindingResource::Sampler(&engine.sampler),
                },
            ],
        });
        *gpu_frame = Some(GpuFrame {
            size: (w, h),
            _texture: texture,
            _view: view,
            bind,
        });
    }
    if let Some(frame) = gpu_frame.as_ref() {
        queue.write_texture(
            rune_gpu::TexelCopyTextureInfo {
                texture: &frame._texture,
                mip_level: 0,
                origin: rune_gpu::Origin3d::ZERO,
                aspect: rune_gpu::TextureAspect::All,
            },
            &image.pixels,
            rune_gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            rune_gpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }
}

impl Compositor<ShellState> for ViewportCompositor {
    fn features(&self) -> rune_gpu::Features {
        rune_gpu::Features::IMMEDIATES
    }

    fn render(&mut self, f: &mut Frame<'_, ShellState>) {
        let device_key = f.device_key();
        let device = f.device;
        let queue = f.queue;
        let target = f.target;
        let clear = f.rt.clear_color();
        let (target_w, target_h) = f.size;
        self.ensure_engine(device_key, device);
        if self.engine.is_none() {
            return f.draw_ui();
        }
        f.prepare_ui();
        let state = &f.rt.state;
        let has_asset = state.app.active_asset().is_some();
        if !has_asset {
            let engine = &self.engine;
            let _ = engine;
            f.ui.draw_with(f.encoder, target, clear, &mut |_pass, _site| {});
            return;
        }
        f.ui.draw_with(f.encoder, target, clear, &mut |pass, site| {
            if site.mark != SLOT {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            if w < 1.0 || h < 1.0 {
                return;
            }
            let image_w = w.round().clamp(1.0, 4096.0) as u32;
            let image_h = h.round().clamp(1.0, 4096.0) as u32;
            self.stats.frames.fetch_add(1, Ordering::Relaxed);
            self.stats.width.store(image_w, Ordering::Relaxed);
            self.stats.height.store(image_h, Ordering::Relaxed);
            let Some(asset) = state.app.active_asset() else {
                return;
            };
            {
                let Some(engine) = self.engine.as_mut() else {
                    return;
                };
                pass.set_pipeline(engine.pipeline_for(device, site.format));
            }
            let bind = if asset.view_texture {
                self.stats.drawn_polygons.store(0, Ordering::Relaxed);
                let frame_key = state.app.frame_key;
                if self.texture_uploaded != Some((frame_key, image_w, image_h)) {
                    self.image =
                        render_texture_view(asset, state.selected_texture, image_w, image_h);
                    let Some(engine) = self.engine.as_ref() else {
                        return;
                    };
                    upload_image(device, queue, engine, &self.image, &mut self.gpu_frame);
                    self.texture_uploaded = Some((frame_key, image_w, image_h));
                }
                let Some(frame) = self.gpu_frame.as_ref() else {
                    return;
                };
                &frame.bind
            } else {
                if !self.render_scene_texture(state, image_w, image_h) {
                    return;
                }
                let Some(renderer) = self.renderer.as_ref() else {
                    return;
                };
                let Some(view) = renderer.color_view() else {
                    return;
                };
                let generation = renderer.target_generation();
                if self
                    .scene_bind
                    .as_ref()
                    .is_none_or(|(current, _)| *current != generation)
                {
                    let Some(engine) = self.engine.as_ref() else {
                        return;
                    };
                    let bind = device.create_bind_group(&rune_gpu::BindGroupDescriptor {
                        label: Some("hlam-viewport-scene-bind"),
                        layout: &engine.layout,
                        entries: &[
                            rune_gpu::BindGroupEntry {
                                binding: 0,
                                resource: rune_gpu::BindingResource::TextureView(view),
                            },
                            rune_gpu::BindGroupEntry {
                                binding: 1,
                                resource: rune_gpu::BindingResource::Sampler(&engine.sampler),
                            },
                        ],
                    });
                    self.scene_bind = Some((generation, bind));
                }
                let Some((_, bind)) = self.scene_bind.as_ref() else {
                    return;
                };
                bind
            };
            let place = [
                x - site.origin[0],
                y - site.origin[1],
                w,
                h,
                target_w as f32,
                target_h as f32,
                if site.srgb_blend { 1.0 } else { 0.0 },
                0.0,
            ];
            pass.set_bind_group(0, bind, &[]);
            pass.set_immediates(0, &f32s_to_bytes(&place));
            pass.draw(0..6, 0..1);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_shader_is_valid_wgsl() {
        let result = rune_wgsl::parse_and_validate_with_caps(
            VIEWPORT_WGSL,
            rune_wgsl::WgslCapabilities::IMMEDIATES,
        );
        if let Err(err) = result {
            panic!("VIEWPORT_WGSL invalid: {err}");
        }
    }
}
