//! Field validators and numeric range parsing for editing UX (T6.11).

use glam::Vec3;
use hlam_core::editable::EditableStudioModel;
use hlam_core::flags::{
    MAX_ATTACHMENT_NAME_BYTES, MAX_BONE_NAME_BYTES, MAX_MODEL_NAME_BYTES, MAX_TEXTURE_NAME_BYTES,
};
use hlam_core::validators::{
    ValidationState, is_unique_attachment_name, is_unique_bone_name, is_unique_model_name,
    is_unique_texture_name, validate_byte_length_and,
};

pub fn validate_range_f32(value: f32, min: f32, max: f32) -> bool {
    value.is_finite() && value >= min && value <= max
}

pub fn parse_f32_in_range(text: &str, min: f32, max: f32, field: &str) -> Result<f32, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} is required"));
    }
    let value: f32 = trimmed
        .parse()
        .map_err(|_| format!("{field} must be a number"))?;
    if !value.is_finite() {
        return Err(format!("{field} must be a finite number"));
    }
    if value < min || value > max {
        return Err(format!("{field} must be between {min} and {max}"));
    }
    Ok(value)
}

pub fn parse_i32_in_range(text: &str, min: i32, max: i32, field: &str) -> Result<i32, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} is required"));
    }
    let value: i32 = trimmed
        .parse()
        .map_err(|_| format!("{field} must be an integer"))?;
    if value < min || value > max {
        return Err(format!("{field} must be between {min} and {max}"));
    }
    Ok(value)
}

pub fn parse_i32_or_hex(text: &str, field: &str) -> Result<i32, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} is required"));
    }
    let (negative, digits) = if let Some(rest) = trimmed
        .strip_prefix("-0x")
        .or_else(|| trimmed.strip_prefix("-0X"))
    {
        (true, format!("0x{rest}"))
    } else if trimmed.starts_with("0x") || trimmed.starts_with("0X") {
        (false, trimmed.to_string())
    } else {
        return trimmed
            .parse::<i32>()
            .map_err(|_| format!("{field} must be an integer (decimal or 0x hex)"));
    };
    let _ = negative;
    let value = i64::from_str_radix(digits.trim_start_matches("0x").trim_start_matches("0X"), 16)
        .map_err(|_| format!("{field} must be an integer (decimal or 0x hex)"))?;
    if trimmed.starts_with('-') {
        let neg = -value;
        if neg < i64::from(i32::MIN) || neg > i64::from(i32::MAX) {
            return Err(format!("{field} is out of range"));
        }
        Ok(neg as i32)
    } else {
        if value < 0 || value > i64::from(i32::MAX) {
            return Err(format!("{field} is out of range"));
        }
        Ok(value as i32)
    }
}

pub fn parse_vec3_in_range(text: &str, min: f32, max: f32, field: &str) -> Result<Vec3, String> {
    let parts: Vec<&str> = text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 3 {
        return Err(format!("{field} must have three numbers (x, y, z)"));
    }
    let x = parse_f32_in_range(parts[0], min, max, &format!("{field} X"))?;
    let y = parse_f32_in_range(parts[1], min, max, &format!("{field} Y"))?;
    let z = parse_f32_in_range(parts[2], min, max, &format!("{field} Z"))?;
    Ok(Vec3::new(x, y, z))
}

pub fn validate_bone_name(
    model: &EditableStudioModel,
    index: usize,
    text: &str,
) -> Result<(), String> {
    let state = validate_byte_length_and(
        text,
        MAX_BONE_NAME_BYTES,
        is_unique_bone_name(model, index, text),
    );
    if state == ValidationState::Invalid {
        if text.len() > MAX_BONE_NAME_BYTES {
            return Err(format!(
                "Bone name must be at most {MAX_BONE_NAME_BYTES} bytes"
            ));
        }
        return Err("Bone name must be unique".to_string());
    }
    if text.is_empty() {
        return Err("Bone name is required".to_string());
    }
    Ok(())
}

