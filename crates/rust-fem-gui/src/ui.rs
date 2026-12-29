//! egui rendering for the Classic CAE four-zone desktop shell.

pub mod components;
pub mod start_screen;
pub mod strings;

use std::path::PathBuf;
use std::time::Duration;

use egui::{Align, Button, Color32, ComboBox, DragValue, Layout, RichText, TextEdit};
use rust_fem::mesh::PhysicalGroup;

use crate::app::{
    AppState, DirtyDecision, MaterialEditor, MaterialErrors, PendingAction, TreeSelection,
    allowed_material_kinds,
};
use crate::bc_loads::PhysicalGroupChoice;
use crate::diagnostics;
use crate::fonts;
use crate::results::{RangeMode, ResultField, ScaleMode, contour_color, format_result_value};
use crate::theme;
use crate::viewport::{Axis, ScaleReference, ViewChrome, ViewPreset};
use crate::workflow::{BlockerAction, StepBlockerKind, StepStatus, WorkflowStep};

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
    theme::apply(ui.ctx(), app.theme_preference());
    fonts::install(ui.ctx());
    app.poll_jobs();
    handle_shortcuts(app, ui);

    top_menu(app, ui);
    app_bar(app, ui);
    step_action_bar(app, ui);
    bottom_diagnostics(app, ui);
    left_tree(app, ui);
    right_inspector(app, ui);
    central_viewport(app, ui);
    dirty_modal(app, ui);
    mesh_overwrite_modal(app, ui);
    generate_mesh_modal(app, ui);
    start_screen::modals(app, ui);

    if app.take_close_command() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
    if app.is_loading_mesh() || app.is_mesh_job_running() || app.is_solving() {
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
                    let editing_hint = "Wait for Solve to finish";
                    if ui
                        .add_enabled(!app.is_solving(), Button::new("New Analysis Case"))
                        .on_disabled_hover_text(editing_hint)
                        .clicked()
                    {
                        ui.close();
                        if let Some(path) = pick_new_case_path() {
                            app.request_new_case(path);
                        }
                    }
                    if ui
                        .add_enabled(!app.is_solving(), Button::new("Open Analysis Case"))
                        .on_disabled_hover_text(editing_hint)
                        .clicked()
                    {
                        ui.close();
                        if let Some(path) = pick_open_case_path() {
                            app.request_open_case(path);
                        }
                    }
                    ui.separator();
                    let import_hint = import_mesh_disabled_hint(app);
                    if ui
                        .add_enabled(app_can_start_mesh_job(app), Button::new("Import Mesh…"))
                        .on_disabled_hover_text(import_hint)
                        .clicked()
                    {
                        ui.close();
                        if let Some(path) = pick_import_mesh_path() {
                            app.request_import_mesh(path);
                        }
                    }
                    let generate_hint = generate_mesh_disabled_hint(app);
                    if ui
                        .add_enabled(app_can_start_mesh_job(app), Button::new("Generate Mesh…"))
                        .on_disabled_hover_text(generate_hint)
                        .clicked()
                    {
                        ui.close();
                        app.open_generate_dialog();
                    }
                    ui.separator();
                    let save_hint = if app.is_solving() {
                        "Wait for Solve to finish"
                    } else {
                        "Save requires a loaded Mesh and a valid Material"
                    };
                    if ui
                        .add_enabled(app.can_save(), Button::new("Save"))
                        .on_disabled_hover_text(save_hint)
                        .clicked()
                    {
                        ui.close();
                        let _ = app.save();
                    }
                    if ui
                        .add_enabled(!app.is_solving(), Button::new("Save As"))
                        .on_disabled_hover_text(editing_hint)
                        .clicked()
                    {
                        ui.close();
                        if let Some(path) = pick_save_as_path(app) {
                            let _ = app.save_as(path);
                        }
                    }
                    ui.separator();
                    if ui
                        .add_enabled(!app.is_solving(), Button::new("Quit"))
                        .on_disabled_hover_text(editing_hint)
                        .clicked()
                    {
                        ui.close();
                        app.request_close();
                    }
                });
                ui.menu_button("Analysis", |ui| {
                    let hint = app
                        .workflow_blocker()
                        .unwrap_or("Run full static model validation");
                    if ui
                        .add_enabled(app.can_check_model(), Button::new("Check Model"))
                        .on_disabled_hover_text(hint)
                        .clicked()
                    {
                        ui.close();
                        app.check_model();
                    }
                    let solve_hint = app
                        .workflow_blocker()
                        .unwrap_or("Validate, then solve in the background");
                    if ui
                        .add_enabled(app.can_solve(), Button::new("Solve"))
                        .on_disabled_hover_text(solve_hint)
                        .clicked()
                    {
                        ui.close();
                        app.solve();
                    }
                });
                ui.menu_button("Help", |ui| {
                    ui.label("rust-fem Pre/Post Processor");
                });
            });
        });
}

fn app_bar(app: &mut AppState, ui: &mut egui::Ui) {
    let tokens = theme::tokens(ui.ctx());
    egui::Panel::top("app_bar").resizable(false).show(ui, |ui| {
        ui.add_space(tokens.spacing.xs);
        let available = ui.available_width();
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(available * 0.27, 28.0),
                Layout::left_to_right(Align::Center),
                |ui| app_bar_identity(app, ui),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(available * 0.45, 28.0),
                Layout::left_to_right(Align::Center),
                |ui| workflow_stepper(app, ui),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                theme_toggle(app, ui);
                app_bar_save(app, ui);
                app_bar_progress(app, ui);
            });
        });
        ui.add_space(tokens.spacing.xs);
    });
}

fn app_bar_identity(app: &AppState, ui: &mut egui::Ui) {
    if let Some(project) = app.project() {
        let name = project
            .case_path()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "case.json".to_string());
        ui.label(RichText::new(format!("Analysis Case: {name}")).strong());
        let (text, tone) = if project.is_dirty() {
            ("Unsaved", components::Tone::Warning)
        } else {
            ("Saved", components::Tone::Success)
        };
        components::badge(ui, text, tone);
    } else {
        ui.label(RichText::new("No Analysis Case").weak());
    }
}

