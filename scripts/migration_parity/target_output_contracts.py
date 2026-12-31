"""Recorded target-only outputs for supported Rust mode extensions.

These contracts use the public Python facade and intentionally have no Pillow
oracle. The raw fixtures are fixed byte strings so generated inputs are stable
across hosts; the Rust mode parser interprets typed samples in native endian.
"""

from __future__ import annotations

import base64
import copy
import hashlib
import math
import struct
from collections.abc import Callable, Sequence
from functools import lru_cache
from pathlib import Path
from typing import Any

import numpy as np

_DEFAULT_TARGET_IMAGE_INFO = object()
_TARGET_ONLY_ASSET_WRITER: Callable[[bytes, Path], tuple[str, str]] | None = None


# VERIFY: source=pending; parity=pending; benchmark=n/a
def set_target_only_asset_writer(
    writer: Callable[[bytes, Path], tuple[str, str]] | None,
) -> Callable[[bytes, Path], tuple[str, str]] | None:
    """Route generated target-only blobs through the active input sink."""

    global _TARGET_ONLY_ASSET_WRITER
    previous_writer = _TARGET_ONLY_ASSET_WRITER
    _TARGET_ONLY_ASSET_WRITER = writer
    return previous_writer

try:
    from migration_parity.mode_size_matrix import (
        MODE_SIZE_INPUT_VARIANTS,
        MODE_SIZE_INPUT_VARIANTS_BY_SIZE,
        MODE_SIZE_MATRIX_SIZES,
        MODE_SIZE_PILLOW_MODES,
        seeded_noise_sample,
    )
except ModuleNotFoundError:
    from scripts.migration_parity.mode_size_matrix import (
        MODE_SIZE_INPUT_VARIANTS,
        MODE_SIZE_INPUT_VARIANTS_BY_SIZE,
        MODE_SIZE_MATRIX_SIZES,
        MODE_SIZE_PILLOW_MODES,
        seeded_noise_sample,
    )


CORE_ONLY_RAW_MODES: tuple[tuple[str, str, bytes], ...] = (
    ("ImageLumaA16", "core-only-luma-a16", bytes.fromhex("34127856")),
    ("ImageRgb16", "core-only-rgb16", bytes.fromhex("34127856bc9a")),
    ("ImageRgba16", "core-only-rgba16", bytes.fromhex("34127856bc9af0de")),
    ("ImageRgb32F", "core-only-rgb32f", bytes.fromhex("0000a03f000000bf00004040")),
    (
        "ImageRgba32F",
        "core-only-rgba32f",
        bytes.fromhex("0000a03f000000bf000040400000403f"),
    ),
)

# Distinguish premultiplied identities from their straight-alpha spellings.
_DIRECT_ROTATE_MODE_IDS = {
    "La": "la-premultiplied",
    "RGBa": "rgba-premultiplied",
}
DIRECT_ROTATE_MODES = tuple(
    (mode, _DIRECT_ROTATE_MODE_IDS.get(mode, mode.lower().replace(";", "-")))
    for mode in (
        *MODE_SIZE_PILLOW_MODES,
        *(mode for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES),
    )
)
# Stat contracts cover the same full exact-mode identity inventory.
DIRECT_STAT_MODES = DIRECT_ROTATE_MODES

DIRECT_POSTERIZE_MODES = (
    ("L", "l", 1, 65),
    ("P", "p", 1, 65),
    ("RGB", "rgb", 3, 22),
)

DIRECT_INVERT_AVX512F_BYTE_MODES: tuple[tuple[str, str, int], ...] = (
    ("1", "one", 1),
    ("L", "l", 1),
    ("LA", "la", 2),
    ("P", "p", 1),
    ("PA", "pa", 2),
    ("RGB", "rgb", 3),
    ("RGBA", "rgba", 4),
    ("CMYK", "cmyk", 4),
)

DIRECT_INVERT_SAMPLE_KINDS = {
    "1": "one-packed",
    "L": "u8",
    "LA": "u8",
    "P": "u8",
    "PA": "u8",
    "RGB": "u8",
    "RGBA": "u8",
    "CMYK": "u8",
    "ImageLumaA16": "u16n",
    "ImageRgb16": "u16n",
    "ImageRgba16": "u16n",
    "ImageRgb32F": "f32n",
    "ImageRgba32F": "f32n",
}

# Native result bands include RGB32F's synthesized opaque-alpha histogram band.
DIRECT_STAT_BANDS = {
    "1": 1,
    "L": 1,
    "LA": 2,
    "La": 2,
    "P": 1,
    "PA": 2,
    "RGB": 3,
    "RGBA": 4,
    "RGBa": 4,
    "RGBX": 4,
    "CMYK": 4,
    "YCbCr": 3,
    "LAB": 3,
    "HSV": 3,
    "I": 1,
    "F": 1,
    "I;16": 1,
    "I;16L": 1,
    "I;16B": 1,
    "I;16N": 1,
    "ImageLumaA16": 2,
    "ImageRgb16": 3,
    "ImageRgba16": 4,
    "ImageRgb32F": 4,
    "ImageRgba32F": 4,
}

# PyImage's test-only byte observer returns native DynamicImage carrier bytes,
# including expanded One and the internal typed CoreOnly layouts.
_DIRECT_ROTATE_BYTES_PER_PIXEL = {
    "1": 1,
    "L": 1,
    "LA": 2,
    "La": 2,
    "P": 1,
    "PA": 2,
    "RGB": 3,
    "RGBA": 4,
    "RGBa": 4,
    "RGBX": 4,
    "CMYK": 4,
    "YCbCr": 3,
    "LAB": 3,
    "HSV": 3,
    "I": 4,
    "F": 4,
    "I;16": 2,
    "I;16L": 2,
    "I;16B": 2,
    "I;16N": 2,
    "ImageLumaA16": 4,
    "ImageRgb16": 6,
    "ImageRgba16": 8,
    "ImageRgb32F": 12,
    "ImageRgba32F": 16,
}

CORE_ONLY_CHANNELS = {
    "ImageLumaA16": 2,
    "ImageRgb16": 3,
    "ImageRgba16": 4,
    "ImageRgb32F": 3,
    "ImageRgba32F": 4,
}

# Include both samples around every rounded u16 bin transition and both extrema.
CORE_ONLY_HISTOGRAM_U16_CASES = (
    (0, 0),
    *(
        edge
        for output_bin in range(1, 256)
        for edge in (
            (257 * output_bin - 129, output_bin - 1),
            (257 * output_bin - 128, output_bin),
        )
    ),
    (65535, 255),
)
CORE_ONLY_HISTOGRAM_U16_SAMPLES = tuple(
    sample for sample, _expected_bin in CORE_ONLY_HISTOGRAM_U16_CASES
)
CORE_ONLY_HISTOGRAM_U16_BINS = tuple(
    expected_bin for _sample, expected_bin in CORE_ONLY_HISTOGRAM_U16_CASES
)
CORE_ONLY_HISTOGRAM_F32_SAMPLES = (
    -math.inf, -1.0, -0.5, 0.0, 0.25, 0.4999999701976776, 0.5,
    0.5000000596046448, 0.75, 1.0, 2.0, math.inf, math.nan,
)
CORE_ONLY_HISTOGRAM_F32_BINS = (
    0, 0, 0, 0, 64, 127, 128, 128, 191, 255, 255, 255, 255,
)

# Reduce keeps target-only outputs for native sample identities that Pillow
# cannot reduce. Pillow 13 rejects I;16 by storage type, and the five internal
# high-depth identities have no Pillow constructor; all nine remain explicit
# CoreOnly contracts while preserving their exact native sample layouts.
REDUCE_CORE_ONLY_MODES: tuple[tuple[str, str, str], ...] = (
    ("I;16", "i16", "u16n"),
    ("I;16L", "i16l", "u16le"),
    ("I;16B", "i16b", "u16be"),
    ("I;16N", "i16n", "u16n"),
    ("ImageLumaA16", "core-only-luma-a16", "u16n"),
    ("ImageRgb16", "core-only-rgb16", "u16n"),
    ("ImageRgba16", "core-only-rgba16", "u16n"),
    ("ImageRgb32F", "core-only-rgb32f", "f32n"),
    ("ImageRgba32F", "core-only-rgba32f", "f32n"),
)

REDUCE_MATRIX_FACTORS = {
    "factor-2x2": (2, 2),
    "factor-2x3": (2, 3),
}

# Pillow 13 rejects these I;16 filtered Resize calls when reducing_gap is
# requested, while the Rust CPU strategy supports native u16 samples. Freeze
# the observed Rust outputs as target-only contracts; the source-side error is
# not parity behavior.
# These values came from the failed-only CPU receipt
# migration-parity-6d5894a4590d45f9b572ee545c5ed3b8. Keep their input case IDs
# and bytes in resize_mode_parity_cases.
_RESIZE_I16_REDUCING_GAP_TARGET_OUTPUTS: dict[tuple[str, int, str], str] = {
    ("I;16", 1, "fractional-box-gap"): "oYPzgNGKLHdEeKF8dXVGcgSEEIDjdxVjPopQiQty",
    ("I;16", 1, "gap-two"): "vINughONxnaReBV96XXmdCCDln4ket9h/ochieJx",
    ("I;16", 2, "fractional-box-gap"): "NoCRgb+GSXjEemp9t3Ybdw6C8X6edk9pbIU1h8B0",
    ("I;16", 2, "gap-two"): "0oC5ghWJH3gjehB+9HZfeMCBaX5qeJNoUoOOhml0",
    ("I;16", 3, "fractional-box-gap"): "oYH1gZaJ+nZ5eUV94HXdc+mCM39Cd49mPojLiJNz",
    ("I;16", 3, "gap-two"): "4IGWg/GLynbPech9CXbMdU+C3n1aeZNlvYVziHFz",
    ("I;16", 4, "fractional-box-gap"): "2YHrhKiLxnGAhYF8a3aXdkWCWXnTf8pp8YglfV5u",
    ("I;16", 4, "gap-two"): "eX4Li+yNyXFkgw5/RHZ7dXl+EHTSfXptCoyAgqx4",
    ("I;16", 5, "fractional-box-gap"): "yH1cg7aHenXPfUmA2HkdcomDkIE+d95pV43siYh1",
    ("I;16", 5, "gap-two"): "Un71hWiLsHVKfl6BK3mbc8iCt362eRRpwYlqidx0",
    ("I;16B", 1, "fractional-box-gap"): "UFFbefqg22vbkdibx3Y3pA6Ie5vji2VvooA5m8mZ",
    ("I;16B", 1, "gap-two"): "slE6esekB2ablFOWA3bfoPeKZJxzhcdzB4AokyyV",
    ("I;16B", 2, "fractional-box-gap"): "6Fs5dFKclXe0lPyVvn0Mnh2Gt5hFhl5r7Yo5lKyU",
    ("I;16B", 2, "gap-two"): "RF27dFadEnOLlW6QvXyUnBWHr5nHf8duM4nHju6Q",
    ("I;16B", 3, "fractional-box-gap"): "01TcddCfMnFwk8OZ9XmMovmED5shiqVr8ITWmuiX",
    ("I;16B", 3, "gap-two"): "V1bidrujqmtklqCUf3h1n1uHcJvngjFwyYNIk1GT",
    ("I;16B", 4, "fractional-box-gap"): "vZoDwAiBs3XEpnZBc39BpYBDCIYxZLrCqYmTzcBG",
    ("I;16B", 4, "gap-two"): "v1u+ZQK7MFTHsaGPoWkNl1J+h5mzf7aDp2nTvb+T",
    ("I;16B", 5, "fractional-box-gap"): "UlIRa++hTXSbm3So6YMcqzV9xKG1jJtnS5LtqRGa",
    ("I;16B", 5, "gap-two"): "cVjhbJKoXmqXn9egxH/HpRF/taDJgSNtQY8LoiuV",
    ("I;16L", 1, "fractional-box-gap"): "24D2hMaLy4iqhaqJh4lZgFSD0I1re1WGYYAJfKaA",
    ("I;16L", 1, "gap-two"): "uIGZhW6L/4dGhJqJ3IiGgN6Dbo3XduyFV4PwfCmA",
    ("I;16L", 2, "fractional-box-gap"): "VoIUhsOKJogeiGyHcogJgryDlolGe2yF+4AgfRSB",
    ("I;16L", 2, "gap-two"): "bIN7hoqJIYdUhoSGJ4j/gk2ExYlFeNaEsIIvfr2A",
    ("I;16L", 3, "fractional-box-gap"): "f4G8hS6LPIj5hr+IpoiogdqDe4u8e/OFGYA1fKaA",
    ("I;16L", 3, "gap-two"): "soJxhoeKTodxhUeIHojpgTKEYYt0d5KF0YJ7fTiA",
    ("I;16L", 4, "fractional-box-gap"): "VHVyitqFVoa3i7OQhIdHgIR8uYieeyKFNoLcfc95",
    ("I;16L", 4, "gap-two"): "64IEjRWMO4N6hbeJNIL7gnaGT4hjfB6IB38Td9x9",
    ("I;16L", 5, "fractional-box-gap"): "b4DHhkuNi4eEiS6KeIj2gUiEFImJfPSFM330eBB/",
    ("I;16L", 5, "gap-two"): "Y4K2h5eLQYYAh0aJn4figYGE64hkeaaFTH+YelB+",
    ("I;16N", 1, "fractional-box-gap"): "a1qMhG6koT+T5GlrZziEmMKig0Nfj3pKbKqVxYzi",
    ("I;16N", 1, "gap-two"): "cmeN1mpGoquTFWhWaJ2D177ShQZgvXq7cPyPKYmV",
    ("I;16N", 2, "fractional-box-gap"): "ZpiQDW8roauUMGuFdzd9b7GfimVfEH1ycQuOt4/S",
    ("I;16N", 2, "gap-two"): "bvWQVWsko9uTWGt5d/x+P64qilhgV3yDc4CK+I1y",
    ("I;16N", 3, "fractional-box-gap"): "aPqQu2qVo/aTzGqLb+F/nrrih5BdtXxmbpmRjo/z",
    ("I;16N", 3, "gap-two"): "cO+R1WWypiGS42n3cJ1/lrfuiDFfGXxvcnyLk4zW",
    ("I;16N", 4, "fractional-box-gap"): "YbxHg2UOXziwcIHSXgF8QWXYbEaFQ3UxhvhoRFR5",
    ("I;16N", 4, "gap-two"): "ffuo/2BgsjyL7HJTfNl3z7QEi8xe/5Lxbvx+vpK0",
    ("I;16N", 5, "fractional-box-gap"): "YNihXWg/pOyUH3Q1gM54abOgjIhadYlgaPGIVZaA",
    ("I;16N", 5, "gap-two"): "bvWjrl5SqbSQs3WDgG95oLJ0iqBeP4YsbCKDfZPd",
}

_MODE_MATRIX_CHANNELS = {
    **CORE_ONLY_CHANNELS,
    "La": 2,
    "RGBa": 4,
    "I": 1,
    "F": 1,
    "I;16": 1,
    "I;16L": 1,
    "I;16B": 1,
    "I;16N": 1,
    "YCbCr": 3,
    "LAB": 3,
    "HSV": 3,
}


# A distinct 2x2 source and fixed right-column result for each internal
# carrier. The expected samples are stated independently of the Crop code.
CROP_CORE_ONLY_MODES: tuple[
    tuple[str, str, str, tuple[int | float, ...], tuple[int | float, ...]], ...
] = (
    (
        "ImageLumaA16", "core-only-luma-a16", "u16n",
        (1, 2, 3, 4, 5, 6, 7, 8), (3, 4, 7, 8),
    ),
    (
        "ImageRgb16", "core-only-rgb16", "u16n",
        tuple(range(1, 13)), (4, 5, 6, 10, 11, 12),
    ),
    (
        "ImageRgba16", "core-only-rgba16", "u16n",
        tuple(range(1, 17)), (5, 6, 7, 8, 13, 14, 15, 16),
    ),
    (
        "ImageRgb32F", "core-only-rgb32f", "f32n",
        tuple(float(sample) for sample in range(1, 13)),
        (4.0, 5.0, 6.0, 10.0, 11.0, 12.0),
    ),
    (
        "ImageRgba32F", "core-only-rgba32f", "f32n",
        tuple(float(sample) for sample in range(1, 17)),
        (5.0, 6.0, 7.0, 8.0, 13.0, 14.0, 15.0, 16.0),
    ),
)


# Nonzero native samples exercise byte and typed copies for all Pillow modes.
CROP_PILLOW_MODE_CASES: tuple[tuple[str, str, str, tuple[int | float, ...]], ...] = (
    ("1", "1", "raw", (0x40, 0x80)),
    ("L", "l", "u8", (17, 53, 101, 229)),
    ("LA", "la", "u8", (17, 31, 101, 131, 205, 211, 229, 251)),
    ("La", "la-premultiplied", "u8", (17, 31, 101, 131, 205, 211, 229, 251)),
    ("P", "p", "u8", (7, 33, 129, 250)),
    ("PA", "pa", "u8", (7, 17, 33, 47, 129, 151, 250, 239)),
    ("RGB", "rgb", "u8", (11, 22, 33, 44, 55, 66, 77, 88, 99, 111, 122, 133)),
    (
        "RGBA", "rgba", "u8",
        (11, 22, 33, 44, 55, 66, 77, 88, 99, 111, 122, 133, 144, 155, 166, 177),
    ),
    (
        "RGBa", "rgba-premultiplied", "u8",
        (11, 22, 33, 44, 55, 66, 77, 88, 99, 111, 122, 133, 144, 155, 166, 177),
    ),
    (
        "RGBX", "rgbx", "u8",
        (11, 22, 33, 44, 55, 66, 77, 88, 99, 111, 122, 133, 144, 155, 166, 177),
    ),
    (
        "CMYK", "cmyk", "u8",
        (11, 22, 33, 44, 55, 66, 77, 88, 99, 111, 122, 133, 144, 155, 166, 177),
    ),
    ("YCbCr", "ycbcr", "u8", (11, 22, 33, 44, 55, 66, 77, 88, 99, 111, 122, 133)),
    ("LAB", "lab", "u8", (11, 22, 33, 44, 55, 66, 77, 88, 99, 111, 122, 133)),
    ("HSV", "hsv", "u8", (11, 22, 33, 44, 55, 66, 77, 88, 99, 111, 122, 133)),
    ("I", "i", "i32n", (12345, -23456, 67890, -1)),
    ("F", "f", "f32n", (1.25, -2.5, 100.75, -0.5)),
    ("I;16", "i16", "u16n", (0x1020, 0x3040, 0x5060, 0x7080)),
    ("I;16L", "i16l", "u16le", (0x1020, 0x3040, 0x5060, 0x7080)),
    ("I;16B", "i16b", "u16be", (0x1020, 0x3040, 0x5060, 0x7080)),
    ("I;16N", "i16n", "u16n", (0x1020, 0x3040, 0x5060, 0x7080)),
)


# Sharpness has exact native strategies for these modes. Several have no
# Pillow Sharpness contract; RGBa, YCbCr, and HSV are Pillow-supported but are
# still represented only by target-output records. Keep explicit outputs until
# those three records move into the source-comparison parity matrix.
SHARPNESS_CORE_ONLY_MODES: tuple[
    tuple[
        str,
        str,
        str,
        tuple[int | float, ...],
        tuple[int | float, ...],
        tuple[int | float, ...],
    ],
    ...,
] = (
    ("La", "core-only-la-premultiplied", "u8", (234, 247), (90, 247), (255, 247)),
    (
        "RGBa",
        "core-only-rgb-premultiplied",
        "u8",
        (234, 221, 208, 247),
        (90, 85, 80, 95),
        (255, 255, 255, 255),
    ),
    ("YCbCr", "core-only-ycbcr", "u8", (234, 221, 208), (90, 85, 80), (255, 255, 255)),
    ("LAB", "core-only-lab", "u8", (234, 221, 208), (90, 85, 80), (255, 255, 255)),
    ("HSV", "core-only-hsv", "u8", (234, 221, 208), (90, 85, 80), (255, 255, 255)),
    ("I", "core-only-i", "i32n", (13,), (5,), (21,)),
    ("F", "core-only-f", "f32n", (13.0,), (5.0,), (21.0,)),
    ("I;16", "core-only-i16", "u16n", (52000,), (20000,), (65535,)),
    ("I;16L", "core-only-i16l", "u16le", (52000,), (20000,), (65535,)),
    ("I;16B", "core-only-i16b", "u16be", (52000,), (20000,), (65535,)),
    ("I;16N", "core-only-i16n", "u16n", (52000,), (20000,), (65535,)),
    (
        "ImageLumaA16",
        "core-only-luma-a16",
        "u16n",
        (52000, 65530),
        (20000, 65530),
        (65535, 65530),
    ),
    (
        "ImageRgb16",
        "core-only-rgb16",
        "u16n",
        (52000, 41600, 31200),
        (20000, 16000, 12000),
        (65535, 65535, 50400),
    ),
    (
        "ImageRgba16",
        "core-only-rgba16",
        "u16n",
        (52000, 41600, 31200, 65530),
        (20000, 16000, 12000, 65530),
        (65535, 65535, 50400, 65530),
    ),
    (
        "ImageRgb32F",
        "core-only-rgb32f",
        "f32n",
        (13.0, 26.0, 39.0),
        (5.0, 10.0, 15.0),
        (21.0, 42.0, 63.0),
    ),
    (
        "ImageRgba32F",
        "core-only-rgba32f",
        "f32n",
        (13.0, 26.0, 39.0, 52.0),
        (5.0, 10.0, 15.0, 52.0),
        (21.0, 42.0, 63.0, 52.0),
    ),
)


# These modes have native Brightness paths, but Pillow's Image.blend cannot
# serve as their output oracle. Their fixed result samples are the target-only
# contract for that extension.
BRIGHTNESS_CORE_ONLY_MODES: tuple[
    tuple[
        str,
        str,
        str,
        tuple[int | float, ...],
        tuple[int | float, ...],
        tuple[int | float, ...],
        tuple[int | float, ...],
    ],
    ...,
] = (
    (
        "I", "core-only-i", "i32n", (-7, 13, 12345), (0, 0, 0),
        (-7, 13, 12345), (-14, 26, 24690),
    ),
    (
        "F", "core-only-f", "f32n", (-7.5, 13.0, 12345.5), (-0.0, 0.0, 0.0),
        (-7.5, 13.0, 12345.5), (-15.0, 26.0, 24691.0),
    ),
    (
        "I;16", "core-only-i16", "u16n", (1000, 40000, 65535), (0, 0, 0),
        (1000, 40000, 65535), (2000, 65535, 65535),
    ),
    (
        "I;16L", "core-only-i16l", "u16le", (1000, 40000, 65535), (0, 0, 0),
        (1000, 40000, 65535), (2000, 65535, 65535),
    ),
    (
        "I;16B", "core-only-i16b", "u16be", (1000, 40000, 65535), (0, 0, 0),
        (1000, 40000, 65535), (2000, 65535, 65535),
    ),
    (
        "I;16N", "core-only-i16n", "u16n", (1000, 40000, 65535), (0, 0, 0),
        (1000, 40000, 65535), (2000, 65535, 65535),
    ),
    (
        "ImageLumaA16", "core-only-luma-a16", "u16n",
        (1000, 65530, 40000, 1234, 65535, 4321),
        (0, 65530, 0, 1234, 0, 4321),
        (1000, 65530, 40000, 1234, 65535, 4321),
        (2000, 65530, 65535, 1234, 65535, 4321),
    ),
    (
        "ImageRgb16", "core-only-rgb16", "u16n",
        (1000, 2000, 3000, 40000, 32000, 24000, 65535, 32768, 1),
        (0, 0, 0, 0, 0, 0, 0, 0, 0),
        (1000, 2000, 3000, 40000, 32000, 24000, 65535, 32768, 1),
        (2000, 4000, 6000, 65535, 64000, 48000, 65535, 65535, 2),
    ),
    (
        "ImageRgba16", "core-only-rgba16", "u16n",
        (1000, 2000, 3000, 65530, 40000, 32000, 24000, 1234, 65535, 32768, 1, 4321),
        (0, 0, 0, 65530, 0, 0, 0, 1234, 0, 0, 0, 4321),
        (1000, 2000, 3000, 65530, 40000, 32000, 24000, 1234, 65535, 32768, 1, 4321),
        (2000, 4000, 6000, 65530, 65535, 64000, 48000, 1234, 65535, 65535, 2, 4321),
    ),
    (
        "ImageRgb32F", "core-only-rgb32f", "f32n",
        (1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0),
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        (1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0),
        (2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0),
    ),
    (
        "ImageRgba32F", "core-only-rgba32f", "f32n",
        (1.0, 2.0, 3.0, 10.0, 4.0, 5.0, 6.0, 20.0, 7.0, 8.0, 9.0, 30.0),
        (0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 20.0, 0.0, 0.0, 0.0, 30.0),
        (1.0, 2.0, 3.0, 10.0, 4.0, 5.0, 6.0, 20.0, 7.0, 8.0, 9.0, 30.0),
        (2.0, 4.0, 6.0, 10.0, 8.0, 10.0, 12.0, 20.0, 14.0, 16.0, 18.0, 30.0),
    ),
)

