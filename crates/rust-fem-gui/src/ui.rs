//! egui rendering for the Classic CAE four-zone desktop shell.

pub mod components;
mod diagnostics_drawer;
pub mod start_screen;
pub mod strings;

use std::path::PathBuf;
use std::time::Duration;

use crate::app::{
    AppState, DirtyDecision, MaterialErrors, PendingAction, TargetPickTarget, TreeSelection,
    allowed_material_kinds, step_for_selection,
};
use crate::bc_loads::PhysicalGroupChoice;
use crate::fonts;
use crate::geometry_descriptor;
use crate::results::{RangeMode, ResultField, ScaleMode, contour_color, format_result_value};
use crate::theme;
use crate::viewport::{Axis, ScaleReference, ViewChrome, ViewPreset};
use crate::workflow::{BlockerAction, StepBlockerKind, StepStatus, WorkflowStep};
use egui::collapsing_header::CollapsingResponse;
use egui::{
    Align, Button, CollapsingHeader, Color32, ComboBox, DragValue, Layout, RichText, TextEdit,
};
use rust_fem::mesh::PhysicalGroup;

/// Default desktop window size baseline (width, height).
pub const DEFAULT_WINDOW_SIZE: [f32; 2] = [1280.0, 800.0];
/// Minimum desktop window size baseline (width, height).
pub const MIN_WINDOW_SIZE: [f32; 2] = [1024.0, 700.0];

/// Collapsed height of the Diagnostics Drawer in logical pixels.
pub const DIAGNOSTICS_DRAWER_COLLAPSED_HEIGHT: f32 = 32.0;

pub fn show(app: &mut AppState, ui: &mut egui::Ui) {
    theme::apply(ui.ctx(), app.theme_preference());
    fonts::install(ui.ctx());
    app.poll_jobs();
    handle_shortcuts(app, ui);

    top_menu(app, ui);
    app_bar(app, ui);
    step_action_bar(app, ui);
    diagnostics_drawer::show(app, ui);
    left_outline(app, ui);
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
    // Open modals own Escape through `ModalResponse::should_close` and block
    // every other global shortcut until they are dismissed.
    if app.any_modal_open() {
        return;
    }
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        if app.is_picking_target() {
            app.cancel_target_pick();
        } else if app.pending_delete().is_some() {
            app.cancel_delete();
        }
    }
    let (modifiers, new_key, open_key, save_key, fit_key, step_digit) = ui.input(|input| {
        let digit = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
        ]
        .into_iter()
        .position(|key| input.key_pressed(key));
        (
            input.modifiers,
            input.key_pressed(egui::Key::N),
            input.key_pressed(egui::Key::O),
            input.key_pressed(egui::Key::S),
            input.key_pressed(egui::Key::F),
            digit,
        )
    });
    let text_edit_focused = ui.ctx().text_edit_focused();
    if modifiers.command {
        if new_key
            && !app.is_solving()
            && let Some(path) = app.pick_new_case_path()
        {
            app.request_new_case(path);
        }
        if open_key
            && !app.is_solving()
            && let Some(path) = app.pick_open_case_path()
        {
            app.request_open_case(path);
        }
        if save_key && modifiers.shift {
            if !app.is_solving()
                && let Some(path) = app.pick_save_as_path()
            {
                let _ = app.save_as(path);
            }
        } else if save_key && !modifiers.shift && app.can_save() {
            let _ = app.save();
        }
        if let Some(index) = step_digit
            && let Some(step) = WorkflowStep::from_index(index)
        {
            app.select_workflow_step(step);
        }
    } else if fit_key && !modifiers.any() && !text_edit_focused {
        app.request_fit_view();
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
                        if let Some(path) = app.pick_new_case_path() {
                            app.request_new_case(path);
                        }
                    }
                    if ui
                        .add_enabled(!app.is_solving(), Button::new("Open Analysis Case"))
                        .on_disabled_hover_text(editing_hint)
                        .clicked()
                    {
                        ui.close();
                        if let Some(path) = app.pick_open_case_path() {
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
                        if let Some(path) = app.pick_save_as_path() {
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
            let visible_label = if current {
                format!("▶ {label}")
            } else {
                label.to_string()
            };
            let response = ui
                .add(
                    Button::new(RichText::new(visible_label).color(text_color))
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
            components::paint_focus_ring(ui, &response);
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

fn left_outline(app: &mut AppState, ui: &mut egui::Ui) {
    if app.outline_collapsed() {
        egui::Panel::left("model_outline_rail")
            .resizable(false)
            .exact_size(36.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                let response =
                    components::secondary_button(ui, "›").on_hover_text("Expand Model Outline");
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Expand Model Outline")
                });
                if response.clicked() {
                    app.set_outline_collapsed(false);
                }
            });
        return;
    }
    egui::Panel::left("model_outline")
        .resizable(true)
        .default_size(264.0)
        .min_size(200.0)
        .max_size(420.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                components::section_heading(ui, "Model Outline");
                let response =
                    components::secondary_button(ui, "‹").on_hover_text("Collapse Model Outline");
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Collapse Model Outline")
                });
                if response.clicked() {
                    app.set_outline_collapsed(true);
                }
            });
            ui.separator();
            let reveal_selection = app.outline_scroll_to_selection_pending();
            let reveal_stage = step_for_selection(app.selection());
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    outline_stage(
                        ui,
                        "outline_stage_mesh",
                        "Mesh",
                        reveal_selection && reveal_stage == WorkflowStep::Mesh,
                        |ui| mesh_outline_section(app, ui, reveal_selection),
                    );
                    outline_stage(
                        ui,
                        "outline_stage_setup",
                        "Setup",
                        reveal_selection && reveal_stage == WorkflowStep::Setup,
                        |ui| setup_outline_section(app, ui),
                    );
                    outline_stage(
                        ui,
                        "outline_stage_solve",
                        "Solve",
                        reveal_selection && reveal_stage == WorkflowStep::Solve,
                        |ui| solve_outline_section(app, ui),
                    );
                    outline_stage(
                        ui,
                        "outline_stage_results",
                        "Results",
                        reveal_selection && reveal_stage == WorkflowStep::Results,
                        |ui| results_outline_section(app, ui),
                    );
                });
            app.clear_outline_scroll_to_selection();
        });
}

