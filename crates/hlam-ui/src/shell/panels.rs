//! Dockable editor panels: view/toggle panels plus validated editing controls.

use std::path::PathBuf;

use hlam_app::{AssetDocument, CameraKind};
use hlam_assets::texture::indexed_to_rgba;
use hlam_core::flags::{
    STUDIO_NF_ADDITIVE, STUDIO_NF_CHROME, STUDIO_NF_FLATSHADE, STUDIO_NF_FULLBRIGHT,
    STUDIO_NF_MASKED, STUDIO_NF_MIPMAPS,
};
use hlam_dock::PanelId;
use hlam_render::BackgroundFit;
use hlam_render::scene::{DisplayFlag, RenderMode};
use rune::tok::{self, radius, space, type_};
use rune::{Color, Drag, El, ImageFilter, Pixels, ScrollSpec, Tx, col, el, row, text, text_input};

use super::ShellState;

pub(super) fn chip(
    t: &tok::Theme,
    key: impl Into<String>,
    label: impl Into<String>,
    checked: bool,
) -> El {
    let key = key.into();
    let label = label.into();
    let accent = tok::accent(0, false);
    el().key(key)
        .role("button")
        .label(label.clone())
        .checked(checked)
        .focusable(true)
        .h(22.0)
        .px(8.0)
        .center()
        .radius(radius::SM)
        .fill(if checked {
            accent.alpha(0.22)
        } else {
            t.control_track
        })
        .hover(t.hover)
        .child(text(label).color(if checked { accent } else { t.text }))
}