BRIGHTNESS_PILLOW_MODES: tuple[tuple[str, str], ...] = (
    ("L", "l"), ("LA", "la"), ("La", "la-premultiplied"),
    ("RGB", "rgb"), ("RGBA", "rgba"), ("RGBa", "rgb-premultiplied"),
    ("RGBX", "rgbx"), ("CMYK", "cmyk"), ("YCbCr", "ycbcr"),
    ("HSV", "hsv"),
)

BRIGHTNESS_TARGET_ONLY_MODES = (
    (
        "LAB", "lab", "u8", (10, 20, 30, 100, 128, 200, 250, 1, 255),
        (0, 0, 0, 0, 0, 0, 0, 0, 0),
        (10, 20, 30, 100, 128, 200, 250, 1, 255),
        (20, 40, 60, 200, 255, 255, 255, 2, 255),
    ),
    *BRIGHTNESS_CORE_ONLY_MODES,
)

BRIGHTNESS_REJECTED_MODES: tuple[tuple[str, str], ...] = (
    ("1", "1"), ("P", "p"), ("PA", "pa"),
)


CHOPS_INVERT_PILLOW_MODES: tuple[tuple[str, str, int], ...] = (
    ("1", "1", 0),
    ("L", "l", 1),
    ("LA", "la", 2),
    ("La", "la-premultiplied", 2),
    ("P", "p", 1),
    ("PA", "pa", 2),
    ("RGB", "rgb", 3),
    ("RGBA", "rgba", 4),
    ("RGBa", "rgb-premultiplied", 4),
    ("RGBX", "rgbx", 4),
    ("CMYK", "cmyk", 4),
    ("YCbCr", "ycbcr", 3),
    ("LAB", "lab", 3),
    ("HSV", "hsv", 3),
)

CHOPS_DUPLICATE_PILLOW_MODES: tuple[tuple[str, str, int], ...] = (
    *CHOPS_INVERT_PILLOW_MODES,
    ("I", "i", 4),
    ("F", "f", 4),
    ("I;16", "i16", 2),
    ("I;16L", "i16l", 2),
    ("I;16B", "i16b", 2),
    ("I;16N", "i16n", 2),
)
CHOPS_CONSTANT_PILLOW_MODES = CHOPS_DUPLICATE_PILLOW_MODES

# Binary Chops supports every Pillow byte mode, including three-byte LAB.
CHOPS_BINARY_PILLOW_MODES: tuple[tuple[str, str, int], ...] = CHOPS_INVERT_PILLOW_MODES

CHOPS_BINARY_REJECTED_PILLOW_MODES: tuple[tuple[str, str, int], ...] = (
    ("I", "i", 4),
    ("F", "f", 4),
    ("I;16", "i16", 2),
    ("I;16L", "i16l", 2),
    ("I;16B", "i16b", 2),
    ("I;16N", "i16n", 2),
)

CHOPS_BINARY_OPERATIONS = (
    "add",
    "subtract",
    "multiply",
    "screen",
    "darker",
    "lighter",
    "difference",
    "overlay",
    "hard_light",
    "soft_light",
    "add_modulo",
    "subtract_modulo",
)

CHOPS_LOGICAL_OPERATIONS = ("logical_and", "logical_or", "logical_xor")
CHOPS_LOGICAL_PILLOW_MODES = (
    *CHOPS_BINARY_PILLOW_MODES,
    *CHOPS_BINARY_REJECTED_PILLOW_MODES,
)

# Reuse the fixed typed samples already exercised by Brightness so every
# target-only core mode has one deterministic source representation.
CHOPS_INVERT_CORE_ONLY_MODES = tuple(
    (mode, mode_id, kind, source)
    for mode, mode_id, kind, source, *_brightness_outputs in BRIGHTNESS_CORE_ONLY_MODES
)

CHOPS_DUPLICATE_CORE_ONLY_MODES = tuple(
    (mode, mode_id, kind, samples)
    for mode, mode_id, kind, samples, *_outputs
    in BRIGHTNESS_CORE_ONLY_MODES
    if mode.startswith("Image")
)
CHOPS_CONSTANT_CORE_ONLY_MODES = CHOPS_DUPLICATE_CORE_ONLY_MODES

# NO_PILLOW_SUPPORT: These internal high-depth identities have no Pillow Pad mode.
PAD_CORE_ONLY_MODES: tuple[
    tuple[str, str, str, int | list[int | float], tuple[int | float, ...]], ...
] = (
    ("ImageLumaA16", "core-only-luma-a16", "u16n", 70000, (65535, 65535)),
    (
        "ImageRgb16",
        "core-only-rgb16",
        "u16n",
        [70000, -1, 257],
        (65535, 0, 257),
    ),
    (
        "ImageRgba16",
        "core-only-rgba16",
        "u16n",
        [70000, -1, 257],
        (65535, 0, 257, 65535),
    ),
    (
        "ImageRgb32F",
        "core-only-rgb32f",
        "f32n",
        [0.1, -0.2, 3.4],
        (0.1, -0.2, 3.4),
    ),
    (
        "ImageRgba32F",
        "core-only-rgba32f",
        "f32n",
        [0.1, -0.2, 3.4],
        (0.1, -0.2, 3.4, 1.0),
    ),
)

# Expand and Pad use the same native typed fill casts for these identities.
EXPAND_CORE_ONLY_MODES = PAD_CORE_ONLY_MODES


CHOPS_OFFSET_PILLOW_MODES: tuple[tuple[str, str, int], ...] = (
    *CHOPS_INVERT_PILLOW_MODES,
    ("I", "i", 4),
    ("F", "f", 4),
    ("I;16", "i16", 2),
    ("I;16L", "i16l", 2),
    ("I;16B", "i16b", 2),
    ("I;16N", "i16n", 2),
)

CHOPS_OFFSET_CORE_ONLY_MODES = tuple(
    (mode, mode_id, kind, source)
    for mode, mode_id, kind, source, *_brightness_outputs in BRIGHTNESS_CORE_ONLY_MODES
    if mode
    in {
        "ImageLumaA16",
        "ImageRgb16",
        "ImageRgba16",
        "ImageRgb32F",
        "ImageRgba32F",
    }
)


