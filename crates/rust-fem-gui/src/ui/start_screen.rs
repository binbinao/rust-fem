//! No-project Start Screen, bundled example modals and the guided
//! Start from CAD/Mesh modal.

use std::path::PathBuf;

use egui::{Align, FontFamily, FontId, Layout, RichText};

use crate::app::{AppState, ExampleConflictDecision, GmshPrerequisiteStatus, StartInputKind};
use crate::theme;
use crate::ui::components::{self, Tone};
use crate::ui::strings;

pub fn show(app: &mut AppState, ui: &mut egui::Ui) {
    let tokens = theme::tokens(ui.ctx());
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let full_width = ui.available_width();
            let content_width = (full_width - 32.0).clamp(320.0, 1040.0);
            let gutter = ((full_width - content_width) * 0.5).max(16.0);
            ui.add_space(tokens.spacing.xl);
            ui.horizontal(|ui| {
                ui.add_space(gutter);
                ui.vertical(|ui| {
                    ui.set_width(content_width);
                    start_screen_header(ui, &tokens);
                    ui.add_space(tokens.spacing.lg);
                    if ui.available_width() >= 620.0 {
                        let gap = tokens.spacing.lg;
                        let column_width = ((ui.available_width() - gap) * 0.5).max(280.0);
                        let left_width = column_width;
                        let right_width = column_width;
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(left_width, 0.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_width(left_width);
                                    actions_panel(app, ui, &tokens);
                                },
                            );
                            ui.add_space(gap);
                            ui.allocate_ui_with_layout(
                                egui::vec2(right_width, 0.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_width(right_width);
                                    recent_cases_section(app, ui, &tokens);
                                    ui.add_space(tokens.spacing.md);
                                    gmsh_section(app, ui, &tokens);
                                },
                            );
                        });
                    } else {
                        actions_panel(app, ui, &tokens);
                        ui.add_space(tokens.spacing.md);
                        recent_cases_section(app, ui, &tokens);
                        ui.add_space(tokens.spacing.md);
                        gmsh_section(app, ui, &tokens);
                    }
                    ui.add_space(tokens.spacing.xl);
                    ui.label(
                        RichText::new(strings::start_screen_footer(env!("CARGO_PKG_VERSION")))
                            .small()
                            .color(tokens.colors.muted),
                    );
                });
            });
        });
}

fn start_screen_header(ui: &mut egui::Ui, tokens: &theme::DesignTokens) {
    ui.horizontal(|ui| {
        let (mark_rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(mark_rect, egui::CornerRadius::same(9), tokens.colors.accent);
        ui.painter().text(
            mark_rect.center(),
            egui::Align2::CENTER_CENTER,
            "F",
            FontId::new(18.0, FontFamily::Proportional),
            tokens.colors.on_accent,
        );
        ui.vertical(|ui| {
            ui.label(
                RichText::new(strings::APP_BRAND)
                    .size(tokens.typography.small)
                    .strong()
                    .color(tokens.colors.accent),
            );
            ui.label(
                RichText::new(strings::START_SCREEN_TITLE)
                    .font(FontId::new(
                        tokens.typography.page_heading + 4.0,
                        FontFamily::Proportional,
                    ))
                    .strong()
                    .color(tokens.colors.text),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            components::badge(ui, &format!("v{}", env!("CARGO_PKG_VERSION")), Tone::Info);
        });
    });
    ui.add_space(tokens.spacing.xs);
    ui.label(RichText::new(strings::START_SCREEN_SUBTITLE).color(tokens.colors.text_secondary));
}

fn actions_panel(app: &mut AppState, ui: &mut egui::Ui, tokens: &theme::DesignTokens) {
    let mut new_case = false;
    let mut open_case = false;
    egui::Frame::new()
        .fill(tokens.colors.panel)
        .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
        .corner_radius(tokens.radii.lg)
        .inner_margin(tokens.spacing.lg)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(strings::START_ACTIONS_SECTION)
                    .size(tokens.typography.small)
                    .strong()
                    .color(tokens.colors.muted),
            );
            ui.add_space(tokens.spacing.sm);
            if action_row(
                ui,
                strings::NEW_ANALYSIS_CASE,
                strings::NEW_ANALYSIS_CASE_HINT,
                "⌘N",
                true,
                tokens,
            ) {
                new_case = true;
            }
            ui.add_space(tokens.spacing.sm);
            if action_row(
                ui,
                strings::OPEN_ANALYSIS_CASE,
                strings::OPEN_ANALYSIS_CASE_HINT,
                "⌘O",
                false,
                tokens,
            ) {
                open_case = true;
            }
            ui.add_space(tokens.spacing.sm);
            if action_row(
                ui,
                strings::OPEN_EXAMPLE,
                strings::OPEN_EXAMPLE_HINT,
                "示例",
                false,
                tokens,
            ) {
                app.open_example_picker();
            }
            ui.add_space(tokens.spacing.sm);
            if action_row(
                ui,
                strings::START_FROM_CAD_MESH,
                strings::START_FROM_CAD_MESH_HINT,
                "向导",
                false,
                tokens,
            ) {
                app.open_start_cad_mesh_dialog();
            }
        });
    if new_case && let Some(path) = app.pick_new_case_path() {
        app.request_new_case(path);
    }
    if open_case && let Some(path) = app.pick_open_case_path() {
        app.request_open_case(path);
    }
}