pub(super) fn info_row(t: &tok::Theme, label: &str, value: impl Into<String>) -> El {
    row()
        .key(format!("info-{label}"))
        .w_full()
        .gap(space::S1)
        .items_center()
        .child(
            text(label.to_string())
                .key("info-label")
                .w(92.0)
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(text(value.into()).grow(1.0).color(t.text).key("info-value"))
}

pub(super) fn heading(t: &tok::Theme, title: &str) -> El {
    text(title.to_string())
        .font(type_::SECTION)
        .color(t.text_secondary)
}

pub(super) fn summary(t: &tok::Theme, key: &'static str, value: impl Into<String>) -> El {
    text(value.into())
        .key(key)
        .w_full()
        .font(type_::LABEL)
        .color(t.text)
        .wrap()
}

pub(super) fn field_row(
    s: &ShellState,
    key: &'static str,
    label: &str,
    placeholder: &str,
    t: &tok::Theme,
) -> El {
    field_row_with_label_width(s, key, label, placeholder, 252.0, t)
}

pub(super) fn field_row_with_label_width(
    s: &ShellState,
    key: &'static str,
    label: &str,
    placeholder: &str,
    label_width: f32,
    t: &tok::Theme,
) -> El {
    let Some(edit) = s.fields.get(key) else {
        return col();
    };
    let input = text_input(edit, type_::BODY)
        .key(format!("input-{key}"))
        .label(label.to_string())
        .placeholder(placeholder, t.text_secondary)
        .single_line()
        .select_all_on_focus(true)
        .align_y(rune::Align::Center)
        .color(t.text)
        .grow(1.0)
        .min_w(48.0)
        .h(22.0)
        .px(6.0)
        .radius(radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .on_edit(move |st: &mut ShellState| st.fields.entry(key.to_string()).or_default())
        .on_submit(move |st: &mut ShellState, _: &mut Tx| st.apply_field(key));
    let mut column = col().key(format!("field-{key}")).w_full().gap(1.0).child(
        row()
            .key(format!("field-controls-{key}"))
            .w_full()
            .gap(space::S1)
            .center_y()
            .child(
                text(label.to_string())
                    .key(format!("field-label-{key}"))
                    .w(label_width)
                    .shrink()
                    .font(type_::LABEL)
                    .color(t.text_secondary),
            )
            .child(input)
            .child(
                chip(t, format!("apply-{key}"), "Apply", false)
                    .on_press(move |st: &mut ShellState| st.apply_field(key)),
            )
            .child(
                chip(t, format!("clear-{key}"), "Clear", false)
                    .on_press(move |st: &mut ShellState| st.clear_field_key(key)),
            ),
    );
    if let Some(error) = s.field_errors.get(key) {
        column = column.child(
            text(error.clone())
                .key(format!("error-{key}"))
                .font(type_::LABEL)
                .color(Color::srgb_u8(237, 92, 92)),
        );
    }
    column
}

fn compact_field_row(
    s: &ShellState,
    key: &'static str,
    label: &str,
    placeholder: &str,
    t: &tok::Theme,
) -> El {
    compact_field_row_inner(s, key, label, placeholder, None, t)
}

#[allow(clippy::too_many_arguments)]
fn compact_color_field_row(
    s: &ShellState,
    key: &'static str,
    label: &str,
    placeholder: &str,
    swatch_key: &str,
    swatch_label: &str,
    rgb: [u8; 3],
    on_open: impl Fn(&mut ShellState) + 'static,
    t: &tok::Theme,
) -> El {
    let swatch = super::color_picker::color_swatch_button(
        swatch_key,
        swatch_label,
        rgb,
        24.0,
        22.0,
        on_open,
    );
    compact_field_row_inner(s, key, label, placeholder, Some(swatch), t)
}

fn compact_field_row_inner(
    s: &ShellState,
    key: &'static str,
    label: &str,
    placeholder: &str,
    swatch: Option<El>,
    t: &tok::Theme,
) -> El {
    let Some(edit) = s.fields.get(key) else {
        return col();
    };
    let input = text_input(edit, type_::BODY)
        .key(format!("input-{key}"))
        .label(label.to_string())
        .placeholder(placeholder, t.text_secondary)
        .single_line()
        .select_all_on_focus(true)
        .align_y(rune::Align::Center)
        .color(t.text)
        .grow(1.0)
        .min_w(36.0)
        .h(22.0)
        .px(5.0)
        .radius(radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .on_edit(move |st: &mut ShellState| st.fields.entry(key.to_string()).or_default())
        .on_submit(move |st: &mut ShellState, _: &mut Tx| st.apply_field(key));
    let mut controls = row()
        .key(format!("field-controls-{key}"))
        .w_full()
        .gap(space::S1)
        .center_y()
        .child(
            text(label.to_string())
                .key(format!("field-label-{key}"))
                .w(68.0)
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(input);
    if let Some(swatch) = swatch {
        controls = controls.child(swatch);
    }
    controls = controls
        .child(
            chip(t, format!("apply-{key}"), "Apply", false)
                .on_press(move |st: &mut ShellState| st.apply_field(key)),
        )
        .child(
            chip(t, format!("clear-{key}"), "Clear", false)
                .on_press(move |st: &mut ShellState| st.clear_field_key(key)),
        );
    let mut column = col()
        .key(format!("field-{key}"))
        .w_full()
        .gap(1.0)
        .child(controls);
    if let Some(error) = s.field_errors.get(key) {
        column = column.child(
            text(error.clone())
                .key(format!("error-{key}"))
                .font(type_::LABEL)
                .color(Color::srgb_u8(237, 92, 92)),
        );
    }
    column
}

fn vec3_text(v: hlam_render::glam::Vec3) -> String {
    format!("{:.2}, {:.2}, {:.2}", v.x, v.y, v.z)
}

fn scene_toggle(t: &tok::Theme, key: &str, label: &str, checked: bool, flag: DisplayFlag) -> El {
    chip(t, key, label, checked).on_press(move |st: &mut ShellState| {
        st.toggle_scene_flag(flag);
    })
}

pub fn render_panel(s: &ShellState, panel: PanelId, t: &tok::Theme) -> El {
    let slug = super::panel_slug(panel);
    let body = match panel {
        PanelId::Messages => messages_panel(s, t),
        PanelId::FileBrowser => file_browser_panel(s, t),
        _ => match s.app.active_asset() {
            Some(asset) => asset_panel(s, asset, panel, t),
            None => col()
                .key("panel-empty")
                .gap(space::S1)
                .items_center()
                .py(space::S6)
                .child(text("No active asset").font(type_::TITLE).color(t.text))
                .child(
                    text("Open a .mdl or .dol model from File > Open.")
                        .font(type_::BODY)
                        .color(t.text_secondary),
                ),
        },
    };
    col()
        .key(format!("panel-{slug}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(
            col()
                .key(format!("panel-body-{slug}"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .padding(6.0)
                .gap(2.0)
                .child(body),
        )
}

fn asset_panel(s: &ShellState, asset: &AssetDocument, panel: PanelId, t: &tok::Theme) -> El {
    match panel {
        PanelId::Scene => scene_panel(asset, t),
        PanelId::ModelDisplay => model_display_panel(asset, t),
        PanelId::Lighting => lighting_panel(s, asset, t),
        PanelId::Cameras => cameras_panel(s, asset, t),
        PanelId::Sequences => sequences_panel(s, asset, t),
        PanelId::BodyParts => bodyparts_panel(s, asset, t),
        PanelId::Textures => textures_panel(s, asset, t),
        PanelId::ModelData => model_data_panel(s, asset, t),
        PanelId::Bones => bones_panel(s, asset, t),
        PanelId::BoneControllers => bone_controllers_panel(s, asset, t),
        PanelId::PoseParameters => pose_parameters_panel(s, asset, t),
        PanelId::Attachments => attachments_panel(s, asset, t),
        PanelId::Hitboxes => hitboxes_panel(s, asset, t),
        PanelId::Transformation => transformation_panel(s, asset, t),
        PanelId::Model => model_panel(s, asset, t),
        PanelId::Ground => ground_panel(s, asset, t),
        PanelId::Background => background_panel(s, asset, t),
        PanelId::Messages | PanelId::FileBrowser => col(),
    }
}

fn scene_panel(asset: &AssetDocument, t: &tok::Theme) -> El {
    let scene = &asset.scene;
    let modes = [
        ("mode-Wireframe", "Wireframe", RenderMode::Wireframe),
        ("mode-Flat", "Flat", RenderMode::FlatShaded),
        ("mode-Smooth", "Smooth", RenderMode::SmoothShaded),
        ("mode-Textured", "Textured", RenderMode::TextureShaded),
    ];
    let mut mode_row = row().key("scene-modes").flex_wrap().gap(space::S1);
    for (key, label, mode) in modes {
        mode_row = mode_row.child(chip(t, key, label, scene.render_mode == mode).on_press(
            move |st: &mut ShellState| {
                st.set_render_mode(mode);
            },
        ));
    }
    let flags: [(&str, &str, bool, DisplayFlag); 13] = [
        (
            "flag-ground",
            "Ground",
            scene.show_ground,
            DisplayFlag::Ground,
        ),
        (
            "flag-origin",
            "Origin",
            scene.show_origin,
            DisplayFlag::Origin,
        ),
        ("flag-axes", "Axes", scene.show_axes, DisplayFlag::Axes),
        ("flag-bones", "Bones", scene.show_bones, DisplayFlag::Bones),
        (
            "flag-hitboxes",
            "Hitboxes",
            scene.show_hitboxes,
            DisplayFlag::Hitboxes,
        ),
        (
            "flag-attachments",
            "Attachments",
            scene.show_attachments,
            DisplayFlag::Attachments,
        ),
        (
            "flag-eye",
            "Eye Position",
            scene.show_eye_position,
            DisplayFlag::EyePosition,
        ),
        (
            "flag-bbox",
            "Bounding Box",
            scene.show_bbox,
            DisplayFlag::Bbox,
        ),
        (
            "flag-cbox",
            "Clipping Box",
            scene.show_cbox,
            DisplayFlag::Cbox,
        ),
        (
            "flag-normals",
            "Normals",
            scene.show_normals,
            DisplayFlag::Normals,
        ),
        (
            "flag-wire-overlay",
            "Wireframe Overlay",
            scene.show_wireframe_overlay,
            DisplayFlag::WireframeOverlay,
        ),
        (
            "flag-crosshair",
            "Crosshair",
            scene.show_crosshair,
            DisplayFlag::Crosshair,
        ),
        (
            "flag-shadow",
            "Shadow",
            scene.show_shadow,
            DisplayFlag::Shadow,
        ),
    ];
    let mut grid = col().key("scene-flags").gap(space::S1);
    for chunk in flags.chunks(2) {
        let second_key = chunk.get(1).map(|entry| entry.0).unwrap_or("end");
        let mut r = row()
            .key(format!("flag-row-{}-{second_key}", chunk[0].0))
            .flex_wrap()
            .gap(space::S1);
        for (key, label, checked, flag) in chunk {
            r = r.child(scene_toggle(t, key, label, *checked, *flag));
        }
        grid = grid.child(r);
    }
    let scene_summary = format!(
        "Mode: {:?} | Ground: {} | Bones: {} | Hitboxes: {} | Attachments: {} | Eye: {} | BBox: {} | Crosshair: {} | Shadow: {}",
        scene.render_mode,
        on_off(scene.show_ground),
        on_off(scene.show_bones),
        on_off(scene.show_hitboxes),
        on_off(scene.show_attachments),
        on_off(scene.show_eye_position),
        on_off(scene.show_bbox),
        on_off(scene.show_crosshair),
        on_off(scene.show_shadow),
    );
    col()
        .key("scene-panel")
        .gap(2.0)
        .child(mode_row)
        .child(grid)
        .child(
            chip(t, "scene-reset-flags", "Reset Display Flags", false)
                .on_press(|st: &mut ShellState| st.reset_display_flags()),
        )
        .child(summary(t, "scene-summary", scene_summary))
}

pub(super) fn on_off(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

fn model_display_panel(asset: &AssetDocument, t: &tok::Theme) -> El {
    let scene = &asset.scene;
    let mut modes = row().key("display-modes").flex_wrap().gap(space::S1);
    for (key, label, mode) in [
        ("display-mode-wire", "Wireframe", RenderMode::Wireframe),
        ("display-mode-flat", "Flat", RenderMode::FlatShaded),
        ("display-mode-smooth", "Smooth", RenderMode::SmoothShaded),
        (
            "display-mode-textured",
            "Textured",
            RenderMode::TextureShaded,
        ),
    ] {
        modes = modes.child(chip(t, key, label, scene.render_mode == mode).on_press(
            move |st: &mut ShellState| {
                st.set_render_mode(mode);
            },
        ));
    }
    let display_summary = format!(
        "Mode: {:?} | Backface: {} | Chromify: {} | Attachment colors: {} | Overlay: {}",
        scene.render_mode,
        on_off(scene.enable_backface_culling),
        on_off(scene.chromify_textures),
        on_off(scene.colors_by_attachment),
        on_off(scene.show_wireframe_overlay),
    );
    let mut toggles = row().key("display-toggles").flex_wrap().gap(space::S1);
    toggles = toggles
        .child(
            chip(
                t,
                "display-backface",
                format!(
                    "Backface culling: {}",
                    on_off(scene.enable_backface_culling)
                ),
                scene.enable_backface_culling,
            )
            .on_press(|st: &mut ShellState| {
                if let Some(asset) = st.app.active_asset_mut() {
                    asset.scene.enable_backface_culling = !asset.scene.enable_backface_culling;
                }
                st.bump_frame();
            }),
        )
        .child(
            chip(
                t,
                "display-chromify",
                format!("Chromify textures: {}", on_off(scene.chromify_textures)),
                scene.chromify_textures,
            )
            .on_press(|st: &mut ShellState| {
                if let Some(asset) = st.app.active_asset_mut() {
                    asset.scene.chromify_textures = !asset.scene.chromify_textures;
                }
                st.bump_frame();
            }),
        )
        .child(
            chip(
                t,
                "display-attach-colors",
                format!(
                    "Colors by attachment: {}",
                    on_off(scene.colors_by_attachment)
                ),
                scene.colors_by_attachment,
            )
            .on_press(|st: &mut ShellState| {
                if let Some(asset) = st.app.active_asset_mut() {
                    asset.scene.colors_by_attachment = !asset.scene.colors_by_attachment;
                }
                st.bump_frame();
            }),
        )
        .child(
            chip(
                t,
                "display-shadows",
                format!("Draw shadows: {}", on_off(scene.show_shadow)),
                scene.show_shadow,
            )
            .on_press(|st: &mut ShellState| {
                if let Some(asset) = st.app.active_asset_mut() {
                    asset.scene.show_shadow = !asset.scene.show_shadow;
                }
                st.bump_frame();
            }),
        )
        .child(
            chip(
                t,
                "display-fix-shadow",
                format!(
                    "Fix shadow Z fighting: {}",
                    on_off(scene.fix_shadow_z_fighting)
                ),
                scene.fix_shadow_z_fighting,
            )
            .on_press(|st: &mut ShellState| {
                if let Some(asset) = st.app.active_asset_mut() {
                    asset.scene.fix_shadow_z_fighting = !asset.scene.fix_shadow_z_fighting;
                }
                st.bump_frame();
            }),
        );
    col()
        .key("model-display-panel")
        .gap(2.0)
        .child(modes)
        .child(toggles)
        .child(summary(t, "display-summary", display_summary))
}

fn lighting_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let light = &asset.scene.sky_light;
    let summary_text = format!(
        "Ambient: {} | Shade: {} | Direction: {} | Color: {}",
        light.ambient,
        light.shade,
        vec3_text(light.direction),
        vec3_text(light.color)
    );
    col()
        .key("lighting-panel")
        .gap(2.0)
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "light_direction",
                    "Direction",
                    "0, 0, -1",
                    t,
                )))
                .child(cell(compact_color_field_row(
                    s,
                    "light_color",
                    "Color",
                    "1, 1, 1",
                    "light-color-picker",
                    "Pick light color",
                    super::color_picker::rgb_u8([light.color.x, light.color.y, light.color.z]),
                    super::color_picker::open_light_color_picker,
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "light_ambient",
                    "Ambient",
                    "32",
                    t,
                ))),
        )
        .child(
            columns()
                .child(cell(compact_field_row(s, "light_shade", "Shade", "192", t)))
                .child(cell(compact_field_row(s, "light_pitch", "Pitch", "0", t)))
                .child(cell(compact_field_row(s, "light_yaw", "Yaw", "0", t))),
        )
        .child(
            row()
                .key("light-buttons")
                .gap(space::S1)
                .flex_wrap()
                .child(
                    chip(t, "light-ambient-down", "Ambient -", false)
                        .on_press(|st: &mut ShellState| st.adjust_light_ambient(-8)),
                )
                .child(
                    chip(t, "light-ambient-up", "Ambient +", false)
                        .on_press(|st: &mut ShellState| st.adjust_light_ambient(8)),
                )
                .child(
                    chip(t, "light-shade-down", "Shade -", false)
                        .on_press(|st: &mut ShellState| st.adjust_light_shade(-8)),
                )
                .child(
                    chip(t, "light-shade-up", "Shade +", false)
                        .on_press(|st: &mut ShellState| st.adjust_light_shade(8)),
                ),
        )
        .child(summary(t, "light-summary", summary_text))
}

fn cameras_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let mut kinds = row().key("camera-kinds").flex_wrap().gap(space::S1);
    for (key, label, kind) in [
        ("camera-arcball", "Arc Ball", CameraKind::ArcBall),
        ("camera-freelook", "Free Look", CameraKind::FreeLook),
        (
            "camera-firstperson",
            "First Person",
            CameraKind::FirstPerson,
        ),
    ] {
        kinds = kinds.child(
            chip(t, key, label, asset.camera_kind == kind)
                .on_press(move |st: &mut ShellState| st.set_camera_kind(kind)),
        );
    }
    let saved = s.saved_view.is_some();
    let camera_summary = format!(
        "Kind: {} | FOV: {:.1} | Distance: {:.2}\nAngles: pitch {:.1}°, yaw {:.1}°\nSaved view: {}",
        asset.camera_kind.name(),
        asset.camera.fov,
        asset.camera.distance,
        asset.camera.pitch,
        asset.camera.yaw,
        if saved { "Yes" } else { "No" }
    );
    col()
        .key("cameras-panel")
        .gap(2.0)
        .child(kinds)
        .child(
            row()
                .key("camera-actions")
                .flex_wrap()
                .gap(space::S1)
                .child(
                    chip(t, "camera-center", "Center View", false)
                        .on_press(|st: &mut ShellState| st.center_camera()),
                )
                .child(
                    chip(t, "camera-save-view", "Save View", false)
                        .on_press(|st: &mut ShellState| st.save_view()),
                )
                .child(
                    chip(t, "camera-restore-view", "Restore View", saved)
                        .on_press(|st: &mut ShellState| st.restore_view()),
                ),
        )
        .child(compact_field_row(s, "camera_fov", "FOV", "e.g. 70", t))
        .child(summary(t, "camera-summary", camera_summary))
}

fn sequences_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    if s.flow_mode {
        return sequences_panel_flow(s, asset, t);
    }
    let seq_index = usize::try_from(asset.entity.sequence).unwrap_or(usize::MAX);
    let seq = asset.editable.sequences.get(seq_index);
    let seq_options: Vec<(String, String)> = asset
        .editable
        .sequences
        .iter()
        .enumerate()
        .map(|(index, sq)| (index.to_string(), format!("{index}: {}", sq.label)))
        .collect();
    let seq_value = seq
        .map(|sq| format!("{}: {}", asset.entity.sequence, sq.label))
        .unwrap_or_else(|| "None".to_string());
    let seq_selected = seq_index.min(seq_options.len().saturating_sub(1));
    let (fps, num_frames, flags, event_count, looping) = seq
        .map(|sq| {
            (
                sq.fps,
                sq.num_frames,
                sq.flags,
                sq.events.len(),
                (sq.flags & hlam_core::flags::STUDIO_LOOPING) != 0,
            )
        })
        .unwrap_or((0.0, 0, 0, 0, false));
    let event_options: Vec<(String, String)> = seq
        .map(|sq| {
            sq.events
                .iter()
                .enumerate()
                .map(|(index, event)| {
                    (
                        index.to_string(),
                        format!(
                            "{index}: frame {} id {} type {} options {:?}",
                            event.frame, event.event_id, event.type_, event.options
                        ),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let event_selected = s.selected_event.min(event_options.len().saturating_sub(1));
    let event_value = seq
        .and_then(|sq| sq.events.get(s.selected_event))
        .map(|event| {
            format!(
                "{}: frame {} id {}",
                s.selected_event, event.frame, event.event_id
            )
        })
        .unwrap_or_else(|| "None".to_string());
    let sequence_summary = seq
        .map(|sq| {
            format!(
                "Seq {}: {} | FPS {:.2} | Flags 0x{:X} | Frames {} | Events {} | Selected event {}",
                asset.entity.sequence,
                sq.label,
                sq.fps,
                sq.flags,
                sq.num_frames,
                sq.events.len(),
                s.selected_event
            )
        })
        .unwrap_or_else(|| "No active sequence".to_string());
    let left = col()
        .gap(2.0)
        .child(select_control(
            t,
            "seq-select",
            "Sequence",
            seq_value,
            SelectList { options: &seq_options, selected: seq_selected, open: s.open_select.as_deref() == Some("seq-select") },
            |st, index| st.select_sequence(index),
        ))
        .child(
            row()
                .gap(4.0)
                .items_center()
                .child(
                    chip(
                        t,
                        "seq-looping",
                        format!("Looping: {}", on_off(looping)),
                        looping,
                    )
                    .on_press(|st: &mut ShellState| st.toggle_sequence_looping()),
                )
                .child(
                    text(format!(
                        "FPS {fps:.2} | Frames {num_frames} | Flags 0x{flags:X} | Events {event_count}"
                    ))
                    .font(type_::LABEL)
                    .color(t.text_secondary),
                ),
        )
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "seq_label",
                    "Label",
                    "new label",
                    t,
                )))
                .child(cell(compact_field_row(s, "seq_fps", "FPS", "e.g. 30", t))),
        )
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "seq_activity",
                    "Activity",
                    "0",
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "seq_weight",
                    "Weight",
                    "0",
                    t,
                ))),
        );
    let right = col()
        .gap(2.0)
        .child(select_control(
            t,
            "event-select",
            "Event",
            event_value,
            SelectList {
                options: &event_options,
                selected: event_selected,
                open: s.open_select.as_deref() == Some("event-select"),
            },
            |st, index| st.select_event(index),
        ))
        .child(
            row()
                .key("event-actions")
                .gap(4.0)
                .flex_wrap()
                .child(
                    chip(t, "event-add", "Add Event", false)
                        .on_press(|st: &mut ShellState| st.add_sequence_event()),
                )
                .child(
                    chip(t, "event-remove", "Remove Event", false)
                        .on_press(|st: &mut ShellState| st.remove_selected_event()),
                ),
        )
        .child(
            columns()
                .child(cell(compact_field_row(s, "event_frame", "Frame", "0", t)))
                .child(cell(compact_field_row(s, "event_id", "Id", "1000", t))),
        )
        .child(compact_field_row(s, "event_options", "Options", "text", t));
    col()
        .key("sequences-panel")
        .gap(2.0)
        .child(columns().child(cell(left)).child(cell(right)))
        .child(summary(t, "sequence-summary", sequence_summary))
}

