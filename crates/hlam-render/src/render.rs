//! RenderModel preparation and the CPU reference rasterizer.
//!
//! This is the deterministic, headless reference implementation of the viewport pipeline: static
//! geometry + textures, bone/weight skinning, texture modes, lighting, overlays, ground/background
//! and PNG capture. It intentionally avoids GPU/Rune dependencies so tests and CI can run anywhere;
//! GPU shader parity via `rune-gpu` lives in `gpu.rs`.

use glam::{Mat4, Vec3, Vec4};

use hlam_core::bones::{MAXSTUDIOBONES, compute_skin_matrix};
use hlam_core::editable::EditableStudioModel;
use hlam_core::extensions::StudioBoneWeight;
use hlam_core::flags::*;
use hlam_core::half::half_to_float;
use hlam_core::ids::BoneId;

use crate::image::RenderImage;
use crate::scene::{RenderMode, SceneState};
use crate::texture::{TextureImage, convert_all_textures};

#[derive(Clone, Debug)]
pub struct RenderVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub u: f32,
    pub v: f32,
    pub bone: BoneId,
    pub normal_bone: BoneId,
    pub vertex_weights: Option<StudioBoneWeight>,
    pub normal_weights: Option<StudioBoneWeight>,
}

#[derive(Clone, Debug)]
pub struct RenderTriangle {
    pub texture: Option<usize>,
    pub flags: i32,
    pub vertices: [RenderVertex; 3],
}

