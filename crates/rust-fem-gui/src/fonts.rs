//! Embedded CJK font fallback for the Pre/Post UI.
//!
//! Noto Sans SC is bundled under `assets/fonts/` (SIL Open Font License 1.1,
//! see `assets/fonts/OFL.txt`) and registered at the end of both the
//! proportional and monospace fallback chains so ASCII text and IDs keep the
//! default proportional / monospace fonts while Chinese glyphs resolve to Noto.

use egui::{Context, FontData, FontFamily, FontInsert, FontPriority, InsertFontFamily};

pub const CJK_FONT_NAME: &str = "NotoSansSC";
pub const CJK_FONT_ATTRIBUTION: &str =
    "Noto Sans SC (SIL Open Font License 1.1), see assets/fonts/OFL.txt";

static CJK_FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/NotoSansSC-VF.ttf");

/// Register the bundled CJK font as a lowest-priority fallback on `ctx`.
///
/// Idempotent: repeat calls are ignored once the font name is installed.
pub fn install(ctx: &Context) {
    ctx.add_font(FontInsert::new(
        CJK_FONT_NAME,
        FontData::from_static(CJK_FONT_BYTES),
        vec![
            InsertFontFamily {
                family: FontFamily::Proportional,
                priority: FontPriority::Lowest,
            },
            InsertFontFamily {
                family: FontFamily::Monospace,
                priority: FontPriority::Lowest,
            },
        ],
    ));
}
