//! Shared interactive color picker (HSV area + hue/alpha sliders + hex/RGB inputs) used by the
//! Scene panels and Options > Colors as an alternative to typing color values.

use hlam_app::ColorSettings;
use hlam_render::scene::SceneState;
use rune::tok::{self, radius, space, type_};
use rune::{Color, Drag, El, ImageFilter, Pixels, Tx, col, el, row, text, text_input};

use super::options;
use super::panels::chip;
use super::{ShellState, dialogs};

const SV_W: f32 = 340.0;
const SV_H: f32 = 176.0;
const BAR_W: f32 = 340.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColorTarget {
    Background,
    Ground,
    SkyLight,
    OptionColor(&'static str),
}

impl ColorTarget {
    fn label(&self) -> String {
        match self {
            Self::Background => "Background color".to_string(),
            Self::Ground => "Ground color".to_string(),
            Self::SkyLight => "Light color".to_string(),
            Self::OptionColor(name) => (*name).to_string(),
        }
    }

    fn supports_alpha(&self) -> bool {
        matches!(self, Self::OptionColor(name) if options::color_has_alpha(name))
    }
}

#[derive(Clone, Debug)]
pub struct ColorPickerState {
    pub target: ColorTarget,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub a: f32,
    /// Color (normalized RGBA 0..1) captured when the picker opened; restored on Cancel.
    pub original: [f32; 4],
}

impl ColorPickerState {
    pub fn rgb(&self) -> [f32; 3] {
        hsv_to_rgb(self.h, self.s, self.v)
    }

    pub fn rgba(&self) -> [f32; 4] {
        let rgb = self.rgb();
        [rgb[0], rgb[1], rgb[2], self.a.clamp(0.0, 1.0)]
    }

    fn set_from_rgba(&mut self, rgba: [f32; 4]) {
        let hsv = rgb_to_hsv(rgba[0], rgba[1], rgba[2]);
        // Preserve the current hue when the new color is gray (hue is indeterminate there).
        if hsv[1] > 1e-6 {
            self.h = hsv[0];
        }
        self.s = hsv[1];
        self.v = hsv[2];
        self.a = rgba[3].clamp(0.0, 1.0);
    }
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h.floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m]
}

pub fn rgb_to_hsv(r: f32, g: f32, b: f32) -> [f32; 3] {
    let r = r.clamp(0.0, 1.0);
    let g = g.clamp(0.0, 1.0);
    let b = b.clamp(0.0, 1.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if (max - g).abs() <= 1e-6 {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    [h.rem_euclid(360.0), s, max]
}

pub fn format_hex(rgb: [f32; 3], alpha: Option<f32>) -> String {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    match alpha {
        Some(a) => format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            byte(rgb[0]),
            byte(rgb[1]),
            byte(rgb[2]),
            byte(a)
        ),
        None => format!(
            "#{:02X}{:02X}{:02X}",
            byte(rgb[0]),
            byte(rgb[1]),
            byte(rgb[2])
        ),
    }
}

pub fn parse_hex(text: &str) -> Result<[f32; 4], String> {
    let trimmed = text.trim().trim_start_matches('#');
    if (trimmed.len() != 6 && trimmed.len() != 8) || !trimmed.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err("Hex color must be #RRGGBB or #RRGGBBAA".to_string());
    }
    let byte = |index: usize| -> Result<f32, String> {
        u8::from_str_radix(&trimmed[index..index + 2], 16)
            .map(|value| f32::from(value) / 255.0)
            .map_err(|_| "Invalid hex color".to_string())
    };
    Ok([
        byte(0)?,
        byte(2)?,
        byte(4)?,
        if trimmed.len() == 8 { byte(6)? } else { 1.0 },
    ])
}

