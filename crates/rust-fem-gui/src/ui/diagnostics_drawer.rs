//! Collapsible Diagnostics Drawer (default collapsed, 32 px).
//!
//! The drawer keeps user-visible diagnostics separate from active validation
//! and Step Blocker state: clearing the list never clears `last_validation` or
//! the derived blockers shown by the Context Banner.

use egui::{Panel, RichText};

use crate::app::{AppState, Diagnostic, DiagnosticFilter, DiagnosticSeverity};
use crate::diagnostics;
use crate::theme;

use super::DIAGNOSTICS_DRAWER_COLLAPSED_HEIGHT;
use super::components::{self, Tone};
use super::strings;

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
    let panel_tokens = theme::tokens(ui.ctx());
    let panel_frame = egui::Frame::new()
        .fill(panel_tokens.colors.panel)
        .stroke(egui::Stroke::new(
            panel_tokens.border_width,
            panel_tokens.colors.border,
        ))
        .inner_margin(egui::Margin::same(0));

    let panel = if expanded {
        Panel::bottom("diagnostics_drawer")
            .resizable(true)
            .frame(panel_frame)
            .default_size(180.0)
            .min_size(96.0)
            .max_size(360.0)
    } else {
        Panel::bottom("diagnostics_drawer_collapsed")
            .resizable(false)
            .frame(panel_frame)
            .exact_size(DIAGNOSTICS_DRAWER_COLLAPSED_HEIGHT)
    };

    panel.show(ui, |ui| {
        let tokens = theme::tokens(ui.ctx());
        let margin_y = if expanded { 6 } else { 0 };
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(12, margin_y))
            .show(ui, |ui| {
                if !expanded {
                    ui.set_min_height((DIAGNOSTICS_DRAWER_COLLAPSED_HEIGHT - 2.0).max(0.0));
                }
                ui.horizontal_wrapped(|ui| {
                    let toggle_response = components::ghost_button(ui, strings::DIAGNOSTICS_DRAWER)
                        .on_hover_text(if expanded {
                            strings::COLLAPSE_DIAGNOSTICS_DRAWER
                        } else {
                            strings::EXPAND_DIAGNOSTICS_DRAWER
                        });
                    if toggle_response.clicked() {
                        toggle = true;
                    }
                    ui.label(
                        RichText::new(strings::diagnostic_count(total))
                            .small()
                            .color(tokens.colors.text_secondary),
                    );
                    if !expanded {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("rust-fem v{}", env!("CARGO_PKG_VERSION")))
                                    .monospace()
                                    .size(11.0)
                                    .color(tokens.colors.muted),
                            );
                        });
                    }
                    if expanded {
                        ui.separator();
                        let tabs: Vec<(DiagnosticFilter, &'static str)> = DiagnosticFilter::ALL
                            .into_iter()
                            .map(|filter| (filter, filter.label()))
                            .collect();
                        let _ = components::filter_tabs(ui, &mut new_filter, &tabs);
                        let clear_response = ui
                            .add_enabled_ui(has_diagnostics, |ui| {
                                components::secondary_button(ui, strings::CLEAR)
                            })
                            .inner
                            .on_disabled_hover_text(strings::CLEAR_DIAGNOSTICS_DISABLED_HINT);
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
                                    strings::NO_DIAGNOSTICS_YET
                                } else {
                                    strings::NO_MATCHING_DIAGNOSTICS
                                });
                                return;
                            }
                            for (index, diagnostic) in entries.into_iter().rev() {
                                egui::Frame::new()
                                    .fill(tokens.colors.card)
                                    .stroke(egui::Stroke::new(
                                        tokens.border_width,
                                        tokens.colors.border,
                                    ))
                                    .corner_radius(egui::CornerRadius::same(
                                        tokens.radii.sm.round().clamp(0.0, 255.0) as u8,
                                    ))
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            let tone = match diagnostic.severity {
                                                DiagnosticSeverity::Error => Tone::Error,
                                                DiagnosticSeverity::Warning => Tone::Warning,
                                                DiagnosticSeverity::Info => Tone::Info,
                                            };
                                            let badge_text =
                                                diagnostic.severity.label().to_uppercase();
                                            components::badge(ui, &badge_text, tone);
                                            let summary =
                                                diagnostics::format_diagnostic(&diagnostic);
                                            if diagnostic.target.is_some() {
                                                let response = components::selectable_label(
                                                    ui, false, &summary,
                                                )
                                                .on_hover_text(strings::JUMP_TO_TARGET_HOVER);
                                                if response.clicked() {
                                                    jump_index = Some(index);
                                                }
                                                let jump = components::secondary_button(
                                                    ui,
                                                    strings::GO_TO_TARGET,
                                                )
                                                .on_hover_text(strings::GO_TO_TARGET_HOVER);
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
                                            strings::DIAGNOSTIC_DETAILS,
                                            false,
                                            |ui| {
                                                ui.label(strings::diagnostic_phase_line(
                                                    diagnostic.phase.as_str(),
                                                ));
                                                if let Some(code) = &diagnostic.code {
                                                    ui.label(strings::diagnostic_code_line(code));
                                                }
                                                if let Some(detail) = &diagnostic.detail {
                                                    ui.label(strings::diagnostic_detail_line(
                                                        &diagnostics::format_detail(detail),
                                                    ));
                                                }
                                                ui.label(strings::diagnostic_message_line(
                                                    &diagnostic.message,
                                                ));
                                            },
                                        );
                                    });
                                ui.add_space(tokens.spacing.xs);
                            }
                        });
                }
            });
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
