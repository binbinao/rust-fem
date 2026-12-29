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
    let tokens = theme::tokens(ui.ctx());
    egui::Panel::top("menu_bar")
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(tokens.colors.panel)
                .inner_margin(egui::Margin::same(0)),
        )
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 42.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.inactive.bg_fill = Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
                            ui.visuals_mut().widgets.hovered.weak_bg_fill =
                                tokens.colors.accent_soft;
                            ui.visuals_mut().widgets.hovered.bg_fill = tokens.colors.accent_soft;
                            ui.visuals_mut().widgets.hovered.bg_stroke = egui::Stroke::NONE;
                            let (mark_rect, _) = ui
                                .allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                            ui.painter().rect_filled(
                                mark_rect,
                                egui::CornerRadius::same(6),
                                tokens.colors.accent,
                            );
                            ui.painter().text(
                                mark_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "F",
                                egui::FontId::proportional(13.0),
                                tokens.colors.on_accent,
                            );
                            ui.label(
                                RichText::new(strings::APP_BRAND)
                                    .strong()
                                    .size(tokens.typography.section_heading)
                                    .color(tokens.colors.text),
                            );
                            ui.add_space(tokens.spacing.sm);

                            ui.menu_button(
                                RichText::new(strings::MENU_FILE)
                                    .color(tokens.colors.text_secondary),
                                |ui| {
                                    let editing_hint = strings::HINT_WAIT_SOLVE;
                                    if ui
                                        .add_enabled(
                                            !app.is_solving(),
                                            Button::new(strings::NEW_ANALYSIS_CASE),
                                        )
                                        .on_disabled_hover_text(editing_hint)
                                        .clicked()
                                    {
                                        ui.close();
                                        if let Some(path) = app.pick_new_case_path() {
                                            app.request_new_case(path);
                                        }
                                    }
                                    if ui
                                        .add_enabled(
                                            !app.is_solving(),
                                            Button::new(strings::OPEN_ANALYSIS_CASE_MENU),
                                        )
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
                                        .add_enabled(
                                            app_can_start_mesh_job(app),
                                            Button::new(strings::IMPORT_MESH_MENU),
                                        )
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
                                        .add_enabled(
                                            app_can_start_mesh_job(app),
                                            Button::new(strings::GENERATE_MESH_MENU),
                                        )
                                        .on_disabled_hover_text(generate_hint)
                                        .clicked()
                                    {
                                        ui.close();
                                        app.open_generate_dialog();
                                    }
                                    ui.separator();
                                    let save_hint = if app.is_solving() {
                                        strings::HINT_WAIT_SOLVE
                                    } else {
                                        strings::HINT_SAVE_REQUIRES
                                    };
                                    if ui
                                        .add_enabled(
                                            app.can_save(),
                                            Button::new(strings::SAVE_MENU),
                                        )
                                        .on_disabled_hover_text(save_hint)
                                        .clicked()
                                    {
                                        ui.close();
                                        let _ = app.save();
                                    }
                                    if ui
                                        .add_enabled(
                                            !app.is_solving(),
                                            Button::new(strings::SAVE_AS_MENU),
                                        )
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
                                        .add_enabled(
                                            !app.is_solving(),
                                            Button::new(strings::QUIT_MENU),
                                        )
                                        .on_disabled_hover_text(editing_hint)
                                        .clicked()
                                    {
                                        ui.close();
                                        app.request_close();
                                    }
                                },
                            );
                            ui.menu_button(
                                RichText::new(strings::MENU_ANALYSIS)
                                    .color(tokens.colors.text_secondary),
                                |ui| {
                                    let hint = app
                                        .workflow_blocker()
                                        .unwrap_or(strings::HINT_VALIDATE_MODEL);
                                    if ui
                                        .add_enabled(
                                            app.can_check_model(),
                                            Button::new(strings::CHECK_MODEL),
                                        )
                                        .on_disabled_hover_text(hint)
                                        .clicked()
                                    {
                                        ui.close();
                                        app.check_model();
                                    }
                                    let solve_hint = app
                                        .workflow_blocker()
                                        .unwrap_or(strings::HINT_VALIDATE_AND_SOLVE);
                                    if ui
                                        .add_enabled(app.can_solve(), Button::new(strings::SOLVE))
                                        .on_disabled_hover_text(solve_hint)
                                        .clicked()
                                    {
                                        ui.close();
                                        app.solve();
                                    }
                                },
                            );
                            ui.menu_button(
                                RichText::new(strings::MENU_HELP)
                                    .color(tokens.colors.text_secondary),
                                |ui| {
                                    ui.label(strings::ABOUT_APP);
                                },
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                theme_toggle(app, ui);
                                app_bar_save(app, ui);
                                if let Some(project) = app.project() {
                                    let (text, tone) = if project.is_dirty() {
                                        (strings::UNSAVED, components::Tone::Warning)
                                    } else {
                                        (strings::SAVED, components::Tone::Success)
                                    };
                                    components::badge(ui, text, tone);
                                    let name = project
                                        .case_path()
                                        .file_name()
                                        .map(|name| name.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| "case.json".to_string());
                                    ui.label(
                                        RichText::new(strings::app_identity(&name))
                                            .size(tokens.typography.small)
                                            .color(tokens.colors.text_secondary),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(strings::NO_ANALYSIS_CASE)
                                            .size(tokens.typography.small)
                                            .color(tokens.colors.muted),
                                    );
                                }
                            });
                        },
                    );
                });
        });
}

fn app_bar(app: &mut AppState, ui: &mut egui::Ui) {
    let tokens = theme::tokens(ui.ctx());
    egui::Panel::top("app_bar")
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(tokens.colors.panel)
                .inner_margin(egui::Margin::same(0)),
        )
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 44.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            workflow_stepper(app, ui);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                app_bar_progress(app, ui);
                                workflow_status_summary(app, ui);
                            });
                        },
                    );
                });
        });
}

fn workflow_status_summary(app: &AppState, ui: &mut egui::Ui) {
    if app.project().is_none() {
        return;
    }
    let tokens = theme::tokens(ui.ctx());
    for step in WorkflowStep::ALL.into_iter().rev() {
        let status = app.stepper_status(step);
        if status == StepStatus::Pending {
            continue;
        }
        let status_color = match status {
            StepStatus::Complete => tokens.colors.success,
            StepStatus::Running | StepStatus::Active => tokens.colors.accent,
            StepStatus::Blocked => tokens.colors.error,
            StepStatus::Stale | StepStatus::Ready => tokens.colors.warning,
            StepStatus::Pending => tokens.colors.muted,
        };
        let status_text = status.label();
        let visible = format!("{}: {}", step.label(), status_text);
        let response = ui.label(
            RichText::new(visible)
                .size(tokens.typography.small - 1.0)
                .color(tokens.colors.text_secondary),
        );
        let accessible = strings::workflow_status_accessible(step.label(), status_text);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, accessible.as_str())
        });
        let (dot, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.5, status_color);
        ui.add_space(tokens.spacing.xs);
    }
}

fn workflow_stepper(app: &mut AppState, ui: &mut egui::Ui) {
    let tokens = theme::tokens(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for step in WorkflowStep::ALL {
            let current = app.workflow_step() == step;
            let status = app.stepper_status(step);
            let blocker = app.step_blocker(step);
            let label = step.label();
            let accessible = strings::workflow_step_accessible(label);
            let text_color = if current {
                tokens.colors.accent
            } else {
                tokens.colors.text_secondary
            };
            let fill = if current {
                tokens.colors.accent_soft
            } else {
                Color32::TRANSPARENT
            };
            let mut text = RichText::new(label).color(text_color);
            if current {
                text = text.strong();
            }
            let response = ui
                .add(
                    Button::new(text)
                        .fill(fill)
                        .stroke(egui::Stroke::NONE)
                        .min_size(egui::vec2(0.0, 32.0))
                        .corner_radius(egui::CornerRadius::same(
                            tokens.radii.sm.round().clamp(0.0, 255.0) as u8,
                        )),
                )
                .on_hover_text(strings::workflow_step_tooltip(
                    label,
                    status.label(),
                    blocker.as_ref().map(|blocker| blocker.message.as_str()),
                ));
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, current, accessible.as_str())
            });
            components::paint_focus_ring(ui, &response);
            if response.clicked() {
                app.select_workflow_step(step);
            }
        }
    });
}

fn app_bar_save(app: &mut AppState, ui: &mut egui::Ui) {
    let hint = if app.is_solving() {
        strings::HINT_WAIT_SOLVE
    } else {
        strings::HINT_SAVE_REQUIRES
    };
    let enabled = app.can_save();
    let response = ui
        .add_enabled_ui(enabled, |ui| components::primary_button(ui, strings::SAVE))
        .inner
        .on_disabled_hover_text(hint);
    if response.clicked() {
        let _ = app.save();
    }
}

