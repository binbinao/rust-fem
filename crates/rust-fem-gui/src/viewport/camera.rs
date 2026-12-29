//! Orbit camera and deterministic projection math for the viewport.
//!
//! World coordinates are Z-up (`f64`); only the final upload to wgpu converts
//! matrices to `f32`. The camera looks at `target` from a spherical offset and
//! uses the same perspective frustum for 2D and 3D meshes; 2D meshes start with
//! a top view looking down `-Z` and fitting their XY bounds.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

const DEFAULT_FOV_Y: f64 = FRAC_PI_4;
pub(crate) const ISO_YAW: f64 = -FRAC_PI_4;
pub(crate) const ISO_PITCH: f64 = 0.55;
const ORBIT_RADIANS_PER_POINT: f64 = 0.008;
const ZOOM_RATE: f64 = 0.0015;
const FIT_MARGIN: f64 = 1.25;
const MIN_SCENE_RADIUS: f64 = 0.5;

/// Axis-aligned bounding box of the reference mesh nodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Bounds {
    pub fn from_nodes(nodes: &[[f64; 3]]) -> Option<Self> {
        let first = nodes.first()?;
        let mut min = *first;
        let mut max = *first;
        for node in &nodes[1..] {
            for axis in 0..3 {
                min[axis] = min[axis].min(node[axis]);
                max[axis] = max[axis].max(node[axis]);
            }
        }
        Some(Self { min, max })
    }

    pub fn center(&self) -> [f64; 3] {
        [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
            0.5 * (self.min[2] + self.max[2]),
        ]
    }

    pub fn radius(&self) -> f64 {
        let half = [
            0.5 * (self.max[0] - self.min[0]),
            0.5 * (self.max[1] - self.min[1]),
            0.5 * (self.max[2] - self.min[2]),
        ];
        let diagonal = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
        diagonal.max(MIN_SCENE_RADIUS)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ray3 {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CameraBasis {
    pub eye: [f64; 3],
    pub forward: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
}

/// Column-major 4x4 matrix matching WGSL `mat4x4<f32>` layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mat4([f64; 16]);

impl Mat4 {
    fn from_rows(rows: [[f64; 4]; 4]) -> Self {
        let mut cols = [0.0; 16];
        for row in 0..4 {
            for col in 0..4 {
                cols[col * 4 + row] = rows[row][col];
            }
        }
        Self(cols)
    }

    fn multiply(self, rhs: Self) -> Self {
        let mut out = [0.0; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0;
                for k in 0..4 {
                    sum += self.0[k * 4 + row] * rhs.0[col * 4 + k];
                }
                out[col * 4 + row] = sum;
            }
        }
        Self(out)
    }

    #[cfg(test)]
    pub fn transform_point(self, point: [f64; 3]) -> [f64; 4] {
        let x = point[0];
        let y = point[1];
        let z = point[2];
        [
            self.0[0] * x + self.0[4] * y + self.0[8] * z + self.0[12],
            self.0[1] * x + self.0[5] * y + self.0[9] * z + self.0[13],
            self.0[2] * x + self.0[6] * y + self.0[10] * z + self.0[14],
            self.0[3] * x + self.0[7] * y + self.0[11] * z + self.0[15],
        ]
    }

    pub fn to_cols_f32(self) -> [[f32; 4]; 4] {
        [
            [
                self.0[0] as f32,
                self.0[1] as f32,
                self.0[2] as f32,
                self.0[3] as f32,
            ],
            [
                self.0[4] as f32,
                self.0[5] as f32,
                self.0[6] as f32,
                self.0[7] as f32,
            ],
            [
                self.0[8] as f32,
                self.0[9] as f32,
                self.0[10] as f32,
                self.0[11] as f32,
            ],
            [
                self.0[12] as f32,
                self.0[13] as f32,
                self.0[14] as f32,
                self.0[15] as f32,
            ],
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera {
    pub target: [f64; 3],
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub fov_y: f64,
    pub near: f64,
    pub far: f64,
    scene_radius: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: [0.0; 3],
            distance: 10.0,
            yaw: ISO_YAW,
            pitch: ISO_PITCH,
            fov_y: DEFAULT_FOV_Y,
            near: 0.1,
            far: 100.0,
            scene_radius: MIN_SCENE_RADIUS,
        }
    }
}

impl Camera {
    /// Fit `bounds` into the viewport, resetting to top view for 2D meshes.
    pub fn initial(bounds: Bounds, dim: usize, aspect: f64) -> Self {
        let mut camera = Self::default();
        if dim == 2 {
            camera.yaw = 0.0;
            camera.pitch = FRAC_PI_2;
        }
        camera.fit_bounds(&bounds, aspect);
        camera
    }

    pub fn fit_bounds(&mut self, bounds: &Bounds, aspect: f64) {
        self.target = bounds.center();
        self.scene_radius = bounds.radius();
        let aspect = aspect.max(1e-3);
        let tan_half_y = (self.fov_y * 0.5).tan();
        let tan_half_x = tan_half_y * aspect;
        let half_fov = tan_half_y.min(tan_half_x).atan();
        self.distance = (self.scene_radius / half_fov.sin() * FIT_MARGIN)
            .max(self.scene_radius * 0.1)
            .max(1e-6);
        self.update_clip_planes();
    }

    fn update_clip_planes(&mut self) {
        self.near = (self.distance - self.scene_radius * 2.0)
            .max(self.distance * 0.001)
            .max(1e-6);
        self.far = self.distance + self.scene_radius * 4.0;
    }

    pub fn basis(&self) -> CameraBasis {
        let cos_pitch = self.pitch.cos();
        let sin_pitch = self.pitch.sin();
        let cos_yaw = self.yaw.cos();
        let sin_yaw = self.yaw.sin();
        let offset = [
            cos_pitch * cos_yaw * self.distance,
            cos_pitch * sin_yaw * self.distance,
            sin_pitch * self.distance,
        ];
        let eye = add(self.target, offset);
        let forward = normalize(sub(self.target, eye));
        let up_hint = if cos_pitch.abs() < 1e-6 {
            [-sin_yaw, cos_yaw, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        let right = normalize(cross(forward, up_hint));
        let up = cross(right, forward);
        CameraBasis {
            eye,
            forward,
            right,
            up,
        }
    }

    /// Set the orbit angles directly for view-preset navigation.
    pub fn set_view_angles(&mut self, yaw: f64, pitch: f64) {
        if !yaw.is_finite() || !pitch.is_finite() {
            return;
        }
        self.yaw = yaw;
        self.pitch = pitch.clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    pub fn orbit(&mut self, dx_px: f64, dy_px: f64) {
        if !dx_px.is_finite() || !dy_px.is_finite() {
            return;
        }
        self.yaw = (self.yaw + dx_px * ORBIT_RADIANS_PER_POINT).rem_euclid(TAU);
        self.pitch = (self.pitch - dy_px * ORBIT_RADIANS_PER_POINT).clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    pub fn pan(&mut self, dx_px: f64, dy_px: f64, viewport_size: [f64; 2]) {
        if !dx_px.is_finite()
            || !dy_px.is_finite()
            || viewport_size[0] <= 0.0
            || viewport_size[1] <= 0.0
        {
            return;
        }
        let scale = 2.0 * self.distance * (self.fov_y * 0.5).tan() / viewport_size[1];
        let basis = self.basis();
        let shift = add(
            scale_vec(basis.right, -dx_px * scale),
            scale_vec(basis.up, dy_px * scale),
        );
        self.target = add(self.target, shift);
    }

    pub fn zoom(&mut self, scroll_delta: f64) {
        if !scroll_delta.is_finite() {
            return;
        }
        let factor = (-scroll_delta * ZOOM_RATE).exp();
        let min_distance = (self.scene_radius * 0.05).max(1e-6);
        let max_distance = (self.scene_radius * 200.0).max(min_distance * 10.0);
        self.distance = (self.distance * factor).clamp(min_distance, max_distance);
        self.update_clip_planes();
    }

    /// Project a world point into egui point coordinates (origin at viewport
    /// top-left, Y down). Returns `None` when the point is at/behind the near
    /// plane or the viewport is degenerate.
    pub fn project(&self, point: [f64; 3], viewport_size: [f64; 2]) -> Option<[f64; 2]> {
        let basis = self.basis();
        self.project_with_basis(&basis, point, viewport_size)
    }

    /// Project using a camera basis computed once by the caller (used by
    /// screen-space node picking to avoid per-node trig work).
    pub fn project_with_basis(
        &self,
        basis: &CameraBasis,
        point: [f64; 3],
        viewport_size: [f64; 2],
    ) -> Option<[f64; 2]> {
        if viewport_size[0] <= 0.0 || viewport_size[1] <= 0.0 {
            return None;
        }
        let rel = sub(point, basis.eye);
        let depth = dot(rel, basis.forward);
        if !depth.is_finite() || depth <= self.near * 0.5 {
            return None;
        }
        let x = dot(rel, basis.right);
        let y = dot(rel, basis.up);
        let aspect = viewport_size[0] / viewport_size[1];
        let tan_half = (self.fov_y * 0.5).tan();
        let ndc_x = x / (depth * tan_half * aspect);
        let ndc_y = y / (depth * tan_half);
        Some([
            (ndc_x * 0.5 + 0.5) * viewport_size[0],
            (1.0 - (ndc_y * 0.5 + 0.5)) * viewport_size[1],
        ])
    }

    pub fn ray_from_screen(&self, screen: [f64; 2], viewport_size: [f64; 2]) -> Option<Ray3> {
        if viewport_size[0] <= 0.0 || viewport_size[1] <= 0.0 {
            return None;
        }
        let basis = self.basis();
        let ndc_x = screen[0] / viewport_size[0] * 2.0 - 1.0;
        let ndc_y = 1.0 - screen[1] / viewport_size[1] * 2.0;
        let aspect = viewport_size[0] / viewport_size[1];
        let tan_half = (self.fov_y * 0.5).tan();
        let direction = normalize(add(
            basis.forward,
            add(
                scale_vec(basis.right, ndc_x * aspect * tan_half),
                scale_vec(basis.up, ndc_y * tan_half),
            ),
        ));
        Some(Ray3 {
            origin: basis.eye,
            direction,
        })
    }

    pub fn view_projection_matrix(&self, aspect: f64) -> Mat4 {
        let aspect = aspect.max(1e-6);
        let basis = self.basis();
        let view = Mat4::from_rows([
            [
                basis.right[0],
                basis.right[1],
                basis.right[2],
                -dot(basis.right, basis.eye),
            ],
            [
                basis.up[0],
                basis.up[1],
                basis.up[2],
                -dot(basis.up, basis.eye),
            ],
            [
                -basis.forward[0],
                -basis.forward[1],
                -basis.forward[2],
                dot(basis.forward, basis.eye),
            ],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        let f = 1.0 / (self.fov_y * 0.5).tan();
        let r = self.far / (self.near - self.far);
        let projection = Mat4::from_rows([
            [f / aspect, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, r, self.near * r],
            [0.0, 0.0, -1.0, 0.0],
        ]);
        projection.multiply(view)
    }
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale_vec(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len <= f64::EPSILON || !len.is_finite() {
        [0.0, 1.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

#[cfg(test)]
mod tests {
    use approx::{assert_abs_diff_eq, assert_relative_eq};

    use super::*;

    fn assert_vec_eq(a: [f64; 3], b: [f64; 3]) {
        for axis in 0..3 {
            assert_abs_diff_eq!(a[axis], b[axis], epsilon = 1e-12);
        }
    }

    fn screen_from_matrix(camera: &Camera, point: [f64; 3], size: [f64; 2]) -> [f64; 2] {
        let clip = camera
            .view_projection_matrix(size[0] / size[1])
            .transform_point(point);
        let ndc = [clip[0] / clip[3], clip[1] / clip[3]];
        [
            (ndc[0] * 0.5 + 0.5) * size[0],
            (1.0 - (ndc[1] * 0.5 + 0.5)) * size[1],
        ]
    }

    #[test]
    fn default_view_projects_target_to_viewport_center() {
        let camera = Camera::default();
        let screen = camera
            .project(camera.target, [800.0, 600.0])
            .expect("target in front");
        assert_relative_eq!(screen[0], 400.0, epsilon = 1e-9);
        assert_relative_eq!(screen[1], 300.0, epsilon = 1e-9);
    }

    #[test]
    fn world_axes_map_to_screen_axes() {
        let camera = Camera::default();
        let size = [800.0, 600.0];
        let center = camera.project([0.0, 0.0, 0.0], size).unwrap();
        let right = camera.project([1.0, 0.0, 0.0], size).unwrap();
        let up = camera.project([0.0, 0.0, 1.0], size).unwrap();
        assert!(right[0] > center[0]);
        assert!(up[1] < center[1]);
    }

    #[test]
    fn matrix_projection_matches_scalar_projection() {
        let camera = Camera {
            target: [1.0, -2.0, 0.5],
            distance: 8.0,
            yaw: 0.7,
            pitch: 0.4,
            ..Camera::default()
        };
        let size = [1024.0, 768.0];
        for point in [
            [1.0, -2.0, 0.5],
            [2.0, -1.5, 1.0],
            [0.5, -3.0, -0.2],
            [3.0, -4.0, 2.0],
        ] {
            let scalar = camera.project(point, size).expect("in front");
            let matrix = screen_from_matrix(&camera, point, size);
            assert_relative_eq!(scalar[0], matrix[0], max_relative = 1e-10);
            assert_relative_eq!(scalar[1], matrix[1], max_relative = 1e-10);
        }
    }

    #[test]
    fn ray_from_screen_passes_through_projected_point() {
        let camera = Camera::default();
        let size = [800.0, 600.0];
        let point = [1.0, 2.0, 3.0];
        let screen = camera.project(point, size).unwrap();
        let ray = camera.ray_from_screen(screen, size).unwrap();
        let to_point = normalize(sub(point, ray.origin));
        let cross_product = cross(ray.direction, to_point);
        assert_vec_eq(cross_product, [0.0; 3]);
    }

    #[test]
    fn two_d_initial_camera_uses_top_view() {
        let bounds = Bounds {
            min: [0.0, 0.0, 0.0],
            max: [4.0, 1.0, 0.0],
        };
        let camera = Camera::initial(bounds, 2, 16.0 / 9.0);
        assert_relative_eq!(camera.pitch, FRAC_PI_2, epsilon = 1e-12);
        let size = [800.0, 600.0];
        let origin = camera.project([0.0, 0.0, 0.0], size).unwrap();
        let x = camera.project([1.0, 0.0, 0.0], size).unwrap();
        let y = camera.project([0.0, 1.0, 0.0], size).unwrap();
        assert!(x[0] > origin[0]);
        assert_relative_eq!(x[1], origin[1], epsilon = 1e-9);
        assert!(y[1] < origin[1]);
        assert_relative_eq!(y[0], origin[0], epsilon = 1e-9);
    }

    #[test]
    fn fit_frames_all_bounds_corners() {
        let bounds = Bounds {
            min: [-1.0, 2.0, 0.0],
            max: [3.0, 5.0, 0.0],
        };
        let size = [800.0, 600.0];
        let camera = Camera::initial(bounds, 2, size[0] / size[1]);
        for x in [bounds.min[0], bounds.max[0]] {
            for y in [bounds.min[1], bounds.max[1]] {
                let screen = camera.project([x, y, 0.0], size).unwrap();
                assert!(screen[0] >= 0.0 && screen[0] <= size[0]);
                assert!(screen[1] >= 0.0 && screen[1] <= size[1]);
            }
        }
    }

    #[test]
    fn orbit_clamps_pitch_and_zoom_clamps_distance() {
        let mut camera = Camera::default();
        camera.orbit(10.0, -1_000_000.0);
        assert_relative_eq!(camera.pitch, FRAC_PI_2, epsilon = 1e-12);
        camera.orbit(0.0, 1_000_000.0);
        assert_relative_eq!(camera.pitch, -FRAC_PI_2, epsilon = 1e-12);
        camera.zoom(1_000_000.0);
        assert!(camera.distance >= MIN_SCENE_RADIUS * 0.05);
        camera.zoom(-1_000_000.0);
        assert!(camera.distance.is_finite());
        assert!(camera.near < camera.far);
    }

    #[test]
    fn pan_moves_target_in_view_plane() {
        let mut camera = Camera::default();
        let before = camera.target;
        camera.pan(100.0, 0.0, [800.0, 600.0]);
        let basis = camera.basis();
        let delta = sub(camera.target, before);
        assert!(dot(delta, basis.right) < 0.0);
        assert_abs_diff_eq!(dot(delta, basis.forward), 0.0, epsilon = 1e-12);
    }

    #[test]
    fn degenerate_viewport_returns_none() {
        let camera = Camera::default();
        assert!(camera.project([0.0; 3], [0.0, 600.0]).is_none());
        assert!(camera.ray_from_screen([0.0, 0.0], [0.0, 0.0]).is_none());
    }
}