fn sequences_panel_flow(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let mut list = col().key("sequence-list").gap(space::S1);
    for (index, seq) in asset.editable.sequences.iter().enumerate() {
        let selected = asset.entity.sequence == index as i32;
        list = list.child(
            chip(
                t,
                format!("seq-select-{index}"),
                format!("{index}: {}", seq.label),
                selected,
            )
            .on_press(move |st: &mut ShellState| {
                st.select_sequence(index);
            }),
        );
    }
    let seq_index = usize::try_from(asset.entity.sequence).unwrap_or(usize::MAX);
    let seq = asset.editable.sequences.get(seq_index);
    let (fps, num_frames, flags, event_count, looping) = seq
        .map(|sq| {
            (
                sq.fps,
                sq.num_frames,
                sq.flags,
                sq.events.len(),
                (sq.flags & hlam_core::flags::STUDIO_LOOPING) != 0,
            )
        })
        .unwrap_or((0.0, 0, 0, 0, false));
    let mut events = col().key("event-list").gap(space::S1);
    if let Some(seq) = seq {
        for (index, event) in seq.events.iter().enumerate() {
            let selected = s.selected_event == index;
            events = events.child(
                chip(
                    t,
                    format!("event-select-{index}"),
                    format!(
                        "{index}: frame {} id {} type {} options {:?}",
                        event.frame, event.event_id, event.type_, event.options
                    ),
                    selected,
                )
                .on_press(move |st: &mut ShellState| st.select_event(index)),
            );
        }
    }
    let sequence_summary = seq
        .map(|sq| {
            format!(
                "Seq {}: {} | FPS {:.2} | Flags 0x{:X} | Frames {} | Events {} | Selected event {}",
                asset.entity.sequence,
                sq.label,
                sq.fps,
                sq.flags,
                sq.num_frames,
                sq.events.len(),
                s.selected_event
            )
        })
        .unwrap_or_else(|| "No active sequence".to_string());
    col()
        .key("sequences-panel")
        .gap(space::S1)
        .child(heading(t, "Sequences"))
        .child(list)
        .child(info_row(
            t,
            "Active",
            seq.map(|sq| format!("{}: {}", asset.entity.sequence, sq.label))
                .unwrap_or_else(|| "None".to_string()),
        ))
        .child(info_row(t, "FPS", format!("{fps:.2}")))
        .child(info_row(t, "Frames", format!("{num_frames}")))
        .child(info_row(t, "Flags", format!("0x{flags:X}")))
        .child(info_row(t, "Events", format!("{event_count}")))
        .child(
            chip(
                t,
                "seq-looping",
                format!("Looping: {}", on_off(looping)),
                looping,
            )
            .on_press(|st: &mut ShellState| st.toggle_sequence_looping()),
        )
        .child(field_row(s, "seq_label", "Sequence label", "new label", t))
        .child(field_row(s, "seq_fps", "Sequence FPS", "e.g. 30", t))
        .child(field_row(s, "seq_activity", "Activity", "0", t))
        .child(field_row(s, "seq_weight", "Activity weight", "0", t))
        .child(heading(t, "Events"))
        .child(events)
        .child(
            row()
                .key("event-actions")
                .flex_wrap()
                .gap(space::S1)
                .child(
                    chip(t, "event-add", "Add Event", false)
                        .on_press(|st: &mut ShellState| st.add_sequence_event()),
                )
                .child(
                    chip(t, "event-remove", "Remove Event", false)
                        .on_press(|st: &mut ShellState| st.remove_selected_event()),
                ),
        )
        .child(field_row(s, "event_frame", "Event frame", "0", t))
        .child(field_row(s, "event_id", "Event id", "1000", t))
        .child(field_row(s, "event_options", "Event options", "text", t))
        .child(summary(t, "sequence-summary", sequence_summary))
}

fn bodyparts_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    if s.flow_mode {
        return bodyparts_panel_flow(s, asset, t);
    }
    let mut selectors = row().w_full().gap(8.0).items_start().flex_wrap();
    for (index, part) in asset.editable.bodyparts.iter().enumerate() {
        let current = asset.body_value_for_group(index);
        let options: Vec<(String, String)> = part
            .models
            .iter()
            .enumerate()
            .map(|(value, model)| {
                let name = if model.name.is_empty() {
                    format!("{value}")
                } else {
                    format!("{value}: {}", model.name)
                };
                (value.to_string(), name)
            })
            .collect();
        let value_label = part
            .models
            .get(usize::try_from(current.max(0)).unwrap_or(usize::MAX))
            .map(|model| {
                if model.name.is_empty() {
                    format!("{current}")
                } else {
                    format!("{current}: {}", model.name)
                }
            })
            .unwrap_or_else(|| format!("{current}"));
        let key = format!("bodypart-{index}-select");
        let open = s.open_select.as_deref() == Some(key.as_str());
        let selected = usize::try_from(current.max(0)).unwrap_or(0);
        let part_name = part.name.clone();
        let control = select_control(
            t,
            &key,
            &part_name,
            value_label,
            SelectList {
                options: &options,
                selected,
                open,
            },
            move |st, value| {
                st.selected_submodel = (index, value);
                st.set_bodygroup(index, value as i32);
            },
        );
        selectors = selectors.child(col().grow(1.0).flex_basis(0.0).min_w(180.0).child(control));
    }
    let skin_options: Vec<(String, String)> = (0..asset.editable.skin_families.len())
        .map(|index| (index.to_string(), format!("Skin {index}")))
        .collect();
    let skin_selected = usize::try_from(asset.entity.skin).unwrap_or(0);
    selectors = selectors.child(col().grow(1.0).flex_basis(0.0).min_w(140.0).child(
        select_control(
            t,
            "skin-select",
            "Skin",
            format!("Skin {}", asset.entity.skin),
            SelectList {
                options: &skin_options,
                selected: skin_selected,
                open: s.open_select.as_deref() == Some("skin-select"),
            },
            |st, index| st.set_skin(index as i32),
        ),
    ));
    let values: Vec<String> = (0..asset.editable.bodyparts.len())
        .map(|index| {
            format!(
                "{}={}",
                asset.editable.bodyparts[index].name,
                asset.body_value_for_group(index)
            )
        })
        .collect();
    let (bodypart, submodel) = s.selected_submodel;
    let selected_name = asset
        .editable
        .bodyparts
        .get(bodypart)
        .and_then(|part| part.models.get(submodel))
        .map(|model| model.name.clone())
        .unwrap_or_default();
    let body_summary = format!(
        "Body: {} | Skin {} | Model {}:{} {}",
        values.join(", "),
        asset.entity.skin,
        bodypart,
        submodel,
        selected_name
    );
    col()
        .key("bodyparts-panel")
        .gap(2.0)
        .child(selectors)
        .child(compact_field_row(
            s,
            "submodel_name",
            "Model name",
            "model name",
            t,
        ))
        .child(summary(t, "bodyparts-summary", body_summary))
}

fn bodyparts_panel_flow(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let mut body = col().key("bodyparts-list").gap(space::S1);
    for (index, part) in asset.editable.bodyparts.iter().enumerate() {
        let current = asset.body_value_for_group(index);
        let mut chips = row()
            .key(format!("bodypart-{index}-values"))
            .flex_wrap()
            .gap(space::S1);
        let mut limit = 12usize;
        for (value, model) in part.models.iter().enumerate() {
            if limit == 0 {
                break;
            }
            limit -= 1;
            let name = if model.name.is_empty() {
                format!("{value}")
            } else {
                format!("{value}: {}", model.name)
            };
            chips = chips.child(
                chip(
                    t,
                    format!("body-{index}-{value}"),
                    name,
                    current == value as i32,
                )
                .on_press(move |st: &mut ShellState| {
                    st.selected_submodel = (index, value);
                    st.set_bodygroup(index, value as i32);
                }),
            );
        }
        body = body.child(
            col()
                .key(format!("bodypart-{index}"))
                .gap(space::S1)
                .child(
                    text(format!(
                        "{index}: {} ({} models)",
                        part.name,
                        part.models.len()
                    ))
                    .font(type_::LABEL)
                    .color(t.text_secondary),
                )
                .child(chips),
        );
    }
    let mut skins = row().key("skin-list").flex_wrap().gap(space::S1);
    for index in 0..asset.editable.skin_families.len().min(12) {
        skins = skins.child(
            chip(
                t,
                format!("skin-{index}"),
                format!("Skin {index}"),
                asset.entity.skin == index as i32,
            )
            .on_press(move |st: &mut ShellState| {
                st.set_skin(index as i32);
            }),
        );
    }
    let values: Vec<String> = (0..asset.editable.bodyparts.len())
        .map(|index| {
            format!(
                "{}={}",
                asset.editable.bodyparts[index].name,
                asset.body_value_for_group(index)
            )
        })
        .collect();
    let (bodypart, submodel) = s.selected_submodel;
    let selected_name = asset
        .editable
        .bodyparts
        .get(bodypart)
        .and_then(|part| part.models.get(submodel))
        .map(|model| model.name.clone())
        .unwrap_or_default();
    let body_summary = format!(
        "Body: {} | Skin {} | Model {}:{} {}",
        values.join(", "),
        asset.entity.skin,
        bodypart,
        submodel,
        selected_name
    );
    col()
        .key("bodyparts-panel")
        .gap(space::S1)
        .child(heading(t, "Body Parts"))
        .child(body)
        .child(heading(t, "Skin families"))
        .child(skins)
        .child(field_row(s, "submodel_name", "Model name", "model name", t))
        .child(summary(t, "bodyparts-summary", body_summary))
}

fn check_box(
    t: &tok::Theme,
    key: &'static str,
    label: &str,
    checked: bool,
    on_press: impl Fn(&mut ShellState) + 'static,
) -> El {
    let accent = tok::accent(0, false);
    el().key(key)
        .role("checkbox")
        .label(label.to_string())
        .checked(checked)
        .focusable(true)
        .h(20.0)
        .w_full()
        .on_press(move |st: &mut ShellState| on_press(st))
        .child(
            row()
                .w_full()
                .gap(5.0)
                .center_y()
                .child(
                    el().key(format!("{key}-box"))
                        .size(12.0, 12.0)
                        .radius(2.0)
                        .fill(if checked { accent } else { t.control_track })
                        .border(1.0, t.card_border),
                )
                .child(text(label.to_string()).font(type_::LABEL).color(t.text)),
        )
}

