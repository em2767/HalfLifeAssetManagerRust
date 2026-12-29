use std::path::{Path, PathBuf};

use hlam_app::AppState;
use hlam_assets::texture::indexed_to_rgba;
use hlam_render::RenderImage;
use serde_json::{Value, json};

use super::render;
use super::{Args, ToolContext, ToolDone, ToolError, done_json, ebranch, parse_image_format};

pub(super) fn handle(
    name: &str,
    app: &mut AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    match name {
        "render_view" => render::render_view(app, ctx, arguments),
        "render_views" => render::render_views(app, ctx, arguments),
        "view_get" => render::view_get(app, ctx, arguments),
        "view_set" => render::view_set(app, ctx, arguments),
        "export_texture" => export_texture(app, ctx, arguments),
        "export_uv_map" => export_uv_map(app, ctx, arguments),
        "export_qc" => export_qc(app, ctx, arguments),
        other => Err(ToolError::InvalidParams(format!("unknown tool `{other}`"))),
    }
}

fn recognized_format(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("png"),
        "bmp" => Some("bmp"),
        "jpg" | "jpeg" => Some("jpg"),
        "webp" => Some("webp"),
        _ => None,
    }
}

fn extension_is(fmt: &str, ext: &str) -> bool {
    let ext = ext.to_ascii_lowercase();
    match fmt {
        "jpg" => ext == "jpg" || ext == "jpeg",
        other => ext == other,
    }
}

/// Resolves an optional output image path inside the write root and the canonical format
/// (one of `png`, `bmp`, `jpg`, `webp`). An explicit `format` wins and adjusts the extension;
/// without it the path extension selects the format (missing extension becomes `.png`).
pub(crate) fn resolve_image_output(
    roots: &crate::paths::RootPolicy,
    raw_path: Option<&str>,
    format_arg: Option<&str>,
) -> Result<(Option<PathBuf>, String), ToolError> {
    let explicit = match format_arg {
        Some(raw) => Some(parse_image_format(raw)?),
        None => None,
    };
    let Some(raw_path) = raw_path else {
        return Ok((None, explicit.unwrap_or("png").to_string()));
    };
    let mut path = PathBuf::from(raw_path);
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_string());
    let format = if let Some(format) = explicit {
        match ext.as_deref() {
            Some(ext) if extension_is(format, ext) => {}
            Some(_) => {
                path.set_extension(format);
            }
            None => {
                let mut name = path.as_os_str().to_os_string();
                name.push(".");
                name.push(format);
                path = PathBuf::from(name);
            }
        }
        format.to_string()
    } else {
        match ext.as_deref() {
            Some(ext) => match recognized_format(ext) {
                Some(format) => format.to_string(),
                None => {
                    return Err(ToolError::InvalidParams(format!(
                        "unrecognized image extension '.{ext}'; pass `format` (png, bmp, jpg or webp)"
                    )));
                }
            },
            None => {
                let mut name = path.as_os_str().to_os_string();
                name.push(".png");
                path = PathBuf::from(name);
                "png".to_string()
            }
        }
    };
    let raw = path.to_string_lossy();
    let resolved = roots.write_path(&raw).map_err(ebranch)?;
    Ok((Some(resolved), format))
}

pub(crate) fn ensure_parent(path: &Path) -> Result<(), ToolError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|err| {
            ebranch(format!(
                "failed to create output folder {}: {err}",
                parent.display()
            ))
        })?;
    }
    Ok(())
}

fn write_encoded_image(image: &RenderImage, path: &Path, format: &str) -> Result<usize, ToolError> {
    let bytes = image.encode(format).map_err(ebranch)?;
    ensure_parent(path)?;
    std::fs::write(path, &bytes)
        .map_err(|err| ebranch(format!("failed to write {}: {err}", path.display())))?;
    Ok(bytes.len())
}

fn resize_nearest(image: &RenderImage, width: u32, height: u32) -> RenderImage {
    let mut out = RenderImage::new(width, height);
    for y in 0..height {
        let sy = ((y as f32 + 0.5) * image.height as f32 / height as f32)
            .floor()
            .min((image.height.saturating_sub(1)) as f32) as u32;
        for x in 0..width {
            let sx = ((x as f32 + 0.5) * image.width as f32 / width as f32)
                .floor()
                .min((image.width.saturating_sub(1)) as f32) as u32;
            out.set_pixel(x as i32, y as i32, image.get_pixel(sx, sy));
        }
    }
    out
}