fn collapsible_with_open<R>(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    default_open: bool,
    open: Option<bool>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> CollapsingResponse<R> {
    let header = CollapsingHeader::new(title)
        .id_salt(id_salt)
        .default_open(default_open);
    let header = match open {
        Some(open) => header.open(Some(open)),
        None => header,
    };
    let response = header.show(ui, add_contents);
    components::paint_focus_ring(ui, &response.header_response);
    response
}

fn outline_stage<R>(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    open: bool,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> CollapsingResponse<R> {
    let response =
        collapsible_with_open(ui, id_salt, title, true, open.then_some(true), add_contents);
    let accessible = format!("{title} stage");
    response.header_response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, true, accessible.as_str())
    });
    response
}

fn physical_dimension_title(dimension: usize) -> String {
    let name = match dimension {
        0 => "Points",
        1 => "Curves",
        2 => "Surfaces",
        3 => "Volumes",
        _ => "Groups",
    };
    format!("{name} (dim {dimension})")
}

struct PhysicalGroupRow {
    index: usize,
    dimension: usize,
    tag: i32,
    raw_name: Option<String>,
    descriptor: String,
    label: String,
}

fn physical_group_rows(app: &AppState) -> Vec<PhysicalGroupRow> {
    app.group_descriptors()
        .iter()
        .map(|info| PhysicalGroupRow {
            index: info.index,
            dimension: info.dimension,
            tag: info.tag,
            raw_name: info.raw_name.clone(),
            descriptor: info.descriptor.clone(),
            label: info.display_label.clone(),
        })
        .collect()
}

fn mesh_outline_section(app: &mut AppState, ui: &mut egui::Ui, reveal_selection: bool) {
    if app.project().is_none() {
        ui.label("No Analysis Case open");
        return;
    }
    tree_row(app, ui, TreeSelection::Mesh, "Mesh");
    validation_marker(app, ui, TreeSelection::Mesh);
    let has_mesh = app.project().and_then(|project| project.mesh()).is_some();
    if has_mesh {
        let nodes = app
            .project()
            .and_then(|project| project.mesh())
            .map(|mesh| mesh.nodes.len())
            .unwrap_or(0);
        let domain_elements = app
            .mesh_metrics()
            .map(|metrics| metrics.domain_element_count)
            .unwrap_or(0);
        ui.label(format!("Nodes: {nodes}"));
        ui.label(format!("Domain elements: {domain_elements}"));
        let rows = physical_group_rows(app);
        let reveal_dimension = if reveal_selection {
            match app.selection {
                TreeSelection::PhysicalGroup(index) => rows
                    .iter()
                    .find(|row| row.index == index)
                    .map(|row| row.dimension),
                _ => None,
            }
        } else {
            None
        };
        collapsible_with_open(
            ui,
            "outline_physical_groups",
            "Physical Groups",
            true,
            reveal_dimension.map(|_| true),
            |ui| {
                let mut filter = app.physical_group_filter().to_string();
                ui.horizontal(|ui| {
                    let label = ui.label("Filter Physical Groups");
                    let response = ui
                        .add(
                            TextEdit::singleline(&mut filter)
                                .hint_text("名称/描述/dim/tag")
                                .desired_width(ui.available_width().max(64.0)),
                        )
                        .labelled_by(label.id);
                    if response.changed() {
                        app.set_physical_group_filter(filter.clone());
                    }
                });
                if rows.is_empty() {
                    ui.label("No Physical Groups");
                    return;
                }
                let visible: Vec<&PhysicalGroupRow> = rows
                    .iter()
                    .filter(|row| {
                        geometry_descriptor::matches_group_filter_parts(
                            row.raw_name.as_deref(),
                            row.dimension,
                            row.tag,
                            &row.descriptor,
                            &filter,
                        )
                    })
                    .collect();
                if visible.is_empty() {
                    ui.label("No matching Physical Groups");
                    return;
                }
                let mut dimensions: Vec<usize> = visible.iter().map(|row| row.dimension).collect();
                dimensions.sort_unstable();
                dimensions.dedup();
                for dimension in dimensions {
                    let title = physical_dimension_title(dimension);
                    let groups: Vec<&PhysicalGroupRow> = visible
                        .iter()
                        .copied()
                        .filter(|row| row.dimension == dimension)
                        .collect();
                    collapsible_with_open(
                        ui,
                        ("outline_physical_dimension", dimension),
                        &title,
                        true,
                        (reveal_dimension == Some(dimension)).then_some(true),
                        |ui| {
                            let pick_dimension = app.target_pick_dimension();
                            for row in &groups {
                                let selection = TreeSelection::PhysicalGroup(row.index);
                                let incompatible = pick_dimension
                                    .is_some_and(|required| required != row.dimension);
                                if incompatible {
                                    let label = format!("{} (不可用)", row.label);
                                    ui.add_enabled_ui(false, |ui| {
                                        components::selectable_label(ui, false, &label)
                                    })
                                    .inner
                                    .on_disabled_hover_text(format!(
                                        "当前视口拾取模式仅支持 dim {} 边界组",
                                        pick_dimension.unwrap_or(0)
                                    ));
                                    validation_marker(app, ui, selection);
                                } else {
                                    tree_row(app, ui, selection, &row.label);
                                    validation_marker(app, ui, selection);
                                }
                            }
                        },
                    );
                }
            },
        );
    } else if app.is_loading_mesh() {
        ui.label("Loading Mesh…");
        if let Some(stage) = app.open_mesh_stage() {
            ui.label(stage);
        }
    } else {
        ui.label("No Mesh loaded");
    }
}

