use crate::compute::registry::support::{OperationId, StrategyGuard, StrategySelection};
use crate::compute::{Architecture, Backend};
use crate::error::PilError;
use crate::raster::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DrawLayout {
    pub(super) mode: Mode,
    pub(super) channels: usize,
    avx512f_token: Option<Avx512FToken>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::compute::pool_cpu::ops::draw::helpers::simd) struct Avx512FToken(());

impl DrawLayout {
    // VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    pub(super) const fn new(mode: Mode, channels: usize) -> Self {
        Self {
            mode,
            channels,
            avx512f_token: None,
        }
    }

    // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
    pub(super) fn select_avx512f(
        mut self,
        selection: &StrategySelection,
    ) -> Result<Self, PilError> {
        let implementation = selection.implementation;
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        let available = selection.selects_available_architecture(Architecture::Avx512F);
        #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
        let available = false;
        if implementation.operation != OperationId::Draw
            || implementation.mode != self.mode
            || implementation.backend != Backend::Cpu
            || implementation.architecture != Architecture::Avx512F
            || selection.requested_backend != Backend::Cpu
            || selection.requested_architecture != Architecture::Avx512F
            || selection.guard != StrategyGuard::DrawAvx512Spans
            || !available
        {
            return Err(PilError::InternalError(
                "Draw AVX-512F received an ineligible strategy selection".into(),
            ));
        }
        self.avx512f_token = Some(Avx512FToken(()));
        Ok(self)
    }

    // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
    pub(super) const fn avx512f_token(self) -> Option<Avx512FToken> {
        self.avx512f_token
    }
}

// VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
pub(super) fn layout_for_mode(mode: Mode) -> Option<DrawLayout> {
    let channels = match mode {
        Mode::One | Mode::ImageLuma8 | Mode::ImagePalette8 => 1,
        Mode::ImageLumaA8 | Mode::ImageLaPremultiplied8 | Mode::ImagePaletteAlpha8 => 2,
        Mode::ImageRgb8 | Mode::ImageYCbCr8 | Mode::ImageLab8 | Mode::ImageHsv8 => 3,
        Mode::ImageRgba8
        | Mode::ImageRgbPremultiplied8
        | Mode::ImageRgbx8
        | Mode::ImageCmyk8
        | Mode::ImageI32
        | Mode::ImageF32 => 4,
        Mode::ImageI16
        | Mode::ImageI16L
        | Mode::ImageI16B
        | Mode::ImageI16N
        | Mode::ImageLumaA16
        | Mode::ImageRgb16
        | Mode::ImageRgba16
        | Mode::ImageRgb32F
        | Mode::ImageRgba32F => return None,
    };
    Some(DrawLayout::new(mode, channels))
}