fn select_trigger(
    t: &tok::Theme,
    key: &str,
    label: &str,
    value: String,
    open: bool,
    on_press: impl Fn(&mut ShellState) + 'static,
) -> El {
    row()
        .key(format!("select-row-{key}"))
        .w_full()
        .gap(space::S1)
        .center_y()
        .child(
            text(label.to_string())
                .w(70.0)
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            el().key(key.to_string())
                .role("combobox")
                .label(label.to_string())
                .grow(1.0)
                .min_w(80.0)
                .h(22.0)
                .px(6.0)
                .center_y()
                .radius(radius::SM)
                .fill(t.control_track)
                .border(1.0, t.card_border)
                .hover(t.hover)
                .focusable(true)
                .on_press(move |st: &mut ShellState| on_press(st))
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(text(value).font(type_::LABEL).color(t.text))
                        .child(
                            text(if open { "▴" } else { "▾" })
                                .font(type_::LABEL)
                                .color(t.text_secondary),
                        ),
                ),
        )
}

fn select_options(
    t: &tok::Theme,
    key: &str,
    options: &[(String, String)],
    selected: usize,
    on_pick: impl Fn(&mut ShellState, usize) + Clone + 'static,
) -> El {
    let accent = tok::accent(0, false);
    let mut list = col()
        .key(format!("{key}-options"))
        .w_full()
        .max_h(120.0)
        .scroll(ScrollSpec::default())
        .gap(1.0)
        .padding(2.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .radius(radius::SM);
    for (index, (_, label)) in options.iter().enumerate() {
        let pick = on_pick.clone();
        list = list.child(
            el().key(format!("{key}-option-{index}"))
                .role("option")
                .label(label.clone())
                .checked(index == selected)
                .focusable(true)
                .w_full()
                .h(20.0)
                .px(6.0)
                .center_y()
                .radius(radius::SM)
                .fill(if index == selected {
                    accent.alpha(0.22)
                } else {
                    Color::TRANSPARENT
                })
                .hover(t.hover)
                .on_press(move |st: &mut ShellState| pick(st, index))
                .child(text(label.clone()).font(type_::LABEL).color(t.text)),
        );
    }
    list
}

struct SelectList<'a> {
    options: &'a [(String, String)],
    selected: usize,
    open: bool,
}

fn select_control(
    t: &tok::Theme,
    key: &str,
    label: &str,
    value: String,
    list: SelectList<'_>,
    on_pick: impl Fn(&mut ShellState, usize) + Clone + 'static,
) -> El {
    let SelectList {
        options,
        selected,
        open,
    } = list;
    let key_owned = key.to_string();
    let key_for_toggle = key_owned.clone();
    let mut control = col()
        .key(format!("select-control-{key}"))
        .w_full()
        .gap(1.0)
        .child(select_trigger(
            t,
            &key_owned,
            label,
            value,
            open,
            move |st: &mut ShellState| {
                st.open_select = if st.open_select.as_deref() == Some(key_for_toggle.as_str()) {
                    None
                } else {
                    Some(key_for_toggle.clone())
                };
            },
        ));
    if open && !options.is_empty() {
        let pick = on_pick.clone();
        control = control.child(select_options(
            t,
            &key_owned,
            options,
            selected,
            move |st: &mut ShellState, index: usize| {
                st.open_select = None;
                pick(st, index);
            },
        ));
    }
    control
}

fn cell(child: El) -> El {
    col().grow(1.0).flex_basis(0.0).min_w(0.0).child(child)
}

fn columns() -> El {
    row().w_full().gap(8.0).items_start()
}

fn slider_row(
    t: &tok::Theme,
    key: &'static str,
    label: &str,
    value: f32,
    range: (f32, f32),
    value_text: String,
    on_change: impl Fn(&mut ShellState, f32) + 'static,
) -> El {
    let (min, max) = range;
    let span = (max - min).max(1e-6);
    let frac = ((value - min) / span).clamp(0.0, 1.0);
    let accent = tok::accent(0, false);
    row()
        .key(format!("slider-row-{key}"))
        .w_full()
        .gap(space::S1)
        .center_y()
        .child(
            text(label.to_string())
                .w(70.0)
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            el().key(key)
                .role("slider")
                .label(label.to_string())
                .grow(1.0)
                .min_w(50.0)
                .h(18.0)
                .radius(9.0)
                .fill(t.control_track)
                .hit()
                .on_drag(move |st: &mut ShellState, d: &mut Drag, _: &mut Tx| {
                    if d.w <= 0.0 {
                        return;
                    }
                    let frac = (d.x / d.w).clamp(0.0, 1.0);
                    on_change(st, min + frac * span);
                    st.bump_frame();
                })
                .child(
                    el().key(format!("{key}-fill"))
                        .h_full()
                        .w_frac(frac)
                        .radius(9.0)
                        .fill(accent),
                ),
        )
        .child(text(value_text).w(34.0).font(type_::LABEL).color(t.text))
}

fn texture_mesh_options(asset: &AssetDocument, texture_index: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for bodypart in &asset.editable.bodyparts {
        for model in &bodypart.models {
            for mesh in &model.meshes {
                let used = asset.editable.skin_families.iter().any(|family| {
                    family
                        .get(usize::try_from(mesh.skin_ref).unwrap_or(usize::MAX))
                        .copied()
                        .map(i32::from)
                        == Some(texture_index as i32)
                });
                if used {
                    out.push((out.len().to_string(), format!("Mesh {}", out.len() + 1)));
                }
            }
        }
    }
    if out.len() > 1 {
        out.push(("all".to_string(), "All".to_string()));
    }
    out
}

fn textures_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let selected = asset.editable.textures.get(s.selected_texture);
    let preview_size = (150.0 * s.texture_scale).clamp(48.0, 190.0);
    let preview = match selected {
        Some(texture) => {
            let (w, h, rgba) = indexed_to_rgba(&texture.data);
            let aspect = w.max(1) as f32 / h.max(1) as f32;
            let (pw, ph) = if aspect >= 1.0 {
                (preview_size, (preview_size / aspect).max(16.0))
            } else {
                ((preview_size * aspect).max(16.0), preview_size)
            };
            let pixels = Pixels::from_rgba(w.max(1), h.max(1), rgba);
            el().key("texture-preview")
                .size(pw, ph)
                .radius(radius::SM)
                .pixels(&pixels)
                .image_filter(ImageFilter::Nearest)
        }
        None => el()
            .key("texture-preview-empty")
            .size(preview_size, preview_size)
            .fill(t.control_track),
    };
    let texture_options: Vec<(String, String)> = asset
        .editable
        .textures
        .iter()
        .enumerate()
        .map(|(index, tx)| {
            (
                index.to_string(),
                format!("{} ({}x{})", tx.name, tx.data.width, tx.data.height),
            )
        })
        .collect();
    let selected_label = selected
        .map(|tx| tx.name.clone())
        .unwrap_or_else(|| "No textures".to_string());
    let mesh_options = texture_mesh_options(asset, s.selected_texture);
    let mesh_selected = s.texture_mesh.min(mesh_options.len().saturating_sub(1));
    let mesh_label = mesh_options
        .get(mesh_selected)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| "None".to_string());
    let flags = selected.map(|tx| tx.flags).unwrap_or(0);
    let top = asset.editable.top_color;
    let bottom = asset.editable.bottom_color;
    let id = asset.id;

    let mut texture_col = col()
        .key("texture-controls")
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(select_trigger(
            t,
            "texture-select",
            "Texture",
            selected_label,
            s.open_select.as_deref() == Some("texture-select"),
            |st| {
                st.open_select = if st.open_select.as_deref() == Some("texture-select") {
                    None
                } else {
                    Some("texture-select".to_string())
                };
                st.bump_frame();
            },
        ));
    if s.open_select.as_deref() == Some("texture-select") {
        texture_col = texture_col.child(select_options(
            t,
            "texture-select",
            &texture_options,
            s.selected_texture,
            |st, index| {
                st.selected_texture = index;
                st.texture_mesh = 0;
                st.open_select = None;
                st.bump_frame();
            },
        ));
    }
    texture_col = texture_col
        .child(compact_field_row(s, "texture_name", "Name", "name.bmp", t))
        .child(slider_row(
            t,
            "texture-scale",
            "Texture scale",
            s.texture_scale,
            (0.1, 20.0),
            format!("{:.2}", s.texture_scale),
            |st, value| {
                st.texture_scale = value.clamp(0.1, 20.0);
            },
        ))
        .child(select_trigger(
            t,
            "texture-mesh-select",
            "Mesh",
            mesh_label,
            s.open_select.as_deref() == Some("texture-mesh-select"),
            |st| {
                st.open_select = if st.open_select.as_deref() == Some("texture-mesh-select") {
                    None
                } else {
                    Some("texture-mesh-select".to_string())
                };
                st.bump_frame();
            },
        ));
    if s.open_select.as_deref() == Some("texture-mesh-select") {
        texture_col = texture_col.child(select_options(
            t,
            "texture-mesh-select",
            &mesh_options,
            mesh_selected,
            |st, index| {
                st.texture_mesh = index;
                st.open_select = None;
                st.bump_frame();
            },
        ));
    }
    texture_col = texture_col.child(
        row()
            .key("texture-uv-options")
            .w_full()
            .flex_wrap()
            .gap(space::S2)
            .child(check_box(
                t,
                "texture-show-uv",
                "Show UV Map",
                s.texture_show_uv,
                |st| {
                    st.texture_show_uv = !st.texture_show_uv;
                    st.bump_frame();
                },
            ))
            .child(check_box(
                t,
                "texture-overlay-uv",
                "Overlay UV Map",
                asset.scene.show_wireframe_overlay,
                |st| st.toggle_scene_flag(DisplayFlag::WireframeOverlay),
            ))
            .child(check_box(
                t,
                "texture-antialias",
                "Anti-Alias Lines",
                s.texture_antialias,
                |st| {
                    st.texture_antialias = !st.texture_antialias;
                    st.bump_frame();
                },
            )),
    );

    let mut flags_col = col()
        .key("texture-flags-column")
        .w(106.0)
        .gap(2.0)
        .child(heading(t, "Flags"));
    for (key, label, bit) in [
        ("tex-flag-chrome", "Chrome", STUDIO_NF_CHROME),
        ("tex-flag-additive", "Additive", STUDIO_NF_ADDITIVE),
        ("tex-flag-masked", "Transparent", STUDIO_NF_MASKED),
        ("tex-flag-flatshade", "Flat Shade", STUDIO_NF_FLATSHADE),
        ("tex-flag-fullbright", "Fullbright", STUDIO_NF_FULLBRIGHT),
        ("tex-flag-mipmaps", "Mipmaps", STUDIO_NF_MIPMAPS),
    ] {
        flags_col = flags_col.child(check_box(t, key, label, (flags & bit) != 0, move |st| {
            st.toggle_texture_flag(bit)
        }));
    }

    let actions_col = col()
        .key("texture-actions-column")
        .w(116.0)
        .gap(4.0)
        .child(
            chip(t, "texture-import", "Import Texture...", false).on_press(
                |st: &mut ShellState, tx: &mut Tx| {
                    super::editing::import_texture_dialog(st, tx);
                },
            ),
        )
        .child(
            chip(t, "texture-export", "Export Texture...", false).on_press(
                |st: &mut ShellState, tx: &mut Tx| {
                    super::editing::export_texture_dialog(st, tx);
                },
            ),
        )
        .child(
            chip(t, "texture-export-uv", "Export UV Map...", false).on_press(
                |st: &mut ShellState, tx: &mut Tx| {
                    super::dialogs::export_uv_dialog(st, tx);
                },
            ),
        )
        .child(check_box(
            t,
            "texture-chromify",
            "Chromify Textures",
            asset.scene.chromify_textures,
            |st| {
                if let Some(asset) = st.app.active_asset_mut() {
                    asset.scene.chromify_textures = !asset.scene.chromify_textures;
                }
                st.bump_frame();
            },
        ));

    let colors_col = col()
        .key("texture-colors-column")
        .w(206.0)
        .gap(4.0)
        .child(slider_row(
            t,
            "top-color-slider",
            "Top color",
            top as f32,
            (0.0, 255.0),
            format!("{top}"),
            move |st, value| {
                let value = value.round().clamp(0.0, 255.0) as i32;
                if let Some(asset) = st.app.asset_mut(id) {
                    asset.editable.top_color = value;
                }
                st.app.mark_modified(id);
            },
        ))
        .child(compact_field_row(s, "top_color", "Top", "0", t))
        .child(slider_row(
            t,
            "bottom-color-slider",
            "Bottom color",
            bottom as f32,
            (0.0, 255.0),
            format!("{bottom}"),
            move |st, value| {
                let value = value.round().clamp(0.0, 255.0) as i32;
                if let Some(asset) = st.app.asset_mut(id) {
                    asset.editable.bottom_color = value;
                }
                st.app.mark_modified(id);
            },
        ))
        .child(compact_field_row(s, "bottom_color", "Bottom", "0", t));

    let texture_summary = selected
        .map(|tx| {
            format!(
                "Texture {}: {} | {}x{} | Flags 0x{:X} | Chromify: {} | Overlay: {} | Colormap {}..{}",
                s.selected_texture,
                tx.name,
                tx.data.width,
                tx.data.height,
                tx.flags,
                on_off(asset.scene.chromify_textures),
                on_off(asset.scene.show_wireframe_overlay),
                asset.editable.top_color,
                asset.editable.bottom_color
            )
        })
        .unwrap_or_else(|| "No texture selected".to_string());

    col()
        .key("textures-panel")
        .gap(space::S1)
        .child(
            row()
                .key("textures-layout")
                .w_full()
                .gap(space::S2)
                .items_start()
                .child(
                    col()
                        .key("texture-preview-column")
                        .w(196.0)
                        .gap(4.0)
                        .items_center()
                        .child(preview),
                )
                .child(texture_col)
                .child(flags_col)
                .child(actions_col)
                .child(colors_col),
        )
        .child(summary(t, "texture-summary", texture_summary))
}

