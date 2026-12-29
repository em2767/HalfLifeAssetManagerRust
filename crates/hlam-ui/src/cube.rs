//! T0.2 spike: a rotating 3D cube drawn by a custom Rune `Compositor` at an `El::effect` slot.
//!
//! Path A: the compositor owns a tiny GPU pipeline and draws inside Rune's pass, in the slot rect
//! reported by `EffectSite`, mapping clip-space cube vertices into target pixels through an
//! immediate uniform (32 bytes). Back-face culling avoids needing a depth attachment.

use std::collections::HashMap;

use rune::compose::{Compositor, DeviceKey, Frame};

/// Mark passed to the Rune element (`rune::effect(SLOT)`) that hosts the cube.
pub const SLOT: u32 = 1;
/// Logical size of the viewport slot in points.
pub const WIDTH: f32 = 560.0;
pub const HEIGHT: f32 = 260.0;

const CUBE_WGSL: &str = r#"
// Slot rect in target pixels, target size in pixels, angle, signed zoom (negative = encoded target).
struct Place {
    rect: vec4<f32>,
    viewport: vec2<f32>,
    angle: f32,
    zoom_signed: f32,
}
var<immediate> place: Place;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> Out {
    var corners = array<vec3<f32>, 8>(
        vec3<f32>(-1.0, -1.0, -1.0),
        vec3<f32>( 1.0, -1.0, -1.0),
        vec3<f32>( 1.0,  1.0, -1.0),
        vec3<f32>(-1.0,  1.0, -1.0),
        vec3<f32>(-1.0, -1.0,  1.0),
        vec3<f32>( 1.0, -1.0,  1.0),
        vec3<f32>( 1.0,  1.0,  1.0),
        vec3<f32>(-1.0,  1.0,  1.0),
    );
    var indices = array<u32, 36>(
        // +Z front
        4u, 5u, 6u, 4u, 6u, 7u,
        // -Z back
        1u, 0u, 3u, 1u, 3u, 2u,
        // +X right
        5u, 1u, 2u, 5u, 2u, 6u,
        // -X left
        0u, 4u, 7u, 0u, 7u, 3u,
        // +Y top
        7u, 6u, 2u, 7u, 2u, 3u,
        // -Y bottom
        0u, 1u, 5u, 0u, 5u, 4u,
    );
    var palette = array<vec3<f32>, 6>(
        vec3<f32>(0.91, 0.34, 0.28),
        vec3<f32>(0.28, 0.74, 0.41),
        vec3<f32>(0.26, 0.52, 0.92),
        vec3<f32>(0.93, 0.77, 0.26),
        vec3<f32>(0.66, 0.42, 0.91),
        vec3<f32>(0.24, 0.79, 0.80),
    );
    var normals = array<vec3<f32>, 6>(
        vec3<f32>( 0.0,  0.0,  1.0),
        vec3<f32>( 0.0,  0.0, -1.0),
        vec3<f32>( 1.0,  0.0,  0.0),
        vec3<f32>(-1.0,  0.0,  0.0),
        vec3<f32>( 0.0,  1.0,  0.0),
        vec3<f32>( 0.0, -1.0,  0.0),
    );

    let corner = corners[indices[vi]];
    let face = vi / 6u;

    // Rotate around Y by the accumulated angle, then tilt around X.
    let angle = place.angle;
    let ca = cos(angle);
    let sa = sin(angle);
    let tilt = 0.5;
    let ct = cos(tilt);
    let st = sin(tilt);
    let p1 = vec3<f32>(corner.x, corner.y * ct - corner.z * st, corner.y * st + corner.z * ct);
    let p = vec3<f32>(p1.x * ca + p1.z * sa, p1.y, -p1.x * sa + p1.z * ca);
    let n = normals[face];
    let n1 = vec3<f32>(n.x, n.y * ct - n.z * st, n.y * st + n.z * ct);
    let rn = vec3<f32>(n1.x * ca + n1.z * sa, n1.y, -n1.x * sa + n1.z * ca);

    let light = normalize(vec3<f32>(0.35, 0.65, 0.75));
    let shade = 0.45 + 0.55 * max(dot(rn, light), 0.0);
    let color = palette[face] * shade;

    // Simple perspective camera; fit vertically and keep the cube square inside a wide slot.
    let aspect = place.rect.z / max(place.rect.w, 1.0);
    let zoom = abs(place.zoom_signed);
    let scale = 1.45 * zoom / max(4.0 - p.z, 0.25);
    let ndc = vec2<f32>(p.x * scale / aspect, p.y * scale);

    // Map slot-local NDC to target pixels, then to the pass clip space (y is flipped).
    let px = place.rect.xy + (vec2<f32>(ndc.x, -ndc.y) * 0.5 + 0.5) * place.rect.zw;
    let at = px / place.viewport * 2.0 - 1.0;
    return Out(vec4<f32>(at.x, -at.y, 0.0, 1.0), color);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let c = in.color;
    let encoded = place.zoom_signed < 0.0;
    return vec4<f32>(select(pow(c, vec3<f32>(2.2)), c, encoded), 1.0);
}
"#;

