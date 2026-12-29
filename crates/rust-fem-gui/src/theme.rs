//! Design tokens and Dark/Light/System theme application for the Pre/Post UI.
//!
//! Design tokens are the single source of truth for spacing, radii, typography
//! and semantic colors. `theme::apply` installs both the Dark and Light token
//! styles onto an `egui::Context` and selects the user's theme preference.

use egui::style::{Selection, WidgetVisuals, Widgets};
use egui::{
    Color32, Context, CornerRadius, FontFamily, FontId, Margin, Stroke, Style, TextStyle, Theme,
    Visuals,
};

use crate::ui::strings;

/// Persisted user theme preference; Dark is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => strings::THEME_DARK,
            Self::Light => strings::THEME_LIGHT,
            Self::System => strings::THEME_SYSTEM,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::System,
            Self::System => Self::Dark,
        }
    }

    pub fn to_egui(self) -> egui::ThemePreference {
        match self {
            Self::Dark => egui::ThemePreference::Dark,
            Self::Light => egui::ThemePreference::Light,
            Self::System => egui::ThemePreference::System,
        }
    }

    /// Resolve System to the active OS theme, falling back to Dark.
    pub fn resolved(self, system_theme: Option<Theme>) -> ResolvedTheme {
        match self {
            Self::Dark => ResolvedTheme::Dark,
            Self::Light => ResolvedTheme::Light,
            Self::System => system_theme.map_or(ResolvedTheme::Dark, ResolvedTheme::from_egui),
        }
    }
}

/// Concrete Dark or Light theme after resolving System.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    Dark,
    Light,
}

impl ResolvedTheme {
    pub fn from_egui(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self::Dark,
            Theme::Light => Self::Light,
        }
    }

    pub fn to_egui(self) -> Theme {
        match self {
            Self::Dark => Theme::Dark,
            Self::Light => Theme::Light,
        }
    }

    pub fn tokens(self) -> DesignTokens {
        DesignTokens::for_theme(self)
    }
}

/// Spacing scale in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpacingTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

/// Corner radius scale in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiusTokens {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
}

/// Typography scale and line-height factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypographyTokens {
    pub body: f32,
    pub small: f32,
    pub section_heading: f32,
    pub page_heading: f32,
    pub monospace: f32,
    pub line_height: f32,
}

/// Semantic color palette for a concrete theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorTokens {
    pub background: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub elevated: Color32,
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub on_accent: Color32,
    pub focus_ring: Color32,
    pub disabled_fill: Color32,
    pub disabled_text: Color32,
    pub viewport_top: Color32,
    pub viewport_bottom: Color32,
}

/// Complete design token set for one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DesignTokens {
    pub spacing: SpacingTokens,
    pub radii: RadiusTokens,
    pub typography: TypographyTokens,
    pub colors: ColorTokens,
    pub border_width: f32,
}

impl DesignTokens {
    pub fn dark() -> Self {
        Self {
            spacing: SpacingTokens {
                xs: 4.0,
                sm: 8.0,
                md: 12.0,
                lg: 16.0,
                xl: 24.0,
            },
            radii: RadiusTokens {
                sm: 6.0,
                md: 8.0,
                lg: 12.0,
            },
            typography: TypographyTokens {
                body: 13.0,
                small: 12.0,
                section_heading: 14.0,
                page_heading: 18.0,
                monospace: 12.0,
                line_height: 1.35,
            },
            colors: ColorTokens {
                background: Color32::from_rgb(0x0B, 0x11, 0x19),
                panel: Color32::from_rgb(0x11, 0x18, 0x22),
                surface: Color32::from_rgb(0x17, 0x20, 0x2C),
                elevated: Color32::from_rgb(0x1D, 0x27, 0x35),
                card: Color32::from_rgb(0x15, 0x1E, 0x2A),
                border: Color32::from_rgb(0x2A, 0x36, 0x46),
                text: Color32::from_rgb(0xE6, 0xED, 0xF5),
                text_secondary: Color32::from_rgb(0xB0, 0xBC, 0xCA),
                muted: Color32::from_rgb(0x94, 0xA3, 0xB5),
                accent: Color32::from_rgb(0x4C, 0x9A, 0xFF),
                accent_soft: Color32::from_rgb(0x1B, 0x32, 0x52),
                success: Color32::from_rgb(0x4A, 0xDE, 0x80),
                warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
                error: Color32::from_rgb(0xF8, 0x71, 0x71),
                on_accent: Color32::from_rgb(0x08, 0x11, 0x1F),
                focus_ring: Color32::from_rgb(0x60, 0xA5, 0xFA),
                disabled_fill: Color32::from_rgb(0x17, 0x20, 0x2C),
                disabled_text: Color32::from_rgb(0x94, 0xA3, 0xB5),
                viewport_top: Color32::from_rgb(0x0A, 0x12, 0x20),
                viewport_bottom: Color32::from_rgb(0x12, 0x1E, 0x33),
            },
            border_width: 1.0,
        }
    }

