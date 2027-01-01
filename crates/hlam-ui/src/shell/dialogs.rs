//! Extra dialogs: QC data, UV mesh preview/export, About and external-program prompt.

use std::fs;

pub use hlam_app::render_views::build_uv_map_image;
use rune::tok::{self, radius, space, type_};
use rune::{Color, El, FileDialogOptions, ImageFilter, Pixels, Tx, col, el, row, text};

use super::{Dialog, ShellState};

#[derive(Clone, Debug)]
pub struct UvExportState {
    pub image_scale: f32,
    pub line_width: f32,
}

pub fn open_qc_dialog(s: &mut ShellState) {
    if s.app.active_asset().is_none() {
        s.notify_warning("No active asset for QC data");
        return;
    }
    s.dialog = Some(Dialog::QcData);
}

pub fn open_about_dialog(s: &mut ShellState) {
    s.dialog = Some(Dialog::About);
}

pub fn open_uv_dialog(s: &mut ShellState) {
    let Some(asset) = s.app.active_asset() else {
        s.notify_warning("No active asset for UV export");
        return;
    };
    if asset.editable.textures.get(s.selected_texture).is_none() {
        s.notify_warning("No texture selected for UV export");
        return;
    }
    s.export_uv = Some(UvExportState {
        image_scale: 1.0,
        line_width: 1.0,
    });
}

pub fn close_uv_dialog(s: &mut ShellState) {
    s.export_uv = None;
}

pub fn apply_uv_field(s: &mut ShellState, key: &str, text: &str) -> Option<Result<String, String>> {
    match key {
        "uv_image_size" | "uv_line_width" => {
            let Some(state) = s.export_uv.as_mut() else {
                return Some(Err("Export UV Mesh dialog is not open".to_string()));
            };
            let value: Result<f32, String> = if key == "uv_image_size" {
                text.trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| (50.0..=800.0).contains(v))
                    .ok_or_else(|| "Image scale must be between 50 and 800%".to_string())
            } else {
                text.trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| (0.5..=20.0).contains(v))
                    .ok_or_else(|| "UV line width must be between 0.5 and 20".to_string())
            };
            match value {
                Ok(v) => {
                    if key == "uv_image_size" {
                        state.image_scale = v / 100.0;
                        Some(Ok(format!("UV image scale {v:.0}%")))
                    } else {
                        state.line_width = v;
                        Some(Ok(format!("UV line width {v:.1}")))
                    }
                }
                Err(err) => Some(Err(err)),
            }
        }
        _ => None,
    }
}

pub fn export_uv_dialog(s: &mut ShellState, tx: &mut Tx) {
    let Some(id) = s.app.active_id() else {
        s.notify_warning("No active asset to export");
        return;
    };
    let Some(state) = s.export_uv.as_ref() else {
        s.notify_warning("Export UV Mesh dialog is not open");
        return;
    };
    let scale = state.image_scale;
    let width = state.line_width;
    let texture_index = s.selected_texture;
    let texture_name = s
        .app
        .asset(id)
        .and_then(|a| a.editable.textures.get(texture_index))
        .map(|t| t.name.clone())
        .unwrap_or_else(|| "uv".to_string());
    let file_name = format!("{}.png", texture_name.replace('.', "_"));
    let options = super::editing::image_save_options("Export UV Mesh", file_name);
    tx.save_file_with_filter(
        options,
        move |s: &mut ShellState, result, _tx| match result {
            Ok(Some(choice)) => {
                let path = super::editing::image_save_path(choice.path, choice.filter_index);
                let Some(asset) = s.app.asset(id) else {
                    s.notify_warning("No active asset to export");
                    return;
                };
                let Some(image) = build_uv_map_image(asset, texture_index, scale, width) else {
                    s.notify_warning("No texture selected");
                    return;
                };
                match image.save_image(&path) {
                    Ok(()) => {
                        s.notify(format!("Exported UV image to {}", path.display()));
                    }
                    Err(err) => s.notify_error(format!("UV export failed: {err}")),
                }
            }
            Ok(None) => {}
            Err(err) => s.notify_error(format!("UV export dialog error: {err}")),
        },
    );
}