struct CubeEngine {
    module: rune_gpu::ShaderModule,
    pipelines: HashMap<rune_gpu::TextureFormat, rune_gpu::RenderPipeline>,
}

impl CubeEngine {
    fn new(device: &rune_gpu::Device) -> Self {
        rune::gpu::register_wgsl_compiler();
        let module = device.create_shader_module(rune_gpu::ShaderModuleDescriptor {
            label: Some("cube"),
            source: rune_gpu::ShaderSource::Wgsl(CUBE_WGSL.into()),
        });
        Self {
            module,
            pipelines: HashMap::new(),
        }
    }

    fn pipeline_for(
        &mut self,
        device: &rune_gpu::Device,
        format: rune_gpu::TextureFormat,
    ) -> &rune_gpu::RenderPipeline {
        let module = &self.module;
        self.pipelines.entry(format).or_insert_with(|| {
            let layout = device.create_pipeline_layout(&rune_gpu::PipelineLayoutDescriptor {
                label: Some("cube"),
                bind_group_layouts: &[],
                immediate_size: 32,
            });
            device.create_render_pipeline(&rune_gpu::RenderPipelineDescriptor {
                label: Some("cube"),
                layout: Some(&layout),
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
                    targets: &[Some(format.into())],
                }),
                primitive: rune_gpu::PrimitiveState {
                    topology: rune_gpu::PrimitiveTopology::TriangleList,
                    front_face: rune_gpu::FrontFace::Ccw,
                    cull_mode: Some(rune_gpu::Face::Back),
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

/// Compositor that paints the rotating cube into the effect slot.
#[derive(Default)]
pub struct Cube {
    key: Option<DeviceKey>,
    engine: Option<CubeEngine>,
    time: f32,
}

fn f32s_to_bytes(values: &[f32; 8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, value) in values.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    out
}

impl Compositor<crate::State> for Cube {
    fn features(&self) -> rune_gpu::Features {
        rune_gpu::Features::IMMEDIATES
    }

    fn render(&mut self, f: &mut Frame<'_, crate::State>) {
        if self.key != Some(f.device_key()) {
            self.key = Some(f.device_key());
            self.engine = Some(CubeEngine::new(f.device));
        }
        let Some(engine) = self.engine.as_mut() else {
            return f.draw_ui();
        };
        self.time += f.dt as f32;
        let angle = self.time + f.rt.state.spin;
        let (device, target, clear) = (f.device, f.target, f.rt.clear_color());
        f.prepare_ui();
        f.ui.draw_with(f.encoder, target, clear, &mut |pass, site| {
            if site.mark != SLOT {
                return;
            }
            let [x, y, w, h] = site.instance.rect;
            // The effect element carries the user zoom in `data[0]` (`.effect_data`).
            let zoom = if site.data[0] > 0.0 {
                site.data[0]
            } else {
                1.0
            };
            // Fold the target's sRGB blend flag into the zoom's sign (see the shader).
            let zoom_signed = if site.srgb_blend { -zoom } else { zoom };
            let place = [
                x - site.origin[0],
                y - site.origin[1],
                w,
                h,
                site.size[0] as f32,
                site.size[1] as f32,
                angle,
                zoom_signed,
            ];
            pass.set_pipeline(engine.pipeline_for(device, site.format));
            pass.set_immediates(0, &f32s_to_bytes(&place));
            pass.draw(0..36, 0..1);
        });
    }

    fn animating(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_shader_is_valid_wgsl() {
        let result = rune_wgsl::parse_and_validate_with_caps(
            CUBE_WGSL,
            rune_wgsl::WgslCapabilities::IMMEDIATES,
        );
        if let Err(err) = result {
            panic!("CUBE_WGSL invalid: {err}");
        }
    }
}