fn theme_toggle(app: &mut AppState, ui: &mut egui::Ui) {
    let label = strings::theme_button_label(app.theme_preference().label());
    let response =
        components::secondary_button(ui, &label).on_hover_text(strings::THEME_TOGGLE_HOVER);
    if response.clicked() {
        app.cycle_theme();
    }
}

fn app_bar_progress(app: &mut AppState, ui: &mut egui::Ui) {
    let on_mesh_step = app.workflow_step() == WorkflowStep::Mesh;
    if app.is_solving() {
        ui.spinner();
        ui.label(strings::solve_progress(app.solve_stage()));
    }
    if app.is_loading_mesh() {
        ui.spinner();
        ui.label(strings::mesh_progress(app.open_mesh_stage()));
        if !on_mesh_step {
            let cancel_enabled = !app.is_cancelling_mesh_load();
            let response = ui
                .add_enabled(cancel_enabled, Button::new(strings::CANCEL_LOAD))
                .on_disabled_hover_text(strings::CANCELLING_MESH_LOAD);
            if response.clicked() {
                app.cancel_mesh_load();
            }
        }
    }
    let task_info = app.mesh_task_state().map(|task| {
        let (cancelling, cancel_label) = match task.kind() {
            crate::app::MeshJobKind::Import => {
                (strings::CANCELLING_MESH_IMPORT, strings::CANCEL_IMPORT)
            }
            crate::app::MeshJobKind::Generate => (
                strings::CANCELLING_MESH_GENERATION,
                strings::CANCEL_GENERATE,
            ),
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
            crate::app::MeshJobKind::Import => strings::OPERATION_IMPORT,
            crate::app::MeshJobKind::Generate => strings::OPERATION_GENERATE,
        };
        ui.label(strings::mesh_job_progress_label(operation, &stage));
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
        .frame(
            egui::Frame::new()
                .fill(tokens.colors.card)
                .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
                .inner_margin(egui::Margin::same(0)),
        )
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 40.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            components::section_heading(
                                ui,
                                &strings::workflow_step_heading(step.label()),
                            );
                            ui.add_space(tokens.spacing.xs);
                            match step {
                                WorkflowStep::Mesh => mesh_step_actions(app, ui),
                                WorkflowStep::Setup => setup_step_actions(app, ui),
                                WorkflowStep::Solve => solve_step_actions(app, ui),
                                WorkflowStep::Results => {
                                    ui.label(
                                        RichText::new(strings::RESULTS_STEP_HINT)
                                            .small()
                                            .color(tokens.colors.text_secondary),
                                    );
                                }
                            }
                        },
                    );
                });
        });
}

fn mesh_step_actions(app: &mut AppState, ui: &mut egui::Ui) {
    let can_start = app_can_start_mesh_job(app);
    let generate_hint = generate_mesh_disabled_hint(app);
    let import_hint = import_mesh_disabled_hint(app);
    let generate = ui
        .add_enabled_ui(can_start, |ui| {
            components::primary_button(ui, strings::GENERATE_MESH)
        })
        .inner
        .on_disabled_hover_text(generate_hint);
    if generate.clicked() {
        app.open_generate_dialog();
    }
    let import = ui
        .add_enabled_ui(can_start, |ui| {
            components::secondary_button(ui, strings::IMPORT_MESH)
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
            strings::CANCELLING_MESH_LOAD
        } else {
            strings::LOADING_MESH
        });
        if let Some(stage) = app.open_mesh_stage() {
            let stage = stage.to_string();
            ui.label(stage);
        }
        let cancel_enabled = !app.is_cancelling_mesh_load();
        let cancel = ui
            .add_enabled(cancel_enabled, Button::new(strings::CANCEL_LOAD))
            .on_disabled_hover_text(strings::CANCELLING_MESH_LOAD);
        if cancel.clicked() {
            app.cancel_mesh_load();
        }
    }
    let task_info = app.mesh_task_state().map(|task| {
        let (running, cancelling, cancel_label) = match task.kind() {
            crate::app::MeshJobKind::Import => (
                strings::IMPORTING_MESH,
                strings::CANCELLING_MESH_IMPORT,
                strings::CANCEL_IMPORT,
            ),
            crate::app::MeshJobKind::Generate => (
                strings::GENERATING_MESH,
                strings::CANCELLING_MESH_GENERATION,
                strings::CANCEL_GENERATE,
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
        .unwrap_or(strings::HINT_VALIDATE_MODEL);
    let check = ui
        .add_enabled_ui(app.can_check_model(), |ui| {
            components::primary_button(ui, strings::CHECK_MODEL)
        })
        .inner
        .on_disabled_hover_text(hint);
    if check.clicked() {
        app.check_model();
    }
}

fn solve_step_actions(app: &mut AppState, ui: &mut egui::Ui) {
    let blocker = app.workflow_blocker();
    let solve_hint = blocker.unwrap_or(strings::HINT_VALIDATE_AND_SOLVE);
    let check_hint = blocker.unwrap_or(strings::HINT_VALIDATE_MODEL);
    let solve = ui
        .add_enabled_ui(app.can_solve(), |ui| {
            components::primary_button(ui, strings::SOLVE)
        })
        .inner
        .on_disabled_hover_text(solve_hint);
    if solve.clicked() {
        app.solve();
    }
    let check = ui
        .add_enabled_ui(app.can_check_model(), |ui| {
            components::secondary_button(ui, strings::CHECK_MODEL)
        })
        .inner
        .on_disabled_hover_text(check_hint);
    if check.clicked() {
        app.check_model();
    }
    if app.is_solving() {
        ui.spinner();
        ui.label(strings::SOLVING);
        if let Some(stage) = app.solve_stage() {
            let stage = stage.to_string();
            ui.label(stage);
        }
    }
}

fn left_outline(app: &mut AppState, ui: &mut egui::Ui) {
    let tokens = theme::tokens(ui.ctx());
    if app.outline_collapsed() {
        egui::Panel::left("model_outline_rail")
            .resizable(false)
            .exact_size(32.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                let response =
                    components::ghost_button(ui, "›").on_hover_text(strings::EXPAND_MODEL_OUTLINE);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        strings::EXPAND_MODEL_OUTLINE,
                    )
                });
                if response.clicked() {
                    app.set_outline_collapsed(false);
                }
            });
        return;
    }
    egui::Panel::left("model_outline")
        .resizable(true)
        .default_size(300.0)
        .min_size(240.0)
        .max_size(420.0)
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    let mesh_summary =
                        app.project()
                            .and_then(|project| project.mesh())
                            .map(|mesh| {
                                let domain = app
                                    .mesh_metrics()
                                    .map(|metrics| metrics.domain_element_count)
                                    .unwrap_or(0);
                                (mesh.nodes.len(), domain)
                            });
                    ui.horizontal(|ui| {
                        components::section_heading(ui, strings::MODEL_OUTLINE);
                        if let Some((nodes, domain)) = mesh_summary {
                            ui.label(
                                RichText::new(strings::outline_nodes(nodes))
                                    .size(10.5)
                                    .color(tokens.colors.muted),
                            );
                            ui.label(
                                RichText::new(strings::outline_domain_elements(domain))
                                    .size(10.5)
                                    .color(tokens.colors.muted),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let response = components::ghost_button(ui, "‹")
                                .on_hover_text(strings::COLLAPSE_MODEL_OUTLINE);
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    strings::COLLAPSE_MODEL_OUTLINE,
                                )
                            });
                            if response.clicked() {
                                app.set_outline_collapsed(true);
                            }
                        });
                    });
                    ui.add_space(2.0);
                    if app.project().is_none() {
                        ui.label(
                            RichText::new(strings::NO_ANALYSIS_CASE_OPEN)
                                .small()
                                .color(tokens.colors.muted),
                        );
                        return;
                    }
                    let reveal_selection = app.outline_scroll_to_selection_pending();
                    let reveal_stage = step_for_selection(app.selection());
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.spacing_mut().button_padding = egui::vec2(8.0, 2.0);
                            ui.spacing_mut().interact_size.y = 22.0;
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
    let tokens = theme::tokens(ui.ctx());
    let header = CollapsingHeader::new(
        RichText::new(title)
            .strong()
            .color(tokens.colors.text_secondary),
    )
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
    let accessible = strings::outline_stage_accessible(title);
    response.header_response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, true, accessible.as_str())
    });
    response
}

fn physical_dimension_title(dimension: usize) -> String {
    strings::physical_dimension_title(dimension)
}