fn model_data_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let ed = &asset.editable;
    let data_summary = format!(
        "Eye {} | Min {} | Max {} | CMin {} | CMax {} | Flags 0x{:08X}",
        vec3_text(ed.eye_position),
        vec3_text(ed.bounding_min),
        vec3_text(ed.bounding_max),
        vec3_text(ed.clipping_min),
        vec3_text(ed.clipping_max),
        ed.flags
    );
    col()
        .key("model-data-panel")
        .gap(2.0)
        .child(
            text(format!(
                "File: {} | Type: {} | Bones: {} | Sequences: {} | Body parts: {} | Textures: {}",
                asset.display_name(),
                asset.type_display_name(),
                ed.bones.len(),
                ed.sequences.len(),
                ed.bodyparts.len(),
                ed.textures.len()
            ))
            .font(type_::LABEL)
            .color(t.text_secondary),
        )
        .child(
            columns()
                .child(cell(compact_field_row(s, "eye", "Eye", "1, 2, 3", t)))
                .child(cell(compact_field_row(
                    s,
                    "bbox_min",
                    "BBox min",
                    "-8, -8, -8",
                    t,
                )))
                .child(cell(compact_field_row(
                    s, "bbox_max", "BBox max", "8, 8, 8", t,
                ))),
        )
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "cbox_min",
                    "CBox min",
                    "-8, -8, -8",
                    t,
                )))
                .child(cell(compact_field_row(
                    s, "cbox_max", "CBox max", "8, 8, 8", t,
                )))
                .child(cell(compact_field_row(s, "flags", "Flags", "0x0", t))),
        )
        .child(summary(t, "model-data-summary", data_summary))
}

fn bone_parent_label(
    bones: &[hlam_core::editable::StudioBone],
    parent: Option<hlam_core::ids::BoneId>,
) -> String {
    match parent {
        None => "None (root)".to_string(),
        Some(id) => {
            let index = id.index();
            match bones.get(index) {
                Some(bone) => format!("{} ({index})", bone.name),
                None => format!("Invalid ({index})"),
            }
        }
    }
}

fn bone_flags_decoded(flags: i32) -> String {
    let known = hlam_core::flags::STUDIO_HAS_NORMALS
        | hlam_core::flags::STUDIO_HAS_VERTICES
        | hlam_core::flags::STUDIO_HAS_BBOX
        | hlam_core::flags::STUDIO_HAS_CHROME;
    let mut names: Vec<String> = Vec::new();
    for (mask, name) in [
        (hlam_core::flags::STUDIO_HAS_NORMALS, "Normals"),
        (hlam_core::flags::STUDIO_HAS_VERTICES, "Vertices"),
        (hlam_core::flags::STUDIO_HAS_BBOX, "BBox"),
        (hlam_core::flags::STUDIO_HAS_CHROME, "Chrome"),
    ] {
        if flags & mask != 0 {
            names.push(name.to_string());
        }
    }
    let unknown = flags & !known;
    if unknown != 0 {
        names.push(format!("Other 0x{unknown:X}"));
    }
    if names.is_empty() {
        "None".to_string()
    } else {
        names.join(" | ")
    }
}

fn bone_axis_range(
    asset: &AssetDocument,
    axis: usize,
    use_scale: bool,
    original: f32,
) -> (f32, f32) {
    let bones = &asset.editable.bones;
    let originals = &asset.original_bones;
    if use_scale {
        let group_start = if axis < 3 { 0 } else { 3 };
        let fallback = bones
            .iter()
            .chain(originals.iter())
            .flat_map(|bone| bone.axes[group_start..group_start + 3].iter())
            .map(|axis_data| axis_data.scale.abs())
            .fold(0.0_f32, f32::max);
        let default_mag = if axis < 3 { 1.0 } else { 1.0e-4 };
        let mag = if original.abs() > 0.0 {
            original.abs()
        } else {
            fallback.max(default_mag)
        };
        (original - 2.0 * mag, original + 2.0 * mag)
    } else if axis < 3 {
        let bbox = asset
            .editable
            .bounding_min
            .abs()
            .max(asset.editable.bounding_max.abs())
            .to_array()
            .into_iter()
            .fold(0.0_f32, f32::max);
        let max_abs = bones
            .iter()
            .chain(originals.iter())
            .flat_map(|bone| bone.axes[0..3].iter())
            .map(|axis_data| axis_data.value.abs())
            .fold(bbox, f32::max);
        let bound = (max_abs * 1.25).max(1.0);
        (-bound, bound)
    } else {
        let max_abs = bones
            .iter()
            .chain(originals.iter())
            .flat_map(|bone| bone.axes[3..6].iter())
            .map(|axis_data| axis_data.value.abs())
            .fold(std::f32::consts::PI, f32::max);
        let bound = (max_abs * 1.25).max(std::f32::consts::PI);
        (-bound, bound)
    }
}

