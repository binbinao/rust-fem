//! Deep viewport module: mesh surface preparation, camera math, picking, and
//! wgpu rendering behind a narrow CPU-facing interface.
//!
//! `AppState` owns `Viewport` and feeds it a read-only `Mesh` whenever the
//! project mesh changes. UI code calls camera commands and paints the viewport;
//! picking events are returned to `AppState`, which owns selection state.

mod camera;
mod navigation;
mod render;
mod scene;

use std::sync::{Arc, Mutex};

use rust_fem::mesh::Mesh;

use camera::Camera;

pub use navigation::{Axis, AxisIndicator, ScaleReference, ViewChrome, ViewPreset};
pub(crate) use render::GpuBufferError;
pub(crate) use scene::Scene;

/// Selection highlight passed from `AppState` to the viewport renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Highlight {
    #[default]
    None,
    PhysicalGroup(usize),
    Node(usize),
}

/// Picking result emitted by the viewport for `AppState` to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportEvent {
    SelectPhysicalGroup(usize),
    SelectNode(usize),
}

/// Depth buffer bits configured on both eframe's `NativeOptions` and the
/// viewport depth pipeline.
pub const DEPTH_BUFFER_BITS: u8 = 24;
/// Multisampling count configured on both eframe's `NativeOptions` and the
/// viewport pipelines (`0` means single-sampled).
pub const MULTISAMPLING: u16 = 0;

/// Install viewport GPU resources into the eframe render state.
///
/// Must be called once from the native app creation context. Headless tests
/// never call this and never require a GPU.
pub fn install_gpu(render_state: &eframe::egui_wgpu::RenderState) {
    render::install_gpu(render_state, DEPTH_BUFFER_BITS, MULTISAMPLING);
}

pub struct Viewport {
    scene: Option<Scene>,
    camera: Camera,
    revision: u64,
    fit_requested: bool,
    result: Option<render::ResultRenderData>,
    gpu_error: Arc<Mutex<Option<GpuBufferError>>>,
}

impl Default for Viewport {
    fn default() -> Self {
        Self::new()
    }
}

impl Viewport {
    pub fn new() -> Self {
        Self {
            scene: None,
            camera: Camera::default(),
            revision: 0,
            fit_requested: false,
            result: None,
            gpu_error: Arc::new(Mutex::new(None)),
        }
    }

    pub fn has_scene(&self) -> bool {
        self.scene.is_some()
    }

    /// Rebuild the reference surface triangulation and CPU BVH once for a
    /// replaced Mesh, then request a fit on the next layout pass. 2D meshes
    /// start in top view looking down `-Z`.
    pub fn set_mesh(&mut self, mesh: &Mesh) {
        let scene = Scene::from_mesh(mesh);
        self.install_scene(mesh.dim, scene);
    }

    /// Install CPU-prepared scene data produced by a background mesh job.
    pub(crate) fn set_prepared_mesh(&mut self, dim: usize, scene: Scene) {
        self.install_scene(dim, scene);
    }

    fn install_scene(&mut self, dim: usize, scene: Scene) {
        self.camera = Camera::initial(scene.bounds, dim, 16.0 / 9.0);
        self.scene = Some(scene);
        self.revision = self.revision.wrapping_add(1);
        self.fit_requested = true;
        self.result = None;
        if let Ok(mut slot) = self.gpu_error.lock() {
            *slot = None;
        }
    }

    pub fn clear_mesh(&mut self) {
        self.scene = None;
        self.camera = Camera::default();
        self.revision = self.revision.wrapping_add(1);
        self.fit_requested = false;
        self.result = None;
        if let Ok(mut slot) = self.gpu_error.lock() {
            *slot = None;
        }
    }

    /// Set CPU-cached result buffers for rendering. Revisions let the GPU
    /// upload displacement/scalar buffers only when they actually change.
    #[allow(clippy::too_many_arguments)]
    pub fn set_result_frame(
        &mut self,
        result_revision: u64,
        field_revision: u64,
        displacement: Arc<Vec<[f32; 3]>>,
        scalar_values: Arc<Vec<f32>>,
        deform_factor: f64,
        color_range: [f64; 2],
    ) {
        self.result = Some(render::ResultRenderData {
            result_revision,
            field_revision,
            displacement,
            scalar_values,
            deform_factor: deform_factor as f32,
            color_range: [color_range[0] as f32, color_range[1] as f32],
        });
    }