fn workflow_stepper(app: &mut AppState, ui: &mut egui::Ui) {
    let tokens = theme::tokens(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens.spacing.xs;
        for (index, step) in WorkflowStep::ALL.into_iter().enumerate() {
            if index > 0 {
                ui.label(RichText::new("→").color(tokens.colors.muted));
            }
            let current = app.workflow_step() == step;
            let status = app.stepper_status(step);
            let blocker = app.step_blocker(step);
            let label = step.label();
            let accessible = format!("Workflow step {label}");
            let text_color = if current {
                tokens.colors.on_accent
            } else {
                tokens.colors.text
            };
            let fill = if current {
                tokens.colors.accent
            } else {
                tokens.colors.surface
            };
            let stroke_color = if current {
                tokens.colors.accent
            } else {
                tokens.colors.border
            };
            let response = ui
                .add(
                    Button::new(RichText::new(label).color(text_color))
                        .fill(fill)
                        .stroke(egui::Stroke::new(tokens.border_width, stroke_color))
                        .corner_radius(egui::CornerRadius::same(
                            tokens.radii.sm.round().clamp(0.0, 255.0) as u8,
                        ))
                        .selected(current),
                )
                .on_hover_text(match &blocker {
                    Some(blocker) => {
                        format!("{label}: {} — {}", status.label(), blocker.message)
                    }
                    None => format!("{label}: {}", status.label()),
                });
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, current, accessible.as_str())
            });
            if response.clicked() {
                app.select_workflow_step(step);
            }
            let status_color = match status {
                StepStatus::Complete => tokens.colors.success,
                StepStatus::Running | StepStatus::Active => tokens.colors.accent,
                StepStatus::Blocked => tokens.colors.error,
                StepStatus::Stale | StepStatus::Ready => tokens.colors.warning,
                StepStatus::Pending => tokens.colors.muted,
            };
            let status_text = status.label();
            let status_label = format!("{label}: {status_text}");
            let status_response = ui.label(RichText::new(status_text).small().color(status_color));
            status_response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, status_label.as_str())
            });
        }
    });
}

fn app_bar_save(app: &mut AppState, ui: &mut egui::Ui) {
    let hint = if app.is_solving() {
        "Wait for Solve to finish"
    } else {
        "Save requires a loaded Mesh and a valid Material"
    };
    let enabled = app.can_save();
    let response = ui
        .add_enabled_ui(enabled, |ui| components::primary_button(ui, "Save"))
        .inner
        .on_disabled_hover_text(hint);
    if response.clicked() {
        let _ = app.save();
    }
}

fn theme_toggle(app: &mut AppState, ui: &mut egui::Ui) {
    let label = format!("Theme: {}", app.theme_preference().label());
    let response = components::secondary_button(ui, &label)
        .on_hover_text("Switch theme: Dark → Light → System");
    if response.clicked() {
        app.cycle_theme();
    }
}

fn app_bar_progress(app: &mut AppState, ui: &mut egui::Ui) {
    let on_mesh_step = app.workflow_step() == WorkflowStep::Mesh;
    if app.is_solving() {
        ui.spinner();
        let text = match app.solve_stage() {
            Some(stage) => format!("Solve: {stage}"),
            None => "Solve: running".to_string(),
        };
        ui.label(text);
    }
    if app.is_loading_mesh() {
        ui.spinner();
        let text = match app.open_mesh_stage() {
            Some(stage) => format!("Mesh: {stage}"),
            None => "Mesh: loading".to_string(),
        };
        ui.label(text);
        if !on_mesh_step {
            let cancel_enabled = !app.is_cancelling_mesh_load();
            let response = ui
                .add_enabled(cancel_enabled, Button::new("Cancel Load"))
                .on_disabled_hover_text("Cancelling Mesh load…");
            if response.clicked() {
                app.cancel_mesh_load();
            }
        }
    }
    let task_info = app.mesh_task_state().map(|task| {
        let (cancelling, cancel_label) = match task.kind() {
            crate::app::MeshJobKind::Import => ("Cancelling Mesh import…", "Cancel Import"),
            crate::app::MeshJobKind::Generate => ("Cancelling Mesh generation…", "Cancel Generate"),
        };
        (
            task.kind(),
            task.stage().to_string(),
            task.is_cancelling(),
            cancelling,
            cancel_label,
        )
    });
    if let Some((kind, stage, cancelling, cancel_text, cancel_label)) = task_info {
        ui.spinner();
        let operation = match kind {
            crate::app::MeshJobKind::Import => "Import",
            crate::app::MeshJobKind::Generate => "Generate",
        };
        ui.label(format!("Mesh {operation}: {stage}"));
        if !on_mesh_step {
            let response = ui
                .add_enabled(!cancelling, Button::new(cancel_label))
                .on_disabled_hover_text(cancel_text);
            if response.clicked() {
                app.cancel_mesh_job();
            }
        }
        if cancelling {
            ui.label(cancel_text);
        }
    }
}

fn step_action_bar(app: &mut AppState, ui: &mut egui::Ui) {
    let tokens = theme::tokens(ui.ctx());
    let step = app.workflow_step();
    egui::Panel::top("step_action_bar")
        .resizable(false)
        .show(ui, |ui| {
            ui.add_space(tokens.spacing.xs);
            ui.horizontal(|ui| {
                components::section_heading(ui, &format!("{} Step", step.label()));
                ui.separator();
                match step {
                    WorkflowStep::Mesh => mesh_step_actions(app, ui),
                    WorkflowStep::Setup => setup_step_actions(app, ui),
                    WorkflowStep::Solve => solve_step_actions(app, ui),
                    WorkflowStep::Results => {
                        ui.label(
                            RichText::new("Review the Analysis Result in the Inspector.").weak(),
                        );
                    }
                }
            });
            ui.add_space(tokens.spacing.xs);
        });
}

fn mesh_step_actions(app: &mut AppState, ui: &mut egui::Ui) {
    let can_start = app_can_start_mesh_job(app);
    let generate_hint = generate_mesh_disabled_hint(app);
    let import_hint = import_mesh_disabled_hint(app);
    let generate = ui
        .add_enabled_ui(can_start, |ui| {
            components::primary_button(ui, "Generate Mesh")
        })
        .inner
        .on_disabled_hover_text(generate_hint);
    if generate.clicked() {
        app.open_generate_dialog();
    }
    let import = ui
        .add_enabled_ui(can_start, |ui| {
            components::secondary_button(ui, "Import Mesh")
        })
        .inner
        .on_disabled_hover_text(import_hint);
    if import.clicked()
        && let Some(path) = pick_import_mesh_path()
    {
        app.request_import_mesh(path);
    }

    if app.is_loading_mesh() {
        ui.spinner();
        ui.label(if app.is_cancelling_mesh_load() {
            "Cancelling Mesh load…"
        } else {
            "Loading Mesh…"
        });
        if let Some(stage) = app.open_mesh_stage() {
            let stage = stage.to_string();
            ui.label(stage);
        }
        let cancel_enabled = !app.is_cancelling_mesh_load();
        let cancel = ui
            .add_enabled(cancel_enabled, Button::new("Cancel Load"))
            .on_disabled_hover_text("Cancelling Mesh load…");
        if cancel.clicked() {
            app.cancel_mesh_load();
        }
    }
    let task_info = app.mesh_task_state().map(|task| {
        let (running, cancelling, cancel_label) = match task.kind() {
            crate::app::MeshJobKind::Import => (
                "Importing Mesh…",
                "Cancelling Mesh import…",
                "Cancel Import",
            ),
            crate::app::MeshJobKind::Generate => (
                "Generating Mesh…",
                "Cancelling Mesh generation…",
                "Cancel Generate",
            ),
        };
        (
            task.stage().to_string(),
            task.is_cancelling(),
            running,
            cancelling,
            cancel_label,
        )
    });
    if let Some((stage, cancelling, running, cancelling_text, cancel_label)) = task_info {
        ui.spinner();
        ui.label(if cancelling { cancelling_text } else { running });
        ui.label(stage);
        let cancel = ui
            .add_enabled(!cancelling, Button::new(cancel_label))
            .on_disabled_hover_text(cancelling_text);
        if cancel.clicked() {
            app.cancel_mesh_job();
        }
    }
}

