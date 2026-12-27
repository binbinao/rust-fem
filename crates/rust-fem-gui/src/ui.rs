//! egui rendering for the Classic CAE four-zone desktop shell.

use std::path::PathBuf;
use std::time::Duration;

use egui::{Align, Button, Color32, ComboBox, DragValue, Layout, RichText, TextEdit};

use crate::app::{
    AppState, DiagnosticSeverity, DirtyDecision, MaterialEditor, MaterialErrors, PendingAction,
    TreeSelection, allowed_material_kinds,
};

enum MaterialTextField {
    YoungsModulus,
    PoissonRatio,
}

fn material_text_field(
    editor: &mut MaterialEditor,
    ui: &mut egui::Ui,
    field: MaterialTextField,
    label_text: &str,
    hint: &str,
) -> bool {
    let label = ui.label(label_text);
    let text = match field {
        MaterialTextField::YoungsModulus => &mut editor.youngs_modulus_text,
        MaterialTextField::PoissonRatio => &mut editor.poisson_ratio_text,
    };
    let changed = ui
        .add(TextEdit::singleline(text).hint_text(hint))
        .labelled_by(label.id)
        .changed();
    if changed {
        editor.defined = true;
    }
    changed
}

pub fn show(app: &mut AppState, ui: &mut egui::Ui) {
    app.poll_jobs();
    handle_shortcuts(app, ui);

    top_menu(app, ui);
    top_toolbar(app, ui);
    bottom_diagnostics(app, ui);
    left_tree(app, ui);
    right_inspector(app, ui);
    central_viewport(app, ui);
    dirty_modal(app, ui);

    if app.take_close_command() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
    if app.is_loading_mesh() {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

fn handle_shortcuts(app: &mut AppState, ui: &mut egui::Ui) {
    let save_shortcut =
        ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::S));
    if save_shortcut && app.dirty_prompt.is_none() && app.can_save() {
        let _ = app.save();
    }
}

fn top_menu(app: &mut AppState, ui: &mut egui::Ui) {
    egui::Panel::top("menu_bar")
        .resizable(false)
        .show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New Analysis Case").clicked() {
                        ui.close();
                        if let Some(path) = pick_new_case_path() {
                            app.request_new_case(path);
                        }
                    }
                    if ui.button("Open Analysis Case").clicked() {
                        ui.close();
                        if let Some(path) = pick_open_case_path() {
                            app.request_open_case(path);
                        }
                    }
                    ui.separator();
                    let save_hint = "Save requires a loaded Mesh and a valid Material";
                    if ui
                        .add_enabled(app.can_save(), Button::new("Save"))
                        .on_disabled_hover_text(save_hint)
                        .clicked()
                    {
                        ui.close();
                        let _ = app.save();
                    }
                    if ui.button("Save As").clicked() {
                        ui.close();
                        if let Some(path) = pick_save_as_path(app) {
                            let _ = app.save_as(path);
                        }
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ui.close();
                        app.request_close();
                    }
                });
                ui.menu_button("Analysis", |ui| {
                    ui.add_enabled(false, Button::new("Check Model"))
                        .on_disabled_hover_text("Analysis workflow is added in a later slice");
                    ui.add_enabled(false, Button::new("Solve"))
                        .on_disabled_hover_text("Analysis workflow is added in a later slice");
                });
                ui.menu_button("Help", |ui| {
                    ui.label("rust-fem Pre/Post Processor");
                });
            });
        });
}