    pub fn clear_result(&mut self) {
        self.result = None;
    }

    pub fn has_result(&self) -> bool {
        self.result.is_some()
    }

    pub(crate) fn gpu_error(&self) -> Option<GpuBufferError> {
        self.gpu_error.lock().ok().and_then(|slot| slot.clone())
    }

    #[cfg(test)]
    pub(crate) fn set_gpu_error_for_test(&mut self, error: Option<GpuBufferError>) {
        if let Ok(mut slot) = self.gpu_error.lock() {
            *slot = error;
        }
    }

    /// True once after a Mesh replacement until the viewport fits its bounds.
    pub fn take_fit_request(&mut self) -> bool {
        std::mem::take(&mut self.fit_requested)
    }

    /// Apply a view-preset orientation without changing the Mesh, scene or
    /// zoom/target. Presets that do not belong to the current mesh dimension
    /// are ignored.
    pub fn apply_preset(&mut self, preset: ViewPreset) {
        let Some(scene) = &self.scene else {
            return;
        };
        if !preset.supported_by(scene.dim) {
            return;
        }
        let (yaw, pitch) = preset.yaw_pitch();
        self.camera.set_view_angles(yaw, pitch);
    }

    /// Preset matching the current camera orientation, if any.
    pub fn active_preset(&self) -> Option<ViewPreset> {
        let scene = self.scene.as_ref()?;
        navigation::active_preset(scene.dim, &self.camera)
    }

    /// Pure navigation-chrome state for the current camera and mode.
    pub fn view_chrome(&self, viewport_size: [f64; 2]) -> Option<ViewChrome> {
        let scene = self.scene.as_ref()?;
        Some(ViewChrome::new(scene.dim, &self.camera, viewport_size))
    }

    pub fn fit_view(&mut self, viewport_size: [f64; 2]) {
        let Some(scene) = &self.scene else {
            return;
        };
        let aspect = if viewport_size[0] > 0.0 && viewport_size[1] > 0.0 {
            viewport_size[0] / viewport_size[1]
        } else {
            16.0 / 9.0
        };
        self.camera.fit_bounds(&scene.bounds, aspect);
        self.fit_requested = false;
    }

    pub fn orbit(&mut self, dx_px: f64, dy_px: f64) {
        self.camera.orbit(dx_px, dy_px);
    }

    pub fn pan(&mut self, dx_px: f64, dy_px: f64, viewport_size: [f64; 2]) {
        self.camera.pan(dx_px, dy_px, viewport_size);
    }

    pub fn zoom(&mut self, scroll_delta: f64) {
        self.camera.zoom(scroll_delta);
    }

    /// Pick a node (screen tolerance) or physical group (boundary edge/face).
    pub fn pick(&self, screen: [f64; 2], viewport_size: [f64; 2]) -> Option<ViewportEvent> {
        if viewport_size[0] <= 0.0 || viewport_size[1] <= 0.0 {
            return None;
        }
        let scene = self.scene.as_ref()?;
        if let Some(node) = scene.pick_node(
            &self.camera,
            screen,
            viewport_size,
            scene::NODE_PICK_TOLERANCE_PX,
        ) {
            return Some(ViewportEvent::SelectNode(node));
        }
        scene
            .pick_group(
                &self.camera,
                screen,
                viewport_size,
                scene::EDGE_PICK_TOLERANCE_PX,
            )
            .map(ViewportEvent::SelectPhysicalGroup)
    }

    /// Pick only a boundary Physical Group with the requested dimension.
    ///
    /// Nodes and incompatible groups are ignored; used by Viewport Target Pick.
    pub fn pick_group_filtered(
        &self,
        screen: [f64; 2],
        viewport_size: [f64; 2],
        dimension: usize,
    ) -> Option<usize> {
        if viewport_size[0] <= 0.0 || viewport_size[1] <= 0.0 {
            return None;
        }
        let scene = self.scene.as_ref()?;
        scene.pick_group_in_dimension(
            &self.camera,
            screen,
            viewport_size,
            scene::EDGE_PICK_TOLERANCE_PX,
            dimension,
        )
    }

    /// Project a 0-based mesh node index to viewport point coordinates.
    pub fn project_node(&self, node_index: usize, viewport_size: [f64; 2]) -> Option<[f64; 2]> {
        let scene = self.scene.as_ref()?;
        let point = *scene.vertices.get(node_index)?;
        self.camera.project(point, viewport_size)
    }