def brightness_target_output_cases() -> list[dict[str, Any]]:
    """Return fixed no-Pillow Brightness outputs through public Python."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, kind, source, black, identity, doubled in BRIGHTNESS_TARGET_ONLY_MODES:
        raw = _native_samples(kind, source)
        factors = (("zero", 0.0, black), ("identity", 1.0, identity), ("double", 2.0, doubled))
        cases.append(
            {
                "case_id": f"PIL.ImageEnhance.Brightness.expected-output.{mode_id}.native-3x1",
                "surface": "PIL.ImageEnhance.Brightness",
                "operation": "enhance",
                "verification": "expected-output",
                "covers": [f"PIL.ImageEnhance.Brightness.enhance.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "brightness-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(raw).decode("ascii"),
                        "sha256": hashlib.sha256(raw).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [3, 1]},
                            "data": {"kind": "asset", "asset_id": "brightness-source"},
                        },
                    },
                    {
                        "step_id": "enhancer",
                        "surface": "PIL.ImageEnhance",
                        "operation": "Brightness",
                        "receiver": None,
                        "arguments": {"image": {"kind": "binding", "step_id": "image"}},
                    },
                    *[
                        {
                            "step_id": "result-" + name,
                            "surface": "PIL.ImageEnhance.Brightness",
                            "operation": "enhance",
                            "receiver": {"kind": "binding", "step_id": "enhancer"},
                            "arguments": {"factor": {"kind": "literal", "value": factor}},
                        }
                        for name, factor, _samples in factors
                    ],
                ],
                "observations": ["result-" + name for name, _factor, _samples in factors],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result-" + name,
                            "value": _brightness_result_record(mode, kind, samples),
                        }
                        for name, _factor, samples in factors
                    ]
                },
            }
        )
    return cases


def chops_invert_target_output_cases() -> list[dict[str, Any]]:
    """Return fixed raw-byte inversion outputs for native-only modes."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, samples in CHOPS_INVERT_CORE_ONLY_MODES:
        source = _native_samples(sample_kind, samples)
        inverted = bytes(value ^ 0xFF for value in source)
        cases.append(
            {
                "case_id": (
                    "PIL.ImageChops.invert.expected-output."
                    f"{mode_id}.native-3x1"
                ),
                "surface": "PIL.ImageChops",
                "operation": "invert",
                "verification": "expected-output",
                "covers": [f"PIL.ImageChops.invert.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "invert-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(source).decode("ascii"),
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [3, 1]},
                            "data": {"kind": "asset", "asset_id": "invert-source"},
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.ImageChops",
                        "operation": "invert",
                        "receiver": None,
                        "arguments": {"image": {"kind": "binding", "step_id": "image"}},
                    },
                ],
                "observations": ["result"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result",
                            "value": _native_image_result_record(mode, inverted),
                        }
                    ]
                },
            }
        )
    return cases


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
DIRECT_COLORIZE_BLACK = (11, 23, 41)
DIRECT_COLORIZE_WHITE = (243, 229, 197)
DIRECT_COLORIZE_BLACKPOINT = 7
DIRECT_COLORIZE_WHITEPOINT = 249


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def _direct_colorize_lut() -> tuple[tuple[int, ...], ...]:
    """Build the fixed target-only Colorize LUT with native floor interpolation."""

    channels = []
    span = DIRECT_COLORIZE_WHITEPOINT - DIRECT_COLORIZE_BLACKPOINT
    for start, end in zip(DIRECT_COLORIZE_BLACK, DIRECT_COLORIZE_WHITE, strict=True):
        values = []
        for sample in range(256):
            if sample < DIRECT_COLORIZE_BLACKPOINT:
                value = start
            elif sample < DIRECT_COLORIZE_WHITEPOINT:
                value = start + (
                    (sample - DIRECT_COLORIZE_BLACKPOINT) * (end - start) // span
                )
            else:
                value = end
            values.append(max(0, min(255, value)))
        channels.append(tuple(values))
    return tuple(channels)


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def _direct_colorize_source(size: tuple[int, int], variant: str) -> bytes:
    width, height = size
    pixel_count = width * height
    if variant == "boundary":
        samples = (0, 6, 7, 8, 126, 127, 128, 248, 249, 250, 255)
        return bytes(samples[index % len(samples)] for index in range(pixel_count))
    if variant == "material":
        return bytes(
            seeded_noise_sample(index, 0xC010_512F) & 0xFF
            for index in range(pixel_count)
        )
    raise ValueError(f"unknown direct Colorize input variant: {variant!r}")


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def _direct_colorize_raw(source: bytes) -> bytes:
    lut = _direct_colorize_lut()
    return bytes(lut[channel][sample] for sample in source for channel in range(3))


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def _direct_colorize_steps(
    size: tuple[int, int], asset_id: str
) -> list[dict[str, Any]]:
    width, height = size
    return [
        {
            "step_id": "image",
            "surface": "PIL.Image",
            "operation": "frombytes",
            "receiver": None,
            "arguments": {
                "mode": {"kind": "literal", "value": "L"},
                "size": {"kind": "literal", "value": [width, height]},
                "data": {"kind": "asset", "asset_id": asset_id},
            },
        },
        {
            "step_id": "handle",
            "surface": "PIL.Image.Image",
            "operation": "getim",
            "receiver": {"kind": "binding", "step_id": "image"},
            "arguments": {},
        },
        {
            "step_id": "colorized",
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_colorize",
            "receiver": {"kind": "binding", "step_id": "handle"},
            "arguments": {
                "black": {"kind": "literal", "value": DIRECT_COLORIZE_BLACK},
                "white": {"kind": "literal", "value": DIRECT_COLORIZE_WHITE},
                "mid": {"kind": "literal", "value": None},
                "blackpoint": {
                    "kind": "literal",
                    "value": DIRECT_COLORIZE_BLACKPOINT,
                },
                "midpoint": {"kind": "literal", "value": 127},
                "whitepoint": {
                    "kind": "literal",
                    "value": DIRECT_COLORIZE_WHITEPOINT,
                },
            },
        },
    ]


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def _direct_colorize_expected_case(
    source: bytes,
    size: tuple[int, int],
    suffix: str,
    branch: str,
    asset: dict[str, str],
) -> dict[str, Any]:
    width, height = size
    return {
        "case_id": (
            "PIL.Image.Image._migration_direct_colorize.expected-output."
            f"l.{suffix}"
        ),
        "surface": "PIL.Image.Image",
        "operation": "_migration_direct_colorize",
        "verification": "expected-output",
        "covers": [
            "PIL.Image.Image._migration_direct_colorize.behavior.default",
            "PIL.Image.Image._migration_direct_colorize.mode.l",
            f"PIL.Image.Image._migration_direct_colorize.avx512f.{branch}",
            *(
                [
                    "PIL.Image.Image._migration_direct_colorize.performance.standard"
                ]
                if branch == "material"
                else []
            ),
        ],
        "assets": [asset],
        "steps": _direct_colorize_steps(size, asset["id"]),
        "observations": ["colorized"],
        "target_expectation": {
            "observations": [
                {
                    "step_id": "colorized",
                    "value": _native_image_result_record(
                        "RGB", _direct_colorize_raw(source), width, height, info=None
                    ),
                }
            ]
        },
    }


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def direct_colorize_avx512f_target_output_cases(
    assets_root: Path,
) -> list[dict[str, Any]]:
    """Cover AVX-512F guard edges, vector tail, and material Colorize output."""

    layouts = (
        ("fallback-below-guard-4095x1", (4095, 1), "boundary", "fallback"),
        ("full-block-at-guard-4096x1", (4096, 1), "boundary", "full-block"),
        ("scalar-tail-after-guard-4097x1", (4097, 1), "boundary", "scalar-tail"),
        ("material-varied-1024x768", (1024, 768), "material", "material"),
    )
    cases = []
    for suffix, size, variant, branch in layouts:
        source = _direct_colorize_source(size, variant)
        asset = _write_target_only_matrix_asset(
            source, assets_root, "colorize-source"
        )
        cases.append(
            _direct_colorize_expected_case(
                source, size, f"avx512f-{suffix}", branch, asset
            )
        )
    return cases


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def direct_colorize_avx512f_benchmark_workloads(
    operations: dict[tuple[str, str], dict[str, Any]],
    strategy_cases: list[dict[str, Any]],
    *,
    workflow_benchmark_context: Callable[..., dict[str, Any]],
    target_only_benchmark_subjects: Callable[..., list[dict[str, str]]],
) -> list[dict[str, Any]]:
    """Measure direct L Colorize and materialization on its AVX-512F input."""

    surface = "PIL.Image.Image"
    operation_name = "_migration_direct_colorize"
    operation = operations[(surface, operation_name)]
    requirement_id = f"{surface}.{operation_name}.performance.standard"
    case_id = (
        f"{surface}.{operation_name}.expected-output.l."
        "avx512f-material-varied-1024x768"
    )
    case = next(
        (item for item in strategy_cases if item["case_id"] == case_id),
        None,
    )
    if case is None:
        raise ValueError(f"direct Colorize benchmark case is missing: {case_id}")
    context = workflow_benchmark_context(
        case,
        variant="avx512f-direct-colorize-l-1024x768",
        surface=surface,
        operation=operation_name,
    )
    context["chain_length"] = 1
    context["operation_class"] = "point"
    return [
        {
            "workload_id": "pipeline-op.direct-colorize.avx512f-l.1024x768",
            "covers": [requirement_id, f"{surface}.{operation_name}.mode.l"],
            "subjects": target_only_benchmark_subjects(operation, case),
            "input": {"kind": "parity_case", "case_id": case_id},
            "measurement": {
                "boundary": "observed_steps",
                "step_ids": ["colorized"],
                "metrics": operation["benchmark"]["metrics"],
                "warmup_iterations": 5,
                "measurement_iterations": 20,
                "samples": 5,
                "concurrency": 1,
                "cache_state": "warm",
                "correctness_gate": "parity_pass",
            },
            "context": context,
        }
    ]


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
DIRECT_EXPAND_FILL = (213, 67, 149, 31)
DIRECT_EXPAND_AVX512F_BYTE_MODES: tuple[tuple[str, str, int], ...] = (
    ("1", "one", 1),
    ("L", "l", 1),
    ("LA", "la", 2),
    ("La", "la-premultiplied", 2),
    ("P", "p", 1),
    ("PA", "pa", 2),
    ("RGB", "rgb", 3),
    ("RGBA", "rgba", 4),
    ("RGBa", "rgba-premultiplied", 4),
    ("RGBX", "rgbx", 4),
    ("CMYK", "cmyk", 4),
    ("YCbCr", "ycbcr", 3),
    ("LAB", "lab", 3),
    ("HSV", "hsv", 3),
)


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def _direct_expand_source(
    mode: str, size: tuple[int, int], variant: str
) -> bytes:
    width, height = size
    channels = next(
        channels
        for mode_name, _mode_id, channels in DIRECT_EXPAND_AVX512F_BYTE_MODES
        if mode_name == mode
    )
    seed = sum((index + 1) * ord(char) for index, char in enumerate(mode))
    if mode == "1":
        row_bytes = (width + 7) // 8
        output = bytearray(row_bytes * height)
        for pixel in range(width * height):
            sample = (
                (pixel + seed) & 1
                if variant == "boundary"
                else seeded_noise_sample(pixel, seed) & 1
            )
            if sample:
                y, x = divmod(pixel, width)
                output[y * row_bytes + x // 8] |= 1 << (7 - x % 8)
        return bytes(output)
    if variant == "boundary":
        samples = (0, 1, 127, 128, 254, 255)
        return bytes(
            samples[(pixel * channels + lane + seed) % len(samples)]
            for pixel in range(width * height)
            for lane in range(channels)
        )
    if variant == "material":
        return bytes(
            seeded_noise_sample(pixel, seed, lane) & 0xFF
            for pixel in range(width * height)
            for lane in range(channels)
        )
    raise ValueError(f"unknown direct Expand input variant: {variant!r}")


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def _pack_direct_expand_one(pixels: bytes, width: int, height: int) -> bytes:
    row_bytes = (width + 7) // 8
    packed = bytearray(row_bytes * height)
    for y in range(height):
        for x in range(width):
            if pixels[y * width + x] != 0:
                packed[y * row_bytes + x // 8] |= 1 << (7 - x % 8)
    return bytes(packed)


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def _direct_expand_output(
    mode: str,
    source: bytes,
    width: int,
    height: int,
    border: int,
) -> tuple[bytes, int, int]:
    channels = next(
        channels
        for mode_name, _mode_id, channels in DIRECT_EXPAND_AVX512F_BYTE_MODES
        if mode_name == mode
    )
    if mode == "1":
        row_bytes = (width + 7) // 8
        if len(source) != row_bytes * height:
            raise ValueError("direct Expand packed One input does not match its extent")
        unpacked = bytearray(width * height)
        for y in range(height):
            for x in range(width):
                packed = source[y * row_bytes + x // 8]
                unpacked[y * width + x] = (
                    255 if packed & (1 << (7 - x % 8)) else 0
                )
        if border:
            expanded, output_width, output_height = _expand_core_only_output(
                bytes(unpacked), bytes([DIRECT_EXPAND_FILL[0]]), width, height
            )
        else:
            expanded, output_width, output_height = bytes(unpacked), width, height
        return (
            _pack_direct_expand_one(expanded, output_width, output_height),
            output_width,
            output_height,
        )
    if border == 0:
        if len(source) != width * height * channels:
            raise ValueError("direct Expand source does not match its native extent")
        return source, width, height
    fill = bytes(DIRECT_EXPAND_FILL[:channels])
    if mode in {"LA", "La", "PA"}:
        fill = bytes((DIRECT_EXPAND_FILL[0], DIRECT_EXPAND_FILL[3]))
    elif mode == "LAB":
        # The native fill uses logical LAB channels, while raw LAB shifts A/B.
        fill = bytes((DIRECT_EXPAND_FILL[0], DIRECT_EXPAND_FILL[1] ^ 128,
                      DIRECT_EXPAND_FILL[2] ^ 128))
    return _expand_core_only_output(source, fill, width, height)


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def _direct_expand_steps(
    mode: str,
    size: tuple[int, int],
    border: int,
    asset_id: str,
) -> list[dict[str, Any]]:
    width, height = size
    return [
        {
            "step_id": "image",
            "surface": "PIL.Image",
            "operation": "frombytes",
            "receiver": None,
            "arguments": {
                "mode": {"kind": "literal", "value": mode},
                "size": {"kind": "literal", "value": [width, height]},
                "data": {"kind": "asset", "asset_id": asset_id},
            },
        },
        {
            "step_id": "handle",
            "surface": "PIL.Image.Image",
            "operation": "getim",
            "receiver": {"kind": "binding", "step_id": "image"},
            "arguments": {},
        },
        {
            "step_id": "expanded",
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_expand",
            "receiver": {"kind": "binding", "step_id": "handle"},
            "arguments": {
                "border": {"kind": "literal", "value": border},
                "fill": {"kind": "literal", "value": DIRECT_EXPAND_FILL},
            },
        },
    ]


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
def _direct_expand_expected_case(
    mode: str,
    mode_id: str,
    source: bytes,
    size: tuple[int, int],
    border: int,
    suffix: str,
    branch: str | None,
    asset: dict[str, str],
    extra_requirements: tuple[str, ...] = (),
) -> dict[str, Any]:
    width, height = size
    output, output_width, output_height = _direct_expand_output(
        mode, source, width, height, border
    )
    strategy_tag = "avx512f" if branch is not None else "default"
    expected = _native_image_result_record(
        mode, output, output_width, output_height, info=None
    )
    if mode in {"P", "PA"}:
        expected["palette"] = _native_bytes_result_record(b"")
    return {
        "case_id": (
            "PIL.Image.Image._migration_direct_expand.expected-output."
            f"{mode_id}.{strategy_tag}-{suffix}-{width}x{height}"
        ),
        "surface": "PIL.Image.Image",
        "operation": "_migration_direct_expand",
        "verification": "expected-output",
        "covers": [
            "PIL.Image.Image._migration_direct_expand.behavior.default",
            f"PIL.Image.Image._migration_direct_expand.mode.{mode_id}",
            *(
                [f"PIL.Image.Image._migration_direct_expand.avx512f.{branch}"]
                if branch is not None
                else []
            ),
            *extra_requirements,
            *(
                [
                    "PIL.Image.Image._migration_direct_expand.performance.standard"
                ]
                if branch == "material"
                else []
            ),
        ],
        "assets": [asset],
        "steps": _direct_expand_steps(mode, size, border, asset["id"]),
        "observations": ["expanded"],
        "target_expectation": {
            "observations": [
                {
                    "step_id": "expanded",
                    "value": expected,
                }
            ]
        },
    }


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
def direct_expand_avx512f_target_output_cases(
    assets_root: Path,
) -> list[dict[str, Any]]:
    """Record AVX-512F Expand guard, block, tail, and material outputs by mode."""

    cases = []
    for mode, mode_id, channels in DIRECT_EXPAND_AVX512F_BYTE_MODES:
        if channels == 1:
            layouts = (
                ("fallback-below-guard", (61, 62), 1, "fallback", "boundary"),
                ("full-block-at-guard", (62, 62), 1, "full-block", "boundary"),
                ("scalar-tail-above-guard", (63, 62), 1, "scalar-tail", "boundary"),
            )
        elif channels == 2:
            layouts = (
                ("fallback-below-guard", (29, 62), 1, "fallback", "boundary"),
                ("full-block-at-guard", (30, 62), 1, "full-block", "boundary"),
                ("scalar-tail-above-guard", (31, 62), 1, "scalar-tail", "boundary"),
            )
        elif channels == 3:
            layouts = (
                ("fallback-below-guard", (65, 21), 0, "fallback", "boundary"),
                ("full-block-above-guard", (683, 2), 0, "full-block", "boundary"),
                ("scalar-tail-above-guard", (1367, 1), 0, "scalar-tail", "boundary"),
            )
        else:
            layouts = (
                ("fallback-below-guard", (29, 30), 1, "fallback", "boundary"),
                ("full-block-at-guard", (30, 30), 1, "full-block", "boundary"),
                ("scalar-tail-above-guard", (31, 30), 1, "scalar-tail", "boundary"),
            )
        layouts = (
            *layouts,
            (
                "material-varied",
                (1024, 768),
                0 if channels == 3 else 1,
                "material",
                "material",
            ),
        )
        if channels == 3:
            layouts = (
                *layouts,
                ("padded-fill", (17, 9), 1, None, "boundary"),
            )
        for suffix, size, border, branch, variant in layouts:
            source = _direct_expand_source(mode, size, variant)
            asset = _write_target_only_matrix_asset(
                source, assets_root, "expand-source"
            )
            cases.append(
                _direct_expand_expected_case(
                    mode,
                    mode_id,
                    source,
                    size,
                    border,
                    suffix,
                    branch,
                    asset,
                    (
                        (
                            "PIL.Image.Image._migration_direct_expand.mode."
                            "padded-three-channel-fill",
                        )
                        if channels == 3 and branch is None
                        else ()
                    ),
                )
            )
    return cases


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
def direct_expand_avx512f_benchmark_workloads(
    operations: dict[tuple[str, str], dict[str, Any]],
    strategy_cases: list[dict[str, Any]],
    *,
    workflow_benchmark_context: Callable[..., dict[str, Any]],
    target_only_benchmark_subjects: Callable[..., list[dict[str, str]]],
) -> list[dict[str, Any]]:
    """Measure direct Expand materialization on the varied AVX-512F cases."""

    surface = "PIL.Image.Image"
    operation_name = "_migration_direct_expand"
    operation = operations[(surface, operation_name)]
    workloads = []
    for _mode, mode_id, _channels in DIRECT_EXPAND_AVX512F_BYTE_MODES:
        case_id = (
            f"{surface}.{operation_name}.expected-output.{mode_id}."
            "avx512f-material-varied-1024x768"
        )
        case = next(
            (item for item in strategy_cases if item["case_id"] == case_id),
            None,
        )
        if case is None:
            raise ValueError(f"direct Expand benchmark case is missing: {case_id}")
        context = workflow_benchmark_context(
            case,
            variant=f"avx512f-direct-expand-{mode_id}-1024x768",
            surface=surface,
            operation=operation_name,
        )
        context["chain_length"] = 1
        context["operation_class"] = "geometry"
        workloads.append(
            {
                "workload_id": (
                    f"pipeline-op.direct-expand.avx512f-{mode_id}.1024x768"
                ),
                "covers": [f"{surface}.{operation_name}.performance.standard"],
                "subjects": target_only_benchmark_subjects(operation, case),
                "input": {"kind": "parity_case", "case_id": case_id},
                "measurement": {
                    "boundary": "observed_steps",
                    "step_ids": ["expanded"],
                    "metrics": operation["benchmark"]["metrics"],
                    "warmup_iterations": 5,
                    "measurement_iterations": 20,
                    "samples": 5,
                    "concurrency": 1,
                    "cache_state": "warm",
                    "correctness_gate": "parity_pass",
                },
                "context": context,
            }
        )
    return workloads


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_invert_source(
    mode: str,
    size: tuple[int, int],
    variant: str,
) -> bytes:
    width, height = size
    seed = sum((index + 1) * ord(char) for index, char in enumerate(mode))
    if mode == "1":
        row_bytes = (width + 7) // 8
        output = bytearray(row_bytes * height)
        for y in range(height):
            for x in range(width):
                pixel = y * width + x
                value = (
                    (pixel + seed) & 1
                    if variant == "boundary"
                    else seeded_noise_sample(pixel, seed) & 1
                )
                if value:
                    output[y * row_bytes + x // 8] |= 1 << (7 - x % 8)
        return bytes(output)

    channels = next(
        channels
        for mode_name, _mode_id, channels in DIRECT_INVERT_AVX512F_BYTE_MODES
        if mode_name == mode
    )
    output = bytearray(width * height * channels)
    for pixel in range(width * height):
        for lane in range(channels):
            if variant == "boundary":
                sample = (0, 1, 254, 255)[(pixel + lane + seed) & 3]
            else:
                sample = seeded_noise_sample(pixel, seed, lane) & 0xFF
            output[pixel * channels + lane] = sample
    return bytes(output)


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_invert_raw(
    source: bytes,
    sample_kind: str,
    size: tuple[int, int],
) -> bytes:
    if sample_kind == "one-packed":
        width, height = size
        row_bytes = (width + 7) // 8
        if len(source) != row_bytes * height:
            raise ValueError("packed One Invert input does not match its extent")
        output = bytearray(len(source))
        valid_tail_mask = (
            0xFF if width % 8 == 0 else (0xFF << (8 - width % 8)) & 0xFF
        )
        for y in range(height):
            row_start = y * row_bytes
            for offset in range(row_bytes):
                mask = valid_tail_mask if offset + 1 == row_bytes else 0xFF
                output[row_start + offset] = (~source[row_start + offset]) & mask
        return bytes(output)
    if sample_kind == "u8":
        values = np.frombuffer(source, dtype=np.uint8).copy()
        np.subtract(np.uint8(0xFF), values, out=values)
    elif sample_kind == "u16n":
        values = np.frombuffer(source, dtype=np.dtype("=u2")).copy()
        np.subtract(np.uint16(0xFFFF), values, out=values)
    elif sample_kind == "f32n":
        values = np.frombuffer(source, dtype=np.dtype("=f4")).copy()
        np.subtract(np.float32(1.0), values, out=values)
    else:
        raise ValueError(f"unsupported direct Invert sample kind: {sample_kind}")
    return values.tobytes()


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_invert_steps(
    mode_argument: str, size: tuple[int, int], asset_id: str
) -> list[dict[str, Any]]:
    return [
        {
            "step_id": "image",
            "surface": "PIL.Image",
            "operation": "new",
            "receiver": None,
            "arguments": {
                "mode": {"kind": "literal", "value": "L"},
                "size": {"kind": "literal", "value": [1, 1]},
            },
        },
        {
            "step_id": "handle",
            "surface": "PIL.Image.Image",
            "operation": "getim",
            "receiver": {"kind": "binding", "step_id": "image"},
            "arguments": {},
        },
        {
            "step_id": "inverted",
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_invert",
            "receiver": {"kind": "binding", "step_id": "handle"},
            "arguments": {
                "mode": {"kind": "literal", "value": mode_argument},
                "size": {"kind": "literal", "value": list(size)},
                "data": {"kind": "asset", "asset_id": asset_id},
            },
        }
    ]


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_invert_expected_case(
    mode: str,
    mode_id: str,
    source: bytes,
    sample_kind: str,
    size: tuple[int, int],
    suffix: str,
    covers: list[str],
    asset: dict[str, str],
    *,
    mode_argument: str | None = None,
) -> dict[str, Any]:
    output = _direct_invert_raw(source, sample_kind, size)
    width, height = size
    return {
        "case_id": f"PIL.Image.Image._migration_direct_invert.expected-output.{mode_id}.{suffix}",
        "surface": "PIL.Image.Image",
        "operation": "_migration_direct_invert",
        "verification": "expected-output",
        "covers": covers,
        "assets": [asset],
        "steps": _direct_invert_steps(
            mode_id if mode_argument is None else mode_argument,
            size,
            asset["id"],
        ),
        "observations": ["inverted"],
        "target_expectation": {
            "observations": [
                {
                    "step_id": "inverted",
                    "value": _native_image_result_record(
                        mode, output, width, height, info=None
                    ),
                }
            ]
        },
    }


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def direct_invert_target_output_cases() -> list[dict[str, Any]]:
    """Record native typed outputs for direct Rust PipelineOp::Invert."""
    cases = []
    for mode, mode_id, _channels in DIRECT_INVERT_AVX512F_BYTE_MODES:
        size = (1, 1)
        source = _direct_invert_source(mode, size, "boundary")
        encoded = base64.b64encode(source).decode("ascii")
        asset = {
            "id": "invert-source",
            "kind": "inline",
            "encoding": "base64",
            "data": encoded,
            "sha256": hashlib.sha256(source).hexdigest(),
            "media_type": "application/octet-stream",
        }
        cases.append(
            _direct_invert_expected_case(
                mode,
                mode_id,
                source,
                DIRECT_INVERT_SAMPLE_KINDS[mode],
                size,
                "native-1x1",
                [
                    "PIL.Image.Image._migration_direct_invert.behavior.default",
                    f"PIL.Image.Image._migration_direct_invert.mode.{mode_id}",
                ],
                asset,
                mode_argument=mode,
            )
        )
    for mode, mode_id, source in CORE_ONLY_RAW_MODES:
        encoded = base64.b64encode(source).decode("ascii")
        asset = {
            "id": "invert-source",
            "kind": "inline",
            "encoding": "base64",
            "data": encoded,
            "sha256": hashlib.sha256(source).hexdigest(),
            "media_type": "application/octet-stream",
        }
        cases.append(
            _direct_invert_expected_case(
                mode,
                mode_id,
                source,
                DIRECT_INVERT_SAMPLE_KINDS[mode],
                (1, 1),
                "native-1x1",
                [
                    "PIL.Image.Image._migration_direct_invert.behavior.default",
                    f"PIL.Image.Image._migration_direct_invert.mode.{mode_id}",
                ],
                asset,
            )
        )
    return cases


# VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
def direct_invert_core_only_matrix_cases(assets_root: Path) -> list[dict[str, Any]]:
    """Expand direct Rust Invert across typed patterns and image dimensions."""
    cases = []
    for mode, mode_id, _initial in CORE_ONLY_RAW_MODES:
        sample_kind = DIRECT_INVERT_SAMPLE_KINDS[mode]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(mode, sample_kind, width, height, variant)
            asset = _write_target_only_matrix_asset(
                source, assets_root, "invert-source"
            )
            covers = [
                "PIL.Image.Image._migration_direct_invert.behavior.default",
                f"PIL.Image.Image._migration_direct_invert.mode.{mode_id}",
            ]
            suffix = f"matrix-input-{variant}.matrix-size-{width}x{height}"
            if variant == "varied" and (width, height) == (1024, 768):
                suffix = f"avx512f-material.{suffix}"
                covers.extend(
                    [
                        "PIL.Image.Image._migration_direct_invert.avx512f.material",
                        "PIL.Image.Image._migration_direct_invert.performance.standard",
                    ]
                )
            cases.append(
                _direct_invert_expected_case(
                    mode,
                    mode_id,
                    source,
                    sample_kind,
                    (width, height),
                    suffix,
                    covers,
                    asset,
                )
            )
    return cases


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def direct_invert_avx512f_boundary_cases(assets_root: Path) -> list[dict[str, Any]]:
    """Cover byte and typed AVX-512F full blocks, tails, and fallback."""
    cases = []
    for mode, mode_id, channels in DIRECT_INVERT_AVX512F_BYTE_MODES:
        vector_pixels = (64 + channels - 1) // channels
        layouts = (
            ("fallback-below-block", max(1, 63 // channels), "fallback"),
            ("full-block", vector_pixels, "full-block"),
            ("scalar-tail", vector_pixels + 1, "scalar-tail"),
        )
        for suffix, width, branch in layouts:
            size = (width, 1)
            source = _direct_invert_source(mode, size, "boundary")
            asset = _write_target_only_matrix_asset(
                source, assets_root, "invert-source"
            )
            cases.append(
                _direct_invert_expected_case(
                    mode,
                    mode_id,
                    source,
                    DIRECT_INVERT_SAMPLE_KINDS[mode],
                    size,
                    f"avx512f-{suffix}-{width}x1",
                    [
                        f"PIL.Image.Image._migration_direct_invert.mode.{mode_id}",
                        f"PIL.Image.Image._migration_direct_invert.avx512f.{branch}",
                    ],
                    asset,
                    mode_argument=mode,
                )
            )
    for mode, mode_id, _initial in CORE_ONLY_RAW_MODES:
        sample_kind = DIRECT_INVERT_SAMPLE_KINDS[mode]
        sample_bytes = 2 if sample_kind == "u16n" else 4
        bytes_per_pixel = CORE_ONLY_CHANNELS[mode] * sample_bytes
        vector_samples = 64 // sample_bytes
        channels = CORE_ONLY_CHANNELS[mode]
        vector_pixels = vector_samples // math.gcd(vector_samples, channels)
        layouts = (
            ("fallback-below-block", max(1, 63 // bytes_per_pixel), "fallback"),
            ("full-block", vector_pixels, "full-block"),
            ("scalar-tail", vector_pixels + 1, "scalar-tail"),
        )
        for suffix, width, branch in layouts:
            source = _core_only_matrix_input(mode, sample_kind, width, 1, "boundary")
            asset = _write_target_only_matrix_asset(
                source, assets_root, "invert-source"
            )
            cases.append(
                _direct_invert_expected_case(
                    mode,
                    mode_id,
                    source,
                    sample_kind,
                    (width, 1),
                    f"avx512f-{suffix}-{width}x1",
                    [
                        f"PIL.Image.Image._migration_direct_invert.mode.{mode_id}",
                        f"PIL.Image.Image._migration_direct_invert.avx512f.{branch}",
                    ],
                    asset,
                )
            )
    return cases


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def direct_invert_avx512f_byte_material_cases(assets_root: Path) -> list[dict[str, Any]]:
    """Record material outputs for direct byte-mode AVX-512F Invert."""
    cases = []
    size = (1024, 768)
    for mode, mode_id, _channels in DIRECT_INVERT_AVX512F_BYTE_MODES:
        source = _direct_invert_source(mode, size, "varied")
        asset = _write_target_only_matrix_asset(
            source,
            assets_root,
            "invert-source",
        )
        cases.append(
            _direct_invert_expected_case(
                mode,
                mode_id,
                source,
                DIRECT_INVERT_SAMPLE_KINDS[mode],
                size,
                "avx512f-material.matrix-input-varied.matrix-size-1024x768",
                [
                    f"PIL.Image.Image._migration_direct_invert.mode.{mode_id}",
                    "PIL.Image.Image._migration_direct_invert.avx512f.material",
                    "PIL.Image.Image._migration_direct_invert.performance.standard",
                ],
                asset,
                mode_argument=mode,
            )
        )
    return cases


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
def direct_invert_avx512f_benchmark_workloads(
    operations: dict[tuple[str, str], dict[str, Any]],
    strategy_cases: list[dict[str, Any]],
    *,
    workflow_benchmark_context: Callable[..., dict[str, Any]],
    target_only_benchmark_subjects: Callable[..., list[dict[str, str]]],
) -> list[dict[str, Any]]:
    """Measure direct Invert and materialization on AVX-512F material cases."""
    surface = "PIL.Image.Image"
    operation_name = "_migration_direct_invert"
    operation = operations[(surface, operation_name)]
    requirement_id = f"{surface}.{operation_name}.performance.standard"
    cases_by_id = {case["case_id"]: case for case in strategy_cases}
    workloads = []
    material_modes = [
        (mode, mode_id)
        for mode, mode_id, _channels in DIRECT_INVERT_AVX512F_BYTE_MODES
    ] + [
        (mode, mode_id)
        for mode, mode_id, _raw in CORE_ONLY_RAW_MODES
    ]
    for _mode, mode_id in material_modes:
        case_id = (
            f"{surface}.{operation_name}.expected-output.{mode_id}."
            "avx512f-material.matrix-input-varied.matrix-size-1024x768"
        )
        case = cases_by_id.get(case_id)
        if case is None:
            raise ValueError(f"direct Invert benchmark case is missing: {case_id}")
        context = workflow_benchmark_context(
            case,
            variant=f"avx512f-direct-invert-{mode_id}-1024x768",
            surface=surface,
            operation=operation_name,
        )
        context["chain_length"] = 1
        context["operation_class"] = "point"
        workloads.append(
            {
                "workload_id": (
                    f"pipeline-op.direct-invert.avx512f-{mode_id}.1024x768"
                ),
                "covers": [
                    requirement_id,
                    f"{surface}.{operation_name}.mode.{mode_id}",
                ],
                "subjects": target_only_benchmark_subjects(operation, case),
                "input": {"kind": "parity_case", "case_id": case_id},
                "measurement": {
                    "boundary": "observed_steps",
                    "step_ids": ["inverted"],
                    "metrics": operation["benchmark"]["metrics"],
                    "warmup_iterations": 5,
                    "measurement_iterations": 20,
                    "samples": 5,
                    "concurrency": 1,
                    "cache_state": "warm",
                    "correctness_gate": "parity_pass",
                },
                "context": context,
            }
        )
    return workloads


# VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
def chops_duplicate_target_output_cases() -> list[dict[str, Any]]:
    """Return fixed identity outputs for the five internal raster modes."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, samples in CHOPS_DUPLICATE_CORE_ONLY_MODES:
        source = _native_samples(sample_kind, samples)
        cases.append(
            {
                "case_id": (
                    "PIL.ImageChops.duplicate.expected-output."
                    f"{mode_id}.native-3x1"
                ),
                "surface": "PIL.ImageChops",
                "operation": "duplicate",
                "verification": "expected-output",
                "covers": [f"PIL.ImageChops.duplicate.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "duplicate-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(source).decode("ascii"),
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [3, 1]},
                            "data": {
                                "kind": "asset",
                                "asset_id": "duplicate-source",
                            },
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.ImageChops",
                        "operation": "duplicate",
                        "receiver": None,
                        "arguments": {
                            "image": {"kind": "binding", "step_id": "image"}
                        },
                    },
                ],
                "observations": ["result"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result",
                            "value": _native_image_result_record(mode, source),
                        }
                    ]
                },
            }
        )
    return cases


def chops_duplicate_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Add size and pixel-pattern variants for native-only duplicate modes.

    Duplicate is an identity operation, so its expected bytes are independently
    determined by the input bytes. These cases keep the five internal modes in
    the parity matrix without asking Pillow to construct unsupported modes.
    """

    # Recorded target outputs duplicate every source byte in the expectation.
    # The input builder stores large CoreOnly outputs in their own indexed
    # document so the full mode/size matrix stays under the per-file limit.
    sizes = MODE_SIZE_MATRIX_SIZES
    variants = MODE_SIZE_INPUT_VARIANTS
    base_cases = chops_duplicate_target_output_cases()
    expanded: list[dict[str, Any]] = []

    if len(base_cases) != len(CHOPS_DUPLICATE_CORE_ONLY_MODES):
        raise RuntimeError("native duplicate fixtures and mode declarations differ")

    for base_case, (mode, mode_id, sample_kind, _samples) in zip(
        base_cases, CHOPS_DUPLICATE_CORE_ONLY_MODES
    ):
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        for variant in variants:
            for width, height in sizes:
                if variant not in MODE_SIZE_INPUT_VARIANTS_BY_SIZE[(width, height)]:
                    continue
                raw = _core_only_matrix_input(
                    mode, sample_kind, width, height, variant
                )
                case = _target_only_matrix_case(
                    base_case, raw, width, height, variant, assets_root
                )
                case["target_expectation"]["observations"][0]["value"] = (
                    _native_image_result_record(mode, raw, width, height)
                )
                expanded.append(case)

    return expanded


def core_only_frombytes_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand typed CoreOnly construction across the shared size/pattern matrix."""

    base_cases = {
        case["covers"][1].rsplit(".", 1)[-1]: case
        for case in core_only_frombytes_cases()
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, _raw in CORE_ONLY_RAW_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        if mode in {"ImageLumaA16", "ImageRgb16", "ImageRgba16"}:
            sample_kind = "u16n"
        elif mode in {"ImageRgb32F", "ImageRgba32F"}:
            sample_kind = "f32n"
        else:
            raise ValueError(f"missing CoreOnly sample kind for {mode}")
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(mode, sample_kind, width, height, variant)
            case = _target_only_matrix_case(
                base_case,
                source,
                width,
                height,
                variant,
                assets_root,
                case_suffix=mode_id,
            )
            case["target_expectation"]["observations"][0]["value"] = (
                _native_image_result_record(mode, source, width, height)
            )
            expanded.append(case)
    return expanded


def core_only_getbbox_cases() -> list[dict[str, Any]]:
    """Record native typed GetBBox outcomes for all CoreOnly carriers."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, raw in CORE_ONLY_RAW_MODES:
        encoded = base64.b64encode(raw).decode("ascii")
        cases.append(
            {
                "case_id": (
                    "PIL.Image.Image.getbbox.expected-output."
                    f"{mode_id}"
                ),
                "surface": "PIL.Image.Image",
                "operation": "getbbox",
                "verification": "expected-output",
                "covers": [f"PIL.Image.Image.getbbox.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "raw-mode-data",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": encoded,
                        "sha256": hashlib.sha256(raw).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [1, 1]},
                            "data": {"kind": "asset", "asset_id": "raw-mode-data"},
                        },
                    },
                    {
                        "step_id": "call",
                        "surface": "PIL.Image.Image",
                        "operation": "getbbox",
                        "receiver": {"kind": "binding", "step_id": "image"},
                        "arguments": {},
                    },
                ],
                "observations": ["call"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "call",
                            "value": _core_only_getbbox_value(
                                mode, _core_only_sample_kind(mode), raw, 1, 1
                            ),
                        }
                    ]
                },
            }
        )
    return cases


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
def core_only_getprojection_cases() -> list[dict[str, Any]]:
    """Record native-byte GetProjection outputs for each internal carrier."""

    return [
        _core_only_getprojection_case(
            mode, mode_id, _core_only_projection_input(mode)
        )
        for mode, mode_id, _initial in CORE_ONLY_RAW_MODES
    ]


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
def core_only_getprojection_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand typed GetProjection expected outputs over shared size patterns."""

    base_cases = {
        case["covers"][-1].rsplit(".", 1)[-1]: case
        for case in core_only_getprojection_cases()
    }
    expanded = []
    for mode, mode_id, _raw in CORE_ONLY_RAW_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, _core_only_sample_kind(mode), width, height, variant
            )
            zero = bytes(len(source))
            case = copy.deepcopy(base_cases[mode_id])
            case["case_id"] = (
                "PIL.Image.Image.getprojection.expected-output."
                f"{mode_id}.matrix-input-{variant}.matrix-size-{width}x{height}"
            )
            case["assets"] = [
                _write_target_only_matrix_asset(
                    source, assets_root, f"getprojection-{mode_id}-source"
                ),
                _write_target_only_matrix_asset(
                    zero, assets_root, f"getprojection-{mode_id}-zero"
                ),
            ]
            _set_projection_case_size(case, width, height)
            case["target_expectation"]["observations"][0]["value"] = (
                _core_only_projection_value(source, width, height)
            )
            case["target_expectation"]["observations"][1]["value"] = [
                [0] * width,
                [0] * height,
            ]
            expanded.append(case)
    return expanded


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _core_only_getprojection_case(
    mode: str, mode_id: str, source: bytes
) -> dict[str, Any]:
    zero = bytes(len(source))
    source_asset = f"getprojection-{mode_id}-source"
    zero_asset = f"getprojection-{mode_id}-zero"
    return {
        "case_id": (
            "PIL.Image.Image.getprojection.expected-output."
            f"{mode_id}.native-3x3"
        ),
        "surface": "PIL.Image.Image",
        "operation": "getprojection",
        "verification": "expected-output",
        "covers": [
            "PIL.Image.Image.getprojection.behavior.default",
            f"PIL.Image.Image.getprojection.mode.{mode_id}",
        ],
        "assets": [
            _target_output_inline_asset(source_asset, source),
            _target_output_inline_asset(zero_asset, zero),
        ],
        "steps": [
            _core_only_projection_image_step(mode, source_asset, "image"),
            _projection_call_step("image", "call"),
            _core_only_projection_image_step(mode, zero_asset, "zero-image"),
            _projection_call_step("zero-image", "zero-projection"),
        ],
        "observations": ["call", "zero-projection"],
        "target_expectation": {
            "observations": [
                {
                    "step_id": "call",
                    "value": _core_only_projection_value(source, 3, 3),
                },
                {
                    "step_id": "zero-projection",
                    "value": [[0] * 3, [0] * 3],
                },
            ]
        },
    }


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _projection_call_step(receiver: str, step_id: str) -> dict[str, Any]:
    return {
        "step_id": step_id,
        "surface": "PIL.Image.Image",
        "operation": "getprojection",
        "receiver": {"kind": "binding", "step_id": receiver},
        "arguments": {},
    }


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _set_projection_case_size(
    case: dict[str, Any], width: int, height: int
) -> None:
    for step in case["steps"]:
        if step["surface"] == "PIL.Image" and step["operation"] == "frombytes":
            step["arguments"]["size"]["value"] = [width, height]


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _core_only_projection_image_step(
    mode: str, asset_id: str, step_id: str
) -> dict[str, Any]:
    return {
        "step_id": step_id,
        "surface": "PIL.Image",
        "operation": "frombytes",
        "receiver": None,
        "arguments": {
            "mode": {"kind": "literal", "value": mode},
            "size": {"kind": "literal", "value": [3, 3]},
            "data": {"kind": "asset", "asset_id": asset_id},
        },
    }


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _core_only_projection_input(mode: str) -> bytes:
    channels = CORE_ONLY_CHANNELS[mode]
    sample_kind = _core_only_sample_kind(mode)
    sample_code = "H" if sample_kind == "u16n" else "f"
    pixel_format = f"={channels}{sample_code}"
    zero_pixel = [0] * channels
    first_nonzero = [1] * channels
    tail_nonzero = [0] * channels
    tail_nonzero[0] = 0x8000 if sample_kind == "u16n" else -0.0
    pixels = [zero_pixel.copy() for _ in range(9)]
    pixels[1] = first_nonzero
    pixels[8] = tail_nonzero
    return b"".join(struct.pack(pixel_format, *pixel) for pixel in pixels)


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _core_only_projection_value(
    source: bytes, width: int, height: int
) -> list[list[int]]:
    pixel_size = len(source) // (width * height)
    if pixel_size == 0 or len(source) != pixel_size * width * height:
        raise ValueError("GetProjection source bytes and dimensions must match")
    horizontal = [0] * width
    vertical = [0] * height
    for index, pixel in enumerate(
        source[offset : offset + pixel_size]
        for offset in range(0, len(source), pixel_size)
    ):
        if any(pixel):
            horizontal[index % width] = 1
            vertical[index // width] = 1
    return [horizontal, vertical]


def core_only_getbbox_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand CoreOnly GetBBox outputs across size and pixel-pattern inputs."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in core_only_getbbox_cases()
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, _raw in CORE_ONLY_RAW_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        sample_kind = _core_only_sample_kind(mode)
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(mode, sample_kind, width, height, variant)
            case = _target_only_matrix_case(
                base_case,
                source,
                width,
                height,
                variant,
                assets_root,
                case_suffix=mode_id,
            )
            case["target_expectation"]["observations"][0]["value"] = (
                _core_only_getbbox_value(mode, sample_kind, source, width, height)
            )
            expanded.append(case)
    return expanded


# VERIFY: source=reviewed@2026-11-13; parity=pass@migration-parity-dee7a1fa052b47138d0e3c735ad78c01; benchmark=n/a
def _core_only_getdata_bytes(mode: str, source: bytes) -> bytes:
    """Return GetData's byte projection in logical sample-band order."""

    if mode in {"ImageLumaA16", "ImageRgb16", "ImageRgba16"}:
        samples = np.frombuffer(source, dtype=np.dtype("=u2"))
        values = ((samples.astype(np.uint32) + 128) // 257).astype(np.uint8)
    elif mode in {"ImageRgb32F", "ImageRgba32F"}:
        samples = np.frombuffer(source, dtype=np.dtype("=f4"))
        clamped = np.where(
            samples < np.float32(1.0),
            np.fmax(samples, np.float32(0.0)),
            np.float32(1.0),
        )
        scaled = np.multiply(clamped, np.float32(255.0), dtype=np.float32)
        rounded = np.floor(
            np.add(scaled, np.float32(0.5), dtype=np.float32)
        )
        values = rounded.astype(np.uint8)
    else:
        raise ValueError(f"GetData has no CoreOnly projection for {mode}")

    return values.tobytes()


# VERIFY: source=reviewed@2026-11-13; parity=pass@migration-parity-dee7a1fa052b47138d0e3c735ad78c01; benchmark=n/a
def _core_only_getdata_expectation(
    mode: str,
    source: bytes,
    width: int,
    height: int,
) -> dict[str, Any]:
    """Encode typed GetData pixels compactly for target-only comparisons."""

    projected = _core_only_getdata_bytes(mode, source)
    return {
        "kind": "packed_pixels",
        "mode": mode,
        "size": [width, height],
        "bands": CORE_ONLY_CHANNELS[mode],
        "data": base64.b64encode(projected).decode("ascii"),
    }


# VERIFY: source=reviewed@2026-11-13; parity=pass@migration-parity-dee7a1fa052b47138d0e3c735ad78c01; benchmark=n/a
def core_only_getdata_cases() -> list[dict[str, Any]]:
    """Record GetData and flattened-data outputs for all CoreOnly carriers."""

    cases: list[dict[str, Any]] = []
    for operation in ("getdata", "get_flattened_data"):
        for mode, mode_id, raw in CORE_ONLY_RAW_MODES:
            encoded = base64.b64encode(raw).decode("ascii")
            cases.append(
                {
                    "case_id": (
                        f"PIL.Image.Image.{operation}.expected-output.{mode_id}"
                    ),
                    "surface": "PIL.Image.Image",
                    "operation": operation,
                    "verification": "expected-output",
                    "covers": [
                        f"PIL.Image.Image.{operation}.mode.{mode_id}"
                    ],
                    "assets": [
                        {
                            "id": "raw-mode-data",
                            "kind": "inline",
                            "encoding": "base64",
                            "data": encoded,
                            "sha256": hashlib.sha256(raw).hexdigest(),
                            "media_type": "application/octet-stream",
                        }
                    ],
                    "steps": [
                        {
                            "step_id": "image",
                            "surface": "PIL.Image",
                            "operation": "frombytes",
                            "receiver": None,
                            "arguments": {
                                "mode": {"kind": "literal", "value": mode},
                                "size": {"kind": "literal", "value": [1, 1]},
                                "data": {
                                    "kind": "asset",
                                    "asset_id": "raw-mode-data",
                                },
                            },
                        },
                        {
                            "step_id": "call",
                            "surface": "PIL.Image.Image",
                            "operation": operation,
                            "receiver": {"kind": "binding", "step_id": "image"},
                            "arguments": {},
                        },
                    ],
                    "observations": ["call"],
                    "target_expectation": {
                        "observations": [
                            {
                                "step_id": "call",
                                "value": _core_only_getdata_expectation(
                                    mode, raw, 1, 1
                                ),
                            }
                        ]
                    },
                }
            )
    return cases


# VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
def core_only_getdata_matrix_cases(
    assets_root: Path,
    operation: str,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand CoreOnly GetData outputs across the size/pattern matrix."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in core_only_getdata_cases()
        if case["operation"] == operation
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, _raw in CORE_ONLY_RAW_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        base_case = base_cases[mode_id]
        sample_kind = _core_only_sample_kind(mode)
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(mode, sample_kind, width, height, variant)
            case = _target_only_matrix_case(
                base_case,
                source,
                width,
                height,
                variant,
                assets_root,
                case_suffix=mode_id,
            )
            case["target_expectation"]["observations"][0]["value"] = (
                _core_only_getdata_expectation(mode, source, width, height)
            )
            expanded.append(case)
    return expanded


def _core_only_sample_kind(mode: str) -> str:
    if mode in {"ImageLumaA16", "ImageRgb16", "ImageRgba16"}:
        return "u16n"
    if mode in {"ImageRgb32F", "ImageRgba32F"}:
        return "f32n"
    raise ValueError(f"missing CoreOnly sample kind for {mode}")


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
def _core_only_histogram_raw(mode: str, samples: tuple[int | float, ...]) -> bytes:
    channels = CORE_ONLY_CHANNELS[mode]
    sample_code = "H" if _core_only_sample_kind(mode) == "u16n" else "f"
    pixel_format = f"={channels}{sample_code}"
    return b"".join(
        struct.pack(pixel_format, *([sample] * channels)) for sample in samples
    )


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
def _core_only_histogram_from_bins(
    mode: str,
    channel_bins: tuple[int, ...],
    mask: tuple[int, ...] | None = None,
) -> list[int]:
    if mask is not None and len(mask) != len(channel_bins):
        raise ValueError("histogram mask and recorded bins must have equal lengths")
    bands = [channel_bins] * CORE_ONLY_CHANNELS[mode]
    if mode == "ImageRgb32F":
        bands.append((255,) * len(channel_bins))
    histogram: list[int] = []
    for bins in bands:
        counts = [0] * 256
        for index, bin_index in enumerate(bins):
            if mask is None or mask[index] != 0:
                counts[bin_index] += 1
        histogram.extend(counts)
    return histogram


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
def _core_only_histogram_case(
    mode: str,
    mode_id: str,
    case_suffix: str,
    samples: tuple[int | float, ...],
    expected_bins: tuple[int, ...],
    mask: tuple[int, ...] | None = None,
) -> dict[str, Any]:
    if len(samples) != len(expected_bins):
        raise ValueError("histogram samples and expected bins must have equal lengths")
    raw = _core_only_histogram_raw(mode, samples)
    source_asset_id = "raw-mode-data"
    assets = [
        _target_output_inline_asset(source_asset_id, raw),
    ]
    steps = [
        {
            "step_id": "image",
            "surface": "PIL.Image",
            "operation": "frombytes",
            "receiver": None,
            "arguments": {
                "mode": {"kind": "literal", "value": mode},
                "size": {"kind": "literal", "value": [len(samples), 1]},
                "data": {"kind": "asset", "asset_id": source_asset_id},
            },
        }
    ]
    arguments: dict[str, Any] = {}
    if mask is not None:
        mask_asset_id = "histogram-mask"
        mask_raw = bytes(mask)
        assets.append(_target_output_inline_asset(mask_asset_id, mask_raw))
        steps.append(
            {
                "step_id": "mask",
                "surface": "PIL.Image",
                "operation": "frombytes",
                "receiver": None,
                "arguments": {
                    "mode": {"kind": "literal", "value": "L"},
                    "size": {"kind": "literal", "value": [len(samples), 1]},
                    "data": {"kind": "asset", "asset_id": mask_asset_id},
                },
            }
        )
        arguments["mask"] = {"kind": "binding", "step_id": "mask"}
    steps.append(
        {
            "step_id": "call",
            "surface": "PIL.Image.Image",
            "operation": "histogram",
            "receiver": {"kind": "binding", "step_id": "image"},
            "arguments": arguments,
        }
    )
    suffix = f".{case_suffix}" if case_suffix else ""
    return {
        "case_id": (
            "PIL.Image.Image.histogram.expected-output."
            f"{mode_id}{suffix}"
        ),
        "surface": "PIL.Image.Image",
        "operation": "histogram",
        "verification": "expected-output",
        "covers": [f"PIL.Image.Image.histogram.mode.{mode_id}"],
        "assets": assets,
        "steps": steps,
        "observations": ["call"],
        "target_expectation": {
            "observations": [
                {
                    "step_id": "call",
                    "value": _core_only_histogram_from_bins(
                        mode, expected_bins, mask
                    ),
                }
            ]
        },
    }


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
def core_only_histogram_cases() -> list[dict[str, Any]]:
    """Record CoreOnly u16/f32 bin edges and nonzero-mask outcomes."""

    cases = []
    for mode, mode_id, _raw in CORE_ONLY_RAW_MODES:
        if _core_only_sample_kind(mode) == "u16n":
            edge_samples = CORE_ONLY_HISTOGRAM_U16_SAMPLES
            edge_bins = CORE_ONLY_HISTOGRAM_U16_BINS
            masked_samples = (0, 129)
            masked_bins = (0, 1)
        else:
            edge_samples = CORE_ONLY_HISTOGRAM_F32_SAMPLES
            edge_bins = CORE_ONLY_HISTOGRAM_F32_BINS
            masked_samples = (-0.5, 0.5)
            masked_bins = (0, 128)
        cases.append(
            _core_only_histogram_case(
                mode, mode_id, "", edge_samples, edge_bins
            )
        )
        cases.append(
            _core_only_histogram_case(
                mode, mode_id, "masked-nonzero", masked_samples,
                masked_bins, (0, 1),
            )
        )
    return cases


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
def _core_only_histogram_matrix_value(
    mode: str,
    sample_kind: str,
    source: bytes,
) -> list[int]:
    channels = CORE_ONLY_CHANNELS[mode]
    sample_code = "H" if sample_kind == "u16n" else "f"
    pixel_format = f"={channels}{sample_code}"
    bands = [[] for _ in range(channels)]
    for pixel in struct.iter_unpack(pixel_format, source):
        for channel, sample in enumerate(pixel):
            if sample_kind == "u16n":
                bin_index = (int(sample) + 128) // 257
            else:
                bin_index = _core_only_f32_byte_bin(float(sample))
            bands[channel].append(bin_index)
    if mode == "ImageRgb32F":
        bands.append([255] * (len(source) // struct.calcsize(pixel_format)))
    histogram: list[int] = []
    for bins in bands:
        counts = [0] * 256
        for bin_index in bins:
            counts[bin_index] += 1
        histogram.extend(counts)
    return histogram


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _core_only_f32_byte_bin(sample: float) -> int:
    """Mirror the f32 multiply-and-round used by native CoreOnly Histogram."""

    normalized = max(sample, 0.0) if sample < 1.0 else 1.0
    scaled = struct.unpack("=f", struct.pack("=f", normalized * 255.0))[0]
    return math.floor(scaled + 0.5)


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
def core_only_histogram_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand CoreOnly Histogram across the shared size and input-pattern matrix."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in core_only_histogram_cases()
        if "masked-nonzero" not in case["case_id"]
    }
    expanded = []
    for mode, mode_id, _raw in CORE_ONLY_RAW_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        sample_kind = _core_only_sample_kind(mode)
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, variant
            )
            case = _target_only_matrix_case(
                base_case,
                source,
                width,
                height,
                variant,
                assets_root,
                case_suffix=mode_id,
            )
            case["target_expectation"]["observations"][0]["value"] = (
                _core_only_histogram_matrix_value(mode, sample_kind, source)
            )
            expanded.append(case)
    return expanded


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _target_output_inline_asset(asset_id: str, raw: bytes) -> dict[str, str]:
    return {
        "id": asset_id,
        "kind": "inline",
        "encoding": "base64",
        "data": base64.b64encode(raw).decode("ascii"),
        "sha256": hashlib.sha256(raw).hexdigest(),
        "media_type": "application/octet-stream",
    }


# VERIFY: source=reviewed@2026-11-14; parity=migration-parity-98309ff3437a4036ba57464b540e3700; benchmark=n/a
def _core_only_getbbox_value(
    mode: str,
    sample_kind: str,
    source: bytes,
    width: int,
    height: int,
) -> list[int] | None:
    """Record GetBBox's default alpha-only semantics for native alpha modes."""
    channels = _MODE_MATRIX_CHANNELS[mode]
    sample_formats = {"u16n": "=H", "f32n": "=f"}
    sample_format = sample_formats[sample_kind]
    pixel_format = f"{sample_format[0]}{channels}{sample_format[1]}"
    alpha_channel = {
        "ImageLumaA16": 1,
        "ImageRgba16": 3,
        "ImageRgba32F": 3,
    }.get(mode)
    item_size = struct.calcsize(sample_format)
    bounds = [width, height, -1, -1]
    for index, pixel in enumerate(struct.iter_unpack(pixel_format, source)):
        if sample_kind == "f32n":
            lanes = (alpha_channel,) if alpha_channel is not None else range(channels)
            pixel_nonzero = any(
                struct.unpack_from("=I", source, (index * channels + lane) * item_size)[0]
                != 0
                for lane in lanes
            )
        elif alpha_channel is not None:
            pixel_nonzero = pixel[alpha_channel] != 0
        else:
            pixel_nonzero = any(sample != 0 for sample in pixel)
        if pixel_nonzero:
            x = index % width
            y = index // width
            bounds[0] = min(bounds[0], x)
            bounds[1] = min(bounds[1], y)
            bounds[2] = max(bounds[2], x)
            bounds[3] = max(bounds[3], y)
    if bounds[2] < bounds[0]:
        return None
    return [bounds[0], bounds[1], bounds[2] + 1, bounds[3] + 1]


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def _core_only_matrix_pixel(
    sample_kind: str,
    variant: str,
    index: int,
    parity: int,
    channels: int,
    seed: int,
    pixel_format: str,
) -> bytes:
    values: list[int | float] = []
    for lane in range(channels):
        if sample_kind in {"u16n", "u16le", "u16be"}:
            if variant == "varied":
                sample = (index * 7919 + lane * 4051 + seed) & 0xFFFF
            elif variant == "seeded-noise":
                sample = seeded_noise_sample(index, seed, lane)
            elif variant == "checkerboard":
                sample = 0x1111 + lane * 0x101 if parity else 0xEEEE - lane * 0x101
            elif variant == "boundary":
                sample = (0, 1, 65534, 65535)[(index + lane + seed) & 3]
            else:
                raise ValueError(f"unknown CoreOnly matrix input pattern: {variant}")
        elif sample_kind == "f32n":
            if variant == "varied":
                sample = (((index * 31 + lane * 17 + seed) % 8191) - 4095) / 128.0
            elif variant == "seeded-noise":
                sample = (seeded_noise_sample(index, seed, lane) - 32768) / 128.0
            elif variant == "checkerboard":
                sample = (
                    (-1.0, 0.0, 0.5, 2048.0)[lane]
                    if parity
                    else (1.0, -0.5, 256.0, -2048.0)[lane]
                )
            elif variant == "boundary":
                sample = (-65504.0, -0.0, 0.0, 65504.0)[
                    (index + lane + seed) & 3
                ]
            else:
                raise ValueError(f"unknown CoreOnly matrix input pattern: {variant}")
        elif sample_kind == "i32n":
            if variant == "varied":
                sample = ((index * 7919 + seed) & 0xFFFF) - 32768
            elif variant == "seeded-noise":
                sample = seeded_noise_sample(index, seed) - 32768
            elif variant == "checkerboard":
                sample = -(2**31) if parity else 2**31 - 1
            elif variant == "boundary":
                sample = (-(2**31), -1, 0, 2**31 - 1)[(index + seed) & 3]
            else:
                raise ValueError(f"unknown CoreOnly matrix input pattern: {variant}")
        elif sample_kind == "u8":
            if variant == "varied":
                sample = (index * 31 + lane * 17 + seed) & 0xFF
            elif variant == "seeded-noise":
                sample = seeded_noise_sample(index, seed, lane) & 0xFF
            elif variant == "checkerboard":
                sample = 0xAA if parity else 0x55
            elif variant == "boundary":
                sample = (0, 1, 254, 255)[(index + lane + seed) & 3]
            else:
                raise ValueError(f"unknown CoreOnly matrix input pattern: {variant}")
        else:
            raise ValueError(f"unknown CoreOnly sample type: {sample_kind}")
        values.append(sample)
    return struct.pack(pixel_format, *values)


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
@lru_cache(maxsize=64)
def _core_only_matrix_cycle(
    sample_kind: str,
    variant: str,
    channels: int,
    seed: int,
    pixel_format: str,
    cycle_count: int,
) -> bytes:
    """Cache each bounded native sample pattern for reuse across operations."""

    cycle = bytearray()
    for index in range(cycle_count):
        cycle.extend(
            _core_only_matrix_pixel(
                sample_kind, variant, index, 0, channels, seed, pixel_format
            )
        )
    return bytes(cycle)


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def _core_only_matrix_input(
    mode: str,
    sample_kind: str,
    width: int,
    height: int,
    variant: str,
) -> bytes:
    """Create one deterministic native-sample matrix input pattern."""

    channels = _MODE_MATRIX_CHANNELS[mode]
    seed = int.from_bytes(hashlib.sha256(mode.encode("ascii")).digest()[:2], "big")
    sample_formats = {
        "u8": ("", "B"),
        "u16n": ("=", "H"),
        "u16le": ("<", "H"),
        "u16be": (">", "H"),
        "i32n": ("=", "i"),
        "f32n": ("=", "f"),
    }
    prefix, code = sample_formats[sample_kind]
    pixel_format = f"{prefix}{channels}{code}"
    pixel_size = struct.calcsize(pixel_format)
    pixel_count = width * height

    if variant == "impulse":
        peak = {
            "u8": 255,
            "u16n": 65535,
            "u16le": 65535,
            "u16be": 65535,
            "i32n": 2**31 - 1,
            "f32n": 1.0,
        }[sample_kind]
        first_pixel = struct.pack(pixel_format, *([peak] * channels))
        return first_pixel + bytes((pixel_count - 1) * pixel_size)

    if variant == "checkerboard":
        even = _core_only_matrix_pixel(
            sample_kind, variant, 0, 0, channels, seed, pixel_format
        )
        odd = _core_only_matrix_pixel(
            sample_kind, variant, 1, 1, channels, seed, pixel_format
        )
        even_row = (even + odd) * (width // 2) + even * (width & 1)
        odd_row = (odd + even) * (width // 2) + odd * (width & 1)
        raw = bytearray()
        for row in range(height):
            raw.extend(odd_row if row & 1 else even_row)
        return bytes(raw)

    if variant == "varied":
        period = {
            "u8": 256,
            "u16n": 65536,
            "u16le": 65536,
            "u16be": 65536,
            "i32n": 65536,
            "f32n": 8191,
        }[sample_kind]
    elif variant == "boundary":
        period = 4
    elif variant == "seeded-noise":
        period = 4096
    else:
        raise ValueError(f"unknown CoreOnly matrix input pattern: {variant}")

    cycle_count = min(pixel_count, period)
    cycle = _core_only_matrix_cycle(
        sample_kind,
        variant,
        channels,
        seed,
        pixel_format,
        cycle_count,
    )
    repeats, remainder = divmod(pixel_count, cycle_count)
    return bytes(cycle * repeats + cycle[: remainder * pixel_size])


def _nearest_axis_indices(source_size: int, output_size: int) -> list[int]:
    scale = source_size / output_size
    position = scale * 0.5
    indices = []
    for _ in range(output_size):
        indices.append(min(int(position), source_size - 1))
        position += scale
    return indices


def _nearest_native_samples(
    source: bytes,
    sample_kind: str,
    channels: int,
    source_size: tuple[int, int],
    output_size: tuple[int, int],
) -> bytes:
    """Record the exact nearest gather independently from the Resize code."""

    sample_size = 2 if sample_kind == "u16n" else 4
    pixel_size = channels * sample_size
    source_width, source_height = source_size
    output_width, output_height = output_size
    x_indices = _nearest_axis_indices(source_width, output_width)
    y_indices = _nearest_axis_indices(source_height, output_height)
    output = bytearray(output_width * output_height * pixel_size)
    destination_offset = 0
    for source_y in y_indices:
        for source_x in x_indices:
            source_offset = (source_y * source_width + source_x) * pixel_size
            output[destination_offset : destination_offset + pixel_size] = source[
                source_offset : source_offset + pixel_size
            ]
            destination_offset += pixel_size
    return bytes(output)


# VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=n/a
def _reduce_native_samples(
    source: bytes,
    mode: str,
    sample_kind: str,
    width: int,
    height: int,
    x_factor: int,
    y_factor: int,
) -> tuple[bytes, int, int]:
    """Record native typed box means without calling the target reducer."""

    channels = _MODE_MATRIX_CHANNELS[mode]
    prefix, sample_code = {
        "u16n": ("=", "H"),
        "u16le": ("<", "H"),
        "u16be": (">", "H"),
        "f32n": ("=", "f"),
    }[sample_kind]
    pixel_format = f"{prefix}{channels}{sample_code}"
    sample_size = struct.calcsize(f"{prefix}{sample_code}")
    pixel_size = channels * sample_size
    output_width = (width + x_factor - 1) // x_factor
    output_height = (height + y_factor - 1) // y_factor
    output = bytearray(output_width * output_height * pixel_size)
    destination_offset = 0

    for output_y in range(output_height):
        source_y = output_y * y_factor
        block_height = min(y_factor, height - source_y)
        for output_x in range(output_width):
            source_x = output_x * x_factor
            block_width = min(x_factor, width - source_x)
            sums = [0 if sample_kind != "f32n" else 0.0 for _ in range(channels)]
            for dy in range(block_height):
                for dx in range(block_width):
                    source_offset = (
                        ((source_y + dy) * width + source_x + dx) * pixel_size
                    )
                    samples = struct.unpack_from(pixel_format, source, source_offset)
                    for channel, sample in enumerate(samples):
                        sums[channel] += sample
            count = block_width * block_height
            if sample_kind == "f32n":
                values = [sample / count for sample in sums]
            else:
                values = [(sample + count // 2) // count for sample in sums]
            struct.pack_into(pixel_format, output, destination_offset, *values)
            destination_offset += pixel_size

    return bytes(output), output_width, output_height


# VERIFY: source=pending; parity=pending; benchmark=n/a
def _write_target_only_matrix_asset(
    data: bytes,
    assets_root: Path,
    asset_id: str = "resize-source",
) -> dict[str, str]:
    if _TARGET_ONLY_ASSET_WRITER is None:
        raise RuntimeError(
            "target-only parity assets must be sent through the PostgreSQL importer"
        )
    relative_name, digest = _TARGET_ONLY_ASSET_WRITER(data, assets_root)
    return {
        "id": asset_id,
        "kind": "ref_bytes",
        "path": relative_name,
        "sha256": digest,
        "media_type": "application/octet-stream",
    }


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def _core_only_matrix_points():
    for variant in MODE_SIZE_INPUT_VARIANTS:
        for width, height in MODE_SIZE_MATRIX_SIZES:
            if variant in MODE_SIZE_INPUT_VARIANTS_BY_SIZE[(width, height)]:
                yield variant, width, height


def _target_only_matrix_case(
    base_case: dict[str, Any],
    source: bytes,
    width: int,
    height: int,
    variant: str,
    assets_root: Path,
    case_suffix: str | None = None,
) -> dict[str, Any]:
    case = copy.deepcopy(base_case)
    prefix = case["case_id"].rsplit(".", 1)[0]
    suffix = f".{case_suffix}" if case_suffix is not None else ""
    case["case_id"] = (
        f"{prefix}{suffix}.matrix-input-{variant}.matrix-size-{width}x{height}"
    )
    asset_id = case["assets"][0]["id"]
    case["assets"] = [
        _write_target_only_matrix_asset(source, assets_root, asset_id)
    ]
    image_step = next(
        step
        for step in case["steps"]
        if step["surface"] == "PIL.Image" and step["operation"] == "frombytes"
    )
    image_step["arguments"]["size"]["value"] = [width, height]
    return case


def _core_only_brightness_output(
    mode: str,
    sample_kind: str,
    source: bytes,
    factor: float,
) -> bytes:
    channels = _MODE_MATRIX_CHANNELS[mode]
    sample_dtypes = {
        "u8": np.dtype("u1"),
        "u16n": np.dtype("=u2"),
        "u16le": np.dtype("<u2"),
        "u16be": np.dtype(">u2"),
        "i32n": np.dtype("=i4"),
        "f32n": np.dtype("=f4"),
    }
    dtype = sample_dtypes[sample_kind]
    samples = np.frombuffer(source, dtype=dtype).reshape(-1, channels)
    output = samples.copy()
    alpha_lane = channels - 1 if mode in {
        "ImageLumaA16", "ImageRgba16", "ImageRgba32F"
    } else None
    color_channels = channels - int(alpha_lane is not None)
    colors = samples[:, :color_channels].astype(np.float64)
    scaled = colors * factor
    if sample_kind in {"u8", "u16n", "u16le", "u16be"}:
        scaled = np.trunc(scaled)
        limit = 255 if sample_kind == "u8" else 65535
        np.clip(scaled, 0, limit, out=scaled)
    elif sample_kind == "i32n":
        scaled = np.trunc(scaled)
        np.clip(scaled, -(2**31), 2**31 - 1, out=scaled)
    output[:, :color_channels] = scaled.astype(dtype)
    return output.tobytes()


def brightness_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
    factor_names: set[str] | None = None,
) -> list[dict[str, Any]]:
    """Expand native high-depth Brightness with deterministic image inputs."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in brightness_target_output_cases()
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, *_outputs in BRIGHTNESS_TARGET_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, variant
            )
            for name, factor in (
                ("zero", 0.0),
                ("identity", 1.0),
                ("double", 2.0),
            ):
                if factor_names is not None and name not in factor_names:
                    continue
                case = _target_only_matrix_case(
                    base_case,
                    source,
                    width,
                    height,
                    variant,
                    assets_root,
                    case_suffix=f"factor-{name}",
                )
                result_step_id = f"result-{name}"
                result_step_ids = {
                    "result-zero", "result-identity", "result-double"
                }
                case["steps"] = [
                    step
                    for step in case["steps"]
                    if step["step_id"] not in result_step_ids
                    or step["step_id"] == result_step_id
                ]
                case["observations"] = [result_step_id]
                case["target_expectation"]["observations"] = [
                    {
                        "step_id": result_step_id,
                        "value": _native_image_result_record(
                            mode,
                            _core_only_brightness_output(
                                mode, sample_kind, source, factor
                            ),
                            width,
                            height,
                        ),
                    }
                ]
                expanded.append(case)
    return expanded


def chops_invert_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand raw stored-byte inversion across every target-only source mode."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in chops_invert_target_output_cases()
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _samples in CHOPS_INVERT_CORE_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, variant
            )
            case = _target_only_matrix_case(
                base_case, source, width, height, variant, assets_root
            )
            inverted = bytes(value ^ 0xFF for value in source)
            case["target_expectation"]["observations"][0]["value"] = (
                _native_image_result_record(mode, inverted, width, height)
            )
            expanded.append(case)
    return expanded


def _chops_invert_expected_output_case(
    base_case: dict[str, Any],
    mode: str,
    source: bytes,
    width: int,
    height: int,
    assets_root: Path,
    case_id: str,
) -> dict[str, Any]:
    case = copy.deepcopy(base_case)
    case["case_id"] = case_id
    case["assets"] = [
        _write_target_only_matrix_asset(source, assets_root, "invert-source")
    ]
    image_step = next(
        step
        for step in case["steps"]
        if step["surface"] == "PIL.Image" and step["operation"] == "frombytes"
    )
    image_step["arguments"]["size"]["value"] = [width, height]
    inverted = bytes(value ^ 0xFF for value in source)
    case["target_expectation"]["observations"][0]["value"] = (
        _native_image_result_record(mode, inverted, width, height)
    )
    return case


def chops_invert_avx512f_core_only_boundary_cases(
    assets_root: Path,
) -> list[dict[str, Any]]:
    """Freeze below-block, first-block, and scalar-tail outputs for typed modes."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in chops_invert_target_output_cases()
    }
    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _samples in CHOPS_INVERT_CORE_ONLY_MODES:
        bytes_per_pixel = _DIRECT_ROTATE_BYTES_PER_PIXEL[mode]
        first_vector_width = (64 + bytes_per_pixel - 1) // bytes_per_pixel
        widths = (
            ("below-block", max(1, 63 // bytes_per_pixel)),
            ("first-block", first_vector_width),
            ("scalar-tail", first_vector_width + 1),
        )
        for boundary, width in widths:
            source = _core_only_matrix_input(mode, sample_kind, width, 1, "boundary")
            case_id = (
                "PIL.ImageChops.invert.expected-output."
                f"{mode_id}.avx512f-{boundary}-{width}x1"
            )
            cases.append(
                _chops_invert_expected_output_case(
                    base_cases[mode_id],
                    mode,
                    source,
                    width,
                    1,
                    assets_root,
                    case_id,
                )
            )
    return cases


def chops_invert_avx512f_core_only_material_cases(
    assets_root: Path,
) -> list[dict[str, Any]]:
    """Build named target-only 1024x768 workloads for typed AVX-512F Invert."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in chops_invert_target_output_cases()
    }
    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _samples in CHOPS_INVERT_CORE_ONLY_MODES:
        width, height = 1024, 768
        source = _core_only_matrix_input(
            mode, sample_kind, width, height, "seeded-noise"
        )
        case_id = (
            "PIL.ImageChops.invert.expected-output."
            f"{mode_id}.avx512f-performance-material-1024x768"
        )
        cases.append(
            _chops_invert_expected_output_case(
                base_cases[mode_id],
                mode,
                source,
                width,
                height,
                assets_root,
                case_id,
            )
        )
    return cases


def chops_constant_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand the native high-depth Constant source contract over sizes."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in chops_constant_target_output_cases()
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _samples in CHOPS_CONSTANT_CORE_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(mode, sample_kind, width, height, variant)
            case = _target_only_matrix_case(
                base_case, source, width, height, variant, assets_root
            )
            constant = bytes([73]) * (width * height)
            case["target_expectation"]["observations"][0]["value"] = (
                _native_image_result_record("L", constant, width, height)
            )
            expanded.append(case)
    return expanded


def crop_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand typed Crop over every declared internal mode/size/pattern."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in crop_core_only_target_output_cases()
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, *_samples in CROP_CORE_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        channels = CORE_ONLY_CHANNELS[mode]
        sample_size = 2 if sample_kind == "u16n" else 4
        pixel_size = channels * sample_size
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, variant
            )
            left, top = width // 2, height // 2
            output_width, output_height = width - left, height - top
            output = bytearray(output_width * output_height * pixel_size)
            row_bytes = output_width * pixel_size
            for y in range(top, height):
                source_offset = (y * width + left) * pixel_size
                destination_offset = (y - top) * row_bytes
                output[destination_offset : destination_offset + row_bytes] = (
                    source[source_offset : source_offset + row_bytes]
                )
            case = _target_only_matrix_case(
                base_case, source, width, height, variant, assets_root
            )
            crop_step = next(
                step for step in case["steps"] if step["operation"] == "crop"
            )
            crop_step["arguments"]["box"]["value"] = [
                left, top, width, height
            ]
            case["target_expectation"]["observations"][0]["value"] = (
                _native_image_result_record(
                    mode, bytes(output), output_width, output_height
                )
            )
            expanded.append(case)
    return expanded


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
def _pad_core_only_output(
    source: bytes,
    fill: bytes,
    width: int,
    height: int,
) -> bytes:
    pixel_size = len(fill)
    if pixel_size == 0 or len(source) != width * height * pixel_size:
        raise ValueError("CoreOnly Pad source does not match its native pixel extent")
    row_size = width * pixel_size
    output = bytearray()
    for y in range(height):
        row_start = y * row_size
        output.extend(fill)
        output.extend(source[row_start : row_start + row_size])
        output.extend(fill)
    return bytes(output)


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
def pad_core_only_target_output_cases() -> list[dict[str, Any]]:
    """Record native fill casts and horizontal padding for internal modes."""

    source_pixels = {mode: raw for mode, _mode_id, raw in CORE_ONLY_RAW_MODES}
    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, color, fill_values in PAD_CORE_ONLY_MODES:
        source = source_pixels[mode] * 3
        fill = _native_samples(sample_kind, fill_values)
        output = _pad_core_only_output(source, fill, 3, 1)
        case_id = f"PIL.ImageOps.pad.expected-output.{mode_id}.native-fill"
        cases.append(
            {
                "case_id": case_id,
                "surface": "PIL.ImageOps",
                "operation": "pad",
                "verification": "expected-output",
                "covers": [f"PIL.ImageOps.pad.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "pad-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(source).decode("ascii"),
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [3, 1]},
                            "data": {"kind": "asset", "asset_id": "pad-source"},
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.ImageOps",
                        "operation": "pad",
                        "receiver": None,
                        "arguments": {
                            "image": {"kind": "binding", "step_id": "image"},
                            "size": {"kind": "literal", "value": [5, 1]},
                            "method": {"kind": "literal", "value": 0},
                            "color": {"kind": "literal", "value": color},
                            "centering": {
                                "kind": "literal",
                                "value": [0.5, 0.5],
                            },
                        },
                    },
                ],
                "observations": ["result"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result",
                            "value": _native_image_result_record(
                                mode, output, width=5, height=1
                            ),
                        }
                    ]
                },
            }
        )
    nonfinite_specs = (
        (
            "ImageRgb32F",
            "core-only-rgb32f",
            [math.nan, math.inf, -math.inf],
            (math.nan, math.inf, -math.inf),
        ),
        (
            "ImageRgba32F",
            "core-only-rgba32f",
            [math.nan, math.inf, -math.inf],
            (math.nan, math.inf, -math.inf, 1.0),
        ),
    )
    for mode, mode_id, color, fill_values in nonfinite_specs:
        base_case_id = f"PIL.ImageOps.pad.expected-output.{mode_id}.native-fill"
        case = copy.deepcopy(
            next(case for case in cases if case["case_id"] == base_case_id)
        )
        case["case_id"] = base_case_id.replace(
            ".native-fill", ".nonfinite-fill"
        )
        pad_step = next(
            step
            for step in case["steps"]
            if step["surface"] == "PIL.ImageOps" and step["operation"] == "pad"
        )
        pad_step["arguments"]["color"]["value"] = color
        fill = _native_samples("f32n", fill_values)
        output = _pad_core_only_output(source_pixels[mode] * 3, fill, 3, 1)
        case["target_expectation"]["observations"][0]["value"] = (
            _native_image_result_record(mode, output, width=5, height=1)
        )
        cases.append(case)
    return cases


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
def pad_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Record Pad fills and native row copies over the shared size matrix."""

    base_cases = {
        case["covers"][0].rsplit(".mode.", 1)[1]: case
        for case in pad_core_only_target_output_cases()
        if case["case_id"].endswith(".native-fill")
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _color, fill_values in PAD_CORE_ONLY_MODES:
        if selected_mode_id is not None and selected_mode_id != mode_id:
            continue
        fill = _native_samples(sample_kind, fill_values)
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, variant
            )
            case = _target_only_matrix_case(
                base_cases[mode_id], source, width, height, variant, assets_root
            )
            pad_step = next(
                step
                for step in case["steps"]
                if step["surface"] == "PIL.ImageOps"
                and step["operation"] == "pad"
            )
            pad_step["arguments"]["size"]["value"] = [width + 2, height]
            output = _pad_core_only_output(source, fill, width, height)
            case["target_expectation"]["observations"][0]["value"] = (
                _native_image_result_record(
                    mode, output, width=width + 2, height=height
                )
            )
            expanded.append(case)
    return expanded


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
def _expand_core_only_output(
    source: bytes,
    fill: bytes,
    width: int,
    height: int,
) -> tuple[bytes, int, int]:
    pixel_size = len(fill)
    if pixel_size == 0 or len(source) != width * height * pixel_size:
        raise ValueError("CoreOnly Expand source does not match its native pixel extent")
    output_width, output_height = width + 2, height + 2
    source_row_size = width * pixel_size
    fill_row = fill * output_width
    output = bytearray()
    for y in range(output_height):
        source_y = y - 1
        if source_y < 0 or source_y >= height:
            output.extend(fill_row)
            continue
        output.extend(fill)
        source_start = source_y * source_row_size
        output.extend(source[source_start : source_start + source_row_size])
        output.extend(fill)
    return bytes(output), output_width, output_height


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
def expand_core_only_target_output_cases() -> list[dict[str, Any]]:
    """Record native CoreOnly fill casts and one-pixel borders."""

    source_pixels = {mode: raw for mode, _mode_id, raw in CORE_ONLY_RAW_MODES}
    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, color, fill_values in EXPAND_CORE_ONLY_MODES:
        source = source_pixels[mode] * 3
        fill = _native_samples(sample_kind, fill_values)
        output, output_width, output_height = _expand_core_only_output(
            source, fill, 3, 1
        )
        case_id = f"PIL.ImageOps.expand.expected-output.{mode_id}.native-fill"
        cases.append(
            {
                "case_id": case_id,
                "surface": "PIL.ImageOps",
                "operation": "expand",
                "verification": "expected-output",
                "covers": [f"PIL.ImageOps.expand.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "expand-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(source).decode("ascii"),
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [3, 1]},
                            "data": {"kind": "asset", "asset_id": "expand-source"},
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.ImageOps",
                        "operation": "expand",
                        "receiver": None,
                        "arguments": {
                            "image": {"kind": "binding", "step_id": "image"},
                            "border": {"kind": "literal", "value": 1},
                            "fill": {"kind": "literal", "value": color},
                        },
                    },
                ],
                "observations": ["result"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result",
                            "value": _native_image_result_record(
                                mode, output, output_width, output_height
                            ),
                        }
                    ]
                },
            }
        )
    nonfinite_specs = (
        (
            "ImageRgb32F",
            "core-only-rgb32f",
            [math.nan, math.inf, -math.inf],
            (math.nan, math.inf, -math.inf),
        ),
        (
            "ImageRgba32F",
            "core-only-rgba32f",
            [math.nan, math.inf, -math.inf],
            (math.nan, math.inf, -math.inf, 1.0),
        ),
    )
    for mode, mode_id, color, fill_values in nonfinite_specs:
        base_case_id = f"PIL.ImageOps.expand.expected-output.{mode_id}.native-fill"
        case = copy.deepcopy(
            next(case for case in cases if case["case_id"] == base_case_id)
        )
        case["case_id"] = base_case_id.replace(".native-fill", ".nonfinite-fill")
        expand_step = next(
            step
            for step in case["steps"]
            if step["surface"] == "PIL.ImageOps" and step["operation"] == "expand"
        )
        expand_step["arguments"]["fill"]["value"] = color
        fill = _native_samples("f32n", fill_values)
        output, output_width, output_height = _expand_core_only_output(
            source_pixels[mode] * 3, fill, 3, 1
        )
        case["target_expectation"]["observations"][0]["value"] = (
            _native_image_result_record(mode, output, output_width, output_height)
        )
        cases.append(case)
    return cases


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
def expand_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Record native Expand fills across the shared CoreOnly matrix."""

    base_cases = {
        case["covers"][0].rsplit(".mode.", 1)[1]: case
        for case in expand_core_only_target_output_cases()
        if case["case_id"].endswith(".native-fill")
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _color, fill_values in EXPAND_CORE_ONLY_MODES:
        if selected_mode_id is not None and selected_mode_id != mode_id:
            continue
        fill = _native_samples(sample_kind, fill_values)
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, variant
            )
            case = _target_only_matrix_case(
                base_cases[mode_id], source, width, height, variant, assets_root
            )
            output, output_width, output_height = _expand_core_only_output(
                source, fill, width, height
            )
            case["target_expectation"]["observations"][0]["value"] = (
                _native_image_result_record(
                    mode, output, output_width, output_height
                )
            )
            expanded.append(case)
    return expanded


def chops_offset_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Expand circular Offset with native samples and nonzero x/y shifts."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in chops_offset_target_output_cases()
    }
    expanded: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _samples in CHOPS_DUPLICATE_CORE_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        channels = CORE_ONLY_CHANNELS[mode]
        sample_size = 2 if sample_kind == "u16n" else 4
        pixel_size = channels * sample_size
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, variant
            )
            output = bytearray(len(source))
            row_bytes = width * pixel_size
            for y in range(height):
                source_y = (y + 1) % height
                source_offset = source_y * row_bytes
                source_row = source[source_offset : source_offset + row_bytes]
                destination = y * row_bytes
                output[destination : destination + pixel_size] = source_row[-pixel_size:]
                output[destination + pixel_size : destination + row_bytes] = (
                    source_row[:-pixel_size]
                )
            case = _target_only_matrix_case(
                base_case, source, width, height, variant, assets_root
            )
            if variant == "varied" and (width, height) == (1024, 768):
                case["case_id"] = (
                    f"PIL.ImageChops.offset.expected-output.{mode_id}."
                    "avx512f-performance-material-1024x768"
                )
            elif variant == "varied" and (width, height) == (1, 1):
                case["case_id"] = (
                    f"PIL.ImageChops.offset.expected-output.{mode_id}."
                    "avx512f-fallback-1x1"
                )
            offset_step = next(
                step for step in case["steps"] if step["operation"] == "offset"
            )
            offset_step["arguments"]["xoffset"]["value"] = 1
            offset_step["arguments"]["yoffset"]["value"] = -1
            case["target_expectation"]["observations"][0]["value"] = (
                _native_image_result_record(mode, bytes(output), width, height)
            )
            expanded.append(case)
    return expanded


def resize_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Record native nearest-Resize outputs for internal high-depth modes."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _samples in CHOPS_DUPLICATE_CORE_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        for variant in MODE_SIZE_INPUT_VARIANTS:
            for width, height in MODE_SIZE_MATRIX_SIZES:
                if variant not in MODE_SIZE_INPUT_VARIANTS_BY_SIZE[(width, height)]:
                    continue
                output_size = (max(1, width // 2), max(1, height // 2))
                source = _core_only_matrix_input(
                    mode, sample_kind, width, height, variant
                )
                output = _nearest_native_samples(
                    source,
                    sample_kind,
                    CORE_ONLY_CHANNELS[mode],
                    (width, height),
                    output_size,
                )
                cases.append(
                    {
                        "case_id": (
                            "PIL.Image.Image.resize.expected-output."
                            f"{mode_id}.matrix-input-{variant}."
                            f"matrix-size-{width}x{height}"
                        ),
                        "surface": "PIL.Image.Image",
                        "operation": "resize",
                        "verification": "expected-output",
                        "covers": [f"PIL.Image.Image.resize.mode.{mode_id}"],
                        "assets": [
                            _write_target_only_matrix_asset(source, assets_root)
                        ],
                        "steps": [
                            {
                                "step_id": "image",
                                "surface": "PIL.Image",
                                "operation": "frombytes",
                                "receiver": None,
                                "arguments": {
                                    "mode": {"kind": "literal", "value": mode},
                                    "size": {
                                        "kind": "literal",
                                        "value": [width, height],
                                    },
                                    "data": {
                                        "kind": "asset",
                                        "asset_id": "resize-source",
                                    },
                                },
                            },
                            {
                                "step_id": "result",
                                "surface": "PIL.Image.Image",
                                "operation": "resize",
                                "receiver": {"kind": "binding", "step_id": "image"},
                                "arguments": {
                                    "size": {
                                        "kind": "literal",
                                        "value": list(output_size),
                                    },
                                    "resample": {"kind": "literal", "value": 0},
                                },
                            },
                        ],
                        "observations": ["result"],
                        "target_expectation": {
                            "observations": [
                                {
                                    "step_id": "result",
                                    "value": _native_image_result_record(
                                        mode, output, *output_size
                                    ),
                                }
                            ]
                        },
                    }
                )
    return cases


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def reduce_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
    selected_factor: str | None = None,
) -> list[dict[str, Any]]:
    """Record native typed Reduce outputs across the shared mode-size matrix."""

    factor_names = (
        (selected_factor,) if selected_factor is not None else tuple(REDUCE_MATRIX_FACTORS)
    )
    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind in REDUCE_CORE_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        for factor_name in factor_names:
            x_factor, y_factor = REDUCE_MATRIX_FACTORS[factor_name]
            for variant, width, height in _core_only_matrix_points():
                source = _core_only_matrix_input(
                    mode, sample_kind, width, height, variant
                )
                output, output_width, output_height = _reduce_native_samples(
                    source,
                    mode,
                    sample_kind,
                    width,
                    height,
                    x_factor,
                    y_factor,
                )
                cases.append(
                    {
                        "case_id": (
                            "PIL.Image.Image.reduce.expected-output."
                            f"{mode_id}.{factor_name}.matrix-input-{variant}."
                            f"matrix-size-{width}x{height}"
                        ),
                        "surface": "PIL.Image.Image",
                        "operation": "reduce",
                        "verification": "expected-output",
                        "covers": [f"PIL.Image.Image.reduce.mode.{mode_id}"],
                        "assets": [
                            _write_target_only_matrix_asset(
                                source, assets_root, "reduce-source"
                            )
                        ],
                        "steps": [
                            {
                                "step_id": "image",
                                "surface": "PIL.Image",
                                "operation": "frombytes",
                                "receiver": None,
                                "arguments": {
                                    "mode": {"kind": "literal", "value": mode},
                                    "size": {
                                        "kind": "literal",
                                        "value": [width, height],
                                    },
                                    "data": {
                                        "kind": "asset",
                                        "asset_id": "reduce-source",
                                    },
                                },
                            },
                            {
                                "step_id": "result",
                                "surface": "PIL.Image.Image",
                                "operation": "reduce",
                                "receiver": {"kind": "binding", "step_id": "image"},
                                "arguments": {
                                    "factor": {
                                        "kind": "literal",
                                        "value": [x_factor, y_factor],
                                    },
                                    "box": {"kind": "literal", "value": None},
                                },
                            },
                        ],
                        "observations": ["result"],
                        "target_expectation": {
                            "observations": [
                                {
                                    "step_id": "result",
                                    "value": _native_image_result_record(
                                        mode,
                                        output,
                                        output_width,
                                        output_height,
                                    ),
                                }
                            ]
                        },
                    }
                )
    return cases


def putdata_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Record native typed PutData writes across the CoreOnly size matrix."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, _samples in CHOPS_DUPLICATE_CORE_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        channels = CORE_ONLY_CHANNELS[mode]
        sample_format = "=H" if sample_kind == "u16n" else "=f"
        sample_size = struct.calcsize(sample_format)
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(mode, sample_kind, width, height, variant)
            output = bytearray(source)
            updates: list[list[int | float]] = []

            for pixel_index in range(min(width * height, 5)):
                start = pixel_index * channels * sample_size
                original = list(
                    struct.unpack_from(f"={channels}{'H' if sample_kind == 'u16n' else 'f'}", source, start)
                )
                if sample_kind == "u16n":
                    values: list[int | float] = [int(value) for value in original]
                    if pixel_index == 0:
                        values[0] = -1
                        values[-1] = 65536
                    elif pixel_index == 1:
                        values[0] = 70000
                        values[-1] = -70000
                    arity = channels
                    if mode in {"ImageRgb16", "ImageRgb32F"} and pixel_index == 0:
                        values.append(12345)
                        arity = 4
                    elif mode in {"ImageRgba16", "ImageRgba32F"} and pixel_index % 2 == 1:
                        arity = 3
                    normalized = values[: min(channels, arity)]
                    if channels == 4 and arity == 3:
                        normalized.append(65535)
                    normalized = [min(65535, max(0, int(value))) for value in normalized]
                    encoded = struct.pack("=4H" if channels == 4 else f"={channels}H", *normalized)
                    values = values[:arity]
                else:
                    values = [float(value) + (lane + 1) * 0.125 for lane, value in enumerate(original)]
                    arity = channels
                    if mode == "ImageRgb32F" and pixel_index == 0:
                        values.append(0.75)
                        arity = 4
                    elif mode == "ImageRgba32F" and pixel_index % 2 == 1:
                        arity = 3
                    normalized = [
                        float(value) for value in values[: min(channels, arity)]
                    ]
                    if channels == 4 and arity == 3:
                        normalized.append(1.0)
                    encoded = struct.pack(f"={channels}f", *normalized)
                    values = values[:arity]

                updates.append(values)
                output[start : start + channels * sample_size] = encoded

            case_id = (
                "PIL.Image.Image.putdata.expected-output."
                f"{mode_id}.matrix-input-{variant}.matrix-size-{width}x{height}"
            )
            # CoreOnly component tuples write native samples directly, so the
            # non-identity scale/offset below are intentionally not applied.
            cases.append(
                {
                    "case_id": case_id,
                    "surface": "PIL.Image.Image",
                    "operation": "putdata",
                    "verification": "expected-output",
                    "covers": [
                        "PIL.Image.Image.putdata.behavior.default",
                        f"PIL.Image.Image.putdata.mode.{mode_id}",
                    ],
                    "assets": [_write_target_only_matrix_asset(source, assets_root, "putdata-source")],
                    "steps": [
                        {
                            "step_id": "image",
                            "surface": "PIL.Image",
                            "operation": "frombytes",
                            "receiver": None,
                            "arguments": {
                                "mode": {"kind": "literal", "value": mode},
                                "size": {"kind": "literal", "value": [width, height]},
                                "data": {"kind": "asset", "asset_id": "putdata-source"},
                            },
                        },
                        {
                            "step_id": "call",
                            "surface": "PIL.Image.Image",
                            "operation": "putdata",
                            "receiver": {"kind": "binding", "step_id": "image"},
                            "arguments": {
                                "data": {"kind": "literal", "value": {"protocol": "list", "items": updates}},
                                "scale": {"kind": "literal", "value": 3.0},
                                "offset": {"kind": "literal", "value": -7.0},
                            },
                        },
                        {
                            "step_id": "observe-receiver",
                            "surface": "PIL.Image.Image",
                            "operation": "tobytes",
                            "receiver": {"kind": "binding", "step_id": "image"},
                            "arguments": {},
                        },
                    ],
                    "observations": ["call", "observe-receiver"],
                    "target_expectation": {
                        "observations": [
                            {"step_id": "call", "value": None},
                            {
                                "step_id": "observe-receiver",
                                "value": _native_bytes_result_record(bytes(output)),
                            }
                        ]
                    },
                }
            )
    cases.extend(
        putdata_core_only_full_frame_cases(assets_root, selected_mode_id)
    )
    return cases


def putdata_core_only_full_frame_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Exercise every native PutData lane in size-scaled full-frame writes."""

    cases: list[dict[str, Any]] = []
    for width, height in ((257, 193), (512, 384)):
        for variant in ("varied", "seeded-noise"):
            for mode, mode_id, sample_kind, _samples in CHOPS_DUPLICATE_CORE_ONLY_MODES:
                if selected_mode_id is not None and mode_id != selected_mode_id:
                    continue
                source = _core_only_matrix_input(
                    mode, sample_kind, width, height, variant
                )
                updates, output = _native_putdata_frame(mode, sample_kind, source)
                cases.append(
                    {
                        "case_id": (
                            "PIL.Image.Image.putdata.expected-output."
                            f"{mode_id}.full-frame.matrix-input-{variant}."
                            f"matrix-size-{width}x{height}"
                        ),
                        "surface": "PIL.Image.Image",
                        "operation": "putdata",
                        "verification": "expected-output",
                        "covers": [
                            "PIL.Image.Image.putdata.behavior.default",
                            f"PIL.Image.Image.putdata.mode.{mode_id}",
                        ],
                        "assets": [
                            _write_target_only_matrix_asset(
                                source, assets_root, "putdata-source"
                            )
                        ],
                        "steps": [
                            {
                                "step_id": "image",
                                "surface": "PIL.Image",
                                "operation": "frombytes",
                                "receiver": None,
                                "arguments": {
                                    "mode": {"kind": "literal", "value": mode},
                                    "size": {
                                        "kind": "literal",
                                        "value": [width, height],
                                    },
                                    "data": {
                                        "kind": "asset",
                                        "asset_id": "putdata-source",
                                    },
                                },
                            },
                            {
                                "step_id": "call",
                                "surface": "PIL.Image.Image",
                                "operation": "putdata",
                                    "receiver": {
                                        "kind": "binding",
                                        "step_id": "image",
                                    },
                                "arguments": {
                                    "data": {
                                        "kind": "literal",
                                            "value": {
                                                "protocol": "list",
                                                "items": updates,
                                            },
                                    },
                                    "scale": {"kind": "literal", "value": 3.0},
                                    "offset": {"kind": "literal", "value": -7.0},
                                },
                            },
                            {
                                "step_id": "observe-receiver",
                                "surface": "PIL.Image.Image",
                                "operation": "tobytes",
                                "receiver": {
                                    "kind": "binding",
                                    "step_id": "image",
                                },
                                "arguments": {},
                            },
                        ],
                        "observations": ["call", "observe-receiver"],
                        "target_expectation": {
                            "observations": [
                                {"step_id": "call", "value": None},
                                {
                                    "step_id": "observe-receiver",
                                    "value": _native_bytes_result_record(output),
                                }
                            ]
                        },
                    }
                )
    return cases


def _native_putdata_frame(
    mode: str, sample_kind: str, source: bytes
) -> tuple[list[int | list[int | float]], bytes]:
    """Build typed PutData values and independent native-sample output bytes."""

    channels = CORE_ONLY_CHANNELS[mode]
    sample_code = "H" if sample_kind == "u16n" else "f"
    sample_size = struct.calcsize(f"={sample_code}")
    output = bytearray(source)
    updates: list[int | list[int | float]] = []
    packed = 0x0002_0001_0006_0005
    for pixel_index in range(len(source) // (channels * sample_size)):
        start = pixel_index * channels * sample_size
        original = struct.unpack_from(f"={channels}{sample_code}", source, start)
        if sample_kind == "u16n" and pixel_index == 2:
            updates.append(packed)
            output[start : start + channels * sample_size] = packed.to_bytes(
                8, "little"
            )[: channels * sample_size]
            continue
        if sample_kind == "u16n":
            values = [int(sample) for sample in original]
            if pixel_index == 0:
                values[0], values[-1] = -1, 65536
            elif pixel_index == 1:
                values[0], values[-1] = 70000, -70000
            else:
                delta = ((pixel_index % 31) - 15) * 7
                values = [sample + delta for sample in values]
            arity = channels
            if mode == "ImageRgb16" and pixel_index == 0:
                values.append(12345)
                arity = 4
            elif mode == "ImageRgba16" and pixel_index % 2 == 1:
                arity = 3
            normalized = [
                min(65535, max(0, value))
                for value in values[: min(channels, arity)]
            ]
            if channels == 4 and arity == 3:
                normalized.append(65535)
            encoded = struct.pack(f"={channels}H", *normalized)
            updates.append(values[:arity])
        else:
            values = [
                float(sample) + (lane + 1) * 0.125
                for lane, sample in enumerate(original)
            ]
            arity = channels
            if mode == "ImageRgb32F" and pixel_index == 0:
                values.append(0.75)
                arity = 4
            elif mode == "ImageRgba32F" and pixel_index % 2 == 1:
                arity = 3
            normalized = values[: min(channels, arity)]
            if channels == 4 and arity == 3:
                normalized.append(1.0)
            encoded = struct.pack(f"={channels}f", *normalized)
            updates.append(values[:arity])
        output[start : start + channels * sample_size] = encoded
    return updates, bytes(output)


def chops_constant_target_output_cases() -> list[dict[str, Any]]:
    """Return fixed L-mode Constant outputs for internal source identities."""

    cases: list[dict[str, Any]] = []
    value = 73
    expected = bytes([value]) * 3
    for mode, mode_id, sample_kind, samples in CHOPS_CONSTANT_CORE_ONLY_MODES:
        source = _native_samples(sample_kind, samples)
        cases.append(
            {
                "case_id": (
                    "PIL.ImageChops.constant.expected-output."
                    f"{mode_id}.native-3x1"
                ),
                "surface": "PIL.ImageChops",
                "operation": "constant",
                "verification": "expected-output",
                "covers": [f"PIL.ImageChops.constant.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "constant-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(source).decode("ascii"),
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [3, 1]},
                            "data": {
                                "kind": "asset",
                                "asset_id": "constant-source",
                            },
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.ImageChops",
                        "operation": "constant",
                        "receiver": None,
                        "arguments": {
                            "image": {"kind": "binding", "step_id": "image"},
                            "value": {"kind": "literal", "value": value},
                        },
                    },
                ],
                "observations": ["result"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result",
                            "value": _native_image_result_record("L", expected),
                        }
                    ]
                },
            }
        )
    return cases


def chops_binary_target_output_cases() -> list[dict[str, Any]]:
    """Record internal high-depth rejection contracts in both input positions."""

    cases = []
    for operation in CHOPS_BINARY_OPERATIONS:
        for mode, mode_id, raw in CORE_ONLY_RAW_MODES:
            for invalid_position in ("image1", "image2"):
                image1_mode, image2_mode = (
                    (mode, "L") if invalid_position == "image1" else ("L", mode)
                )
                error_message = (
                    "image has wrong mode"
                    if invalid_position == "image1"
                    else "images do not match"
                )
                expected_error = {
                    "kind": "expected_error",
                    "mode": image1_mode,
                    "size": [1, 1],
                    "error": {
                        "class": "ValueError",
                        "kind": "invalid_argument",
                        "message": error_message,
                        "stage": "call",
                        "code": None,
                    },
                }
                cases.append(
                    _chops_binary_target_case(
                        operation,
                        mode,
                        mode_id,
                        raw if invalid_position == "image1" else b"\x00",
                        raw if invalid_position == "image2" else b"\x00",
                        (1, 1),
                        expected_error,
                        f"rejected-{invalid_position}",
                        image1_mode=image1_mode,
                        image2_mode=image2_mode,
                    )
                )
    return cases


def chops_logical_target_output_cases() -> list[dict[str, Any]]:
    """Record CoreOnly mode rejections for logical Chops through Python."""

    cases = []
    one_mode_raw = b"\x00"
    for operation in CHOPS_LOGICAL_OPERATIONS:
        for mode, mode_id, raw in CORE_ONLY_RAW_MODES:
            expected_error = {
                "kind": "expected_error",
                "mode": mode,
                "size": [1, 1],
                "error": {
                    "class": "ValueError",
                    "kind": "invalid_argument",
                    "message": "image has wrong mode",
                    "stage": "call",
                    "code": None,
                },
            }
            for invalid_position in ("image1", "image2"):
                inputs = {
                    "image1": ("1", one_mode_raw),
                    "image2": ("1", one_mode_raw),
                }
                inputs[invalid_position] = (mode, raw)
                cases.append(
                    _chops_binary_target_case(
                        operation,
                        mode,
                        mode_id,
                        inputs["image1"][1],
                        inputs["image2"][1],
                        (1, 1),
                        expected_error,
                        f"rejected-{invalid_position}",
                        image1_mode=inputs["image1"][0],
                        image2_mode=inputs["image2"][0],
                    )
                )
    return cases


def _chops_binary_target_case(
    operation: str,
    mode: str,
    mode_id: str,
    left: bytes,
    right: bytes,
    size: tuple[int, int],
    expected: dict[str, Any],
    label: str,
    *,
    image1_mode: str | None = None,
    image2_mode: str | None = None,
) -> dict[str, Any]:
    assets = []
    for asset_id, raw in (("image1-data", left), ("image2-data", right)):
        assets.append(
            {
                "id": asset_id,
                "kind": "inline",
                "encoding": "base64",
                "data": base64.b64encode(raw).decode("ascii"),
                "sha256": hashlib.sha256(raw).hexdigest(),
                "media_type": "application/octet-stream",
            }
        )
    input_modes = (image1_mode or mode, image2_mode or mode)
    steps = [
        {
            "step_id": step_id,
            "surface": "PIL.Image",
            "operation": "frombytes",
            "receiver": None,
            "arguments": {
                "mode": {"kind": "literal", "value": input_mode},
                "size": {"kind": "literal", "value": list(size)},
                "data": {"kind": "asset", "asset_id": asset_id},
            },
        }
        for step_id, asset_id, input_mode in (
            ("image1", "image1-data", input_modes[0]),
            ("image2", "image2-data", input_modes[1]),
        )
    ]
    steps.append(
        {
            "step_id": "result",
            "surface": "PIL.ImageChops",
            "operation": operation,
            "receiver": None,
            "arguments": {
                "image1": {"kind": "binding", "step_id": "image1"},
                "image2": {"kind": "binding", "step_id": "image2"},
            },
        }
    )
    return {
        "case_id": (
            f"PIL.ImageChops.{operation}.expected-output."
            f"{mode_id}.{label}"
        ),
        "surface": "PIL.ImageChops",
        "operation": operation,
        "verification": "expected-output",
        "covers": [f"PIL.ImageChops.{operation}.mode.{mode_id}"],
        "assets": assets,
        "steps": steps,
        "observations": ["result"],
        "target_expectation": {
            "observations": [{"step_id": "result", "value": expected}]
        },
    }


def chops_offset_target_output_cases() -> list[dict[str, Any]]:
    """Return fixed native-sample outputs for internal-only modes."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, samples in CHOPS_OFFSET_CORE_ONLY_MODES:
        source = _native_samples(sample_kind, samples)
        pixel_size = len(source) // 3
        shifted = source[2 * pixel_size :] + source[: 2 * pixel_size]
        cases.append(
            {
                "case_id": (
                    "PIL.ImageChops.offset.expected-output."
                    f"{mode_id}.native-3x1"
                ),
                "surface": "PIL.ImageChops",
                "operation": "offset",
                "verification": "expected-output",
                "covers": [f"PIL.ImageChops.offset.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "offset-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(source).decode("ascii"),
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [3, 1]},
                            "data": {"kind": "asset", "asset_id": "offset-source"},
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.ImageChops",
                        "operation": "offset",
                        "receiver": None,
                        "arguments": {
                            "image": {"kind": "binding", "step_id": "image"},
                            "xoffset": {"kind": "literal", "value": 1},
                            "yoffset": {"kind": "literal", "value": 0},
                        },
                    },
                ],
                "observations": ["result"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result",
                            "value": _native_image_result_record(mode, shifted),
                        }
                    ]
                },
            }
        )
    return cases


def _brightness_result_record(
    mode: str,
    sample_kind: str,
    samples: tuple[int | float, ...],
) -> dict[str, Any]:
    return _native_image_result_record(mode, _native_samples(sample_kind, samples))


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def _native_image_result_record(
    mode: str,
    raw: bytes,
    width: int = 3,
    height: int = 1,
    *,
    info: Any = _DEFAULT_TARGET_IMAGE_INFO,
) -> dict[str, Any]:
    return {
        "kind": "image",
        "mode": mode,
        "size": [width, height],
        "format": None,
        "info": {} if info is _DEFAULT_TARGET_IMAGE_INFO else info,
        "palette": _native_bytes_result_record(b"") if mode in {"P", "PA"} else None,
        "bytes": base64.b64encode(raw).decode("ascii"),
    }


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def point_l_to_rgb_target_expectation(
    source: bytes,
    lut: Sequence[int],
    width: int,
    height: int,
) -> dict[str, Any]:
    """Record the Rust-only callable L-to-RGB Point output."""

    if len(lut) != 768:
        raise ValueError("L-to-RGB Point target LUT must contain 768 entries")
    if len(source) != width * height:
        raise ValueError("L-to-RGB Point source size does not match its dimensions")
    output = bytearray(len(source) * 3)
    for pixel, sample in enumerate(source):
        destination = pixel * 3
        output[destination] = lut[sample]
        output[destination + 1] = lut[256 + sample]
        output[destination + 2] = lut[512 + sample]
    output_bytes = bytes(output)
    return {
        "observations": [
            {
                "step_id": "call",
                "value": _native_image_result_record(
                    "RGB", output_bytes, width, height
                ),
            },
            {
                "step_id": "observe-result",
                "value": _native_bytes_result_record(output_bytes),
            },
        ]
    }


# VERIFY: source=reviewed@2026-11-15; parity=pending; benchmark=n/a
def _native_bytes_result_record(raw: bytes) -> dict[str, Any]:
    """Encode the public byte value returned by Image.tobytes()."""

    return {
        "kind": "bytes",
        "encoding": "base64",
        "data": base64.b64encode(raw).decode("ascii"),
    }


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def i32_filter_identity_target_expectation(
    width: int,
    height: int,
    sample: int,
) -> dict[str, Any]:
    """Record the native I32 output for an identity Kernel (NO_PILLOW_SUPPORT)."""

    if width <= 0 or height <= 0:
        raise ValueError("I32 Filter identity dimensions must be positive")
    if isinstance(sample, bool) or not isinstance(sample, int):
        raise TypeError("I32 Filter identity sample must be an integer")
    if not -(1 << 31) <= sample < (1 << 31):
        raise ValueError("I32 Filter identity sample must fit a signed 32-bit value")

    raw = struct.pack("<i", sample) * (width * height)
    return {
        "observations": [
            {
                "step_id": "observe-result",
                "value": _native_bytes_result_record(raw),
            }
        ]
    }


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=pending
def convert_to_one_i16_target_expectation(
    samples: Sequence[int],
    width: int,
    height: int,
    *,
    dither: bool,
) -> dict[str, Any]:
    """Record Rust-only native-u16 to Pillow-1 output (NO_PILLOW_SUPPORT)."""
    pixel_count = width * height
    if width < 0 or height < 0 or len(samples) != pixel_count:
        raise ValueError("I;16 Convert-to-One samples do not match the image extent")
    clipped = []
    for sample in samples:
        if not 0 <= sample <= 65535:
            raise ValueError("I;16 Convert-to-One samples must be unsigned 16-bit values")
        clipped.append(min(sample, 255))

    return convert_to_one_gray_target_expectation(
        clipped,
        width,
        height,
        dither=dither,
    )


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def convert_to_one_high_depth_target_expectation(
    mode: str,
    raw: bytes,
    width: int,
    height: int,
    *,
    dither: bool,
) -> dict[str, Any]:
    """Record typed CoreOnly high-depth Convert-to-One output (NO_PILLOW_SUPPORT)."""
    layout = {
        "ImageLumaA16": "=HH",
        "ImageRgb16": "=HHH",
        "ImageRgba16": "=HHHH",
        "ImageRgb32F": "=fff",
        "ImageRgba32F": "=ffff",
    }.get(mode)
    if layout is None:
        raise ValueError(f"unsupported high-depth Convert-to-One mode: {mode}")
    pixel_format = layout
    pixel_count = width * height
    pixel_size = struct.calcsize(pixel_format)
    if width < 0 or height < 0 or len(raw) != pixel_count * pixel_size:
        raise ValueError("high-depth Convert-to-One samples do not match the image extent")

    gray_samples: list[int] = []
    for pixel in struct.iter_unpack(pixel_format, raw):
        if mode == "ImageLumaA16":
            gray_samples.append((int(pixel[0]) + 128) // 257)
            continue
        if mode in {"ImageRgb16", "ImageRgba16"}:
            rgb = tuple((int(sample) + 128) // 257 for sample in pixel[:3])
        else:
            rgb = tuple(_rust_f32_to_u8(float(sample)) for sample in pixel[:3])
        gray_samples.append(
            (19_595 * rgb[0] + 38_470 * rgb[1] + 7_471 * rgb[2]) >> 16
        )
    if len(gray_samples) != pixel_count:
        raise ValueError("high-depth Convert-to-One pixel layout was invalid")
    return convert_to_one_gray_target_expectation(
        gray_samples,
        width,
        height,
        dither=dither,
    )


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _rust_f32_to_u8(sample: float) -> int:
    """Match the native f32 multiply-then-round projection to an RGB8 lane."""
    normalized = max(sample, 0.0) if sample < 1.0 else 1.0
    scaled = struct.unpack("=f", struct.pack("=f", normalized * 255.0))[0]
    return min(255, max(0, math.floor(scaled + 0.5)))


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def convert_to_one_gray_target_expectation(
    samples: Sequence[int],
    width: int,
    height: int,
    *,
    dither: bool,
) -> dict[str, Any]:
    """Pack precomputed byte-luma samples using Rust's direct One conversion."""
    pixel_count = width * height
    if width < 0 or height < 0 or len(samples) != pixel_count:
        raise ValueError("Convert-to-One gray samples do not match the image extent")
    if any(not 0 <= sample <= 255 for sample in samples):
        raise ValueError("Convert-to-One gray samples must be bytes")

    output = [0] * pixel_count
    if not dither:
        output = [255 if sample >= 128 else 0 for sample in samples]
    else:
        errors = [0] * (width + 1)
        for y in range(height):
            carry = 0
            delayed_five = 0
            delayed_one = 0
            row_start = y * width
            for x in range(width):
                error = carry + errors[x + 1]
                quotient = error // 16 if error >= 0 else -((-error) // 16)
                value = max(0, min(255, samples[row_start + x] + quotient))
                quantized = 255 if value > 128 else 0
                output[row_start + x] = quantized
                carry = value - quantized
                original_error = carry
                doubled = carry + carry
                carry += doubled
                errors[x] = carry + delayed_five
                carry += doubled
                delayed_five = carry + delayed_one
                delayed_one = original_error
                carry += doubled
            errors[width] = delayed_five

    row_bytes = (width + 7) // 8
    packed = bytearray(row_bytes * height)
    for y in range(height):
        row_start = y * width
        packed_start = y * row_bytes
        for x in range(width):
            if output[row_start + x]:
                packed[packed_start + x // 8] |= 1 << (7 - x % 8)
    raw = bytes(packed)
    return {
        "observations": [
            {
                "step_id": "call",
                "value": _native_image_result_record("1", raw, width, height),
            },
            {"step_id": "materialize", "value": _native_bytes_result_record(raw)},
        ]
    }


# VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
def f32_to_i32_conversion_target_output_cases() -> list[dict[str, Any]]:
    """Record Rust's deterministic F32-to-I32 cast on Pillow-undefined inputs."""

    width = 9
    source = b"".join(
        (
            struct.pack("<f", -math.inf),
            struct.pack("<f", math.inf),
            struct.pack("<I", 0x7FC12345),
            struct.pack("<f", -2147483904.0),
            struct.pack("<f", -2147483648.0),
            struct.pack("<f", -1.75),
            struct.pack("<f", -0.75),
            struct.pack("<f", 2147483520.0),
            struct.pack("<f", 2147483648.0),
        )
    )
    output = struct.pack(
        "<9i",
        -2147483648,
        2147483647,
        0,
        -2147483648,
        -2147483648,
        -1,
        0,
        2147483520,
        2147483647,
    )
    return [
        {
            "case_id": (
                "PIL.Image.Image.convert.expected-output."
                "f32-to-i-rust-cast-edges"
            ),
            "surface": "PIL.Image.Image",
            "operation": "convert",
            "verification": "expected-output",
            "covers": [
                "PIL.Image.Image.convert.edge.f32-to-i-rust-defined-cast"
            ],
            "assets": [
                {
                    "id": "f32-to-i-source",
                    "kind": "inline",
                    "encoding": "base64",
                    "data": base64.b64encode(source).decode("ascii"),
                    "sha256": hashlib.sha256(source).hexdigest(),
                    "media_type": "application/octet-stream",
                }
            ],
            "steps": [
                {
                    "step_id": "image",
                    "surface": "PIL.Image",
                    "operation": "frombytes",
                    "receiver": None,
                    "arguments": {
                        "mode": {"kind": "literal", "value": "F"},
                        "size": {"kind": "literal", "value": [width, 1]},
                        "data": {"kind": "asset", "asset_id": "f32-to-i-source"},
                    },
                },
                {
                    "step_id": "call",
                    "surface": "PIL.Image.Image",
                    "operation": "convert",
                    "receiver": {"kind": "binding", "step_id": "image"},
                    "arguments": {"mode": {"kind": "literal", "value": "I"}},
                },
                {
                    "step_id": "materialize",
                    "surface": "PIL.Image.Image",
                    "operation": "tobytes",
                    "receiver": {"kind": "binding", "step_id": "call"},
                    "arguments": {},
                },
            ],
            "observations": ["call", "materialize"],
            "target_expectation": {
                "observations": [
                    {
                        "step_id": "call",
                        "value": _native_image_result_record(
                            "I", output, width, 1
                        ),
                    },
                    {
                        "step_id": "materialize",
                        "value": _native_bytes_result_record(output),
                    },
                ]
            },
        }
    ]


# VERIFY: source=reviewed@2026-11-15; parity=pass@migration-parity-54c98805e1054be395b820ac3ca85406; benchmark=n/a
def resize_i16_reducing_gap_target_expectation(
    mode: str,
    resample: int,
    variant: str,
) -> dict[str, Any] | None:
    """Return one frozen output for an I;16 reducing-gap extension route."""
    encoded = _RESIZE_I16_REDUCING_GAP_TARGET_OUTPUTS.get((mode, resample, variant))
    if encoded is None:
        return None
    raw = base64.b64decode(encoded, validate=True)
    if len(raw) != 30:
        raise ValueError("I;16 Resize snapshots must contain a 5 × 3 u16 output")
    return {
        "observations": [
            {
                "step_id": "call",
                "value": _native_image_result_record(mode, raw, 5, 3),
            },
            {
                "step_id": "materialize",
                "value": _native_bytes_result_record(raw),
            },
        ]
    }


def _native_samples(sample_kind: str, samples: tuple[int | float, ...]) -> bytes:
    if sample_kind == "u8":
        return bytes(int(sample) for sample in samples)
    if sample_kind == "i32n":
        return struct.pack(f"={len(samples)}i", *(int(sample) for sample in samples))
    if sample_kind == "f32n":
        return struct.pack(f"={len(samples)}f", *(float(sample) for sample in samples))
    if sample_kind == "u16n":
        return struct.pack(f"={len(samples)}H", *(int(sample) for sample in samples))
    if sample_kind == "u16le":
        return struct.pack(f"<{len(samples)}H", *(int(sample) for sample in samples))
    if sample_kind == "u16be":
        return struct.pack(f">{len(samples)}H", *(int(sample) for sample in samples))
    raise ValueError(f"unknown native sample kind: {sample_kind}")


def crop_core_only_target_output_cases() -> list[dict[str, Any]]:
    """Return fixed Crop outputs for each internal native pixel carrier."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, source_samples, output_samples in CROP_CORE_ONLY_MODES:
        source = _native_samples(sample_kind, source_samples)
        encoded_source = base64.b64encode(source).decode("ascii")
        output = _native_samples(sample_kind, output_samples)
        cases.append(
            {
                "case_id": (
                    f"PIL.Image.Image.crop.expected-output.{mode_id}.right-column-2x2"
                ),
                "surface": "PIL.Image.Image",
                "operation": "crop",
                "verification": "expected-output",
                "covers": [f"PIL.Image.Image.crop.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "crop-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": encoded_source,
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [2, 2]},
                            "data": {"kind": "asset", "asset_id": "crop-source"},
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.Image.Image",
                        "operation": "crop",
                        "receiver": {"kind": "binding", "step_id": "image"},
                        "arguments": {
                            "box": {"kind": "literal", "value": [1, 0, 2, 2]}
                        },
                    },
                ],
                "observations": ["result"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result",
                            "value": _native_image_result_record(
                                mode, output, width=1, height=2
                            ),
                        }
                    ]
                },
            }
        )
    return cases


def crop_pillow_mode_parity_cases() -> list[dict[str, Any]]:
    """Return nonzero Pillow-oracle Crop workflows for all 20 Pillow modes."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, samples in CROP_PILLOW_MODE_CASES:
        source = (
            bytes(int(sample) for sample in samples)
            if sample_kind == "raw"
            else _native_samples(sample_kind, samples)
        )
        cases.append(
            {
                "case_id": f"PIL.Image.Image.crop.mode.{mode_id}",
                "surface": "PIL.Image.Image",
                "operation": "crop",
                "covers": [f"PIL.Image.Image.crop.mode.{mode_id}"],
                "assets": [
                    {
                        "id": "crop-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(source).decode("ascii"),
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [2, 2]},
                            "data": {"kind": "asset", "asset_id": "crop-source"},
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.Image.Image",
                        "operation": "crop",
                        "receiver": {"kind": "binding", "step_id": "image"},
                        "arguments": {
                            "box": {"kind": "literal", "value": [1, 0, 2, 2]}
                        },
                    },
                ],
                "observations": ["result"],
            }
        )
    return cases


def sharpness_core_only_cases() -> list[dict[str, Any]]:
    """Return recorded native Sharpness results through public Python calls."""

    cases: list[dict[str, Any]] = []
    for (
        mode,
        mode_id,
        sample_kind,
        center,
        degenerate,
        sharpened,
    ) in SHARPNESS_CORE_ONLY_MODES:
        source = _sharpness_impulse(mode, sample_kind, center)
        encoded_source = base64.b64encode(source).decode("ascii")
        factors = (
            ("degenerate", 0.0, degenerate),
            ("identity", 1.0, center),
            ("sharpened", 2.0, sharpened),
        )
        cases.append(
            {
                "case_id": (
                    "PIL.ImageEnhance.Sharpness.expected-output."
                    f"{mode_id}.impulse-3x3"
                ),
                "surface": "PIL.ImageEnhance.Sharpness",
                "operation": "enhance",
                "verification": "expected-output",
                "covers": [
                    f"PIL.ImageEnhance.Sharpness.enhance.mode.{mode_id}",
                ],
                "assets": [
                    {
                        "id": "sharpness-source",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": encoded_source,
                        "sha256": hashlib.sha256(source).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [3, 3]},
                            "data": {
                                "kind": "asset",
                                "asset_id": "sharpness-source",
                            },
                        },
                    },
                    {
                        "step_id": "enhancer",
                        "surface": "PIL.ImageEnhance",
                        "operation": "Sharpness",
                        "receiver": None,
                        "arguments": {
                            "image": {"kind": "binding", "step_id": "image"},
                        },
                    },
                    *[
                        {
                            "step_id": "result-" + factor_name,
                            "surface": "PIL.ImageEnhance.Sharpness",
                            "operation": "enhance",
                            "receiver": {"kind": "binding", "step_id": "enhancer"},
                            "arguments": {
                                "factor": {"kind": "literal", "value": factor}
                            },
                        }
                        for factor_name, factor, _expected_center in factors
                    ],
                ],
                "observations": [
                    "result-" + factor_name
                    for factor_name, _factor, _expected_center in factors
                ],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "result-" + factor_name,
                            "value": _sharpness_result_record(
                                mode,
                                sample_kind,
                                expected_center,
                            ),
                        }
                        for factor_name, _factor, expected_center in factors
                    ]
                },
            }
        )
    return cases