pub fn detect_forwarding_program(path: &std::path::Path) -> Option<&'static str> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 8 {
        return None;
    }
    if &bytes[0..4] == b"IDPO" {
        return Some(hlam_app::config::QUAKE1_VIEWER_KEY);
    }
    if &bytes[0..4] != b"IDST" {
        return None;
    }
    let version = i32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if (44..=48).contains(&version) {
        Some(hlam_app::config::SOURCE1_VIEWER_KEY)
    } else if version == 11 {
        Some(hlam_app::config::NEXON_VIEWER_KEY)
    } else {
        None
    }
}

pub fn request_external_program(s: &mut ShellState, key: &str) {
    let Some(program) = s.app.settings.external_program(key) else {
        s.notify_warning(format!("External program {key} is not configured"));
        return;
    };
    if program.executable_path.trim().is_empty() {
        s.notify_warning(format!("{} is not configured", program.name));
        return;
    }
    if s.app.settings.prompt_external_program_launch {
        s.dialog = Some(Dialog::ExternalPrompt(key.to_string(), None));
    } else {
        launch_external_now(s, key, None);
    }
}

pub fn launch_external_now(s: &mut ShellState, key: &str, file: Option<&std::path::Path>) {
    let Some(program) = s.app.settings.external_program(key).cloned() else {
        s.notify_warning(format!("External program {key} is not configured"));
        return;
    };
    match hlam_app::runtime::launch_external_program(&program, file) {
        Ok(_child) => {
            let message = match file {
                Some(path) => format!("Forwarded {} to {}", path.display(), program.name),
                None => format!("Launched {}", program.name),
            };
            s.notify(message);
        }
        Err(err) => {
            s.notify_warning(format!("External program error: {err}"));
        }
    }
}

pub fn edit_qc_dialog(_s: &mut ShellState, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Select QC File".into(),
        ..Default::default()
    }
    .filter("QC files", &["qc"]);
    tx.open_file(options, |s: &mut ShellState, result, _tx| match result {
        Ok(Some(path)) => {
            if rune::is_headless() {
                s.notify(format!("Selected QC file {}", path.display()));
            } else {
                match hlam_app::runtime::open_with_default_program(&path) {
                    Ok(()) => s.notify(format!("Opened QC file {}", path.display())),
                    Err(err) => s.notify_error(format!("Failed to open QC file: {err}")),
                }
            }
        }
        Ok(None) => {}
        Err(err) => s.notify_error(format!("QC file dialog error: {err}")),
    });
}

pub(super) fn dialog_button(t: &tok::Theme, key: &str, label: &str, primary: bool) -> El {
    let accent = tok::accent(0, false);
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(26.0)
        .px(space::S3)
        .center()
        .radius(radius::SM)
        .fill(if primary { accent } else { t.control_track })
        .child(text(label).color(if primary { t.bg } else { t.text }))
}

