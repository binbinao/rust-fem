//! Collapsible Diagnostics Drawer (default collapsed, 32 px).
//!
//! The drawer keeps user-visible diagnostics separate from active validation
//! and Step Blocker state: clearing the list never clears `last_validation` or
//! the derived blockers shown by the Context Banner.

use egui::Panel;

use crate::app::{AppState, Diagnostic, DiagnosticFilter, DiagnosticSeverity};
use crate::diagnostics;

use super::DIAGNOSTICS_DRAWER_COLLAPSED_HEIGHT;
use super::components::{self, Tone};

/// Render the Diagnostics Drawer at the bottom of the workbench.
pub(crate) fn show(app: &mut AppState, ui: &mut egui::Ui) {
    let expanded = app.diagnostics_expanded();
    let total = app.diagnostics().len();
    let has_diagnostics = total > 0;
    let filter = app.diagnostic_filter();
    let entries: Vec<(usize, Diagnostic)> = if expanded {
        app.visible_diagnostics()
            .into_iter()
            .map(|(index, diagnostic)| (index, diagnostic.clone()))
            .collect()
    } else {
        Vec::new()
    };
    let mut toggle = false;
    let mut new_filter = filter;
    let mut clear = false;
    let mut jump_index = None;

    let panel = if expanded {
        Panel::bottom("diagnostics_drawer")
            .resizable(true)
            .default_size(180.0)
            .min_size(96.0)
            .max_size(360.0)
    } else {
        Panel::bottom("diagnostics_drawer_collapsed")
            .resizable(false)
            .exact_size(DIAGNOSTICS_DRAWER_COLLAPSED_HEIGHT)
    };

    panel.show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let toggle_response = components::secondary_button(ui, "Diagnostics Drawer")
                .on_hover_text(if expanded {
                    "Collapse Diagnostics Drawer"
                } else {
                    "Expand Diagnostics Drawer"
                });
            if toggle_response.clicked() {
                toggle = true;
            }
            ui.label(format!(
                "{total} diagnostic{}",
                if total == 1 { "" } else { "s" }
            ));
            if expanded {
                ui.separator();
                let tabs: Vec<(DiagnosticFilter, &'static str)> = DiagnosticFilter::ALL
                    .into_iter()
                    .map(|filter| (filter, filter.label()))
                    .collect();
                let _ = components::filter_tabs(ui, &mut new_filter, &tabs);
                let clear_response = ui
                    .add_enabled_ui(has_diagnostics, |ui| {
                        components::secondary_button(ui, "Clear")
                    })
                    .inner
                    .on_disabled_hover_text("No diagnostics to clear");
                if clear_response.clicked() {
                    clear = true;
                }
            }
        });

        if expanded {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if entries.is_empty() {
                        ui.label(if total == 0 {
                            "No diagnostics yet."
                        } else {
                            "No matching diagnostics."
                        });
                        return;
                    }
                    for (index, diagnostic) in entries.into_iter().rev() {
                        ui.horizontal_wrapped(|ui| {
                            let tone = match diagnostic.severity {
                                DiagnosticSeverity::Error => Tone::Error,
                                DiagnosticSeverity::Warning => Tone::Warning,
                                DiagnosticSeverity::Info => Tone::Info,
                            };
                            let badge_text = diagnostic.severity.label().to_uppercase();
                            components::badge(ui, &badge_text, tone);
                            let summary = diagnostics::format_diagnostic(&diagnostic);
                            if diagnostic.target.is_some() {
                                let response = ui
                                    .selectable_label(false, &summary)
                                    .on_hover_text("Jump to this diagnostic's target");
                                if response.clicked() {
                                    jump_index = Some(index);
                                }
                                let jump = components::secondary_button(ui, "Go to Target")
                                    .on_hover_text("Focus this diagnostic's target");
                                if jump.clicked() {
                                    jump_index = Some(index);
                                }
                            } else {
                                ui.label(&summary);
                            }
                        });
                        components::collapsible_section(
                            ui,
                            ("diagnostic_details", index),
                            "Details",
                            false,
                            |ui| {
                                ui.label(format!("Phase: {}", diagnostic.phase.as_str()));
                                if let Some(code) = &diagnostic.code {
                                    ui.label(format!("Code: {code}"));
                                }
                                if let Some(detail) = &diagnostic.detail {
                                    ui.label(format!(
                                        "Detail: {}",
                                        diagnostics::format_detail(detail)
                                    ));
                                }
                                ui.label(format!("Message: {}", diagnostic.message));
                            },
                        );
                        ui.separator();
                    }
                });
        }
    });

    if toggle {
        app.toggle_diagnostics_expanded();
    }
    if clear {
        app.clear_diagnostics();
    }
    if new_filter != app.diagnostic_filter() {
        app.set_diagnostic_filter(new_filter);
    }
    if let Some(index) = jump_index {
        app.focus_diagnostic(index);
    }
}
