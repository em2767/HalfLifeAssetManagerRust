//! Studio control flags <-> text helpers (mirrors `ControlToString` family).

use crate::flags::*;

pub fn control_to_string(control: i32) -> Option<&'static str> {
    Some(match control {
        STUDIO_X => "X",
        STUDIO_Y => "Y",
        STUDIO_Z => "Z",
        STUDIO_XR => "XR",
        STUDIO_YR => "YR",
        STUDIO_ZR => "ZR",
        STUDIO_LX => "LX",
        STUDIO_LY => "LY",
        STUDIO_LZ => "LZ",
        STUDIO_AX => "AX",
        STUDIO_AY => "AY",
        STUDIO_AZ => "AZ",
        STUDIO_AXR => "AXR",
        STUDIO_AYR => "AYR",
        STUDIO_AZR => "AZR",
        _ => return None,
    })
}

pub fn control_to_string_description(control: i32) -> Option<&'static str> {
    Some(match control {
        STUDIO_X => {
            "Sequence motiontype flag: Zeroes out movement in the X axis\nBone controller type flag: Sets X offset"
        }
        STUDIO_Y => {
            "Sequence motiontype flag: Zeroes out movement in the Y axis\nBone controller type flag: Sets Y offset"
        }
        STUDIO_Z => {
            "Sequence motiontype flag: Zeroes out movement in the Z axis\nBone controller type flag: Sets Z offset"
        }
        STUDIO_XR => {
            "Bone controller type flag: Sets X rotation\nSequence blendtype: Controls blending range clamping in the X axis"
        }
        STUDIO_YR => {
            "Bone controller type flag: Sets Y rotation\nSequence blendtype: Controls blending range clamping in the Y axis"
        }
        STUDIO_ZR => {
            "Bone controller type flag: Sets Z rotation\nSequence blendtype: Controls blending range clamping in the Z axis"
        }
        STUDIO_LX => {
            "StudioMdl Compiler flag: Sets the sequence's last frame's X axis position to the first frame's position"
        }
        STUDIO_LY => {
            "StudioMdl Compiler flag: Sets the sequence's last frame's Y axis position to the first frame's position"
        }
        STUDIO_LZ => {
            "StudioMdl Compiler flag: Sets the sequence's last frame's Z axis position to the first frame's position"
        }
        STUDIO_AX => {
            "StudioMdl Compiler flag: Extract relative movement distance between the first and current frame in the X axis (Unused)"
        }
        STUDIO_AY => {
            "StudioMdl Compiler flag: Extract relative movement distance between the first and current frame in the Y axis (Unused)"
        }
        STUDIO_AZ => {
            "StudioMdl Compiler flag: Extract relative movement distance between the first and current frame in the Z axis (Unused)"
        }
        STUDIO_AXR => {
            "StudioMdl Compiler flag: Extract relative rotation distance between the first and current frame around the X axis (Unused)"
        }
        STUDIO_AYR => {
            "StudioMdl Compiler flag: Extract relative rotation distance between the first and current frame around the Y axis (Unused)"
        }
        STUDIO_AZR => {
            "StudioMdl Compiler flag: Extract relative rotation distance between the first and current frame around the Z axis (Unused)"
        }
        _ => return None,
    })
}

pub fn string_to_control(text: &str) -> Option<i32> {
    const TABLE: [(&str, i32); 15] = [
        ("X", STUDIO_X),
        ("Y", STUDIO_Y),
        ("Z", STUDIO_Z),
        ("XR", STUDIO_XR),
        ("YR", STUDIO_YR),
        ("ZR", STUDIO_ZR),
        ("LX", STUDIO_LX),
        ("LY", STUDIO_LY),
        ("LZ", STUDIO_LZ),
        ("AX", STUDIO_AX),
        ("AY", STUDIO_AY),
        ("AZ", STUDIO_AZ),
        ("AXR", STUDIO_AXR),
        ("AYR", STUDIO_AYR),
        ("AZR", STUDIO_AZR),
    ];
    TABLE
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(text))
        .map(|(_, value)| *value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_roundtrip() {
        for value in [STUDIO_X, STUDIO_ZR, STUDIO_LX, STUDIO_AZ, STUDIO_AZR] {
            let name = control_to_string(value).expect("known control");
            assert_eq!(string_to_control(name), Some(value));
            assert!(string_to_control(&name.to_ascii_lowercase()) == Some(value));
        }
        assert_eq!(control_to_string(0), None);
        assert_eq!(string_to_control("nope"), None);
    }
}