fn setup_step_actions(app: &mut AppState, ui: &mut egui::Ui) {
    let hint = app
        .workflow_blocker()
        .unwrap_or("Run full static model validation");
    let check = ui
        .add_enabled_ui(app.can_check_model(), |ui| {
            components::primary_button(ui, "Check Model")
        })
        .inner
        .on_disabled_hover_text(hint);
    if check.clicked() {
        app.check_model();
    }
}

fn solve_step_actions(app: &mut AppState, ui: &mut egui::Ui) {
    let blocker = app.workflow_blocker();
    let solve_hint = blocker.unwrap_or("Validate, then solve in the background");
    let check_hint = blocker.unwrap_or("Run full static model validation");
    let solve = ui
        .add_enabled_ui(app.can_solve(), |ui| {
            components::primary_button(ui, "Solve")
        })
        .inner
        .on_disabled_hover_text(solve_hint);
    if solve.clicked() {
        app.solve();
    }
    let check = ui
        .add_enabled_ui(app.can_check_model(), |ui| {
            components::secondary_button(ui, "Check Model")
        })
        .inner
        .on_disabled_hover_text(check_hint);
    if check.clicked() {
        app.check_model();
    }
    if app.is_solving() {
        ui.spinner();
        ui.label("Solving…");
        if let Some(stage) = app.solve_stage() {
            let stage = stage.to_string();
            ui.label(stage);
        }
    }
}

fn left_tree(app: &mut AppState, ui: &mut egui::Ui) {
    egui::Panel::left("model_tree")
        .resizable(true)
        .default_size(250.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            components::section_heading(ui, "Model");
            if app.project.is_some() {
                tree_row(app, ui, TreeSelection::Mesh, "Mesh");
                validation_marker(app, ui, TreeSelection::Mesh);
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
                            let name = group_display_name(group);
                            let label =
                                format!("{name} (dim {}, tag {})", group.dimension, group.tag);
                            let selected = app.selection == TreeSelection::PhysicalGroup(index);
                            if ui.selectable_label(selected, label).clicked() {
                                app.select(TreeSelection::PhysicalGroup(index));
                            }
                            validation_marker(app, ui, TreeSelection::PhysicalGroup(index));
                        }
                        if physical_groups.is_empty() {
                            ui.label("No Physical Groups");
                        }
                    });
                } else if app.is_loading_mesh() {
                    ui.label("Loading Mesh…");
                    if let Some(stage) = app.open_mesh_stage() {
                        ui.label(stage);
                    }
                }
                tree_row(app, ui, TreeSelection::Material, "Material");
                validation_marker(app, ui, TreeSelection::Material);
                let tokens = theme::tokens(ui.ctx());
                let material_warning = if !app.material_editor.defined() {
                    Some(("Material undefined", tokens.colors.warning))
                } else if !app.material_errors().is_empty() {
                    Some(("Material invalid", tokens.colors.error))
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
                let mesh_ready = app.mesh_dim().is_some() && !app.is_solving();
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Boundary Conditions").strong());
                    if ui
                        .add_enabled(mesh_ready, Button::new("+ Dirichlet"))
                        .on_disabled_hover_text("Load a Mesh before editing Boundary Conditions")
                        .clicked()
                    {
                        app.add_dirichlet();
                    }
                });
                let dirichlet_count = app
                    .project()
                    .map(|project| project.config().dirichlet.len())
                    .unwrap_or(0);
                if dirichlet_count == 0 {
                    ui.label(RichText::new("No Boundary Conditions").weak());
                }
                for index in 0..dirichlet_count {
                    let summary = app.dirichlet_summary(index);
                    tree_row(app, ui, TreeSelection::Dirichlet(index), &summary);
                    validation_marker(app, ui, TreeSelection::Dirichlet(index));
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Loads").strong());
                    if ui
                        .add_enabled(mesh_ready, Button::new("+ Surface Traction"))
                        .on_disabled_hover_text("Load a Mesh before editing Loads")
                        .clicked()
                    {
                        app.add_surface_traction();
                    }
                    if ui
                        .add_enabled(mesh_ready, Button::new("+ Nodal Force"))
                        .on_disabled_hover_text("Load a Mesh before editing Loads")
                        .clicked()
                    {
                        app.add_nodal_force();
                    }
                });
                let traction_count = app
                    .project()
                    .map(|project| project.config().surface_tractions.len())
                    .unwrap_or(0);
                for index in 0..traction_count {
                    let summary = app.surface_traction_summary(index);
                    tree_row(app, ui, TreeSelection::SurfaceTraction(index), &summary);
                    validation_marker(app, ui, TreeSelection::SurfaceTraction(index));
                }
                let nodal_force_count = app
                    .project()
                    .map(|project| project.config().nodal_forces.len())
                    .unwrap_or(0);
                for index in 0..nodal_force_count {
                    let summary = app.nodal_force_summary(index);
                    tree_row(app, ui, TreeSelection::NodalForce(index), &summary);
                    validation_marker(app, ui, TreeSelection::NodalForce(index));
                }
                tree_row(app, ui, TreeSelection::BodyForce, "Body Force");
                validation_marker(app, ui, TreeSelection::BodyForce);
            } else {
                ui.label("No Analysis Case open");
            }

            ui.separator();
            components::section_heading(ui, "Analysis");
            if let Some(project) = app.project() {
                if app.is_loading_mesh() {
                    ui.label("Loading Mesh…");
                    if let Some(stage) = app.open_mesh_stage() {
                        ui.label(stage);
                    }
                } else if app.is_solving() {
                    ui.label("Solving…");
                    if let Some(stage) = app.solve_stage() {
                        ui.label(stage);
                    }
                } else if !app.material_editor.defined() {
                    ui.label("Material undefined — Check Model / Solve blocked");
                } else if !app.material_errors().is_empty() {
                    ui.label("Material invalid — Check Model / Solve blocked");
                } else if let Some(issues) = app.validation_report() {
                    if issues.is_empty() {
                        ui.label("Check passed");
                    } else {
                        ui.label(format!("Validation: {} issue(s)", issues.len()));
                    }
                } else {
                    ui.label("Ready for analysis workflow");
                }
                if let Some(mesh) = project.mesh() {
                    ui.label(format!("Nodes: {}", mesh.nodes.len()));
                    let domain_elements = project
                        .mesh_metrics()
                        .map(|metrics| metrics.domain_element_count)
                        .unwrap_or(0);
                    ui.label(format!("Domain elements: {domain_elements}"));
                }
            } else {
                ui.label("No Analysis Case");
            }

            ui.separator();
            if ui
                .selectable_label(
                    app.selection == TreeSelection::Results,
                    RichText::new("Results").heading(),
                )
                .clicked()
            {
                app.select(TreeSelection::Results);
            }
            if let Some(project) = app.project() {
                if app.is_solving() {
                    ui.label("Solving…");
                    if let Some(stage) = app.solve_stage() {
                        ui.label(stage);
                    }
                } else if project.analysis_result().is_some() {
                    ui.label("Analysis Result ready");
                } else if project.result_stale() {
                    ui.label("No Analysis Result");
                    ui.label("Model changed — re-run Solve");
                } else {
                    ui.label("No Analysis Result");
                    ui.label("Run Check Model / Solve");
                }
            } else {
                ui.label("No Analysis Case");
                ui.label("No Analysis Result");
            }
        });
}

