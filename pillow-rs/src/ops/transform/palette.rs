use super::TransformPaletteAction;
use super::public::{PreparedTransformOutput, TransformMeshAccumulator};
use crate::compute::ExecutionContext;
use crate::error::PilError;
use crate::image::Image;

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
fn apply_palette_action(
    image: &mut Image,
    context: ExecutionContext,
    action: TransformPaletteAction<'_>,
) -> Result<(), PilError> {
    let pinned_backend = image.backend();
    match action {
        TransformPaletteAction::Attach {
            data,
            rawmode,
            model,
        } => match model {
            Some(model) => image.attach_palette_with_model_and_execution_context(
                data,
                model,
                rawmode,
                pinned_backend,
                context,
            ),
            None => {
                image.attach_palette_with_execution_context(data, rawmode, pinned_backend, context)
            }
        },
        TransformPaletteAction::CommitAlpha => {
            image.commit_palette_alpha_with_execution_context(pinned_backend, context)
        }
        TransformPaletteAction::PutAlpha { index, alpha } => {
            image.putpalettealpha_with_execution_context(index, alpha, pinned_backend, context)
        }
        TransformPaletteAction::PutAlphas(values) => {
            image.putpalettealphas_with_execution_context(values, pinned_backend, context)
        }
    }
}

impl PreparedTransformOutput {
    /// Applies wrapper palette realization using the prepared execution route.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn apply_palette_action(
        &mut self,
        action: TransformPaletteAction<'_>,
    ) -> Result<(), PilError> {
        apply_palette_action(&mut self.output, self.context, action)
    }

    /// Reads the output palette after a wrapper palette commit.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn palette_with_input(&self, rawmode: &str) -> Result<Option<Vec<u8>>, PilError> {
        self.output.getpalette_with_input(Some(rawmode))
    }
}

impl TransformMeshAccumulator {
    /// Applies wrapper palette realization using the prepared execution route.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn apply_palette_action(
        &mut self,
        action: TransformPaletteAction<'_>,
    ) -> Result<(), PilError> {
        apply_palette_action(&mut self.output, self.context, action)
    }

    /// Reads the output palette after a wrapper palette commit.
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    #[doc(hidden)]
    pub fn palette_with_input(&self, rawmode: &str) -> Result<Option<Vec<u8>>, PilError> {
        self.output.getpalette_with_input(Some(rawmode))
    }
}