pub fn render_dialog(s: &ShellState, t: &tok::Theme) -> Option<El> {
    let dialog = s.dialog.clone()?;
    let (title, body, actions) = match dialog.clone() {
        Dialog::CloseUnsaved(id) => {
            let name = s
                .app
                .asset(id)
                .map(|asset| asset.display_name())
                .unwrap_or_else(|| "asset".to_string());
            (
                "Close modified asset?".to_string(),
                format!("{name} has unsaved changes. Discard them?"),
                row()
                    .key("dialog-actions")
                    .gap(space::S2)
                    .child(
                        dialog_button(t, "dialog-cancel", "Cancel", false)
                            .on_press(super::cancel_dialog),
                    )
                    .child(
                        dialog_button(t, "dialog-discard", "Discard", true)
                            .on_press(|st: &mut ShellState| st.confirm_close_discard()),
                    ),
            )
        }
        Dialog::CloseAllUnsaved => (
            "Close all assets?".to_string(),
            "Some assets have unsaved changes. Discard all changes?".to_string(),
            row()
                .key("dialog-actions")
                .gap(space::S2)
                .child(
                    dialog_button(t, "dialog-cancel", "Cancel", false)
                        .on_press(super::cancel_dialog),
                )
                .child(
                    dialog_button(t, "dialog-discard", "Discard", true)
                        .on_press(|st: &mut ShellState| st.confirm_close_discard()),
                ),
        ),
        Dialog::RefreshUnsaved(id) => {
            let path = s
                .app
                .asset(id)
                .map(|asset| asset.path.display().to_string())
                .unwrap_or_else(|| "asset".to_string());
            (
                "Refresh model?".to_string(),
                format!("Save changes made to \"{path}\"?"),
                row()
                    .key("dialog-actions")
                    .gap(space::S2)
                    .child(
                        dialog_button(t, "dialog-save", "Save", true)
                            .on_press(move |st: &mut ShellState| st.confirm_refresh_save(id)),
                    )
                    .child(
                        dialog_button(t, "dialog-discard", "Discard", false)
                            .on_press(move |st: &mut ShellState| st.confirm_refresh_discard(id)),
                    )
                    .child(
                        dialog_button(t, "dialog-cancel", "Cancel", false)
                            .on_press(super::cancel_dialog),
                    ),
            )
        }
        Dialog::QcData => {
            let text_data = s
                .app
                .active_asset()
                .map(|asset| hlam_core::qc::generate_qc_data(&asset.editable))
                .unwrap_or_default();
            (
                "QC Data".to_string(),
                text_data,
                row().key("dialog-actions").gap(space::S2).child(
                    dialog_button(t, "dialog-close", "Close", true).on_press(
                        |st: &mut ShellState| {
                            st.dialog = None;
                        },
                    ),
                ),
            )
        }
        Dialog::About => (
            "About Half-Life Asset Manager".to_string(),
            format!(
                "Half-Life Asset Manager {} (Rust + Rune rewrite)\nAuthor: eme22 (Rust rewrite)\nOriginal HLAM by Sam Vanheer\nBuilt with Rune and rune-gpu",
                env!("CARGO_PKG_VERSION")
            ),
            row().key("dialog-actions").gap(space::S2).child(
                dialog_button(t, "dialog-close", "Close", true).on_press(|st: &mut ShellState| {
                    st.dialog = None;
                }),
            ),
        ),
        Dialog::ExternalPrompt(key, forward_path) => {
            let name = s
                .app
                .settings
                .external_program(&key)
                .map(|program| program.name.clone())
                .unwrap_or_else(|| key.clone());
            let path_for_launch = forward_path.clone();
            (
                format!("Launch {name}?"),
                "Prompt before launching external programs is enabled.".to_string(),
                row()
                    .key("dialog-actions")
                    .gap(space::S2)
                    .child(
                        dialog_button(t, "external-cancel", "Cancel", false).on_press(
                            |st: &mut ShellState| {
                                st.dialog = None;
                            },
                        ),
                    )
                    .child(
                        dialog_button(t, "external-confirm", "Launch", true).on_press(
                            move |st: &mut ShellState| {
                                let key = key.clone();
                                let path = path_for_launch.clone();
                                st.dialog = None;
                                launch_external_now(st, &key, path.as_deref());
                            },
                        ),
                    ),
            )
        }
    };
    let dialog_key = match dialog {
        Dialog::CloseUnsaved(_) | Dialog::CloseAllUnsaved => "dialog",
        Dialog::RefreshUnsaved(_) => "refresh-dialog",
        Dialog::QcData => "qc-dialog",
        Dialog::About => "about-dialog",
        Dialog::ExternalPrompt(_, _) => "external-dialog",
    };
    let is_qc = dialog_key == "qc-dialog";
    let mut panel = col()
        .key(dialog_key)
        .role("dialog")
        .label(title.clone())
        .modal(true, super::cancel_dialog)
        .w(if is_qc { 760.0 } else { 420.0 })
        .max_h(650.0)
        .padding(space::S6)
        .gap(space::S3)
        .fill(t.card)
        .radius(radius::LG)
        .border(1.0, t.card_border)
        .child(text(title).font(type_::TITLE).color(t.text));
    if is_qc {
        panel = panel.h(560.0).child(
            col()
                .key("qc-data-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(
                    text(body)
                        .key("qc-data-text")
                        .w_full()
                        .color(t.text)
                        .font(type_::BODY.lh(18.0))
                        .wrap(),
                ),
        );
    } else {
        panel = panel.child(text(body).key("dialog-body").color(t.text_secondary).wrap());
    }
    panel = panel.child(actions);
    Some(
        el().key("dialog-backdrop")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(Color::BLACK.alpha(0.35))
            .child(panel),
    )
}