fn tree_row(app: &mut AppState, ui: &mut egui::Ui, selection: TreeSelection, label: &str) {
    let selected = app.selection == selection;
    if ui.selectable_label(selected, label).clicked() {
        app.select(selection);
    }
}

fn validation_marker(app: &AppState, ui: &mut egui::Ui, selection: TreeSelection) {
    let count = app.validation_issue_count(selection);
    if count > 0 {
        components::error_text(ui, &format!("{count} validation issue(s)"));
    }
}

fn inspector_heading(ui: &mut egui::Ui, text: &str) {
    let response = ui.label(RichText::new(text).heading());
    let accessible = format!("{text} Inspector");
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, accessible.as_str()));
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
            ui.add_enabled_ui(!app.is_solving(), |ui| match app.selection {
                TreeSelection::Mesh => mesh_inspector(app, ui),
                TreeSelection::Material => material_inspector(app, ui),
                TreeSelection::Dirichlet(index) => dirichlet_inspector(app, ui, index),
                TreeSelection::SurfaceTraction(index) => surface_traction_inspector(app, ui, index),
                TreeSelection::NodalForce(index) => nodal_force_inspector(app, ui, index),
                TreeSelection::BodyForce => body_force_inspector(app, ui),
                TreeSelection::PhysicalGroup(index) => physical_group_inspector(app, ui, index),
                TreeSelection::Node(index) => node_inspector(app, ui, index),
                TreeSelection::Results => results_inspector(app, ui),
            });
        });
}

fn mesh_inspector(app: &AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, "Mesh");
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
    let metrics = app.mesh_metrics();
    ui.label(format!(
        "Domain elements: {}",
        metrics
            .map(|metrics| metrics.domain_element_count)
            .unwrap_or(0)
    ));
    ui.label(format!("Cells: {}", mesh.cells.len()));
    if let Some(metrics) = metrics {
        ui.label(format!(
            "Bounding box diagonal: {:.6} m",
            metrics.bbox_diagonal
        ));
        ui.label(format!(
            "Max element size: {:.6} m",
            metrics.max_element_size
        ));
        ui.label(
            RichText::new("Assumes consistent SI units (metres).")
                .small()
                .weak(),
        );
    }
    ui.label(format!("Physical Groups: {}", mesh.physical_groups.len()));
    for group in &mesh.physical_groups {
        ui.label(format!(
            "  dim {} tag {} {}",
            group.dimension,
            group.tag,
            group_display_name(group)
        ));
    }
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
    ui.label(format!("Name: {}", group_display_name(group)));
    ui.label(format!("Dimension: {}", group.dimension));
    ui.label(format!("Tag: {}", group.tag));
}

fn group_display_name(group: &PhysicalGroup) -> String {
    group
        .name
        .clone()
        .unwrap_or_else(|| format!("tag {}", group.tag))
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
    inspector_heading(ui, "Material");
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
        components::error_text(ui, error);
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
        components::error_text(ui, error);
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
        components::error_text(ui, error);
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
    for error in app.body_force_errors() {
        components::error_text(ui, &error);
    }
    if changed {
        ui.ctx().request_repaint();
    }
}

fn form_error(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(error) = error {
        components::error_text(ui, error);
    }
}

fn axis_title(component: usize) -> &'static str {
    match component {
        0 => "x",
        1 => "y",
        _ => "z",
    }
}

fn selected_group_label(choices: &[PhysicalGroupChoice], reference: Option<&str>) -> String {
    let Some(reference) = reference else {
        return "Select a physical group".into();
    };
    choices
        .iter()
        .find(|choice| {
            choice.key == reference
                || choice.name.as_deref() == Some(reference)
                || reference.trim().parse::<i32>().ok() == Some(choice.tag)
        })
        .map(|choice| choice.label.clone())
        .unwrap_or_else(|| format!("Missing: {reference}"))
}

fn dirichlet_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    ui.label(RichText::new("Boundary Condition (Dirichlet)").heading());
    let Some(spec) = app
        .project()
        .and_then(|project| project.config().dirichlet.get(index))
        .cloned()
    else {
        ui.label("Boundary Condition not available");
        return;
    };
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let use_node = app.dirichlet_use_node(index);
    let mut mode = use_node;
    ui.horizontal(|ui| {
        ui.label("Target:");
        ui.radio_value(&mut mode, false, "Physical Group");
        ui.radio_value(&mut mode, true, "Node");
    });
    if mode != use_node {
        app.set_dirichlet_use_node(index, mode);
    }
    let spec = app
        .project()
        .and_then(|project| project.config().dirichlet.get(index))
        .cloned()
        .unwrap_or(spec);
    let choices = app.dirichlet_group_choices();
    let errors = app.dirichlet_errors(index);
    if !mode {
        let selected = selected_group_label(&choices, spec.group.as_deref());
        let label = ui.label("Group");
        ComboBox::from_id_salt(("dirichlet_group", index))
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(spec.group.is_none(), "Select…")
                    .clicked()
                {
                    app.set_dirichlet_group(index, None);
                }
                for choice in &choices {
                    if ui
                        .selectable_label(
                            spec.group.as_deref() == Some(choice.key.as_str()),
                            &choice.label,
                        )
                        .clicked()
                    {
                        app.set_dirichlet_group(index, Some(choice.key.clone()));
                    }
                }
            })
            .response
            .labelled_by(label.id);
    } else {
        let mut node_text = app.dirichlet_node_text(index);
        let label = ui.label("Node (0-based)");
        let response = ui
            .add(TextEdit::singleline(&mut node_text).hint_text("e.g. 0"))
            .labelled_by(label.id);
        if response.changed() {
            app.set_dirichlet_node_text(index, node_text);
            ui.ctx().request_repaint();
        }
    }
    form_error(ui, &errors.reference);
    form_error(ui, &errors.node);

    ui.label("Components");
    ui.horizontal(|ui| {
        for component in 0..mesh_dim {
            let mut checked = spec.components.contains(&component);
            if ui.checkbox(&mut checked, axis_title(component)).changed() {
                app.set_dirichlet_component(index, component, checked);
            }
        }
    });
    form_error(ui, &errors.components);

    let mut value_text = app.dirichlet_value_text(index);
    let label = ui.label("Value");
    let response = ui
        .add(TextEdit::singleline(&mut value_text).hint_text("0"))
        .labelled_by(label.id);
    if response.changed() {
        app.set_dirichlet_value_text(index, value_text);
        ui.ctx().request_repaint();
    }
    form_error(ui, &errors.value);
    for error in &errors.other {
        components::error_text(ui, error);
    }

    ui.separator();
    if ui.button("Delete Boundary Condition").clicked() {
        app.delete_dirichlet(index);
    }
}