fn setup_outline_section(app: &mut AppState, ui: &mut egui::Ui) {
    if app.project().is_none() {
        ui.label("No Analysis Case open");
        return;
    }
    let tokens = theme::tokens(ui.ctx());
    tree_row(app, ui, TreeSelection::Material, "Material");
    validation_marker(app, ui, TreeSelection::Material);
    if !app.material_editor.defined() {
        ui.colored_label(tokens.colors.warning, "Material undefined");
    } else if !app.material_errors().is_empty() {
        ui.colored_label(tokens.colors.error, "Material invalid");
    }

    ui.add_space(tokens.spacing.xs);
    let mesh_ready = app.mesh_dim().is_some() && !app.is_solving();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Boundary Conditions").strong());
        let add = ui
            .add_enabled_ui(mesh_ready, |ui| {
                components::secondary_button(ui, "+ Dirichlet")
            })
            .inner
            .on_disabled_hover_text("Load a Mesh before editing Boundary Conditions");
        if add.clicked() {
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

    ui.add_space(tokens.spacing.xs);
    ui.label(RichText::new("Loads").strong());
    ui.horizontal_wrapped(|ui| {
        let add_traction = ui
            .add_enabled_ui(mesh_ready, |ui| {
                components::secondary_button(ui, "+ Surface Traction")
            })
            .inner
            .on_disabled_hover_text("Load a Mesh before editing Loads");
        if add_traction.clicked() {
            app.add_surface_traction();
        }
        let add_nodal = ui
            .add_enabled_ui(mesh_ready, |ui| {
                components::secondary_button(ui, "+ Nodal Force")
            })
            .inner
            .on_disabled_hover_text("Load a Mesh before editing Loads");
        if add_nodal.clicked() {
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

    ui.add_space(tokens.spacing.xs);
    tree_row(app, ui, TreeSelection::BodyForce, "Body Force");
    validation_marker(app, ui, TreeSelection::BodyForce);
}

fn solve_outline_section(app: &mut AppState, ui: &mut egui::Ui) {
    tree_row(app, ui, TreeSelection::Solve, "Validation Summary");
    if app.project().is_none() {
        ui.label("No Analysis Case");
        return;
    }
    if app.is_loading_mesh() {
        ui.label("Loading Mesh…");
        if let Some(stage) = app.open_mesh_stage() {
            ui.label(stage);
        }
        return;
    }
    if app.is_solving() {
        ui.label("Solving…");
        if let Some(stage) = app.solve_stage() {
            ui.label(stage);
        }
        return;
    }
    if !app.material_editor.defined() {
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
}

fn results_outline_section(app: &mut AppState, ui: &mut egui::Ui) {
    tree_row(app, ui, TreeSelection::Results, "Results");
    let Some(project) = app.project() else {
        ui.label("No Analysis Case");
        ui.label("No Analysis Result");
        return;
    };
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
}

fn tree_row(app: &mut AppState, ui: &mut egui::Ui, selection: TreeSelection, label: &str) {
    let selected = app.selection == selection;
    let response = components::selectable_label(ui, selected, label);
    if selected && app.take_outline_scroll_to_selection() {
        response.scroll_to_me(Some(egui::Align::Center));
    }
    if response.clicked() {
        app.select_from_outline(selection);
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

fn inspector_title(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.label(RichText::new(text).heading())
}

fn inspector_section(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let response = components::section_heading(ui, text);
    let accessible = format!("{text} section");
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, accessible.as_str()));
    response
}

fn right_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    if app.inspector_collapsed() {
        egui::Panel::right("inspector_rail")
            .resizable(false)
            .exact_size(36.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                let response =
                    components::secondary_button(ui, "‹").on_hover_text("Expand Inspector");
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Expand Inspector")
                });
                if response.clicked() {
                    app.set_inspector_collapsed(false);
                }
            });
        return;
    }
    egui::Panel::right("inspector")
        .resizable(true)
        .default_size(340.0)
        .min_size(260.0)
        .max_size(480.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("Inspector");
                let response =
                    components::secondary_button(ui, "›").on_hover_text("Collapse Inspector");
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Collapse Inspector")
                });
                if response.clicked() {
                    app.set_inspector_collapsed(true);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if app.project.is_none() {
                        ui.label("Open or create an Analysis Case to begin.");
                        return;
                    }
                    ui.add_enabled_ui(!app.is_solving(), |ui| match app.selection {
                        TreeSelection::Mesh => mesh_inspector(app, ui),
                        TreeSelection::Material => material_inspector(app, ui),
                        TreeSelection::Dirichlet(index) => dirichlet_inspector(app, ui, index),
                        TreeSelection::SurfaceTraction(index) => {
                            surface_traction_inspector(app, ui, index)
                        }
                        TreeSelection::NodalForce(index) => nodal_force_inspector(app, ui, index),
                        TreeSelection::BodyForce => body_force_inspector(app, ui),
                        TreeSelection::PhysicalGroup(index) => {
                            physical_group_inspector(app, ui, index)
                        }
                        TreeSelection::Node(index) => node_inspector(app, ui, index),
                        TreeSelection::Solve => solve_inspector(app, ui),
                        TreeSelection::Results => results_inspector(app, ui),
                    });
                });
        });
}

