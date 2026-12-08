//! Editable Keynote package construction.
//!
//! Task 1 exposes only a feature-gated probe. The production entry point will
//! consume sealed capture output when the content emitters are complete.

#[cfg(any(test, feature = "keyx-test-support"))]
mod model;
#[cfg(any(test, feature = "keyx-test-support"))]
mod package;

#[cfg(feature = "keyx-test-support")]
#[doc(hidden)]
pub mod test_support;
