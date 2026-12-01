//! Native indexed-palette sample lookup shared by CPU operation families.

use crate::compute::registry::support::PaletteInput;

// VERIFY: source=reviewed@2026-12-02; parity=passed@2026-12-02; benchmark=pending
#[inline]
pub(crate) fn color(index: u8, palette: PaletteInput<'_>) -> [u8; 3] {
    // Pillow's indexed conversions read a CMYK palette's packed record as
    // four raw bytes; RGB-based destinations use its first three lanes.
    if let Some(entries) = palette
        .data
        .and_then(crate::image::PaletteData::cmyk_entries)
    {
        let start = usize::from(index) * 4;
        return [
            entries.get(start).copied().unwrap_or(0),
            entries.get(start + 1).copied().unwrap_or(0),
            entries.get(start + 2).copied().unwrap_or(0),
        ];
    }
    let start = usize::from(index) * 3;
    let Some(rgb) = palette.rgb else {
        return [0; 3];
    };
    [
        rgb.get(start).copied().unwrap_or(0),
        rgb.get(start + 1).copied().unwrap_or(0),
        rgb.get(start + 2).copied().unwrap_or(0),
    ]
}

/// Returns Pillow's P-to-CMYK conversion of the indexed entry.
///
/// Pillow first reads the palette entry's first three raw lanes as RGB, then
/// complements those lanes and writes zero for K. This also applies when the
/// attached palette model is CMYK; its native CMYK interpretation is reserved
/// for explicit CMYK image operations.
// VERIFY: source=reviewed@2026-12-02; parity=passed@2026-12-02; benchmark=pending
#[inline]
pub(crate) fn cmyk(index: u8, palette: PaletteInput<'_>) -> [u8; 4] {
    let [red, green, blue] = color(index, palette);
    [u8::MAX - red, u8::MAX - green, u8::MAX - blue, 0]
}

// VERIFY: source=reviewed@2026-12-02; parity=passed@2026-12-02; benchmark=pending
#[inline]
pub(crate) fn alpha(index: u8, palette: PaletteInput<'_>) -> u8 {
    // CMYK's fourth packed lane is copied by Pillow's P-to-alpha conversion
    // when no separate palette-alpha table overrides it.
    if !palette.alpha.is_empty() {
        return palette
            .alpha
            .get(usize::from(index))
            .copied()
            .unwrap_or(u8::MAX);
    }
    palette
        .data
        .and_then(crate::image::PaletteData::cmyk_entries)
        .and_then(|entries| entries.get(usize::from(index) * 4 + 3))
        .copied()
        .unwrap_or(u8::MAX)
}
