"""Functional API for image operations — Pillow-compatible module-level functions."""

from __future__ import annotations

from pathlib import Path
from typing import Optional, Tuple, Union

from .enums import Resampling
from .image import (
    Image, _BASE_COMPOSITE_METHODS, _BASE_IMAGE_LOAD_METHOD,
    _BASE_IMAGE_CAPTURE_EXECUTION_CONTEXT, _BASE_IMAGE_CURRENT_EXECUTION_CONTEXT,
    _BASE_IMAGE_LOAD_WITH_EXECUTION_CONTEXT, _BASE_IMAGE_NEW_METHOD,
    _BASE_IMAGE_READONLY, _execution_context_scope,
)
from . import _core


def open(
    fp: Union[str, Path, bytes],
    mode: Optional[str] = None,
    formats: Optional[list] = None,
) -> Image:
    return Image.open(fp, mode, formats)


def new(
    mode: str,
    size: Tuple[int, int],
    color: Union[int, Tuple[int, ...], str, None] = None,
) -> Image:
    return Image.new(mode, size, color)


def save(
    image: Image, fp: Union[str, Path], format: Optional[str] = None, **options
) -> None:
    image.save(fp, format, **options)


def resize(
    image: Image,
    size: Tuple[int, int],
    resample: Union[int, str] = Resampling.BILINEAR,
) -> Image:
    return image.resize(size, resample)


def crop(image: Image, box: Tuple[int, int, int, int]) -> Image:
    return image.crop(box)


def rotate(image: Image, angle: float, expand: bool = False) -> Image:
    return image.rotate(angle, expand)


def convert(image: Image, mode: str) -> Image:
    return image.convert(mode)


# TODO(pillow-rs#3ptb): verify merge output, ordered faults, and route receipts
# for supported targets and custom filter callback results.
# VERIFY: source=reviewed@2027-01-02/merge-loaded-inputs; parity=pass@2027-01-02/merge-loaded-arm64; benchmark=fail@2027-01-02/merge-loaded-arm64-standard
def merge(mode: str, bands):
    """Merge single-band images into a multi-band image."""
    (
        expected_band_count,
        subsequent_band_mode,
        count_rejection,
        mode_rejection,
        size_rejection,
    ) = _core.image_merge_callback_contract(mode)
    if len(bands) != expected_band_count:
        raise ValueError(count_rejection)
    # Pillow observes these public callbacks before loading every input and
    # passing the materialized rasters to the core merger.
    if subsequent_band_mode is not None:
        for band in bands[1:]:
            if band.mode != subsequent_band_mode:
                raise ValueError(mode_rejection)
            if band.size != bands[0].size:
                raise ValueError(size_rejection)
    with _execution_context_scope(bands[0]):
        # Ordinary new rasters are already loaded and have no native metadata
        # or palette to realize. Keep public callbacks for every other case.
        if (
            type(bands) in (list, tuple) and type(mode) is str
            and mode in ("LA", "RGB", "RGBA", "CMYK")
            and Image.load is _BASE_IMAGE_LOAD_METHOD
            and Image._new is _BASE_IMAGE_NEW_METHOD
            and Image._load_with_execution_context is _BASE_IMAGE_LOAD_WITH_EXECUTION_CONTEXT
            and Image._current_execution_context is _BASE_IMAGE_CURRENT_EXECUTION_CONTEXT
            and Image._capture_execution_context is _BASE_IMAGE_CAPTURE_EXECUTION_CONTEXT
            and Image.readonly is _BASE_IMAGE_READONLY
            and all(
                type(band) is Image and band._native_info_known_empty
                and band._native_info is None and not band._transpose_loads_info
                and not band.readonly and band.__dict__.get("_palette_object") is None
                and "load" not in band.__dict__ and "_load_with_execution_context" not in band.__dict__
                and "_new" not in band.__dict__
                and "_current_execution_context" not in band.__dict__
                and "_capture_execution_context" not in band.__dict__
                and type(band._rust_image) is _core.Image and band._rust_image._is_loaded()
                for band in bands
            )
        ):
            for band in bands:
                band._native_info_known_empty = False
        else:
            for band in bands:
                band.load()
        execution_context = bands[0]._current_execution_context()
        merged = _core.image_merge(mode, bands, execution_context)
        if (
            type(bands[0]) is Image and Image._new is _BASE_IMAGE_NEW_METHOD
            and "_new" not in bands[0].__dict__ and type(mode) is str
            and mode in ("LA", "RGB", "RGBA", "CMYK")
        ):
            return bands[0]._new(merged, _loaded_nonindexed=True)
        return bands[0]._new(merged)


# VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
def _image_blend_with_context(im1, im2, alpha, context_owner):
    """Run Blend under its source route and honor Pillow's eager boundary."""
    with _execution_context_scope(context_owner):
        im1.load()
        im2.load()
        return _core.image_blend(
            im1._rust_image, im2._rust_image, alpha, context_owner._current_execution_context()
        )


# TODO(pillow-rs#3ptb): verify eager Blend pixels, mode/size error order, and
# selected/fallback receipts across supported mode pairs and endpoints.
# VERIFY: source=reviewed@2027-01-02/loaded-blend-wrapper; parity=pass@2027-01-02/native-arm64-blend-boundaries; benchmark=fail@2027-01-02/native-arm64-blend-latency
def blend(im1: Image, im2: Image, alpha: float) -> Image:
    """Linear interpolation between two images."""
    rust_result = _image_blend_with_context(im1, im2, alpha, im1)
    if type(im1) is Image and Image._new is _BASE_IMAGE_NEW_METHOD and "_new" not in im1.__dict__:
        return im1._new(rust_result, _loaded_nonindexed=True)
    return im1._new(rust_result)


# TODO(pillow-rs#3ptb): verify composite output, source/paste callback order,
# metadata, and route receipts across destination/source/mask mode combinations.
# VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
# VERIFY: source=reviewed@2027-01-02/loaded-composite-wrapper; parity=pass@2027-01-02/native-arm64-composite; benchmark=fail@2027-01-02/native-arm64-composite-latency
def composite(image1: Image, image2: Image, mask: Image) -> Image:
    """Composite image1 over image2 using mask."""
    # Pillow composes this from destination copy plus public Paste callbacks.
    # Keep those callbacks on the destination's route after wrapper validation.
    with _execution_context_scope(image2):
        # Preserve public callbacks for subclasses, instance overrides and
        # observed metadata. Rust admits only loaded, same-mode CPU operands.
        if (
            type(image1) is Image and type(image2) is Image and type(mask) is Image
            and (Image.load, Image.copy, Image.paste, Image._new) == _BASE_COMPOSITE_METHODS
            and all(
                image._native_info is None and not image._transpose_loads_info
                and not image.readonly
                and not any(name in image.__dict__ for name in ("load", "copy", "paste", "_new"))
                for image in (image1, image2, mask)
            )
        ):
            context = image2._current_execution_context()
            if context is not None:
                result = _core.image_try_composite_eager(
                    image1._rust_image, image2._rust_image, mask._rust_image, context
                )
                if result is not None:
                    # Match the load lifecycle of copy, source and mask.
                    image1._native_info_known_empty = False
                    image2._native_info_known_empty = False
                    mask._native_info_known_empty = False
                    return image2._new(result, _loaded_nonindexed=True)
        result = image2.copy()
        result.paste(image1, None, mask)
        return result