    pub fn light() -> Self {
        Self {
            spacing: Self::dark().spacing,
            radii: Self::dark().radii,
            typography: Self::dark().typography,
            colors: ColorTokens {
                background: Color32::from_rgb(0xF1, 0xF4, 0xF9),
                panel: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface: Color32::from_rgb(0xF4, 0xF7, 0xFB),
                elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                card: Color32::from_rgb(0xF8, 0xFA, 0xFD),
                border: Color32::from_rgb(0xE2, 0xE8, 0xF0),
                text: Color32::from_rgb(0x0F, 0x17, 0x2A),
                text_secondary: Color32::from_rgb(0x47, 0x55, 0x69),
                muted: Color32::from_rgb(0x5F, 0x6F, 0x80),
                accent: Color32::from_rgb(0x25, 0x63, 0xEB),
                accent_soft: Color32::from_rgb(0xE8, 0xF0, 0xFE),
                success: Color32::from_rgb(0x04, 0x78, 0x57),
                warning: Color32::from_rgb(0xB4, 0x53, 0x09),
                error: Color32::from_rgb(0xDC, 0x26, 0x26),
                on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                focus_ring: Color32::from_rgb(0x25, 0x63, 0xEB),
                disabled_fill: Color32::from_rgb(0xE2, 0xE8, 0xF0),
                disabled_text: Color32::from_rgb(0x64, 0x74, 0x8B),
                viewport_top: Color32::from_rgb(0x12, 0x1C, 0x2E),
                viewport_bottom: Color32::from_rgb(0x1C, 0x2B, 0x45),
            },
            border_width: 1.0,
        }
    }

    pub fn for_theme(theme: ResolvedTheme) -> Self {
        match theme {
            ResolvedTheme::Dark => Self::dark(),
            ResolvedTheme::Light => Self::light(),
        }
    }
}

pub const SECTION_HEADING_TEXT_STYLE: &str = "SectionHeading";

/// Keyboard focus-ring stroke width in logical pixels.
pub const FOCUS_RING_WIDTH: f32 = 2.0;

pub fn section_heading_text_style() -> TextStyle {
    TextStyle::Name(SECTION_HEADING_TEXT_STYLE.into())
}

/// Tokens for the currently active egui theme (after System resolution).
pub fn tokens(ctx: &Context) -> DesignTokens {
    DesignTokens::for_theme(ResolvedTheme::from_egui(ctx.theme()))
}

/// Apply the theme preference and both Dark/Light token styles to `ctx`.
///
/// Safe to call once per frame: the static token styles are installed once per
/// context, while the theme preference is kept in sync every call.
pub fn apply(ctx: &Context, preference: ThemePreference) {
    ctx.set_theme(preference.to_egui());

    let applied_id = egui::Id::unique("rust-fem-design-tokens-applied-v1");
    if ctx.data(|data| data.get_temp::<bool>(applied_id).unwrap_or(false)) {
        return;
    }
    for (resolved, egui_theme) in [
        (ResolvedTheme::Dark, Theme::Dark),
        (ResolvedTheme::Light, Theme::Light),
    ] {
        let tokens = DesignTokens::for_theme(resolved);
        ctx.style_mut_of(egui_theme, |style| apply_style(style, &tokens));
    }
    ctx.data_mut(|data| data.insert_temp(applied_id, true));
}

