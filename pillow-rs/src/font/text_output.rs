use super::{
    FontMaskAndOffset, FontTextRef, FreeTypeFont, ImageFontTextInput, ImageFontTextOptions,
    PilError, imagingft, pillow_bytes_to_text,
};
impl FreeTypeFont {
    /// Return Pillow's public text bounding box.
    pub fn getbbox(&self, text: &str) -> Result<(i32, i32, i32, i32), PilError> {
        imagingft::getbbox(self, text)
    }

    /// Return Pillow's public text bounding box for a Python `bytes` text argument.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getbbox_bytes(&self, text: &[u8]) -> Result<(i32, i32, i32, i32), PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getbbox(&text)
    }

    /// Return Pillow's public text bounding box using optional layout arguments.
    pub fn getbbox_with_options(
        &self,
        text: &str,
        options: &ImageFontTextOptions,
    ) -> Result<(f32, f32, f32, f32), PilError> {
        self.getbbox_text_with_options(FontTextRef::String(text), options)
    }

    pub(crate) fn getbbox_text_with_options(
        &self,
        text: FontTextRef<'_>,
        options: &ImageFontTextOptions,
    ) -> Result<(f32, f32, f32, f32), PilError> {
        if options.uses_default_layout() {
            return imagingft::getbbox_text(self, text).map(|(left, top, right, bottom)| {
                (left as f32, top as f32, right as f32, bottom as f32)
            });
        }
        imagingft::getbbox_text_with_options(self, text, options)
    }

    /// Return Pillow's public text bounding box for byte text using optional layout arguments.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getbbox_bytes_with_options(
        &self,
        text: &[u8],
        options: &ImageFontTextOptions,
    ) -> Result<(f32, f32, f32, f32), PilError> {
        if options.uses_default_layout() {
            return self.getbbox_bytes(text).map(|(left, top, right, bottom)| {
                (left as f32, top as f32, right as f32, bottom as f32)
            });
        }
        let text = pillow_bytes_to_text(text)?;
        self.getbbox_with_options(&text, options)
    }

    /// Return a text bounding box after applying Pillow's text-input rules.
    pub fn getbbox_input_with_options(
        &self,
        text: ImageFontTextInput,
        options: &ImageFontTextOptions,
    ) -> Result<(f32, f32, f32, f32), PilError> {
        let text = match text {
            ImageFontTextInput::InvalidType => return invalid_text_after_layout_check(options),
            text => text.into_font_text()?,
        };
        self.getbbox_text_with_options(text.as_ref(), options)
    }

    /// Return text length after applying Pillow's text-input rules.
    // VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    pub fn getlength_input_with_options(
        &self,
        text: ImageFontTextInput,
        options: &ImageFontTextOptions,
    ) -> Result<f64, PilError> {
        let text = match text {
            ImageFontTextInput::InvalidType => return invalid_text_after_layout_check(options),
            text => text.into_font_text()?,
        };
        self.getlength_text_with_options(text.as_ref(), options)
    }

    // VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    pub(crate) fn getlength_text_with_options(
        &self,
        text: FontTextRef<'_>,
        options: &ImageFontTextOptions,
    ) -> Result<f64, PilError> {
        imagingft::getlength_text_with_options(self, text, options)
    }

    /// Render a mask after applying Pillow's text-input rules.
    pub fn getmask_input_with_options(
        &self,
        text: ImageFontTextInput,
        options: &ImageFontTextOptions,
    ) -> Result<(u32, u32, Vec<u8>), PilError> {
        let text = match text {
            ImageFontTextInput::InvalidType => return invalid_text_after_layout_check(options),
            text => text.into_font_text()?,
        };
        self.getmask_text_with_options(text.as_ref(), options)
    }

    pub(crate) fn getmask_text_with_options(
        &self,
        text: FontTextRef<'_>,
        options: &ImageFontTextOptions,
    ) -> Result<(u32, u32, Vec<u8>), PilError> {
        imagingft::getmask_text_with_options(self, text, options)
    }

    /// Render a mask with offset after applying Pillow's text-input rules.
    pub fn getmask2_input_with_options(
        &self,
        text: ImageFontTextInput,
        options: &ImageFontTextOptions,
    ) -> Result<FontMaskAndOffset, PilError> {
        let text = match text {
            ImageFontTextInput::InvalidType => return invalid_text_after_layout_check(options),
            text => text.into_font_text()?,
        };
        self.getmask2_text_with_options(text.as_ref(), options)
    }

    pub(crate) fn getmask2_text_with_options(
        &self,
        text: FontTextRef<'_>,
        options: &ImageFontTextOptions,
    ) -> Result<FontMaskAndOffset, PilError> {
        imagingft::getmask2_text_with_options(self, text, options)
    }

    /// Return Pillow's public binary-mode text bounding box.
    #[cfg(feature = "test-api")]
    pub fn getbbox_binary(&self, text: &str) -> Result<(i32, i32, i32, i32), PilError> {
        imagingft::getbbox_binary(self, text)
    }

    /// Return Pillow's public binary-mode text bounding box for byte text.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    #[cfg(feature = "test-api")]
    pub fn getbbox_binary_bytes(&self, text: &[u8]) -> Result<(i32, i32, i32, i32), PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getbbox_binary(&text)
    }

    /// Return Pillow's public `getmask2` mask and offset tuple.
    pub fn getmask2(&self, text: &str) -> Result<FontMaskAndOffset, PilError> {
        imagingft::getmask2(self, text)
    }

    /// Return Pillow's public `getmask2` mask and offset tuple for byte text.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getmask2_bytes(&self, text: &[u8]) -> Result<FontMaskAndOffset, PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getmask2(&text)
    }

    /// Return Pillow's public `getmask2` result using optional render arguments.
    pub fn getmask2_with_options(
        &self,
        text: &str,
        options: &ImageFontTextOptions,
    ) -> Result<FontMaskAndOffset, PilError> {
        self.getmask2_text_with_options(FontTextRef::String(text), options)
    }

    /// Return Pillow's public `getmask2` result for byte text using optional render arguments.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getmask2_bytes_with_options(
        &self,
        text: &[u8],
        options: &ImageFontTextOptions,
    ) -> Result<FontMaskAndOffset, PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getmask2_text_with_options(FontTextRef::String(&text), options)
    }

    /// `getmask2` variant with Pillow's fractional start parameter.
    pub fn getmask2_with_start(
        &self,
        text: &str,
        start: (f64, f64),
    ) -> Result<FontMaskAndOffset, PilError> {
        imagingft::getmask2_text_with_start(self, FontTextRef::String(text), start)
    }

    /// `getmask2` byte-text variant with Pillow's fractional start parameter.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub fn getmask2_bytes_with_start(
        &self,
        text: &[u8],
        start: (f64, f64),
    ) -> Result<FontMaskAndOffset, PilError> {
        let text = pillow_bytes_to_text(text)?;
        self.getmask2_with_start(&text, start)
    }

    /// Return a transposed Pillow-compatible grayscale text mask.
    pub fn get_transposed_mask(
        &self,
        text: &str,
        orientation: Option<&str>,
    ) -> Result<(u32, u32, Vec<u8>), PilError> {
        imagingft::get_transposed_mask(self, text, orientation)
    }

    /// Return a transposed mask after applying Pillow's text-input rules.
    pub fn get_transposed_mask_input(
        &self,
        text: ImageFontTextInput,
        orientation: Option<&str>,
    ) -> Result<(u32, u32, Vec<u8>), PilError> {
        let text = match text {
            ImageFontTextInput::InvalidType => {
                return Err(PilError::TypeError("expected string or bytes".into()));
            }
            text => text.into_font_text()?,
        };
        imagingft::get_transposed_mask_text(self, text.as_ref(), orientation)
    }

    /// Return Pillow-compatible binary-mode RGBA text rendering.
    #[cfg(feature = "test-api")]
    pub fn render_text_binary(
        &self,
        text: &str,
        fill: (u8, u8, u8, u8),
        spacing: f32,
    ) -> Result<(u32, u32, Vec<u8>), PilError> {
        imagingft::render_text_binary(self, text, fill, spacing)
    }
}

fn invalid_text_after_layout_check<T>(options: &ImageFontTextOptions) -> Result<T, PilError> {
    imagingft::validate_basic_layout_options(options)?;
    Err(PilError::TypeError("expected string or bytes".into()))
}