fn surface_traction_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    ui.label(RichText::new("Surface Traction").heading());
    let Some(spec) = app
        .project()
        .and_then(|project| project.config().surface_tractions.get(index))
        .cloned()
    else {
        ui.label("Surface Traction not available");
        return;
    };
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let choices = app.surface_traction_group_choices();
    let errors = app.surface_traction_errors(index);
    let selected = if spec.group.is_empty() {
        "Select a physical group".into()
    } else {
        selected_group_label(&choices, Some(spec.group.as_str()))
    };
    let label = ui.label("Group");
    ComboBox::from_id_salt(("surface_traction_group", index))
        .selected_text(selected)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(spec.group.is_empty(), "Select…")
                .clicked()
            {
                app.set_surface_traction_group(index, None);
            }
            for choice in &choices {
                if ui
                    .selectable_label(spec.group == choice.key, &choice.label)
                    .clicked()
                {
                    app.set_surface_traction_group(index, Some(choice.key.clone()));
                }
            }
        })
        .response
        .labelled_by(label.id);
    form_error(ui, &errors.group);

    ui.label("Traction in global coordinates (N/m²)");
    for (component, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if mesh_dim == 2 && component == 2 {
            continue;
        }
        let mut text = app.surface_traction_component_text(index, component);
        let label = ui.label(format!("Traction {axis} (N/m²)"));
        let response = ui
            .add(TextEdit::singleline(&mut text).hint_text("0"))
            .labelled_by(label.id);
        if response.changed() {
            app.set_surface_traction_component_text(index, component, text);
            ui.ctx().request_repaint();
        }
        form_error(ui, &errors.components[component]);
    }
    if mesh_dim == 2 {
        ui.label("2D Mesh: out-of-plane z component hidden and forced to 0.");
    }
    form_error(ui, &errors.vector);
    for error in &errors.other {
        components::error_text(ui, error);
    }

    ui.separator();
    if ui.button("Delete Surface Traction").clicked() {
        app.delete_surface_traction(index);
    }
}

fn nodal_force_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    ui.label(RichText::new("Nodal Force").heading());
    let Some(_spec) = app
        .project()
        .and_then(|project| project.config().nodal_forces.get(index))
    else {
        ui.label("Nodal Force not available");
        return;
    };
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let errors = app.nodal_force_errors(index);

    let mut node_text = app.nodal_force_node_text(index);
    let label = ui.label("Node (0-based)");
    let response = ui
        .add(TextEdit::singleline(&mut node_text).hint_text("e.g. 0"))
        .labelled_by(label.id);
    if response.changed() {
        app.set_nodal_force_node_text(index, node_text);
        ui.ctx().request_repaint();
    }
    form_error(ui, &errors.node);

    ui.label("Force in global coordinates (N)");
    for (component, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if mesh_dim == 2 && component == 2 {
            continue;
        }
        let mut text = app.nodal_force_component_text(index, component);
        let label = ui.label(format!("Force {axis} (N)"));
        let response = ui
            .add(TextEdit::singleline(&mut text).hint_text("0"))
            .labelled_by(label.id);
        if response.changed() {
            app.set_nodal_force_component_text(index, component, text);
            ui.ctx().request_repaint();
        }
        form_error(ui, &errors.components[component]);
    }
    if mesh_dim == 2 {
        ui.label("2D Mesh: out-of-plane z component hidden and forced to 0.");
    }
    form_error(ui, &errors.vector);
    for error in &errors.other {
        components::error_text(ui, error);
    }

    ui.separator();
    if ui.button("Delete Nodal Force").clicked() {
        app.delete_nodal_force(index);
    }
}

