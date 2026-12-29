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
            ui.add_space(tokens.spacing.lg);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(strings::START_SCREEN_TITLE)
                        .font(FontId::new(
                            tokens.typography.page_heading,
                            FontFamily::Proportional,
                        ))
                        .strong()
                        .color(tokens.colors.text),
                );
                components::badge(ui, &format!("v{}", env!("CARGO_PKG_VERSION")), Tone::Info);
            });
            ui.label(RichText::new(strings::START_SCREEN_SUBTITLE).color(tokens.colors.muted));
            ui.add_space(tokens.spacing.md);

            let mut new_case = false;
            let mut open_case = false;
            egui::Grid::new("start_screen_actions")
                .num_columns(2)
                .spacing([tokens.spacing.md, tokens.spacing.md])
                .show(ui, |ui| {
                    action_card(ui, |ui| {
                        if components::primary_button(ui, strings::NEW_ANALYSIS_CASE).clicked() {
                            new_case = true;
                        }
                        ui.label(
                            RichText::new(strings::NEW_ANALYSIS_CASE_HINT)
                                .small()
                                .color(tokens.colors.muted),
                        );
                    });
                    action_card(ui, |ui| {
                        if components::secondary_button(ui, strings::OPEN_ANALYSIS_CASE).clicked() {
                            open_case = true;
                        }
                        ui.label(
                            RichText::new(strings::OPEN_ANALYSIS_CASE_HINT)
                                .small()
                                .color(tokens.colors.muted),
                        );
                    });
                    ui.end_row();
                    action_card(ui, |ui| {
                        if components::secondary_button(ui, strings::OPEN_EXAMPLE).clicked() {
                            app.open_example_picker();
                        }
                        ui.label(
                            RichText::new(strings::OPEN_EXAMPLE_HINT)
                                .small()
                                .color(tokens.colors.muted),
                        );
                    });
                    action_card(ui, |ui| {
                        if components::secondary_button(ui, strings::START_FROM_CAD_MESH).clicked()
                        {
                            app.open_start_cad_mesh_dialog();
                        }
                        ui.label(
                            RichText::new(strings::START_FROM_CAD_MESH_HINT)
                                .small()
                                .color(tokens.colors.muted),
                        );
                    });
                    ui.end_row();
                });

            if new_case && let Some(path) = app.pick_new_case_path() {
                app.request_new_case(path);
            }
            if open_case && let Some(path) = app.pick_open_case_path() {
                app.request_open_case(path);
            }

            ui.add_space(tokens.spacing.lg);
            recent_cases_section(app, ui, &tokens);

            ui.add_space(tokens.spacing.lg);
            gmsh_section(app, ui, &tokens);

            ui.add_space(tokens.spacing.lg);
            ui.label(
                RichText::new(format!(
                    "rust-fem Pre/Post Processor v{} · 帮助请参阅 README 与示例操作说明",
                    env!("CARGO_PKG_VERSION")
                ))
                .small()
                .color(tokens.colors.muted),
            );
        });
}

fn action_card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    let tokens = theme::tokens(ui.ctx());
    ui.allocate_ui_with_layout(
        egui::vec2(
            (ui.available_width() * 0.5 - tokens.spacing.md).max(220.0),
            84.0,
        ),
        Layout::top_down(Align::LEFT),
        |ui| {
            egui::Frame::new()
                .fill(tokens.colors.surface)
                .stroke(egui::Stroke::new(tokens.border_width, tokens.colors.border))
                .corner_radius(tokens.radii.lg)
                .inner_margin(tokens.spacing.md)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    add_contents(ui);
                });
        },
    );
}