fn mesh_outline_section(app: &mut AppState, ui: &mut egui::Ui, reveal_selection: bool) {
    if app.project().is_none() {
        ui.label(strings::NO_ANALYSIS_CASE_OPEN);
        return;
    }
    tree_row(app, ui, TreeSelection::Mesh, strings::MESH);
    validation_marker(app, ui, TreeSelection::Mesh);
    let has_mesh = app.project().and_then(|project| project.mesh()).is_some();
    if has_mesh {
        let rows = app.group_descriptors().to_vec();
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
            strings::PHYSICAL_GROUPS,
            true,
            reveal_dimension.map(|_| true),
            |ui| {
                let mut filter = app.physical_group_filter().to_string();
                let tokens = theme::tokens(ui.ctx());
                let label = ui.label(
                    RichText::new(strings::FILTER_PHYSICAL_GROUPS)
                        .small()
                        .color(tokens.colors.text_secondary),
                );
                let response = ui
                    .add(
                        TextEdit::singleline(&mut filter)
                            .hint_text(strings::FILTER_PHYSICAL_GROUPS_HINT)
                            .desired_width(f32::INFINITY),
                    )
                    .labelled_by(label.id);
                if response.changed() {
                    app.set_physical_group_filter(filter.clone());
                }
                if rows.is_empty() {
                    ui.label(strings::NO_PHYSICAL_GROUPS);
                    return;
                }
                let visible: Vec<&geometry_descriptor::GroupDescriptor> = rows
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
                    ui.label(strings::NO_MATCHING_PHYSICAL_GROUPS);
                    return;
                }
                let mut dimensions: Vec<usize> = visible.iter().map(|row| row.dimension).collect();
                dimensions.sort_unstable();
                dimensions.dedup();
                for dimension in dimensions {
                    let title = physical_dimension_title(dimension);
                    let groups: Vec<&geometry_descriptor::GroupDescriptor> = visible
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
                                    let label =
                                        strings::physical_group_unavailable(&row.display_label);
                                    ui.add_enabled_ui(false, |ui| {
                                        components::selectable_label(ui, false, &label)
                                    })
                                    .inner
                                    .on_disabled_hover_text(strings::pick_dimension_hint(
                                        pick_dimension.unwrap_or(0),
                                    ));
                                    validation_marker(app, ui, selection);
                                } else {
                                    let visual = truncate_tree_label(&row.detail_label, 38);
                                    tree_row_with_accessible(
                                        app,
                                        ui,
                                        selection,
                                        &visual,
                                        &row.display_label,
                                    );
                                    validation_marker(app, ui, selection);
                                }
                            }
                        },
                    );
                }
            },
        );
    } else if app.is_loading_mesh() {
        ui.label(strings::MESH_LOADING_SHORT);
        if let Some(stage) = app.open_mesh_stage() {
            ui.label(stage);
        }
    } else {
        ui.label(strings::NO_MESH_LOADED);
    }
}

fn setup_outline_section(app: &mut AppState, ui: &mut egui::Ui) {
    if app.project().is_none() {
        ui.label(strings::NO_ANALYSIS_CASE_OPEN);
        return;
    }
    let tokens = theme::tokens(ui.ctx());
    tree_row(app, ui, TreeSelection::Material, strings::MATERIAL);
    validation_marker(app, ui, TreeSelection::Material);
    if !app.material_editor.defined() {
        ui.colored_label(tokens.colors.warning, strings::MATERIAL_UNDEFINED);
    } else if !app.material_errors().is_empty() {
        ui.colored_label(tokens.colors.error, strings::MATERIAL_INVALID);
    }

    let mesh_ready = app.mesh_dim().is_some() && !app.is_solving();
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(strings::BOUNDARY_CONDITIONS)
                .small()
                .strong()
                .color(tokens.colors.text_secondary),
        );
        let add = ui
            .add_enabled_ui(mesh_ready, |ui| {
                components::ghost_button(ui, strings::ADD_DIRICHLET)
            })
            .inner
            .on_disabled_hover_text(strings::HINT_LOAD_MESH_BEFORE_BC);
        if add.clicked() {
            app.add_dirichlet();
        }
    });
    let dirichlet_count = app
        .project()
        .map(|project| project.config().dirichlet.len())
        .unwrap_or(0);
    if dirichlet_count == 0 {
        ui.label(RichText::new(strings::NO_BOUNDARY_CONDITIONS).weak());
    }
    for index in 0..dirichlet_count {
        let summary = app.dirichlet_summary(index);
        tree_row(app, ui, TreeSelection::Dirichlet(index), &summary);
        validation_marker(app, ui, TreeSelection::Dirichlet(index));
    }

    ui.add_space(2.0);
    ui.label(
        RichText::new(strings::LOADS)
            .small()
            .strong()
            .color(tokens.colors.text_secondary),
    );
    ui.horizontal_wrapped(|ui| {
        let add_traction = ui
            .add_enabled_ui(mesh_ready, |ui| {
                components::ghost_button(ui, strings::ADD_SURFACE_TRACTION)
            })
            .inner
            .on_disabled_hover_text(strings::HINT_LOAD_MESH_BEFORE_LOADS);
        if add_traction.clicked() {
            app.add_surface_traction();
        }
        let add_nodal = ui
            .add_enabled_ui(mesh_ready, |ui| {
                components::ghost_button(ui, strings::ADD_NODAL_FORCE)
            })
            .inner
            .on_disabled_hover_text(strings::HINT_LOAD_MESH_BEFORE_LOADS);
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

    ui.add_space(2.0);
    tree_row(app, ui, TreeSelection::BodyForce, strings::BODY_FORCE);
    validation_marker(app, ui, TreeSelection::BodyForce);
}

fn solve_outline_section(app: &mut AppState, ui: &mut egui::Ui) {
    tree_row(app, ui, TreeSelection::Solve, strings::VALIDATION_SUMMARY);
    if app.project().is_none() {
        ui.label(strings::NO_ANALYSIS_CASE);
        return;
    }
    if app.is_loading_mesh() {
        ui.label(strings::MESH_LOADING_SHORT);
        if let Some(stage) = app.open_mesh_stage() {
            ui.label(stage);
        }
        return;
    }
    if app.is_solving() {
        ui.label(strings::SOLVING);
        if let Some(stage) = app.solve_stage() {
            ui.label(stage);
        }
        return;
    }
    if !app.material_editor.defined() {
        ui.label(strings::MATERIAL_UNDEFINED_BLOCKED);
    } else if !app.material_errors().is_empty() {
        ui.label(strings::MATERIAL_INVALID_BLOCKED);
    } else if let Some(issues) = app.validation_report() {
        if issues.is_empty() {
            ui.label(strings::CHECK_PASSED);
        } else {
            ui.label(strings::validation_issues_outline(issues.len()));
        }
    } else {
        ui.label(strings::READY_FOR_ANALYSIS);
    }
}

fn results_outline_section(app: &mut AppState, ui: &mut egui::Ui) {
    tree_row(app, ui, TreeSelection::Results, strings::RESULTS);
    let Some(project) = app.project() else {
        ui.label(strings::NO_ANALYSIS_CASE);
        ui.label(strings::NO_ANALYSIS_RESULT);
        return;
    };
    if app.is_solving() {
        ui.label(strings::SOLVING);
        if let Some(stage) = app.solve_stage() {
            ui.label(stage);
        }
    } else if project.analysis_result().is_some() {
        ui.label(strings::ANALYSIS_RESULT_READY);
    } else if project.result_stale() {
        ui.label(strings::NO_ANALYSIS_RESULT);
        ui.label(strings::RESULT_STALE_HINT);
    } else {
        ui.label(strings::NO_ANALYSIS_RESULT);
        ui.label(strings::RESULT_RUN_HINT);
    }
}

fn truncate_tree_label(label: &str, max_chars: usize) -> String {
    if label.chars().count() <= max_chars {
        return label.to_string();
    }
    let mut short: String = label.chars().take(max_chars.saturating_sub(1)).collect();
    short.push('…');
    short
}

fn tree_row(app: &mut AppState, ui: &mut egui::Ui, selection: TreeSelection, label: &str) {
    tree_row_with_accessible(app, ui, selection, label, label);
}

fn tree_row_with_accessible(
    app: &mut AppState,
    ui: &mut egui::Ui,
    selection: TreeSelection,
    visual_label: &str,
    accessible_label: &str,
) {
    let tokens = theme::tokens(ui.ctx());
    let selected = app.selection == selection;
    let text_color = if selected {
        tokens.colors.accent
    } else {
        tokens.colors.text_secondary
    };
    let response = ui.add_sized(
        egui::vec2(ui.available_width(), 21.0),
        Button::new(RichText::new(visual_label).color(text_color))
            .fill(if selected {
                tokens.colors.accent_soft
            } else {
                Color32::TRANSPARENT
            })
            .stroke(egui::Stroke::NONE)
            .corner_radius(egui::CornerRadius::same(
                tokens.radii.sm.round().clamp(0.0, 255.0) as u8,
            )),
    );
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, accessible_label)
    });
    components::paint_focus_ring(ui, &response);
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
        components::error_text(ui, &strings::validation_issue_badge(count));
    }
}