pub fn validate_attachment_name(
    model: &EditableStudioModel,
    index: usize,
    text: &str,
) -> Result<(), String> {
    let state = validate_byte_length_and(
        text,
        MAX_ATTACHMENT_NAME_BYTES,
        is_unique_attachment_name(model, index, text),
    );
    if state == ValidationState::Invalid {
        if text.len() > MAX_ATTACHMENT_NAME_BYTES {
            return Err(format!(
                "Attachment name must be at most {MAX_ATTACHMENT_NAME_BYTES} bytes"
            ));
        }
        return Err("Attachment name must be unique".to_string());
    }
    Ok(())
}

pub fn validate_texture_name(
    model: &EditableStudioModel,
    index: usize,
    text: &str,
) -> Result<(), String> {
    if text.trim() != text || text.is_empty() {
        return Err("Texture name must be non-empty without outer whitespace".to_string());
    }
    if !is_unique_texture_name(model, index, text) {
        return Err("Texture name must be unique".to_string());
    }
    let state = validate_byte_length_and(text, MAX_TEXTURE_NAME_BYTES, true);
    if state == ValidationState::Invalid {
        return Err(format!(
            "Texture name must be at most {MAX_TEXTURE_NAME_BYTES} bytes"
        ));
    }
    Ok(())
}

pub fn validate_model_name(
    model: &EditableStudioModel,
    bodypart: usize,
    submodel: usize,
    text: &str,
) -> Result<(), String> {
    let state = validate_byte_length_and(
        text,
        MAX_MODEL_NAME_BYTES,
        is_unique_model_name(model, bodypart, submodel, text),
    );
    if state == ValidationState::Invalid {
        if text.len() > MAX_MODEL_NAME_BYTES {
            return Err(format!(
                "Model name must be at most {MAX_MODEL_NAME_BYTES} bytes"
            ));
        }
        return Err("Model name must be unique".to_string());
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn numeric_parsers_accept_ranges_and_report_errors() {
        assert_eq!(
            parse_f32_in_range(" 1.5 ", -10.0, 10.0, "FOV").unwrap(),
            1.5
        );
        assert!(
            parse_f32_in_range("", -10.0, 10.0, "FOV")
                .unwrap_err()
                .contains("required")
        );
        assert!(
            parse_f32_in_range("abc", -10.0, 10.0, "FOV")
                .unwrap_err()
                .contains("number")
        );
        assert!(
            parse_f32_in_range("nan", -10.0, 10.0, "FOV")
                .unwrap_err()
                .contains("finite")
        );
        assert!(
            parse_f32_in_range("20", -10.0, 10.0, "FOV")
                .unwrap_err()
                .contains("between -10 and 10")
        );
        assert_eq!(parse_i32_in_range("4", 0, 8, "Frames").unwrap(), 4);
        assert!(
            parse_i32_in_range("x", 0, 8, "Frames")
                .unwrap_err()
                .contains("integer")
        );
        assert!(
            parse_i32_in_range("9", 0, 8, "Frames")
                .unwrap_err()
                .contains("between")
        );
        assert_eq!(
            parse_vec3_in_range("1, 2 3", -5.0, 5.0, "Origin").unwrap(),
            Vec3::new(1.0, 2.0, 3.0)
        );
        assert!(
            parse_vec3_in_range("1 2", -5.0, 5.0, "Origin")
                .unwrap_err()
                .contains("three")
        );
        assert!(
            parse_vec3_in_range("1 2 9", -5.0, 5.0, "Origin")
                .unwrap_err()
                .contains("Origin Z")
        );
        assert_eq!(parse_i32_or_hex("0x20", "Flags").unwrap(), 0x20);
        assert_eq!(parse_i32_or_hex("-0x10", "Flags").unwrap(), -16);
        assert_eq!(parse_i32_or_hex("42", "Flags").unwrap(), 42);
        assert!(
            parse_i32_or_hex("xyz", "Flags")
                .unwrap_err()
                .contains("decimal or 0x hex")
        );
        assert!(
            parse_i32_or_hex("0xFFFFFFFFF", "Flags")
                .unwrap_err()
                .contains("out of range")
        );
    }
}
