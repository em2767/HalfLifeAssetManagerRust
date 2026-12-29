//! Camera operators as pure state + input mapping (T3.5).
//!
//! Mirrors the legacy ArcBall / FreeLook / FirstPerson camera operator roles without Qt event
//! dependencies: callers map pointer/wheel/keyboard events onto the `apply_*` methods.

use glam::{Mat4, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectionMode {
    Perspective,
    Orthographic,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub origin: Vec3,
    pub pitch: f32,
    pub yaw: f32,
    pub distance: f32,
    pub fov: f32,
    pub near: f32,
    pub far: f32,
    pub width: u32,
    pub height: u32,
    pub projection: ProjectionMode,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            origin: Vec3::ZERO,
            pitch: 0.0,
            yaw: 0.0,
            distance: 100.0,
            fov: 65.0,
            near: 0.5,
            far: 4096.0,
            width: 800,
            height: 600,
            projection: ProjectionMode::Perspective,
        }
    }
}

impl Camera {
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
    }

    pub fn aspect(&self) -> f32 {
        self.width as f32 / self.height.max(1) as f32
    }

    pub fn direction(&self) -> Vec3 {
        let pitch = self.pitch.to_radians();
        let yaw = self.yaw.to_radians();
        Vec3::new(
            yaw.sin().cos() * pitch.cos(),
            -pitch.sin(),
            -yaw.cos() * pitch.cos(),
        )
        .normalize_or_zero()
    }

    pub fn eye(&self) -> Vec3 {
        self.origin + self.direction() * self.distance
    }

    pub fn view_matrix(&self) -> Mat4 {
        let up = Vec3::Y;
        Mat4::look_at_rh(self.eye(), self.origin, up)
    }

    pub fn projection_matrix(&self) -> Mat4 {
        match self.projection {
            ProjectionMode::Perspective => {
                Mat4::perspective_rh_gl(self.fov.to_radians(), self.aspect(), self.near, self.far)
            }
            ProjectionMode::Orthographic => {
                let half_h = self.distance.max(1.0) * 0.5;
                let half_w = half_h * self.aspect();
                Mat4::orthographic_rh_gl(-half_w, half_w, -half_h, half_h, self.near, self.far)
            }
        }
    }

    pub fn view_projection(&self) -> Mat4 {
        self.projection_matrix() * self.view_matrix()
    }

    pub fn set_angles(&mut self, pitch: f32, yaw: f32) {
        self.pitch = pitch.clamp(-89.0, 89.0);
        self.yaw = yaw;
    }

    pub fn reset(&mut self) {
        *self = Self {
            width: self.width,
            height: self.height,
            ..Self::default()
        };
    }
}

/// Orbit camera: pointer drag orbits around `target`, wheel zooms, middle-drag pans.
#[derive(Clone, Debug, Default)]
pub struct ArcBallCamera {
    pub camera: Camera,
}

impl ArcBallCamera {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_drag(&mut self, drag_delta: [f32; 2], pan: bool) {
        if pan {
            let scale = self.camera.distance.max(1.0) * 0.002;
            let yaw = self.camera.yaw.to_radians();
            let right = Vec3::new(yaw.cos(), 0.0, yaw.sin());
            let up = Vec3::Y;
            self.camera.origin += (-right * drag_delta[0] + up * drag_delta[1]) * scale;
        } else {
            let sensitivity = 0.35;
            self.camera.set_angles(
                self.camera.pitch + drag_delta[1] * sensitivity,
                self.camera.yaw + drag_delta[0] * sensitivity,
            );
        }
    }

    pub fn apply_wheel(&mut self, wheel_delta: f32) {
        let factor = (-wheel_delta * 0.0015).exp();
        self.camera.distance = (self.camera.distance * factor).clamp(1.0, 100_000.0);
    }

    pub fn reset(&mut self) {
        self.camera.reset();
    }
}

/// Free-look / first-person camera: yaw/pitch look around from a free position.
#[derive(Clone, Debug, Default)]
pub struct FreeLookCamera {
    pub camera: Camera,
    pub move_speed: f32,
}

impl FreeLookCamera {
    pub fn new() -> Self {
        Self {
            camera: Camera {
                distance: 0.0,
                ..Camera::default()
            },
            move_speed: 300.0,
        }
    }

    pub fn apply_look(&mut self, drag_delta: [f32; 2]) {
        let sensitivity = 0.25;
        self.camera.set_angles(
            self.camera.pitch + drag_delta[1] * sensitivity,
            self.camera.yaw + drag_delta[0] * sensitivity,
        );
    }