def sharpness_core_only_matrix_cases(
    assets_root: Path,
    selected_mode_id: str | None = None,
) -> list[dict[str, Any]]:
    """Record native-only Sharpness outputs for every mode and matrix size."""

    base_cases = {
        case["covers"][0].rsplit(".", 1)[-1]: case
        for case in sharpness_core_only_cases()
    }
    cases: list[dict[str, Any]] = []
    for mode, mode_id, sample_kind, *_samples in SHARPNESS_CORE_ONLY_MODES:
        if selected_mode_id is not None and mode_id != selected_mode_id:
            continue
        base_case = base_cases[mode_id]
        for variant, width, height in _core_only_matrix_points():
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, variant
            )
            output = _sharpness_matrix_output(
                mode, sample_kind, source, width, height
            )
            case = _target_only_matrix_case(
                base_case,
                source,
                width,
                height,
                variant,
                assets_root,
                case_suffix="factor-sharpened",
            )
            result_step = "result-sharpened"
            case["steps"] = [
                step
                for step in case["steps"]
                if step["step_id"] not in {"result-degenerate", "result-identity"}
            ]
            case["observations"] = [result_step]
            result_record = _native_image_result_record(
                mode, output, width, height
            )
            case["target_expectation"]["observations"] = [
                {
                    "step_id": result_step,
                    "value": result_record,
                }
            ]
            cases.append(case)
    return cases


