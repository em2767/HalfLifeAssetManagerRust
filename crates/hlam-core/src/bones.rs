//! Bone transformation (`BoneTransformer`) and weighted skinning helpers.
//!
//! Ports the core legacy transformation path (`SetUpBones`, controllers, blends, motion
//! zeroing, Xash pose-parameter blending) plus sequence event frame helpers. Procedural/IK/jiggle
//! simulation is layered on top in `T3.3`/`T3.4` (no-op when the model has no such rules).

use glam::{Mat4, Quat, Vec3};

use crate::editable::{EditableStudioModel, StudioAnimation, StudioBone, StudioSequence};
use crate::extensions::{
    JIGGLE_BONE_SIZE, STUDIO_MAX_POSE_PARAMETERS, STUDIO_PROC_JIGGLE, STUDIO_SEQUENCE_BLEND_POSE,
    STUDIO_SEQUENCE_CYCLE_POSE,
};
use crate::flags::*;
use crate::format::MStudioAnimValue;
use crate::kind::StudioModelType;

pub const MAXSTUDIOBONES: usize = 128;

#[derive(Clone, Debug, Default)]
pub struct BoneTransformInfo {
    pub sequence_index: i32,
    pub frame: f32,
    pub scale: Vec3,
    pub blenders: [u8; SEQUENCE_BLEND_COUNT],
    pub controllers: [u8; CONTROLLER_COUNT],
    pub mouth: u8,
    pub time: f32,
    pub pose_parameters: [f32; STUDIO_MAX_POSE_PARAMETERS],
    pub pose_parameter_count: i32,
}