fn build_uv_preview(s: &ShellState) -> Option<Pixels> {
    let state = s.export_uv.as_ref()?;
    let asset = s.app.active_asset()?;
    let image = build_uv_map_image(
        asset,
        s.selected_texture,
        state.image_scale,
        state.line_width,
    )?;
    Some(Pixels::from_rgba(image.width, image.height, image.pixels))
}

pub fn render_uv_dialog(s: &ShellState, t: &tok::Theme) -> Option<El> {
    let state = s.export_uv.as_ref()?;
    let asset = s.app.active_asset()?;
    let texture_name = asset
        .editable
        .textures
        .get(s.selected_texture)
        .map(|texture| texture.name.clone())
        .unwrap_or_else(|| "(none)".to_string());
    let preview = match build_uv_preview(s) {
        Some(pixels) => el()
            .key("uv-preview")
            .size(280.0, 280.0)
            .radius(radius::SM)
            .pixels(&pixels)
            .image_filter(ImageFilter::Nearest),
        None => el()
            .key("uv-preview-empty")
            .size(280.0, 280.0)
            .fill(t.control_track),
    };
    let scale_text = format!("{:.0}", state.image_scale * 100.0);
    let summary_text = format!(
        "Texture: {} | Image scale: {:.0}% | Line width: {:.1}",
        texture_name,
        state.image_scale * 100.0,
        state.line_width
    );
    Some(
        el().key("uv-backdrop")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(Color::BLACK.alpha(0.38))
            .child(
                col()
                    .key("uv-dialog")
                    .role("dialog")
                    .label("Export UV Mesh")
                    .modal(true, |st: &mut ShellState| close_uv_dialog(st))
                    .w(560.0)
                    .padding(space::S6)
                    .gap(space::S2)
                    .fill(t.card)
                    .radius(radius::LG)
                    .border(1.0, t.card_border)
                    .child(text("Export UV Mesh").font(type_::TITLE).color(t.text))
                    .child(row().key("uv-preview-row").center().child(preview))
                    .child(super::panels::field_row(
                        s,
                        "uv_image_size",
                        &format!("Image scale % (current {scale_text}%)"),
                        "100",
                        t,
                    ))
                    .child(super::panels::field_row(
                        s,
                        "uv_line_width",
                        "UV line width",
                        "1.0",
                        t,
                    ))
                    .child(
                        row()
                            .key("uv-actions")
                            .gap(space::S2)
                            .justify_end()
                            .child(
                                dialog_button(t, "uv-export", "Save Image...", true).on_press(
                                    |st: &mut ShellState, tx: &mut Tx| export_uv_dialog(st, tx),
                                ),
                            )
                            .child(
                                dialog_button(t, "uv-close", "Close", false)
                                    .on_press(|st: &mut ShellState| close_uv_dialog(st)),
                            ),
                    )
                    .child(text(summary_text).key("uv-summary").color(t.text_secondary)),
            ),
    )
}