fn top_toolbar(app: &mut AppState, ui: &mut egui::Ui) {
    egui::Panel::top("toolbar").resizable(false).show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button("New Analysis Case").clicked()
                && let Some(path) = pick_new_case_path()
            {
                app.request_new_case(path);
            }
            if ui.button("Open Analysis Case").clicked()
                && let Some(path) = pick_open_case_path()
            {
                app.request_open_case(path);
            }
            if ui
                .add_enabled(app.can_save(), Button::new("Save"))
                .on_disabled_hover_text("Save requires a loaded Mesh and a valid Material")
                .clicked()
            {
                let _ = app.save();
            }
            if ui.button("Save As").clicked()
                && let Some(path) = pick_save_as_path(app)
            {
                let _ = app.save_as(path);
            }
            ui.separator();
            ui.add_enabled(false, Button::new("Check Model"))
                .on_disabled_hover_text("Analysis workflow is added in a later slice");
            ui.add_enabled(false, Button::new("Solve"))
                .on_disabled_hover_text("Analysis workflow is added in a later slice");
            ui.separator();
            if app.is_loading_mesh() {
                ui.label("Loading Mesh…");
            }
            if let Some(project) = app.project() {
                let name = project
                    .case_path()
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "case.json".to_string());
                let state = if project.is_dirty() {
                    "Unsaved"
                } else {
                    "Saved"
                };
                ui.label(format!("Analysis Case: {name} · {state}"));
            } else {
                ui.label("No Analysis Case open");
            }
        });
    });
}

fn left_tree(app: &mut AppState, ui: &mut egui::Ui) {
    egui::Panel::left("model_tree")
        .resizable(true)
        .default_size(250.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading("Model");
            if app.project.is_some() {
                tree_row(app, ui, TreeSelection::Mesh, "Mesh");
                let has_mesh = app
                    .project
                    .as_ref()
                    .and_then(|project| project.mesh.as_ref())
                    .is_some();
                if has_mesh {
                    let physical_groups = app
                        .project
                        .as_ref()
                        .and_then(|project| project.mesh.as_ref())
                        .map(|mesh| mesh.physical_groups.clone())
                        .unwrap_or_default();
                    ui.indent("physical_group_list", |ui| {
                        for (index, group) in physical_groups.iter().enumerate() {
                            let name = group
                                .name
                                .clone()
                                .unwrap_or_else(|| format!("tag {}", group.tag));
                            let label =
                                format!("{name} (dim {}, tag {})", group.dimension, group.tag);
                            let selected = app.selection == TreeSelection::PhysicalGroup(index);
                            if ui.selectable_label(selected, label).clicked() {
                                app.select(TreeSelection::PhysicalGroup(index));
                            }
                        }
                        if physical_groups.is_empty() {
                            ui.label("No Physical Groups");
                        }
                    });
                } else if app.is_loading_mesh() {
                    ui.label("Loading Mesh…");
                }
                tree_row(app, ui, TreeSelection::Material, "Material");
                let material_warning = if !app.material_editor.defined() {
                    Some(("Material undefined", Color32::from_rgb(220, 160, 40)))
                } else if !app.material_errors().is_empty() {
                    Some(("Material invalid", Color32::from_rgb(220, 80, 80)))
                } else {
                    None
                };
                if let Some((message, color)) = material_warning {
                    ui.colored_label(color, message);
                }
                if let Some(project) = app.project() {
                    ui.label(format!(
                        "Mesh: {}",
                        project
                            .mesh()
                            .map(|mesh| format!("{}D", mesh.dim))
                            .unwrap_or_else(|| "not loaded".into())
                    ));
                }
                ui.add_space(4.0);
                ui.label(RichText::new("Loads").strong());
                tree_row(app, ui, TreeSelection::BodyForce, "Body Force");
            } else {
                ui.label("No Analysis Case open");
            }

            ui.separator();
            ui.heading("Analysis");
            if let Some(project) = app.project() {
                if app.is_loading_mesh() {
                    ui.label("Loading Mesh…");
                } else if !app.material_editor.defined() {
                    ui.label("Material undefined — Check Model / Solve blocked");
                } else if !app.material_errors().is_empty() {
                    ui.label("Material invalid — Check Model / Solve blocked");
                } else {
                    ui.label("Ready for analysis workflow");
                }
                if let Some(mesh) = project.mesh() {
                    ui.label(format!("Nodes: {}", mesh.nodes.len()));
                    ui.label(format!("Domain elements: {}", mesh.domain_cells().len()));
                }
            } else {
                ui.label("No Analysis Case");
            }

            ui.separator();
            ui.heading("Results");
            ui.label("No Analysis Result");
            ui.label("Results workspace reserved for postprocessing slice");
        });
}