impl BoneTransformInfo {
    pub fn with_sequence(sequence_index: i32, frame: f32) -> Self {
        Self {
            sequence_index,
            frame,
            scale: Vec3::ONE,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug)]
struct TransformState {
    positions: [Vec3; MAXSTUDIOBONES],
    quaternions: [Quat; MAXSTUDIOBONES],
}

impl Default for TransformState {
    fn default() -> Self {
        Self {
            positions: [Vec3::ZERO; MAXSTUDIOBONES],
            quaternions: [Quat::IDENTITY; MAXSTUDIOBONES],
        }
    }
}

/// GLM `glm::quat(vec3 euler)` formula (intrinsic XYZ order / half angles).
pub fn quat_from_euler(angles: Vec3) -> Quat {
    let c = (angles * 0.5).map(f32::cos);
    let s = (angles * 0.5).map(f32::sin);
    Quat::from_xyzw(
        s.x * c.y * c.z - c.x * s.y * s.z,
        c.x * s.y * c.z + s.x * c.y * s.z,
        c.x * c.y * s.z - s.x * s.y * c.z,
        c.x * c.y * c.z + s.x * s.y * s.z,
    )
}

/// GLM `glm::slerp` (shortest path + near-identity linear interpolation).
pub fn slerp_quat(x: Quat, y: Quat, amount: f32) -> Quat {
    let mut z = y;
    let mut cos_theta = x.dot(y);
    if cos_theta < 0.0 {
        z = Quat::from_xyzw(-y.x, -y.y, -y.z, -y.w);
        cos_theta = -cos_theta;
    }
    if cos_theta > 1.0 - f32::EPSILON {
        let lerp = |a: f32, b: f32| a + (b - a) * amount;
        return Quat::from_xyzw(
            lerp(x.x, z.x),
            lerp(x.y, z.y),
            lerp(x.z, z.z),
            lerp(x.w, z.w),
        );
    }
    let angle = cos_theta.clamp(-1.0, 1.0).acos();
    let sin_angle = angle.sin();
    let wa = ((1.0 - amount) * angle).sin() / sin_angle;
    let wb = (amount * angle).sin() / sin_angle;
    Quat::from_xyzw(
        x.x * wa + z.x * wb,
        x.y * wa + z.y * wb,
        x.z * wa + z.z * wb,
        x.w * wa + z.w * wb,
    )
}

fn vector_compare(lhs: Vec3, rhs: Vec3) -> bool {
    (0..3).all(|i| (lhs[i] - rhs[i]).abs() <= EQUAL_EPSILON)
}

const EQUAL_EPSILON: f32 = 0.001;
const PI: f64 = std::f64::consts::PI;

fn anim_value(values: &[MStudioAnimValue], index: usize) -> Option<f32> {
    values.get(index).map(|value| f32::from(value.value()))
}

/// Legacy `ExtractAnimationValue(frame, animValue, scale, v1, v2)` over a safe slice.
pub fn extract_animation_value(frame: i32, values: &[MStudioAnimValue], scale: f32) -> (f32, f32) {
    let Some(first) = values.first() else {
        return (0.0, 0.0);
    };
    if first.total() == 1 && first.valid() == 1 {
        let value = anim_value(values, 1).unwrap_or(0.0) * scale;
        return (value, value);
    }
    let mut k = frame;
    let mut base = 0usize;
    let mut guard = 0usize;
    while i32::from(values.get(base).map_or(0, |v| v.total())) <= k {
        let Some(entry) = values.get(base) else {
            return (0.0, 0.0);
        };
        k -= i32::from(entry.total());
        base += usize::from(entry.valid()) + 1;
        let Some(next) = values.get(base) else {
            return (0.0, 0.0);
        };
        if next.total() == 0 {
            return (0.0, 0.0);
        }
        guard += 1;
        if guard > 100_000 {
            return (0.0, 0.0);
        }
    }
    let Some(entry) = values.get(base) else {
        return (0.0, 0.0);
    };
    let valid = i32::from(entry.valid());
    let total = i32::from(entry.total());
    if valid > k {
        let v1 = anim_value(values, base + 1 + k as usize).unwrap_or(0.0) * scale;
        let v2 = if valid > k + 1 {
            anim_value(values, base + 2 + k as usize).unwrap_or(0.0) * scale
        } else if total > k + 1 {
            v1
        } else {
            anim_value(values, base + usize::from(entry.valid()) + 2).unwrap_or(0.0) * scale
        };
        (v1, v2)
    } else {
        let v1 = anim_value(values, base + usize::from(entry.valid())).unwrap_or(0.0) * scale;
        let v2 = if total > k + 1 {
            v1
        } else {
            anim_value(values, base + usize::from(entry.valid()) + 2).unwrap_or(0.0) * scale
        };
        (v1, v2)
    }
}

pub fn extract_animation_value_single(frame: i32, values: &[MStudioAnimValue], scale: f32) -> f32 {
    let Some(first) = values.first() else {
        return 0.0;
    };
    if first.total() == 1 && first.valid() == 1 {
        return anim_value(values, 1).unwrap_or(0.0) * scale;
    }
    let mut k = frame;
    let mut base = 0usize;
    let mut guard = 0usize;
    while i32::from(values.get(base).map_or(0, |v| v.total())) <= k {
        let Some(entry) = values.get(base) else {
            return 0.0;
        };
        k -= i32::from(entry.total());
        base += usize::from(entry.valid()) + 1;
        let Some(next) = values.get(base) else {
            return 0.0;
        };
        if next.total() == 0 {
            return 0.0;
        }
        guard += 1;
        if guard > 100_000 {
            return 0.0;
        }
    }
    let Some(entry) = values.get(base) else {
        return 0.0;
    };
    let valid = i32::from(entry.valid());
    let index = if valid > k {
        base + 1 + k as usize
    } else {
        base + usize::from(entry.valid())
    };
    anim_value(values, index).unwrap_or(0.0) * scale
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
struct JiggleState {
    last_update: f32,
    base_pos: Vec3,
    base_last_pos: Vec3,
    base_vel: Vec3,
    base_accel: Vec3,
    tip_pos: Vec3,
    tip_vel: Vec3,
    tip_accel: Vec3,
    last_boing_pos: Vec3,
    boing_dir: Vec3,
    boing_vel_dir: Vec3,
    boing_speed: f32,
    boing_time: f32,
}

#[derive(Clone, Debug)]
pub struct BoneTransformer {
    transform_states: [TransformState; 4],
    bone_transform: [Mat4; MAXSTUDIOBONES],
    jiggle_model_ptr: usize,
    #[allow(dead_code)]
    jiggle_data: [JiggleState; MAXSTUDIOBONES],
    jiggle_data_valid: [bool; MAXSTUDIOBONES],
    #[allow(dead_code)]
    jiggle_transforms: [Mat4; MAXSTUDIOBONES],
    jiggle_updated_this_frame: [bool; MAXSTUDIOBONES],
    last_jiggle_time: f32,
}

impl Default for BoneTransformer {
    fn default() -> Self {
        Self::new()
    }
}

impl BoneTransformer {
    pub fn new() -> Self {
        Self {
            transform_states: std::array::from_fn(|_| TransformState::default()),
            bone_transform: [Mat4::IDENTITY; MAXSTUDIOBONES],
            jiggle_model_ptr: 0,
            jiggle_data: std::array::from_fn(|_| JiggleState {
                boing_dir: Vec3::new(0.0, 0.0, 1.0),
                ..JiggleState::default()
            }),
            jiggle_data_valid: [false; MAXSTUDIOBONES],
            jiggle_transforms: [Mat4::IDENTITY; MAXSTUDIOBONES],
            jiggle_updated_this_frame: [false; MAXSTUDIOBONES],
            last_jiggle_time: -1.0,
        }
    }

    pub fn bone_matrices(&self) -> &[Mat4; MAXSTUDIOBONES] {
        &self.bone_transform
    }

    fn calculate_bone_adjust(
        studio_model: &EditableStudioModel,
        transform_info: &BoneTransformInfo,
    ) -> [f32; MAXSTUDIOCONTROLLERS] {
        let mut bone_adjust = [0.0f32; MAXSTUDIOCONTROLLERS];
        for (j, bone_controller) in studio_model.bone_controllers.iter().enumerate() {
            if j >= MAXSTUDIOCONTROLLERS {
                break;
            }
            let i = bone_controller.index;
            let value: f32 = if (0..=3).contains(&i) {
                let controller_value = f32::from(transform_info.controllers[i as usize]);
                if bone_controller.type_ & STUDIO_RLOOP != 0 {
                    controller_value * (360.0 / 256.0) + bone_controller.start
                } else {
                    let mut v = (controller_value / 255.0).clamp(0.0, 1.0);
                    v = (1.0 - v) * bone_controller.start + v * bone_controller.end;
                    v
                }
            } else {
                let mut v = (f32::from(transform_info.mouth) / 64.0).min(1.0);
                v = (1.0 - v) * bone_controller.start + v * bone_controller.end;
                v
            };
            match bone_controller.type_ & STUDIO_TYPES {
                STUDIO_XR | STUDIO_YR | STUDIO_ZR => {
                    bone_adjust[j] = value * (PI as f32 / 180.0);
                }
                STUDIO_X | STUDIO_Y | STUDIO_Z => {
                    bone_adjust[j] = value;
                }
                _ => {}
            }
        }
        bone_adjust
    }

    fn calculate_bone_quaternion(
        frame: i32,
        s: f32,
        bone: &StudioBone,
        anim: &StudioAnimation,
        bone_adjust: &[f32; MAXSTUDIOCONTROLLERS],
    ) -> Quat {
        let mut angle1 = Vec3::ZERO;
        let mut angle2 = Vec3::ZERO;
        for j in 0..3 {
            let axis = &bone.axes[j + 3];
            if anim.data[j + 3].is_empty() {
                angle1[j] = axis.value;
                angle2[j] = axis.value;
            } else {
                let (v1, v2) = extract_animation_value(frame, &anim.data[j + 3], 1.0);
                angle1[j] = axis.value + v1 * axis.scale;
                angle2[j] = axis.value + v2 * axis.scale;
            }
            if let Some(controller) = axis.controller
                && controller.index() < MAXSTUDIOCONTROLLERS
            {
                let adjust = bone_adjust[controller.index()];
                angle1[j] += adjust;
                angle2[j] += adjust;
            }
        }
        if !vector_compare(angle1, angle2) {
            slerp_quat(quat_from_euler(angle1), quat_from_euler(angle2), s)
        } else {
            quat_from_euler(angle1)
        }
    }

    fn calculate_bone_position(
        frame: i32,
        s: f32,
        bone: &StudioBone,
        anim: &StudioAnimation,
        bone_adjust: &[f32; MAXSTUDIOCONTROLLERS],
    ) -> Vec3 {
        let mut pos = Vec3::ZERO;
        for j in 0..3 {
            let axis = &bone.axes[j];
            pos[j] = axis.value;
            if !anim.data[j].is_empty() {
                let values = &anim.data[j];
                // Exact port of legacy CalculateBonePosition's stream walk.
                let mut k = frame;
                let mut base = 0usize;
                let mut guard = 0usize;
                while i32::from(values.get(base).map_or(0, |v| v.total())) <= k {
                    let Some(entry) = values.get(base) else {
                        break;
                    };
                    k -= i32::from(entry.total());
                    base += usize::from(entry.valid()) + 1;
                    guard += 1;
                    if values.get(base).is_none() || guard > 100_000 {
                        break;
                    }
                }
                let value = values.get(base).and_then(|entry| {
                    let valid = i32::from(entry.valid());
                    let total = i32::from(entry.total());
                    if valid > k {
                        let idx = base + 1 + k as usize;
                        let v1 = anim_value(values, idx)?;
                        if valid > k + 1 {
                            let v2 = anim_value(values, idx + 1)?;
                            Some(v1 * (1.0 - s) + s * v2)
                        } else {
                            Some(v1)
                        }
                    } else if total <= k + 1 {
                        let v1 = anim_value(values, base + usize::from(entry.valid()))?;
                        let v2 = anim_value(values, base + usize::from(entry.valid()) + 2)?;
                        Some(v1 * (1.0 - s) + s * v2)
                    } else {
                        anim_value(values, base + usize::from(entry.valid()))
                    }
                });
                if let Some(value) = value {
                    pos[j] += value * axis.scale;
                }
            }
            if let Some(controller) = axis.controller
                && controller.index() < MAXSTUDIOCONTROLLERS
            {
                pos[j] += bone_adjust[controller.index()];
            }
        }
        pos
    }

    fn calculate_rotations(
        studio_model: &EditableStudioModel,
        transform_info: &BoneTransformInfo,
        sequence: &StudioSequence,
        anims: &[StudioAnimation],
        transform_state: &mut TransformState,
    ) {
        let frame = transform_info.frame as i32;
        let s = transform_info.frame - frame as f32;
        let bone_adjust = Self::calculate_bone_adjust(studio_model, transform_info);
        for (i, bone) in studio_model.bones.iter().enumerate() {
            if i >= MAXSTUDIOBONES {
                break;
            }
            let anim = anims.get(i).cloned().unwrap_or_default();
            transform_state.quaternions[i] =
                Self::calculate_bone_quaternion(frame, s, bone, &anim, &bone_adjust);
            transform_state.positions[i] =
                Self::calculate_bone_position(frame, s, bone, &anim, &bone_adjust);
        }
        if sequence.motion_bone >= 0 && (sequence.motion_bone as usize) < MAXSTUDIOBONES {
            let index = sequence.motion_bone as usize;
            if sequence.motion_type & STUDIO_X != 0 {
                transform_state.positions[index].x = 0.0;
            }
            if sequence.motion_type & STUDIO_Y != 0 {
                transform_state.positions[index].y = 0.0;
            }
            if sequence.motion_type & STUDIO_Z != 0 {
                transform_state.positions[index].z = 0.0;
            }
        }
    }

    fn slerp_bones(
        studio_model: &EditableStudioModel,
        s: f32,
        from_state: &TransformState,
        to_state: &mut TransformState,
    ) {
        let s = s.clamp(0.0, 1.0);
        let s1 = 1.0 - s;
        for i in 0..studio_model.bones.len().min(MAXSTUDIOBONES) {
            to_state.quaternions[i] =
                slerp_quat(to_state.quaternions[i], from_state.quaternions[i], s);
            to_state.positions[i] = to_state.positions[i] * s1 + from_state.positions[i] * s;
        }
    }

    fn get_blend_value(
        studio_model: &EditableStudioModel,
        transform_info: &BoneTransformInfo,
        sequence: &StudioSequence,
        local_index: usize,
    ) -> f32 {
        if studio_model.model_type != StudioModelType::Xash {
            let value = if local_index == 0 {
                transform_info.blenders[0]
            } else {
                transform_info.blenders[1]
            };
            return f32::from(value) / 255.0;
        }
        let pose_count = transform_info
            .pose_parameter_count
            .clamp(0, STUDIO_MAX_POSE_PARAMETERS as i32) as usize;
        if pose_count == 0 {
            let value = if local_index == 0 {
                transform_info.blenders[0]
            } else {
                transform_info.blenders[1]
            };
            return f32::from(value) / 255.0;
        }
        let blend_data = &sequence.blend_data[local_index.min(1)];
        if sequence.flags & STUDIO_SEQUENCE_BLEND_POSE != 0 {
            let pose_index = blend_data.type_;
            if pose_index < 0
                || pose_index as usize >= pose_count
                || pose_index as usize >= studio_model.pose_parameters.len()
            {
                return 0.0;
            }
            let pose = &studio_model.pose_parameters[pose_index as usize];
            if pose.end == pose.start {
                return 0.0;
            }
            let mut value = transform_info.pose_parameters[pose_index as usize].clamp(0.0, 1.0);
            if pose.loop_ != 0.0 {
                let mut actual = pose.start + value * (pose.end - pose.start);
                let wrap = (pose.start + pose.end) * 0.5 + pose.loop_ * 0.5;
                let shift = pose.loop_ - wrap;
                actual -= pose.loop_ * ((actual + shift) / pose.loop_).floor();
                value = (actual - pose.start) / (pose.end - pose.start);
            }
            let local_start = (blend_data.start - pose.start) / (pose.end - pose.start);
            let local_end = (blend_data.end - pose.start) / (pose.end - pose.start);
            if local_end == local_start {
                return 0.0;
            }
            return ((value - local_start) / (local_end - local_start)).clamp(0.0, 1.0);
        }
        if local_index < pose_count {
            return transform_info.pose_parameters[local_index].clamp(0.0, 1.0);
        }
        0.0
    }

    /// Mirror of legacy `BoneTransformer::SetUpBones`.
    pub fn set_up_bones(
        &mut self,
        studio_model: &EditableStudioModel,
        transform_info: &BoneTransformInfo,
    ) -> &[Mat4; MAXSTUDIOBONES] {
        let mut sequence_index = transform_info.sequence_index;
        if sequence_index != -1
            && (sequence_index < -1 || sequence_index as usize >= studio_model.sequences.len())
        {
            sequence_index = 0;
        }
        let empty_sequence = StudioSequence::default();
        let sequence = if sequence_index != -1 {
            studio_model
                .sequences
                .get(sequence_index as usize)
                .unwrap_or(&empty_sequence)
        } else {
            &empty_sequence
        };
        let mut frame = transform_info.frame;

        // Xash models can use a pose parameter as the sequence cycle.
        if studio_model.model_type == StudioModelType::Xash
            && sequence_index != -1
            && (sequence.flags & STUDIO_SEQUENCE_CYCLE_POSE) != 0
            && (sequence_index as usize) < studio_model.extended_data.sequences.len()
        {
            let pose_index = studio_model.extended_data.sequences[sequence_index as usize]
                .cycle_pose_index as i32;
            if pose_index >= 0 && pose_index < transform_info.pose_parameter_count {
                let max_frames = (sequence.num_frames - 1).max(0) as f32;
                frame = transform_info.pose_parameters[pose_index as usize].clamp(0.0, 1.0)
                    * max_frames;
            }
        }

        let mut info = transform_info.clone();
        info.sequence_index = sequence_index;
        info.frame = frame;

        let blend_value0 = Self::get_blend_value(studio_model, &info, sequence, 0);
        let blend_value1 = Self::get_blend_value(studio_model, &info, sequence, 1);

        let blend_count = sequence.animation_blends.len();
        if blend_count == 9 {
            let blend_x = f64::from(blend_value0);
            let blend_y = f64::from(blend_value1);
            let (interpolant_x, interpolant_y);
            if blend_x > 0.5 {
                interpolant_x = (blend_x - 0.5) * 2.0;
                if blend_y > 0.5 {
                    interpolant_y = (blend_y - 0.5) * 2.0;
                    let blends = &sequence.animation_blends;
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[4],
                        &mut self.transform_states[0],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[5],
                        &mut self.transform_states[1],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[7],
                        &mut self.transform_states[2],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[8],
                        &mut self.transform_states[3],
                    );
                } else {
                    interpolant_y = blend_y * 2.0;
                    let blends = &sequence.animation_blends;
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[1],
                        &mut self.transform_states[0],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[2],
                        &mut self.transform_states[1],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[4],
                        &mut self.transform_states[2],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[5],
                        &mut self.transform_states[3],
                    );
                }
            } else {
                interpolant_x = blend_x * 2.0;
                if blend_y <= 0.5 {
                    interpolant_y = blend_y * 2.0;
                    let blends = &sequence.animation_blends;
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[0],
                        &mut self.transform_states[0],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[1],
                        &mut self.transform_states[1],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[3],
                        &mut self.transform_states[2],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[4],
                        &mut self.transform_states[3],
                    );
                } else {
                    interpolant_y = (blend_y - 0.5) * 2.0;
                    let blends = &sequence.animation_blends;
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[3],
                        &mut self.transform_states[0],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[4],
                        &mut self.transform_states[1],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[6],
                        &mut self.transform_states[2],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[7],
                        &mut self.transform_states[3],
                    );
                }
            }
            let (s0, s1) = (
                self.transform_states[1].clone(),
                self.transform_states[0].clone(),
            );
            Self::slerp_bones(
                studio_model,
                interpolant_x as f32,
                &s0,
                &mut self.transform_states[0],
            );
            let _ = s1;
            let (s3, s2) = (
                self.transform_states[3].clone(),
                self.transform_states[2].clone(),
            );
            Self::slerp_bones(
                studio_model,
                interpolant_x as f32,
                &s3,
                &mut self.transform_states[2],
            );
            let _ = s2;
            let (s2, s0) = (
                self.transform_states[2].clone(),
                self.transform_states[0].clone(),
            );
            Self::slerp_bones(
                studio_model,
                interpolant_y as f32,
                &s2,
                &mut self.transform_states[0],
            );
            let _ = s0;
        } else if blend_count > 0 {
            let blends = &sequence.animation_blends;
            Self::calculate_rotations(
                studio_model,
                &info,
                sequence,
                &blends[0],
                &mut self.transform_states[0],
            );
            if blend_count > 1 {
                Self::calculate_rotations(
                    studio_model,
                    &info,
                    sequence,
                    &blends[1],
                    &mut self.transform_states[1],
                );
                let from = self.transform_states[1].clone();
                Self::slerp_bones(
                    studio_model,
                    blend_value0,
                    &from,
                    &mut self.transform_states[0],
                );
                if blends[0].len() == 4 && blend_count > 3 {
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[2],
                        &mut self.transform_states[2],
                    );
                    Self::calculate_rotations(
                        studio_model,
                        &info,
                        sequence,
                        &blends[3],
                        &mut self.transform_states[3],
                    );
                    let from = self.transform_states[3].clone();
                    Self::slerp_bones(
                        studio_model,
                        blend_value0,
                        &from,
                        &mut self.transform_states[2],
                    );
                    let from = self.transform_states[2].clone();
                    Self::slerp_bones(
                        studio_model,
                        blend_value1,
                        &from,
                        &mut self.transform_states[0],
                    );
                }
            }
        } else {
            let dummy: Vec<StudioAnimation> = Vec::new();
            Self::calculate_rotations(
                studio_model,
                &info,
                sequence,
                &dummy,
                &mut self.transform_states[0],
            );
        }

        let ext = &studio_model.extended_data;
        let has_bone_info = (studio_model.flags as u32 & STUDIO_HEADER_HAS_BONE_INFO) != 0
            && ext.bone_info.len() == studio_model.bones.len()
            && ext.bone_proc_rules.len() == studio_model.bones.len();
        let model_key = studio_model as *const EditableStudioModel as usize;
        if self.jiggle_model_ptr != model_key {
            self.jiggle_model_ptr = model_key;
            self.jiggle_data_valid.fill(false);
            self.jiggle_updated_this_frame.fill(false);
            self.last_jiggle_time = -1.0;
        }
        if info.time != self.last_jiggle_time {
            self.last_jiggle_time = info.time;
            self.jiggle_updated_this_frame.fill(false);
        }

        let bone_count = studio_model.bones.len().min(MAXSTUDIOBONES);
        for i in 0..bone_count {
            let bone = &studio_model.bones[i];
            let position = self.transform_states[0].positions[i];
            let quaternion = self.transform_states[0].quaternions[i];
            let bone_matrix = Mat4::from_translation(position) * Mat4::from_quat(quaternion);
            match bone.parent {
                None => {
                    self.bone_transform[i] = Mat4::from_scale(info.scale) * bone_matrix;
                }
                Some(parent) if parent.index() < bone_count => {
                    self.bone_transform[i] = self.bone_transform[parent.index()] * bone_matrix;
                }
                Some(_) => {
                    self.bone_transform[i] = bone_matrix;
                }
            }

            if !has_bone_info {
                continue;
            }
            let bone_flags = bone.flags as u32;
            // Procedural bones are applied by later tasks; physics jiggle bones keep the goal
            // matrix when no simulation rule applies.
            if (bone_flags & crate::extensions::STUDIO_BONE_JIGGLE_PROCEDURAL) != 0
                && i < ext.bone_info.len()
                && i < ext.bone_proc_rules.len()
            {
                let proc_type = i32::from_le_bytes([
                    ext.bone_info[i][64],
                    ext.bone_info[i][65],
                    ext.bone_info[i][66],
                    ext.bone_info[i][67],
                ]);
                if proc_type == STUDIO_PROC_JIGGLE
                    && ext.bone_proc_rules[i].len() >= JIGGLE_BONE_SIZE
                {
                    // No jiggle state advance yet (T3.4); keep the goal transform.
                }
            }
        }

        // ApplyIK: only relevant for Xash models with IK rules; our fixtures carry no IK rules.
        // (Full IK rule solver is layered in T3.3.)
        &self.bone_transform
    }
}