    fn result_display_position(&self, node_index: usize) -> Option<[f64; 3]> {
        let scene = self.scene.as_ref()?;
        let base = *scene.vertices.get(node_index)?;
        let Some(result) = &self.result else {
            return Some(base);
        };
        let displacement = result.displacement.get(node_index)?;
        let factor = result.deform_factor as f64;
        Some([
            base[0] + factor * displacement[0] as f64,
            base[1] + factor * displacement[1] as f64,
            base[2] + factor * displacement[2] as f64,
        ])
    }

    /// Project a node using its current displayed (deformed) position when a
    /// result frame is active.
    pub fn project_result_node(
        &self,
        node_index: usize,
        viewport_size: [f64; 2],
    ) -> Option<[f64; 2]> {
        let point = self.result_display_position(node_index)?;
        self.camera.project(point, viewport_size)
    }

    /// Pick the nearest visible node using current displayed positions.
    ///
    /// This is an O(N_surface) screen-space scan with no BVH rebuild and no
    /// GPU ID-buffer; ties prefer the lowest 0-based node index.
    pub fn pick_result_node(&self, screen: [f64; 2], viewport_size: [f64; 2]) -> Option<usize> {
        if viewport_size[0] <= 0.0 || viewport_size[1] <= 0.0 || self.result.is_none() {
            return None;
        }
        let scene = self.scene.as_ref()?;
        let tolerance_sq = scene::NODE_PICK_TOLERANCE_PX * scene::NODE_PICK_TOLERANCE_PX;
        let basis = self.camera.basis();
        let mut best: Option<(f64, usize)> = None;
        for &index in scene.pickable_nodes() {
            let Some(point) = self.result_display_position(index) else {
                continue;
            };
            let Some(projected) = self.camera.project_with_basis(&basis, point, viewport_size)
            else {
                continue;
            };
            let dx = projected[0] - screen[0];
            let dy = projected[1] - screen[1];
            let distance_sq = dx * dx + dy * dy;
            if distance_sq <= tolerance_sq
                && match best {
                    None => true,
                    Some((best_distance, best_index)) => {
                        distance_sq < best_distance
                            || (distance_sq == best_distance && index < best_index)
                    }
                }
            {
                best = Some((distance_sq, index));
            }
        }
        best.map(|(_, index)| index)
    }

    /// Add the wgpu paint callback to `ui` for `rect`.
    pub fn paint(&self, ui: &mut egui::Ui, rect: egui::Rect, highlight: Highlight) {
        let Some(scene) = &self.scene else {
            return;
        };
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let aspect = (rect.width() as f64 / rect.height() as f64).max(1e-6);
        let view_proj = self.camera.view_projection_matrix(aspect).to_cols_f32();
        let callback = render::ViewportCallback {
            revision: self.revision,
            scene: Arc::clone(&scene.render),
            view_proj,
            highlight,
            result: self.result.clone(),
            gpu_error: Arc::clone(&self.gpu_error),
        };
        let paint_callback = eframe::egui_wgpu::Callback::new_paint_callback(rect, callback);
        ui.painter().add(egui::Shape::Callback(paint_callback));
    }
}

#[cfg(test)]
mod tests {
    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use rust_fem::mesh::{structured_hex, structured_quad};

    use super::*;