fn mesh_inspector(app: &AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, "Mesh");
    let Some(project) = app.project() else {
        return;
    };
    inspector_section(ui, "Summary");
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
    inspector_section(ui, "Physical Groups");
    ui.label(format!("Physical Groups: {}", mesh.physical_groups.len()));
    for info in app.group_descriptors() {
        ui.label(format!(
            "  dim {} tag {} {}",
            info.dimension, info.tag, info.detail_label
        ));
    }
}

fn physical_group_inspector(app: &AppState, ui: &mut egui::Ui, index: usize) {
    ui.label(RichText::new("Physical Group").heading());
    let Some(mesh) = app.project().and_then(|project| project.mesh()) else {
        ui.label("Physical Group not available");
        return;
    };
    let Some(group) = mesh.physical_groups.get(index) else {
        ui.label("Physical Group not available");
        return;
    };
    let descriptor = app
        .group_descriptors()
        .get(index)
        .map(|info| info.descriptor.clone())
        .unwrap_or_else(|| geometry_descriptor::geometry_descriptor(mesh, index));
    ui.label(format!("Name: {}", group_display_name(group)));
    ui.label(format!("Geometry Descriptor: {descriptor}"));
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

    inspector_section(ui, "Material properties");
    {
        let editor = &mut app.material_editor;
        let mut edited = false;
        edited |= components::labeled_text_field(
            ui,
            "Young's modulus",
            Some("Pa"),
            errors.youngs_modulus.as_deref(),
            &mut editor.youngs_modulus_text,
            "e.g. 200000000000",
        )
        .changed();
        edited |= components::labeled_text_field(
            ui,
            "Poisson's ratio",
            None,
            errors.poisson_ratio.as_deref(),
            &mut editor.poisson_ratio_text,
            "e.g. 0.3",
        )
        .changed();
        if edited {
            editor.defined = true;
            changed = true;
        }
    }

    inspector_section(ui, "Elasticity");
    let allowed = mesh_dim.map(allowed_material_kinds).unwrap_or(&[]);
    if allowed.is_empty() {
        ui.label("Elasticity kind: load a Mesh first");
        if let Some(error) = &errors.kind {
            components::error_text(ui, error);
        }
    } else {
        let editor = &mut app.material_editor;
        let before = editor.kind;
        components::labeled_field(
            ui,
            "Elasticity kind",
            None,
            errors.kind.as_deref(),
            |ui, label_id| {
                ComboBox::from_id_salt("material_elasticity_kind")
                    .selected_text(format!("{:?}", editor.kind))
                    .show_ui(ui, |ui| {
                        for &kind in allowed {
                            let label = format!("{kind:?}");
                            if components::selectable_label(ui, editor.kind == kind, &label)
                                .clicked()
                            {
                                editor.kind = kind;
                            }
                        }
                    })
                    .response
                    .labelled_by(label_id)
            },
        );
        if editor.kind != before {
            editor.defined = true;
            changed = true;
        }
    }

    if changed {
        app.on_material_modified();
        ui.ctx().request_repaint();
    }
}

