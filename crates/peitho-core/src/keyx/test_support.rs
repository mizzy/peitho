//! Raw package construction for probes, unavailable in production builds.

pub use super::model::{FramePt, InvalidValue, ParagraphStyle, RgbColor, SizePt, TextLayout};
pub use super::package::{
    DataRef, LayoutRef, MediaKind, Package, PackageError, ParagraphPreset, PlaceholderRef,
    PresetRef, SlideWriter, TextboxPreset,
};
