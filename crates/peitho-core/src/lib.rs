#![allow(clippy::result_large_err)]

pub mod check;
pub mod code_images;
pub mod domain;
mod embed_card;
mod emphasis;
pub mod error;
pub mod export;
#[cfg(test)]
#[path = "../tests/support/export_measure.rs"]
mod export_measure_test_support;
mod fence_info;
mod generic_oembed;
mod hash;
pub mod highlight;
mod image_orientation;
pub mod include;
mod json;
pub mod keyx;
pub mod layout;
pub mod manifest;
pub mod mapping;
pub mod math;
pub mod notes;
pub mod notes_edit;
pub mod parser;
pub mod phase;
mod plain;
pub mod pptx;
pub mod present_config;
pub mod rehearsal;
pub mod render;
pub(crate) mod slide_compare;
pub mod slide_edit;
pub mod slide_source;
pub mod sync;
pub mod theme;

pub const CODE_IMAGES_CACHE_DIR: &str = ".peitho/code-images-cache";
pub const EMBEDS_CACHE_DIR: &str = ".peitho/embeds-cache";
pub const MAX_OEMBED_RESPONSE_BYTES: usize = 1024 * 1024;
pub const MAX_OEMBED_DISCOVERY_PAGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_OEMBED_THUMBNAIL_BYTES: usize = 8 * 1024 * 1024;

pub use check::check_deck;
pub use code_images::parse_deck_and_transform;
pub use domain::{AspectRatio, RawImagePath, ResolvedImageAsset, ResolvedImagePath};
pub use embed_card::builtin_oembed_request_url;
pub use error::{BuildError, Result};
pub use hash::short_sha256_hex;
pub use layout::{
    describe_layouts, parse_layout, Layout, LayoutAssetRef, LayoutAssets, LayoutSummary, Layouts,
    SlotSummary,
};
pub use manifest::{
    build_manifest, fragment_src, manifest_json, Manifest, ManifestImage, ManifestSection,
    ManifestSlide, ManifestSlideText,
};
pub use mapping::{
    dispatch_by_convention, explain_dispatch, map_by_convention, Candidate, CandidateOutcome,
    DispatchResult, DispatchTrace,
};
pub use math::{MathAssets, MathFontAsset};
pub use notes::{notes_json, Notes};
pub use parser::{
    parse_deck, parse_frontmatter, referenced_image_paths, Audience, ParsedFrontmatter,
    UntransformedDeck,
};
pub use phase::{
    require_checked_for_render, resolve_image_paths, AssetPath, Checked, Deck, DeckLang,
    ImageRequest, Mapped, Rendered, StylesheetImportReason, UnavailableStylesheetImports,
};
pub use present_config::{present_config_json, PresentConfig};
pub use rehearsal::{
    rehearsal_record_json, RehearsalAudio, RehearsalRecord, RehearsalRecordV1, RehearsalRecordV2,
    RehearsalSection, RehearsalSlideEntry, RehearsalSnapshot,
};
pub use render::{
    find_private_annotation, render_deck, render_distribution_index, render_lint_document,
    render_pdf_document, render_present_index, render_presenter_index, render_preview_error_index,
    render_preview_index, render_remote_index, render_scroll_document,
    render_slide_capture_document, EditAnnotations, PrivateAnnotationHit, ScrollOg,
    EDIT_COMMENT_PREFIX,
};
pub use slide_source::{slide_sources_json, SlideSources};
pub use theme::{build_theme_css, theme_fonts, CssFile, OverrideKeys, ThemeCss, ThemeFontAsset};

#[cfg(not(test))]
pub use render::render_export_measure_document;

// Keep the existing attested capture unit test's call unchanged. Production
// callers must supply the deck-bound check result to the renderer.
#[cfg(test)]
fn render_export_measure_document(deck: &Deck<Rendered>) -> Result<String> {
    render::render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true))
}

/// ```compile_fail
/// use peitho_core::*;
///
/// fn raw_checked_deck_cannot_render(deck: Deck<Checked<RawImagePath>>) {
///     let _ = render_deck(
///         deck,
///         &highlight::Highlighter::defaults(),
///         ThemeCss::new(String::new()),
///         EditAnnotations::Off,
///         &LayoutAssets::default(),
///     );
/// }
/// ```
pub fn render_deck_requires_resolved_image_paths() {}