fn action_row(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    shortcut: &str,
    primary: bool,
    tokens: &theme::DesignTokens,
) -> bool {
    let total_width = ui.available_width();
    let row_height = 56.0;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(total_width, row_height), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    components::paint_focus_ring(ui, &response);

    let hovered = response.hovered();
    let (fill, stroke, title_color, hint_color, pill_fill, pill_text) = if primary {
        (
            tokens.colors.accent,
            egui::Stroke::new(tokens.border_width, tokens.colors.accent),
            tokens.colors.on_accent,
            tokens.colors.accent_soft,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 42),
            tokens.colors.on_accent,
        )
    } else if hovered {
        (
            tokens.colors.accent_soft,
            egui::Stroke::new(tokens.border_width, tokens.colors.accent),
            tokens.colors.text,
            tokens.colors.text_secondary,
            tokens.colors.panel,
            tokens.colors.accent,
        )
    } else {
        (
            tokens.colors.card,
            egui::Stroke::new(tokens.border_width, tokens.colors.border),
            tokens.colors.text,
            tokens.colors.text_secondary,
            tokens.colors.surface,
            tokens.colors.muted,
        )
    };

    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(10),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );

    let pad_x = 14.0;
    let pill_w = 46.0;
    let pill_h = 22.0;
    let pill_rect = egui::Rect::from_min_size(
        egui::pos2(
            rect.right() - pad_x - pill_w,
            rect.center().y - pill_h * 0.5,
        ),
        egui::vec2(pill_w, pill_h),
    );
    painter.rect_filled(pill_rect, egui::CornerRadius::same(6), pill_fill);
    painter.text(
        pill_rect.center(),
        egui::Align2::CENTER_CENTER,
        shortcut,
        FontId::new(11.0, FontFamily::Monospace),
        pill_text,
    );

    let text_left = rect.left() + pad_x;
    painter.text(
        egui::pos2(text_left, rect.top() + 18.0),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::new(tokens.typography.section_heading, FontFamily::Proportional),
        title_color,
    );
    painter.text(
        egui::pos2(text_left, rect.bottom() - 16.0),
        egui::Align2::LEFT_CENTER,
        hint,
        FontId::new(tokens.typography.small, FontFamily::Proportional),
        hint_color,
    );

    response.clicked()
}

fn recent_cases_section(app: &mut AppState, ui: &mut egui::Ui, tokens: &theme::DesignTokens) {
    egui::Frame::new()
        .fill(tokens.colors.panel)
        .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
        .corner_radius(tokens.radii.lg)
        .inner_margin(tokens.spacing.lg)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                components::section_heading(ui, strings::RECENT_SECTION);
                let has_recent = !app.recent_cases().is_empty();
                let clear = ui
                    .add_enabled_ui(has_recent, |ui| {
                        components::ghost_button(ui, strings::CLEAR_RECENT)
                    })
                    .inner
                    .on_disabled_hover_text(strings::CLEAR_RECENT_DISABLED_HINT);
                if clear.clicked() {
                    app.clear_recent_cases();
                }
            });
            ui.add_space(tokens.spacing.xs);
            if app.recent_cases().is_empty() {
                ui.label(RichText::new(strings::NO_RECENT_CASES).color(tokens.colors.muted));
                return;
            }
            let paths: Vec<PathBuf> = app.recent_cases().to_vec();
            for (index, path) in paths.iter().enumerate() {
                let label = path.to_string_lossy().into_owned();
                let short = recent_display_label(path);
                let response = ui
                    .add_sized(
                        egui::vec2(ui.available_width(), 34.0),
                        egui::Button::new(
                            RichText::new(&short)
                                .size(tokens.typography.body)
                                .color(tokens.colors.text),
                        )
                        .fill(tokens.colors.card)
                        .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
                        .corner_radius(egui::CornerRadius::same(
                            tokens.radii.md.round().clamp(0.0, 255.0) as u8,
                        )),
                    )
                    .on_hover_text(strings::open_recent_tooltip(&path.display().to_string()));
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, label.as_str())
                });
                components::paint_focus_ring(ui, &response);
                if response.clicked() {
                    app.open_recent_case_at(index);
                }
                ui.add_space(tokens.spacing.xs);
            }
        });
}

