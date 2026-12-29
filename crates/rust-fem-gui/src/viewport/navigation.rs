//! Pure viewport view-preset, orientation-gizmo and 2D scale-reference math.

use std::f64::consts::{FRAC_PI_2, TAU};

use super::camera::{Camera, CameraBasis, ISO_PITCH, ISO_YAW};
use crate::ui::strings;

/// World coordinate axis shown by the orientation indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];

    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }

    pub fn world_direction(self) -> [f64; 3] {
        match self {
            Self::X => [1.0, 0.0, 0.0],
            Self::Y => [0.0, 1.0, 0.0],
            Self::Z => [0.0, 0.0, 1.0],
        }
    }
}

/// Camera orientation preset for the viewport navigation controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewPreset {
    Front,
    Top,
    Right,
    Iso,
    Xy,
}

pub const PRESETS_3D: &[ViewPreset] = &[
    ViewPreset::Front,
    ViewPreset::Top,
    ViewPreset::Right,
    ViewPreset::Iso,
];
pub const PRESETS_2D: &[ViewPreset] = &[ViewPreset::Xy];

impl ViewPreset {
    pub fn presets_for_dim(dim: usize) -> &'static [ViewPreset] {
        if dim == 2 { PRESETS_2D } else { PRESETS_3D }
    }

    pub fn supported_by(self, dim: usize) -> bool {
        Self::presets_for_dim(dim).contains(&self)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Front => strings::PRESET_FRONT,
            Self::Top => strings::PRESET_TOP,
            Self::Right => strings::PRESET_RIGHT,
            Self::Iso => strings::PRESET_ISO,
            Self::Xy => strings::PRESET_XY,
        }
    }

    /// Target camera `(yaw, pitch)` in radians.
    pub fn yaw_pitch(self) -> (f64, f64) {
        match self {
            Self::Front => (-FRAC_PI_2, 0.0),
            Self::Top | Self::Xy => (0.0, FRAC_PI_2),
            Self::Right => (0.0, 0.0),
            Self::Iso => (ISO_YAW, ISO_PITCH),
        }
    }

    /// View preset hinted by clicking an orientation-gizmo axis.
    pub fn for_axis(dim: usize, axis: Axis) -> Option<Self> {
        match (dim, axis) {
            (2, Axis::X | Axis::Y) => Some(Self::Xy),
            (3, Axis::X) => Some(Self::Right),
            (3, Axis::Y) => Some(Self::Front),
            (3, Axis::Z) => Some(Self::Top),
            _ => None,
        }
    }
}

/// A world axis projected into the view plane for the orientation gizmo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisIndicator {
    pub axis: Axis,
    /// View-plane direction: `+x` right, `+y` up (unit world axis projected).
    pub screen: [f64; 2],
    /// Positive when the axis points toward the viewer, negative away.
    pub toward_viewer: f64,
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn orientation_axes(basis: &CameraBasis) -> [AxisIndicator; 3] {
    Axis::ALL.map(|axis| {
        let direction = axis.world_direction();
        AxisIndicator {
            axis,
            screen: [dot3(direction, basis.right), dot3(direction, basis.up)],
            toward_viewer: -dot3(direction, basis.forward),
        }
    })
}

const TARGET_SCALE_BAR_PX: f64 = 90.0;

/// World-length to pixel-length scale reference shown in 2D views.
#[derive(Debug, Clone, PartialEq)]
pub struct ScaleReference {
    pub world_length: f64,
    pub pixel_length: f64,
    pub label: String,
}

impl ScaleReference {
    pub(crate) fn for_camera(camera: &Camera, viewport_size: [f64; 2]) -> Option<Self> {
        if viewport_size[0] <= 0.0
            || viewport_size[1] <= 0.0
            || !camera.distance.is_finite()
            || camera.distance <= 0.0
            || !camera.fov_y.is_finite()
        {
            return None;
        }
        let world_height = 2.0 * camera.distance * (camera.fov_y * 0.5).tan();
        if !world_height.is_finite() || world_height <= 0.0 {
            return None;
        }
        let pixels_per_world = viewport_size[1] / world_height;
        let world_length = nice_length(TARGET_SCALE_BAR_PX / pixels_per_world);
        if !world_length.is_finite() || world_length <= 0.0 {
            return None;
        }
        Some(Self {
            world_length,
            pixel_length: world_length * pixels_per_world,
            label: format!("{} m", format_length(world_length)),
        })
    }
}

/// Largest 1/2/5 × 10ⁿ value not exceeding `raw`.
fn nice_length(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let exponent = raw.log10().floor();
    let base = 10.0_f64.powf(exponent);
    let fraction = raw / base;
    let nice = if fraction >= 5.0 {
        5.0
    } else if fraction >= 2.0 {
        2.0
    } else {
        1.0
    };
    nice * base
}