fn inspector_heading(ui: &mut egui::Ui, text: &str) {
    let tokens = theme::tokens(ui.ctx());
    let response = ui.label(
        RichText::new(text)
            .size(tokens.typography.page_heading - 1.0)
            .strong()
            .color(tokens.colors.text),
    );
    let accessible = strings::inspector_heading_accessible(text);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, accessible.as_str()));
}

fn inspector_title(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let tokens = theme::tokens(ui.ctx());
    ui.label(
        RichText::new(text)
            .size(tokens.typography.section_heading + 2.0)
            .strong()
            .color(tokens.colors.text),
    )
}

fn inspector_section(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let response = components::section_heading(ui, text);
    let accessible = strings::inspector_section_accessible(text);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, accessible.as_str()));
    response
}

fn right_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    let tokens = theme::tokens(ui.ctx());
    if app.inspector_collapsed() {
        egui::Panel::right("inspector_rail")
            .resizable(false)
            .exact_size(32.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                let response =
                    components::ghost_button(ui, "‹").on_hover_text(strings::EXPAND_INSPECTOR);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, strings::EXPAND_INSPECTOR)
                });
                if response.clicked() {
                    app.set_inspector_collapsed(false);
                }
            });
        return;
    }
    egui::Panel::right("inspector")
        .resizable(true)
        .default_size(320.0)
        .min_size(260.0)
        .max_size(460.0)
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(strings::INSPECTOR)
                                .size(tokens.typography.section_heading)
                                .strong()
                                .color(tokens.colors.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let response = components::ghost_button(ui, "›")
                                .on_hover_text(strings::COLLAPSE_INSPECTOR);
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    strings::COLLAPSE_INSPECTOR,
                                )
                            });
                            if response.clicked() {
                                app.set_inspector_collapsed(true);
                            }
                        });
                    });
                    ui.add_space(tokens.spacing.xs);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if app.project.is_none() {
                                egui::Frame::new()
                                    .fill(tokens.colors.card)
                                    .corner_radius(tokens.radii.lg)
                                    .inner_margin(tokens.spacing.md)
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(strings::OPEN_CASE_TO_BEGIN)
                                                .color(tokens.colors.text_secondary),
                                        );
                                    });
                                return;
                            }
                            ui.add_enabled_ui(!app.is_solving(), |ui| match app.selection {
                                TreeSelection::Mesh => mesh_inspector(app, ui),
                                TreeSelection::Material => material_inspector(app, ui),
                                TreeSelection::Dirichlet(index) => {
                                    dirichlet_inspector(app, ui, index)
                                }
                                TreeSelection::SurfaceTraction(index) => {
                                    surface_traction_inspector(app, ui, index)
                                }
                                TreeSelection::NodalForce(index) => {
                                    nodal_force_inspector(app, ui, index)
                                }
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
        });
}

fn mesh_inspector(app: &AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, strings::MESH);
    let Some(project) = app.project() else {
        return;
    };
    inspector_section(ui, strings::SUMMARY_SECTION);
    ui.label(strings::case_path_label(
        &project.case_path().display().to_string(),
    ));
    let Some(mesh) = project.mesh() else {
        ui.label(strings::NO_MESH_LOADED);
        return;
    };
    ui.label(strings::mesh_path_label(
        &project.config().mesh_path.display().to_string(),
    ));
    ui.label(strings::mesh_dimension_d_label(mesh.dim));
    ui.label(strings::nodes_label(mesh.nodes.len()));
    let metrics = app.mesh_metrics();
    ui.label(strings::domain_elements_label(
        metrics
            .map(|metrics| metrics.domain_element_count)
            .unwrap_or(0),
    ));
    ui.label(strings::cells_label(mesh.cells.len()));
    if let Some(metrics) = metrics {
        ui.label(strings::bounding_box_diagonal_label(metrics.bbox_diagonal));
        ui.label(strings::max_element_size_label(metrics.max_element_size));
        ui.label(RichText::new(strings::SI_UNITS_NOTE).small().weak());
    }
    inspector_section(ui, strings::PHYSICAL_GROUPS);
    ui.label(strings::physical_groups_count_label(
        mesh.physical_groups.len(),
    ));
    for info in app.group_descriptors() {
        ui.label(strings::physical_group_detail_line(
            info.dimension,
            info.tag,
            &info.detail_label,
        ));
    }
}

fn physical_group_inspector(app: &AppState, ui: &mut egui::Ui, index: usize) {
    ui.label(RichText::new(strings::PHYSICAL_GROUP).heading());
    let Some(mesh) = app.project().and_then(|project| project.mesh()) else {
        ui.label(strings::PHYSICAL_GROUP_UNAVAILABLE);
        return;
    };
    let Some(group) = mesh.physical_groups.get(index) else {
        ui.label(strings::PHYSICAL_GROUP_UNAVAILABLE);
        return;
    };
    let descriptor =
        geometry_descriptor::descriptor_or_compute(mesh, app.group_descriptors(), index)
            .map(|info| info.descriptor)
            .unwrap_or_default();
    ui.label(strings::physical_group_name_label(&group_display_name(
        group,
    )));
    ui.label(strings::geometry_descriptor_label(&descriptor));
    ui.label(strings::dimension_label(group.dimension));
    ui.label(format!("{}: {}", strings::TAG_LABEL, group.tag));
}

fn group_display_name(group: &PhysicalGroup) -> String {
    group
        .name
        .clone()
        .unwrap_or_else(|| strings::group_tag_name(group.tag))
}

fn node_inspector(app: &AppState, ui: &mut egui::Ui, index: usize) {
    ui.label(RichText::new(strings::NODE_HEADING).heading());
    let Some(node) = app
        .project()
        .and_then(|project| project.mesh())
        .and_then(|mesh| mesh.nodes.get(index))
    else {
        ui.label(strings::NODE_UNAVAILABLE);
        return;
    };
    ui.label(strings::node_index_label(index));
    ui.label(strings::COORDINATES_GLOBAL);
    ui.label(format!("X: {:.6}", node[0]));
    ui.label(format!("Y: {:.6}", node[1]));
    ui.label(format!("Z: {:.6}", node[2]));
}

fn material_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, strings::MATERIAL);
    let mesh_dim = app.mesh_dim();
    match mesh_dim {
        Some(dim) => {
            ui.label(strings::mesh_dimension_label(dim));
        }
        None => {
            ui.label(strings::MESH_DIMENSION_NOT_LOADED);
        }
    }
    if !app.material_editor.defined() {
        ui.label(strings::MATERIAL_UNDEFINED_HELP);
    }

    let errors: MaterialErrors = app.material_errors();
    let mut changed = false;

    inspector_section(ui, strings::MATERIAL_PROPERTIES_SECTION);
    {
        let editor = &mut app.material_editor;
        let mut edited = false;
        edited |= components::labeled_text_field(
            ui,
            strings::YOUNGS_MODULUS_LABEL,
            Some("Pa"),
            errors.youngs_modulus.as_deref(),
            &mut editor.youngs_modulus_text,
            strings::YOUNGS_MODULUS_HINT,
        )
        .changed();
        edited |= components::labeled_text_field(
            ui,
            strings::POISSON_RATIO_LABEL,
            None,
            errors.poisson_ratio.as_deref(),
            &mut editor.poisson_ratio_text,
            strings::POISSON_RATIO_HINT,
        )
        .changed();
        if edited {
            editor.defined = true;
            changed = true;
        }
    }

    inspector_section(ui, strings::ELASTICITY_SECTION);
    let allowed = mesh_dim.map(allowed_material_kinds).unwrap_or(&[]);
    if allowed.is_empty() {
        ui.label(strings::ELASTICITY_LOAD_MESH_FIRST);
        if let Some(error) = &errors.kind {
            components::error_text(ui, error);
        }
    } else {
        let editor = &mut app.material_editor;
        let before = editor.kind;
        components::labeled_field(
            ui,
            strings::ELASTICITY_KIND_LABEL,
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
    inspector_heading(ui, strings::BODY_FORCE);
    let Some(mesh_dim) = app.mesh_dim() else {
        ui.label(strings::BODY_FORCE_LOAD_MESH_FIRST);
        return;
    };
    let Some(force) = app.body_force() else {
        return;
    };
    inspector_section(ui, strings::BODY_FORCE);
    ui.label(strings::BODY_FORCE_HELP);
    if mesh_dim == 2 {
        ui.label(strings::MESH_2D_OUT_OF_PLANE_HIDDEN);
    }
    let mut changed = false;
    for (component, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if mesh_dim == 2 && component == 2 {
            continue;
        }
        let mut value = force[component];
        let label = strings::body_force_component_label(axis);
        let edited = components::labeled_field(
            ui,
            &label,
            Some(strings::BODY_FORCE_UNIT),
            None,
            |ui, label_id| {
                ui.add(DragValue::new(&mut value).speed(1.0))
                    .labelled_by(label_id)
                    .changed()
            },
        );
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
        return strings::SELECT_PHYSICAL_GROUP.into();
    };
    choices
        .iter()
        .find(|choice| {
            choice.key == reference
                || choice.name.as_deref() == Some(reference)
                || reference.trim().parse::<i32>().ok() == Some(choice.tag)
        })
        .map(|choice| choice.label.clone())
        .unwrap_or_else(|| strings::missing_reference(reference))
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
                components::secondary_button(ui, strings::PICK_FROM_VIEWPORT)
            })
            .inner;
        let response = match compatible_dimension {
            Some(dimension) => response.on_hover_text(strings::pick_hover_hint(dimension)),
            None => response.on_disabled_hover_text(strings::PICK_DISABLED_HINT),
        };
        if response.clicked() {
            app.start_target_pick();
        }
        if active {
            let tokens = theme::tokens(ui.ctx());
            ui.label(
                RichText::new(strings::PICK_ACTIVE_HINT)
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
            strings::CONFIRM_DELETE_TITLE,
            &strings::confirm_delete_message(object_name),
        );
        ui.horizontal(|ui| {
            if components::danger_button(ui, strings::CONFIRM_DELETE).clicked() {
                app.confirm_delete();
            }
            if components::secondary_button(ui, strings::CANCEL).clicked() {
                app.cancel_delete();
            }
        });
    } else if components::danger_button(ui, delete_label).clicked() {
        app.request_delete(selection);
    }
}