#[allow(clippy::too_many_arguments)]
fn bone_axis_row(
    s: &ShellState,
    t: &tok::Theme,
    asset: &AssetDocument,
    index: usize,
    field_key: &'static str,
    short_label: &str,
    axis: usize,
    use_scale: bool,
) -> El {
    let Some(edit) = s.fields.get(field_key) else {
        return col();
    };
    let Some(bone) = asset.editable.bones.get(index) else {
        return col();
    };
    let original = asset.original_bones.get(index).unwrap_or(bone);
    let value = if use_scale {
        bone.axes[axis].scale
    } else {
        bone.axes[axis].value
    };
    let original_value = if use_scale {
        original.axes[axis].scale
    } else {
        original.axes[axis].value
    };
    let label = super::editing::bone_axis_label(axis, use_scale);
    let (lo, hi) = bone_axis_range(asset, axis, use_scale, original_value);
    let span = (hi - lo).max(1.0e-12);
    let frac = ((value - lo) / span).clamp(0.0, 1.0);
    let is_original = (value - original_value).abs() <= original_value.abs().max(1.0) * 1.0e-7;
    let accent = tok::accent(0, false);
    let input = text_input(edit, type_::BODY)
        .key(format!("input-{field_key}"))
        .label(label.to_string())
        .placeholder("0", t.text_secondary)
        .single_line()
        .select_all_on_focus(true)
        .align_y(rune::Align::Center)
        .color(t.text)
        .w(62.0)
        .h(20.0)
        .px(4.0)
        .radius(radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .on_edit(move |st: &mut ShellState| st.fields.entry(field_key.to_string()).or_default())
        .on_submit(move |st: &mut ShellState, _: &mut Tx| st.apply_field(field_key));
    let id = asset.id;
    let slider = el()
        .key(format!("{field_key}-slider"))
        .role("slider")
        .label(label.to_string())
        .grow(1.0)
        .min_w(34.0)
        .h(16.0)
        .radius(8.0)
        .fill(t.control_track)
        .hit()
        .on_drag(move |st: &mut ShellState, d: &mut Drag, _: &mut Tx| {
            if d.w <= 0.0 {
                return;
            }
            let frac = (d.x / d.w).clamp(0.0, 1.0);
            let value = lo + frac * (hi - lo);
            st.drag_bone_axis(id, index, axis, use_scale, value, d.phase);
        })
        .child(
            el().key(format!("{field_key}-slider-fill"))
                .h_full()
                .w_frac(frac)
                .radius(8.0)
                .fill(accent),
        );
    let reset = el()
        .key(format!("{field_key}-reset"))
        .role("button")
        .label(format!("Reset {label} to original"))
        .disabled(is_original)
        .focusable(!is_original)
        .h(20.0)
        .px(4.0)
        .center()
        .radius(radius::SM)
        .fill(t.control_track)
        .hover(t.hover)
        .on_press(move |st: &mut ShellState, _: &mut Tx| {
            st.reset_bone_axis(axis, use_scale);
        })
        .child(text("Reset").font(type_::LABEL).color(if is_original {
            t.text_secondary
        } else {
            t.text
        }));
    let mut controls = row()
        .key(format!("bone-axis-{field_key}"))
        .w_full()
        .gap(4.0)
        .center_y()
        .child(
            text(short_label.to_string())
                .key(format!("bone-axis-label-{field_key}"))
                .w(68.0)
                .shrink()
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(input)
        .child(slider)
        .child(reset);
    if let Some(controller) = bone.axes[axis]
        .controller
        .map(|controller| controller.index())
    {
        controls = controls.child(
            text(format!("c{controller}"))
                .key(format!("bone-axis-controller-{field_key}"))
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    let mut column = col()
        .key(format!("bone-axis-cell-{field_key}"))
        .w_full()
        .gap(1.0)
        .child(controls);
    if let Some(error) = s.field_errors.get(field_key) {
        column = column.child(
            text(error.clone())
                .key(format!("error-{field_key}"))
                .font(type_::LABEL)
                .color(Color::srgb_u8(237, 92, 92)),
        );
    }
    column
}

fn bone_axis_pair(left: El, right: Option<El>) -> El {
    row()
        .w_full()
        .gap(8.0)
        .items_start()
        .child(cell(left))
        .child(cell(right.unwrap_or_else(col)))
}

fn transform_header(s: &ShellState, t: &tok::Theme) -> El {
    row()
        .key("bone-transform-header")
        .w_full()
        .gap(space::S1)
        .center_y()
        .child(
            text("Transform")
                .font(type_::SECTION)
                .color(t.text_secondary),
        )
        .child(
            chip(
                t,
                "bone-pos-scale-toggle",
                format!(
                    "Position Scale: {}",
                    if s.show_bone_scale { "Shown" } else { "Hidden" }
                ),
                s.show_bone_scale,
            )
            .on_press(|st: &mut ShellState| {
                st.show_bone_scale = !st.show_bone_scale;
                st.bump_frame();
            }),
        )
}

fn transform_grid(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let index = s.selected_bone;
    let mut grid = col().key("bone-transform-grid").w_full().gap(3.0);
    for (left_key, left_label, left_axis, right_key, right_label, right_axis) in [
        ("bone_pos_x", "Pos X", 0usize, "bone_rot_x", "Rot X", 3usize),
        ("bone_pos_y", "Pos Y", 1, "bone_rot_y", "Rot Y", 4),
        ("bone_pos_z", "Pos Z", 2, "bone_rot_z", "Rot Z", 5),
    ] {
        grid = grid.child(bone_axis_pair(
            bone_axis_row(s, t, asset, index, left_key, left_label, left_axis, false),
            Some(bone_axis_row(
                s,
                t,
                asset,
                index,
                right_key,
                right_label,
                right_axis,
                false,
            )),
        ));
    }
    grid = grid.child(bone_axis_pair(
        bone_axis_row(
            s,
            t,
            asset,
            index,
            "bone_rot_scale_x",
            "Rot Scale X",
            3,
            true,
        ),
        Some(bone_axis_row(
            s,
            t,
            asset,
            index,
            "bone_rot_scale_y",
            "Rot Scale Y",
            4,
            true,
        )),
    ));
    if s.show_bone_scale {
        grid = grid
            .child(bone_axis_pair(
                bone_axis_row(
                    s,
                    t,
                    asset,
                    index,
                    "bone_rot_scale_z",
                    "Rot Scale Z",
                    5,
                    true,
                ),
                Some(bone_axis_row(
                    s,
                    t,
                    asset,
                    index,
                    "bone_pos_scale_x",
                    "Pos Scale X",
                    0,
                    true,
                )),
            ))
            .child(bone_axis_pair(
                bone_axis_row(
                    s,
                    t,
                    asset,
                    index,
                    "bone_pos_scale_y",
                    "Pos Scale Y",
                    1,
                    true,
                ),
                Some(bone_axis_row(
                    s,
                    t,
                    asset,
                    index,
                    "bone_pos_scale_z",
                    "Pos Scale Z",
                    2,
                    true,
                )),
            ));
    } else {
        grid = grid.child(bone_axis_pair(
            bone_axis_row(
                s,
                t,
                asset,
                index,
                "bone_rot_scale_z",
                "Rot Scale Z",
                5,
                true,
            ),
            None,
        ));
    }
    grid
}

fn bones_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    if s.flow_mode {
        return bones_panel_flow(s, asset, t);
    }
    let bones = &asset.editable.bones;
    let options: Vec<(String, String)> = bones
        .iter()
        .enumerate()
        .map(|(index, bone)| {
            (
                index.to_string(),
                format!(
                    "{index}: {}  [parent: {}]",
                    bone.name,
                    bone_parent_label(bones, bone.parent)
                ),
            )
        })
        .collect();
    let selected = bones.get(s.selected_bone);
    let value = selected
        .map(|bone| {
            format!(
                "{}: {}  [parent: {}]",
                s.selected_bone,
                bone.name,
                bone_parent_label(bones, bone.parent)
            )
        })
        .unwrap_or_else(|| "None".to_string());
    let bone_summary = selected
        .map(|bone| {
            format!(
                "Bone {}: {} | Parent: {} | Flags 0x{:X} ({})",
                s.selected_bone,
                bone.name,
                bone_parent_label(bones, bone.parent),
                bone.flags,
                bone_flags_decoded(bone.flags)
            )
        })
        .unwrap_or_else(|| "No bone selected".to_string());
    let parent_options: Vec<(String, String)> =
        std::iter::once(("-1".to_string(), "None (root)".to_string()))
            .chain(
                bones
                    .iter()
                    .enumerate()
                    .map(|(index, bone)| (index.to_string(), format!("{} ({index})", bone.name))),
            )
            .collect();
    let selected_parent = selected
        .and_then(|bone| bone.parent)
        .map(|parent| parent.index() + 1)
        .unwrap_or(0)
        .min(parent_options.len().saturating_sub(1));
    let parent_value = selected
        .map(|bone| bone_parent_label(bones, bone.parent))
        .unwrap_or_else(|| "None (root)".to_string());
    let mut panel = col()
        .key("bones-panel")
        .gap(2.0)
        .child(
            columns()
                .child(cell(select_control(
                    t,
                    "bone-select",
                    "Bone",
                    value,
                    SelectList {
                        options: &options,
                        selected: s.selected_bone.min(options.len().saturating_sub(1)),
                        open: s.open_select.as_deref() == Some("bone-select"),
                    },
                    |st, index| st.select_bone(index),
                )))
                .child(cell(select_control(
                    t,
                    "bone-parent-select",
                    "Parent",
                    parent_value,
                    SelectList {
                        options: &parent_options,
                        selected: selected_parent,
                        open: s.open_select.as_deref() == Some("bone-parent-select"),
                    },
                    |st, choice| {
                        let parent = if choice == 0 { None } else { Some(choice - 1) };
                        st.apply_bone_parent_choice(parent);
                    },
                ))),
        )
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "bone_name",
                    "Name",
                    "bone name",
                    t,
                )))
                .child(cell(compact_field_row(s, "bone_flags", "Flags", "0x0", t))),
        );
    if selected.is_some() {
        panel = panel
            .child(transform_header(s, t))
            .child(transform_grid(s, asset, t));
    }
    panel.child(summary(t, "bone-summary", bone_summary))
}

fn bones_panel_flow(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let bones = &asset.editable.bones;
    let mut list = row().key("bone-list").w_full().gap(space::S1).flex_wrap();
    for (index, bone) in bones.iter().enumerate() {
        let selected = s.selected_bone == index;
        list = list.child(
            chip(
                t,
                format!("bone-select-{index}"),
                format!(
                    "{index}: {}  [parent: {}]",
                    bone.name,
                    bone_parent_label(bones, bone.parent)
                ),
                selected,
            )
            .on_press(move |st: &mut ShellState| {
                st.select_bone(index);
            }),
        );
    }
    let selected = bones.get(s.selected_bone);
    let bone_summary = selected
        .map(|bone| {
            format!(
                "Bone {}: {} | Parent: {} | Flags 0x{:X} ({})",
                s.selected_bone,
                bone.name,
                bone_parent_label(bones, bone.parent),
                bone.flags,
                bone_flags_decoded(bone.flags)
            )
        })
        .unwrap_or_else(|| "No bone selected".to_string());
    let mut panel = col()
        .key("bones-panel")
        .gap(space::S1)
        .child(list)
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "bone_name",
                    "Name",
                    "bone name",
                    t,
                )))
                .child(cell(compact_field_row(s, "bone_flags", "Flags", "0x0", t))),
        )
        .child(compact_field_row(
            s,
            "bone_parent",
            "Parent (name or -1)",
            "-1",
            t,
        ));
    if selected.is_some() {
        panel = panel
            .child(transform_header(s, t))
            .child(transform_grid(s, asset, t));
    }
    panel.child(summary(t, "bone-summary", bone_summary))
}

fn bone_controllers_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    if s.flow_mode {
        return bone_controllers_panel_flow(s, asset, t);
    }
    let options: Vec<(String, String)> = asset
        .editable
        .bone_controllers
        .iter()
        .enumerate()
        .map(|(index, controller)| {
            (
                index.to_string(),
                format!(
                    "{index}: type {} bone {} range [{:.1}, {:.1}] rest {} index {}",
                    controller.type_,
                    controller.index,
                    controller.start,
                    controller.end,
                    controller.rest,
                    controller.index
                ),
            )
        })
        .collect();
    let selected = asset.editable.bone_controllers.get(s.selected_controller);
    let value = selected
        .map(|controller| {
            format!(
                "{}: type {} bone {}",
                s.selected_controller, controller.type_, controller.index
            )
        })
        .unwrap_or_else(|| "None".to_string());
    let summary_text = selected
        .map(|c| {
            format!(
                "Controller {}: start {:.2} | end {:.2} | rest {} | index {} | type {}",
                s.selected_controller, c.start, c.end, c.rest, c.index, c.type_
            )
        })
        .unwrap_or_else(|| "No controller selected".to_string());
    col()
        .key("bone-controllers-panel")
        .gap(2.0)
        .child(select_control(
            t,
            "controller-select",
            "Controller",
            value,
            SelectList {
                options: &options,
                selected: s.selected_controller.min(options.len().saturating_sub(1)),
                open: s.open_select.as_deref() == Some("controller-select"),
            },
            |st, index| {
                st.selected_controller = index;
            },
        ))
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "controller_start",
                    "Start",
                    "0",
                    t,
                )))
                .child(cell(compact_field_row(s, "controller_end", "End", "1", t)))
                .child(cell(compact_field_row(
                    s,
                    "controller_rest",
                    "Rest",
                    "0",
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "controller_index",
                    "Index",
                    "0",
                    t,
                ))),
        )
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "controller_bone",
                    "Bone",
                    "0",
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "controller_axis",
                    "Axis",
                    "0",
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "controller_value",
                    "Preview",
                    "0",
                    t,
                ))),
        )
        .child(summary(
            t,
            "controller-summary",
            format!("{} | Preview value {:.2}", summary_text, s.controller_value),
        ))
}

fn bone_controllers_panel_flow(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let mut list = col().key("bone-controller-list").gap(space::S1);
    for (index, controller) in asset.editable.bone_controllers.iter().enumerate() {
        let selected = s.selected_controller == index;
        list = list.child(
            chip(
                t,
                format!("controller-select-{index}"),
                format!(
                    "{index}: type {} bone {} range [{:.1}, {:.1}] rest {} index {}",
                    controller.type_,
                    controller.index,
                    controller.start,
                    controller.end,
                    controller.rest,
                    controller.index
                ),
                selected,
            )
            .on_press(move |st: &mut ShellState| {
                st.selected_controller = index;
            }),
        );
    }
    let selected = asset.editable.bone_controllers.get(s.selected_controller);
    let summary_text = selected
        .map(|c| {
            format!(
                "Controller {}: start {:.2} | end {:.2} | rest {} | index {} | type {}",
                s.selected_controller, c.start, c.end, c.rest, c.index, c.type_
            )
        })
        .unwrap_or_else(|| "No controller selected".to_string());
    col()
        .key("bone-controllers-panel")
        .gap(space::S1)
        .child(heading(t, "Bone Controllers"))
        .child(list)
        .child(field_row(s, "controller_start", "Start", "0", t))
        .child(field_row(s, "controller_end", "End", "1", t))
        .child(field_row(s, "controller_rest", "Rest", "0", t))
        .child(field_row(s, "controller_index", "Index", "0", t))
        .child(field_row(
            s,
            "controller_bone",
            "Bone index (-1 none)",
            "0",
            t,
        ))
        .child(field_row(s, "controller_axis", "Bone axis (0-5)", "0", t))
        .child(field_row(s, "controller_value", "Preview value", "0", t))
        .child(summary(
            t,
            "controller-summary",
            format!("{} | Preview value {:.2}", summary_text, s.controller_value),
        ))
}