fn export_texture(
    app: &AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id", "index", "path", "format", "scale"])?;
    let id = args.asset_id(app)?;
    let index = args.req_usize("index")?;
    let raw_path = args.req_string("path")?;
    let format_arg = args.opt_string("format")?;
    let scale = args.opt_f32("scale")?.unwrap_or(1.0);
    if !scale.is_finite() || !(0.05..=8.0).contains(&scale) {
        return Err(ebranch(format!(
            "scale must be between 0.05 and 8, got {scale}"
        )));
    }
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    let texture = asset.editable.textures.get(index).ok_or_else(|| {
        ebranch(format!(
            "texture index {index} is out of range (model has {} textures)",
            asset.editable.textures.len()
        ))
    })?;
    let (w, h, pixels) = indexed_to_rgba(&texture.data);
    let mut image = RenderImage {
        width: w.max(1),
        height: h.max(1),
        pixels,
    };
    let (path, format) = resolve_image_output(&ctx.roots, Some(&raw_path), format_arg.as_deref())?;
    let path = path.ok_or_else(|| ebranch("export path is required"))?;
    if (scale - 1.0).abs() > f32::EPSILON {
        let new_w = ((image.width as f32 * scale).round().max(1.0) as u32).clamp(1, 8192);
        let new_h = ((image.height as f32 * scale).round().max(1.0) as u32).clamp(1, 8192);
        image = resize_nearest(&image, new_w, new_h);
    }
    let bytes = write_encoded_image(&image, &path, &format)?;
    Ok(done_json(json!({
        "asset_id": id.0,
        "index": index,
        "path": path.display().to_string(),
        "format": format,
        "width": image.width,
        "height": image.height,
        "bytes": bytes,
    })))
}

fn export_uv_map(
    app: &AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(
        arguments,
        &["asset_id", "index", "path", "image_scale", "line_width"],
    )?;
    let id = args.asset_id(app)?;
    let index = args.req_usize("index")?;
    let raw_path = args.req_string("path")?;
    let image_scale = args.opt_f32("image_scale")?.unwrap_or(1.0);
    let line_width = args.opt_f32("line_width")?.unwrap_or(1.0);
    if !image_scale.is_finite() || !(0.5..=8.0).contains(&image_scale) {
        return Err(ebranch(format!(
            "image_scale must be between 0.5 and 8, got {image_scale}"
        )));
    }
    if !line_width.is_finite() || !(0.5..=20.0).contains(&line_width) {
        return Err(ebranch(format!(
            "line_width must be between 0.5 and 20, got {line_width}"
        )));
    }
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    let image = hlam_app::render_views::build_uv_map_image(asset, index, image_scale, line_width)
        .ok_or_else(|| {
        ebranch(format!(
            "texture index {index} is out of range (model has {} textures)",
            asset.editable.textures.len()
        ))
    })?;
    let (path, format) = resolve_image_output(&ctx.roots, Some(&raw_path), None)?;
    let path = path.ok_or_else(|| ebranch("export path is required"))?;
    let bytes = write_encoded_image(&image, &path, &format)?;
    Ok(done_json(json!({
        "asset_id": id.0,
        "index": index,
        "path": path.display().to_string(),
        "format": format,
        "width": image.width,
        "height": image.height,
        "bytes": bytes,
    })))
}

fn export_qc(
    app: &AppState,
    ctx: &mut ToolContext,
    arguments: Option<&Value>,
) -> Result<ToolDone, ToolError> {
    let mut args = Args::new(arguments, &["asset_id", "path"])?;
    let id = args.asset_id(app)?;
    let path_arg = args.opt_string("path")?;
    let asset = app.asset(id).ok_or_else(|| ebranch("unknown asset"))?;
    let qc = hlam_core::qc::generate_qc_data(&asset.editable);
    if let Some(raw) = path_arg {
        let path = ctx.roots.write_path(&raw).map_err(ebranch)?;
        ensure_parent(&path)?;
        std::fs::write(&path, qc.as_bytes())
            .map_err(|err| ebranch(format!("failed to write {}: {err}", path.display())))?;
        Ok(done_json(json!({
            "asset_id": id.0,
            "path": path.display().to_string(),
            "bytes": qc.len(),
        })))
    } else {
        Ok(done_json(json!({
            "asset_id": id.0,
            "qc": qc,
        })))
    }
}
