//! Shared egui component primitives built on the design tokens.
//!
//! These primitives keep Start Screen, App Bar, Outline, Inspector, Drawer and
//! Results visually and semantically consistent while remaining plain egui
//! widgets driven by `AppState`.

use egui::collapsing_header::CollapsingResponse;
use egui::{
    Button, CollapsingHeader, Color32, CornerRadius, FontFamily, FontId, Frame, InnerResponse,
    Margin, Response, RichText, Stroke, TextEdit, Ui,
};

use crate::theme::{self, DesignTokens};
use crate::ui::strings;

/// Semantic status tone for badges and banners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Success,
    Warning,
    Error,
}

impl Tone {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => strings::TONE_INFO,
            Self::Success => strings::TONE_SUCCESS,
            Self::Warning => strings::TONE_WARNING,
            Self::Error => strings::TONE_ERROR,
        }
    }

    pub fn color(self, tokens: &DesignTokens) -> Color32 {
        match self {
            Self::Info => tokens.colors.accent,
            Self::Success => tokens.colors.success,
            Self::Warning => tokens.colors.warning,
            Self::Error => tokens.colors.error,
        }
    }
}

/// Theme focus-ring stroke used for keyboard focus visibility.
pub fn focus_ring_stroke(tokens: &DesignTokens) -> Stroke {
    Stroke::new(theme::FOCUS_RING_WIDTH, tokens.colors.focus_ring)
}

/// Paint a visible keyboard focus ring around a focused control.
pub fn paint_focus_ring(ui: &Ui, response: &Response) {
    if !response.has_focus() {
        return;
    }
    let tokens = theme::tokens(ui.ctx());
    ui.painter().rect_stroke(
        response.rect,
        CornerRadius::same(tokens.radii.md.round().clamp(0.0, 255.0) as u8),
        focus_ring_stroke(&tokens),
        egui::StrokeKind::Outside,
    );
}

/// Section heading using the section-heading token typography.
pub fn section_heading(ui: &mut Ui, text: &str) -> Response {
    let tokens = theme::tokens(ui.ctx());
    ui.label(
        RichText::new(text)
            .font(FontId::new(
                tokens.typography.section_heading,
                FontFamily::Proportional,
            ))
            .strong()
            .color(tokens.colors.text),
    )
}

fn field_label(label: &str, unit: Option<&str>) -> String {
    match unit {
        Some(unit) if !unit.trim().is_empty() => format!("{label} ({unit})"),
        _ => label.to_string(),
    }
}

/// Inline field error in the semantic error color.
pub fn error_text(ui: &mut Ui, message: &str) -> Response {
    let tokens = theme::tokens(ui.ctx());
    ui.label(RichText::new(message).color(tokens.colors.error))
}

/// Labeled field wrapper showing an optional unit suffix and inline error.
///
/// The control closure receives the label's [`egui::Id`] so it can call
/// `labelled_by` and expose the field's accessible name.
pub fn labeled_field<R>(
    ui: &mut Ui,
    label: &str,
    unit: Option<&str>,
    error: Option<&str>,
    add_control: impl FnOnce(&mut Ui, egui::Id) -> R,
) -> R {
    let tokens = theme::tokens(ui.ctx());
    let label_response = ui.label(
        RichText::new(field_label(label, unit))
            .size(tokens.typography.small + 0.5)
            .color(tokens.colors.text_secondary),
    );
    let result = add_control(ui, label_response.id);
    if let Some(error) = error.filter(|message| !message.trim().is_empty()) {
        error_text(ui, error);
    }
    result
}

/// Labeled single-line text field with optional unit suffix and inline error.
pub fn labeled_text_field(
    ui: &mut Ui,
    label: &str,
    unit: Option<&str>,
    error: Option<&str>,
    text: &mut String,
    hint: &str,
) -> Response {
    labeled_field(ui, label, unit, error, |ui, label_id| {
        ui.add(
            TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label_id)
    })
}

fn styled_button(
    ui: &mut Ui,
    label: &str,
    fill: Color32,
    stroke: Stroke,
    text_color: Color32,
) -> Response {
    let tokens = theme::tokens(ui.ctx());
    let response = ui.add(
        Button::new(RichText::new(label).color(text_color))
            .fill(fill)
            .stroke(stroke)
            .min_size(egui::vec2(0.0, 30.0))
            .corner_radius(CornerRadius::same(
                tokens.radii.md.round().clamp(0.0, 255.0) as u8,
            )),
    );
    paint_focus_ring(ui, &response);
    response
}

/// Selectable control with a visible text marker for the selected state.
///
/// The accessible name stays exactly `label`, so existing label-based queries
/// and assistive technology see the canonical control name.
pub fn selectable_label(ui: &mut Ui, selected: bool, label: &str) -> Response {
    let tokens = theme::tokens(ui.ctx());
    let (fill, text_color, stroke) = if selected {
        (
            tokens.colors.accent_soft,
            tokens.colors.accent,
            Stroke::NONE,
        )
    } else {
        (
            Color32::TRANSPARENT,
            tokens.colors.text_secondary,
            Stroke::NONE,
        )
    };
    let response = ui.add(
        Button::new(RichText::new(label).color(text_color))
            .fill(fill)
            .stroke(stroke)
            .min_size(egui::vec2(0.0, 26.0))
            .corner_radius(CornerRadius::same(
                tokens.radii.sm.round().clamp(0.0, 255.0) as u8,
            )),
    );
    let enabled = ui.is_enabled();
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    paint_focus_ring(ui, &response);
    response
}