fn results_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, "Results");
    let Some(_project) = app.project() else {
        ui.label("No Analysis Case");
        return;
    };
    let has_result = app.has_displayable_result();
    let solving = app.is_solving();
    let stale = app.project().is_some_and(|project| project.result_stale());
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let display = app.result_display().clone();
    if solving {
        ui.label("Solving…");
        if let Some(stage) = app.solve_stage() {
            ui.label(stage);
        }
    } else if !has_result {
        ui.label("No Analysis Result — run Check Model / Solve");
        if stale {
            ui.label("Model changed — re-run Solve");
        }
    }

    ui.add_enabled_ui(has_result && !solving, |ui| {
        let label = ui.label("Result Field");
        ComboBox::from_id_salt("result_field")
            .selected_text(display.field.label())
            .show_ui(ui, |ui| {
                for field in ResultField::fields_for_dim(mesh_dim) {
                    if ui
                        .selectable_label(display.field == field, field.label())
                        .clicked()
                    {
                        app.set_result_field(field);
                    }
                }
            })
            .response
            .labelled_by(label.id);

        ui.label("Deformation");
        ui.horizontal(|ui| {
            let mut deformed = display.deformed;
            if ui.radio_value(&mut deformed, true, "Deformed").changed() {
                app.set_result_deformed(true);
            }
            if ui.radio_value(&mut deformed, false, "Undeformed").changed() {
                app.set_result_deformed(false);
            }
        });

        let label = ui.label("Scale Mode");
        ComboBox::from_id_salt("result_scale_mode")
            .selected_text(display.scale_mode.label())
            .show_ui(ui, |ui| {
                for mode in ScaleMode::ALL {
                    if ui
                        .selectable_label(display.scale_mode == mode, mode.label())
                        .clicked()
                    {
                        app.set_result_scale_mode(mode);
                    }
                }
            })
            .response
            .labelled_by(label.id);
        if display.scale_mode == ScaleMode::Custom {
            let label = ui.label("Custom scale");
            let mut text = app.result_display().custom_scale_text.clone();
            let response = ui
                .add(TextEdit::singleline(&mut text).hint_text("1.0"))
                .labelled_by(label.id);
            if response.changed() {
                app.set_custom_scale_text(text);
                ui.ctx().request_repaint();
            }
            if let Some(error) = app.custom_scale_error() {
                components::error_text(ui, &error);
            }
        }
        match app.effective_deformation_scale() {
            Some(scale) => {
                ui.label(format!("Effective scale: {}", format_result_value(scale)));
            }
            None => {
                ui.label("Effective scale: —");
            }
        }

        let label = ui.label("Color Range");
        ComboBox::from_id_salt("result_range_mode")
            .selected_text(display.range_mode.label())
            .show_ui(ui, |ui| {
                for mode in [RangeMode::Auto, RangeMode::Manual] {
                    if ui
                        .selectable_label(display.range_mode == mode, mode.label())
                        .clicked()
                    {
                        app.set_result_range_mode(mode);
                    }
                }
            })
            .response
            .labelled_by(label.id);
        if display.range_mode == RangeMode::Manual {
            let label = ui.label("Manual min");
            let mut min_text = app.result_display().manual_min_text.clone();
            let response = ui
                .add(TextEdit::singleline(&mut min_text).hint_text("min"))
                .labelled_by(label.id);
            if response.changed() {
                app.set_manual_range_min_text(min_text);
                ui.ctx().request_repaint();
            }
            let label = ui.label("Manual max");
            let mut max_text = app.result_display().manual_max_text.clone();
            let response = ui
                .add(TextEdit::singleline(&mut max_text).hint_text("max"))
                .labelled_by(label.id);
            if response.changed() {
                app.set_manual_range_max_text(max_text);
                ui.ctx().request_repaint();
            }
            if ui.button("Reset Auto").clicked() {
                app.reset_result_range_auto();
            }
            if let Some(error) = app.result_range_error() {
                components::error_text(ui, &error);
            }
        }
        if let Some(range) = app.active_color_range() {
            ui.label(format!(
                "Color range: {} .. {}",
                format_result_value(range[0]),
                format_result_value(range[1])
            ));
        }
    });

    let field = app.result_display().field;
    if let Some(range) = app.active_color_range() {
        ui.label(format!("Legend: {} [{}]", field.label(), field.unit()));
        ui.label(format!(
            "Min: {}  Max: {}",
            format_result_value(range[0]),
            format_result_value(range[1])
        ));
    }

    if let Some(probe) = app.result_probe_info() {
        ui.separator();
        ui.label(RichText::new("Node Probe").strong());
        ui.label(format!("Node {} (0-based)", probe.node));
        if mesh_dim == 2 {
            ui.label(format!(
                "Coordinates: X = {}, Y = {}",
                format_result_value(probe.coordinates[0]),
                format_result_value(probe.coordinates[1])
            ));
            ui.label(format!(
                "Displacement: X = {}, Y = {}",
                format_result_value(probe.displacement[0]),
                format_result_value(probe.displacement[1])
            ));
        } else {
            ui.label(format!(
                "Coordinates: X = {}, Y = {}, Z = {}",
                format_result_value(probe.coordinates[0]),
                format_result_value(probe.coordinates[1]),
                format_result_value(probe.coordinates[2])
            ));
            ui.label(format!(
                "Displacement: X = {}, Y = {}, Z = {}",
                format_result_value(probe.displacement[0]),
                format_result_value(probe.displacement[1]),
                format_result_value(probe.displacement[2])
            ));
        }
        ui.label(format!(
            "Displacement magnitude: {} m",
            format_result_value(probe.displacement_magnitude)
        ));
        ui.label(format!(
            "Nodal von Mises: {} Pa",
            format_result_value(probe.nodal_von_mises)
        ));
        if mesh_dim == 2 {
            ui.label(format!(
                "Reaction: X = {}, Y = {}",
                format_result_value(probe.reaction[0]),
                format_result_value(probe.reaction[1])
            ));
        } else {
            ui.label(format!(
                "Reaction: X = {}, Y = {}, Z = {}",
                format_result_value(probe.reaction[0]),
                format_result_value(probe.reaction[1]),
                format_result_value(probe.reaction[2])
            ));
        }
        ui.label(format!(
            "Current field ({}): {} {}",
            probe.current_field.label(),
            format_result_value(probe.current_value),
            probe.current_field.unit()
        ));
    }

    ui.separator();
    if let Some(result) = app.project().and_then(|project| project.analysis_result()) {
        let report = &result.report;
        ui.label(RichText::new("Analysis Report").strong());
        ui.label(format!("Nodes: {}", report.n_nodes));
        ui.label(format!("Domain elements: {}", report.n_elements));
        ui.label(format!("Total DOFs: {}", report.n_total_dof));
        ui.label(format!("Free DOFs: {}", report.n_free_dof));
        ui.label(format!(
            "Relative residual: {}",
            format_result_value(report.relative_residual)
        ));
        ui.label(format!(
            "Equilibrium relative error: {}",
            format_result_value(report.equilibrium_rel_error)
        ));
        ui.label(format!(
            "Max displacement norm: {} m",
            format_result_value(report.max_displacement_norm)
        ));
        ui.label(format!(
            "Reaction sum: X = {}, Y = {}, Z = {}",
            format_result_value(report.reaction_sum[0]),
            format_result_value(report.reaction_sum[1]),
            format_result_value(report.reaction_sum[2])
        ));
    } else if !solving {
        ui.label("Analysis Report: no result");
    }
}

fn draw_result_legend(app: &mut AppState, ui: &mut egui::Ui, rect: egui::Rect) {
    if !app.has_displayable_result() {
        return;
    }
    let Some(range) = app.active_color_range() else {
        return;
    };
    let field = app.result_display().field;
    let extrema = app.result_extrema();
    let probe_node = app.result_probe_node();
    let scale = app.effective_deformation_scale();
    let mut clicked_node = None;
    egui::Area::new(egui::Id::unique("results_legend_overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(rect.min.x + 12.0, rect.max.y - 112.0))
        .show(ui.ctx(), |ui| {
            let tokens = theme::tokens(ui.ctx());
            egui::Frame::new()
                .fill(tokens.colors.elevated)
                .inner_margin(tokens.spacing.sm)
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.label(format!("{} [{}]", field.label(), field.unit()));
                    let (bar, _) =
                        ui.allocate_exact_size(egui::vec2(220.0, 12.0), egui::Sense::hover());
                    let painter = ui.painter();
                    let segments = 40usize;
                    for index in 0..segments {
                        let t = (index as f64 + 0.5) / segments as f64;
                        let color = contour_color(t);
                        let color = Color32::from_rgb(
                            (color[0] * 255.0).round() as u8,
                            (color[1] * 255.0).round() as u8,
                            (color[2] * 255.0).round() as u8,
                        );
                        let x0 = bar.min.x + bar.width() * index as f32 / segments as f32;
                        let x1 = bar.min.x + bar.width() * (index + 1) as f32 / segments as f32;
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(x0, bar.min.y),
                                egui::pos2(x1, bar.max.y),
                            ),
                            0.0,
                            color,
                        );
                    }
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "{} {}",
                            format_result_value(range[0]),
                            field.unit()
                        ));
                        ui.label(format!(
                            "{} {}",
                            format_result_value(range[1]),
                            field.unit()
                        ));
                    });
                    if let Some(scale) = scale {
                        ui.label(format!("Deformation scale: {}", format_result_value(scale)));
                    }
                    if let Some((min_node, max_node)) = extrema {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    probe_node == Some(min_node),
                                    format!("Min node: {min_node} (0-based)"),
                                )
                                .clicked()
                            {
                                clicked_node = Some(min_node);
                            }
                            if ui
                                .selectable_label(
                                    probe_node == Some(max_node),
                                    format!("Max node: {max_node} (0-based)"),
                                )
                                .clicked()
                            {
                                clicked_node = Some(max_node);
                            }
                        });
                    }
                });
        });
    if let Some(node) = clicked_node {
        app.select_result_node(node);
    }
}

fn axis_color(axis: Axis) -> Color32 {
    match axis {
        Axis::X => Color32::from_rgb(0xE0, 0x5B, 0x5B),
        Axis::Y => Color32::from_rgb(0x38, 0xC1, 0x72),
        Axis::Z => Color32::from_rgb(0x4D, 0xA3, 0xFF),
    }
}

fn axis_view_accessible_name(axis: Axis) -> &'static str {
    match axis {
        Axis::X => "X axis view",
        Axis::Y => "Y axis view",
        Axis::Z => "Z axis view",
    }
}

