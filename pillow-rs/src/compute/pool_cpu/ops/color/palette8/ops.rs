//! P-mode support declaration and architecture selection for Convert and RemapPalette.

pub(crate) use super::convert::SUPPORT as CONVERT_SUPPORT;
// TODO(pillow-rs#3ptb): verify index output, palette metadata, empty input,
// and Default/vector selection receipts in the frozen CPU parity matrix.

use crate::compute::registry::support::{
    ImplementationSupport, InputContract, ModeSupport, OperationId, OperationInputs,
    OutputModeRule, StrategySelection,
};
use crate::compute::{Architecture, ExecutionContext};
use crate::error::PilError;
use crate::raster::{DynamicImage, GrayImage, Mode};

const INPUTS: &[InputContract] = &[
    InputContract::ExactNativeBytes {
        channels: 1,
        overflow_reason: "palette remap image size overflow",
        mismatch_reason: "palette remap input has wrong native byte length",
    },
    super::super::ops::REMAP_PALETTE_DESTINATION_MAP_INPUT,
];
const ARCHITECTURES: [ImplementationSupport; 4] =
    super::super::helpers::strategy::palette_remap_architectures(Mode::ImagePalette8);

pub(crate) const SUPPORT: ModeSupport = ModeSupport::cpu(
    OperationId::RemapPalette,
    Mode::ImagePalette8,
    OutputModeRule::Fixed(Mode::ImagePalette8),
    INPUTS,
    &ARCHITECTURES,
);

pub(crate) struct Prepared<'a> {
    source: &'a GrayImage,
    dest_map: &'a [u8],
    selection: StrategySelection,
}

impl Prepared<'_> {
    // VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    pub(crate) fn selection(&self) -> &StrategySelection {
        &self.selection
    }

    // VERIFY: source=reviewed@2026-12-08; allocation=fallible; parity=pending; benchmark=pending
    #[allow(
        unsafe_code,
        reason = "prepared AVX-512F and SSSE3 selections validate host capability before these leaves are called"
    )]
    pub(crate) fn execute(self) -> Result<DynamicImage, PilError> {
        let bytes = match self.selection.implementation.architecture {
            Architecture::Default => {
                super::default::remap_palette_impl::execute(self.source, self.dest_map)?
            }
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Architecture::Avx512F => {
                // SAFETY: support selection checks host AVX-512F capability.
                unsafe {
                    super::avx512f::remap_palette_impl::execute(
                        self.source.as_raw(),
                        self.dest_map,
                    )?
                }
            }
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Architecture::Ssse3 => {
                // SAFETY: support selection checks the host's SSSE3 capability.
                unsafe {
                    super::ssse3::remap_palette_impl::execute(self.source.as_raw(), self.dest_map)?
                }
            }
            Architecture::Neon => {
                super::neon::remap_palette_impl::execute(self.source.as_raw(), self.dest_map)?
            }
            Architecture::WasmSimd128 => super::wasm_simd128::remap_palette_impl::execute(
                self.source.as_raw(),
                self.dest_map,
            )?,
            _ => {
                return Err(PilError::InternalError(
                    "RemapPalette selected an undeclared P architecture".into(),
                ));
            }
        };
        super::super::helpers::remap_palette::palette_image(
            self.source.width(),
            self.source.height(),
            bytes,
        )
    }
}

// VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
pub(crate) fn prepare<'a>(
    input: OperationInputs<'a>,
    dest_map: &'a [u8],
    ctx: &ExecutionContext,
) -> Result<Prepared<'a>, PilError> {
    let DynamicImage::ImagePalette8(source) = input.image else {
        return Err(PilError::InternalError(
            "P RemapPalette support received another raster mode".into(),
        ));
    };
    let selection = super::super::helpers::strategy::select(SUPPORT, input, ctx)?;
    Ok(Prepared {
        source,
        dest_map,
        selection,
    })
}