fn format_length(value: f64) -> String {
    let decimals = if value >= 100.0 {
        0
    } else if value >= 10.0 {
        1
    } else if value >= 1.0 {
        2
    } else {
        3
    };
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

/// Pure viewport chrome state: presets, orientation gizmo axes and 2D scale.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewChrome {
    pub dim: usize,
    pub presets: &'static [ViewPreset],
    pub active_preset: Option<ViewPreset>,
    pub axes: [AxisIndicator; 3],
    axis_count: usize,
    pub scale: Option<ScaleReference>,
}

impl ViewChrome {
    pub(crate) fn new(dim: usize, camera: &Camera, viewport_size: [f64; 2]) -> Self {
        let basis = camera.basis();
        let axes = orientation_axes(&basis);
        let is_2d = dim == 2;
        Self {
            dim,
            presets: ViewPreset::presets_for_dim(dim),
            active_preset: active_preset(dim, camera),
            axes,
            axis_count: if is_2d { 2 } else { 3 },
            scale: if is_2d {
                ScaleReference::for_camera(camera, viewport_size)
            } else {
                None
            },
        }
    }

    pub fn visible_axes(&self) -> &[AxisIndicator] {
        &self.axes[..self.axis_count]
    }

    pub fn is_2d(&self) -> bool {
        self.dim == 2
    }
}

fn angle_delta(a: f64, b: f64) -> f64 {
    let delta = (a - b).rem_euclid(TAU);
    delta.min(TAU - delta)
}

pub(crate) fn active_preset(dim: usize, camera: &Camera) -> Option<ViewPreset> {
    ViewPreset::presets_for_dim(dim)
        .iter()
        .copied()
        .find(|preset| {
            let (yaw, pitch) = preset.yaw_pitch();
            angle_delta(camera.yaw, yaw) < 1e-6 && (camera.pitch - pitch).abs() < 1e-6
        })
}

#[cfg(test)]
mod tests {
    use approx::assert_abs_diff_eq;

    use super::*;
    use crate::viewport::camera::Bounds;

    fn camera_for(preset: ViewPreset) -> Camera {
        let (yaw, pitch) = preset.yaw_pitch();
        let mut camera = Camera::default();
        camera.set_view_angles(yaw, pitch);
        camera
    }

    fn axis_for(axes: &[AxisIndicator; 3], axis: Axis) -> AxisIndicator {
        *axes
            .iter()
            .find(|indicator| indicator.axis == axis)
            .expect("all three axes present")
    }

    fn assert_screen(indicator: AxisIndicator, expected: [f64; 2]) {
        assert_abs_diff_eq!(indicator.screen[0], expected[0], epsilon = 1e-9);
        assert_abs_diff_eq!(indicator.screen[1], expected[1], epsilon = 1e-9);
    }

    #[test]
    fn view_presets_map_to_expected_camera_orientations() {
        let front = camera_for(ViewPreset::Front);
        let axes = orientation_axes(&front.basis());
        assert_screen(axis_for(&axes, Axis::X), [1.0, 0.0]);
        assert_screen(axis_for(&axes, Axis::Y), [0.0, 0.0]);
        assert_screen(axis_for(&axes, Axis::Z), [0.0, 1.0]);
        assert_abs_diff_eq!(axis_for(&axes, Axis::Y).toward_viewer, -1.0, epsilon = 1e-9);

        let top = camera_for(ViewPreset::Top);
        let axes = orientation_axes(&top.basis());
        assert_screen(axis_for(&axes, Axis::X), [1.0, 0.0]);
        assert_screen(axis_for(&axes, Axis::Y), [0.0, 1.0]);
        assert_screen(axis_for(&axes, Axis::Z), [0.0, 0.0]);
        assert_abs_diff_eq!(axis_for(&axes, Axis::Z).toward_viewer, 1.0, epsilon = 1e-9);

        let right = camera_for(ViewPreset::Right);
        let axes = orientation_axes(&right.basis());
        assert_screen(axis_for(&axes, Axis::X), [0.0, 0.0]);
        assert_screen(axis_for(&axes, Axis::Y), [1.0, 0.0]);
        assert_screen(axis_for(&axes, Axis::Z), [0.0, 1.0]);
        assert_abs_diff_eq!(axis_for(&axes, Axis::X).toward_viewer, 1.0, epsilon = 1e-9);

        let iso = camera_for(ViewPreset::Iso);
        let axes = orientation_axes(&iso.basis());
        for indicator in axes {
            let length = (indicator.screen[0] * indicator.screen[0]
                + indicator.screen[1] * indicator.screen[1])
                .sqrt();
            assert!(
                length > 0.2,
                "iso view should show every axis foreshortened"
            );
        }

        let xy = camera_for(ViewPreset::Xy);
        let axes = orientation_axes(&xy.basis());
        assert_screen(axis_for(&axes, Axis::X), [1.0, 0.0]);
        assert_screen(axis_for(&axes, Axis::Y), [0.0, 1.0]);
        assert_screen(axis_for(&axes, Axis::Z), [0.0, 0.0]);
        assert_abs_diff_eq!(axis_for(&axes, Axis::Z).toward_viewer, 1.0, epsilon = 1e-9);
    }