    #[test]
    fn two_d_mesh_fits_xy_top_view_and_projects_corners() {
        let mesh = structured_quad(2, 1, 4.0, 2.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        assert!(viewport.has_scene());
        assert!(viewport.take_fit_request());
        assert!(!viewport.take_fit_request());
        viewport.fit_view([800.0, 600.0]);

        let min = viewport.project_node(0, [800.0, 600.0]).unwrap();
        let max = viewport.project_node(5, [800.0, 600.0]).unwrap();
        assert!(min[0] > 0.0 && min[0] < max[0] && max[0] < 800.0);
        assert!(max[1] > 0.0 && max[1] < min[1] && min[1] < 600.0);
        assert_relative_eq!((min[0] + max[0]) * 0.5, 400.0, epsilon = 1e-6);
        assert_relative_eq!((min[1] + max[1]) * 0.5, 300.0, epsilon = 1e-6);
    }

    #[test]
    fn result_node_pick_uses_deformed_display_position_and_tolerance() {
        let mesh = structured_quad(2, 1, 2.0, 1.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        viewport.fit_view([800.0, 600.0]);
        let node_count = mesh.nodes.len();
        let base_screen = viewport.project_node(0, [800.0, 600.0]).unwrap();
        assert!(
            viewport
                .pick_result_node(base_screen, [800.0, 600.0])
                .is_none()
        );

        let mut displacement = vec![[0.0_f32, 0.0, 0.0]; node_count];
        displacement[0] = [0.25, 0.0, 0.0];
        let scalars = std::sync::Arc::new(vec![0.0_f32; node_count]);
        viewport.set_result_frame(
            1,
            1,
            std::sync::Arc::new(displacement.clone()),
            scalars.clone(),
            1.0,
            [0.0, 1.0],
        );
        let deformed_screen = viewport.project_result_node(0, [800.0, 600.0]).unwrap();
        assert!((deformed_screen[0] - base_screen[0]).abs() > 20.0);
        assert_eq!(
            viewport.pick_result_node(deformed_screen, [800.0, 600.0]),
            Some(0)
        );
        assert_eq!(
            viewport.pick_result_node(
                [deformed_screen[0] + 11.0, deformed_screen[1]],
                [800.0, 600.0]
            ),
            None,
        );
        assert_eq!(
            viewport.pick_result_node(
                [deformed_screen[0] + 4.0, deformed_screen[1]],
                [800.0, 600.0]
            ),
            Some(0)
        );

        // Undeformed (deform_factor = 0) picks at the base position.
        viewport.set_result_frame(
            1,
            1,
            std::sync::Arc::new(displacement),
            scalars,
            0.0,
            [0.0, 1.0],
        );
        let undeformed_screen = viewport.project_result_node(0, [800.0, 600.0]).unwrap();
        assert_abs_diff_eq!(undeformed_screen[0], base_screen[0], epsilon = 1e-6);
        assert_eq!(
            viewport.pick_result_node(base_screen, [800.0, 600.0]),
            Some(0)
        );
        let event = viewport.pick(base_screen, [800.0, 600.0]);
        assert_eq!(event, Some(ViewportEvent::SelectNode(0)));
    }

    #[test]
    fn result_node_pick_works_in_three_d_with_deformed_positions() {
        let mesh = rust_fem::mesh::structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        viewport.fit_view([800.0, 600.0]);
        let node_count = mesh.nodes.len();
        let mut displacement = vec![[0.0_f32, 0.0, 0.0]; node_count];
        displacement[0] = [0.0, 0.0, 0.5];
        viewport.set_result_frame(
            1,
            1,
            std::sync::Arc::new(displacement),
            std::sync::Arc::new(vec![0.0_f32; node_count]),
            1.0,
            [0.0, 1.0],
        );
        let base = viewport.project_node(0, [800.0, 600.0]).unwrap();
        let displayed = viewport.project_result_node(0, [800.0, 600.0]).unwrap();
        assert!((displayed[0] - base[0]).abs() + (displayed[1] - base[1]).abs() > 1.0);
        assert_eq!(
            viewport.pick_result_node(displayed, [800.0, 600.0]),
            Some(0)
        );
    }

    #[test]
    fn node_pick_returns_node_event() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        viewport.fit_view([800.0, 600.0]);
        let pos = viewport.project_node(0, [800.0, 600.0]).unwrap();
        assert_eq!(
            viewport.pick(pos, [800.0, 600.0]),
            Some(ViewportEvent::SelectNode(0))
        );
    }

    #[test]
    fn two_d_boundary_pick_returns_physical_group_event() {
        let mesh = structured_quad(4, 4, 4.0, 4.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        viewport.fit_view([800.0, 600.0]);
        let a = viewport.project_node(0, [800.0, 600.0]).unwrap();
        let b = viewport.project_node(1, [800.0, 600.0]).unwrap();
        let midpoint = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        assert_eq!(
            viewport.pick(midpoint, [800.0, 600.0]),
            Some(ViewportEvent::SelectPhysicalGroup(0))
        );
    }

    #[test]
    fn three_d_top_view_picks_boundary_face_group() {
        let mesh = structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        // Replace the 3D default view with a top view through the same camera math.
        viewport.camera.yaw = 0.0;
        viewport.camera.pitch = std::f64::consts::FRAC_PI_2;
        viewport.fit_view([800.0, 600.0]);
        assert_eq!(
            viewport.pick([400.0, 300.0], [800.0, 600.0]),
            Some(ViewportEvent::SelectPhysicalGroup(5))
        );
    }

    #[test]
    fn replacing_mesh_rebuilds_scene_and_resets_view_fit() {
        let mut viewport = Viewport::new();
        viewport.set_mesh(&structured_quad(1, 1, 1.0, 1.0, false));
        assert!(viewport.take_fit_request());
        viewport.fit_view([800.0, 600.0]);
        assert!(!viewport.take_fit_request());

        viewport.set_mesh(&structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false));
        assert!(viewport.take_fit_request());
        assert!(
            (viewport.camera.pitch - std::f64::consts::FRAC_PI_2).abs() > 1e-3,
            "replacement 3D mesh should use the default perspective orbit view"
        );
        assert!(viewport.project_node(7, [800.0, 600.0]).is_some());
    }

    #[test]
    fn presets_are_pure_camera_state_and_report_active_preset() {
        let mesh = rust_fem::mesh::structured_hex(1, 1, 1, 1.0, 1.0, 1.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        let revision = viewport.revision;
        viewport.fit_view([800.0, 600.0]);
        let target = viewport.camera.target;
        let distance = viewport.camera.distance;
        assert_eq!(viewport.active_preset(), Some(ViewPreset::Iso));

        for preset in [
            ViewPreset::Front,
            ViewPreset::Top,
            ViewPreset::Right,
            ViewPreset::Iso,
        ] {
            viewport.apply_preset(preset);
            assert_eq!(viewport.active_preset(), Some(preset));
            let (yaw, pitch) = preset.yaw_pitch();
            assert_relative_eq!(viewport.camera.yaw, yaw, epsilon = 1e-12);
            assert_relative_eq!(viewport.camera.pitch, pitch, epsilon = 1e-12);
            assert_eq!(viewport.camera.target, target);
            assert_eq!(viewport.camera.distance, distance);
            assert_eq!(viewport.revision, revision);
            assert!(viewport.project_node(0, [800.0, 600.0]).is_some());
        }

        // 2D-only preset is ignored on a 3D scene.
        viewport.apply_preset(ViewPreset::Xy);
        assert_eq!(viewport.active_preset(), Some(ViewPreset::Iso));

        viewport.orbit(13.0, -7.0);
        assert_eq!(viewport.active_preset(), None);
        let chrome = viewport.view_chrome([800.0, 600.0]).unwrap();
        assert_eq!(chrome.dim, 3);
        assert_eq!(chrome.presets.len(), 4);
        assert!(chrome.scale.is_none());
    }

    #[test]
    fn two_d_viewport_offsets_xy_scale_and_ignores_3d_presets() {
        let mesh = structured_quad(2, 1, 4.0, 2.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        viewport.fit_view([800.0, 600.0]);
        assert_eq!(viewport.active_preset(), Some(ViewPreset::Xy));
        let chrome = viewport.view_chrome([800.0, 600.0]).unwrap();
        assert_eq!(chrome.dim, 2);
        assert_eq!(chrome.visible_axes().len(), 2);
        assert!(chrome.scale.is_some());

        viewport.apply_preset(ViewPreset::Front);
        assert_eq!(viewport.active_preset(), Some(ViewPreset::Xy));

        viewport.orbit(100.0, 40.0);
        assert_eq!(viewport.active_preset(), None);
        viewport.apply_preset(ViewPreset::Xy);
        assert_eq!(viewport.active_preset(), Some(ViewPreset::Xy));
        assert_relative_eq!(viewport.camera.yaw, 0.0, epsilon = 1e-12);
        assert_relative_eq!(
            viewport.camera.pitch,
            std::f64::consts::FRAC_PI_2,
            epsilon = 1e-12
        );
        assert!(viewport.view_chrome([800.0, 600.0]).is_some());
    }

    #[test]
    fn clear_mesh_removes_scene_and_picking() {
        let mesh = structured_quad(1, 1, 1.0, 1.0, false);
        let mut viewport = Viewport::new();
        viewport.set_mesh(&mesh);
        viewport.clear_mesh();
        assert!(!viewport.has_scene());
        assert_eq!(viewport.pick([400.0, 300.0], [800.0, 600.0]), None);
        assert!(viewport.project_node(0, [800.0, 600.0]).is_none());
    }
}
