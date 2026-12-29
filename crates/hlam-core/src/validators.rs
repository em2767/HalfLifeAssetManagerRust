//! Field validators ported from the legacy unique-name validators and byte-length validator.

use crate::editable::EditableStudioModel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationState {
    Acceptable,
    Invalid,
}

/// `qt::ByteLengthValidator::validate`: UTF-8 byte length must not exceed `max_byte_length`.
pub fn validate_byte_length(text: &str, max_byte_length: usize) -> ValidationState {
    if text.len() > max_byte_length {
        ValidationState::Invalid
    } else {
        ValidationState::Acceptable
    }
}

/// `qt::ByteLengthValidator::fixup`: truncates at a UTF-8 character boundary without exceeding
/// `max_byte_length` bytes.
pub fn fixup_byte_length(text: &str, max_byte_length: usize) -> String {
    let bytes = text.as_bytes();
    if bytes.len() <= max_byte_length {
        return text.to_string();
    }
    let mut truncate_at = 0usize;
    let mut i = max_byte_length;
    while i > 0 {
        if bytes.get(i).is_some_and(|byte| byte & 0xC0 != 0x80) {
            truncate_at = i;
            break;
        }
        i -= 1;
    }
    String::from_utf8_lossy(&bytes[..truncate_at]).into_owned()
}

/// Legacy `UniqueAttachmentNameValidator::IsUnique` (empty names are always valid).
pub fn is_unique_attachment_name(
    model: &EditableStudioModel,
    current_index: usize,
    text: &str,
) -> bool {
    if text.is_empty() {
        return true;
    }
    for (i, attachment) in model.attachments.iter().enumerate() {
        if i != current_index && attachment.name == text {
            return false;
        }
    }
    true
}

pub fn is_unique_bone_name(model: &EditableStudioModel, current_index: usize, text: &str) -> bool {
    for (i, bone) in model.bones.iter().enumerate() {
        if i != current_index && bone.name == text {
            return false;
        }
    }
    true
}

/// Legacy `UniqueTextureNameValidator::IsUnique` (rejects empty or untrimmed names).
pub fn is_unique_texture_name(
    model: &EditableStudioModel,
    current_index: usize,
    text: &str,
) -> bool {
    if text.trim() != text || text.is_empty() {
        return false;
    }
    for (i, texture) in model.textures.iter().enumerate() {
        if i != current_index && texture.name == text {
            return false;
        }
    }
    true
}

/// Legacy `UniqueModelNameValidator::IsUnique` (mirrors the legacy loop shape: skips the current
/// body part index, then compares model indices across the remaining body parts).
pub fn is_unique_model_name(
    model: &EditableStudioModel,
    current_body_part_index: usize,
    current_index: usize,
    text: &str,
) -> bool {
    for (i, bodypart) in model.bodyparts.iter().enumerate() {
        if i != current_body_part_index {
            for (j, submodel) in bodypart.models.iter().enumerate() {
                if j != current_index && submodel.name == text {
                    return false;
                }
            }
        }
    }
    true
}

/// Combined validator mirroring `BaseUniqueNameValidator::validate`.
pub fn validate_byte_length_and(
    text: &str,
    max_byte_length: usize,
    is_unique: bool,
) -> ValidationState {
    if validate_byte_length(text, max_byte_length) != ValidationState::Acceptable {
        return ValidationState::Invalid;
    }
    if !is_unique {
        return ValidationState::Invalid;
    }
    ValidationState::Acceptable
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editable::{
        StudioAttachment, StudioBodypart, StudioBone, StudioSubModel, StudioTexture,
    };
    use crate::ids::BoneId;

    fn minimal_model() -> EditableStudioModel {
        let mut model = EditableStudioModel::new();
        model.bones.push(StudioBone {
            name: "root".to_string(),
            ..StudioBone::default()
        });
        model.bones.push(StudioBone {
            name: "spine".to_string(),
            ..StudioBone::default()
        });
        model.attachments.push(StudioAttachment {
            name: "a".to_string(),
            bone: BoneId(0),
            ..StudioAttachment::default()
        });
        model.textures.push(StudioTexture {
            name: "tex.bmp".to_string(),
            ..StudioTexture::default()
        });
        model.bodyparts.push(StudioBodypart {
            name: "body".to_string(),
            models: vec![StudioSubModel {
                name: "body".to_string(),
                ..StudioSubModel::default()
            }],
            ..StudioBodypart::default()
        });
        model
    }

    #[test]
    fn varchar_and_uniqueness_rules() {
        let model = minimal_model();
        assert_eq!(validate_byte_length("abc", 3), ValidationState::Acceptable);
        assert_eq!(validate_byte_length("abcd", 3), ValidationState::Invalid);
        assert_eq!(fixup_byte_length("abcd", 2), "ab");
        // Multibyte safety: "é" is 2 UTF-8 bytes; truncating at 3 bytes drops the last char.
        assert_eq!(fixup_byte_length("aé", 2), "a");
        assert!(!is_unique_bone_name(&model, 0, "spine"));
        assert!(is_unique_bone_name(&model, 0, "root"));
        assert!(is_unique_attachment_name(&model, 0, ""));
        assert!(is_unique_attachment_name(&model, 0, "b"));
        assert!(!is_unique_texture_name(&model, 0, " tex.bmp"));
        assert!(!is_unique_texture_name(&model, 0, ""));
        assert!(is_unique_texture_name(&model, 0, "other.bmp"));
        assert!(is_unique_model_name(&model, 0, 0, "x"));
    }
}