fn dirichlet_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    inspector_title(ui, strings::BC_DIRICHLET_TITLE);
    let Some(spec) = app
        .project()
        .and_then(|project| project.config().dirichlet.get(index))
        .cloned()
    else {
        ui.label(strings::BC_UNAVAILABLE);
        return;
    };
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let use_node = app.dirichlet_use_node(index);

    inspector_section(ui, strings::SECTION_TARGET);
    let mut mode = use_node;
    ui.horizontal(|ui| {
        ui.label(strings::TARGET_LABEL);
        ui.radio_value(&mut mode, false, strings::TARGET_PHYSICAL_GROUP);
        ui.radio_value(&mut mode, true, strings::TARGET_NODE);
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
            strings::GROUP_LABEL,
            None,
            errors.reference.as_deref(),
            |ui, label_id| {
                ComboBox::from_id_salt(("dirichlet_group", index))
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        if components::selectable_label(
                            ui,
                            spec.group.is_none(),
                            strings::SELECT_ELLIPSIS,
                        )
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
                                strings::physical_group_unavailable(&choice.label)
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
            strings::NODE_0BASED_LABEL,
            None,
            errors.node.as_deref(),
            &mut node_text,
            strings::NODE_HINT,
        );
        if response.changed() {
            app.set_dirichlet_node_text(index, node_text);
            ui.ctx().request_repaint();
        }
    }

    inspector_section(ui, strings::SECTION_COMPONENTS);
    ui.horizontal(|ui| {
        for component in 0..mesh_dim {
            let mut checked = spec.components.contains(&component);
            if ui.checkbox(&mut checked, axis_title(component)).changed() {
                app.set_dirichlet_component(index, component, checked);
            }
        }
    });
    form_error(ui, &errors.components);

    inspector_section(ui, strings::SECTION_VALUE);
    let mut value_text = app.dirichlet_value_text(index);
    let response = components::labeled_text_field(
        ui,
        strings::VALUE_LABEL,
        Some(strings::VALUE_UNIT_M),
        errors.value.as_deref(),
        &mut value_text,
        strings::HINT_ZERO,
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
        strings::BOUNDARY_CONDITIONS,
        strings::DELETE_BOUNDARY_CONDITION,
    );
}