/// Legacy `StudioModelRenderer::ComputeSkinMatrix`: blends up to 4 bone world matrices by weight.
pub fn compute_skin_matrix(
    weights: &crate::extensions::StudioBoneWeight,
    bone_count: usize,
    world_transforms: &[Mat4],
) -> Mat4 {
    let mut first_bone: Option<usize> = None;
    let mut total_weight = 0.0f32;
    let mut result = Mat4::ZERO;
    for i in 0..STUDIO_MAX_BONE_WEIGHTS {
        let bone = weights.bone[i];
        if bone < 0 || (bone as usize) >= bone_count || (bone as usize) >= world_transforms.len() {
            continue;
        }
        if first_bone.is_none() {
            first_bone = Some(bone as usize);
        }
        let weight = f32::from(weights.weight[i]) / 255.0;
        total_weight += weight;
        result += world_transforms[bone as usize] * weight;
    }
    let Some(first_bone) = first_bone else {
        return Mat4::IDENTITY;
    };
    if total_weight < 1.0 {
        result += world_transforms[first_bone] * (1.0 - total_weight);
    }
    result
}

/// Legacy event order helper: events whose frame falls in `(previous_frame, current_frame]`
/// (wrapping for looping sequences). Returns indices into `sequence.events`.
pub fn sequence_events_in_range(
    sequence: &StudioSequence,
    previous_frame: f32,
    current_frame: f32,
    looping: bool,
) -> Vec<usize> {
    let max_frame = (sequence.num_frames - 1).max(1) as f32;
    let wrap = |frame: f32| -> f32 {
        if looping {
            frame.rem_euclid(max_frame)
        } else {
            frame.clamp(0.0, max_frame)
        }
    };
    let prev = wrap(previous_frame);
    let cur = wrap(current_frame);
    let mut out = Vec::new();
    if looping && cur < prev {
        for (i, event) in sequence.events.iter().enumerate() {
            let frame = event.frame as f32;
            if frame > prev || frame <= cur {
                out.push(i);
            }
        }
    } else {
        for (i, event) in sequence.events.iter().enumerate() {
            let frame = event.frame as f32;
            if frame > prev && frame <= cur {
                out.push(i);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::StudioBoneWeight;
    use crate::format::MStudioAnimValue;

    #[test]
    fn euler_quat_and_slerp_match_known_values() {
        let q = quat_from_euler(Vec3::new(0.0, 0.0, 0.0));
        assert!((q - Quat::IDENTITY).length() < 1e-6);
        let qx = quat_from_euler(Vec3::new(PI as f32 / 2.0, 0.0, 0.0));
        let rotated = qx * Vec3::Y;
        assert!((rotated - Vec3::Z).length() < 1e-5, "rotated {rotated:?}");
        let half = slerp_quat(Quat::IDENTITY, Quat::from_rotation_z(1.0), 0.5);
        let expected = Quat::from_rotation_z(0.5);
        assert!((half - expected).length() < 1e-5);
    }

    #[test]
    fn extracts_compressed_animation_values() {
        // total=4, valid=1, one value=10, then next block total=0
        let values = vec![
            MStudioAnimValue::from_parts(1, 4),
            MStudioAnimValue([10, 0]),
            MStudioAnimValue::from_parts(0, 0),
        ];
        let (v1, v2) = extract_animation_value(0, &values, 2.0);
        assert_eq!((v1, v2), (20.0, 20.0));
        let single = extract_animation_value_single(2, &values, 2.0);
        assert_eq!(single, 20.0);
    }

    fn tiny_model(model_type: StudioModelType) -> EditableStudioModel {
        use crate::editable::{StudioBoneAxisData, StudioBoneController};
        use crate::ids::BoneControllerId;
        let mut model = EditableStudioModel::new();
        model.model_type = model_type;
        let mut axes = std::array::from_fn(|_| StudioBoneAxisData::default());
        axes[0].controller = Some(BoneControllerId(0));
        axes[0].scale = 1.0;
        model.bones.push(StudioBone {
            name: "root".to_string(),
            parent: None,
            flags: 0,
            axes,
        });
        model.bone_controllers.push(StudioBoneController {
            type_: STUDIO_X,
            start: 0.0,
            end: 10.0,
            rest: 0,
            index: 0,
        });
        model
    }

    #[test]
    fn controllers_positions_and_blends_transform_bones() {
        let model = tiny_model(StudioModelType::HalfLife);
        let mut transformer = BoneTransformer::new();
        let mut info = BoneTransformInfo::with_sequence(-1, 0.0);
        info.controllers[0] = 255;
        let matrices = transformer.set_up_bones(&model, &info);
        assert!(
            (matrices[0].w_axis.x - 10.0).abs() < 1e-5,
            "{:?}",
            matrices[0]
        );

        let mut model = tiny_model(StudioModelType::HalfLife);
        let anim = |value: i16| StudioAnimation {
            data: std::array::from_fn(|axis| {
                if axis == 0 {
                    vec![
                        MStudioAnimValue::from_parts(1, 1),
                        MStudioAnimValue(value.to_le_bytes()),
                    ]
                } else {
                    Vec::new()
                }
            }),
        };
        model.sequences.push(StudioSequence {
            num_frames: 2,
            animation_blends: vec![vec![anim(100)], vec![anim(200)]],
            ..StudioSequence::default()
        });
        let mut info = BoneTransformInfo::with_sequence(0, 0.0);
        info.blenders[0] = 128;
        let matrices = transformer.set_up_bones(&model, &info);
        // Blend value 128/255 moves from 100 toward 200.
        let expected = 100.0 + (200.0 - 100.0) * (128.0 / 255.0);
        assert!(
            (matrices[0].w_axis.x - expected).abs() < 1e-3,
            "{} vs {expected}",
            matrices[0].w_axis.x
        );
    }

    #[test]
    fn xash_pose_parameter_blend_maps_sequence_blend_range() {
        let mut model = tiny_model(StudioModelType::Xash);
        model
            .pose_parameters
            .push(crate::extensions::StudioPoseParam {
                name: "body".to_string(),
                start: 0.0,
                end: 1.0,
                loop_: 0.0,
                value: 0.5,
                ..crate::extensions::StudioPoseParam::default()
            });
        let anim = |value: i16| StudioAnimation {
            data: std::array::from_fn(|axis| {
                if axis == 0 {
                    vec![
                        MStudioAnimValue::from_parts(1, 1),
                        MStudioAnimValue(value.to_le_bytes()),
                    ]
                } else {
                    Vec::new()
                }
            }),
        };
        let mut sequence = StudioSequence {
            num_frames: 2,
            flags: STUDIO_SEQUENCE_BLEND_POSE,
            animation_blends: vec![vec![anim(100)], vec![anim(200)]],
            ..StudioSequence::default()
        };
        sequence.blend_data[0].type_ = 0;
        sequence.blend_data[0].start = 0.0;
        sequence.blend_data[0].end = 1.0;
        model.sequences.push(sequence);
        let mut transformer = BoneTransformer::new();
        let mut info = BoneTransformInfo::with_sequence(0, 0.0);
        info.pose_parameter_count = 1;
        info.pose_parameters[0] = 0.25;
        let matrices = transformer.set_up_bones(&model, &info);
        assert!(
            (matrices[0].w_axis.x - 125.0).abs() < 1e-3,
            "{:?}",
            matrices[0].w_axis
        );
    }

    #[test]
    fn events_in_frame_range_wrap_for_looping_sequences() {
        use crate::editable::StudioSequenceEvent;
        let sequence = StudioSequence {
            num_frames: 10,
            events: vec![
                StudioSequenceEvent {
                    frame: 2,
                    event_id: 1,
                    ..StudioSequenceEvent::default()
                },
                StudioSequenceEvent {
                    frame: 5,
                    event_id: 2,
                    ..StudioSequenceEvent::default()
                },
            ],
            ..StudioSequence::default()
        };
        assert_eq!(
            sequence_events_in_range(&sequence, 1.0, 5.0, false),
            vec![0, 1]
        );
        assert_eq!(
            sequence_events_in_range(&sequence, 1.0, 4.0, false),
            vec![0]
        );
        assert_eq!(sequence_events_in_range(&sequence, 8.0, 2.0, true), vec![0]);
        assert_eq!(
            sequence_events_in_range(&sequence, 8.0, 1.0, true),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn skin_matrix_blends_weights_and_renormalizes() {
        let a = Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0));
        let b = Mat4::from_translation(Vec3::new(0.0, 20.0, 0.0));
        let weights = StudioBoneWeight {
            weight: [128, 64, 0, 0],
            bone: [0, 1, -1, -1],
        };
        let m = compute_skin_matrix(&weights, 2, &[a, b]);
        let p = m.transform_point3(Vec3::ZERO);
        let total = (128.0 + 64.0) / 255.0;
        let wa = 128.0 / 255.0 + (1.0 - total);
        let wb = 64.0 / 255.0;
        assert!((p - Vec3::new(10.0 * wa, 20.0 * wb, 0.0)).length() < 1e-4);
        let identity = compute_skin_matrix(
            &StudioBoneWeight {
                weight: [0; 4],
                bone: [-1; 4],
            },
            2,
            &[a, b],
        );
        assert_eq!(identity, Mat4::IDENTITY);
    }
}