def _sharpness_matrix_output(
    mode: str,
    sample_kind: str,
    source: bytes,
    width: int,
    height: int,
) -> bytes:
    """Calculate factor-two Sharpness outputs from the native 3×3 smooth."""

    sample_dtypes = {
        "u8": np.dtype("u1"),
        "u16n": np.dtype("=u2"),
        "u16le": np.dtype("<u2"),
        "u16be": np.dtype(">u2"),
        "i32n": np.dtype("=i4"),
        "f32n": np.dtype("=f4"),
    }
    dtype = sample_dtypes[sample_kind]
    channels = _MODE_MATRIX_CHANNELS[mode]
    # Pillow's Sharpness wrapper restores only an uppercase "A" band. The
    # lowercase RGBa alpha sample is filtered as part of all four channels.
    active_channels = {
        "La": 1,
        "ImageLumaA16": 1,
        "ImageRgba16": 3,
        "ImageRgba32F": 3,
    }.get(mode, channels)
    samples = np.frombuffer(source, dtype=dtype).reshape(
        height, width, channels
    )
    output = samples.copy()
    if width < 3 or height < 3:
        return output.tobytes()

    center = samples[1:-1, 1:-1, :active_channels]
    neighborhoods = (
        samples[:-2, :-2, :active_channels],
        samples[:-2, 1:-1, :active_channels],
        samples[:-2, 2:, :active_channels],
        samples[1:-1, :-2, :active_channels],
        samples[1:-1, 2:, :active_channels],
        samples[2:, :-2, :active_channels],
        samples[2:, 1:-1, :active_channels],
        samples[2:, 2:, :active_channels],
    )

    if sample_kind in {"u8", "u16n", "u16le", "u16be"}:
        center_integer = center.astype(np.int64)
        weighted = sum(
            (neighbor.astype(np.int64) for neighbor in neighborhoods),
            start=np.zeros_like(center_integer),
        )
        weighted += center_integer * 5
        smooth = (weighted + 6) // 13
        limit = 255 if sample_kind == "u8" else 65535
        sharpened = np.clip(2 * center_integer - smooth, 0, limit)
    elif sample_kind == "i32n":
        center_float = center.astype(np.float64)
        weighted = sum(
            (neighbor.astype(np.int64) for neighbor in neighborhoods),
            start=np.zeros(center.shape, dtype=np.int64),
        )
        weighted += center.astype(np.int64) * 5
        smooth = weighted.astype(np.float64) / 13.0
        sharpened = np.trunc(
            2.0 * (center_float - smooth) + smooth
        )
        sharpened = np.clip(sharpened, -(2**31), 2**31 - 1)
    else:
        weighted = np.add(neighborhoods[0], neighborhoods[1])
        weighted = np.add(weighted, neighborhoods[2])
        weighted = np.add(weighted, neighborhoods[3])
        weighted = np.add(weighted, np.multiply(center, np.float32(5.0)))
        weighted = np.add(weighted, neighborhoods[4])
        weighted = np.add(weighted, neighborhoods[5])
        weighted = np.add(weighted, neighborhoods[6])
        weighted = np.add(weighted, neighborhoods[7])
        smooth = np.divide(weighted, np.float32(13.0))
        difference = np.subtract(center, smooth)
        # Multiplication by two is exact here; the following f32 add is the
        # same single rounding used by the scalar reference expression.
        sharpened = np.add(np.multiply(difference, np.float32(2.0)), smooth)

    output[1:-1, 1:-1, :active_channels] = sharpened.astype(dtype)
    return output.tobytes()