#[derive(Clone, Debug, Default)]
pub struct RenderBone {
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct RenderModel {
    pub triangles: Vec<RenderTriangle>,
    pub textures: Vec<TextureImage>,
    pub textures_pot: Vec<TextureImage>,
    pub bones: Vec<RenderBone>,
    pub bone_count: usize,
    pub hitboxes: Vec<(BoneId, Vec3, Vec3)>,
    pub attachments: Vec<(BoneId, Vec3)>,
    pub bbox_min: Vec3,
    pub bbox_max: Vec3,
    pub cbox_min: Vec3,
    pub cbox_max: Vec3,
    pub eye_position: Vec3,
    pub has_weighted_vertices: bool,
}

fn texture_coordinates(s: i16, t: i16, flags: i32, width: i32, height: i32) -> (f32, f32) {
    if (flags as u32 & STUDIO_NF_UV_COORDS) != 0 {
        (half_to_float(s as u16), half_to_float(t as u16))
    } else {
        (
            if width > 0 {
                f32::from(s) / width as f32
            } else {
                0.0
            },
            if height > 0 {
                f32::from(t) / height as f32
            } else {
                0.0
            },
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn make_render_vertex(
    model: &EditableStudioModel,
    submodel: &hlam_core::editable::StudioSubModel,
    vertex_index: i16,
    normal_index: i16,
    s: i16,
    t: i16,
    flags: i32,
    tex_width: i32,
    tex_height: i32,
) -> RenderVertex {
    let v_idx = usize::try_from(vertex_index).unwrap_or(usize::MAX);
    let n_idx = usize::try_from(normal_index).unwrap_or(usize::MAX);
    let vertex = submodel.vertices.get(v_idx).cloned().unwrap_or_default();
    let normal = submodel.normals.get(n_idx).cloned().unwrap_or_default();
    let (u, v) = texture_coordinates(s, t, flags, tex_width, tex_height);
    let vertex_weights = if submodel.vertex_weights.len() == submodel.vertices.len() {
        submodel.vertex_weights.get(v_idx).copied()
    } else {
        None
    };
    let normal_weights = if submodel.normal_weights.len() == submodel.normals.len() {
        submodel.normal_weights.get(n_idx).copied()
    } else {
        None
    };
    let _ = model;
    RenderVertex {
        position: vertex.vertex,
        normal: normal.vertex,
        u,
        v,
        bone: vertex.bone,
        normal_bone: normal.bone,
        vertex_weights,
        normal_weights,
    }
}

impl RenderModel {
    pub fn from_editable(model: &EditableStudioModel) -> Self {
        let textures = convert_all_textures(model);
        let textures_pot: Vec<TextureImage> =
            textures.iter().map(TextureImage::resize_pot_4tap).collect();
        let bones: Vec<RenderBone> = model
            .bones
            .iter()
            .map(|bone| RenderBone {
                parent: bone.parent.map(BoneId::index),
            })
            .collect();

        let mut triangles = Vec::new();
        let mut has_weighted_vertices = false;
        for bodypart in &model.bodyparts {
            for submodel in &bodypart.models {
                if submodel.vertex_weights.len() == submodel.vertices.len()
                    && !submodel.vertex_weights.is_empty()
                {
                    has_weighted_vertices = true;
                }
                for mesh in &submodel.meshes {
                    let texture_index = model
                        .skin_families
                        .first()
                        .and_then(|family| family.get(mesh.skin_ref as usize))
                        .and_then(|&index| usize::try_from(index).ok())
                        .filter(|&index| index < model.textures.len());
                    let (flags, tex_w, tex_h, texture) = match texture_index {
                        Some(index) => {
                            let texture = &model.textures[index];
                            (
                                texture.flags,
                                texture.data.width,
                                texture.data.height,
                                Some(index),
                            )
                        }
                        None => (0, 0, 0, None),
                    };
                    let tris = &mesh.triangles;
                    let mut i = 0usize;
                    while i < tris.len() {
                        let count = tris[i];
                        i += 1;
                        if count == 0 {
                            break;
                        }
                        let vertex_count = i32::from(count).unsigned_abs() as usize;
                        if vertex_count == 0 || i + vertex_count * 4 > tris.len() {
                            break;
                        }
                        let mut verts = Vec::with_capacity(vertex_count);
                        for k in 0..vertex_count {
                            let base = i + k * 4;
                            verts.push(make_render_vertex(
                                model,
                                submodel,
                                tris[base],
                                tris[base + 1],
                                tris[base + 2],
                                tris[base + 3],
                                flags,
                                tex_w,
                                tex_h,
                            ));
                        }
                        let mut push_tri = |a: usize, b: usize, c: usize| {
                            if let (Some(va), Some(vb), Some(vc)) =
                                (verts.get(a), verts.get(b), verts.get(c))
                            {
                                triangles.push(RenderTriangle {
                                    texture,
                                    flags,
                                    vertices: [va.clone(), vb.clone(), vc.clone()],
                                });
                            }
                        };
                        if count > 0 {
                            for j in 1..vertex_count - 1 {
                                push_tri(0, j, j + 1);
                            }
                        } else {
                            for j in 0..vertex_count.saturating_sub(2) {
                                if j % 2 == 0 {
                                    push_tri(j, j + 1, j + 2);
                                } else {
                                    push_tri(j + 1, j, j + 2);
                                }
                            }
                        }
                        i += vertex_count * 4;
                    }
                }
            }
        }

        Self {
            triangles,
            textures,
            textures_pot,
            bones,
            bone_count: model.bones.len(),
            hitboxes: model
                .hitboxes
                .iter()
                .map(|hitbox| (hitbox.bone, hitbox.min, hitbox.max))
                .collect(),
            attachments: model
                .attachments
                .iter()
                .map(|attachment| (attachment.bone, attachment.origin))
                .collect(),
            bbox_min: model.bounding_min,
            bbox_max: model.bounding_max,
            cbox_min: model.clipping_min,
            cbox_max: model.clipping_max,
            eye_position: model.eye_position,
            has_weighted_vertices,
        }
    }
}

#[derive(Clone, Copy)]
struct ScreenVertex {
    sx: f32,
    sy: f32,
    depth: f32,
    inv_w: f32,
    world: Vec3,
    normal: Vec3,
    u: f32,
    v: f32,
}

fn bone_matrix(bones: &[Mat4], index: usize) -> Mat4 {
    if index < bones.len() {
        bones[index]
    } else {
        Mat4::IDENTITY
    }
}

pub fn skin_vertex_position(vertex: &RenderVertex, bones: &[Mat4], bone_count: usize) -> Vec3 {
    if let Some(weights) = vertex.vertex_weights {
        compute_skin_matrix(&weights, bone_count, bones).transform_point3(vertex.position)
    } else {
        bone_matrix(bones, vertex.bone.index()).transform_point3(vertex.position)
    }
}

pub fn skin_vertex_normal(vertex: &RenderVertex, bones: &[Mat4], bone_count: usize) -> Vec3 {
    let matrix = if let Some(weights) = vertex.normal_weights {
        compute_skin_matrix(&weights, bone_count, bones)
    } else {
        bone_matrix(bones, vertex.normal_bone.index())
    };
    matrix.transform_vector3(vertex.normal).normalize_or_zero()
}

fn project(world: Vec3, view_proj: Mat4, width: u32, height: u32) -> Option<(f32, f32, f32, f32)> {
    let clip: Vec4 = view_proj * world.extend(1.0);
    if clip.w.abs() < 1e-7 {
        return None;
    }
    let inv_w = 1.0 / clip.w;
    let ndc = clip.truncate() * inv_w;
    let sx = (ndc.x * 0.5 + 0.5) * width as f32;
    let sy = (1.0 - (ndc.y * 0.5 + 0.5)) * height as f32;
    Some((sx, sy, ndc.z, inv_w))
}

fn color_to_u8(color: [f32; 4]) -> [u8; 4] {
    [
        (color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

fn draw_line(img: &mut RenderImage, a: (f32, f32), b: (f32, f32), rgba: [u8; 4]) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let steps = dx.abs().max(dy.abs()).ceil();
    let steps = if steps.is_finite() && steps > 0.0 {
        steps.min(10_000.0) as i32
    } else {
        return;
    };
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = (a.0 + dx * t).round() as i32;
        let y = (a.1 + dy * t).round() as i32;
        img.blend_pixel(x, y, rgba, false);
    }
}

fn draw_box(
    img: &mut RenderImage,
    view_proj: Mat4,
    min: Vec3,
    max: Vec3,
    matrix: Mat4,
    rgba: [u8; 4],
) {
    let corners = [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(max.x, max.y, max.z),
        Vec3::new(min.x, max.y, max.z),
    ];
    let edges = [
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
    ];
    let projected: Vec<Option<(f32, f32)>> = corners
        .iter()
        .map(|&corner| {
            let world = matrix.transform_point3(corner);
            project(world, view_proj, img.width, img.height).map(|(x, y, _, _)| (x, y))
        })
        .collect();
    for (a, b) in edges {
        if let (Some(pa), Some(pb)) = (projected[a], projected[b]) {
            draw_line(img, pa, pb, rgba);
        }
    }
}

fn draw_cross(img: &mut RenderImage, at: (f32, f32), size: f32, rgba: [u8; 4]) {
    draw_line(img, (at.0 - size, at.1), (at.0 + size, at.1), rgba);
    draw_line(img, (at.0, at.1 - size), (at.0, at.1 + size), rgba);
}

enum Surface<'a> {
    Textured {
        texture: &'a TextureImage,
        flags: i32,
        u: f32,
        v: f32,
    },
    Solid {
        color: [f32; 4],
    },
}

fn shade_surface(
    surface: Surface<'_>,
    normal: Vec3,
    scene: &SceneState,
    render_mode: RenderMode,
) -> Option<([f32; 4], bool)> {
    match surface {
        Surface::Solid { color } => Some((color, false)),
        Surface::Textured {
            texture,
            flags,
            u,
            v,
        } => {
            let sampled = texture.sample_nearest(u, v);
            if (flags & STUDIO_NF_MASKED) != 0 && sampled[3] < 128 {
                return None;
            }
            let base = [
                f32::from(sampled[0]) / 255.0,
                f32::from(sampled[1]) / 255.0,
                f32::from(sampled[2]) / 255.0,
                f32::from(sampled[3]) / 255.0,
            ];
            let n = normal.normalize_or_zero();
            let fullbright = (flags & STUDIO_NF_FULLBRIGHT) != 0;
            let color = if (flags & STUDIO_NF_CHROME) != 0 {
                let chrome = [0.5 + 0.5 * n.x, 0.5 + 0.5 * n.y, 0.5 + 0.5 * n.z, 1.0];
                [
                    base[0] * chrome[0],
                    base[1] * chrome[1],
                    base[2] * chrome[2],
                    base[3],
                ]
            } else if render_mode == RenderMode::FlatShaded
                || render_mode == RenderMode::SmoothShaded
            {
                [0.8, 0.8, 0.8, 1.0]
            } else {
                base
            };
            let light = scene.lighting_for(n, fullbright);
            let lit = [
                color[0] * light.x,
                color[1] * light.y,
                color[2] * light.z,
                color[3],
            ];
            let additive =
                (flags & STUDIO_NF_ADDITIVE) != 0 && render_mode == RenderMode::TextureShaded;
            Some((lit, additive))
        }
    }
}

/// Renders the model with the CPU reference rasterizer.
pub fn render_model(
    render_model: &RenderModel,
    bones: &[Mat4],
    view_proj: Mat4,
    scene: &SceneState,
    width: u32,
    height: u32,
) -> RenderImage {
    let width = width.max(1);
    let height = height.max(1);
    let mut img = RenderImage::new(width, height);
    img.clear(color_to_u8(scene.clear_color()));
    let mut zbuffer = vec![f32::INFINITY; width as usize * height as usize];
    let bone_count = render_model.bone_count.min(MAXSTUDIOBONES);

    // Ground plane (simple quad at the model's lowest Y bound).
    if scene.show_ground && scene.render_mode != RenderMode::Wireframe {
        let ground_y = render_model.bbox_min.y.min(render_model.cbox_min.y);
        let len = scene.ground_length.max(1.0);
        let corners = [
            Vec3::new(-len, ground_y, -len),
            Vec3::new(len, ground_y, -len),
            Vec3::new(len, ground_y, len),
            Vec3::new(-len, ground_y, len),
        ];
        let projected: Vec<Option<ScreenVertex>> = corners
            .iter()
            .map(|&world| {
                project(world, view_proj, width, height).map(|(sx, sy, depth, inv_w)| {
                    ScreenVertex {
                        sx,
                        sy,
                        depth,
                        inv_w,
                        world,
                        normal: Vec3::Y,
                        u: 0.0,
                        v: 0.0,
                    }
                })
            })
            .collect();
        if let (Some(a), Some(b), Some(c), Some(d)) =
            (projected[0], projected[1], projected[2], projected[3])
        {
            let ground_color = [
                f32::from(scene.ground_color[0]) / 255.0,
                f32::from(scene.ground_color[1]) / 255.0,
                f32::from(scene.ground_color[2]) / 255.0,
                0.65,
            ];
            for tri in [[a, b, c], [a, c, d]] {
                rasterize_triangle(
                    &mut img,
                    &mut zbuffer,
                    tri,
                    Surface::Solid {
                        color: ground_color,
                    },
                    scene,
                    RenderMode::SmoothShaded,
                    Vec3::Y,
                    true,
                );
            }
            if scene.show_shadow {
                let shadow_center = Vec3::new(0.0, ground_y, 0.0);
                if let Some((sx, sy, _, _)) = project(shadow_center, view_proj, width, height) {
                    draw_line(&mut img, (sx - 12.0, sy), (sx + 12.0, sy), [0, 0, 0, 120]);
                }
            }
        }
    }

    for triangle in &render_model.triangles {
        let mut screen = [ScreenVertex {
            sx: 0.0,
            sy: 0.0,
            depth: 0.0,
            inv_w: 1.0,
            world: Vec3::ZERO,
            normal: Vec3::Y,
            u: 0.0,
            v: 0.0,
        }; 3];
        let mut valid = true;
        for (i, vertex) in triangle.vertices.iter().enumerate() {
            let world = skin_vertex_position(vertex, bones, bone_count);
            let normal = skin_vertex_normal(vertex, bones, bone_count);
            let Some((sx, sy, depth, inv_w)) = project(world, view_proj, width, height) else {
                valid = false;
                break;
            };
            if inv_w <= 0.0 {
                valid = false;
                break;
            }
            screen[i] = ScreenVertex {
                sx,
                sy,
                depth,
                inv_w,
                world,
                normal,
                u: vertex.u,
                v: vertex.v,
            };
        }
        if !valid {
            continue;
        }
        let face = (screen[1].world - screen[0].world)
            .cross(screen[2].world - screen[0].world)
            .normalize_or_zero();
        let textured_normal = if scene.render_mode == RenderMode::FlatShaded
            || (triangle.flags & STUDIO_NF_FLATSHADE) != 0
        {
            face
        } else {
            (screen[0].normal + screen[1].normal + screen[2].normal).normalize_or_zero()
        };
        let textured = match triangle.texture {
            Some(index) => render_model
                .textures
                .get(index)
                .map(|texture| (texture, triangle.flags, screen[0].u, screen[0].v)),
            None => None,
        };
        if scene.render_mode != RenderMode::Wireframe {
            let writable = if let Some((texture, flags, _, _)) = textured {
                Surface::Textured {
                    texture,
                    flags,
                    u: (screen[0].u + screen[1].u + screen[2].u) / 3.0,
                    v: (screen[0].v + screen[1].v + screen[2].v) / 3.0,
                }
            } else {
                Surface::Solid {
                    color: [0.8, 0.8, 0.8, 1.0],
                }
            };
            // Texture availability check before rasterizing: masked triangles may discard all.
            rasterize_triangle(
                &mut img,
                &mut zbuffer,
                screen,
                writable,
                scene,
                scene.render_mode,
                textured_normal,
                false,
            );
        }
        if scene.show_wireframe_overlay || scene.render_mode == RenderMode::Wireframe {
            let color = [235, 235, 235, 255];
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                draw_line(
                    &mut img,
                    (screen[a].sx, screen[a].sy),
                    (screen[b].sx, screen[b].sy),
                    color,
                );
            }
        }
    }

    // Overlays.
    let line_color = |rgb: [u8; 3]| [rgb[0], rgb[1], rgb[2], 255];
    if scene.show_origin || scene.show_axes {
        let origin = project(Vec3::ZERO, view_proj, width, height).map(|(x, y, _, _)| (x, y));
        if let Some(origin) = origin {
            if scene.show_axes {
                for (axis, color) in [
                    (Vec3::X, [255, 60, 60, 255]),
                    (Vec3::Y, [60, 255, 60, 255]),
                    (Vec3::Z, [60, 60, 255, 255]),
                ] {
                    if let Some((x, y, _, _)) = project(axis * 20.0, view_proj, width, height) {
                        draw_line(&mut img, origin, (x, y), color);
                    }
                }
            }
            if scene.show_origin {
                draw_cross(&mut img, origin, 6.0, line_color([255, 255, 0]));
            }
        }
    }
    if scene.show_bones {
        for (i, bone) in render_model.bones.iter().enumerate() {
            if let Some((px, py, _, _)) = project(
                bone_matrix(bones, i).w_axis.truncate(),
                view_proj,
                width,
                height,
            ) {
                if let Some(parent) = bone.parent
                    && let Some((qx, qy, _, _)) = project(
                        bone_matrix(bones, parent).w_axis.truncate(),
                        view_proj,
                        width,
                        height,
                    )
                {
                    draw_line(&mut img, (px, py), (qx, qy), line_color([255, 220, 0]));
                }
                draw_cross(&mut img, (px, py), 3.0, line_color([255, 220, 0]));
            }
        }
    }
    if scene.show_hitboxes {
        for &(bone, min, max) in &render_model.hitboxes {
            let matrix = bone_matrix(bones, bone.index());
            draw_box(
                &mut img,
                view_proj,
                min,
                max,
                matrix,
                line_color([255, 80, 80]),
            );
        }
    }
    if scene.show_attachments {
        for &(bone, origin) in &render_model.attachments {
            let matrix = bone_matrix(bones, bone.index());
            let world = matrix.transform_point3(origin);
            if let (Some((ax, ay, _, _)), Some((bx, by, _, _))) = (
                project(world, view_proj, width, height),
                project(matrix.w_axis.truncate(), view_proj, width, height),
            ) {
                draw_line(&mut img, (ax, ay), (bx, by), line_color([0, 255, 255]));
                draw_cross(&mut img, (ax, ay), 4.0, line_color([0, 255, 255]));
            }
        }
    }
    if scene.show_bbox {
        draw_box(
            &mut img,
            view_proj,
            render_model.bbox_min,
            render_model.bbox_max,
            Mat4::IDENTITY,
            line_color([0, 255, 0]),
        );
    }
    if scene.show_cbox {
        draw_box(
            &mut img,
            view_proj,
            render_model.cbox_min,
            render_model.cbox_max,
            Mat4::IDENTITY,
            line_color([80, 160, 255]),
        );
    }
    if scene.show_normals {
        for triangle in &render_model.triangles {
            for vertex in &triangle.vertices {
                let world = skin_vertex_position(vertex, bones, bone_count);
                let normal = skin_vertex_normal(vertex, bones, bone_count);
                if let (Some((x0, y0, _, _)), Some((x1, y1, _, _))) = (
                    project(world, view_proj, width, height),
                    project(world + normal * 4.0, view_proj, width, height),
                ) {
                    draw_line(&mut img, (x0, y0), (x1, y1), line_color([255, 0, 255]));
                }
            }
        }
    }
    if scene.show_eye_position
        && let Some((x, y, _, _)) = project(render_model.eye_position, view_proj, width, height)
    {
        draw_cross(&mut img, (x, y), 6.0, line_color([255, 40, 40]));
    }
    if scene.show_crosshair {
        draw_cross(
            &mut img,
            (width as f32 * 0.5, height as f32 * 0.5),
            8.0,
            line_color([255, 255, 255]),
        );
    }

    img
}

#[allow(clippy::too_many_arguments)]
fn rasterize_triangle(
    img: &mut RenderImage,
    zbuffer: &mut [f32],
    v: [ScreenVertex; 3],
    surface: Surface<'_>,
    scene: &SceneState,
    render_mode: RenderMode,
    face_normal: Vec3,
    solid_alpha: bool,
) {
    let area =
        (v[1].sx - v[0].sx) * (v[2].sy - v[0].sy) - (v[1].sy - v[0].sy) * (v[2].sx - v[0].sx);
    if area.abs() < 1e-6 {
        return;
    }
    let min_x = v[0].sx.min(v[1].sx).min(v[2].sx).floor().max(0.0) as i32;
    let max_x = v[0]
        .sx
        .max(v[1].sx)
        .max(v[2].sx)
        .ceil()
        .min(img.width as f32 - 1.0) as i32;
    let min_y = v[0].sy.min(v[1].sy).min(v[2].sy).floor().max(0.0) as i32;
    let max_y = v[0]
        .sy
        .max(v[1].sy)
        .max(v[2].sy)
        .ceil()
        .min(img.height as f32 - 1.0) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }
    let edge = |a: &ScreenVertex, b: &ScreenVertex, px: f32, py: f32| -> f32 {
        (b.sx - a.sx) * (py - a.sy) - (b.sy - a.sy) * (px - a.sx)
    };
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let w0 = edge(&v[1], &v[2], px, py) / area;
            let w1 = edge(&v[2], &v[0], px, py) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let depth = w0 * v[0].depth + w1 * v[1].depth + w2 * v[2].depth;
            let index = y as usize * img.width as usize + x as usize;
            if depth >= zbuffer[index] {
                continue;
            }
            let iw = w0 * v[0].inv_w + w1 * v[1].inv_w + w2 * v[2].inv_w;
            let (u, vv, normal) = if iw.abs() > 1e-9 {
                let iw0 = w0 * v[0].inv_w / iw;
                let iw1 = w1 * v[1].inv_w / iw;
                let iw2 = w2 * v[2].inv_w / iw;
                (
                    iw0 * v[0].u + iw1 * v[1].u + iw2 * v[2].u,
                    iw0 * v[0].v + iw1 * v[1].v + iw2 * v[2].v,
                    (v[0].normal * iw0 + v[1].normal * iw1 + v[2].normal * iw2).normalize_or_zero(),
                )
            } else {
                (
                    0.5 * (v[0].u + v[1].u),
                    0.5 * (v[0].v + v[1].v),
                    face_normal,
                )
            };
            let normal = if render_mode == RenderMode::FlatShaded {
                face_normal
            } else {
                normal
            };
            let surface = match surface {
                Surface::Solid { color } => Surface::Solid { color },
                Surface::Textured { texture, flags, .. } => Surface::Textured {
                    texture,
                    flags,
                    u,
                    v: vv,
                },
            };
            let Some((mut color, additive)) = shade_surface(surface, normal, scene, render_mode)
            else {
                continue;
            };
            if solid_alpha {
                color[3] = color[3].min(1.0);
            }
            let rgba = color_to_u8(color);
            if additive && !solid_alpha {
                img.blend_pixel(x, y, rgba, true);
            } else if solid_alpha || rgba[3] < 255 {
                img.blend_pixel(x, y, rgba, false);
            } else {
                img.set_pixel(x, y, rgba);
            }
            zbuffer[index] = depth;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::scene::DisplayFlag;
    use hlam_core::bones::BoneTransformInfo;

    fn fixture(name: &str) -> EditableStudioModel {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("models");
        let dir = root.join(name);
        let mdl = dir.join(format!("{name}.mdl"));
        let path = if mdl.is_file() {
            mdl
        } else {
            dir.join(format!("{name}.dol"))
        };
        let model = hlam_core::load_from_path(&path).expect("fixture loads");
        hlam_core::convert_to_editable(&model).expect("editable")
    }

    fn render_fixture(name: &str, scene: &SceneState) -> RenderImage {
        let editable = fixture(name);
        let render_model = RenderModel::from_editable(&editable);
        let mut transformer = hlam_core::bones::BoneTransformer::new();
        let seq = if editable.sequences.is_empty() { -1 } else { 0 };
        let info = BoneTransformInfo::with_sequence(seq, 0.0);
        let bones = transformer.set_up_bones(&editable, &info);
        let mut camera = Camera {
            origin: Vec3::new(0.0, 0.0, 0.0),
            distance: 10.0,
            fov: 50.0,
            ..Camera::default()
        };
        camera.set_window_size(160, 120);
        render_model.render(bones, camera.view_projection(), scene, 160, 120)
    }

    impl RenderModel {
        pub fn render(
            &self,
            bones: &[Mat4],
            view_proj: Mat4,
            scene: &SceneState,
            width: u32,
            height: u32,
        ) -> RenderImage {
            render_model(self, bones, view_proj, scene, width, height)
        }
    }

    fn non_background_pixels(image: &RenderImage, background: [u8; 4]) -> usize {
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| **px != background)
            .count()
    }

    #[test]
    fn renders_model_with_texture_and_skinning() {
        let scene = SceneState {
            show_ground: false,
            ..SceneState::default()
        };
        let image = render_fixture("basic", &scene);
        let background = image.get_pixel(0, 0);
        assert!(non_background_pixels(&image, background) > 20);
        assert!(RenderModel::from_editable(&fixture("xash")).has_weighted_vertices);
    }

    #[test]
    fn texture_modes_and_wireframe_change_output() {
        let mut textured = SceneState {
            show_ground: false,
            ..SceneState::default()
        };
        let a = render_fixture("multi", &textured);
        textured.render_mode = RenderMode::Wireframe;
        let b = render_fixture("multi", &textured);
        assert_ne!(a, b);
        textured.render_mode = RenderMode::FlatShaded;
        let c = render_fixture("multi", &textured);
        assert_ne!(a, c);
    }

    #[test]
    fn overlays_and_background_change_output() {
        let base = SceneState {
            show_ground: false,
            ..SceneState::default()
        };
        let plain = render_fixture("basic", &base);
        let mut overlays = base.clone();
        for flag in [
            DisplayFlag::Bones,
            DisplayFlag::Hitboxes,
            DisplayFlag::Attachments,
            DisplayFlag::Bbox,
            DisplayFlag::Normals,
            DisplayFlag::Axes,
            DisplayFlag::Crosshair,
            DisplayFlag::EyePosition,
        ] {
            overlays.toggle_flag(flag);
        }
        let with_overlays = render_fixture("basic", &overlays);
        assert_ne!(plain, with_overlays);
        let mut ground = base.clone();
        ground.show_ground = true;
        ground.show_shadow = true;
        let with_ground = render_fixture("basic", &ground);
        assert_ne!(plain, with_ground);
    }

    #[test]
    fn transparent_capture_and_png_roundtrip() {
        let mut scene = SceneState {
            show_ground: false,
            transparent_background: true,
            ..SceneState::default()
        };
        let image = render_fixture("basic", &scene);
        assert!(image.pixels.as_chunks::<4>().0.iter().any(|px| px[3] == 0));
        assert!(!image.is_fully_transparent());
        let png = image.to_png();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
        scene.transparent_background = false;
        let opaque = render_fixture("basic", &scene);
        assert!(!opaque.pixels.as_chunks::<4>().0.iter().any(|px| px[3] == 0));
        let dir = std::env::temp_dir().join(format!("hlam-render-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("capture.png");
        opaque.save_png(&path).expect("save png");
        assert_eq!(std::fs::read(&path).expect("read png"), opaque.to_png());
        let _ = std::fs::remove_dir_all(dir);
    }
}