fn preset_hover_text(preset: ViewPreset) -> &'static str {
    match preset {
        ViewPreset::Front => "Front view",
        ViewPreset::Top => "Top view",
        ViewPreset::Right => "Right view",
        ViewPreset::Iso => "Isometric view",
        ViewPreset::Xy => "Reset to XY top view",
    }
}

/// Paint the XYZ (or XY in 2D) orientation gizmo and return the preset hinted
/// by a clicked axis, if any.
fn view_axis_gizmo(ui: &mut egui::Ui, chrome: &ViewChrome) -> Option<ViewPreset> {
    let tokens = theme::tokens(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(144.0, 112.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = (rect.width().min(rect.height()) * 0.5 - 14.0).max(10.0);
    let mut triggered = None;
    painter.circle_filled(center, 2.5, tokens.colors.muted);
    for indicator in chrome.visible_axes() {
        let screen = indicator.screen;
        let length = (screen[0] * screen[0] + screen[1] * screen[1]).sqrt();
        let (dir_x, dir_y) = if length > 0.05 {
            (screen[0] / length, -screen[1] / length)
        } else {
            match indicator.axis {
                Axis::X => (1.0, 0.0),
                Axis::Y => (0.0, 1.0),
                Axis::Z => (0.7, -0.7),
            }
        };
        let reach = if length > 0.05 {
            radius * (0.45 + 0.55 * length.min(1.0)) as f32
        } else {
            radius * 0.22
        };
        let endpoint = center + egui::vec2(dir_x as f32, dir_y as f32) * reach;
        let color = axis_color(indicator.axis);
        painter.line_segment([center, endpoint], egui::Stroke::new(2.0, color));
        painter.circle_filled(endpoint, 9.0, color);
        painter.text(
            endpoint,
            egui::Align2::CENTER_CENTER,
            indicator.axis.label(),
            egui::FontId::proportional(11.0),
            Color32::from_rgb(0x10, 0x16, 0x1D),
        );
        let hit_rect = egui::Rect::from_center_size(endpoint, egui::vec2(24.0, 24.0));
        let response = ui.interact(
            hit_rect,
            ui.make_persistent_id(("viewport_axis", indicator.axis.label())),
            egui::Sense::click(),
        );
        let accessible = axis_view_accessible_name(indicator.axis);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible));
        let hover = match ViewPreset::for_axis(chrome.dim, indicator.axis) {
            Some(preset) => format!("{accessible} ({})", preset.label()),
            None => accessible.to_string(),
        };
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hover);
        if response.clicked() {
            triggered = ViewPreset::for_axis(chrome.dim, indicator.axis);
        }
    }
    triggered
}

fn view_scale_reference(ui: &mut egui::Ui, scale: &ScaleReference) {
    let tokens = theme::tokens(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens.spacing.xs;
        ui.label("Scale");
        let pixel_length = (scale.pixel_length as f32).clamp(8.0, 140.0);
        let (bar, _) = ui.allocate_exact_size(egui::vec2(pixel_length, 14.0), egui::Sense::hover());
        let painter = ui.painter();
        let y = bar.center().y;
        let color = tokens.colors.text;
        let stroke = egui::Stroke::new(1.5, color);
        painter.line_segment([egui::pos2(bar.min.x, y), egui::pos2(bar.max.x, y)], stroke);
        painter.line_segment(
            [
                egui::pos2(bar.min.x, y - 4.0),
                egui::pos2(bar.min.x, y + 4.0),
            ],
            stroke,
        );
        painter.line_segment(
            [
                egui::pos2(bar.max.x, y - 4.0),
                egui::pos2(bar.max.x, y + 4.0),
            ],
            stroke,
        );
        ui.label(&scale.label);
    });
}

/// Top-right viewport navigation overlay: Fit, view presets, orientation
/// indicator and 2D scale reference. All actions are pure camera state.
fn draw_view_navigation(
    app: &mut AppState,
    ui: &mut egui::Ui,
    rect: egui::Rect,
    viewport_size: [f64; 2],
) {
    let Some(chrome) = app.viewport().view_chrome(viewport_size) else {
        return;
    };
    let tokens = theme::tokens(ui.ctx());
    let mut fit_clicked = false;
    let mut preset_clicked = None;
    egui::Area::new(egui::Id::unique("viewport_navigation_overlay"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(rect.right_top() + egui::vec2(-12.0, 12.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(tokens.colors.elevated)
                .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
                .inner_margin(tokens.spacing.sm)
                .corner_radius(tokens.radii.md)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens.spacing.xs;
                        if components::secondary_button(ui, "Fit")
                            .on_hover_text("Fit view (F)")
                            .clicked()
                        {
                            fit_clicked = true;
                        }
                        for preset in chrome.presets {
                            let active = chrome.active_preset == Some(*preset);
                            if ui
                                .selectable_label(active, preset.label())
                                .on_hover_text(preset_hover_text(*preset))
                                .clicked()
                            {
                                preset_clicked = Some(*preset);
                            }
                        }
                    });
                    ui.add_space(tokens.spacing.xs);
                    if let Some(preset) = view_axis_gizmo(ui, &chrome) {
                        preset_clicked = Some(preset);
                    }
                    if let Some(scale) = &chrome.scale {
                        view_scale_reference(ui, scale);
                    }
                });
        });
    if fit_clicked {
        app.viewport_mut().fit_view(viewport_size);
    }
    if let Some(preset) = preset_clicked {
        app.viewport_mut().apply_preset(preset);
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
                        let rows: Vec<(usize, String, bool, Option<String>)> = app
                            .diagnostics
                            .iter()
                            .enumerate()
                            .map(|(index, diagnostic)| {
                                (
                                    index,
                                    diagnostics::format_diagnostic(diagnostic),
                                    diagnostic.target.is_some(),
                                    diagnostic.detail.as_ref().map(diagnostics::format_detail),
                                )
                            })
                            .collect();
                        for (index, text, clickable, detail) in rows.into_iter().rev() {
                            let response = if clickable {
                                ui.selectable_label(false, text)
                            } else {
                                ui.label(text)
                            };
                            let response = match detail {
                                Some(detail) => response.on_hover_text(detail),
                                None => response,
                            };
                            if clickable && response.clicked() {
                                app.focus_diagnostic(index);
                            }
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
            .map(|group| format!("Physical Group: {}", group_display_name(group)))
            .unwrap_or_else(|| "Physical Group".to_string()),
        TreeSelection::Mesh => "Mesh".to_string(),
        TreeSelection::Material => "Material".to_string(),
        TreeSelection::Dirichlet(index) => format!("Boundary Condition (Dirichlet {index})"),
        TreeSelection::SurfaceTraction(index) => format!("Surface Traction ({index})"),
        TreeSelection::NodalForce(index) => format!("Nodal Force ({index})"),
        TreeSelection::BodyForce => "Body Force".to_string(),
        TreeSelection::Results => "Results".to_string(),
    }
}

