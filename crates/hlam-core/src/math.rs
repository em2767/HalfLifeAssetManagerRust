//! Math aliases used by the format and editable model (glam replaces legacy glm).

pub use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

/// Legacy `glm::vec3{0}` equivalent.
#[inline]
pub const fn vec3_zero() -> Vec3 {
    Vec3::ZERO
}

#[inline]
pub const fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

#[inline]
pub fn approximate_eq(a: Vec3, b: Vec3) -> bool {
    (a - b).abs().max_element() <= 0.001
}