fn recent_display_label(path: &std::path::Path) -> String {
    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parent = path
        .parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if parent.is_empty() {
        file
    } else if file.is_empty() {
        format!("…/{parent}")
    } else {
        format!("{parent}/{file}")
    }
}

fn gmsh_section(app: &AppState, ui: &mut egui::Ui, tokens: &theme::DesignTokens) {
    egui::Frame::new()
        .fill(tokens.colors.panel)
        .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
        .corner_radius(tokens.radii.lg)
        .inner_margin(tokens.spacing.lg)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (tone, pill_label) = match app.gmsh_status() {
                GmshPrerequisiteStatus::Available(_) => (Tone::Success, "已就绪"),
                GmshPrerequisiteStatus::Missing => (Tone::Warning, "未检测到"),
            };
            ui.horizontal(|ui| {
                components::section_heading(ui, strings::GMSH_SECTION);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    components::badge(ui, pill_label, tone);
                });
            });
            ui.add_space(tokens.spacing.xs);
            components::banner(ui, tone, "", &app.gmsh_status().label());
            ui.add_space(tokens.spacing.xs);
            ui.label(
                RichText::new(strings::GMSH_NON_BLOCKING_NOTE)
                    .small()
                    .color(tokens.colors.muted),
            );
        });
}

/// All Start Screen modals rendered from `ui::show`.
pub fn modals(app: &mut AppState, ui: &mut egui::Ui) {
    example_picker_modal(app, ui);
    example_conflict_modal(app, ui);
    start_cad_mesh_modal(app, ui);
}

fn example_picker_modal(app: &mut AppState, ui: &mut egui::Ui) {
    if !app.example_picker_open() {
        return;
    }
    let mut chosen = None;
    let mut close = false;
    let examples = app.bundled_examples();
    let availability: Vec<bool> = examples
        .iter()
        .map(|example| app.bundled_example_dir(example.name).is_some())
        .collect();
    let modal = egui::Modal::new(egui::Id::unique("open_example_picker")).show(ui.ctx(), |ui| {
        ui.set_min_width(460.0);
        ui.heading(strings::OPEN_EXAMPLE);
        ui.label(strings::OPEN_EXAMPLE_HINT_TEXT);
        ui.add_space(8.0);
        for (example, available) in examples.iter().zip(availability) {
            ui.horizontal(|ui| {
                let response = ui
                    .add_enabled_ui(available, |ui| {
                        components::secondary_button(ui, example.name)
                    })
                    .inner
                    .on_disabled_hover_text(strings::EXAMPLE_RESOURCE_MISSING_HINT);
                if response.clicked() {
                    chosen = Some(example.name);
                }
                ui.label(RichText::new(example.description).small().weak());
            });
        }
        ui.add_space(8.0);
        if components::secondary_button(ui, strings::CANCEL).clicked() {
            close = true;
        }
    });
    if modal.should_close() {
        close = true;
    }
    if close {
        app.close_example_picker();
    }
    if let Some(name) = chosen {
        app.request_open_example(name);
        ui.ctx().request_repaint();
    }
}

fn example_conflict_modal(app: &mut AppState, ui: &mut egui::Ui) {
    let Some(conflict) = app.example_conflict().cloned() else {
        return;
    };
    let mut decision = None;
    let modal = egui::Modal::new(egui::Id::unique("example_conflict")).show(ui.ctx(), |ui| {
        ui.set_min_width(460.0);
        ui.heading(strings::EXAMPLE_CONFLICT_TITLE);
        ui.label(strings::example_conflict_description(&conflict.name));
        ui.label(conflict.destination.display().to_string());
        ui.label(strings::EXAMPLE_CONFLICT_ACTION_HINT);
        ui.horizontal(|ui| {
            if components::secondary_button(ui, strings::OPEN_EXISTING).clicked() {
                decision = Some(ExampleConflictDecision::OpenExisting);
            }
            if components::secondary_button(ui, strings::COPY_FRESH).clicked() {
                decision = Some(ExampleConflictDecision::CopyFresh);
            }
            if components::secondary_button(ui, strings::CANCEL).clicked() {
                decision = Some(ExampleConflictDecision::Cancel);
            }
        });
    });
    if modal.should_close() {
        decision = Some(ExampleConflictDecision::Cancel);
    }
    if let Some(decision) = decision {
        app.resolve_example_conflict(decision);
        ui.ctx().request_repaint();
    }
}