fn surface_traction_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    inspector_title(ui, strings::SURFACE_TRACTION_TITLE);
    let Some(spec) = app
        .project()
        .and_then(|project| project.config().surface_tractions.get(index))
        .cloned()
    else {
        ui.label(strings::SURFACE_TRACTION_UNAVAILABLE);
        return;
    };
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let choices = app.surface_traction_group_choices();
    let errors = app.surface_traction_errors(index);
    let pick_dimension = app.target_pick_dimension();

    inspector_section(ui, strings::SECTION_TARGET);
    let selected = if spec.group.is_empty() {
        strings::SELECT_PHYSICAL_GROUP.into()
    } else {
        selected_group_label(&choices, Some(spec.group.as_str()))
    };
    components::labeled_field(
        ui,
        strings::GROUP_LABEL,
        None,
        errors.group.as_deref(),
        |ui, label_id| {
            ComboBox::from_id_salt(("surface_traction_group", index))
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    if components::selectable_label(
                        ui,
                        spec.group.is_empty(),
                        strings::SELECT_ELLIPSIS,
                    )
                    .clicked()
                    {
                        app.set_surface_traction_group(index, None);
                    }
                    for choice in &choices {
                        let compatible =
                            pick_dimension.is_none_or(|required| choice.dimension == required);
                        let label = if compatible {
                            choice.label.clone()
                        } else {
                            strings::physical_group_unavailable(&choice.label)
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

    inspector_section(ui, strings::SECTION_TRACTION);
    ui.label(strings::TRACTION_HELP);
    for (component, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if mesh_dim == 2 && component == 2 {
            continue;
        }
        let mut text = app.surface_traction_component_text(index, component);
        let label = strings::traction_component_label(axis);
        let response = components::labeled_text_field(
            ui,
            &label,
            Some(strings::TRACTION_UNIT),
            errors.components[component].as_deref(),
            &mut text,
            strings::HINT_ZERO,
        );
        if response.changed() {
            app.set_surface_traction_component_text(index, component, text);
            ui.ctx().request_repaint();
        }
    }
    if mesh_dim == 2 {
        ui.label(strings::MESH_2D_OUT_OF_PLANE_HIDDEN);
    }
    form_error(ui, &errors.vector);
    for error in &errors.other {
        components::error_text(ui, error);
    }

    delete_controls(
        app,
        ui,
        TreeSelection::SurfaceTraction(index),
        strings::SURFACE_TRACTION_TITLE,
        strings::DELETE_SURFACE_TRACTION,
    );
}

fn nodal_force_inspector(app: &mut AppState, ui: &mut egui::Ui, index: usize) {
    inspector_title(ui, strings::NODAL_FORCE_TITLE);
    let Some(_spec) = app
        .project()
        .and_then(|project| project.config().nodal_forces.get(index))
    else {
        ui.label(strings::NODAL_FORCE_UNAVAILABLE);
        return;
    };
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let errors = app.nodal_force_errors(index);

    inspector_section(ui, strings::SECTION_TARGET);
    let mut node_text = app.nodal_force_node_text(index);
    let response = components::labeled_text_field(
        ui,
        strings::NODE_0BASED_LABEL,
        None,
        errors.node.as_deref(),
        &mut node_text,
        strings::NODE_HINT,
    );
    if response.changed() {
        app.set_nodal_force_node_text(index, node_text);
        ui.ctx().request_repaint();
    }

    inspector_section(ui, strings::SECTION_FORCE);
    ui.label(strings::NODAL_FORCE_HELP);
    for (component, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if mesh_dim == 2 && component == 2 {
            continue;
        }
        let mut text = app.nodal_force_component_text(index, component);
        let label = strings::force_component_label(axis);
        let response = components::labeled_text_field(
            ui,
            &label,
            Some(strings::FORCE_UNIT),
            errors.components[component].as_deref(),
            &mut text,
            strings::HINT_ZERO,
        );
        if response.changed() {
            app.set_nodal_force_component_text(index, component, text);
            ui.ctx().request_repaint();
        }
    }
    if mesh_dim == 2 {
        ui.label(strings::MESH_2D_OUT_OF_PLANE_HIDDEN);
    }
    form_error(ui, &errors.vector);
    for error in &errors.other {
        components::error_text(ui, error);
    }

    delete_controls(
        app,
        ui,
        TreeSelection::NodalForce(index),
        strings::NODAL_FORCE_TITLE,
        strings::DELETE_NODAL_FORCE,
    );
}

fn solve_inspector(app: &AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, strings::SOLVE_STATUS_HEADING);
    let Some(_project) = app.project() else {
        ui.label(strings::NO_ANALYSIS_CASE);
        return;
    };
    inspector_section(ui, strings::CHECK_MODEL);
    if app.is_solving() {
        ui.label(strings::SOLVING);
        if let Some(stage) = app.solve_stage() {
            ui.label(stage);
        }
    } else if let Some(issues) = app.validation_report() {
        if issues.is_empty() {
            ui.label(strings::CHECK_MODEL_PASSED);
        } else {
            ui.label(strings::check_model_issues(issues.len()));
        }
    } else {
        ui.label(strings::CHECK_MODEL_NOT_RUN);
    }
    inspector_section(ui, strings::WORKFLOW_STEPS_SECTION);
    for step in WorkflowStep::ALL {
        ui.label(strings::workflow_step_status_line(
            step.label(),
            app.step_status(step).label(),
        ));
    }
}

fn results_inspector(app: &mut AppState, ui: &mut egui::Ui) {
    inspector_heading(ui, strings::RESULTS);
    let Some(_project) = app.project() else {
        ui.label(strings::NO_ANALYSIS_CASE);
        return;
    };
    let has_result = app.has_displayable_result();
    let solving = app.is_solving();
    let stale = app.project().is_some_and(|project| project.result_stale());
    let mesh_dim = app.mesh_dim().unwrap_or(2);
    let display = app.result_display().clone();
    results_status_banner(app, ui, has_result, solving, stale);

    components::collapsible_section(
        ui,
        "results_section_display",
        strings::RESULTS_SECTION_DISPLAY,
        true,
        |ui| {
            ui.add_enabled_ui(has_result && !solving, |ui| {
                components::labeled_field(
                    ui,
                    strings::RESULT_FIELD_LABEL,
                    None,
                    None,
                    |ui, label_id| {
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
                    },
                );

                components::labeled_field(
                    ui,
                    strings::DEFORMATION_LABEL,
                    None,
                    None,
                    |ui, _label_id| {
                        ui.horizontal(|ui| {
                            let mut deformed = display.deformed;
                            if ui
                                .radio_value(&mut deformed, true, strings::DEFORMED)
                                .changed()
                            {
                                app.set_result_deformed(true);
                            }
                            if ui
                                .radio_value(&mut deformed, false, strings::UNDEFORMED)
                                .changed()
                            {
                                app.set_result_deformed(false);
                            }
                        });
                    },
                );

                components::labeled_field(
                    ui,
                    strings::SCALE_MODE_LABEL,
                    None,
                    None,
                    |ui, label_id| {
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
                    },
                );
                if display.scale_mode == ScaleMode::Custom {
                    let mut text = app.result_display().custom_scale_text.clone();
                    let error = app.custom_scale_error();
                    let response = components::labeled_text_field(
                        ui,
                        strings::CUSTOM_SCALE_LABEL,
                        None,
                        error.as_deref(),
                        &mut text,
                        strings::CUSTOM_SCALE_HINT,
                    );
                    if response.changed() {
                        app.set_custom_scale_text(text);
                        ui.ctx().request_repaint();
                    }
                }
                match app.effective_deformation_scale() {
                    Some(scale) => {
                        let value = format_result_value(scale);
                        ui.label(strings::effective_scale_label(Some(&value)));
                    }
                    None => {
                        ui.label(strings::effective_scale_label(None));
                    }
                }

                components::labeled_field(
                    ui,
                    strings::COLOR_RANGE_LABEL,
                    None,
                    None,
                    |ui, label_id| {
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
                    },
                );
                if display.range_mode == RangeMode::Manual {
                    let mut min_text = app.result_display().manual_min_text.clone();
                    let response = components::labeled_text_field(
                        ui,
                        strings::MANUAL_MIN_LABEL,
                        None,
                        None,
                        &mut min_text,
                        strings::MANUAL_MIN_HINT,
                    );
                    if response.changed() {
                        app.set_manual_range_min_text(min_text);
                        ui.ctx().request_repaint();
                    }
                    let mut max_text = app.result_display().manual_max_text.clone();
                    let response = components::labeled_text_field(
                        ui,
                        strings::MANUAL_MAX_LABEL,
                        None,
                        None,
                        &mut max_text,
                        strings::MANUAL_MAX_HINT,
                    );
                    if response.changed() {
                        app.set_manual_range_max_text(max_text);
                        ui.ctx().request_repaint();
                    }
                    if components::secondary_button(ui, strings::RESET_AUTO).clicked() {
                        app.reset_result_range_auto();
                    }
                    if let Some(error) = app.result_range_error() {
                        components::error_text(ui, &error);
                    }
                }
                if let Some(range) = app.active_color_range() {
                    let min = format_result_value(range[0]);
                    let max = format_result_value(range[1]);
                    ui.label(strings::color_range_value(&min, &max));
                }
            });
        },
    );

    components::collapsible_section(
        ui,
        "results_section_probe",
        strings::RESULTS_SECTION_PROBE,
        true,
        |ui| {
            if let Some(probe) = app.result_probe_info() {
                ui.label(RichText::new(strings::NODE_PROBE).strong());
                ui.label(strings::probe_node_label(probe.node));
                let mut rows = Vec::with_capacity(7);
                if mesh_dim == 2 {
                    rows.push((
                        strings::PROBE_COORDINATES.to_string(),
                        format!(
                            "X = {}, Y = {}",
                            format_result_value(probe.coordinates[0]),
                            format_result_value(probe.coordinates[1])
                        ),
                    ));
                    rows.push((
                        strings::PROBE_DISPLACEMENT.to_string(),
                        format!(
                            "X = {}, Y = {}",
                            format_result_value(probe.displacement[0]),
                            format_result_value(probe.displacement[1])
                        ),
                    ));
                } else {
                    rows.push((
                        strings::PROBE_COORDINATES.to_string(),
                        format!(
                            "X = {}, Y = {}, Z = {}",
                            format_result_value(probe.coordinates[0]),
                            format_result_value(probe.coordinates[1]),
                            format_result_value(probe.coordinates[2])
                        ),
                    ));
                    rows.push((
                        strings::PROBE_DISPLACEMENT.to_string(),
                        format!(
                            "X = {}, Y = {}, Z = {}",
                            format_result_value(probe.displacement[0]),
                            format_result_value(probe.displacement[1]),
                            format_result_value(probe.displacement[2])
                        ),
                    ));
                }
                rows.push((
                    strings::PROBE_DISPLACEMENT_MAGNITUDE.to_string(),
                    format!("{} m", format_result_value(probe.displacement_magnitude)),
                ));
                rows.push((
                    strings::PROBE_NODAL_VON_MISES.to_string(),
                    format!("{} Pa", format_result_value(probe.nodal_von_mises)),
                ));
                if mesh_dim == 2 {
                    rows.push((
                        strings::PROBE_REACTION.to_string(),
                        format!(
                            "X = {}, Y = {}",
                            format_result_value(probe.reaction[0]),
                            format_result_value(probe.reaction[1])
                        ),
                    ));
                } else {
                    rows.push((
                        strings::PROBE_REACTION.to_string(),
                        format!(
                            "X = {}, Y = {}, Z = {}",
                            format_result_value(probe.reaction[0]),
                            format_result_value(probe.reaction[1]),
                            format_result_value(probe.reaction[2])
                        ),
                    ));
                }
                rows.push((
                    strings::probe_current_field_key(probe.current_field.label()),
                    format!(
                        "{} {}",
                        format_result_value(probe.current_value),
                        probe.current_field.unit()
                    ),
                ));
                components::key_value_rows(ui, "results_probe_rows", &rows);
            } else {
                ui.label(strings::PROBE_HINT);
            }
        },
    );

    components::collapsible_section(
        ui,
        "results_section_report",
        strings::RESULTS_SECTION_REPORT,
        true,
        |ui| {
            if let Some(result) = app.project().and_then(|project| project.analysis_result()) {
                let report = &result.report;
                let rows = vec![
                    (
                        strings::REPORT_NODES.to_string(),
                        report.n_nodes.to_string(),
                    ),
                    (
                        strings::REPORT_DOMAIN_ELEMENTS.to_string(),
                        report.n_elements.to_string(),
                    ),
                    (
                        strings::REPORT_TOTAL_DOFS.to_string(),
                        report.n_total_dof.to_string(),
                    ),
                    (
                        strings::REPORT_FREE_DOFS.to_string(),
                        report.n_free_dof.to_string(),
                    ),
                    (
                        strings::REPORT_RELATIVE_RESIDUAL.to_string(),
                        format_result_value(report.relative_residual),
                    ),
                    (
                        strings::REPORT_EQUILIBRIUM_ERROR.to_string(),
                        format_result_value(report.equilibrium_rel_error),
                    ),
                    (
                        strings::REPORT_MAX_DISPLACEMENT.to_string(),
                        format!("{} m", format_result_value(report.max_displacement_norm)),
                    ),
                    (
                        strings::REPORT_REACTION_SUM.to_string(),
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
                ui.label(strings::REPORT_SOLVING_HINT);
            } else {
                ui.label(strings::REPORT_NO_RESULT);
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
        let message = app
            .solve_stage()
            .unwrap_or(strings::RESULTS_BANNER_SOLVING_FALLBACK);
        components::banner(
            ui,
            components::Tone::Info,
            strings::RESULTS_BANNER_SOLVING_TITLE,
            message,
        );
    } else if !has_result {
        if stale {
            components::banner(
                ui,
                components::Tone::Warning,
                strings::RESULTS_BANNER_NO_RESULT_TITLE,
                strings::RESULT_STALE_HINT,
            );
        } else {
            components::banner(
                ui,
                components::Tone::Info,
                strings::RESULTS_BANNER_NO_RESULT_TITLE,
                strings::RESULT_RUN_HINT,
            );
        }
    } else {
        components::banner(
            ui,
            components::Tone::Success,
            strings::RESULTS_BANNER_READY_TITLE,
            strings::RESULTS_BANNER_READY_MESSAGE,
        );
    }
}

fn dark_chip_button(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    let tokens = theme::tokens(ui.ctx());
    let (fill, text_color, stroke) = if selected {
        (
            tokens.colors.accent,
            tokens.colors.on_accent,
            egui::Stroke::new(1.0, tokens.colors.accent),
        )
    } else {
        (
            VIEWPORT_SURFACE,
            VIEWPORT_TEXT,
            egui::Stroke::new(1.0, VIEWPORT_BORDER),
        )
    };
    let response = ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(tokens.typography.small)
                .color(text_color),
        )
        .fill(fill)
        .stroke(stroke)
        .min_size(egui::vec2(0.0, 24.0))
        .corner_radius(egui::CornerRadius::same(6)),
    );
    let enabled = ui.is_enabled();
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    components::paint_focus_ring(ui, &response);
    response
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
            let bar_width = 180.0;
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(15, 27, 44, 235))
                .stroke(egui::Stroke::new(1.0, VIEWPORT_BORDER))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .corner_radius(egui::CornerRadius::same(8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(
                        RichText::new(strings::legend_title(field.label(), field.unit()))
                            .small()
                            .strong()
                            .color(VIEWPORT_TEXT),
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
                                RichText::new(strings::legend_min(
                                    &format_result_value(range[0]),
                                    field.unit(),
                                ))
                                .small()
                                .color(VIEWPORT_MUTED),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(strings::legend_max(
                                            &format_result_value(range[1]),
                                            field.unit(),
                                        ))
                                        .small()
                                        .color(VIEWPORT_MUTED),
                                    );
                                },
                            );
                        },
                    );
                    if let Some(scale) = scale {
                        ui.label(
                            RichText::new(strings::deformation_scale_legend(&format_result_value(
                                scale,
                            )))
                            .small()
                            .color(VIEWPORT_MUTED),
                        );
                    }
                    if let Some((min_node, max_node)) = extrema {
                        ui.horizontal(|ui| {
                            if dark_chip_button(
                                ui,
                                probe_node == Some(min_node),
                                &strings::min_node_label(min_node),
                            )
                            .clicked()
                            {
                                clicked_node = Some(min_node);
                            }
                            if dark_chip_button(
                                ui,
                                probe_node == Some(max_node),
                                &strings::max_node_label(max_node),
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

const VIEWPORT_TEXT: Color32 = Color32::from_rgb(0xE6, 0xED, 0xF5);
const VIEWPORT_MUTED: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB5);
const VIEWPORT_SURFACE: Color32 = Color32::from_rgb(0x12, 0x1E, 0x33);
const VIEWPORT_BORDER: Color32 = Color32::from_rgb(0x2A, 0x3B, 0x54);

fn axis_color(axis: Axis) -> Color32 {
    match axis {
        Axis::X => Color32::from_rgb(0xF8, 0x71, 0x71),
        Axis::Y => Color32::from_rgb(0x34, 0xD3, 0x99),
        Axis::Z => Color32::from_rgb(0x60, 0xA5, 0xFA),
    }
}

fn axis_view_accessible_name(axis: Axis) -> String {
    strings::axis_view_accessible(axis.label())
}

fn preset_hover_text(preset: ViewPreset) -> &'static str {
    match preset {
        ViewPreset::Front => strings::PRESET_FRONT_HOVER,
        ViewPreset::Top => strings::PRESET_TOP_HOVER,
        ViewPreset::Right => strings::PRESET_RIGHT_HOVER,
        ViewPreset::Iso => strings::PRESET_ISO_HOVER,
        ViewPreset::Xy => strings::PRESET_XY_HOVER,
    }
}

/// Paint the XYZ (or XY in 2D) orientation gizmo and return the preset hinted
/// by a clicked axis, if any.
fn view_axis_gizmo(ui: &mut egui::Ui, chrome: &ViewChrome) -> Option<ViewPreset> {
    let tokens = theme::tokens(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(132.0, 104.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = (rect.width().min(rect.height()) * 0.5 - 14.0).max(10.0);
    let mut triggered = None;
    painter.circle_filled(center, 2.5, VIEWPORT_MUTED);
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
            egui::FontId::proportional(10.0),
            Color32::from_rgb(0x0A, 0x12, 0x20),
        );
        let hit_rect = egui::Rect::from_center_size(endpoint, egui::vec2(24.0, 24.0));
        let response = ui.interact(
            hit_rect,
            ui.make_persistent_id(("viewport_axis", indicator.axis.label())),
            egui::Sense::click(),
        );
        let accessible = axis_view_accessible_name(indicator.axis);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, accessible.as_str())
        });
        let hover = match ViewPreset::for_axis(chrome.dim, indicator.axis) {
            Some(preset) => strings::preset_hover(&accessible, preset.label()),
            None => accessible,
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

fn view_scale_reference(ui: &mut egui::Ui, scale: &ScaleReference, color: Color32) {
    let tokens = theme::tokens(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens.spacing.xs;
        ui.label(RichText::new(strings::SCALE_LABEL).small().color(color));
        let pixel_length = (scale.pixel_length as f32).clamp(8.0, 140.0);
        let (bar, _) = ui.allocate_exact_size(egui::vec2(pixel_length, 14.0), egui::Sense::hover());
        let painter = ui.painter();
        let y = bar.center().y;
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
        ui.label(RichText::new(&scale.label).small().color(color));
    });
}

/// White toolbar above the dark viewport with Fit, view presets and a hint.
/// Returns `true` when Fit was clicked; the caller resolves the actual rect.
fn viewport_toolbar(app: &mut AppState, ui: &mut egui::Ui) -> bool {
    let tokens = theme::tokens(ui.ctx());
    let size_hint = [
        ui.available_width().max(1.0) as f64,
        ui.available_height().max(1.0) as f64,
    ];
    let Some(chrome) = app.viewport().view_chrome(size_hint) else {
        return false;
    };
    let mut fit_clicked = false;
    let mut preset_clicked = None;
    egui::Frame::new()
        .fill(tokens.colors.panel)
        .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 40.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if components::secondary_button(ui, strings::FIT_VIEW)
                        .on_hover_text(strings::FIT_VIEW_HOVER)
                        .clicked()
                    {
                        fit_clicked = true;
                    }
                    ui.add_space(tokens.spacing.xs);
                    for preset in chrome.presets {
                        let active = chrome.active_preset == Some(*preset);
                        if components::selectable_label(ui, active, preset.label())
                            .on_hover_text(preset_hover_text(*preset))
                            .clicked()
                        {
                            preset_clicked = Some(*preset);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(strings::VIEWPORT_CONTROLS_SHORT)
                                .small()
                                .color(tokens.colors.muted),
                        );
                    });
                },
            );
        });
    if let Some(preset) = preset_clicked {
        app.viewport_mut().apply_preset(preset);
    }
    fit_clicked
}