def _round_f32(value: float) -> float:
    return struct.unpack("=f", struct.pack("=f", value))[0]


def _sharpness_result_record(
    mode: str,
    sample_kind: str,
    center: tuple[int | float, ...],
) -> dict[str, Any]:
    """Encode a recorded mode-specific center output."""

    result = _sharpness_impulse(mode, sample_kind, center)
    return {
        "kind": "image",
        "mode": mode,
        "size": [3, 3],
        "format": None,
        "info": {},
        "palette": None,
        "bytes": base64.b64encode(result).decode("ascii"),
    }


def _sharpness_impulse(
    mode: str,
    sample_kind: str,
    center: tuple[int | float, ...],
) -> bytes:
    """Pack a 3x3 single-pixel impulse in the mode's native sample layout."""

    def pack(samples: tuple[int | float, ...]) -> bytes:
        if sample_kind == "u8":
            return bytes(int(sample) for sample in samples)
        if sample_kind == "u16n":
            return struct.pack(f"={len(samples)}H", *(int(sample) for sample in samples))
        if sample_kind == "u16le":
            return struct.pack(f"<{len(samples)}H", *(int(sample) for sample in samples))
        if sample_kind == "u16be":
            return struct.pack(f">{len(samples)}H", *(int(sample) for sample in samples))
        if sample_kind == "i32n":
            return struct.pack("=i", int(samples[0]))
        if sample_kind == "f32n":
            return struct.pack(f"={len(samples)}f", *(float(sample) for sample in samples))
        raise ValueError(f"unknown Sharpness sample kind for {mode}: {sample_kind}")

    pixel_bytes = pack(center)
    image = bytearray(len(pixel_bytes) * 9)
    image[4 * len(pixel_bytes) : 5 * len(pixel_bytes)] = pixel_bytes
    return bytes(image)


