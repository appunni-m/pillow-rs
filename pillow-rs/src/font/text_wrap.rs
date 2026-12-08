use super::text_layout::multiline_text_positions;
use super::{
    FreeTypeFont, ImageFontTextInput, ImageFontTextOptions, ImageFontTextScaling,
    ImageFontTextWrapCallbacks, ImageFontTextWrapResult, ImageFontTextWrapWidthCheck,
};
use crate::checked_dims::{try_copy_slice, try_vec_with_capacity};
use crate::error::PilError;
use crate::raster::Mode;

enum WrapUnit {
    Unicode(String),
    // Keep Python code points intact, including lone surrogates. Standard
    // FreeType, Draw, multiline, Text.wrap, instance-level font metrics, and
    // subclass `_get_bbox`, `_split`, and `_get_fontmode` hooks are covered by
    // CPU parity.
    Codepoints(Vec<u32>),
    Bytes(Vec<u8>),
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn try_copy_string(value: &str) -> Result<String, PilError> {
    let mut copied = String::new();
    copied
        .try_reserve_exact(value.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    copied.push_str(value);
    Ok(copied)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn try_clone_text_input(input: &ImageFontTextInput) -> Result<ImageFontTextInput, PilError> {
    match input {
        ImageFontTextInput::Text(text) => Ok(ImageFontTextInput::Text(try_copy_string(text)?)),
        ImageFontTextInput::TextCodepoints(codepoints) => Ok(ImageFontTextInput::TextCodepoints(
            try_copy_slice(codepoints)?,
        )),
        ImageFontTextInput::Bytes(bytes) => Ok(ImageFontTextInput::Bytes(try_copy_slice(bytes)?)),
        ImageFontTextInput::InvalidType => Ok(ImageFontTextInput::InvalidType),
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn try_clone_wrap_unit(unit: &WrapUnit) -> Result<WrapUnit, PilError> {
    match unit {
        WrapUnit::Unicode(text) => Ok(WrapUnit::Unicode(try_copy_string(text)?)),
        WrapUnit::Codepoints(codepoints) => Ok(WrapUnit::Codepoints(try_copy_slice(codepoints)?)),
        WrapUnit::Bytes(bytes) => Ok(WrapUnit::Bytes(try_copy_slice(bytes)?)),
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn try_push_wrap_unit(units: &mut Vec<WrapUnit>, unit: WrapUnit) -> Result<(), PilError> {
    units
        .try_reserve(1)
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    units.push(unit);
    Ok(())
}

impl WrapUnit {
    fn from_input(input: ImageFontTextInput) -> Result<Self, PilError> {
        match input {
            ImageFontTextInput::Text(text) => Ok(Self::Unicode(text)),
            ImageFontTextInput::TextCodepoints(text) => Ok(Self::Codepoints(text)),
            ImageFontTextInput::Bytes(bytes) => Ok(Self::Bytes(bytes)),
            ImageFontTextInput::InvalidType => {
                Err(PilError::TypeError("expected string or bytes".into()))
            }
        }
    }

    fn empty_like(&self) -> Self {
        match self {
            Self::Unicode(_) => Self::Unicode(String::new()),
            Self::Codepoints(_) => Self::Codepoints(Vec::new()),
            Self::Bytes(_) => Self::Bytes(Vec::new()),
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Unicode(text) => text.chars().count(),
            Self::Codepoints(codepoints) => codepoints.len(),
            Self::Bytes(bytes) => bytes.len(),
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Unicode(text) => text.is_empty(),
            Self::Codepoints(codepoints) => codepoints.is_empty(),
            Self::Bytes(bytes) => bytes.is_empty(),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn concatenate(&self, other: &Self) -> Result<Self, PilError> {
        match (self, other) {
            (Self::Unicode(left), Self::Unicode(right)) => {
                let capacity = left
                    .len()
                    .checked_add(right.len())
                    .ok_or_else(|| PilError::MemoryError("text wrap line size overflows".into()))?;
                let mut joined = String::new();
                joined
                    .try_reserve_exact(capacity)
                    .map_err(|error| PilError::MemoryError(error.to_string()))?;
                joined.push_str(left);
                joined.push_str(right);
                Ok(Self::Unicode(joined))
            }
            (Self::Codepoints(left), Self::Codepoints(right)) => {
                let capacity = left
                    .len()
                    .checked_add(right.len())
                    .ok_or_else(|| PilError::MemoryError("text wrap line size overflows".into()))?;
                let mut joined = try_vec_with_capacity(capacity)?;
                joined.extend_from_slice(left);
                joined.extend_from_slice(right);
                Ok(Self::Codepoints(joined))
            }
            (Self::Bytes(left), Self::Bytes(right)) => {
                let capacity = left
                    .len()
                    .checked_add(right.len())
                    .ok_or_else(|| PilError::MemoryError("text wrap line size overflows".into()))?;
                let mut joined = try_vec_with_capacity(capacity)?;
                joined.extend_from_slice(left);
                joined.extend_from_slice(right);
                Ok(Self::Bytes(joined))
            }
            _ => unreachable!("wrap tokens keep the source text representation"),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn strip_prefix(&self, prefix: &Self) -> Result<Self, PilError> {
        match (self, prefix) {
            (Self::Unicode(text), Self::Unicode(prefix)) => {
                let byte_offset = text
                    .char_indices()
                    .nth(prefix.len())
                    .map_or(text.len(), |(offset, _)| offset);
                Ok(Self::Unicode(try_copy_string(&text[byte_offset..])?))
            }
            (Self::Codepoints(text), Self::Codepoints(prefix)) => Ok(Self::Codepoints(
                try_copy_slice(text.get(prefix.len()..).unwrap_or_default())?,
            )),
            (Self::Bytes(bytes), Self::Bytes(prefix)) => Ok(Self::Bytes(try_copy_slice(
                bytes.get(prefix.len()..).unwrap_or_default(),
            )?)),
            _ => unreachable!("wrap tokens keep the source text representation"),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn trim_start(&self) -> Result<Self, PilError> {
        match self {
            Self::Unicode(text) => {
                let byte_offset = text
                    .char_indices()
                    .find(|&(_, character)| !is_python_whitespace(character))
                    .map_or(text.len(), |(offset, _)| offset);
                Ok(Self::Unicode(try_copy_string(&text[byte_offset..])?))
            }
            Self::Codepoints(codepoints) => {
                let mut start = 0;
                while start < codepoints.len() {
                    let character = codepoint_char(codepoints[start]);
                    if !is_python_whitespace(character) {
                        break;
                    }
                    start += 1;
                }
                Ok(Self::Codepoints(try_copy_slice(&codepoints[start..])?))
            }
            Self::Bytes(bytes) => {
                let start = bytes
                    .iter()
                    .position(|byte| !is_byte_whitespace(*byte))
                    .unwrap_or(bytes.len());
                Ok(Self::Bytes(try_copy_slice(&bytes[start..])?))
            }
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn leading_newlines(&self) -> Result<Vec<Self>, PilError> {
        match self {
            Self::Unicode(text) => unicode_leading_newlines(text),
            Self::Codepoints(codepoints) => codepoint_leading_newlines(codepoints),
            Self::Bytes(bytes) => byte_leading_newlines(bytes),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn suffix_from(&self, position: usize) -> Result<Self, PilError> {
        match self {
            Self::Unicode(text) => {
                let byte_offset = text
                    .char_indices()
                    .nth(position)
                    .map_or(text.len(), |(offset, _)| offset);
                Ok(Self::Unicode(try_copy_string(&text[byte_offset..])?))
            }
            Self::Codepoints(codepoints) => Ok(Self::Codepoints(try_copy_slice(
                codepoints.get(position..).unwrap_or_default(),
            )?)),
            Self::Bytes(bytes) => Ok(Self::Bytes(try_copy_slice(
                bytes.get(position..).unwrap_or_default(),
            )?)),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn as_input(&self) -> Result<ImageFontTextInput, PilError> {
        match self {
            Self::Unicode(text) => Ok(ImageFontTextInput::Text(try_copy_string(text)?)),
            Self::Codepoints(text) => Ok(ImageFontTextInput::TextCodepoints(try_copy_slice(text)?)),
            Self::Bytes(bytes) => Ok(ImageFontTextInput::Bytes(try_copy_slice(bytes)?)),
        }
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn tokens(&self) -> Result<Vec<Self>, PilError> {
        match self {
            Self::Unicode(text) => unicode_word_tokens(text),
            Self::Codepoints(codepoints) => codepoint_word_tokens(codepoints),
            Self::Bytes(bytes) => byte_word_tokens(bytes),
        }
    }
}

struct WrapState<'a, C> {
    callbacks: &'a mut C,
    has_height: bool,
    lines: Vec<WrapUnit>,
    position: usize,
    offset: usize,
}

struct NativeWrapCallbacks<'a> {
    base_font: &'a FreeTypeFont,
    variant_font: Option<FreeTypeFont>,
    mode: Mode,
    width: f64,
    height: Option<f64>,
    spacing: f64,
    stroke_width: f32,
    embedded_color: bool,
    scaling: Option<ImageFontTextScaling>,
}

impl<C: ImageFontTextWrapCallbacks> WrapState<'_, C> {
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn add_line(&mut self, line: &WrapUnit) -> Result<bool, C::Error> {
        if self.has_height {
            let candidate_len =
                self.lines.len().checked_add(1).ok_or_else(|| {
                    PilError::MemoryError("text wrap line count overflows".into())
                })?;
            let mut candidate = try_vec_with_capacity(candidate_len).map_err(C::Error::from)?;
            for existing in &self.lines {
                candidate.push(existing.as_input().map_err(C::Error::from)?);
            }
            let last_line = line.as_input().map_err(C::Error::from)?;
            candidate.push(try_clone_text_input(&last_line).map_err(C::Error::from)?);
            if !self.callbacks.height_fits(&candidate, &last_line)? {
                return Ok(false);
            }
        }

        self.lines
            .try_reserve(1)
            .map_err(|error| C::Error::from(PilError::MemoryError(error.to_string())))?;
        self.lines
            .push(try_clone_wrap_unit(line).map_err(C::Error::from)?);
        self.position += line.len() + self.offset;
        self.offset = 0;
        Ok(true)
    }
}

impl NativeWrapCallbacks<'_> {
    fn metric_font(&self) -> &FreeTypeFont {
        self.variant_font.as_ref().unwrap_or(self.base_font)
    }

    fn bbox_options(&self) -> ImageFontTextOptions {
        let font_mode = super::text_layout::text_layout_font_mode(self.mode, self.embedded_color);
        ImageFontTextOptions {
            mode: Some(font_mode),
            stroke_width: self.stroke_width,
            ..ImageFontTextOptions::default()
        }
    }

    fn variant(&mut self, size: i64) -> Result<(), PilError> {
        self.variant_font = Some(self.base_font.font_variant(Some(size as f32))?);
        Ok(())
    }
}

impl ImageFontTextWrapCallbacks for NativeWrapCallbacks<'_> {
    type Error = PilError;

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn width_check(
        &mut self,
        text: &ImageFontTextInput,
        check: ImageFontTextWrapWidthCheck,
    ) -> Result<bool, Self::Error> {
        let bbox = self
            .metric_font()
            .getbbox_input_with_options(try_clone_text_input(text)?, &self.bbox_options())?;
        Ok(match check {
            ImageFontTextWrapWidthCheck::Fits => f64::from(bbox.2) <= self.width,
            ImageFontTextWrapWidthCheck::Exceeds => f64::from(bbox.2) > self.width,
        })
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    fn height_fits(
        &mut self,
        lines: &[ImageFontTextInput],
        last_line: &ImageFontTextInput,
    ) -> Result<bool, Self::Error> {
        let height = self
            .height
            .ok_or_else(|| PilError::InternalError("missing text wrap height".into()))?;
        let mut owned_lines = try_vec_with_capacity(lines.len())?;
        for line in lines {
            owned_lines.push(try_clone_text_input(line)?.into_font_text()?);
        }
        let mut candidate = try_vec_with_capacity(owned_lines.len())?;
        candidate.extend(owned_lines.iter().map(super::FontText::as_ref));
        let mut align = String::new();
        align
            .try_reserve_exact(4)
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        align.push_str("left");
        let options = ImageFontTextOptions {
            embedded_color: self.embedded_color,
            stroke_width: self.stroke_width,
            align: Some(align),
            ..ImageFontTextOptions::default()
        };
        let positions = multiline_text_positions(
            0.0,
            0.0,
            &candidate,
            self.base_font,
            self.spacing,
            &options,
            self.mode,
        )?;
        let last_line_y = positions
            .last()
            .map(|position| position.y)
            .ok_or_else(|| PilError::InternalError("text wrap produced no line".into()))?;
        let bbox = self
            .metric_font()
            .getbbox_input_with_options(try_clone_text_input(last_line)?, &self.bbox_options())?;
        Ok(last_line_y + f64::from(bbox.3) <= height)
    }

    fn has_remaining_text(
        &mut self,
        remaining: &ImageFontTextInput,
        _consumed: usize,
        _wrap_id: u64,
    ) -> Result<bool, Self::Error> {
        Ok(remaining_text_is_nonempty(remaining))
    }

    fn scaling_is_shrink(&mut self) -> Result<bool, Self::Error> {
        Ok(matches!(
            self.scaling,
            Some(ImageFontTextScaling::Shrink { .. })
        ))
    }

    fn initial_size(&mut self, round_up: bool) -> Result<i64, Self::Error> {
        let size = f64::from(self.base_font.font_size());
        let rounded = if round_up { size.ceil() } else { size.floor() };
        i64::try_from(rounded as i128)
            .map_err(|_| PilError::OverflowError("font size is outside the integer range".into()))
    }

    fn shrink_limit_reached(&mut self, size: i64) -> Result<bool, Self::Error> {
        let Some(ImageFontTextScaling::Shrink { limit }) = self.scaling else {
            return Ok(false);
        };
        let minimum = if 1.0 > limit { 1.0 } else { limit };
        Ok(size as f64 == minimum)
    }

    fn grow_limit_reached(&mut self, size: i64) -> Result<bool, Self::Error> {
        let Some(ImageFontTextScaling::Grow { limit }) = self.scaling else {
            return Ok(false);
        };
        Ok(size as f64 == limit)
    }

    fn font_variant(&mut self, size: i64) -> Result<(), Self::Error> {
        self.variant(size)
    }

    fn restore_font(&mut self, size: i64) -> Result<(), Self::Error> {
        if size as f64 != f64::from(self.base_font.font_size()) {
            self.variant(size)?;
        } else {
            self.variant_font = None;
        }
        Ok(())
    }
}

/// Wrap Unicode or byte ImageText text using Pillow's ImageText rules.
#[allow(clippy::too_many_arguments)]
pub(crate) fn wrap_text(
    font: &FreeTypeFont,
    mode: Mode,
    text: ImageFontTextInput,
    width: f64,
    height: Option<f64>,
    spacing: f64,
    stroke_width: f32,
    embedded_color: bool,
) -> Result<ImageFontTextWrapResult, PilError> {
    let mut callbacks = NativeWrapCallbacks {
        base_font: font,
        variant_font: None,
        mode,
        width,
        height,
        spacing,
        stroke_width,
        embedded_color,
        scaling: None,
    };
    wrap_with_callbacks(&mut callbacks, text, height.is_some(), false)?
        .ok_or_else(|| PilError::InternalError("unscaled text wrap returned no result".into()))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn wrap_text_scaled(
    font: &FreeTypeFont,
    mode: Mode,
    text: ImageFontTextInput,
    width: f64,
    height: f64,
    spacing: f64,
    stroke_width: f32,
    embedded_color: bool,
    scaling: ImageFontTextScaling,
) -> Result<Option<(ImageFontTextWrapResult, Option<FreeTypeFont>)>, PilError> {
    let mut callbacks = NativeWrapCallbacks {
        base_font: font,
        variant_font: None,
        mode,
        width,
        height: Some(height),
        spacing,
        stroke_width,
        embedded_color,
        scaling: Some(scaling),
    };
    let result = wrap_with_callbacks(&mut callbacks, text, true, true)?;
    Ok(result.map(|result| (result, callbacks.variant_font.take())))
}

pub(crate) fn wrap_with_callbacks<C: ImageFontTextWrapCallbacks>(
    callbacks: &mut C,
    text: ImageFontTextInput,
    has_height: bool,
    has_scaling: bool,
) -> Result<Option<ImageFontTextWrapResult>, C::Error> {
    let text = WrapUnit::from_input(text).map_err(C::Error::from)?;
    let initial = wrap_once(callbacks, &text, has_height, has_scaling, 0)?;
    if !has_scaling {
        return Ok(Some(initial));
    }

    let mut next_wrap_id = 1_u64;
    if callbacks.scaling_is_shrink()? {
        shrink_with_callbacks(callbacks, &text, initial, has_height, &mut next_wrap_id)
    } else {
        grow_with_callbacks(callbacks, &text, initial, has_height, &mut next_wrap_id)
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn wrap_once<C: ImageFontTextWrapCallbacks>(
    callbacks: &mut C,
    text: &WrapUnit,
    has_height: bool,
    scaled: bool,
    wrap_id: u64,
) -> Result<ImageFontTextWrapResult, C::Error> {
    let mut state = WrapState {
        callbacks,
        has_height,
        lines: Vec::new(),
        position: 0,
        offset: 0,
    };
    wrap_tokens(&mut state, text, scaled)?;
    let consumed = state.position;
    let remaining = text
        .suffix_from(consumed)
        .map_err(C::Error::from)?
        .as_input()
        .map_err(C::Error::from)?;
    state
        .callbacks
        .capture_remaining_text(&remaining, consumed, wrap_id)?;
    let mut lines = try_vec_with_capacity(state.lines.len()).map_err(C::Error::from)?;
    for line in state.lines {
        lines.push(line.as_input().map_err(C::Error::from)?);
    }
    Ok(ImageFontTextWrapResult {
        lines,
        remaining,
        consumed,
        wrap_id,
    })
}

fn shrink_with_callbacks<C: ImageFontTextWrapCallbacks>(
    callbacks: &mut C,
    text: &WrapUnit,
    initial: ImageFontTextWrapResult,
    has_height: bool,
    next_wrap_id: &mut u64,
) -> Result<Option<ImageFontTextWrapResult>, C::Error> {
    if !callbacks.has_remaining_text(&initial.remaining, initial.consumed, initial.wrap_id)? {
        callbacks.discard_remaining_text(initial.wrap_id);
        return Ok(None);
    }
    let mut current = initial;
    let mut size = callbacks.initial_size(true)?;
    loop {
        if !callbacks.has_remaining_text(&current.remaining, current.consumed, current.wrap_id)? {
            return Ok(Some(current));
        }
        if callbacks.shrink_limit_reached(size)? {
            return Err(PilError::ValueError("Text could not be scaled".into()).into());
        }
        size = adjusted_size(size, -1).map_err(C::Error::from)?;
        callbacks.font_variant(size)?;
        let wrapped = wrap_once(callbacks, text, has_height, true, *next_wrap_id)?;
        *next_wrap_id += 1;
        callbacks.discard_remaining_text(current.wrap_id);
        current = wrapped;
    }
}

fn grow_with_callbacks<C: ImageFontTextWrapCallbacks>(
    callbacks: &mut C,
    text: &WrapUnit,
    initial: ImageFontTextWrapResult,
    has_height: bool,
    next_wrap_id: &mut u64,
) -> Result<Option<ImageFontTextWrapResult>, C::Error> {
    if callbacks.has_remaining_text(&initial.remaining, initial.consumed, initial.wrap_id)? {
        callbacks.discard_remaining_text(initial.wrap_id);
        return Err(PilError::ValueError("Text could not be scaled".into()).into());
    }
    let mut size = callbacks.initial_size(false)?;
    let mut current = initial;
    let mut last_wrap = None;
    loop {
        if callbacks.has_remaining_text(&current.remaining, current.consumed, current.wrap_id)? {
            size = adjusted_size(size, -1).map_err(C::Error::from)?;
            callbacks.restore_font(size)?;
            let Some(previous) = last_wrap.take() else {
                callbacks.missing_grow_wrap()?;
                return Ok(None);
            };
            callbacks.discard_remaining_text(current.wrap_id);
            return Ok(Some(previous));
        }
        if callbacks.grow_limit_reached(size)? {
            return Err(PilError::ValueError("Text could not be scaled".into()).into());
        }
        size = adjusted_size(size, 1).map_err(C::Error::from)?;
        callbacks.font_variant(size)?;
        if let Some(previous) = last_wrap.take() {
            callbacks.discard_remaining_text(previous.wrap_id);
        }
        last_wrap = Some(current);
        let candidate = wrap_once(callbacks, text, has_height, true, *next_wrap_id)?;
        *next_wrap_id += 1;
        current = candidate;
    }
}

fn adjusted_size<E: From<PilError>>(size: i64, amount: i64) -> Result<i64, E> {
    size.checked_add(amount)
        .ok_or_else(|| PilError::OverflowError("font size is outside the integer range".into()))
        .map_err(E::from)
}

fn remaining_text_is_nonempty(text: &ImageFontTextInput) -> bool {
    match text {
        ImageFontTextInput::Text(text) => !text.is_empty(),
        ImageFontTextInput::TextCodepoints(codepoints) => !codepoints.is_empty(),
        ImageFontTextInput::Bytes(bytes) => !bytes.is_empty(),
        ImageFontTextInput::InvalidType => true,
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn wrap_tokens<C: ImageFontTextWrapCallbacks>(
    state: &mut WrapState<'_, C>,
    text: &WrapUnit,
    scaled: bool,
) -> Result<(), C::Error> {
    let mut line = text.empty_like();
    let mut completed = true;
    for mut word in text.tokens().map_err(C::Error::from)? {
        let newlines = word.leading_newlines().map_err(C::Error::from)?;
        if !newlines.is_empty() {
            if !state.add_line(&line)? {
                completed = false;
                break;
            }
            for (index, newline) in newlines.iter().enumerate() {
                if index != 0 && !state.add_line(&text.empty_like())? {
                    break;
                }
                state.position += newline.len();
                word = word.strip_prefix(newline).map_err(C::Error::from)?;
            }
            line = text.empty_like();
        }

        let new_line = line.concatenate(&word).map_err(C::Error::from)?;
        let new_line_input = new_line.as_input().map_err(C::Error::from)?;
        if state
            .callbacks
            .width_check(&new_line_input, ImageFontTextWrapWidthCheck::Fits)?
        {
            line = new_line;
            continue;
        }
        if !line.is_empty() && !state.add_line(&line)? {
            completed = false;
            break;
        }
        let original_length = word.len();
        word = word.trim_start().map_err(C::Error::from)?;
        state.offset = original_length - word.len();
        let word_input = word.as_input().map_err(C::Error::from)?;
        if state
            .callbacks
            .width_check(&word_input, ImageFontTextWrapWidthCheck::Exceeds)?
        {
            if !scaled {
                return Err(PilError::ValueError("Word does not fit within line".into()).into());
            }
            completed = false;
            break;
        }
        line = word;
    }

    if completed && !line.is_empty() {
        let _ = state.add_line(&line)?;
    }
    Ok(())
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn unicode_word_tokens(text: &str) -> Result<Vec<WrapUnit>, PilError> {
    let mut tokens = Vec::new();
    let mut token_start = 0;
    let mut in_word = false;
    for (offset, character) in text.char_indices() {
        if is_python_whitespace(character) {
            if in_word {
                try_push_wrap_unit(
                    &mut tokens,
                    WrapUnit::Unicode(try_copy_string(&text[token_start..offset])?),
                )?;
                token_start = offset;
                in_word = false;
            }
        } else if !in_word {
            in_word = true;
        }
    }
    if in_word {
        try_push_wrap_unit(
            &mut tokens,
            WrapUnit::Unicode(try_copy_string(&text[token_start..])?),
        )?;
    }
    Ok(tokens)
}

fn codepoint_char(codepoint: u32) -> char {
    char::from_u32(codepoint).unwrap_or(char::REPLACEMENT_CHARACTER)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn codepoint_word_tokens(codepoints: &[u32]) -> Result<Vec<WrapUnit>, PilError> {
    let mut tokens = Vec::new();
    let mut token_start = 0;
    let mut in_word = false;
    for (index, &codepoint) in codepoints.iter().enumerate() {
        if is_python_whitespace(codepoint_char(codepoint)) {
            if in_word {
                try_push_wrap_unit(
                    &mut tokens,
                    WrapUnit::Codepoints(try_copy_slice(&codepoints[token_start..index])?),
                )?;
                token_start = index;
                in_word = false;
            }
        } else if !in_word {
            in_word = true;
        }
    }
    if in_word {
        try_push_wrap_unit(
            &mut tokens,
            WrapUnit::Codepoints(try_copy_slice(&codepoints[token_start..])?),
        )?;
    }
    Ok(tokens)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn codepoint_leading_newlines(codepoints: &[u32]) -> Result<Vec<WrapUnit>, PilError> {
    let mut segments = Vec::new();
    let mut segment_start = 0;
    for (index, &codepoint) in codepoints.iter().enumerate() {
        let character = codepoint_char(codepoint);
        if character == '\n' {
            try_push_wrap_unit(
                &mut segments,
                WrapUnit::Codepoints(try_copy_slice(&codepoints[segment_start..=index])?),
            )?;
            segment_start = index + 1;
        } else if !is_python_whitespace(character) {
            break;
        }
    }
    Ok(segments)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn byte_word_tokens(text: &[u8]) -> Result<Vec<WrapUnit>, PilError> {
    let mut tokens = Vec::new();
    let mut token_start = 0;
    let mut in_word = false;
    for (index, &byte) in text.iter().enumerate() {
        if is_byte_whitespace(byte) {
            if in_word {
                try_push_wrap_unit(
                    &mut tokens,
                    WrapUnit::Bytes(try_copy_slice(&text[token_start..index])?),
                )?;
                token_start = index;
                in_word = false;
            }
        } else if !in_word {
            in_word = true;
        }
    }
    if in_word {
        try_push_wrap_unit(
            &mut tokens,
            WrapUnit::Bytes(try_copy_slice(&text[token_start..])?),
        )?;
    }
    Ok(tokens)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn unicode_leading_newlines(text: &str) -> Result<Vec<WrapUnit>, PilError> {
    let mut segments = Vec::new();
    let mut segment_start = 0;
    for (offset, character) in text.char_indices() {
        if character == '\n' {
            let end = offset + character.len_utf8();
            try_push_wrap_unit(
                &mut segments,
                WrapUnit::Unicode(try_copy_string(&text[segment_start..end])?),
            )?;
            segment_start = end;
        } else if !is_python_whitespace(character) {
            break;
        }
    }
    Ok(segments)
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
fn byte_leading_newlines(text: &[u8]) -> Result<Vec<WrapUnit>, PilError> {
    let mut segments = Vec::new();
    let mut segment_start = 0;
    for (index, &byte) in text.iter().enumerate() {
        if byte == b'\n' {
            try_push_wrap_unit(
                &mut segments,
                WrapUnit::Bytes(try_copy_slice(&text[segment_start..=index])?),
            )?;
            segment_start = index + 1;
        } else if !is_byte_whitespace(byte) {
            break;
        }
    }
    Ok(segments)
}

fn is_python_whitespace(character: char) -> bool {
    character.is_whitespace() || matches!(character, '\u{1c}'..='\u{1f}')
}

fn is_byte_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c')
}