/// Top-right orientation gizmo and bottom-right 2D scale reference inside the
/// dark viewport. All actions are pure camera state.
fn draw_view_navigation(
    app: &mut AppState,
    ui: &mut egui::Ui,
    rect: egui::Rect,
    viewport_size: [f64; 2],
) {
    let Some(chrome) = app.viewport().view_chrome(viewport_size) else {
        return;
    };
    let mut preset_clicked = None;
    egui::Area::new(egui::Id::unique("viewport_navigation_overlay"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(rect.right_top() + egui::vec2(-12.0, 12.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(15, 27, 44, 210))
                .stroke(egui::Stroke::new(1.0, VIEWPORT_BORDER))
                .inner_margin(egui::Margin::same(4))
                .corner_radius(10)
                .show(ui, |ui| {
                    if let Some(preset) = view_axis_gizmo(ui, &chrome) {
                        preset_clicked = Some(preset);
                    }
                });
        });
    if let Some(scale) = &chrome.scale {
        egui::Area::new(egui::Id::unique("viewport_scale_overlay"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(rect.right_bottom() + egui::vec2(-12.0, -12.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(15, 27, 44, 210))
                    .stroke(egui::Stroke::new(1.0, VIEWPORT_BORDER))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .corner_radius(6)
                    .show(ui, |ui| {
                        view_scale_reference(ui, scale, VIEWPORT_TEXT);
                    });
            });
    }
    if let Some(preset) = preset_clicked {
        app.viewport_mut().apply_preset(preset);
    }
}

fn selection_summary(app: &AppState) -> String {
    match app.selection() {
        TreeSelection::Node(index) => strings::node_selection_summary(index),
        TreeSelection::PhysicalGroup(index) => app
            .project()
            .and_then(|project| project.mesh())
            .and_then(|mesh| mesh.physical_groups.get(index))
            .map(|group| strings::physical_group_selection_summary(&group_display_name(group)))
            .unwrap_or_else(|| strings::PHYSICAL_GROUP.to_string()),
        TreeSelection::Mesh => strings::MESH.to_string(),
        TreeSelection::Material => strings::MATERIAL.to_string(),
        TreeSelection::Dirichlet(index) => strings::dirichlet_selection_summary(index),
        TreeSelection::SurfaceTraction(index) => strings::surface_traction_selection_summary(index),
        TreeSelection::NodalForce(index) => strings::nodal_force_selection_summary(index),
        TreeSelection::BodyForce => strings::BODY_FORCE.to_string(),
        TreeSelection::Solve => strings::SOLVE_STATUS_HEADING.to_string(),
        TreeSelection::Results => strings::RESULTS.to_string(),
    }
}

fn context_banner(app: &mut AppState, ui: &mut egui::Ui) {
    let Some(blocker) = app.context_blocker() else {
        return;
    };
    let tone = if matches!(blocker.kind, StepBlockerKind::NoProject) || blocker.kind.is_running() {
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
    let tokens = theme::tokens(ui.ctx());
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(tokens.colors.background))
        .show(ui, |ui| {
            if app.project().is_none() {
                if app.context_blocker().is_some() {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(16, 10))
                        .show(ui, |ui| {
                            context_banner(app, ui);
                        });
                }
                start_screen::show(app, ui);
                return;
            }
            if app.context_blocker().is_some() {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        context_banner(app, ui);
                    });
            }
            let Some(mesh_dim) = app.mesh_dim() else {
                let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
                paint_viewport_background(ui, rect, &tokens);
                draw_empty_viewport_overlay(ui, rect);
                return;
            };

            let fit_clicked = viewport_toolbar(app, ui);
            if let Some(pick) = app.target_pick() {
                let target_label = match pick.target {
                    TargetPickTarget::Dirichlet(index) => {
                        strings::dirichlet_selection_summary(index)
                    }
                    TargetPickTarget::SurfaceTraction(index) => {
                        strings::surface_traction_selection_summary(index)
                    }
                };
                let mut cancel = false;
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        components::banner_with(ui, components::Tone::Info, |ui| {
                            let tokens = theme::tokens(ui.ctx());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(strings::target_pick_banner(
                                        &target_label,
                                        pick.dimension,
                                    ))
                                    .strong()
                                    .color(tokens.colors.text),
                                );
                                if components::secondary_button(ui, strings::CANCEL_PICK).clicked()
                                {
                                    cancel = true;
                                }
                            });
                        });
                    });
                if cancel {
                    app.cancel_target_pick();
                }
            }

            let (rect, response) =
                ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Canvas,
                    true,
                    strings::VIEWPORT_CANVAS_ACCESSIBLE,
                )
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

            paint_viewport_background(ui, rect, &tokens);
            let highlight = app.viewport_highlight();
            app.viewport().paint(ui, rect, highlight);
            draw_viewport_status_chip(app, ui, rect, mesh_dim);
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
                        strings::node_overlay_label(index),
                        egui::FontId::monospace(12.0),
                        Color32::from_rgb(255, 190, 120),
                    );
                }
            }
        });
}

