//! PowerPoint emission test seams.

use crate::export::measured::{design::DesignInput, ImageBytes};

pub fn build_design<T>(
    input: &DesignInput,
    build: impl for<'package> FnOnce(
        super::package::Package<'package>,
        super::layout::DesignParts<'package>,
    ) -> crate::Result<T>,
) -> crate::Result<T> {
    super::layout::build(input, build)
}

/// Drive the real first-page emitter with a near-limit shape counter.
pub fn emit_first_page_with_shape_id(
    images: &ImageBytes,
    initial: u32,
) -> crate::Result<Result<(), super::slide::SlideEmissionError>> {
    let input = images.emission_input();
    super::layout::build(input.design(), |mut package, parts| {
        let (layout_id, page) = input.pages().next().expect("first page");
        Ok(super::slide::SlideEmitter::default()
            .emit_with_ids(
                &mut package,
                parts.layout(layout_id),
                page,
                &parts.notes_body_reference_xml(),
                super::slide::ShapeIds(initial),
            )
            .map(|_| ()))
    })
}