fn recent_cases_section(app: &mut AppState, ui: &mut egui::Ui, tokens: &theme::DesignTokens) {
    ui.horizontal(|ui| {
        components::section_heading(ui, strings::RECENT_SECTION);
        let has_recent = !app.recent_cases().is_empty();
        let clear = ui
            .add_enabled_ui(has_recent, |ui| {
                components::secondary_button(ui, strings::CLEAR_RECENT)
            })
            .inner
            .on_disabled_hover_text("没有可清除的最近案例");
        if clear.clicked() {
            app.clear_recent_cases();
        }
    });
    if app.recent_cases().is_empty() {
        ui.label(RichText::new(strings::NO_RECENT_CASES).color(tokens.colors.muted));
        return;
    }
    let paths: Vec<PathBuf> = app.recent_cases().to_vec();
    for (index, path) in paths.iter().enumerate() {
        let label = path.to_string_lossy().into_owned();
        let response = components::secondary_button(ui, &label)
            .on_hover_text(format!("打开 {}", path.display()));
        if response.clicked() {
            app.open_recent_case_at(index);
        }
    }
}

fn gmsh_section(app: &AppState, ui: &mut egui::Ui, tokens: &theme::DesignTokens) {
    components::section_heading(ui, strings::GMSH_SECTION);
    let tone = match app.gmsh_status() {
        GmshPrerequisiteStatus::Available(_) => Tone::Success,
        GmshPrerequisiteStatus::Missing => Tone::Warning,
    };
    components::banner(ui, tone, "", &app.gmsh_status().label());
    ui.label(
        RichText::new(strings::GMSH_NON_BLOCKING_NOTE)
            .small()
            .color(tokens.colors.muted),
    );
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
                    .on_disabled_hover_text("Bundled Example 资源缺失");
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
        ui.label(format!(
            "Bundled Example '{}' 的目标目录已存在：",
            conflict.name
        ));
        ui.label(conflict.destination.display().to_string());
        ui.label("Open existing 打开已存在副本；Copy fresh 用内置示例覆盖副本；Cancel 取消。");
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
        ui.label("1. 选择新 Analysis Case 的 case.json 保存路径");
        let mut case_text = app.start_cad_mesh_case_path_text().to_string();
        let changed = components::labeled_text_field(
            ui,
            strings::START_CAD_MESH_PATH_LABEL,
            None,
            None,
            &mut case_text,
            "例如 ~/Documents/rust-fem/my_case/case.json",
        )
        .changed();
        if changed {
            app.set_start_cad_mesh_case_path_text(case_text);
        }
        if components::secondary_button(ui, strings::START_CAD_MESH_BROWSE_CASE).clicked() {
            choose_case = true;
        }

        ui.add_space(8.0);
        ui.label("2. 选择 CAD 几何或 .msh 输入文件");
        let mut input_text = app.start_cad_mesh_input_path_text().to_string();
        let changed = components::labeled_text_field(
            ui,
            strings::START_CAD_MESH_INPUT_LABEL,
            None,
            None,
            &mut input_text,
            "例如 ~/geometry/plate.stp 或 ~/mesh/plate.msh",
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
                ui.label("输入格式: CAD (.stp/.step/.brep/.geo) — 通过 Gmsh 生成 Mesh");
            }
            Some(StartInputKind::Mesh) => {
                ui.label("输入格式: Mesh (.msh) — 导入 Mesh");
            }
            None => {
                ui.label("输入格式: 根据扩展名自动识别（.stp/.step/.brep/.geo/.msh）");
            }
        }

        ui.add_space(8.0);
        if input_kind == Some(StartInputKind::Mesh) {
            ui.label(strings::START_CAD_MESH_MESH_SKIP_SIZE);
        } else {
            ui.label("3. 可选：设置全局 MeshSizeMax（仅 CAD 输入）");
            let mut size_text = app.start_cad_mesh_size_text().to_string();
            let changed = components::labeled_text_field(
                ui,
                strings::START_CAD_MESH_SIZE_LABEL,
                None,
                None,
                &mut size_text,
                "留空 = Gmsh 自动",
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
        .add_filter("Analysis Case", &["json"])
        .set_file_name("case.json")
        .save_file()
}

fn pick_start_input_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(
            "CAD / Mesh Input (STEP/STP, BREP, GEO, MSH)",
            &["stp", "step", "brep", "geo", "msh"],
        )
        .pick_file()
}