# TODO(pillow-rs#3ptb): expand native architecture execution and full-call
# latency evidence for the checked LA/RGBA paths.
# VERIFY: source=reviewed@2027-01-02/loaded-alpha-wrapper; parity=pass@2027-01-02/native-arm64-alpha-composite; benchmark=fail@2027-01-02/native-arm64-alpha-composite-latency
def alpha_composite(im1: Image, im2: Image) -> Image:
    """Alpha composite im2 over im1, returning a new image.

    PIL: ``Image.alpha_composite(im1, im2)`` composites im2 over im1
    and returns a new image in the shared supported mode.
    """
    with _execution_context_scope(im1):
        # Pillow performs these public calls before the core checks modes or
        # sizes; preserve overrides, dirty state, and load-fault order.
        im1.load()
        im2.load()
        execution_context = im1._current_execution_context()
        if execution_context is None:
            result = _core.image_alpha_composite(im1._rust_image, im2._rust_image)
        else:
            result = _core.image_alpha_composite(
                im1._rust_image, im2._rust_image, execution_context
            )
        if type(im1) is Image and Image._new is _BASE_IMAGE_NEW_METHOD and "_new" not in im1.__dict__:
            return im1._new(result, _loaded_nonindexed=True)
        return im1._new(result)


# TODO(pillow-rs#3ptb): verify array-mode inference, P/PA palette identity,
# hidden lanes, and producer callback/fault order in the frozen CPU matrix.
# VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
def fromarray(obj, mode=None):
    """Create an image from an array-interface object through the Rust core."""
    from . import _core

    image = Image(_core.fromarray(obj, mode))
    if image.mode in ("P", "PA"):
        from .imagepalette import ImagePalette

        image._palette_object = ImagePalette()
    return image


# TODO(pillow-rs#3ptb): verify all supported-mode output bytes and hidden lanes,
# readonly transition, producer callback/fault order, P/PA palette state,
# size-limit behavior, and large-buffer latency.
# VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
def fromarrow(obj, mode, size):
    """Create an image from an Arrow C Data Interface producer."""
    if not hasattr(obj, "__arrow_c_array__"):
        raise ValueError("arrow_c_array interface not found")
    schema_capsule, array_capsule = obj.__arrow_c_array__()
    result = Image(_core.image_from_arrow(mode, size, schema_capsule, array_capsule))
    result.readonly = 1
    if result.mode in ("P", "PA"):
        from .imagepalette import ImagePalette

        result._palette_object = ImagePalette()
    return result


def frombytes(mode, size, data, decoder_name="raw", *args):
    """Create an image from raw bytes using Pillow's decoder contract."""
    return Image.frombytes(mode, size, data, decoder_name, *args)


def linear_gradient(mode: str) -> Image:
    """Generate 256x256 linear gradient from black to white, top to bottom."""
    from . import _core
    return Image(_core.image_linear_gradient(mode))


def radial_gradient(mode: str) -> Image:
    """Generate 256x256 radial gradient from white (center) to black (edges)."""
    from . import _core
    return Image(_core.image_radial_gradient(mode))


def effect_mandelbrot(
    size: tuple[int, int],
    extent: tuple[float, float, float, float],
    quality: int,
) -> Image:
    """Generate a Mandelbrot set covering the given extent."""
    from . import _core
    return Image(_core.image_effect_mandelbrot(size, extent, quality))


def effect_noise(size: tuple[int, int], sigma: float) -> Image:
    """Generate a deterministic Gaussian-noise image."""
    return Image.effect_noise(size, sigma)


def frombuffer(mode: str, size: tuple[int, int], data, decoder_name: str = "raw", *args):
    """Create an image from pixel data in a byte buffer. Delegates to frombytes."""
    return Image.frombytes(mode, size, data, decoder_name, *args)


def eval(image: Image, *args):
    """Apply a function to each pixel. The first arg is a callable."""
    return image.point(args[0])


def thumbnail(
    image: Image,
    size: Tuple[int, int],
    resample: Union[int, str] = Resampling.BICUBIC,
    reducing_gap=2.0,
) -> None:
    image.thumbnail(size, resample, reducing_gap)
