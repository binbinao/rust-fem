use std::path::{Path, PathBuf};

use egui::{Color32, FontFamily, TextStyle};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rust_fem_gui::app::AppState;
use rust_fem_gui::fonts;
use rust_fem_gui::gmsh::GmshConfig;
use rust_fem_gui::jobs::InlineJobRunner;
use rust_fem_gui::preferences::{Preferences, PreferencesStore, preferences_path_for_home};
use rust_fem_gui::theme::{
    self, DesignTokens, ResolvedTheme, SECTION_HEADING_TEXT_STYLE, ThemePreference,
};
use rust_fem_gui::ui;
use rust_fem_gui::ui::components;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rust-fem-theme-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn channel_luminance(channel: u8) -> f64 {
    let value = f64::from(channel) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(color: Color32) -> f64 {
    0.2126 * channel_luminance(color.r())
        + 0.7152 * channel_luminance(color.g())
        + 0.0722 * channel_luminance(color.b())
}

fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn theme_preferences_cycle_and_resolve_to_design_tokens() {
    assert_eq!(ThemePreference::default(), ThemePreference::Dark);
    assert_eq!(ThemePreference::Dark.next(), ThemePreference::Light);
    assert_eq!(ThemePreference::Light.next(), ThemePreference::System);
    assert_eq!(ThemePreference::System.next(), ThemePreference::Dark);

    assert_eq!(
        ThemePreference::Dark.resolved(Some(egui::Theme::Light)),
        ResolvedTheme::Dark
    );
    assert_eq!(
        ThemePreference::Light.resolved(Some(egui::Theme::Dark)),
        ResolvedTheme::Light
    );
    assert_eq!(
        ThemePreference::System.resolved(Some(egui::Theme::Light)),
        ResolvedTheme::Light
    );
    assert_eq!(
        ThemePreference::System.resolved(Some(egui::Theme::Dark)),
        ResolvedTheme::Dark
    );
    assert_eq!(ThemePreference::System.resolved(None), ResolvedTheme::Dark);

    let dark = DesignTokens::dark();
    assert_eq!(dark.spacing.xs, 4.0);
    assert_eq!(dark.spacing.sm, 8.0);
    assert_eq!(dark.spacing.md, 12.0);
    assert_eq!(dark.spacing.lg, 16.0);
    assert_eq!(dark.spacing.xl, 24.0);
    assert_eq!(dark.radii.sm, 6.0);
    assert_eq!(dark.radii.md, 8.0);
    assert_eq!(dark.radii.lg, 12.0);
    assert_eq!(dark.border_width, 1.0);
    assert_eq!(dark.typography.body, 13.0);
    assert_eq!(dark.typography.small, 12.0);
    assert_eq!(dark.typography.section_heading, 14.0);
    assert_eq!(dark.typography.page_heading, 18.0);
    assert_eq!(dark.typography.monospace, 12.0);
    assert!((dark.typography.line_height - 1.35).abs() < 1e-6);

    assert_eq!(dark.colors.background, Color32::from_rgb(0x0B, 0x11, 0x19));
    assert_eq!(dark.colors.panel, Color32::from_rgb(0x11, 0x18, 0x22));
    assert_eq!(dark.colors.surface, Color32::from_rgb(0x17, 0x20, 0x2C));
    assert_eq!(dark.colors.elevated, Color32::from_rgb(0x1D, 0x27, 0x35));
    assert_eq!(dark.colors.card, Color32::from_rgb(0x15, 0x1E, 0x2A));
    assert_eq!(dark.colors.border, Color32::from_rgb(0x2A, 0x36, 0x46));
    assert_eq!(dark.colors.text, Color32::from_rgb(0xE6, 0xED, 0xF5));
    assert_eq!(
        dark.colors.text_secondary,
        Color32::from_rgb(0xB0, 0xBC, 0xCA)
    );
    assert_eq!(dark.colors.muted, Color32::from_rgb(0x94, 0xA3, 0xB5));
    assert_eq!(dark.colors.accent, Color32::from_rgb(0x4C, 0x9A, 0xFF));
    assert_eq!(dark.colors.accent_soft, Color32::from_rgb(0x1B, 0x32, 0x52));
    assert_eq!(dark.colors.success, Color32::from_rgb(0x4A, 0xDE, 0x80));
    assert_eq!(dark.colors.warning, Color32::from_rgb(0xFB, 0xBF, 0x24));
    assert_eq!(dark.colors.error, Color32::from_rgb(0xF8, 0x71, 0x71));
    assert_eq!(dark.colors.focus_ring, Color32::from_rgb(0x60, 0xA5, 0xFA));
    assert_eq!(
        dark.colors.viewport_top,
        Color32::from_rgb(0x0A, 0x12, 0x20)
    );
    assert_eq!(
        dark.colors.viewport_bottom,
        Color32::from_rgb(0x12, 0x1E, 0x33)
    );

    let light = DesignTokens::light();
    assert_eq!(light.colors.background, Color32::from_rgb(0xF1, 0xF4, 0xF9));
    assert_eq!(light.colors.panel, Color32::from_rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(light.colors.surface, Color32::from_rgb(0xF4, 0xF7, 0xFB));
    assert_eq!(light.colors.elevated, Color32::from_rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(light.colors.card, Color32::from_rgb(0xF8, 0xFA, 0xFD));
    assert_eq!(light.colors.border, Color32::from_rgb(0xE2, 0xE8, 0xF0));
    assert_eq!(light.colors.text, Color32::from_rgb(0x0F, 0x17, 0x2A));
    assert_eq!(
        light.colors.text_secondary,
        Color32::from_rgb(0x47, 0x55, 0x69)
    );
    assert_eq!(light.colors.muted, Color32::from_rgb(0x5F, 0x6F, 0x80));
    assert_eq!(light.colors.accent, Color32::from_rgb(0x25, 0x63, 0xEB));
    assert_eq!(
        light.colors.accent_soft,
        Color32::from_rgb(0xE8, 0xF0, 0xFE)
    );
    assert_eq!(light.colors.success, Color32::from_rgb(0x04, 0x78, 0x57));
    assert_eq!(light.colors.warning, Color32::from_rgb(0xB4, 0x53, 0x09));
    assert_eq!(light.colors.error, Color32::from_rgb(0xDC, 0x26, 0x26));
    assert_eq!(light.colors.focus_ring, Color32::from_rgb(0x25, 0x63, 0xEB));
    assert_eq!(
        light.colors.viewport_top,
        Color32::from_rgb(0x12, 0x1C, 0x2E)
    );
    assert_eq!(
        light.colors.viewport_bottom,
        Color32::from_rgb(0x1C, 0x2B, 0x45)
    );

    assert_eq!(ResolvedTheme::Light.tokens(), light);
    assert_eq!(DesignTokens::for_theme(ResolvedTheme::Dark), dark);

    for tokens in [dark, light] {
        for surface in [
            tokens.colors.background,
            tokens.colors.panel,
            tokens.colors.surface,
        ] {
            assert!(
                contrast(tokens.colors.text, surface) >= 4.5,
                "body text contrast must be >= 4.5"
            );
            assert!(
                contrast(tokens.colors.muted, surface) >= 4.5,
                "muted text contrast must be >= 4.5"
            );
        }
        assert!(contrast(tokens.colors.on_accent, tokens.colors.accent) >= 4.5);
    }
}

#[test]
fn theme_apply_configures_egui_styles_for_dark_and_light() {
    let ctx = egui::Context::default();
    theme::apply(&ctx, ThemePreference::Dark);
    assert_eq!(ctx.theme(), egui::Theme::Dark);
    assert_eq!(
        ctx.options(|options| options.theme_preference),
        egui::ThemePreference::Dark
    );
    let dark = DesignTokens::dark();
    let dark_style = ctx.style_of(egui::Theme::Dark);
    assert_eq!(dark_style.visuals.panel_fill, dark.colors.panel);
    assert_eq!(
        dark_style.visuals.widgets.inactive.bg_fill,
        dark.colors.surface
    );
    assert_eq!(
        dark_style.visuals.widgets.noninteractive.fg_stroke.color,
        dark.colors.text
    );
    assert_eq!(
        dark_style.text_styles[&TextStyle::Body].size,
        dark.typography.body
    );
    assert_eq!(
        dark_style.text_styles[&TextStyle::Monospace].size,
        dark.typography.monospace
    );
    assert_eq!(
        dark_style.text_styles[&TextStyle::Monospace].family,
        FontFamily::Monospace
    );
    assert_eq!(
        dark_style.text_styles[&TextStyle::Name(SECTION_HEADING_TEXT_STYLE.into())].size,
        dark.typography.section_heading
    );

    let light = DesignTokens::light();
    let light_style = ctx.style_of(egui::Theme::Light);
    assert_eq!(light_style.visuals.panel_fill, light.colors.panel);
    assert_eq!(
        light_style.visuals.widgets.inactive.bg_fill,
        light.colors.surface
    );

    theme::apply(&ctx, ThemePreference::Light);
    assert_eq!(ctx.theme(), egui::Theme::Light);
    assert_eq!(theme::tokens(&ctx), DesignTokens::light());
    theme::apply(&ctx, ThemePreference::System);
    assert_eq!(
        ctx.options(|options| options.theme_preference),
        egui::ThemePreference::System
    );
    assert_eq!(theme::tokens(&ctx), DesignTokens::dark());
}

#[test]
fn preferences_round_trip_through_injected_path() {
    let path = preferences_path_for_home(Path::new("/Users/example"));
    assert_eq!(
        path,
        PathBuf::from(
            "/Users/example/Library/Application Support/rust-fem Pre-Post/preferences.json"
        )
    );

    let dir = temp_dir("prefs");
    let file = dir.join("preferences.json");
    let store = PreferencesStore::new(&file);
    assert_eq!(store.load(), Preferences::default());
    assert_eq!(Preferences::default().theme, ThemePreference::Dark);

    let saved = Preferences {
        theme: ThemePreference::Light,
        ..Preferences::default()
    };
    store.save(&saved).unwrap();
    assert!(file.exists());
    let raw = std::fs::read_to_string(&file).unwrap();
    assert!(raw.contains("\"theme\""));
    assert!(raw.contains("\"light\""));
    assert_eq!(store.load(), saved);

    std::fs::write(&file, "{ not json").unwrap();
    assert_eq!(store.load(), Preferences::default());
}

#[test]
fn app_state_exposes_and_persists_theme_preference() {
    let dir = temp_dir("app-prefs");
    let file = dir.join("preferences.json");
    let make_state = || {
        AppState::with_job_runner_and_gmsh_and_preferences_path(
            Box::new(InlineJobRunner),
            GmshConfig::without_gmsh(),
            &file,
        )
    };

    let mut state = make_state();
    assert_eq!(state.theme_preference(), ThemePreference::Dark);
    assert!(!file.exists());

    state.set_theme_preference(ThemePreference::Light);
    assert_eq!(state.theme_preference(), ThemePreference::Light);
    assert_eq!(
        PreferencesStore::new(&file).load().theme,
        ThemePreference::Light
    );

    let mut reloaded = make_state();
    assert_eq!(reloaded.theme_preference(), ThemePreference::Light);
    reloaded.cycle_theme();
    assert_eq!(reloaded.theme_preference(), ThemePreference::System);
    assert_eq!(
        PreferencesStore::new(&file).load().theme,
        ThemePreference::System
    );

    let mut defaults =
        AppState::with_job_runner_and_gmsh(Box::new(InlineJobRunner), GmshConfig::without_gmsh());
    assert_eq!(defaults.theme_preference(), ThemePreference::Dark);
    defaults.set_theme_preference(ThemePreference::Light);
    assert_eq!(defaults.theme_preference(), ThemePreference::Light);
}

#[test]
fn font_registration_adds_cjk_fallback_and_keeps_monospace_primary() {
    let ctx = egui::Context::default();
    fonts::install(&ctx);
    let definitions = ctx.fonts(|fonts| fonts.definitions().clone());
    assert!(definitions.font_data.contains_key(fonts::CJK_FONT_NAME));
    let proportional = definitions.families.get(&FontFamily::Proportional).unwrap();
    assert_eq!(
        proportional.last().map(String::as_str),
        Some(fonts::CJK_FONT_NAME)
    );
    let monospace = definitions.families.get(&FontFamily::Monospace).unwrap();
    assert_eq!(
        monospace.last().map(String::as_str),
        Some(fonts::CJK_FONT_NAME)
    );
    assert_ne!(
        monospace.first().map(String::as_str),
        Some(fonts::CJK_FONT_NAME)
    );
    assert_eq!(monospace.first().map(String::as_str), Some("Hack"));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Errors,
}

struct ComponentState {
    text: String,
    tab: Tab,
    primary_clicks: usize,
    secondary_clicks: usize,
    danger_clicks: usize,
}

#[test]
fn shared_component_primitives_render_and_interact() {
    let state = ComponentState {
        text: "200e9".to_string(),
        tab: Tab::All,
        primary_clicks: 0,
        secondary_clicks: 0,
        danger_clicks: 0,
    };
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(900.0, 700.0))
        .with_context_setup(|ctx| {
            fonts::install(ctx);
            theme::apply(ctx, ThemePreference::Dark);
        })
        .build_ui_state(
            |ui, state: &mut ComponentState| {
                components::section_heading(ui, "Material");
                components::labeled_text_field(
                    ui,
                    "Young's modulus",
                    Some("Pa"),
                    Some("must be positive"),
                    &mut state.text,
                    "e.g. 200000000000",
                );
                if components::primary_button(ui, "Apply").clicked() {
                    state.primary_clicks += 1;
                }
                if components::secondary_button(ui, "Cancel").clicked() {
                    state.secondary_clicks += 1;
                }
                if components::danger_button(ui, "Delete").clicked() {
                    state.danger_clicks += 1;
                }
                components::badge(ui, "Warning", components::Tone::Warning);
                components::banner(
                    ui,
                    components::Tone::Error,
                    "Blocked",
                    "Material is undefined",
                );
                components::collapsible_section(ui, "advanced", "Advanced", false, |ui| {
                    ui.label("Hidden detail");
                });
                components::filter_tabs(
                    ui,
                    &mut state.tab,
                    &[(Tab::All, "All"), (Tab::Errors, "Errors")],
                );
                ui.label("网格 材料 边界条件");
            },
            state,
        );

    harness.run();
    assert!(harness.query_by_label("Material").is_some());
    assert!(harness.query_by_label("Young's modulus (Pa)").is_some());
    assert!(harness.query_by_label("must be positive").is_some());
    assert!(harness.query_by_label("Warning").is_some());
    assert!(harness.query_by_label("Blocked").is_some());
    assert!(harness.query_by_label("Material is undefined").is_some());
    assert!(harness.query_by_label("Hidden detail").is_none());
    assert!(harness.query_by_label_contains("网格").is_some());

    harness.get_by_label("Apply").click();
    harness.run();
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.get_by_label("Delete").click();
    harness.run();
    harness.get_by_label("Errors").click();
    harness.run();
    harness.get_by_label("Advanced").click();
    harness.run();

    assert_eq!(harness.state().primary_clicks, 1);
    assert_eq!(harness.state().secondary_clicks, 1);
    assert_eq!(harness.state().danger_clicks, 1);
    assert_eq!(harness.state().tab, Tab::Errors);
    assert!(harness.query_by_label("Hidden detail").is_some());
}

#[test]
fn app_ui_applies_selected_theme_and_still_renders_existing_shell() {
    let dir = temp_dir("ui-theme");
    let file = dir.join("preferences.json");
    let mut state = AppState::with_job_runner_and_gmsh_and_preferences_path(
        Box::new(InlineJobRunner),
        GmshConfig::without_gmsh(),
        &file,
    );
    state.set_theme_preference(ThemePreference::Light);
    let mut harness = Harness::builder()
        .with_size(egui::Vec2::new(1280.0, 800.0))
        .build_ui_state(|ui, state| ui::show(state, ui), state);
    harness.run();
    assert_eq!(harness.state().theme_preference(), ThemePreference::Light);
    for label in [
        "Model Outline",
        "分析",
        "流程步骤 Results",
        "Inspector",
        "Diagnostics Drawer",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "existing shell label {label} should render"
        );
    }
}