fn tree_row(app: &mut AppState, ui: &mut egui::Ui, selection: TreeSelection, label: &str) {
    let selected = app.selection == selection;
    if ui.selectable_label(selected, label).clicked() {
        app.select(selection);
    }
}

fn right_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    egui::Panel::right("inspector")
        .resizable(true)
        .default_size(320.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading("Inspector");
            ui.separator();
            if app.project.is_none() {
                ui.label("Open or create an Analysis Case to begin.");
                return;
            }
            match app.selection {
                TreeSelection::Mesh => mesh_inspector(app, ui),
                TreeSelection::Material => material_inspector(app, ui),
                TreeSelection::BodyForce => body_force_inspector(app, ui),
                TreeSelection::PhysicalGroup(index) => physical_group_inspector(app, ui, index),
                TreeSelection::Node(index) => node_inspector(app, ui, index),
            }
        });
}

fn mesh_inspector(app: &AppState, ui: &mut egui::Ui) {
    ui.label(RichText::new("Mesh").heading());
    let Some(project) = app.project() else {
        return;
    };
    ui.label(format!("Case path: {}", project.case_path().display()));
    let Some(mesh) = project.mesh() else {
        ui.label("No Mesh loaded");
        return;
    };
    ui.label(format!(
        "Mesh path: {}",
        project.config().mesh_path.display()
    ));
    ui.label(format!("Dimension: {}D", mesh.dim));
    ui.label(format!("Nodes: {}", mesh.nodes.len()));
    ui.label(format!("Domain elements: {}", mesh.domain_cells().len()));
    ui.label(format!("Cells: {}", mesh.cells.len()));
    ui.label(format!("Physical Groups: {}", mesh.physical_groups.len()));
}

fn physical_group_inspector(app: &AppState, ui: &mut egui::Ui, index: usize) {
    ui.label(RichText::new("Physical Group").heading());
    let Some(group) = app
        .project()
        .and_then(|project| project.mesh())
        .and_then(|mesh| mesh.physical_groups.get(index))
    else {
        ui.label("Physical Group not available");
        return;
    };
    ui.label(format!(
        "Name: {}",
        group.name.as_deref().unwrap_or("(unnamed)")
    ));
    ui.label(format!("Dimension: {}", group.dimension));
    ui.label(format!("Tag: {}", group.tag));
}

fn node_inspector(app: &AppState, ui: &mut egui::Ui, index: usize) {
    ui.label(RichText::new("Node").heading());
    let Some(node) = app
        .project()
        .and_then(|project| project.mesh())
        .and_then(|mesh| mesh.nodes.get(index))
    else {
        ui.label("Node not available");
        return;
    };
    ui.label(format!("Node index (0-based): {index}"));
    ui.label("Coordinates (global):");
    ui.label(format!("X: {:.6}", node[0]));
    ui.label(format!("Y: {:.6}", node[1]));
    ui.label(format!("Z: {:.6}", node[2]));
}

fn material_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    ui.label(RichText::new("Material").heading());
    let mesh_dim = app.mesh_dim();
    match mesh_dim {
        Some(dim) => {
            ui.label(format!("Mesh dimension: {dim}D"));
        }
        None => {
            ui.label("Mesh dimension: not loaded (load a Mesh to edit Material)");
        }
    }
    if !app.material_editor.defined() {
        ui.label("Material is undefined — enter Young's modulus and Poisson's ratio.");
    }

    let errors: MaterialErrors = app.material_errors();
    let mut changed = false;

    {
        let editor = &mut app.material_editor;
        changed |= material_text_field(
            editor,
            ui,
            MaterialTextField::YoungsModulus,
            "Young's modulus (Pa)",
            "e.g. 200000000000",
        );
    }
    if let Some(error) = &errors.youngs_modulus {
        ui.colored_label(Color32::from_rgb(220, 80, 80), error);
    }

    {
        let editor = &mut app.material_editor;
        changed |= material_text_field(
            editor,
            ui,
            MaterialTextField::PoissonRatio,
            "Poisson's ratio",
            "e.g. 0.3",
        );
    }
    if let Some(error) = &errors.poisson_ratio {
        ui.colored_label(Color32::from_rgb(220, 80, 80), error);
    }

    let allowed = mesh_dim.map(allowed_material_kinds).unwrap_or(&[]);
    if allowed.is_empty() {
        ui.label("Elasticity kind: load a Mesh first");
    } else {
        let editor = &mut app.material_editor;
        let before = editor.kind;
        ComboBox::from_label("Elasticity kind")
            .selected_text(format!("{:?}", editor.kind))
            .show_ui(ui, |ui| {
                for &kind in allowed {
                    ui.selectable_value(&mut editor.kind, kind, format!("{kind:?}"));
                }
            });
        if editor.kind != before {
            editor.defined = true;
            changed = true;
        }
    }
    if let Some(error) = &errors.kind {
        ui.colored_label(Color32::from_rgb(220, 80, 80), error);
    }

    if changed {
        app.on_material_modified();
        ui.ctx().request_repaint();
    }
}