fn pose_parameters_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    if s.flow_mode {
        return pose_parameters_panel_flow(s, asset, t);
    }
    let options: Vec<(String, String)> = asset
        .editable
        .pose_parameters
        .iter()
        .enumerate()
        .map(|(index, param)| {
            (
                index.to_string(),
                format!(
                    "{index}: {} = {:.2} [{:.2}, {:.2}]",
                    param.name, param.value, param.start, param.end
                ),
            )
        })
        .collect();
    let selected = asset.editable.pose_parameters.get(s.selected_pose);
    let value = selected
        .map(|param| format!("{}: {} = {:.2}", s.selected_pose, param.name, param.value))
        .unwrap_or_else(|| "None".to_string());
    let summary_text = selected
        .map(|p| format!("Pose {}: {} = {:.2}", s.selected_pose, p.name, p.value))
        .unwrap_or_else(|| "No pose parameters".to_string());
    col()
        .key("pose-params-panel")
        .gap(2.0)
        .child(select_control(
            t,
            "pose-select",
            "Pose",
            value,
            SelectList {
                options: &options,
                selected: s.selected_pose.min(options.len().saturating_sub(1)),
                open: s.open_select.as_deref() == Some("pose-select"),
            },
            |st, index| {
                st.selected_pose = index;
            },
        ))
        .child(compact_field_row(s, "pose_value", "Pose value", "0.5", t))
        .child(summary(t, "pose-summary", summary_text))
}

fn pose_parameters_panel_flow(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let mut list = col().key("pose-param-list").gap(space::S1);
    for (index, param) in asset.editable.pose_parameters.iter().enumerate() {
        let selected = s.selected_pose == index;
        list = list.child(
            chip(
                t,
                format!("pose-select-{index}"),
                format!(
                    "{index}: {} = {:.2} [{:.2}, {:.2}]",
                    param.name, param.value, param.start, param.end
                ),
                selected,
            )
            .on_press(move |st: &mut ShellState| {
                st.selected_pose = index;
            }),
        );
    }
    let summary_text = asset
        .editable
        .pose_parameters
        .get(s.selected_pose)
        .map(|p| format!("Pose {}: {} = {:.2}", s.selected_pose, p.name, p.value))
        .unwrap_or_else(|| "No pose parameters".to_string());
    col()
        .key("pose-params-panel")
        .gap(space::S1)
        .child(heading(t, "Pose Parameters"))
        .child(list)
        .child(field_row(s, "pose_value", "Pose value", "0.5", t))
        .child(summary(t, "pose-summary", summary_text))
}

fn attachments_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    if s.flow_mode {
        return attachments_panel_flow(s, asset, t);
    }
    let options: Vec<(String, String)> = asset
        .editable
        .attachments
        .iter()
        .enumerate()
        .map(|(index, attach)| {
            (
                index.to_string(),
                format!("{index}: {} (bone {})", attach.name, attach.bone.index()),
            )
        })
        .collect();
    let selected = asset.editable.attachments.get(s.selected_attachment);
    let value = selected
        .map(|attach| {
            format!(
                "{}: {} (bone {})",
                s.selected_attachment,
                attach.name,
                attach.bone.index()
            )
        })
        .unwrap_or_else(|| "None".to_string());
    let summary_text = selected
        .map(|a| {
            format!(
                "Attachment {}: {} | bone {} | origin {}",
                s.selected_attachment,
                a.name,
                a.bone.index(),
                vec3_text(a.origin)
            )
        })
        .unwrap_or_else(|| "No attachment selected".to_string());
    col()
        .key("attachments-panel")
        .gap(2.0)
        .child(select_control(
            t,
            "attachment-select",
            "Attachment",
            value,
            SelectList {
                options: &options,
                selected: s.selected_attachment.min(options.len().saturating_sub(1)),
                open: s.open_select.as_deref() == Some("attachment-select"),
            },
            |st, index| {
                st.selected_attachment = index;
            },
        ))
        .child(
            columns()
                .child(cell(compact_field_row(s, "attach_name", "Name", "name", t)))
                .child(cell(compact_field_row(s, "attach_bone", "Bone", "0", t)))
                .child(cell(compact_field_row(
                    s,
                    "attach_origin",
                    "Origin",
                    "0, 0, 0",
                    t,
                ))),
        )
        .child(
            row()
                .key("attachment-actions")
                .flex_wrap()
                .gap(space::S1)
                .child(
                    chip(t, "attachment-add", "Add Attachment", false)
                        .on_press(|st: &mut ShellState| st.add_attachment()),
                )
                .child(
                    chip(t, "attachment-remove", "Remove Attachment", false)
                        .on_press(|st: &mut ShellState| st.remove_selected_attachment()),
                ),
        )
        .child(summary(t, "attachment-summary", summary_text))
}

fn attachments_panel_flow(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let mut list = col().key("attachment-list").gap(space::S1);
    for (index, attach) in asset.editable.attachments.iter().enumerate() {
        list = list.child(
            chip(
                t,
                format!("attachment-select-{index}"),
                format!("{index}: {} (bone {})", attach.name, attach.bone.index()),
                s.selected_attachment == index,
            )
            .on_press(move |st: &mut ShellState| {
                st.selected_attachment = index;
            }),
        );
    }
    let selected = asset.editable.attachments.get(s.selected_attachment);
    let summary_text = selected
        .map(|a| {
            format!(
                "Attachment {}: {} | bone {} | origin {}",
                s.selected_attachment,
                a.name,
                a.bone.index(),
                vec3_text(a.origin)
            )
        })
        .unwrap_or_else(|| "No attachment selected".to_string());
    col()
        .key("attachments-panel")
        .gap(space::S1)
        .child(heading(t, "Attachments"))
        .child(list)
        .child(field_row(s, "attach_name", "Attachment name", "name", t))
        .child(field_row(s, "attach_bone", "Bone index", "0", t))
        .child(field_row(
            s,
            "attach_origin",
            "Origin (x, y, z)",
            "0, 0, 0",
            t,
        ))
        .child(
            row()
                .key("attachment-actions")
                .flex_wrap()
                .gap(space::S1)
                .child(
                    chip(t, "attachment-add", "Add Attachment", false)
                        .on_press(|st: &mut ShellState| st.add_attachment()),
                )
                .child(
                    chip(t, "attachment-remove", "Remove Attachment", false)
                        .on_press(|st: &mut ShellState| st.remove_selected_attachment()),
                ),
        )
        .child(summary(t, "attachment-summary", summary_text))
}

fn hitboxes_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    if s.flow_mode {
        return hitboxes_panel_flow(s, asset, t);
    }
    let options: Vec<(String, String)> = asset
        .editable
        .hitboxes
        .iter()
        .enumerate()
        .map(|(index, hitbox)| {
            (
                index.to_string(),
                format!(
                    "{index}: bone {} group {}",
                    hitbox.bone.index(),
                    hitbox.group
                ),
            )
        })
        .collect();
    let selected = asset.editable.hitboxes.get(s.selected_hitbox);
    let value = selected
        .map(|hitbox| {
            format!(
                "{}: bone {} group {}",
                s.selected_hitbox,
                hitbox.bone.index(),
                hitbox.group
            )
        })
        .unwrap_or_else(|| "None".to_string());
    let summary_text = selected
        .map(|h| {
            format!(
                "Hitbox {}: bone {} | group {} | min {} | max {}",
                s.selected_hitbox,
                h.bone.index(),
                h.group,
                vec3_text(h.min),
                vec3_text(h.max)
            )
        })
        .unwrap_or_else(|| "No hitbox selected".to_string());
    col()
        .key("hitboxes-panel")
        .gap(2.0)
        .child(select_control(
            t,
            "hitbox-select",
            "Hitbox",
            value,
            SelectList {
                options: &options,
                selected: s.selected_hitbox.min(options.len().saturating_sub(1)),
                open: s.open_select.as_deref() == Some("hitbox-select"),
            },
            |st, index| {
                st.selected_hitbox = index;
            },
        ))
        .child(
            columns()
                .child(cell(compact_field_row(s, "hitbox_bone", "Bone", "0", t)))
                .child(cell(compact_field_row(s, "hitbox_group", "Group", "0", t)))
                .child(cell(compact_field_row(
                    s,
                    "hitbox_min",
                    "Min",
                    "-1, -1, -1",
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "hitbox_max",
                    "Max",
                    "1, 1, 1",
                    t,
                ))),
        )
        .child(
            row()
                .key("hitbox-actions")
                .flex_wrap()
                .gap(space::S1)
                .child(
                    chip(t, "hitbox-add", "Add Hitbox", false)
                        .on_press(|st: &mut ShellState| st.add_hitbox()),
                )
                .child(
                    chip(t, "hitbox-remove", "Remove Hitbox", false)
                        .on_press(|st: &mut ShellState| st.remove_selected_hitbox()),
                ),
        )
        .child(summary(t, "hitbox-summary", summary_text))
}

fn hitboxes_panel_flow(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let mut list = col().key("hitbox-list").gap(space::S1);
    for (index, hitbox) in asset.editable.hitboxes.iter().enumerate() {
        list = list.child(
            chip(
                t,
                format!("hitbox-select-{index}"),
                format!(
                    "{index}: bone {} group {}",
                    hitbox.bone.index(),
                    hitbox.group
                ),
                s.selected_hitbox == index,
            )
            .on_press(move |st: &mut ShellState| {
                st.selected_hitbox = index;
            }),
        );
    }
    let selected = asset.editable.hitboxes.get(s.selected_hitbox);
    let summary_text = selected
        .map(|h| {
            format!(
                "Hitbox {}: bone {} | group {} | min {} | max {}",
                s.selected_hitbox,
                h.bone.index(),
                h.group,
                vec3_text(h.min),
                vec3_text(h.max)
            )
        })
        .unwrap_or_else(|| "No hitbox selected".to_string());
    col()
        .key("hitboxes-panel")
        .gap(space::S1)
        .child(heading(t, "Hitboxes"))
        .child(list)
        .child(field_row(s, "hitbox_bone", "Bone index", "0", t))
        .child(field_row(s, "hitbox_group", "Group", "0", t))
        .child(field_row(s, "hitbox_min", "Min (x, y, z)", "-1, -1, -1", t))
        .child(field_row(s, "hitbox_max", "Max (x, y, z)", "1, 1, 1", t))
        .child(
            row()
                .key("hitbox-actions")
                .flex_wrap()
                .gap(space::S1)
                .child(
                    chip(t, "hitbox-add", "Add Hitbox", false)
                        .on_press(|st: &mut ShellState| st.add_hitbox()),
                )
                .child(
                    chip(t, "hitbox-remove", "Remove Hitbox", false)
                        .on_press(|st: &mut ShellState| st.remove_selected_hitbox()),
                ),
        )
        .child(summary(t, "hitbox-summary", summary_text))
}

fn transformation_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let root_axes = asset
        .editable
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .map(|b| {
            vec3_text(hlam_render::glam::Vec3::new(
                b.axes[0].value,
                b.axes[1].value,
                b.axes[2].value,
            ))
        })
        .unwrap_or_else(|| "0.00, 0.00, 0.00".to_string());
    col()
        .key("transformation-panel")
        .gap(2.0)
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "transform_origin",
                    "Origin",
                    "0, 0, 0",
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "transform_angles",
                    "Angles",
                    "0, 0, 0",
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "transform_scale",
                    "Scale",
                    "1, 1, 1",
                    t,
                ))),
        )
        .child(summary(
            t,
            "transform-summary",
            format!(
                "Root position {} | Angles {} | Scale {} | Origin offset {}",
                root_axes,
                vec3_text(asset.entity.angles),
                vec3_text(asset.entity.scale),
                vec3_text(asset.entity.origin)
            ),
        ))
}