fn body_force_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, "Body Force");
    let Some(mesh_dim) = app.mesh_dim() else {
        ui.label("Load a Mesh before editing Body Force");
        return;
    };
    let Some(force) = app.body_force() else {
        return;
    };
    inspector_section(ui, "Body Force");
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
        let label = format!("Body force {axis}");
        let edited = components::labeled_field(ui, &label, Some("N/m³"), None, |ui, label_id| {
            ui.add(DragValue::new(&mut value).speed(1.0))
                .labelled_by(label_id)
                .changed()
        });
        if edited {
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

fn pick_button_compatible_dimension(app: &AppState) -> Option<usize> {
    let dimension = app.mesh_dim()?.checked_sub(1)?;
    let has_compatible = app
        .project()
        .and_then(|project| project.mesh())
        .is_some_and(|mesh| {
            mesh.physical_groups
                .iter()
                .any(|group| group.dimension == dimension)
        });
    has_compatible.then_some(dimension)
}

fn target_pick_controls(app: &mut AppState, ui: &mut egui::Ui, target: TargetPickTarget) {
    let compatible_dimension = pick_button_compatible_dimension(app);
    let active = app.target_pick().is_some_and(|pick| pick.target == target);
    ui.horizontal_wrapped(|ui| {
        let response = ui
            .add_enabled_ui(compatible_dimension.is_some(), |ui| {
                components::secondary_button(ui, "从视口拾取")
            })
            .inner;
        let response = match compatible_dimension {
            Some(dimension) => response.on_hover_text(format!(
                "在视口点击 dim {dimension} 兼容边界 Physical Group 以设置目标组"
            )),
            None => response.on_disabled_hover_text("当前 Mesh 没有维度兼容的边界 Physical Group"),
        };
        if response.clicked() {
            app.start_target_pick();
        }
        if active {
            let tokens = theme::tokens(ui.ctx());
            ui.label(
                RichText::new("拾取中：在视口点击兼容边界，Esc 取消")
                    .small()
                    .color(tokens.colors.accent),
            );
        }
    });
}

fn delete_controls(
    app: &mut AppState,
    ui: &mut egui::Ui,
    selection: TreeSelection,
    object_name: &str,
    delete_label: &str,
) {
    ui.separator();
    if app.pending_delete() == Some(selection) {
        components::banner(
            ui,
            components::Tone::Warning,
            "Confirm delete",
            &format!("Delete this {object_name}? This cannot be undone."),
        );
        ui.horizontal(|ui| {
            if components::danger_button(ui, "Confirm Delete").clicked() {
                app.confirm_delete();
            }
            if components::secondary_button(ui, "Cancel").clicked() {
                app.cancel_delete();
            }
        });
    } else if components::danger_button(ui, delete_label).clicked() {
        app.request_delete(selection);
    }
}

fn dirichlet_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    inspector_title(ui, "Boundary Condition (Dirichlet)");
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

    inspector_section(ui, "Target");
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
    let pick_dimension = app.target_pick_dimension();
    if !mode {
        let selected = selected_group_label(&choices, spec.group.as_deref());
        components::labeled_field(
            ui,
            "Group",
            None,
            errors.reference.as_deref(),
            |ui, label_id| {
                ComboBox::from_id_salt(("dirichlet_group", index))
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        if components::selectable_label(ui, spec.group.is_none(), "Select…")
                            .clicked()
                        {
                            app.set_dirichlet_group(index, None);
                        }
                        for choice in &choices {
                            let compatible =
                                pick_dimension.is_none_or(|required| choice.dimension == required);
                            let label = if compatible {
                                choice.label.clone()
                            } else {
                                format!("{} (不可用)", choice.label)
                            };
                            let selected = spec.group.as_deref() == Some(choice.key.as_str());
                            let clicked = ui
                                .add_enabled_ui(compatible, |ui| {
                                    components::selectable_label(ui, selected, &label)
                                })
                                .inner
                                .clicked();
                            if compatible && clicked {
                                app.set_dirichlet_group(index, Some(choice.key.clone()));
                            }
                        }
                    })
                    .response
                    .labelled_by(label_id)
            },
        );
        target_pick_controls(app, ui, TargetPickTarget::Dirichlet(index));
    } else {
        let mut node_text = app.dirichlet_node_text(index);
        let response = components::labeled_text_field(
            ui,
            "Node (0-based)",
            None,
            errors.node.as_deref(),
            &mut node_text,
            "e.g. 0",
        );
        if response.changed() {
            app.set_dirichlet_node_text(index, node_text);
            ui.ctx().request_repaint();
        }
    }

    inspector_section(ui, "Components");
    ui.horizontal(|ui| {
        for component in 0..mesh_dim {
            let mut checked = spec.components.contains(&component);
            if ui.checkbox(&mut checked, axis_title(component)).changed() {
                app.set_dirichlet_component(index, component, checked);
            }
        }
    });
    form_error(ui, &errors.components);

    inspector_section(ui, "Value");
    let mut value_text = app.dirichlet_value_text(index);
    let response = components::labeled_text_field(
        ui,
        "Value",
        Some("m"),
        errors.value.as_deref(),
        &mut value_text,
        "0",
    );
    if response.changed() {
        app.set_dirichlet_value_text(index, value_text);
        ui.ctx().request_repaint();
    }
    for error in &errors.other {
        components::error_text(ui, error);
    }

    delete_controls(
        app,
        ui,
        TreeSelection::Dirichlet(index),
        "Boundary Condition",
        "Delete Boundary Condition",
    );
}

fn surface_traction_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    inspector_title(ui, "Surface Traction");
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
    let pick_dimension = app.target_pick_dimension();

    inspector_section(ui, "Target");
    let selected = if spec.group.is_empty() {
        "Select a physical group".into()
    } else {
        selected_group_label(&choices, Some(spec.group.as_str()))
    };
    components::labeled_field(
        ui,
        "Group",
        None,
        errors.group.as_deref(),
        |ui, label_id| {
            ComboBox::from_id_salt(("surface_traction_group", index))
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    if components::selectable_label(ui, spec.group.is_empty(), "Select…").clicked()
                    {
                        app.set_surface_traction_group(index, None);
                    }
                    for choice in &choices {
                        let compatible =
                            pick_dimension.is_none_or(|required| choice.dimension == required);
                        let label = if compatible {
                            choice.label.clone()
                        } else {
                            format!("{} (不可用)", choice.label)
                        };
                        let selected = spec.group == choice.key;
                        let clicked = ui
                            .add_enabled_ui(compatible, |ui| {
                                components::selectable_label(ui, selected, &label)
                            })
                            .inner
                            .clicked();
                        if compatible && clicked {
                            app.set_surface_traction_group(index, Some(choice.key.clone()));
                        }
                    }
                })
                .response
                .labelled_by(label_id)
        },
    );
    target_pick_controls(app, ui, TargetPickTarget::SurfaceTraction(index));

    inspector_section(ui, "Traction");
    ui.label("Traction in global coordinates (N/m²)");
    for (component, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if mesh_dim == 2 && component == 2 {
            continue;
        }
        let mut text = app.surface_traction_component_text(index, component);
        let label = format!("Traction {axis}");
        let response = components::labeled_text_field(
            ui,
            &label,
            Some("N/m²"),
            errors.components[component].as_deref(),
            &mut text,
            "0",
        );
        if response.changed() {
            app.set_surface_traction_component_text(index, component, text);
            ui.ctx().request_repaint();
        }
    }
    if mesh_dim == 2 {
        ui.label("2D Mesh: out-of-plane z component hidden and forced to 0.");
    }
    form_error(ui, &errors.vector);
    for error in &errors.other {
        components::error_text(ui, error);
    }

    delete_controls(
        app,
        ui,
        TreeSelection::SurfaceTraction(index),
        "Surface Traction",
        "Delete Surface Traction",
    );
}