def core_only_frombytes_cases() -> list[dict[str, Any]]:
    """Return thin-Python output and error contracts for internal modes."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id, raw in CORE_ONLY_RAW_MODES:
        encoded = base64.b64encode(raw).decode("ascii")
        image_record = {
            "kind": "image",
            "mode": mode,
            "size": [1, 1],
            "format": None,
            "info": {},
            "palette": None,
            "bytes": encoded,
        }
        cases.append(
            {
                "case_id": f"PIL.Image.frombytes.expected-output.{mode_id}",
                "surface": "PIL.Image",
                "operation": "frombytes",
                "verification": "expected-output",
                "covers": [
                    "PIL.Image.frombytes.behavior.default",
                    f"PIL.Image.frombytes.mode.{mode_id}",
                ],
                "assets": [
                    {
                        "id": "raw-mode-data",
                        "kind": "inline",
                        "encoding": "base64",
                        "data": encoded,
                        "sha256": hashlib.sha256(raw).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [1, 1]},
                            "data": {"kind": "asset", "asset_id": "raw-mode-data"},
                        },
                    }
                ],
                "observations": ["image"],
                "target_expectation": {
                    "observations": [{"step_id": "image", "value": image_record}]
                },
            }
        )
        cases.extend(core_only_frombytes_boundary_cases(mode, mode_id, raw))
    cases.extend(core_only_l1_rawmode_cases())
    return cases


def core_only_l1_rawmode_cases() -> list[dict[str, Any]]:
    """Record the target-only L;1 raw decoder extension across varied inputs."""

    # NO_PILLOW_SUPPORT: Pillow 13 declares L;1 but has no matching unpacker.
    cases: list[dict[str, Any]] = []
    for width, height in MODE_SIZE_MATRIX_SIZES:
        for variant in MODE_SIZE_INPUT_VARIANTS_BY_SIZE[(width, height)]:
            seed_source = f"frombytes-l1:{width}x{height}:{variant}".encode()
            seed = int.from_bytes(hashlib.sha256(seed_source).digest()[:4], "big")
            encoded = bytearray()
            pixels = bytearray()
            for y in range(height):
                row = bytearray((width + 7) // 8)
                for x in range(width):
                    index = y * width + x
                    if variant == "varied":
                        sample = ((x * 31 + y * 17 + x * y * 13 + seed) >> (x % 3)) & 1
                    elif variant == "checkerboard":
                        sample = (x + y) & 1
                    elif variant == "boundary":
                        sample = int(
                            x == 0 or y == 0 or x == width - 1 or y == height - 1
                        )
                    elif variant == "impulse":
                        sample = int(index == 0)
                    elif variant == "seeded-noise":
                        sample = seeded_noise_sample(index, seed) & 1
                    else:
                        raise ValueError(f"unknown L;1 pattern variant: {variant}")
                    pixels.append(sample * 255)
                    if sample:
                        row[x // 8] |= 1 << (7 - x % 8)
                encoded.extend(row)

            case = _target_case(
                "L",
                "l",
                f"l1-extension.{variant}.matrix-size-{width}x{height}",
                (width, height),
                bytes(encoded),
                {
                    "kind": "image",
                    "mode": "L",
                    "size": [width, height],
                    "format": None,
                    "info": {},
                    "palette": None,
                    "bytes": base64.b64encode(pixels).decode("ascii"),
                },
            )
            arguments = case["steps"][0]["arguments"]
            arguments["decoder_name"] = {"kind": "literal", "value": "raw"}
            arguments["args"] = {"kind": "literal", "value": ["L;1"]}
            case["covers"].insert(
                0,
                "PIL.Image.frombytes.code_path.rawmode-l1",
            )
            cases.append(case)
    return cases


def get_child_images_target_output_cases() -> list[dict[str, Any]]:
    """Record the retained Rust-only child-image convenience method."""

    cases: list[dict[str, Any]] = []
    for mode, mode_id in (("L", "l"), ("RGB", "rgb")):
        cases.append(
            {
                "case_id": (
                    "PIL.Image.Image.get_child_images.expected-output."
                    f"{mode_id}"
                ),
                "surface": "PIL.Image.Image",
                "operation": "get_child_images",
                "verification": "expected-output",
                "covers": [
                    "PIL.Image.Image.get_child_images.behavior.default",
                    f"PIL.Image.Image.get_child_images.mode.{mode_id}",
                ],
                "assets": [],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "new",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": mode},
                            "size": {"kind": "literal", "value": [2, 2]},
                        },
                    },
                    {
                        "step_id": "result",
                        "surface": "PIL.Image.Image",
                        "operation": "get_child_images",
                        "receiver": {"kind": "binding", "step_id": "image"},
                        "arguments": {},
                    },
                ],
                "observations": ["result"],
                "target_expectation": {
                    "observations": [{"step_id": "result", "value": []}]
                },
            }
        )
    return cases


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def rotate_direct_target_output_cases() -> list[dict[str, Any]]:
    """Record direct Rust Rotate shortcuts and exact-mode identity outcomes."""

    cases = []
    for mode, mode_id in DIRECT_ROTATE_MODES:
        bytes_per_pixel = _DIRECT_ROTATE_BYTES_PER_PIXEL[mode]
        raw = bytes(bytes_per_pixel)
        asset_id = f"source-data-{mode_id}"
        encoded = base64.b64encode(raw).decode("ascii")
        cases.append(
            {
                "case_id": (
                    "PIL.Image.Image._migration_direct_rotate.expected-output."
                    f"identity.{mode_id}"
                ),
                "surface": "PIL.Image.Image",
                "operation": "_migration_direct_rotate",
                "verification": "expected-output",
                "covers": [
                    "PIL.Image.Image._migration_direct_rotate.behavior.default",
                    f"PIL.Image.Image._migration_direct_rotate.mode.{mode_id}",
                    "PIL.Image.Image._migration_direct_rotate.fast-path.identity",
                ],
                "assets": [
                    {
                        "id": asset_id,
                        "kind": "inline",
                        "encoding": "base64",
                        "data": encoded,
                        "sha256": hashlib.sha256(raw).hexdigest(),
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": _direct_rotate_steps(mode, [1, 1], asset_id, 0, False),
                "observations": ["rotated"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "rotated",
                            "value": _native_image_result_record(
                                mode,
                                bytes(bytes_per_pixel),
                                1,
                                1,
                                info=None,
                            ),
                        }
                    ]
                },
            }
        )
    cases.extend(_direct_rotate_branch_cases())
    return cases


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def direct_stat_target_output_cases() -> list[dict[str, Any]]:
    """Record native Stat outputs and mask contracts for every exact mode."""

    cases = []
    for mode, mode_id in DIRECT_STAT_MODES:
        size, raw = _direct_stat_input(mode)
        asset_id = f"stat-source-{mode_id}"
        cases.append(
            {
                "case_id": (
                    "PIL.Image.Image._migration_direct_stat.expected-output.mode."
                    f"{mode_id}"
                ),
                "surface": "PIL.Image.Image",
                "operation": "_migration_direct_stat",
                "verification": "expected-output",
                "covers": [
                    "PIL.Image.Image._migration_direct_stat.behavior.default",
                    f"PIL.Image.Image._migration_direct_stat.mode.{mode_id}",
                ],
                "assets": [_direct_stat_asset(asset_id, raw)],
                "steps": _direct_stat_steps(mode, size, asset_id),
                "observations": ["statistics"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "statistics",
                            "value": _direct_stat_result(mode),
                        }
                    ]
                },
            }
        )

    source = bytes((1, 1, 1, 7, 7, 7))
    source_id = "stat-mask-source-rgb"
    mask_id = "stat-mask-first-pixel"
    cases.append(
        {
            "case_id": (
                "PIL.Image.Image._migration_direct_stat.expected-output.masked.rgb"
            ),
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_stat",
            "verification": "expected-output",
            "covers": [
                "PIL.Image.Image._migration_direct_stat.behavior.default",
                "PIL.Image.Image._migration_direct_stat.mask.nonzero",
            ],
            "assets": [
                _direct_stat_asset(source_id, source),
                _direct_stat_asset(mask_id, bytes((1, 0))),
            ],
            "steps": _direct_stat_steps(
                "RGB", (2, 1), source_id, mask_asset_id=mask_id
            ),
            "observations": ["statistics"],
            "target_expectation": {
                "observations": [
                    {
                        "step_id": "statistics",
                        "value": _direct_stat_constant_result(1, 3),
                    }
                ]
            },
        }
    )
    one_mask_id = "stat-mask-one-first-pixel"
    cases.append(
        {
            "case_id": (
                "PIL.Image.Image._migration_direct_stat.expected-output.mask.one"
            ),
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_stat",
            "verification": "expected-output",
            "covers": [
                "PIL.Image.Image._migration_direct_stat.behavior.default",
                "PIL.Image.Image._migration_direct_stat.mask.nonzero",
                "PIL.Image.Image._migration_direct_stat.mask.one-mode",
            ],
            "assets": [
                _direct_stat_asset(source_id, source),
                _direct_stat_asset(one_mask_id, bytes((128,))),
            ],
            "steps": _direct_stat_steps(
                "RGB", (2, 1), source_id, mask_asset_id=one_mask_id, mask_mode="1"
            ),
            "observations": ["statistics"],
            "target_expectation": {
                "observations": [
                    {
                        "step_id": "statistics",
                        "value": _direct_stat_constant_result(1, 3),
                    }
                ]
            },
        }
    )
    empty_mask_id = "stat-mask-no-pixels"
    cases.append(
        {
            "case_id": (
                "PIL.Image.Image._migration_direct_stat.expected-output.mask.empty"
            ),
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_stat",
            "verification": "expected-output",
            "covers": [
                "PIL.Image.Image._migration_direct_stat.behavior.default",
                "PIL.Image.Image._migration_direct_stat.mask.all-zero",
            ],
            "assets": [
                _direct_stat_asset(source_id, source),
                _direct_stat_asset(empty_mask_id, bytes((0, 0))),
            ],
            "steps": _direct_stat_steps(
                "RGB", (2, 1), source_id, mask_asset_id=empty_mask_id
            ),
            "observations": ["statistics"],
            "target_expectation": {
                "observations": [
                    {
                        "step_id": "statistics",
                        "value": _direct_stat_empty_result(3),
                    }
                ]
            },
        }
    )
    cases.extend(_direct_stat_mask_error_cases())
    cases.extend(_direct_stat_unsupported_source_mask_error_cases())
    return cases


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def direct_stat_core_only_matrix_cases(assets_root: Path) -> list[dict[str, Any]]:
    """Record native CoreOnly Stat outputs across the shared size matrix."""

    cases = []
    stat_mode_ids = dict(DIRECT_STAT_MODES)
    for mode, _core_only_mode_id, _initial in CORE_ONLY_RAW_MODES:
        mode_id = stat_mode_ids[mode]
        sample_kind = _core_only_sample_kind(mode)
        for width, height in MODE_SIZE_MATRIX_SIZES:
            size = (width, height)
            source = _core_only_matrix_input(
                mode, sample_kind, width, height, "varied"
            )
            mask = _direct_stat_checkerboard_mask(width, height)
            source_asset_id = f"stat-{mode_id}-{width}x{height}-source"
            mask_asset_id = f"stat-{mode_id}-{width}x{height}-mask"
            steps = _direct_stat_steps(mode, size, source_asset_id)
            steps.extend(
                [
                    {
                        "step_id": "mask",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": {"kind": "literal", "value": "L"},
                            "size": {"kind": "literal", "value": list(size)},
                            "data": {"kind": "asset", "asset_id": mask_asset_id},
                        },
                    },
                    {
                        "step_id": "masked-statistics",
                        "surface": "PIL.Image.Image",
                        "operation": "_migration_direct_stat",
                        "receiver": {"kind": "binding", "step_id": "handle"},
                        "arguments": {
                            "mask": {"kind": "binding", "step_id": "mask"}
                        },
                    },
                ]
            )
            cases.append(
                {
                    "case_id": (
                        "PIL.Image.Image._migration_direct_stat.expected-output."
                        f"{mode_id}.matrix-input-varied.matrix-size-{width}x{height}"
                    ),
                    "surface": "PIL.Image.Image",
                    "operation": "_migration_direct_stat",
                    "verification": "expected-output",
                    "covers": [
                        "PIL.Image.Image._migration_direct_stat.behavior.default",
                        f"PIL.Image.Image._migration_direct_stat.mode.{mode_id}",
                        "PIL.Image.Image._migration_direct_stat.mask.nonzero",
                    ],
                    "assets": [
                        _write_target_only_matrix_asset(
                            source, assets_root, source_asset_id
                        ),
                        _write_target_only_matrix_asset(
                            mask, assets_root, mask_asset_id
                        ),
                    ],
                    "steps": steps,
                    "observations": ["statistics", "masked-statistics"],
                    "target_expectation": {
                        "observations": [
                            {
                                "step_id": "statistics",
                                "value": _direct_stat_core_only_result(
                                    mode, source, width, height
                                ),
                            },
                            {
                                "step_id": "masked-statistics",
                                "value": _direct_stat_core_only_result(
                                    mode, source, width, height, mask
                                ),
                            },
                        ]
                    },
                }
            )
    return cases


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _direct_stat_checkerboard_mask(width: int, height: int) -> bytes:
    return bytes(
        1 if (x + y) % 2 == 0 else 0
        for y in range(height)
        for x in range(width)
    )


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _direct_stat_core_only_result(
    mode: str,
    source: bytes,
    width: int,
    height: int,
    mask: bytes | None = None,
) -> dict[str, Any]:
    channels = CORE_ONLY_CHANNELS[mode]
    sample_kind = _core_only_sample_kind(mode)
    sample_code = "H" if sample_kind == "u16n" else "f"
    pixel_format = f"={channels}{sample_code}"
    pixel_count = width * height
    if len(source) != pixel_count * struct.calcsize(pixel_format):
        raise ValueError("Stat source bytes and image dimensions must match")
    if mask is not None and len(mask) != pixel_count:
        raise ValueError("Stat mask and source dimensions must match")
    histograms = [[0] * 256 for _ in range(DIRECT_STAT_BANDS[mode])]
    for index, pixel in enumerate(struct.iter_unpack(pixel_format, source)):
        if mask is not None and mask[index] == 0:
            continue
        for channel, sample in enumerate(pixel):
            if sample_kind == "u16n":
                bin_index = (int(sample) + 128) // 257
            else:
                bin_index = _core_only_f32_byte_bin(float(sample))
            histograms[channel][bin_index] += 1
        if mode == "ImageRgb32F":
            histograms[-1][255] += 1
    return _direct_stat_histograms_result(histograms)


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _direct_stat_histograms_result(
    histograms: list[list[int]],
) -> dict[str, Any]:
    counts = [sum(histogram) for histogram in histograms]
    sums = [
        sum(value * frequency for value, frequency in enumerate(histogram))
        for histogram in histograms
    ]
    sums2 = [
        sum(value * value * frequency for value, frequency in enumerate(histogram))
        for histogram in histograms
    ]
    medians = []
    extrema = []
    for count, histogram in zip(counts, histograms):
        if count == 0:
            medians.append(255)
            extrema.append([255, 0])
            continue
        target_index = count // 2
        cumulative = 0
        median = 255
        for value, frequency in enumerate(histogram):
            cumulative += frequency
            if cumulative > target_index:
                median = value
                break
        medians.append(median)
        extrema.append(
            [
                next(value for value, frequency in enumerate(histogram) if frequency),
                next(value for value in range(255, -1, -1) if histogram[value]),
            ]
        )
    means = [total / count if count else 0.0 for total, count in zip(sums, counts)]
    rms = [
        math.sqrt(total / count) if count else 0.0
        for total, count in zip(sums2, counts)
    ]
    variances = [
        (sum2 - total * total / count) / count if count else 0.0
        for sum2, total, count in zip(sums2, sums, counts)
    ]
    return {
        "count": counts,
        "sum": [float(value) for value in sums],
        "sum2": [float(value) for value in sums2],
        "mean": means,
        "median": medians,
        "rms": rms,
        "var": variances,
        "stddev": [math.sqrt(value) for value in variances],
        "extrema": extrema,
    }


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_stat_input(mode: str) -> tuple[tuple[int, int], bytes]:
    if mode == "1":
        return (1, 2), bytes((0, 128))
    if mode in {"I;16", "I;16L", "I;16B", "I;16N"}:
        return (1, 2), bytes((1, 1, 7, 7))
    if mode == "I":
        return (2, 1), struct.pack("<ii", 1, 7)
    if mode == "F":
        return (2, 1), struct.pack("<ff", 0.0, 1.0)
    if mode in {"ImageLumaA16", "ImageRgb16", "ImageRgba16"}:
        channels = {"ImageLumaA16": 2, "ImageRgb16": 3, "ImageRgba16": 4}[mode]
        return (2, 1), bytes((1, 1)) * channels + bytes((7, 7)) * channels
    if mode in {"ImageRgb32F", "ImageRgba32F"}:
        channels = 3 if mode == "ImageRgb32F" else 4
        first = struct.pack("<f", 0.0) * channels
        second = struct.pack("<f", 1.0) * channels
        return (2, 1), first + second
    bytes_per_pixel = _DIRECT_ROTATE_BYTES_PER_PIXEL[mode]
    return (2, 1), bytes((1,)) * bytes_per_pixel + bytes((7,)) * bytes_per_pixel


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_stat_result(mode: str) -> dict[str, Any]:
    low, high = (
        (0, 255)
        if mode in {"1", "I", "F", "ImageRgb32F", "ImageRgba32F"}
        else (1, 7)
    )
    bands = [(low, high)] * DIRECT_STAT_BANDS[mode]
    if mode == "LAB":
        # Raw LAB bytes encode A/B with the high bit flipped.
        bands[1:] = [(low ^ 128, high ^ 128)] * 2
    if mode == "ImageRgb32F":
        bands[-1] = (255, 255)
    return _direct_stat_bands_result(bands, 2)


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_stat_constant_result(value: int, bands: int) -> dict[str, Any]:
    return _direct_stat_bands_result([(value, value)] * bands, 1)


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_stat_empty_result(bands: int) -> dict[str, Any]:
    return {
        "count": [0] * bands,
        "sum": [0.0] * bands,
        "sum2": [0.0] * bands,
        "mean": [0.0] * bands,
        "median": [255] * bands,
        "rms": [0.0] * bands,
        "var": [0.0] * bands,
        "stddev": [0.0] * bands,
        "extrema": [[255, 0] for _ in range(bands)],
    }


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_stat_bands_result(
    bands: list[tuple[int, int]], sample_count: int
) -> dict[str, Any]:
    counts = [sample_count] * len(bands)
    sums = [
        low + high if sample_count == 2 else low
        for low, high in bands
    ]
    sums2 = [
        low * low + high * high if sample_count == 2 else low * low
        for low, high in bands
    ]
    means = [total / count for total, count in zip(sums, counts)]
    medians = [high for _low, high in bands]
    rms = [math.sqrt(total / count) for total, count in zip(sums2, counts)]
    variances = [
        (sum2 - total * total / count) / count
        for sum2, total, count in zip(sums2, sums, counts)
    ]
    return {
        "count": counts,
        "sum": [float(value) for value in sums],
        "sum2": [float(value) for value in sums2],
        "mean": means,
        "median": medians,
        "rms": rms,
        "var": variances,
        "stddev": [math.sqrt(value) for value in variances],
        "extrema": [[low, high] for low, high in bands],
    }


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_stat_asset(asset_id: str, raw: bytes) -> dict[str, str]:
    return {
        "id": asset_id,
        "kind": "inline",
        "encoding": "base64",
        "data": base64.b64encode(raw).decode("ascii"),
        "sha256": hashlib.sha256(raw).hexdigest(),
        "media_type": "application/octet-stream",
    }


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_stat_steps(
    mode: str,
    size: tuple[int, int],
    source_asset_id: str,
    *,
    mask_asset_id: str | None = None,
    mask_mode: str = "L",
    mask_size: tuple[int, int] | None = None,
) -> list[dict[str, Any]]:
    steps = [
        {
            "step_id": "image",
            "surface": "PIL.Image",
            "operation": "frombytes",
            "receiver": None,
            "arguments": {
                "mode": {"kind": "literal", "value": mode},
                "size": {"kind": "literal", "value": list(size)},
                "data": {"kind": "asset", "asset_id": source_asset_id},
            },
        },
        {
            "step_id": "handle",
            "surface": "PIL.Image.Image",
            "operation": "getim",
            "receiver": {"kind": "binding", "step_id": "image"},
            "arguments": {},
        },
    ]
    arguments: dict[str, Any] = {}
    if mask_asset_id is not None:
        steps.append(
            {
                "step_id": "mask",
                "surface": "PIL.Image",
                "operation": "frombytes",
                "receiver": None,
                "arguments": {
                    "mode": {"kind": "literal", "value": mask_mode},
                    "size": {
                        "kind": "literal",
                        "value": list(mask_size or size),
                    },
                    "data": {"kind": "asset", "asset_id": mask_asset_id},
                },
            }
        )
        arguments["mask"] = {"kind": "binding", "step_id": "mask"}
    steps.append(
        {
            "step_id": "statistics",
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_stat",
            "receiver": {"kind": "binding", "step_id": "handle"},
            "arguments": arguments,
        }
    )
    return steps


# VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
def _direct_stat_mask_error_cases() -> list[dict[str, Any]]:
    cases = []
    source = bytes((1, 1, 1, 7, 7, 7))
    for suffix, mask_mode, mask_size, mask_data, message in (
        ("wrong-mode", "P", (2, 1), bytes((0, 0)), "bad transparency mask"),
        ("size-mismatch", "L", (1, 1), bytes((255,)), "images do not match"),
    ):
        source_id = f"stat-mask-error-source-{suffix}"
        mask_id = f"stat-mask-error-mask-{suffix}"
        cases.append(
            {
                "case_id": (
                    "PIL.Image.Image._migration_direct_stat.expected-output.mask."
                    f"{suffix}"
                ),
                "surface": "PIL.Image.Image",
                "operation": "_migration_direct_stat",
                "verification": "expected-output",
                "covers": [
                    "PIL.Image.Image._migration_direct_stat.behavior.default",
                    f"PIL.Image.Image._migration_direct_stat.mask.{suffix}",
                ],
                "assets": [
                    _direct_stat_asset(source_id, source),
                    _direct_stat_asset(mask_id, mask_data),
                ],
                "steps": _direct_stat_steps(
                    "RGB",
                    (2, 1),
                    source_id,
                    mask_asset_id=mask_id,
                    mask_mode=mask_mode,
                    mask_size=mask_size,
                ),
                "observations": ["statistics"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "statistics",
                            "value": {
                                "kind": "expected_error",
                                "mode": "RGB",
                                "size": [2, 1],
                                "error": {
                                    "class": "ValueError",
                                    "kind": "invalid_argument",
                                    "message": message,
                                    "stage": "call",
                                    "code": None,
                                },
                            },
                        }
                    ]
                },
            }
        )
    return cases


# VERIFY: source=reviewed@2026-12-05; parity=pending; benchmark=n/a
def _direct_stat_unsupported_source_mask_error_cases() -> list[dict[str, Any]]:
    cases = []
    mask_id = "stat-mask-unsupported-source-l"
    mask = _direct_stat_asset(mask_id, bytes((255, 255)))
    for mode in ("I", "F"):
        size, raw = _direct_stat_input(mode)
        source_id = f"stat-mask-unsupported-source-{mode.lower()}"
        mode_id = mode.lower()
        cases.append(
            {
                "case_id": (
                    "PIL.Image.Image._migration_direct_stat.expected-output.mask."
                    f"unsupported-source.{mode_id}"
                ),
                "surface": "PIL.Image.Image",
                "operation": "_migration_direct_stat",
                "verification": "expected-output",
                "covers": [
                    "PIL.Image.Image._migration_direct_stat.behavior.default",
                    f"PIL.Image.Image._migration_direct_stat.mask.source-{mode_id}",
                ],
                "assets": [
                    _direct_stat_asset(source_id, raw),
                    dict(mask),
                ],
                "steps": _direct_stat_steps(
                    mode, size, source_id, mask_asset_id=mask_id
                ),
                "observations": ["statistics"],
                "target_expectation": {
                    "observations": [
                        {
                            "step_id": "statistics",
                            "value": {
                                "kind": "expected_error",
                                "mode": mode,
                                "size": list(size),
                                "error": {
                                    "class": "ValueError",
                                    "kind": "invalid_argument",
                                    "message": "image has wrong mode",
                                    "stage": "call",
                                    "code": None,
                                },
                            },
                        }
                    ]
                },
            }
        )
    return cases


# VERIFY: source=reviewed@2026-11-25; parity=pass@migration-parity-be5b7f3169b142d3abf46796c30837c4; benchmark=n/a
def direct_posterize_target_output_cases(assets_root: Path) -> list[dict[str, Any]]:
    """Record direct Rust Posterize block, tail, and material outputs."""

    bits = 3
    mask = (0xFF << (8 - bits)) & 0xFF
    cases = []
    for mode, mode_id, channels, width in DIRECT_POSTERIZE_MODES:
        source = bytes((index * 37 + 11) & 0xFF for index in range(width * channels))
        cases.append(
            _direct_posterize_expected_case(
                mode,
                mode_id,
                width,
                1,
                source,
                bits,
                f"block-tail.{mode_id}",
                {
                    "id": f"posterize-source-{mode_id}",
                    "kind": "inline",
                    "encoding": "base64",
                    "data": base64.b64encode(source).decode("ascii"),
                    "sha256": hashlib.sha256(source).hexdigest(),
                    "media_type": "application/octet-stream",
                },
            )
        )
        material_width, material_height = (1024, 768)
        material_source = bytes(
            (index * 37 + index // 251 + 11) & 0xFF
            for index in range(material_width * material_height * channels)
        )
        material_asset = _write_target_only_matrix_asset(
            material_source, assets_root, f"posterize-material-{mode_id}"
        )
        cases.append(
            _direct_posterize_expected_case(
                mode,
                mode_id,
                material_width,
                material_height,
                material_source,
                bits,
                f"material-{mode_id}-{material_width}x{material_height}",
                material_asset,
            )
        )
    return cases


# VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=n/a
# VERIFY: source=reviewed@2026-11-25; parity=pass@migration-parity-be5b7f3169b142d3abf46796c30837c4; benchmark=n/a
def _direct_posterize_expected_case(
    mode: str,
    mode_id: str,
    width: int,
    height: int,
    source: bytes,
    bits: int,
    case_suffix: str,
    source_asset: dict[str, str],
) -> dict[str, Any]:
    mask = (0xFF << (8 - bits)) & 0xFF
    output = bytes(value & mask for value in source)
    return {
        "case_id": (
            "PIL.Image.Image._migration_direct_posterize.expected-output."
            f"{case_suffix}"
        ),
        "surface": "PIL.Image.Image",
        "operation": "_migration_direct_posterize",
        "verification": "expected-output",
        "covers": [
            "PIL.Image.Image._migration_direct_posterize.behavior.default",
            f"PIL.Image.Image._migration_direct_posterize.mode.{mode_id}",
            (
                "PIL.Image.Image._migration_direct_posterize.block-tail.avx512f"
                if case_suffix.startswith("block-tail.")
                else "PIL.Image.Image._migration_direct_posterize.material.avx512f"
            ),
        ],
        "assets": [source_asset],
        "steps": _direct_posterize_steps(
            mode, [width, height], source_asset["id"], bits
        ),
        "observations": ["posterized"],
        "target_expectation": {
            "observations": [
                {
                    "step_id": "posterized",
                    "value": _native_image_result_record(
                        mode, output, width, height, info=None
                    ),
                }
            ]
        },
    }


# VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=n/a
def _direct_posterize_steps(
    mode: str,
    size: list[int],
    asset_id: str,
    bits: int,
) -> list[dict[str, Any]]:
    """Build the public-facade workflow for the test-only Rust operation."""

    return [
        {
            "step_id": "image",
            "surface": "PIL.Image",
            "operation": "frombytes",
            "receiver": None,
            "arguments": {
                "mode": {"kind": "literal", "value": mode},
                "size": {"kind": "literal", "value": size},
                "data": {"kind": "asset", "asset_id": asset_id},
            },
        },
        {
            "step_id": "handle",
            "surface": "PIL.Image.Image",
            "operation": "getim",
            "receiver": {"kind": "binding", "step_id": "image"},
            "arguments": {},
        },
        {
            "step_id": "posterized",
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_posterize",
            "receiver": {"kind": "binding", "step_id": "handle"},
            "arguments": {"bits": {"kind": "literal", "value": bits}},
        },
    ]


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def _direct_rotate_steps(
    mode: str,
    size: list[int],
    asset_id: str,
    angle: int,
    expand: bool,
) -> list[dict[str, Any]]:
    """Build the live-handle workflow used by direct Rotate output cases."""

    return [
        {
            "step_id": "image",
            "surface": "PIL.Image",
            "operation": "frombytes",
            "receiver": None,
            "arguments": {
                "mode": {"kind": "literal", "value": mode},
                "size": {"kind": "literal", "value": size},
                "data": {"kind": "asset", "asset_id": asset_id},
            },
        },
        {
            "step_id": "handle",
            "surface": "PIL.Image.Image",
            "operation": "getim",
            "receiver": {"kind": "binding", "step_id": "image"},
            "arguments": {},
        },
        {
            "step_id": "rotated",
            "surface": "PIL.Image.Image",
            "operation": "_migration_direct_rotate",
            "receiver": {"kind": "binding", "step_id": "handle"},
            "arguments": {
                "angle": {"kind": "literal", "value": angle},
                "expand": {"kind": "literal", "value": expand},
            },
        },
    ]


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def _direct_rotate_branch_cases() -> list[dict[str, Any]]:
    """Record direct Rotate's discrete-turn and expand shortcut outputs."""

    branch_inputs = (
        (
            "half-turn",
            180,
            False,
            [2, 2],
            bytes((11, 22, 33, 44)),
            [2, 2],
            bytes((44, 33, 22, 11)),
        ),
        (
            "quarter-turn-90",
            90,
            False,
            [2, 2],
            bytes((11, 22, 33, 44)),
            [2, 2],
            bytes((22, 44, 11, 33)),
        ),
        (
            "quarter-turn-270",
            270,
            False,
            [2, 2],
            bytes((11, 22, 33, 44)),
            [2, 2],
            bytes((33, 11, 44, 22)),
        ),
        (
            "quarter-turn-expand",
            90,
            True,
            [2, 1],
            bytes((17, 42)),
            [1, 2],
            bytes((42, 17)),
        ),
    )
    return [_direct_rotate_branch_case(*branch) for branch in branch_inputs]


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def _direct_rotate_branch_case(
    edge: str,
    angle: int,
    expand: bool,
    size: list[int],
    raw: bytes,
    output_size: list[int],
    output: bytes,
) -> dict[str, Any]:
    """Build one fixed expected-output contract for a direct Rotate branch."""

    encoded = base64.b64encode(raw).decode("ascii")
    return {
        "case_id": (
            "PIL.Image.Image._migration_direct_rotate.expected-output."
            f"{edge}"
        ),
        "surface": "PIL.Image.Image",
        "operation": "_migration_direct_rotate",
        "verification": "expected-output",
        "covers": [
            "PIL.Image.Image._migration_direct_rotate.behavior.default",
            f"PIL.Image.Image._migration_direct_rotate.fast-path.{edge}",
        ],
        "assets": [
            {
                "id": "source-data",
                "kind": "inline",
                "encoding": "base64",
                "data": encoded,
                "sha256": hashlib.sha256(raw).hexdigest(),
                "media_type": "application/octet-stream",
            }
        ],
        "steps": _direct_rotate_steps("L", size, "source-data", angle, expand),
        "observations": ["rotated"],
        "target_expectation": {
            "observations": [
                {
                    "step_id": "rotated",
                    "value": _native_image_result_record(
                        "L", output, *output_size, info=None
                    ),
                }
            ]
        },
    }