fn corner(radius: f32) -> CornerRadius {
    CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8)
}

fn margin(size: f32) -> Margin {
    Margin::same(size.round().clamp(0.0, 127.0) as i8)
}

fn widget_visuals(
    bg_fill: Color32,
    weak_bg_fill: Color32,
    bg_stroke: Stroke,
    fg_color: Color32,
    corner_radius: CornerRadius,
) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill,
        weak_bg_fill,
        bg_stroke,
        corner_radius,
        fg_stroke: Stroke::new(1.0, fg_color),
        expansion: 0.0,
    }
}

/// Install token visuals, spacing and typography on one theme's `Style`.
pub fn apply_style(style: &mut Style, tokens: &DesignTokens) {
    let colors = tokens.colors;
    let spacing = tokens.spacing;
    let radii = tokens.radii;
    let typography = tokens.typography;
    let border = Stroke::new(tokens.border_width, colors.border);

    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(typography.small, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(typography.body, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(typography.body, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(typography.page_heading, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(typography.monospace, FontFamily::Monospace),
    );
    style.text_styles.insert(
        section_heading_text_style(),
        FontId::new(typography.section_heading, FontFamily::Proportional),
    );

    style.spacing.item_spacing = egui::vec2(spacing.sm, spacing.xs);
    style.spacing.window_margin = margin(spacing.md);
    style.spacing.menu_margin = margin(spacing.sm);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.indent = spacing.lg;
    style.spacing.interact_size = egui::vec2(44.0, 28.0);
    style.spacing.icon_spacing = spacing.xs;
    style.spacing.extra_text_line_spacing =
        (typography.body * (typography.line_height - 1.2)).max(0.0);
    style.spacing.scroll.bar_width = spacing.sm;

    let dark_mode = colors.background.r() < 128 && colors.background.g() < 128;
    let mut visuals = if dark_mode {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = dark_mode;
    visuals.override_text_color = Some(colors.text);
    visuals.weak_text_color = Some(colors.muted);
    visuals.hyperlink_color = colors.accent;
    visuals.warn_fg_color = colors.warning;
    visuals.error_fg_color = colors.error;
    visuals.panel_fill = colors.panel;
    visuals.window_fill = colors.panel;
    visuals.window_stroke = Stroke::new(tokens.border_width, colors.border);
    visuals.window_corner_radius = corner(radii.lg);
    visuals.menu_corner_radius = corner(radii.md);
    visuals.faint_bg_color = colors.surface;
    visuals.extreme_bg_color = colors.background;
    visuals.text_edit_bg_color = Some(colors.surface);
    visuals.selection = Selection {
        bg_fill: colors.accent,
        stroke: Stroke::new(tokens.border_width, colors.on_accent),
    };
    visuals.widgets = Widgets {
        noninteractive: widget_visuals(
            colors.panel,
            colors.panel,
            border,
            colors.text,
            corner(radii.sm),
        ),
        inactive: widget_visuals(
            colors.surface,
            colors.surface,
            Stroke::new(tokens.border_width, colors.border),
            colors.text,
            corner(radii.md),
        ),
        hovered: widget_visuals(
            colors.accent_soft,
            colors.accent_soft,
            Stroke::new(tokens.border_width, colors.accent),
            colors.text,
            corner(radii.md),
        ),
        active: widget_visuals(
            colors.accent_soft,
            colors.accent_soft,
            Stroke::new(FOCUS_RING_WIDTH, colors.focus_ring),
            colors.text,
            corner(radii.md),
        ),
        open: widget_visuals(
            colors.card,
            colors.card,
            border,
            colors.text,
            corner(radii.md),
        ),
    };
    visuals.button_frame = true;
    visuals.collapsing_header_frame = false;
    visuals.indent_has_left_vline = false;
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    style.visuals = visuals;
}