fn nodal_force_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    inspector_title(ui, "Nodal Force");
    let Some(_spec) = app
        .project()
        .and_then(|project| project.config().nodal_forces.get(index))
    else {
        ui.label("Nodal Force not available");
        return;
    };
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let errors = app.nodal_force_errors(index);

    inspector_section(ui, "Target");
    let mut node_text = app.nodal_force_node_text(index);
    let response = components::labeled_text_field(
        ui,
        "Node (0-based)",
        None,
        errors.node.as_deref(),
        &mut node_text,
        "e.g. 0",
    );
    if response.changed() {
        app.set_nodal_force_node_text(index, node_text);
        ui.ctx().request_repaint();
    }

    inspector_section(ui, "Force");
    ui.label("Force in global coordinates (N)");
    for (component, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if mesh_dim == 2 && component == 2 {
            continue;
        }
        let mut text = app.nodal_force_component_text(index, component);
        let label = format!("Force {axis}");
        let response = components::labeled_text_field(
            ui,
            &label,
            Some("N"),
            errors.components[component].as_deref(),
            &mut text,
            "0",
        );
        if response.changed() {
            app.set_nodal_force_component_text(index, component, text);
            ui.ctx().request_repaint();
        }
    }
    if mesh_dim == 2 {
        ui.label("2D Mesh: out-of-plane z component hidden and forced to 0.");
    }
    form_error(ui, &errors.vector);
    for error in &errors.other {
        components::error_text(ui, error);
    }

    delete_controls(
        app,
        ui,
        TreeSelection::NodalForce(index),
        "Nodal Force",
        "Delete Nodal Force",
    );
}