def core_only_frombytes_boundary_cases(
    mode: str, mode_id: str, raw: bytes
) -> list[dict[str, Any]]:
    """Cover short samples and accepted empty raster dimensions."""

    short_data = raw[:-1]
    cases = [
        _target_case(
            mode,
            mode_id,
            "short-data",
            (1, 1),
            short_data,
            {
                "kind": "expected_error",
                "mode": mode,
                "error": {
                    "class": "ValueError",
                    "kind": "invalid_argument",
                    "message": "not enough image data",
                    "stage": "call",
                    "code": None,
                },
            },
        )
    ]
    for edge, size in (("empty-width", (0, 1)), ("empty-height", (1, 0))):
        cases.append(
            _target_case(
                mode,
                mode_id,
                edge,
                size,
                b"",
                {
                    "kind": "image",
                    "mode": mode,
                    "size": list(size),
                    "format": None,
                    "info": {},
                    "palette": None,
                    "bytes": "",
                },
            )
        )
    return cases


def _target_case(
    mode: str,
    mode_id: str,
    edge: str,
    size: tuple[int, int],
    raw: bytes,
    expected: dict[str, Any],
) -> dict[str, Any]:
    encoded = base64.b64encode(raw).decode("ascii")
    if expected.get("kind") == "expected_error":
        expected = {**expected, "size": list(size)}
    return {
        "case_id": f"PIL.Image.frombytes.expected-output.{mode_id}.{edge}",
        "surface": "PIL.Image",
        "operation": "frombytes",
        "verification": "expected-output",
        "covers": [
            "PIL.Image.frombytes.behavior.default",
            f"PIL.Image.frombytes.mode.{mode_id}",
        ],
        "assets": [
            {
                "id": "raw-mode-data",
                "kind": "inline",
                "encoding": "base64",
                "data": encoded,
                "sha256": hashlib.sha256(raw).hexdigest(),
                "media_type": "application/octet-stream",
            }
        ],
        "steps": [
            {
                "step_id": "image",
                "surface": "PIL.Image",
                "operation": "frombytes",
                "receiver": None,
                "arguments": {
                    "mode": {"kind": "literal", "value": mode},
                    "size": {"kind": "literal", "value": list(size)},
                    "data": {"kind": "asset", "asset_id": "raw-mode-data"},
                },
            }
        ],
        "observations": ["image"],
        "target_expectation": {"observations": [{"step_id": "image", "value": expected}]},
    }