fn paint_viewport_background(ui: &egui::Ui, rect: egui::Rect, tokens: &theme::DesignTokens) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.left_top(), tokens.colors.viewport_top);
    mesh.colored_vertex(rect.right_top(), tokens.colors.viewport_top);
    mesh.colored_vertex(rect.left_bottom(), tokens.colors.viewport_bottom);
    mesh.colored_vertex(rect.right_bottom(), tokens.colors.viewport_bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    let painter = ui.painter_at(rect);
    painter.add(egui::Shape::mesh(mesh));
    let grid = Color32::from_rgba_unmultiplied(120, 150, 190, 14);
    let step = 56.0;
    let mut x = rect.left() + step;
    while x < rect.right() {
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            egui::Stroke::new(1.0, grid),
        );
        x += step;
    }
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            egui::Stroke::new(1.0, grid),
        );
        y += step;
    }
}

fn draw_empty_viewport_overlay(ui: &mut egui::Ui, rect: egui::Rect) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    egui::Area::new(egui::Id::unique("viewport_empty"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(rect.center())
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(15, 27, 44, 225))
                .stroke(egui::Stroke::new(1.0, VIEWPORT_BORDER))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(strings::VIEWPORT_3D_TITLE)
                                .strong()
                                .color(VIEWPORT_TEXT),
                        );
                        ui.label(RichText::new(strings::VIEWPORT_EMPTY_HINT).color(VIEWPORT_MUTED));
                    });
                });
        });
}

fn draw_viewport_status_chip(app: &AppState, ui: &mut egui::Ui, rect: egui::Rect, mesh_dim: usize) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let text = format!(
        "{} · {} · {}",
        strings::VIEWPORT_3D_TITLE,
        strings::mesh_dimension_badge(mesh_dim),
        strings::selection_summary_line(&selection_summary(app))
    );
    egui::Area::new(egui::Id::unique("viewport_status_chip"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_TOP)
        .fixed_pos(rect.left_top() + egui::vec2(12.0, 12.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(15, 27, 44, 225))
                .stroke(egui::Stroke::new(1.0, VIEWPORT_BORDER))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (dot, _) =
                            ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                        ui.painter().circle_filled(
                            dot.center(),
                            3.5,
                            Color32::from_rgb(0xFB, 0xBF, 0x24),
                        );
                        ui.label(
                            RichText::new(&text)
                                .size(12.0)
                                .color(Color32::from_rgb(0xD6, 0xE4, 0xF7)),
                        );
                    });
                });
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
        strings::HINT_OPEN_CASE_BEFORE_IMPORT_MESH
    } else if app.is_solving() {
        strings::HINT_WAIT_SOLVE
    } else {
        strings::HINT_WAIT_MESH_OPERATION
    }
}

fn generate_mesh_disabled_hint(app: &AppState) -> &'static str {
    if app.project().is_none() {
        strings::HINT_OPEN_CASE_BEFORE_GENERATE_MESH
    } else if app.is_solving() {
        strings::HINT_WAIT_SOLVE
    } else {
        strings::HINT_WAIT_MESH_OPERATION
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
        ui.heading(strings::GENERATE_MESH_TITLE);
        ui.label(strings::GENERATE_MESH_DESCRIPTION);
        let label = ui.label(strings::MESH_SIZE_MAX_LABEL);
        let mut text = app.generate_max_size_text().to_string();
        let response = ui
            .add(TextEdit::singleline(&mut text).hint_text(strings::MESH_SIZE_MAX_HINT))
            .labelled_by(label.id);
        if response.changed() {
            app.set_generate_max_size_text(text);
        }
        if let Some(error) = app.generate_max_size_error() {
            components::error_text(ui, &error);
        }
        ui.label(strings::MESH_SIZE_MAX_ONLY_NOTE);
        ui.label(strings::IGES_UNSUPPORTED_NOTE);
        ui.horizontal(|ui| {
            let valid = app.generate_max_size_error().is_none();
            if ui
                .add_enabled(valid, Button::new(strings::CHOOSE_GEOMETRY_AND_GENERATE))
                .on_disabled_hover_text(strings::FIX_MAX_ELEMENT_SIZE_HINT)
                .clicked()
            {
                choose_geometry = true;
            }
            if ui.button(strings::CANCEL).clicked() {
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
            strings::FILTER_GMSH_GEOMETRY,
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
        ui.heading(strings::MESH_OVERWRITE_TITLE);
        let name = prompt
            .target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| prompt.target.display().to_string());
        ui.label(strings::mesh_overwrite_exists(&name));
        ui.label(strings::mesh_overwrite_confirm(
            &prompt.target.display().to_string(),
        ));
        ui.horizontal(|ui| {
            if ui.button(strings::OVERWRITE).clicked() {
                decision = Some(true);
            }
            if ui.button(strings::CANCEL).clicked() {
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
        ui.heading(strings::UNSAVED_CHANGES_TITLE);
        let description = match &action {
            PendingAction::New { path } => strings::save_before_new(&path.display().to_string()),
            PendingAction::Open { path } => strings::save_before_open(&path.display().to_string()),
            PendingAction::Close => strings::SAVE_BEFORE_CLOSE.to_string(),
        };
        ui.label(description);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_save, Button::new(strings::SAVE))
                .clicked()
            {
                decision = Some(DirtyDecision::Save);
            }
            if ui.button(strings::DISCARD).clicked() {
                decision = Some(DirtyDecision::Discard);
            }
            if ui.button(strings::CANCEL).clicked() {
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
        .add_filter(strings::FILTER_GMSH_MESH, &["msh"])
        .pick_file()
}