fn solve_inspector(app: &AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, "Solve Status");
    let Some(_project) = app.project() else {
        ui.label("No Analysis Case");
        return;
    };
    inspector_section(ui, "Check Model");
    if app.is_solving() {
        ui.label("Solving…");
        if let Some(stage) = app.solve_stage() {
            ui.label(stage);
        }
    } else if let Some(issues) = app.validation_report() {
        if issues.is_empty() {
            ui.label("Check Model: passed");
        } else {
            ui.label(format!("Check Model: {} issue(s)", issues.len()));
        }
    } else {
        ui.label("Check Model: not run");
    }
    inspector_section(ui, "Workflow Steps");
    for step in WorkflowStep::ALL {
        ui.label(format!(
            "{} step: {}",
            step.label(),
            app.step_status(step).label()
        ));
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
    results_status_banner(app, ui, has_result, solving, stale);

    components::collapsible_section(ui, "results_section_display", "Display", true, |ui| {
        ui.add_enabled_ui(has_result && !solving, |ui| {
            components::labeled_field(ui, "Result Field", None, None, |ui, label_id| {
                ComboBox::from_id_salt("result_field")
                    .selected_text(display.field.label())
                    .show_ui(ui, |ui| {
                        for field in ResultField::fields_for_dim(mesh_dim) {
                            if components::selectable_label(
                                ui,
                                display.field == field,
                                field.label(),
                            )
                            .clicked()
                            {
                                app.set_result_field(field);
                            }
                        }
                    })
                    .response
                    .labelled_by(label_id);
            });

            components::labeled_field(ui, "Deformation", None, None, |ui, _label_id| {
                ui.horizontal(|ui| {
                    let mut deformed = display.deformed;
                    if ui.radio_value(&mut deformed, true, "Deformed").changed() {
                        app.set_result_deformed(true);
                    }
                    if ui.radio_value(&mut deformed, false, "Undeformed").changed() {
                        app.set_result_deformed(false);
                    }
                });
            });

            components::labeled_field(ui, "Scale Mode", None, None, |ui, label_id| {
                ComboBox::from_id_salt("result_scale_mode")
                    .selected_text(display.scale_mode.label())
                    .show_ui(ui, |ui| {
                        for mode in ScaleMode::ALL {
                            if components::selectable_label(
                                ui,
                                display.scale_mode == mode,
                                mode.label(),
                            )
                            .clicked()
                            {
                                app.set_result_scale_mode(mode);
                            }
                        }
                    })
                    .response
                    .labelled_by(label_id);
            });
            if display.scale_mode == ScaleMode::Custom {
                let mut text = app.result_display().custom_scale_text.clone();
                let error = app.custom_scale_error();
                let response = components::labeled_text_field(
                    ui,
                    "Custom scale",
                    None,
                    error.as_deref(),
                    &mut text,
                    "1.0",
                );
                if response.changed() {
                    app.set_custom_scale_text(text);
                    ui.ctx().request_repaint();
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

            components::labeled_field(ui, "Color Range", None, None, |ui, label_id| {
                ComboBox::from_id_salt("result_range_mode")
                    .selected_text(display.range_mode.label())
                    .show_ui(ui, |ui| {
                        for mode in [RangeMode::Auto, RangeMode::Manual] {
                            if components::selectable_label(
                                ui,
                                display.range_mode == mode,
                                mode.label(),
                            )
                            .clicked()
                            {
                                app.set_result_range_mode(mode);
                            }
                        }
                    })
                    .response
                    .labelled_by(label_id);
            });
            if display.range_mode == RangeMode::Manual {
                let mut min_text = app.result_display().manual_min_text.clone();
                let response = components::labeled_text_field(
                    ui,
                    "Manual min",
                    None,
                    None,
                    &mut min_text,
                    "min",
                );
                if response.changed() {
                    app.set_manual_range_min_text(min_text);
                    ui.ctx().request_repaint();
                }
                let mut max_text = app.result_display().manual_max_text.clone();
                let response = components::labeled_text_field(
                    ui,
                    "Manual max",
                    None,
                    None,
                    &mut max_text,
                    "max",
                );
                if response.changed() {
                    app.set_manual_range_max_text(max_text);
                    ui.ctx().request_repaint();
                }
                if components::secondary_button(ui, "Reset Auto").clicked() {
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
    });

    components::collapsible_section(ui, "results_section_probe", "Probe", true, |ui| {
        if let Some(probe) = app.result_probe_info() {
            ui.label(RichText::new("Node Probe").strong());
            ui.label(format!("Node {} (0-based)", probe.node));
            let mut rows = Vec::with_capacity(7);
            if mesh_dim == 2 {
                rows.push((
                    "Coordinates".to_string(),
                    format!(
                        "X = {}, Y = {}",
                        format_result_value(probe.coordinates[0]),
                        format_result_value(probe.coordinates[1])
                    ),
                ));
                rows.push((
                    "Displacement".to_string(),
                    format!(
                        "X = {}, Y = {}",
                        format_result_value(probe.displacement[0]),
                        format_result_value(probe.displacement[1])
                    ),
                ));
            } else {
                rows.push((
                    "Coordinates".to_string(),
                    format!(
                        "X = {}, Y = {}, Z = {}",
                        format_result_value(probe.coordinates[0]),
                        format_result_value(probe.coordinates[1]),
                        format_result_value(probe.coordinates[2])
                    ),
                ));
                rows.push((
                    "Displacement".to_string(),
                    format!(
                        "X = {}, Y = {}, Z = {}",
                        format_result_value(probe.displacement[0]),
                        format_result_value(probe.displacement[1]),
                        format_result_value(probe.displacement[2])
                    ),
                ));
            }
            rows.push((
                "Displacement magnitude".to_string(),
                format!("{} m", format_result_value(probe.displacement_magnitude)),
            ));
            rows.push((
                "Nodal von Mises".to_string(),
                format!("{} Pa", format_result_value(probe.nodal_von_mises)),
            ));
            if mesh_dim == 2 {
                rows.push((
                    "Reaction".to_string(),
                    format!(
                        "X = {}, Y = {}",
                        format_result_value(probe.reaction[0]),
                        format_result_value(probe.reaction[1])
                    ),
                ));
            } else {
                rows.push((
                    "Reaction".to_string(),
                    format!(
                        "X = {}, Y = {}, Z = {}",
                        format_result_value(probe.reaction[0]),
                        format_result_value(probe.reaction[1]),
                        format_result_value(probe.reaction[2])
                    ),
                ));
            }
            rows.push((
                format!("Current field ({})", probe.current_field.label()),
                format!(
                    "{} {}",
                    format_result_value(probe.current_value),
                    probe.current_field.unit()
                ),
            ));
            components::key_value_rows(ui, "results_probe_rows", &rows);
        } else {
            ui.label("Click a node in the viewport or use a Min/Max node control to inspect.");
        }
    });

    components::collapsible_section(
        ui,
        "results_section_report",
        "Analysis Report",
        true,
        |ui| {
            if let Some(result) = app.project().and_then(|project| project.analysis_result()) {
                let report = &result.report;
                let rows = vec![
                    ("Nodes".to_string(), report.n_nodes.to_string()),
                    ("Domain elements".to_string(), report.n_elements.to_string()),
                    ("Total DOFs".to_string(), report.n_total_dof.to_string()),
                    ("Free DOFs".to_string(), report.n_free_dof.to_string()),
                    (
                        "Relative residual".to_string(),
                        format_result_value(report.relative_residual),
                    ),
                    (
                        "Equilibrium relative error".to_string(),
                        format_result_value(report.equilibrium_rel_error),
                    ),
                    (
                        "Max displacement norm".to_string(),
                        format!("{} m", format_result_value(report.max_displacement_norm)),
                    ),
                    (
                        "Reaction sum".to_string(),
                        format!(
                            "X = {}, Y = {}, Z = {}",
                            format_result_value(report.reaction_sum[0]),
                            format_result_value(report.reaction_sum[1]),
                            format_result_value(report.reaction_sum[2])
                        ),
                    ),
                ];
                components::key_value_rows(ui, "results_report_rows", &rows);
            } else if solving {
                ui.label("Analysis Report is available once Solve finishes.");
            } else {
                ui.label("Analysis Report: no result");
            }
        },
    );
}

fn results_status_banner(
    app: &AppState,
    ui: &mut egui::Ui,
    has_result: bool,
    solving: bool,
    stale: bool,
) {
    if solving {
        let message = app.solve_stage().unwrap_or("Solve is running");
        components::banner(ui, components::Tone::Info, "Solving…", message);
    } else if !has_result {
        if stale {
            components::banner(
                ui,
                components::Tone::Warning,
                "No Analysis Result",
                "Model changed — re-run Solve",
            );
        } else {
            components::banner(
                ui,
                components::Tone::Info,
                "No Analysis Result",
                "Run Check Model / Solve",
            );
        }
    } else {
        components::banner(
            ui,
            components::Tone::Success,
            "Analysis Result ready",
            "Display, Probe and Analysis Report reflect the current Analysis Result.",
        );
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
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(egui::pos2(rect.min.x + 12.0, rect.max.y - 12.0))
        .show(ui.ctx(), |ui| {
            let tokens = theme::tokens(ui.ctx());
            let bar_width = 180.0;
            egui::Frame::new()
                .fill(tokens.colors.elevated)
                .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
                .inner_margin(egui::Margin::symmetric(8, 6))
                .corner_radius(egui::CornerRadius::same(
                    tokens.radii.sm.round().clamp(0.0, 255.0) as u8,
                ))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(
                        RichText::new(format!("Legend: {} [{}]", field.label(), field.unit()))
                            .small()
                            .strong(),
                    );
                    let (bar, _) =
                        ui.allocate_exact_size(egui::vec2(bar_width, 10.0), egui::Sense::hover());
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
                    ui.allocate_ui_with_layout(
                        egui::vec2(bar_width, 0.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Min: {} {}",
                                    format_result_value(range[0]),
                                    field.unit()
                                ))
                                .small(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Max: {} {}",
                                            format_result_value(range[1]),
                                            field.unit()
                                        ))
                                        .small(),
                                    );
                                },
                            );
                        },
                    );
                    if let Some(scale) = scale {
                        ui.label(
                            RichText::new(format!(
                                "Deformation scale: {}",
                                format_result_value(scale)
                            ))
                            .small(),
                        );
                    }
                    if let Some((min_node, max_node)) = extrema {
                        ui.horizontal(|ui| {
                            if components::selectable_label(
                                ui,
                                probe_node == Some(min_node),
                                &format!("Min node: {min_node} (0-based)"),
                            )
                            .clicked()
                            {
                                clicked_node = Some(min_node);
                            }
                            if components::selectable_label(
                                ui,
                                probe_node == Some(max_node),
                                &format!("Max node: {max_node} (0-based)"),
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
        if response.has_focus() {
            ui.painter_at(rect).circle_stroke(
                endpoint,
                13.0,
                components::focus_ring_stroke(&tokens),
            );
        }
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
                            if components::selectable_label(ui, active, preset.label())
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
        TreeSelection::Solve => "Solve Status".to_string(),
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
        if let Some(path) = app.pick_open_case_path() {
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
            let fit = ui.button("Fit View").on_hover_text("Fit view (F)");
            components::paint_focus_ring(ui, &fit);
            if fit.clicked() {
                fit_clicked = true;
            }
            ui.label(format!("Selection: {}", selection_summary(app)));
        });
        ui.label("Drag: orbit · Right/Middle drag: pan · Scroll: zoom · F / Fit View: fit");

        if let Some(pick) = app.target_pick() {
            let target_label = match pick.target {
                TargetPickTarget::Dirichlet(index) => format!("Dirichlet #{index}"),
                TargetPickTarget::SurfaceTraction(index) => {
                    format!("Surface Traction #{index}")
                }
            };
            let mut cancel = false;
            components::banner_with(ui, components::Tone::Info, |ui| {
                let tokens = theme::tokens(ui.ctx());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "[拾取中] 视口目标拾取（{target_label}）：请在视口点击 dim {} 兼容边界 Physical Group；不兼容边界不可选。",
                            pick.dimension
                        ))
                        .strong()
                        .color(tokens.colors.text),
                    );
                    if components::secondary_button(ui, "取消拾取 (Esc)").clicked() {
                        cancel = true;
                    }
                });
            });
            if cancel {
                app.cancel_target_pick();
            }
        }

        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Canvas, true, "3D Viewport canvas")
        });
        components::paint_focus_ring(ui, &response);
        let viewport_size = [rect.width() as f64, rect.height() as f64];
        let fit_requested = fit_clicked || app.take_fit_view_request();
        {
            let viewport = app.viewport_mut();
            if fit_requested || viewport.take_fit_request() {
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
        if app.is_picking_target() {
            if response.hovered()
                && !response.dragged()
                && let Some(pointer) = response.hover_pos()
            {
                let local = [
                    (pointer.x - rect.min.x) as f64,
                    (pointer.y - rect.min.y) as f64,
                ];
                app.hover_target_pick(local, viewport_size);
            } else if !response.hovered() {
                app.clear_target_pick_hover();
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
    let modal = egui::Modal::new(egui::Id::unique("generate_mesh")).show(ui.ctx(), |ui| {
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
    if modal.should_close() {
        close = true;
    }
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
    let modal = egui::Modal::new(egui::Id::unique("mesh_overwrite")).show(ui.ctx(), |ui| {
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
    if modal.should_close() {
        decision = Some(false);
    }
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
    let modal = egui::Modal::new(egui::Id::unique("unsaved_changes")).show(ui.ctx(), |ui| {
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
    if modal.should_close() {
        decision = Some(DirtyDecision::Cancel);
    }
    if let Some(decision) = decision {
        app.resolve_dirty_prompt(decision);
        ui.ctx().request_repaint();
    }
}

fn pick_import_mesh_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Gmsh Mesh", &["msh"])
        .pick_file()
}