fn start_cad_mesh_modal(app: &mut AppState, ui: &mut egui::Ui) {
    if !app.start_cad_mesh_dialog_open() {
        return;
    }
    let mut choose_case = false;
    let mut choose_input = false;
    let mut start = false;
    let mut cancel = false;
    let input_kind = app.start_cad_mesh_input_kind();
    let modal = egui::Modal::new(egui::Id::unique("start_cad_mesh")).show(ui.ctx(), |ui| {
        ui.set_min_width(560.0);
        ui.heading(strings::START_FROM_CAD_MESH);
        ui.label(strings::START_CAD_MESH_STEP_CASE);
        let mut case_text = app.start_cad_mesh_case_path_text().to_string();
        let changed = components::labeled_text_field(
            ui,
            strings::START_CAD_MESH_PATH_LABEL,
            None,
            None,
            &mut case_text,
            strings::START_CAD_MESH_PATH_HINT,
        )
        .changed();
        if changed {
            app.set_start_cad_mesh_case_path_text(case_text);
        }
        if components::secondary_button(ui, strings::START_CAD_MESH_BROWSE_CASE).clicked() {
            choose_case = true;
        }

        ui.add_space(8.0);
        ui.label(strings::START_CAD_MESH_STEP_INPUT);
        let mut input_text = app.start_cad_mesh_input_path_text().to_string();
        let changed = components::labeled_text_field(
            ui,
            strings::START_CAD_MESH_INPUT_LABEL,
            None,
            None,
            &mut input_text,
            strings::START_CAD_MESH_INPUT_HINT,
        )
        .changed();
        if changed {
            app.set_start_cad_mesh_input_path_text(input_text);
        }
        if components::secondary_button(ui, strings::START_CAD_MESH_BROWSE_INPUT).clicked() {
            choose_input = true;
        }
        match input_kind {
            Some(StartInputKind::Cad) => {
                ui.label(strings::START_CAD_MESH_FORMAT_CAD);
            }
            Some(StartInputKind::Mesh) => {
                ui.label(strings::START_CAD_MESH_FORMAT_MESH);
            }
            None => {
                ui.label(strings::START_CAD_MESH_FORMAT_AUTO);
            }
        }

        ui.add_space(8.0);
        if input_kind == Some(StartInputKind::Mesh) {
            ui.label(strings::START_CAD_MESH_MESH_SKIP_SIZE);
        } else {
            ui.label(strings::START_CAD_MESH_STEP_SIZE);
            let mut size_text = app.start_cad_mesh_size_text().to_string();
            let changed = components::labeled_text_field(
                ui,
                strings::START_CAD_MESH_SIZE_LABEL,
                None,
                None,
                &mut size_text,
                strings::START_CAD_MESH_SIZE_HINT,
            )
            .changed();
            if changed {
                app.set_start_cad_mesh_size_text(size_text);
            }
        }

        if let Some(error) = app.start_cad_mesh_error() {
            components::error_text(ui, error);
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if components::primary_button(ui, strings::START).clicked() {
                start = true;
            }
            if components::secondary_button(ui, strings::START_CAD_MESH_CANCEL).clicked() {
                cancel = true;
            }
        });
    });
    if modal.should_close() {
        cancel = true;
    }

    if cancel {
        app.close_start_cad_mesh_dialog();
    } else if start {
        app.confirm_start_cad_mesh();
        ui.ctx().request_repaint();
    }
    if choose_case && let Some(path) = pick_start_case_path() {
        app.set_start_cad_mesh_case_path_text(path.to_string_lossy());
    }
    if choose_input && let Some(path) = pick_start_input_path() {
        app.set_start_cad_mesh_input_path_text(path.to_string_lossy());
    }
}

fn pick_start_case_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(strings::FILTER_ANALYSIS_CASE, &["json"])
        .set_file_name("case.json")
        .save_file()
}

fn pick_start_input_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(
            strings::FILTER_CAD_MESH_INPUT,
            &["stp", "step", "brep", "geo", "msh"],
        )
        .pick_file()
}