fn model_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let _ = s;
    let ed = &asset.editable;
    col()
        .key("model-panel")
        .gap(2.0)
        .child(
            columns()
                .child(cell(info_row(t, "Name", asset.display_name())))
                .child(cell(info_row(t, "Type", asset.type_display_name()))),
        )
        .child(
            columns()
                .child(cell(info_row(t, "Flags", format!("0x{:08X}", ed.flags))))
                .child(cell(info_row(t, "Header version", "10"))),
        )
        .child(
            columns()
                .child(cell(info_row(
                    t,
                    "Texture files",
                    if ed.has_external_texture_file {
                        "Yes"
                    } else {
                        "No"
                    },
                )))
                .child(cell(info_row(
                    t,
                    "Bone info",
                    format!("{}", ed.extended_data.bone_info.len()),
                ))),
        )
        .child(
            columns()
                .child(cell(info_row(t, "Origin", vec3_text(asset.entity.origin))))
                .child(cell(info_row(t, "Bones", format!("{}", ed.bones.len())))),
        )
        .child(
            row()
                .key("model-actions")
                .gap(space::S1)
                .flex_wrap()
                .child(
                    chip(t, "model-center-origin", "Center on World Origin", false).on_press(
                        |st: &mut ShellState| {
                            if let Some(asset) = st.app.active_asset_mut() {
                                asset.entity.origin = hlam_render::glam::Vec3::ZERO;
                            }
                            st.bump_frame();
                        },
                    ),
                )
                .child(
                    chip(t, "model-align-ground", "Align on Ground", false).on_press(
                        |st: &mut ShellState| {
                            if let Some(asset) = st.app.active_asset_mut() {
                                let idle = asset
                                    .editable
                                    .sequences
                                    .iter()
                                    .find(|seq| seq.label == "idle")
                                    .or_else(|| asset.editable.sequences.first());
                                let z = idle.map(|seq| -seq.bb_min.z).unwrap_or(0.0);
                                asset.entity.origin.z = z;
                            }
                            st.bump_frame();
                        },
                    ),
                ),
        )
        .child(summary(
            t,
            "model-summary",
            format!(
                "Model {} | Type {} | Flags 0x{:08X}",
                asset.display_name(),
                asset.type_display_name(),
                ed.flags
            ),
        ))
}

fn ground_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let scene = &asset.scene;
    col()
        .key("ground-panel")
        .gap(2.0)
        .child(
            row()
                .key("ground-toggles")
                .gap(space::S1)
                .flex_wrap()
                .child(
                    chip(
                        t,
                        "ground-toggle",
                        format!("Show Ground: {}", on_off(scene.show_ground)),
                        scene.show_ground,
                    )
                    .on_press(|st: &mut ShellState| st.toggle_scene_flag(DisplayFlag::Ground)),
                )
                .child(
                    chip(
                        t,
                        "ground-shadow-toggle",
                        format!("Show Shadow: {}", on_off(scene.show_shadow)),
                        scene.show_shadow,
                    )
                    .on_press(|st: &mut ShellState| st.toggle_scene_flag(DisplayFlag::Shadow)),
                ),
        )
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "ground_origin",
                    "Origin",
                    "0, 0, 0",
                    t,
                )))
                .child(cell(compact_field_row(
                    s,
                    "ground_length",
                    "Length",
                    "100",
                    t,
                ))),
        )
        .child(
            columns()
                .child(cell(compact_field_row(
                    s,
                    "ground_alpha",
                    "Alpha",
                    "0.70",
                    t,
                )))
                .child(cell(compact_color_field_row(
                    s,
                    "ground_color",
                    "Color",
                    "216, 216, 175",
                    "ground-color-picker",
                    "Pick ground color",
                    scene.ground_color,
                    super::color_picker::open_ground_color_picker,
                    t,
                ))),
        )
        .child(summary(
            t,
            "ground-summary",
            format!(
                "Ground: {} | Shadow: {} | Length: {:.1} | Alpha: {:.2} | Color: {}, {}, {}",
                on_off(scene.show_ground),
                on_off(scene.show_shadow),
                scene.ground_length,
                scene.ground_alpha,
                scene.ground_color[0],
                scene.ground_color[1],
                scene.ground_color[2]
            ),
        ))
}

fn background_panel(s: &ShellState, asset: &AssetDocument, t: &tok::Theme) -> El {
    let scene = &asset.scene;
    let bg = scene.background_color;
    let background = &asset.background;
    let image_name = if background.path.trim().is_empty() {
        "(none)".to_string()
    } else {
        std::path::Path::new(&background.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| background.path.clone())
    };
    let show = background.show_background;
    let fit = background.fit;
    let mut panel = col()
        .key("background-panel")
        .gap(2.0)
        .child(
            row()
                .key("background-top-row")
                .gap(space::S2)
                .items_center()
                .flex_wrap()
                .child(
                    row()
                        .key("background-swatch-row")
                        .gap(space::S1)
                        .center_y()
                        .child(super::color_picker::color_swatch_button(
                            "background-swatch",
                            "Pick background color",
                            super::color_picker::rgb_u8([bg[0], bg[1], bg[2]]),
                            36.0,
                            24.0,
                            super::color_picker::open_background_color_picker,
                        ))
                        .child(
                            text(format!("{:.2}, {:.2}, {:.2}", bg[0], bg[1], bg[2])).color(t.text),
                        ),
                )
                .child(
                    chip(
                        t,
                        "background-transparent",
                        format!(
                            "Transparent Background: {}",
                            on_off(scene.transparent_background)
                        ),
                        scene.transparent_background,
                    )
                    .on_press(|st: &mut ShellState| {
                        if let Some(asset) = st.app.active_asset_mut() {
                            asset.scene.transparent_background =
                                !asset.scene.transparent_background;
                        }
                        st.bump_frame();
                    }),
                ),
        )
        .child(compact_field_row(
            s,
            "background_color",
            "Color",
            "0.25, 0.5, 0.5",
            t,
        ))
        .child(
            row()
                .key("background-image-row")
                .gap(space::S1)
                .flex_wrap()
                .child(
                    chip(t, "background-image-browse", "Browse...", false).on_press(
                        |_: &mut ShellState, tx: &mut Tx| {
                            super::browse_background_image_dialog(tx);
                        },
                    ),
                )
                .child(
                    chip(t, "background-image-clear", "Clear", false)
                        .on_press(|st: &mut ShellState| st.clear_background_image()),
                )
                .child(
                    chip(
                        t,
                        "background-show",
                        format!("Show Background: {}", on_off(show)),
                        show,
                    )
                    .on_press(|st: &mut ShellState| st.toggle_background_show()),
                ),
        )
        .child(compact_field_row(
            s,
            "background_image_path",
            "Image",
            "path/to/image.png",
            t,
        ))
        .child(
            row()
                .key("background-fit-row")
                .gap(space::S1)
                .flex_wrap()
                .child(
                    chip(
                        t,
                        "background-fit-stretch",
                        "Stretch",
                        fit == BackgroundFit::Stretch,
                    )
                    .on_press(|st: &mut ShellState| {
                        st.set_background_fit(BackgroundFit::Stretch);
                    }),
                )
                .child(
                    chip(
                        t,
                        "background-fit-contain",
                        "Keep Aspect",
                        fit == BackgroundFit::Contain,
                    )
                    .on_press(|st: &mut ShellState| {
                        st.set_background_fit(BackgroundFit::Contain);
                    }),
                ),
        );
    if let Some(error) = &background.error {
        panel = panel.child(
            text(error.clone())
                .key("background-image-error")
                .font(type_::LABEL)
                .color(Color::srgb_u8(237, 92, 92)),
        );
    }
    panel.child(summary(
        t,
        "background-summary",
        format!(
            "Background: {:.2}, {:.2}, {:.2} | Transparent: {} | Image: {} | Show: {} | Fit: {}",
            bg[0],
            bg[1],
            bg[2],
            on_off(scene.transparent_background),
            image_name,
            on_off(show),
            fit.name()
        ),
    ))
}

fn file_key(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn file_browser_panel(s: &ShellState, t: &tok::Theme) -> El {
    let dir = s.file_browser_dir.clone();
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(&dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                dirs.push((name, path));
            } else if path.is_file() {
                files.push((name, path));
            }
        }
    }
    dirs.sort_by_key(|a| a.0.to_ascii_lowercase());
    files.sort_by_key(|a| a.0.to_ascii_lowercase());
    let mut list = col().key("file-browser-list").gap(2.0);
    if let Some(parent) = dir.parent() {
        let parent = parent.to_path_buf();
        list = list.child(
            chip(t, "fb-up", "..", false).on_press(move |st: &mut ShellState| {
                st.file_browser_dir = parent.clone();
            }),
        );
    }
    for (name, path) in dirs {
        let key = format!("fb-dir-{}", file_key(&name));
        let target = path.clone();
        list = list.child(chip(t, key, format!("{name}/"), false).on_press(
            move |st: &mut ShellState| {
                st.file_browser_dir = target.clone();
            },
        ));
    }
    for (name, path) in files {
        let key = format!("fb-entry-{}", file_key(&name));
        let target = path.clone();
        let is_model = matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("mdl" | "dol" | "qc")
        );
        list = list.child(
            chip(t, key, name, is_model).on_press(move |st: &mut ShellState| {
                if target.is_dir() {
                    st.file_browser_dir = target.clone();
                } else {
                    st.open_path(target.clone());
                }
            }),
        );
    }
    let mut roots = row().key("file-browser-roots").flex_wrap().gap(space::S1);
    for (index, config) in s
        .app
        .game_configurations
        .configurations()
        .iter()
        .enumerate()
    {
        let root = if !config.mod_directory.is_empty() {
            &config.mod_directory
        } else {
            &config.base_game_directory
        };
        if root.is_empty() {
            continue;
        }
        let path = PathBuf::from(root);
        roots = roots.child(
            chip(
                t,
                format!("fb-gc-{index}"),
                format!("{}: {}", config.name, root),
                false,
            )
            .on_press(move |st: &mut ShellState| {
                st.file_browser_dir = path.clone();
            }),
        );
    }
    let log_display = s
        .log_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(not initialized)".to_string());
    col()
        .key("file-browser-panel")
        .gap(space::S1)
        .child(heading(t, "File Browser"))
        .child(field_row_with_label_width(
            s,
            "file_browser_path",
            "Directory",
            "path/to/models",
            104.0,
            t,
        ))
        .child(
            chip(t, "fb-refresh", "Refresh", false).on_press(|st: &mut ShellState| {
                st.bump_frame();
            }),
        )
        .child(roots)
        .child(
            col()
                .key("file-browser-scroll")
                .max_h(260.0)
                .scroll(ScrollSpec::default())
                .child(list),
        )
        .child(summary(
            t,
            "file-browser-summary",
            format!("Dir: {} | Log: {}", dir.display(), log_display),
        ))
}

fn messages_panel(s: &ShellState, t: &tok::Theme) -> El {
    let mut list = col().key("messages-list").gap(space::S1);
    let start = s.app.messages().len().saturating_sub(40);
    if s.app.messages().is_empty() {
        list = list.child(text("No messages").color(t.text_secondary));
    }
    for (index, msg) in s.app.messages().iter().enumerate().skip(start) {
        let color = match msg.level {
            hlam_app::LogLevel::Info => t.text,
            hlam_app::LogLevel::Warning => Color::srgb_u8(220, 175, 60),
            hlam_app::LogLevel::Error => Color::srgb_u8(237, 92, 92),
        };
        list = list.child(
            text(format!("{index}: {}", msg.text))
                .key(format!("message-{index}"))
                .color(color),
        );
    }
    let log_display = s
        .log_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(not initialized)".to_string());
    col()
        .key("messages-panel")
        .gap(space::S1)
        .child(heading(t, "Messages"))
        .child(chip(t, "messages-clear", "Clear Messages", false).on_press(
            |st: &mut ShellState| {
                st.app.clear_messages();
            },
        ))
        .child(
            col()
                .key("messages-scroll")
                .max_h(300.0)
                .scroll(ScrollSpec::default())
                .child(list),
        )
        .child(summary(
            t,
            "messages-summary",
            format!(
                "Messages: {} | Log file: {}",
                s.app.messages().len(),
                log_display
            ),
        ))
}