fn parse_component(text: &str) -> Result<f32, String> {
    let value: f32 = text
        .trim()
        .parse()
        .map_err(|_| "Color component must be a number from 0 to 255".to_string())?;
    if !value.is_finite() || !(0.0..=255.0).contains(&value) {
        return Err("Color component must be between 0 and 255".to_string());
    }
    Ok(value / 255.0)
}

pub fn rgb_u8(rgb: [f32; 3]) -> [u8; 3] {
    [
        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

pub(super) fn color_swatch_button(
    key: &str,
    label: &str,
    rgba_u8: [u8; 3],
    w: f32,
    h: f32,
    on_press: impl Fn(&mut ShellState) + 'static,
) -> El {
    el().key(key.to_string())
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .size(w, h)
        .radius(radius::SM)
        .fill(Color::srgb_u8(rgba_u8[0], rgba_u8[1], rgba_u8[2]))
        .border(1.0, t_border())
        .hover(Color::WHITE.alpha(0.18))
        .on_press(move |st: &mut ShellState| on_press(st))
}

fn t_border() -> Color {
    Color::srgb_u8(110, 115, 120)
}

pub fn open_background_color_picker(s: &mut ShellState) {
    let Some(asset) = s.app.active_asset() else {
        s.status = "No active asset for color picker".to_string();
        return;
    };
    let bg = asset.scene.background_color;
    open_picker(s, ColorTarget::Background, [bg[0], bg[1], bg[2], bg[3]]);
}

pub fn open_ground_color_picker(s: &mut ShellState) {
    let Some(asset) = s.app.active_asset() else {
        s.status = "No active asset for color picker".to_string();
        return;
    };
    let g = asset.scene.ground_color;
    open_picker(
        s,
        ColorTarget::Ground,
        [
            f32::from(g[0]) / 255.0,
            f32::from(g[1]) / 255.0,
            f32::from(g[2]) / 255.0,
            1.0,
        ],
    );
}

pub fn open_light_color_picker(s: &mut ShellState) {
    let Some(asset) = s.app.active_asset() else {
        s.status = "No active asset for color picker".to_string();
        return;
    };
    let c = asset.scene.sky_light.color;
    open_picker(s, ColorTarget::SkyLight, [c.x, c.y, c.z, 1.0]);
}

pub fn open_option_color_picker(s: &mut ShellState, name: &'static str) {
    let Some(opt) = s.options.as_ref() else {
        return;
    };
    let rgba = options::get_color(&opt.colors, name);
    open_picker(s, ColorTarget::OptionColor(name), rgba);
}

fn open_picker(s: &mut ShellState, target: ColorTarget, rgba: [f32; 4]) {
    let original = [
        rgba[0].clamp(0.0, 1.0),
        rgba[1].clamp(0.0, 1.0),
        rgba[2].clamp(0.0, 1.0),
        rgba[3].clamp(0.0, 1.0),
    ];
    let mut state = ColorPickerState {
        target: target.clone(),
        h: 0.0,
        s: 0.0,
        v: 0.0,
        a: original[3],
        original,
    };
    state.set_from_rgba(original);
    s.color_picker = Some(state);
    sync_picker_fields(s);
    s.status = format!("Color picker: {}", target.label());
    s.bump_frame();
}

fn write_target(s: &mut ShellState, target: &ColorTarget, rgba: [f32; 4]) {
    let rgb = [
        rgba[0].clamp(0.0, 1.0),
        rgba[1].clamp(0.0, 1.0),
        rgba[2].clamp(0.0, 1.0),
    ];
    match target {
        ColorTarget::Background => {
            if let Some(asset) = s.app.active_asset_mut() {
                asset.scene.background_color[0] = rgb[0];
                asset.scene.background_color[1] = rgb[1];
                asset.scene.background_color[2] = rgb[2];
            }
            s.bump_frame();
        }
        ColorTarget::Ground => {
            if let Some(asset) = s.app.active_asset_mut() {
                let bytes = rgb_u8(rgb);
                asset.scene.ground_color = bytes;
            }
            s.bump_frame();
        }
        ColorTarget::SkyLight => {
            if let Some(asset) = s.app.active_asset_mut() {
                asset.scene.sky_light.color = hlam_render::glam::Vec3::new(rgb[0], rgb[1], rgb[2]);
            }
            s.bump_frame();
        }
        ColorTarget::OptionColor(name) => {
            if let Some(opt) = s.options.as_mut() {
                options::set_color(
                    &mut opt.colors,
                    name,
                    [rgb[0], rgb[1], rgb[2], rgba[3].clamp(0.0, 1.0)],
                );
            }
        }
    }
}

fn apply_live(s: &mut ShellState) {
    let Some(picker) = s.color_picker.as_ref() else {
        return;
    };
    let target = picker.target.clone();
    let rgba = picker.rgba();
    write_target(s, &target, rgba);
    sync_picker_fields(s);
}

pub(super) fn sync_picker_fields(s: &mut ShellState) {
    let Some(picker) = s.color_picker.as_ref() else {
        return;
    };
    let rgb = picker.rgb();
    let alpha = picker.target.supports_alpha().then_some(picker.a);
    let bytes = rgb_u8(rgb);
    let values = [
        ("color_picker_hex", format_hex(rgb, alpha)),
        ("color_picker_r", bytes[0].to_string()),
        ("color_picker_g", bytes[1].to_string()),
        ("color_picker_b", bytes[2].to_string()),
    ];
    for (key, value) in values {
        if let Some(edit) = s.fields.get_mut(key) {
            edit.text = value;
            edit.anchor = edit.text.len();
            edit.focus = edit.text.len();
        }
        s.field_errors.remove(key);
    }
}

pub fn confirm_color_picker(s: &mut ShellState) {
    let Some(picker) = s.color_picker.take() else {
        return;
    };
    let rgb = picker.rgb();
    let alpha = picker.target.supports_alpha().then_some(picker.a);
    s.status = format!(
        "{} set to {}",
        picker.target.label(),
        format_hex(rgb, alpha)
    );
    s.refresh_menus();
}

pub fn cancel_color_picker(s: &mut ShellState) {
    let Some(picker) = s.color_picker.take() else {
        return;
    };
    write_target(s, &picker.target, picker.original);
    s.status = "Color picker cancelled".to_string();
}

fn reset_color_picker(s: &mut ShellState) {
    let Some(target) = s.color_picker.as_ref().map(|p| p.target.clone()) else {
        return;
    };
    let rgba = match &target {
        ColorTarget::Background => {
            let bg = SceneState::default().background_color;
            [bg[0], bg[1], bg[2], 1.0]
        }
        ColorTarget::Ground => {
            let g = SceneState::default().ground_color;
            [
                f32::from(g[0]) / 255.0,
                f32::from(g[1]) / 255.0,
                f32::from(g[2]) / 255.0,
                1.0,
            ]
        }
        ColorTarget::SkyLight => {
            let c = SceneState::default().sky_light.color;
            [c.x, c.y, c.z, 1.0]
        }
        ColorTarget::OptionColor(name) => options::get_color(&ColorSettings::default(), name),
    };
    if let Some(picker) = s.color_picker.as_mut() {
        picker.set_from_rgba(rgba);
    }
    apply_live(s);
    s.status = format!("Reset {}", target.label());
}

/// Handles Apply on the picker's hex/RGB text fields (called from `ShellState::apply_field`).
pub(super) fn apply_color_picker_field(
    s: &mut ShellState,
    key: &str,
    text: &str,
) -> Option<Result<String, String>> {
    if !matches!(
        key,
        "color_picker_hex" | "color_picker_r" | "color_picker_g" | "color_picker_b"
    ) {
        return None;
    }
    let Some(picker) = s.color_picker.as_ref() else {
        return Some(Err("Color picker is not open".to_string()));
    };
    let supports_alpha = picker.target.supports_alpha();
    let current = picker.rgba();
    let parsed: Result<[f32; 4], String> = (|| match key {
        "color_picker_hex" => parse_hex(text),
        "color_picker_r" => Ok([parse_component(text)?, current[1], current[2], current[3]]),
        "color_picker_g" => Ok([current[0], parse_component(text)?, current[2], current[3]]),
        _ => Ok([current[0], current[1], parse_component(text)?, current[3]]),
    })();
    let mut rgba = match parsed {
        Ok(rgba) => rgba,
        Err(err) => return Some(Err(err)),
    };
    if !supports_alpha {
        rgba[3] = 1.0;
    }
    if let Some(picker) = s.color_picker.as_mut() {
        picker.set_from_rgba(rgba);
    }
    apply_live(s);
    let picker = s.color_picker.as_ref()?;
    let hex = format_hex(
        picker.rgb(),
        picker.target.supports_alpha().then_some(picker.a),
    );
    Some(Ok(format!("Color set to {hex}")))
}

fn sv_gradient(hue: f32) -> Pixels {
    const W: u32 = 96;
    const H: u32 = 48;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let v = 1.0 - (y as f32 + 0.5) / H as f32;
        for x in 0..W {
            let s = (x as f32 + 0.5) / W as f32;
            let rgb = hsv_to_rgb(hue, s, v);
            let index = ((y * W + x) * 4) as usize;
            rgba[index] = (rgb[0] * 255.0).round() as u8;
            rgba[index + 1] = (rgb[1] * 255.0).round() as u8;
            rgba[index + 2] = (rgb[2] * 255.0).round() as u8;
            rgba[index + 3] = 255;
        }
    }
    Pixels::from_rgba(W, H, rgba)
}

fn hue_gradient() -> Pixels {
    const W: u32 = 180;
    const H: u32 = 8;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for x in 0..W {
        let rgb = hsv_to_rgb(x as f32 / (W - 1) as f32 * 360.0, 1.0, 1.0);
        for y in 0..H {
            let index = ((y * W + x) * 4) as usize;
            rgba[index] = (rgb[0] * 255.0).round() as u8;
            rgba[index + 1] = (rgb[1] * 255.0).round() as u8;
            rgba[index + 2] = (rgb[2] * 255.0).round() as u8;
            rgba[index + 3] = 255;
        }
    }
    Pixels::from_rgba(W, H, rgba)
}

fn checker_color(x: u32, y: u32) -> f32 {
    if ((x / 6) + (y / 6)).is_multiple_of(2) {
        0.82
    } else {
        0.62
    }
}

fn alpha_gradient(rgb: [f32; 3]) -> Pixels {
    const W: u32 = 180;
    const H: u32 = 8;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        for x in 0..W {
            let t = x as f32 / (W - 1) as f32;
            let checker = checker_color(x, y);
            let index = ((y * W + x) * 4) as usize;
            for channel in 0..3 {
                let value = rgb[channel] * t + checker * (1.0 - t);
                rgba[index + channel] = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            rgba[index + 3] = 255;
        }
    }
    Pixels::from_rgba(W, H, rgba)
}

fn preview_pixels(rgba: [f32; 4]) -> Pixels {
    const W: u32 = 80;
    const H: u32 = 24;
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        for x in 0..W {
            let checker = checker_color(x, y);
            let index = ((y * W + x) * 4) as usize;
            for channel in 0..3 {
                let value = rgba[channel] * rgba[3] + checker * (1.0 - rgba[3]);
                pixels[index + channel] = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            pixels[index + 3] = 255;
        }
    }
    Pixels::from_rgba(W, H, pixels)
}

fn picker_field_row(
    s: &ShellState,
    key: &'static str,
    label: &str,
    placeholder: &str,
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
        .align_y(rune::Align::Center)
        .color(t.text)
        .grow(1.0)
        .min_w(24.0)
        .h(22.0)
        .px(5.0)
        .radius(radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .on_edit(move |st: &mut ShellState| st.fields.entry(key.to_string()).or_default());
    let mut column = col().key(format!("field-{key}")).w_full().gap(1.0).child(
        row()
            .key(format!("field-controls-{key}"))
            .w_full()
            .gap(space::S1)
            .center_y()
            .child(
                text(label.to_string())
                    .key(format!("field-label-{key}"))
                    .w(if label.len() > 1 { 32.0 } else { 14.0 })
                    .font(type_::LABEL)
                    .color(t.text_secondary),
            )
            .child(input)
            .child(
                chip(t, format!("apply-{key}"), "Set", false)
                    .on_press(move |st: &mut ShellState| st.apply_field(key)),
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

pub fn render_color_picker(s: &ShellState, t: &tok::Theme) -> Option<El> {
    let picker = s.color_picker.as_ref()?;
    let target = picker.target.clone();
    let hue = picker.h.rem_euclid(360.0);
    let sat = picker.s.clamp(0.0, 1.0);
    let val = picker.v.clamp(0.0, 1.0);
    let alpha = picker.a.clamp(0.0, 1.0);
    let supports_alpha = target.supports_alpha();
    let rgb = hsv_to_rgb(hue, sat, val);
    let rgba = [rgb[0], rgb[1], rgb[2], alpha];
    let hex = format_hex(rgb, supports_alpha.then_some(alpha));

    let sv_pixels = sv_gradient(hue);
    let marker_x = (sat * (SV_W - 12.0)).clamp(0.0, SV_W - 12.0);
    let marker_y = ((1.0 - val) * (SV_H - 12.0)).clamp(0.0, SV_H - 12.0);
    let sv_area = el()
        .key("color-picker-sv")
        .role("slider")
        .label("Saturation and value")
        .size(SV_W, SV_H)
        .hit()
        .on_drag(|st: &mut ShellState, d: &mut Drag, _: &mut Tx| {
            if d.w <= 0.0 || d.h <= 0.0 {
                return;
            }
            let saturation = (d.x / d.w).clamp(0.0, 1.0);
            let value = (1.0 - d.y / d.h).clamp(0.0, 1.0);
            if let Some(picker) = st.color_picker.as_mut() {
                picker.s = saturation;
                picker.v = value;
            } else {
                return;
            }
            apply_live(st);
        })
        .child(
            el().absolute(0.0, 0.0)
                .size(SV_W, SV_H)
                .pixels(&sv_pixels)
                .image_filter(ImageFilter::Linear),
        )
        .child(
            el().key("color-picker-sv-marker")
                .absolute(marker_x, marker_y)
                .size(12.0, 12.0)
                .radius(6.0)
                .border(2.0, Color::WHITE),
        );

    let hue_pixels = hue_gradient();
    let hue_marker_x = (hue / 360.0 * (BAR_W - 6.0)).clamp(0.0, BAR_W - 6.0);
    let hue_bar = el()
        .key("color-picker-hue")
        .role("slider")
        .label("Hue")
        .size(BAR_W, 18.0)
        .radius(9.0)
        .hit()
        .on_drag(|st: &mut ShellState, d: &mut Drag, _: &mut Tx| {
            if d.w <= 0.0 {
                return;
            }
            let frac = (d.x / d.w).clamp(0.0, 1.0);
            if let Some(picker) = st.color_picker.as_mut() {
                picker.h = (frac * 360.0).rem_euclid(360.0);
            } else {
                return;
            }
            apply_live(st);
        })
        .child(
            el().absolute(0.0, 0.0)
                .size(BAR_W, 18.0)
                .pixels(&hue_pixels)
                .image_filter(ImageFilter::Linear),
        )
        .child(
            el().key("color-picker-hue-marker")
                .absolute(hue_marker_x, 0.0)
                .size(6.0, 18.0)
                .radius(3.0)
                .fill(Color::WHITE)
                .border(1.0, Color::srgb_u8(20, 20, 20)),
        );

    let mut content = col()
        .key("color-picker-body")
        .w_full()
        .gap(space::S2)
        .child(
            text(target.label())
                .key("color-picker-target")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(sv_area)
        .child(hue_bar);

    if supports_alpha {
        let alpha_pixels = alpha_gradient(rgb);
        let alpha_marker_x = (alpha * (BAR_W - 6.0)).clamp(0.0, BAR_W - 6.0);
        let alpha_bar = el()
            .key("color-picker-alpha")
            .role("slider")
            .label("Alpha")
            .size(BAR_W, 16.0)
            .radius(8.0)
            .hit()
            .on_drag(|st: &mut ShellState, d: &mut Drag, _: &mut Tx| {
                if d.w <= 0.0 {
                    return;
                }
                let value = (d.x / d.w).clamp(0.0, 1.0);
                if let Some(picker) = st.color_picker.as_mut() {
                    picker.a = value;
                } else {
                    return;
                }
                apply_live(st);
            })
            .child(
                el().absolute(0.0, 0.0)
                    .size(BAR_W, 16.0)
                    .pixels(&alpha_pixels)
                    .image_filter(ImageFilter::Linear),
            )
            .child(
                el().key("color-picker-alpha-marker")
                    .absolute(alpha_marker_x, 0.0)
                    .size(6.0, 16.0)
                    .radius(3.0)
                    .fill(Color::WHITE)
                    .border(1.0, Color::srgb_u8(20, 20, 20)),
            );
        content = content.child(alpha_bar);
    }

    content = content.child(
        text(format!(
            "H {:.0}° | S {:.2} | V {:.2} | A {:.2} | {}",
            hue, sat, val, alpha, hex
        ))
        .key("color-picker-info")
        .font(type_::LABEL)
        .color(t.text_secondary),
    );

    let original_pixels = preview_pixels(picker.original);
    let new_pixels = preview_pixels(rgba);
    content = content.child(
        row()
            .key("color-picker-preview")
            .gap(space::S2)
            .center_y()
            .child(text("Original").font(type_::LABEL).color(t.text_secondary))
            .child(
                el().key("color-picker-original")
                    .size(72.0, 22.0)
                    .radius(radius::SM)
                    .pixels(&original_pixels)
                    .border(1.0, t.card_border),
            )
            .child(text("New").font(type_::LABEL).color(t.text_secondary))
            .child(
                el().key("color-picker-new")
                    .size(72.0, 22.0)
                    .radius(radius::SM)
                    .pixels(&new_pixels)
                    .border(1.0, t.card_border),
            ),
    );

    content = content
        .child(picker_field_row(s, "color_picker_hex", "Hex", "#RRGGBB", t))
        .child(
            row()
                .key("color-picker-rgb")
                .w_full()
                .gap(space::S2)
                .child(
                    col()
                        .grow(1.0)
                        .flex_basis(0.0)
                        .min_w(0.0)
                        .child(picker_field_row(s, "color_picker_r", "R", "0", t)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .flex_basis(0.0)
                        .min_w(0.0)
                        .child(picker_field_row(s, "color_picker_g", "G", "0", t)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .flex_basis(0.0)
                        .min_w(0.0)
                        .child(picker_field_row(s, "color_picker_b", "B", "0", t)),
                ),
        )
        .child(
            row()
                .key("color-picker-actions")
                .w_full()
                .gap(space::S2)
                .justify_between()
                .child(
                    dialogs::dialog_button(t, "color-picker-reset", "Reset", false)
                        .on_press(|st: &mut ShellState| reset_color_picker(st)),
                )
                .child(
                    row()
                        .key("color-picker-confirm")
                        .gap(space::S2)
                        .child(
                            dialogs::dialog_button(t, "color-picker-cancel", "Cancel", false)
                                .on_press(|st: &mut ShellState| cancel_color_picker(st)),
                        )
                        .child(
                            dialogs::dialog_button(t, "color-picker-ok", "OK", true)
                                .on_press(|st: &mut ShellState| confirm_color_picker(st)),
                        ),
                ),
        );

    let panel = col()
        .key("color-picker-dialog")
        .role("dialog")
        .label("Choose Color")
        .modal(true, |st: &mut ShellState| cancel_color_picker(st))
        .w(420.0)
        .max_h(720.0)
        .padding(space::S6)
        .gap(space::S2)
        .fill(t.card)
        .radius(radius::LG)
        .border(1.0, t.card_border)
        .child(text("Choose Color").font(type_::TITLE).color(t.text))
        .child(content);
    Some(
        el().key("color-picker-backdrop")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(Color::BLACK.alpha(0.42))
            .child(panel),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn hsv_rgb_roundtrip_primary_colors() {
        for (rgb, hue) in [
            ([1.0, 0.0, 0.0], 0.0),
            ([1.0, 1.0, 0.0], 60.0),
            ([0.0, 1.0, 0.0], 120.0),
            ([0.0, 1.0, 1.0], 180.0),
            ([0.0, 0.0, 1.0], 240.0),
            ([1.0, 0.0, 1.0], 300.0),
        ] {
            let hsv = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
            assert!((hsv[0] - hue).abs() < 1e-4, "{rgb:?} -> {hsv:?}");
            let back = hsv_to_rgb(hsv[0], hsv[1], hsv[2]);
            for c in 0..3 {
                assert!((back[c] - rgb[c]).abs() < 1e-4);
            }
        }
        assert_eq!(hsv_to_rgb(0.0, 0.0, 0.5), [0.5, 0.5, 0.5]);
        let gray = rgb_to_hsv(0.25, 0.25, 0.25);
        assert_eq!(gray, [0.0, 0.0, 0.25]);
    }

    #[test]
    fn hex_roundtrip_and_validation() {
        assert_eq!(format_hex([1.0, 0.0, 0.0], None), "#FF0000");
        assert_eq!(format_hex([0.0, 0.5, 1.0], Some(0.5)), "#0080FF80");
        let parsed = parse_hex("#336699").unwrap();
        assert!((parsed[0] - 0.2).abs() < 1e-3);
        assert!((parsed[1] - 0.4).abs() < 1e-3);
        assert!((parsed[2] - 0.6).abs() < 1e-3);
        assert_eq!(parsed[3], 1.0);
        let with_alpha = parse_hex("33669980").unwrap();
        assert!((with_alpha[3] - 128.0 / 255.0).abs() < 1e-3);
        assert!(parse_hex("#12345").is_err());
        assert!(parse_hex("#GGGGGG").is_err());
        assert!(parse_component("-1").is_err());
        assert!(parse_component("256").is_err());
        assert_eq!(parse_component("255").unwrap(), 1.0);
    }

    #[test]
    fn option_colors_alpha_support_matches_settings() {
        assert!(!ColorTarget::OptionColor("CrosshairColor").supports_alpha());
        assert!(!ColorTarget::OptionColor("SkyLightColor").supports_alpha());
        assert!(!ColorTarget::OptionColor("WireframeColor").supports_alpha());
        assert!(ColorTarget::OptionColor("BackgroundColor").supports_alpha());
        assert!(ColorTarget::OptionColor("HitboxFaceColor").supports_alpha());
        assert!(!ColorTarget::Background.supports_alpha());
    }

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("models")
            .join(name)
            .join(format!("{name}.mdl"))
    }

    #[test]
    fn picker_updates_scene_and_option_colors_and_cancel_restores() {
        let mut s = ShellState::default();
        assert!(s.open_path(fixture("basic")));
        let original_bg = s.app.active_asset().unwrap().scene.background_color;
        open_background_color_picker(&mut s);
        assert!(s.color_picker.is_some());
        {
            let picker = s.color_picker.as_mut().unwrap();
            picker.h = 120.0;
            picker.s = 1.0;
            picker.v = 1.0;
        }
        apply_live(&mut s);
        let bg = s.app.active_asset().unwrap().scene.background_color;
        assert!(
            (bg[0] - 0.0).abs() < 1e-4 && (bg[1] - 1.0).abs() < 1e-4 && (bg[2] - 0.0).abs() < 1e-4
        );
        assert_eq!(s.fields["color_picker_hex"].text, "#00FF00");
        assert_eq!(s.fields["color_picker_g"].text, "255");

        let result = apply_color_picker_field(&mut s, "color_picker_hex", "#336699").unwrap();
        assert!(result.is_ok(), "{result:?}");
        let bg = s.app.active_asset().unwrap().scene.background_color;
        assert!(
            (bg[0] - 0.2).abs() < 0.01 && (bg[1] - 0.4).abs() < 0.01 && (bg[2] - 0.6).abs() < 0.01
        );
        assert!(
            apply_color_picker_field(&mut s, "color_picker_hex", "#12")
                .unwrap()
                .is_err()
        );
        let r = apply_color_picker_field(&mut s, "color_picker_r", "255").unwrap();
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(s.fields["color_picker_hex"].text, "#FF6699");
        assert!(
            apply_color_picker_field(&mut s, "color_picker_g", "300")
                .unwrap()
                .is_err()
        );

        reset_color_picker(&mut s);
        let reset = s.app.active_asset().unwrap().scene.background_color;
        let default = SceneState::default().background_color;
        for c in 0..4 {
            assert!((reset[c] - default[c]).abs() < 1e-5);
        }
        cancel_color_picker(&mut s);
        let restored = s.app.active_asset().unwrap().scene.background_color;
        for c in 0..4 {
            assert!((restored[c] - original_bg[c]).abs() < 1e-6);
        }
        assert!(s.color_picker.is_none());

        open_ground_color_picker(&mut s);
        {
            let picker = s.color_picker.as_mut().unwrap();
            picker.h = 0.0;
            picker.s = 1.0;
            picker.v = 1.0;
        }
        apply_live(&mut s);
        assert_eq!(
            s.app.active_asset().unwrap().scene.ground_color,
            [255, 0, 0]
        );
        confirm_color_picker(&mut s);
        assert!(s.color_picker.is_none());

        open_light_color_picker(&mut s);
        {
            let picker = s.color_picker.as_mut().unwrap();
            picker.h = 240.0;
            picker.s = 1.0;
            picker.v = 1.0;
        }
        apply_live(&mut s);
        let light = s.app.active_asset().unwrap().scene.sky_light.color;
        assert!(light.x.abs() < 1e-4 && light.y.abs() < 1e-4 && (light.z - 1.0).abs() < 1e-4);
        cancel_color_picker(&mut s);

        options::open_options(&mut s);
        let original_option =
            options::get_color(&s.options.as_ref().unwrap().colors, "BackgroundColor");
        open_option_color_picker(&mut s, "BackgroundColor");
        assert!(s.color_picker.as_ref().unwrap().target.supports_alpha());
        {
            let picker = s.color_picker.as_mut().unwrap();
            picker.h = 0.0;
            picker.s = 1.0;
            picker.v = 1.0;
            picker.a = 0.5;
        }
        apply_live(&mut s);
        let draft = options::get_color(&s.options.as_ref().unwrap().colors, "BackgroundColor");
        assert!((draft[0] - 1.0).abs() < 1e-4 && (draft[3] - 0.5).abs() < 1e-4);
        cancel_color_picker(&mut s);
        let restored = options::get_color(&s.options.as_ref().unwrap().colors, "BackgroundColor");
        for c in 0..4 {
            assert!((restored[c] - original_option[c]).abs() < 1e-6);
        }
    }
}