fn body_force_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    ui.label(RichText::new("Body Force").heading());
    let Some(mesh_dim) = app.mesh_dim() else {
        ui.label("Load a Mesh before editing Body Force");
        return;
    };
    let Some(force) = app.body_force() else {
        return;
    };
    ui.label("Body force components in global coordinates (N/m³).");
    if mesh_dim == 2 {
        ui.label("2D Mesh: out-of-plane z component hidden and forced to 0.");
    }
    let mut changed = false;
    for (component, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if mesh_dim == 2 && component == 2 {
            continue;
        }
        let mut value = force[component];
        let label = ui.label(format!("Body force {axis} (N/m³)"));
        let response = ui
            .add(DragValue::new(&mut value).speed(1.0))
            .labelled_by(label.id);
        if response.changed() {
            app.set_body_force_component(component, value);
            changed = true;
        }
    }
    if changed {
        ui.ctx().request_repaint();
    }
}

fn bottom_diagnostics(app: &mut AppState, ui: &mut egui::Ui) {
    egui::Panel::bottom("diagnostics")
        .resizable(true)
        .default_size(130.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Diagnostics / Log").clicked() {
                    app.diagnostics_expanded = !app.diagnostics_expanded;
                }
                ui.label(format!("{} entries", app.diagnostics.len()));
                ui.label(if app.diagnostics_expanded {
                    "[expanded]"
                } else {
                    "[collapsed]"
                });
            });
            if app.diagnostics_expanded {
                egui::ScrollArea::vertical()
                    .max_height(90.0)
                    .show(ui, |ui| {
                        if app.diagnostics.is_empty() {
                            ui.label("No diagnostics yet.");
                        }
                        for diagnostic in app.diagnostics.iter().rev() {
                            let level = match diagnostic.severity {
                                DiagnosticSeverity::Info => "INFO",
                                DiagnosticSeverity::Warning => "WARN",
                                DiagnosticSeverity::Error => "ERROR",
                            };
                            ui.label(format!("[{level}] {}", diagnostic.message));
                        }
                    });
            }
        });
}

fn selection_summary(app: &AppState) -> String {
    match app.selection() {
        TreeSelection::Node(index) => format!("Node {index} (0-based)"),
        TreeSelection::PhysicalGroup(index) => app
            .project()
            .and_then(|project| project.mesh())
            .and_then(|mesh| mesh.physical_groups.get(index))
            .map(|group| {
                let name = group
                    .name
                    .as_deref()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("tag {}", group.tag));
                format!("Physical Group: {name}")
            })
            .unwrap_or_else(|| "Physical Group".to_string()),
        TreeSelection::Mesh => "Mesh".to_string(),
        TreeSelection::Material => "Material".to_string(),
        TreeSelection::BodyForce => "Body Force".to_string(),
    }
}