    pub fn forward(&self) -> Vec3 {
        if self.camera.distance == 0.0 {
            let pitch = self.camera.pitch.to_radians();
            let yaw = self.camera.yaw.to_radians();
            Vec3::new(
                yaw.sin().cos() * pitch.cos(),
                -pitch.sin(),
                -yaw.cos() * pitch.cos(),
            )
            .normalize_or_zero()
        } else {
            self.camera.direction()
        }
    }

    pub fn right(&self) -> Vec3 {
        self.forward().cross(Vec3::Y).normalize_or_zero()
    }

    pub fn apply_movement(&mut self, forward: f32, strafe: f32, up: f32, dt: f32) {
        let dir = self.forward();
        let right = dir.cross(Vec3::Y).normalize_or_zero();
        let delta = (dir * forward + right * strafe + Vec3::Y * up) * self.move_speed * dt;
        self.camera.origin += delta;
    }

    pub fn view_matrix(&self) -> Mat4 {
        let eye = self.camera.origin;
        let target = eye + self.forward();
        Mat4::look_at_rh(eye, target, Vec3::Y)
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

/// First-person camera is a free-look camera whose origin is the eye (movement uses yaw plane).
#[derive(Clone, Debug, Default)]
pub struct FirstPersonCamera {
    pub camera: Camera,
    pub move_speed: f32,
}

impl FirstPersonCamera {
    pub fn new() -> Self {
        Self {
            camera: Camera {
                distance: 0.0,
                ..Camera::default()
            },
            move_speed: 250.0,
        }
    }

    pub fn apply_look(&mut self, delta: [f32; 2]) {
        let sensitivity = 0.2;
        self.camera.set_angles(
            self.camera.pitch + delta[1] * sensitivity,
            self.camera.yaw + delta[0] * sensitivity,
        );
    }

    pub fn forward_flat(&self) -> Vec3 {
        let yaw = self.camera.yaw.to_radians();
        Vec3::new(yaw.sin(), 0.0, -yaw.cos()).normalize_or_zero()
    }

    pub fn apply_movement(&mut self, forward: f32, strafe: f32, dt: f32) {
        let dir = self.forward_flat();
        let right = dir.cross(Vec3::Y).normalize_or_zero();
        self.camera.origin += (dir * forward + right * strafe) * self.move_speed * dt;
    }

    pub fn view_matrix(&self) -> Mat4 {
        let pitch = self.camera.pitch.to_radians();
        let yaw = self.camera.yaw.to_radians();
        let dir = Vec3::new(
            yaw.sin().cos() * pitch.cos(),
            -pitch.sin(),
            -yaw.cos() * pitch.cos(),
        )
        .normalize_or_zero();
        Mat4::look_at_rh(self.camera.origin, self.camera.origin + dir, Vec3::Y)
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

/// Legacy HLAM `graphics::Camera` (Z-up, +X forward, +Y right) ported with GLM-compatible
/// quaternion/model/view/projection math. Used by the StudioModel renderer scenes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StudioCamera {
    /// Camera eye position in world space (`Camera::_origin` in legacy code).
    pub origin: Vec3,
    pub pitch: f32,
    pub yaw: f32,
    pub fov: f32,
    pub distance: f32,
    pub projection: ProjectionMode,
    pub width: u32,
    pub height: u32,
}

impl Default for StudioCamera {
    fn default() -> Self {
        Self {
            origin: Vec3::ZERO,
            pitch: 0.0,
            yaw: 0.0,
            fov: 90.0,
            distance: 0.0,
            projection: ProjectionMode::Perspective,
            width: 0,
            height: 0,
        }
    }
}

fn fix_angle(angle: f32) -> f32 {
    let mut value = f64::from(angle) % 360.0;
    while value < 0.0 {
        value += 360.0;
    }
    value as f32
}

fn glm_quat_from_euler(x: f32, y: f32, z: f32) -> glam::Quat {
    let hx = x * 0.5;
    let hy = y * 0.5;
    let hz = z * 0.5;
    let (sx, cx) = hx.sin_cos();
    let (sy, cy) = hy.sin_cos();
    let (sz, cz) = hz.sin_cos();
    glam::Quat::from_xyzw(
        sx * cy * cz - cx * sy * sz,
        cx * sy * cz + sx * cy * sz,
        cx * cy * sz - sx * sy * cz,
        cx * cy * cz + sx * sy * sz,
    )
}

fn glm_mat4_from_quat(q: glam::Quat) -> Mat4 {
    let (x, y, z, w) = (q.x, q.y, q.z, q.w);
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xz = x * z;
    let xy = x * y;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    // GLM mat3_cast columns (GLM is column-major: Result[col][row]).
    let col0 = glam::Vec4::new(1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy), 0.0);
    let col1 = glam::Vec4::new(2.0 * (xy - wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx), 0.0);
    let col2 = glam::Vec4::new(2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (xx + yy), 0.0);
    let col3 = glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
    Mat4::from_cols(col0, col1, col2, col3)
}

fn rotate_around_axis(v: Vec3, axis: usize, angle_rad: f32) -> Vec3 {
    let (s, c) = angle_rad.sin_cos();
    match axis {
        0 => Vec3::new(v.x, c * v.y - s * v.z, s * v.y + c * v.z),
        1 => Vec3::new(c * v.x + s * v.z, v.y, -s * v.x + c * v.z),
        _ => Vec3::new(c * v.x - s * v.y, s * v.x + c * v.y, v.z),
    }
}

impl StudioCamera {
    /// Legacy ArcBall camera placement: `target`, `pitch`, `yaw`, `distance` -> camera properties.
    /// Matches `ArcBallCameraOperator::UpdateArcBallCamera` + `Camera::SetProperties`.
    pub fn arc_ball(target: Vec3, pitch: f32, yaw: f32, distance: f32) -> Self {
        // cameraPosition = ForwardVector * -distance; ForwardVector = (1, 0, 0).
        let mut position = Vec3::new(-distance, 0.0, 0.0);
        // rotate(-pitch, RightVector=(0,1,0))
        position = rotate_around_axis(position, 1, (-pitch).to_radians());
        // rotate(yaw, UpVector=(0,0,1))
        position = rotate_around_axis(position, 2, yaw.to_radians());
        position += target;
        Self {
            origin: position,
            pitch,
            yaw,
            distance,
            fov: 65.0,
            ..Self::default()
        }
    }

    /// Legacy initial `GetCenteredValues(..., Axis::X, true)` placement.
    pub fn centered_x(min: Vec3, max: Vec3) -> Self {
        let size = max - min;
        let target = Vec3::new(0.0, 0.0, min.z + size.z * 0.5);
        let distance = size.x.max(size.y).max(size.z).clamp(-1000.0, 1000.0);
        Self::arc_ball(target, 0.0, 180.0, distance)
    }

    pub fn set_window_size(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    pub fn model_matrix(&self) -> Mat4 {
        let angles = [fix_angle(self.pitch), fix_angle(self.yaw), 0.0];
        // glm::quat(glm::vec3(radians(angles.z), radians(-angles.x), radians(angles.y)))
        let rotation = glm_quat_from_euler(
            angles[2].to_radians(),
            (-angles[0]).to_radians(),
            angles[1].to_radians(),
        );
        Mat4::from_translation(self.origin) * glm_mat4_from_quat(rotation)
    }

    pub fn forward(&self) -> Vec3 {
        self.model_matrix().x_axis.truncate().normalize()
    }

    pub fn right(&self) -> Vec3 {
        self.model_matrix().y_axis.truncate().normalize()
    }

    pub fn up(&self) -> Vec3 {
        self.model_matrix().z_axis.truncate().normalize()
    }

    pub fn view_matrix(&self) -> Mat4 {
        let eye = self.origin;
        let forward = self.forward();
        let up = self.up();
        let center = eye + forward;
        // GLM lookAtRH formula.
        let f = (center - eye).normalize();
        let s = f.cross(up).normalize();
        let u = s.cross(f);
        let col0 = glam::Vec4::new(s.x, u.x, -f.x, 0.0);
        let col1 = glam::Vec4::new(s.y, u.y, -f.y, 0.0);
        let col2 = glam::Vec4::new(s.z, u.z, -f.z, 0.0);
        let col3 = glam::Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0);
        Mat4::from_cols(col0, col1, col2, col3)
    }

    pub fn projection_matrix(&self) -> Mat4 {
        let width = if self.width != 0 { self.width } else { 1 } as f32;
        let height = if self.height != 0 { self.height } else { 1 } as f32;
        match self.projection {
            ProjectionMode::Perspective => {
                let near = 1.0f32;
                let far = (1u32 << 24) as f32;
                let tan_half = (self.fov.to_radians() * 0.5).tan();
                let x = 1.0 / (width / height * tan_half);
                let y = 1.0 / tan_half;
                let a = -(far + near) / (far - near);
                let b = -(2.0 * far * near) / (far - near);
                // GLM perspectiveRH_NO columns.
                let col0 = glam::Vec4::new(x, 0.0, 0.0, 0.0);
                let col1 = glam::Vec4::new(0.0, y, 0.0, 0.0);
                let col2 = glam::Vec4::new(0.0, 0.0, a, -1.0);
                let col3 = glam::Vec4::new(0.0, 0.0, b, 0.0);
                Mat4::from_cols(col0, col1, col2, col3)
            }
            ProjectionMode::Orthographic => {
                let ratio = ((width / 2.0) * (height / 2.0)).sqrt();
                let zoom = (self.distance / ratio).max(0.0);
                let w = width * zoom;
                let h = height * zoom;
                let half_w = w / 2.0;
                let half_h = h / 2.0;
                let near = -100.0f32;
                let far = (1u32 << 12) as f32;
                let col0 = glam::Vec4::new(1.0 / half_w, 0.0, 0.0, 0.0);
                let col1 = glam::Vec4::new(0.0, 1.0 / half_h, 0.0, 0.0);
                let col2 = glam::Vec4::new(0.0, 0.0, -2.0 / (far - near), 0.0);
                let col3 = glam::Vec4::new(0.0, 0.0, -(far + near) / (far - near), 1.0);
                Mat4::from_cols(col0, col1, col2, col3)
            }
        }
    }

    pub fn view_projection(&self) -> Mat4 {
        self.projection_matrix() * self.view_matrix()
    }

    pub fn eye(&self) -> Vec3 {
        self.origin
    }

    /// Free-look keyboard flight (WASD/QE) added for the Rust rewrite; the legacy operator was
    /// mouse/wheel only. `forward` follows the view direction, `strafe` moves to screen-right
    /// (`forward × up`, since the legacy `right()` axis points screen-left) and `up` is world +Z.
    pub fn apply_free_look_movement(
        &mut self,
        forward: f32,
        strafe: f32,
        up: f32,
        speed: f32,
        dt: f32,
    ) {
        let dir = self.forward();
        let right = dir.cross(self.up()).normalize_or_zero();
        let step = (dir * forward + right * strafe + Vec3::new(0.0, 0.0, 1.0) * up) * (speed * dt);
        self.origin += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcball_orbits_zooms_pans_and_clamps_pitch() {
        let mut cam = ArcBallCamera::new();
        cam.camera.origin = Vec3::ZERO;
        cam.camera.distance = 100.0;
        let start_eye = cam.camera.eye();
        cam.apply_drag([10.0, 0.0], false);
        assert!((cam.camera.yaw - 3.5).abs() < 1e-5);
        assert_ne!(cam.camera.eye(), start_eye);
        cam.apply_drag([0.0, 10_000.0], false);
        assert_eq!(cam.camera.pitch, 89.0);
        let before = cam.camera.distance;
        cam.apply_wheel(100.0);
        assert!(cam.camera.distance < before);
        cam.apply_wheel(-100.0);
        assert!((cam.camera.distance - before).abs() < 1e-3);
        cam.apply_drag([0.0, 10.0], true);
        assert_ne!(cam.camera.origin, Vec3::ZERO);
        let vp = cam.camera.view_projection();
        assert!(vp.is_finite());
        cam.reset();
        assert_eq!(cam.camera.distance, 100.0);
        assert_eq!(cam.camera.origin, Vec3::ZERO);
    }

    #[test]
    fn free_look_keyboard_flight_moves_along_view_axes() {
        let mut camera = StudioCamera {
            yaw: 180.0,
            ..StudioCamera::default()
        };
        let forward = camera.forward();
        assert!(forward.x < -0.99, "yaw 180 looks toward -X: {forward:?}");
        camera.apply_free_look_movement(1.0, 0.0, 0.0, 10.0, 1.0);
        assert!((camera.origin.x + 10.0).abs() < 1e-4, "{:?}", camera.origin);
        assert!(camera.origin.y.abs() < 1e-4);
        camera.origin = Vec3::ZERO;
        camera.apply_free_look_movement(0.0, 1.0, 0.0, 10.0, 1.0);
        assert!(
            (camera.origin.y - 10.0).abs() < 1e-4,
            "D strafes screen-right: {:?}",
            camera.origin
        );
        camera.origin = Vec3::ZERO;
        camera.apply_free_look_movement(0.0, 0.0, 1.0, 10.0, 1.0);
        assert!(
            (camera.origin.z - 10.0).abs() < 1e-4,
            "E moves up: {:?}",
            camera.origin
        );
    }

    #[test]
    fn freelook_and_first_person_look_and_move() {
        let mut free = FreeLookCamera::new();
        free.apply_look([10.0, 0.0]);
        assert!((free.camera.yaw - 2.5).abs() < 1e-5);
        assert!(free.forward().is_finite());
        free.apply_movement(1.0, 0.0, 0.0, 1.0);
        assert!(free.camera.origin.distance(Vec3::ZERO) > 100.0);
        assert!(free.view_matrix().is_finite());
        let mut fp = FirstPersonCamera::new();
        fp.apply_look([0.0, 100.0]);
        assert!(fp.camera.pitch <= 20.0 && fp.camera.pitch >= 19.9);
        fp.apply_movement(1.0, 0.0, 1.0);
        assert!(fp.camera.origin.length() > 0.0);
        assert!((fp.forward_flat().y).abs() < 1e-6);
        fp.reset();
        assert_eq!(fp.camera.origin, Vec3::ZERO);
    }
}
