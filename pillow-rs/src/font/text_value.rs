use super::ImageFontTextInput;
use crate::checked_dims::{try_copy_slice, try_vec_with_capacity};
use crate::error::PilError;
use std::iter::Copied;
use std::slice::Iter;

/// Borrowed view of text values accepted by Pillow, including surrogate codepoints.
#[derive(Clone, Copy)]
pub(crate) enum FontTextRef<'a> {
    String(&'a str),
    Codepoints(&'a [u32]),
}

/// Owned text value used while a host input is routed through font operations.
pub(crate) enum FontText {
    String(String),
    Codepoints(Vec<u32>),
}

impl FontText {
    pub(crate) fn as_ref(&self) -> FontTextRef<'_> {
        match self {
            Self::String(text) => FontTextRef::String(text),
            Self::Codepoints(text) => FontTextRef::Codepoints(text),
        }
    }
}

impl<'a> FontTextRef<'a> {
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn try_to_input(self) -> Result<ImageFontTextInput, PilError> {
        match self {
            Self::String(text) => Ok(ImageFontTextInput::Text(try_clone_string(text)?)),
            Self::Codepoints(text) => Ok(ImageFontTextInput::TextCodepoints(try_copy_slice(text)?)),
        }
    }

    pub(crate) fn len(self) -> usize {
        match self {
            Self::String(text) => text.chars().count(),
            Self::Codepoints(text) => text.len(),
        }
    }

    pub(crate) fn is_empty(self) -> bool {
        match self {
            Self::String(text) => text.is_empty(),
            Self::Codepoints(text) => text.is_empty(),
        }
    }

    pub(crate) fn contains(self, value: char) -> bool {
        self.codepoints()
            .any(|codepoint| codepoint == u32::from(value))
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn try_split(self, separator: char) -> Result<Vec<Self>, PilError> {
        match self {
            Self::String(text) => {
                let capacity = text
                    .matches(separator)
                    .count()
                    .checked_add(1)
                    .ok_or_else(|| {
                        PilError::MemoryError("font text split count overflows".into())
                    })?;
                let mut parts = try_vec_with_capacity(capacity)?;
                parts.extend(text.split(separator).map(Self::String));
                Ok(parts)
            }
            Self::Codepoints(text) => {
                let separator = u32::from(separator);
                let capacity = text
                    .iter()
                    .filter(|codepoint| **codepoint == separator)
                    .count()
                    .checked_add(1)
                    .ok_or_else(|| {
                        PilError::MemoryError("font text split count overflows".into())
                    })?;
                let mut parts = try_vec_with_capacity(capacity)?;
                parts.extend(
                    text.split(|codepoint| *codepoint == separator)
                        .map(Self::Codepoints),
                );
                Ok(parts)
            }
        }
    }

    pub(crate) fn codepoints(self) -> FontTextCodepoints<'a> {
        match self {
            Self::String(text) => FontTextCodepoints::String(text.chars()),
            Self::Codepoints(text) => FontTextCodepoints::Codepoints(text.iter().copied()),
        }
    }
}

// VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
pub(crate) fn try_clone_string(value: &str) -> Result<String, PilError> {
    let mut copy = String::new();
    copy.try_reserve_exact(value.len())
        .map_err(|error| PilError::MemoryError(error.to_string()))?;
    copy.push_str(value);
    Ok(copy)
}

#[derive(Clone)]
pub(crate) enum FontTextCodepoints<'a> {
    String(std::str::Chars<'a>),
    Codepoints(Copied<Iter<'a, u32>>),
}

impl Iterator for FontTextCodepoints<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::String(text) => text.next().map(u32::from),
            Self::Codepoints(text) => text.next(),
        }
    }
}

impl ImageFontTextInput {
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn into_font_text(self) -> Result<FontText, PilError> {
        match self {
            Self::Text(text) => Ok(FontText::String(text)),
            Self::TextCodepoints(text) => Ok(FontText::Codepoints(text)),
            Self::Bytes(bytes) => Ok(FontText::String(super::pillow_bytes_to_text(&bytes)?)),
            Self::InvalidType => Err(PilError::TypeError("expected string or bytes".into())),
        }
    }
}