fn central_viewport(app: &mut AppState, ui: &mut egui::Ui) {
    egui::CentralPanel::default().show(ui, |ui| {
        let Some(mesh_dim) = app.mesh_dim() else {
            ui.centered_and_justified(|ui| {
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    ui.add_space(24.0);
                    ui.heading("3D Viewport");
                    ui.label("Open an Analysis Case with a Mesh to view it here.");
                });
            });
            return;
        };

        let mut fit_clicked = false;
        ui.horizontal(|ui| {
            ui.heading("3D Viewport");
            ui.label(format!("{mesh_dim}D Mesh"));
            if ui.button("Fit View").clicked() {
                fit_clicked = true;
            }
            ui.label(format!("Selection: {}", selection_summary(app)));
        });
        ui.label("Drag: orbit · Right/Middle drag: pan · Scroll: zoom · F / Fit View: fit");

        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let viewport_size = [rect.width() as f64, rect.height() as f64];
        if fit_clicked {
            app.fit_view(viewport_size);
        }
        app.prepare_viewport_layout(viewport_size);

        if response.hovered() && ui.input(|input| input.key_pressed(egui::Key::F)) {
            app.fit_view(viewport_size);
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            app.orbit_view(delta.x as f64, delta.y as f64);
        }
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            let delta = response.drag_delta();
            app.pan_view(delta.x as f64, delta.y as f64, viewport_size);
        }
        if response.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll.abs() > f32::EPSILON {
                app.zoom_view(scroll as f64);
            }
        }
        if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let local = [
                (pointer.x - rect.min.x) as f64,
                (pointer.y - rect.min.y) as f64,
            ];
            app.pick_viewport(local, viewport_size);
        }

        let background = Color32::from_rgb(22, 26, 32);
        ui.painter().rect_filled(rect, 0.0, background);
        let highlight = app.viewport_highlight();
        app.viewport().paint(ui, rect, highlight);

        if let TreeSelection::Node(index) = app.selection()
            && let Some(screen) = app.viewport().project_node(index, viewport_size)
        {
            let position = rect.min + egui::vec2(screen[0] as f32, screen[1] as f32);
            let painter = ui.painter_at(rect);
            painter.circle_stroke(
                position,
                7.0,
                egui::Stroke::new(2.0, Color32::from_rgb(255, 140, 40)),
            );
            painter.text(
                position + egui::vec2(10.0, -10.0),
                egui::Align2::LEFT_BOTTOM,
                format!("Node {index}"),
                egui::FontId::monospace(12.0),
                Color32::from_rgb(255, 190, 120),
            );
        }
    });
}

fn dirty_modal(app: &mut AppState, ui: &mut egui::Ui) {
    let Some(action) = app.dirty_prompt.clone() else {
        return;
    };
    let mut decision = None;
    let can_save = app.can_save();
    egui::Modal::new(egui::Id::unique("unsaved_changes")).show(ui.ctx(), |ui| {
        ui.set_min_width(320.0);
        ui.heading("Unsaved changes");
        let description = match &action {
            PendingAction::New { path } => {
                format!("Save changes before creating '{}'?", path.display())
            }
            PendingAction::Open { path } => {
                format!("Save changes before opening '{}'?", path.display())
            }
            PendingAction::Close => "Save changes before closing?".to_string(),
        };
        ui.label(description);
        ui.horizontal(|ui| {
            if ui.add_enabled(can_save, Button::new("Save")).clicked() {
                decision = Some(DirtyDecision::Save);
            }
            if ui.button("Discard").clicked() {
                decision = Some(DirtyDecision::Discard);
            }
            if ui.button("Cancel").clicked() {
                decision = Some(DirtyDecision::Cancel);
            }
        });
    });
    if let Some(decision) = decision {
        app.resolve_dirty_prompt(decision);
        ui.ctx().request_repaint();
    }
}

fn pick_new_case_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Analysis Case", &["json"])
        .set_file_name("case.json")
        .save_file()
}

fn pick_open_case_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Analysis Case", &["json"])
        .pick_file()
}

fn pick_save_as_path(app: &AppState) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .add_filter("Analysis Case", &["json"])
        .set_file_name("case.json");
    if let Some(parent) = app
        .project()
        .and_then(|project| project.case_path().parent())
        .filter(|path| !path.as_os_str().is_empty())
    {
        dialog = dialog.set_directory(parent);
    }
    dialog.save_file()
}