fn context_banner(app: &mut AppState, ui: &mut egui::Ui) {
    let Some(blocker) = app.context_blocker() else {
        return;
    };
    let tone = if blocker.kind.is_running() {
        components::Tone::Info
    } else if matches!(
        blocker.kind,
        StepBlockerKind::ResultStale | StepBlockerKind::ResultMissing
    ) {
        components::Tone::Warning
    } else {
        components::Tone::Error
    };
    let mut activate = false;
    let mut open_case = false;
    components::banner_with(ui, tone, |ui| {
        let tokens = theme::tokens(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("[{}]", tone.label()))
                    .small()
                    .strong()
                    .color(tokens.colors.text),
            );
            ui.label(
                RichText::new(&blocker.message)
                    .strong()
                    .color(tokens.colors.text),
            );
            let response = components::secondary_button(ui, blocker.action_label);
            if response.clicked() {
                match blocker.action {
                    BlockerAction::OpenAnalysisCase => open_case = true,
                    BlockerAction::GoToStep(_) | BlockerAction::FocusSelection(_) => {
                        activate = true;
                    }
                }
            }
        });
    });
    if open_case {
        if let Some(path) = pick_open_case_path() {
            app.request_open_case(path);
        }
    } else if activate {
        app.activate_blocker(&blocker);
    }
}

fn central_viewport(app: &mut AppState, ui: &mut egui::Ui) {
    egui::CentralPanel::default().show(ui, |ui| {
        context_banner(app, ui);
        if app.project().is_none() {
            start_screen::show(app, ui);
            return;
        }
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
        {
            let viewport = app.viewport_mut();
            if fit_clicked || viewport.take_fit_request() {
                viewport.fit_view(viewport_size);
            }
            if response.hovered() && ui.input(|input| input.key_pressed(egui::Key::F)) {
                viewport.fit_view(viewport_size);
            }
            if response.dragged_by(egui::PointerButton::Primary) {
                let delta = response.drag_delta();
                viewport.orbit(delta.x as f64, delta.y as f64);
            }
            if response.dragged_by(egui::PointerButton::Secondary)
                || response.dragged_by(egui::PointerButton::Middle)
            {
                let delta = response.drag_delta();
                viewport.pan(delta.x as f64, delta.y as f64, viewport_size);
            }
            if response.hovered() {
                let scroll = ui.input(|input| input.smooth_scroll_delta.y);
                if scroll.abs() > f32::EPSILON {
                    viewport.zoom(scroll as f64);
                }
            }
        }
        if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let local = [
                (pointer.x - rect.min.x) as f64,
                (pointer.y - rect.min.y) as f64,
            ];
            if app.selection() == TreeSelection::Results {
                app.pick_results_viewport(local, viewport_size);
            } else {
                app.pick_viewport(local, viewport_size);
            }
        }

        let background = theme::tokens(ui.ctx()).colors.background;
        ui.painter().rect_filled(rect, 0.0, background);
        let highlight = app.viewport_highlight();
        app.viewport().paint(ui, rect, highlight);
        draw_result_legend(app, ui, rect);
        draw_view_navigation(app, ui, rect, viewport_size);

        if let Some(index) = app.highlighted_node() {
            let screen = if app.selection() == TreeSelection::Results {
                app.viewport().project_result_node(index, viewport_size)
            } else {
                app.viewport().project_node(index, viewport_size)
            };
            if let Some(screen) = screen {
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
                    format!("Node {index} (0-based)"),
                    egui::FontId::monospace(12.0),
                    Color32::from_rgb(255, 190, 120),
                );
            }
        }
    });
}

fn app_can_start_mesh_job(app: &AppState) -> bool {
    app.project().is_some()
        && !app.is_loading_mesh()
        && !app.is_mesh_job_running()
        && !app.is_solving()
}

fn import_mesh_disabled_hint(app: &AppState) -> &'static str {
    if app.project().is_none() {
        "Open or create an Analysis Case before importing a Mesh"
    } else if app.is_solving() {
        "Wait for Solve to finish"
    } else {
        "Wait for the current Mesh operation to finish"
    }
}

fn generate_mesh_disabled_hint(app: &AppState) -> &'static str {
    if app.project().is_none() {
        "Open or create an Analysis Case before generating a Mesh"
    } else if app.is_solving() {
        "Wait for Solve to finish"
    } else {
        "Wait for the current Mesh operation to finish"
    }
}

fn generate_mesh_modal(app: &mut AppState, ui: &mut egui::Ui) {
    if !app.generate_dialog_open() {
        return;
    }
    let mut choose_geometry = false;
    let mut close = false;
    egui::Modal::new(egui::Id::unique("generate_mesh")).show(ui.ctx(), |ui| {
        ui.set_min_width(420.0);
        ui.heading("Generate Mesh");
        ui.label("Create a 2D Tri3 or 3D Tet4 Mesh from STEP/STP, BREP, or .geo.");
        let label = ui.label("Max element size (MeshSizeMax)");
        let mut text = app.generate_max_size_text().to_string();
        let response = ui
            .add(TextEdit::singleline(&mut text).hint_text("Leave empty for Gmsh auto"))
            .labelled_by(label.id);
        if response.changed() {
            app.set_generate_max_size_text(text);
        }
        if let Some(error) = app.generate_max_size_error() {
            components::error_text(ui, &error);
        }
        ui.label("Only a global maximum element size is supported.");
        ui.label("IGES/IGS is not supported (Gmsh/OCC imports it as surface-only geometry).");
        ui.horizontal(|ui| {
            let valid = app.generate_max_size_error().is_none();
            if ui
                .add_enabled(valid, Button::new("Choose Geometry and Generate"))
                .on_disabled_hover_text("Fix the max element size first")
                .clicked()
            {
                choose_geometry = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    if close {
        app.close_generate_dialog();
    }
    if choose_geometry && let Some(path) = pick_generate_geometry_path() {
        app.close_generate_dialog();
        app.request_generate_mesh(path);
    }
}

fn pick_generate_geometry_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(
            "Gmsh Geometry (STEP/STP, BREP, GEO)",
            &["step", "stp", "brep", "geo"],
        )
        .pick_file()
}

fn mesh_overwrite_modal(app: &mut AppState, ui: &mut egui::Ui) {
    let Some(prompt) = app.mesh_overwrite_prompt().cloned() else {
        return;
    };
    let mut decision = None;
    egui::Modal::new(egui::Id::unique("mesh_overwrite")).show(ui.ctx(), |ui| {
        ui.set_min_width(360.0);
        ui.heading("Mesh file already exists");
        ui.label(format!(
            "'{}' already exists in the Analysis Case directory.",
            prompt
                .target
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| prompt.target.display().to_string())
        ));
        ui.label(format!("Overwrite '{}'?", prompt.target.display()));
        ui.horizontal(|ui| {
            if ui.button("Overwrite").clicked() {
                decision = Some(true);
            }
            if ui.button("Cancel").clicked() {
                decision = Some(false);
            }
        });
    });
    if let Some(overwrite) = decision {
        app.resolve_mesh_overwrite(overwrite);
        ui.ctx().request_repaint();
    }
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

pub(super) fn pick_new_case_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Analysis Case", &["json"])
        .set_file_name("case.json")
        .save_file()
}

pub(super) fn pick_open_case_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Analysis Case", &["json"])
        .pick_file()
}

fn pick_import_mesh_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Gmsh Mesh", &["msh"])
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