/// Filled accent button for the primary action.
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let tokens = theme::tokens(ui.ctx());
    let stroke = Stroke::new(tokens.border_width, tokens.colors.accent);
    styled_button(
        ui,
        label,
        tokens.colors.accent,
        stroke,
        tokens.colors.on_accent,
    )
}

/// Outlined secondary button for supporting actions.
pub fn secondary_button(ui: &mut Ui, label: &str) -> Response {
    let tokens = theme::tokens(ui.ctx());
    let stroke = Stroke::new(tokens.border_width, tokens.colors.border);
    styled_button(
        ui,
        label,
        tokens.colors.panel,
        stroke,
        tokens.colors.text_secondary,
    )
}

/// Flat ghost button for toolbar and status-bar controls.
pub fn ghost_button(ui: &mut Ui, label: &str) -> Response {
    let tokens = theme::tokens(ui.ctx());
    let response = ui.add(
        Button::new(RichText::new(label).color(tokens.colors.text_secondary))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .min_size(egui::vec2(0.0, 24.0))
            .corner_radius(CornerRadius::same(
                tokens.radii.sm.round().clamp(0.0, 255.0) as u8,
            )),
    );
    paint_focus_ring(ui, &response);
    response
}

/// Outlined danger button for destructive actions.
pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    let tokens = theme::tokens(ui.ctx());
    let stroke = Stroke::new(tokens.border_width, tokens.colors.error);
    styled_button(ui, label, tokens.colors.panel, stroke, tokens.colors.error)
}

/// Small outlined status badge.
pub fn badge(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let tokens = theme::tokens(ui.ctx());
    let color = tone.color(&tokens);
    let fill = if tone == Tone::Info {
        tokens.colors.accent_soft
    } else {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28)
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(
            tokens.radii.sm.round().clamp(0.0, 255.0) as u8,
        ))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(color));
        })
        .response
}

/// Framed banner whose content is supplied by the caller.
pub fn banner_with<R>(
    ui: &mut Ui,
    tone: Tone,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let tokens = theme::tokens(ui.ctx());
    let color = tone.color(&tokens);
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 16);
    let border = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 96);
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(tokens.border_width, border))
        .corner_radius(CornerRadius::same(
            tokens.radii.md.round().clamp(0.0, 255.0) as u8,
        ))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, add_contents)
}

/// Status banner with a non-color tone label, title and message.
pub fn banner(ui: &mut Ui, tone: Tone, title: &str, message: &str) -> Response {
    let tokens = theme::tokens(ui.ctx());
    banner_with(ui, tone, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("[{}]", tone.label()))
                    .small()
                    .strong()
                    .color(tone.color(&tokens)),
            );
            if !title.is_empty() {
                ui.label(RichText::new(title).strong().color(tokens.colors.text));
            }
        });
        if !message.is_empty() {
            ui.label(RichText::new(message).color(tokens.colors.text_secondary));
        }
    })
    .response
}

/// Collapsible section with stable `id_salt` and default-open state.
pub fn collapsible_section<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    default_open: bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> CollapsingResponse<R> {
    let tokens = theme::tokens(ui.ctx());
    let response = CollapsingHeader::new(
        RichText::new(title)
            .strong()
            .color(tokens.colors.text_secondary),
    )
    .id_salt(id_salt)
    .default_open(default_open)
    .show(ui, add_contents);
    let accessible = title.to_string();
    response.header_response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, true, accessible.as_str())
    });
    paint_focus_ring(ui, &response.header_response);
    response
}

/// Aligned two-column key/value rows.
///
/// Each value label carries an accessible `"key: value"` name so assistive
/// technology reads the complete pair while the visual columns stay aligned.
pub fn key_value_rows(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    rows: &[(String, String)],
) {
    let tokens = theme::tokens(ui.ctx());
    egui::Grid::new(id_salt)
        .num_columns(2)
        .spacing([tokens.spacing.md, tokens.spacing.xs])
        .show(ui, |ui| {
            for (key, value) in rows {
                ui.label(RichText::new(key).color(tokens.colors.text_secondary));
                let accessible = format!("{key}: {value}");
                let response = ui.label(
                    RichText::new(value)
                        .font(FontId::new(
                            tokens.typography.monospace,
                            FontFamily::Monospace,
                        ))
                        .color(tokens.colors.text),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, accessible.as_str())
                });
                ui.end_row();
            }
        });
}

/// Horizontal filter tabs; returns true when the selection changed.
pub fn filter_tabs<T: Copy + PartialEq>(ui: &mut Ui, selected: &mut T, tabs: &[(T, &str)]) -> bool {
    let tokens = theme::tokens(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens.spacing.xs;
        for (value, label) in tabs {
            let is_selected = *selected == *value;
            if selectable_label(ui, is_selected, label).clicked() && !is_selected {
                *selected = *value;
                changed = true;
            }
        }
    });
    changed
}
