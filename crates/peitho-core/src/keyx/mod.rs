//! Editable Keynote package construction.
//!
//! Feature-gated probes assemble the completed emitters. The production entry point will
//! consume sealed capture output when the content emitters are complete.

mod diagnostic;

#[cfg_attr(not(feature = "keyx-test-support"), allow(dead_code))]
mod media;

// Remove these dead-code allowances when the export command uses these modules.
#[cfg_attr(not(feature = "keyx-test-support"), allow(dead_code))]
mod layout;

#[cfg_attr(not(feature = "keyx-test-support"), allow(dead_code))]
mod model;
#[cfg_attr(not(feature = "keyx-test-support"), allow(dead_code))]
mod package;
#[cfg_attr(not(feature = "keyx-test-support"), allow(dead_code))]
mod slide;
#[cfg_attr(not(feature = "keyx-test-support"), allow(dead_code))]
mod text;

#[cfg(feature = "keyx-test-support")]
#[doc(hidden)]
pub mod test_support;