    #[test]
    fn view_chrome_reports_orientation_scale_and_mode_presets() {
        let bounds = Bounds {
            min: [0.0, 0.0, 0.0],
            max: [4.0, 2.0, 0.0],
        };
        let camera_2d = Camera::initial(bounds, 2, 4.0 / 3.0);
        let chrome = ViewChrome::new(2, &camera_2d, [800.0, 600.0]);
        assert_eq!(chrome.dim, 2);
        assert!(chrome.is_2d());
        assert_eq!(chrome.presets, &[ViewPreset::Xy]);
        assert_eq!(chrome.active_preset, Some(ViewPreset::Xy));
        assert_eq!(chrome.visible_axes().len(), 2);
        assert_eq!(chrome.visible_axes()[0].axis, Axis::X);
        assert_eq!(chrome.visible_axes()[1].axis, Axis::Y);
        let scale = chrome.scale.expect("2D chrome exposes scale reference");
        assert!(scale.world_length > 0.0);
        assert!((30.0..=TARGET_SCALE_BAR_PX).contains(&scale.pixel_length));
        assert!(scale.label.ends_with(" m"));

        let chrome_3d = ViewChrome::new(3, &Camera::default(), [800.0, 600.0]);
        assert_eq!(chrome_3d.dim, 3);
        assert!(!chrome_3d.is_2d());
        assert_eq!(chrome_3d.presets.len(), 4);
        assert_eq!(chrome_3d.active_preset, Some(ViewPreset::Iso));
        assert_eq!(chrome_3d.visible_axes().len(), 3);
        assert!(chrome_3d.scale.is_none());
    }

    #[test]
    fn scale_reference_tracks_camera_fov_and_zoom() {
        let camera = Camera::default();
        let scale = ScaleReference::for_camera(&camera, [800.0, 600.0]).unwrap();
        assert_abs_diff_eq!(scale.world_length, 1.0, epsilon = 1e-12);
        assert_abs_diff_eq!(scale.pixel_length, 72.426_406_871_192_84, epsilon = 1e-9);
        assert_eq!(scale.label, "1 m");

        let mut zoomed_out = camera;
        zoomed_out.zoom(-400.0);
        let zoomed_scale = ScaleReference::for_camera(&zoomed_out, [800.0, 600.0]).unwrap();
        assert!(zoomed_scale.world_length > scale.world_length);
        assert!(ScaleReference::for_camera(&camera, [0.0, 600.0]).is_none());
    }

    #[test]
    fn active_preset_matches_angle_equivalents_and_axes_map_to_views() {
        let mut camera = Camera::default();
        assert_eq!(active_preset(3, &camera), Some(ViewPreset::Iso));
        camera.set_view_angles(3.0 * FRAC_PI_2, 0.0);
        assert_eq!(active_preset(3, &camera), Some(ViewPreset::Front));
        camera.set_view_angles(0.0, 0.0);
        assert_eq!(active_preset(3, &camera), Some(ViewPreset::Right));
        assert_eq!(active_preset(2, &camera), None);
        camera.set_view_angles(0.0, FRAC_PI_2);
        assert_eq!(active_preset(3, &camera), Some(ViewPreset::Top));
        assert_eq!(active_preset(2, &camera), Some(ViewPreset::Xy));
        camera.orbit(17.0, 11.0);
        assert_eq!(active_preset(3, &camera), None);

        assert_eq!(ViewPreset::for_axis(3, Axis::X), Some(ViewPreset::Right));
        assert_eq!(ViewPreset::for_axis(3, Axis::Y), Some(ViewPreset::Front));
        assert_eq!(ViewPreset::for_axis(3, Axis::Z), Some(ViewPreset::Top));
        assert_eq!(ViewPreset::for_axis(2, Axis::X), Some(ViewPreset::Xy));
        assert_eq!(ViewPreset::for_axis(2, Axis::Y), Some(ViewPreset::Xy));
        assert_eq!(ViewPreset::for_axis(2, Axis::Z), None);
    }

    #[test]
    fn presets_are_mode_specific_and_labelled() {
        assert_eq!(ViewPreset::presets_for_dim(2), &[ViewPreset::Xy]);
        assert_eq!(
            ViewPreset::presets_for_dim(3),
            &[
                ViewPreset::Front,
                ViewPreset::Top,
                ViewPreset::Right,
                ViewPreset::Iso
            ]
        );
        assert!(ViewPreset::Xy.supported_by(2));
        assert!(!ViewPreset::Xy.supported_by(3));
        assert!(ViewPreset::Front.supported_by(3));
        assert!(!ViewPreset::Front.supported_by(2));
        assert_eq!(ViewPreset::Front.label(), "前视");
        assert_eq!(ViewPreset::Top.label(), "顶视");
        assert_eq!(ViewPreset::Right.label(), "右视");
        assert_eq!(ViewPreset::Iso.label(), "等轴测");
        assert_eq!(ViewPreset::Xy.label(), "XY");
        assert_abs_diff_eq!(ViewPreset::Top.yaw_pitch().1, FRAC_PI_2, epsilon = 1e-12);
        assert_abs_diff_eq!(ViewPreset::Xy.yaw_pitch().1, FRAC_PI_2, epsilon = 1e-12);
    }
}
