"""Internal Python Image class that wraps the Rust implementation."""
import math as _math
import warnings as _warnings
from contextvars import ContextVar as _ContextVar
from abc import ABC, abstractmethod
from copy import deepcopy
from math import floor as _floor
from operator import index as _index
from pathlib import Path
from struct import iter_unpack as _iter_unpack
from sys import modules as _modules
from sys import maxsize as _MAX_INDEX
from typing import Any, Optional, Protocol, Sequence, Tuple, Union

from . import _core
from ._core import Image as RustImage
from .enums import Palette, Resampling, Transform, Transpose


class ImagePointTransform:
    """Represent an affine expression passed to a scalar image point callback."""

    __module__ = "PIL.Image"

    def __init__(self, scale, offset):
        self.scale = scale
        self.offset = offset

    def __neg__(self):
        return ImagePointTransform(-self.scale, -self.offset)

    def __add__(self, other):
        if isinstance(other, ImagePointTransform):
            return ImagePointTransform(self.scale + other.scale, self.offset + other.offset)
        return ImagePointTransform(self.scale, self.offset + other)

    __radd__ = __add__

    def __sub__(self, other):
        return self + -other

    def __rsub__(self, other):
        return other + -self

    def __mul__(self, other):
        if isinstance(other, ImagePointTransform):
            return NotImplemented
        return ImagePointTransform(self.scale * other, self.offset * other)

    __rmul__ = __mul__

    def __truediv__(self, other):
        if isinstance(other, ImagePointTransform):
            return NotImplemented
        return ImagePointTransform(self.scale / other, self.offset / other)

DecompressionBombError = _core.DecompressionBombError
MAX_IMAGE_PIXELS = 1024 * 1024 * 1024 // 4 // 3
_IMAGE_EXECUTION_CONTEXT = _ContextVar("pillow_rs_image_execution_context", default=None)


# VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
class DecompressionBombWarning(RuntimeWarning):
    """Warning raised when a crop's output area exceeds Pillow's pixel limit."""


# VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
def _crop_max_image_pixels():
    """Read Pillow's mutable public setting when its module is loaded."""
    pil_image = _modules.get("PIL.Image")
    if pil_image is not None:
        return getattr(pil_image, "MAX_IMAGE_PIXELS", MAX_IMAGE_PIXELS)
    return MAX_IMAGE_PIXELS


# Pillow 13 calls this for decoded open headers and for arbitrary-precision
# crop extents before its native C-int parse.
# TODO(pillow-rs#3ptb): verify configurable limits and warning escalation for
# open/crop, plus C-int overflow after preflight in the frozen fault matrix.
# VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
def _decompression_bomb_check(size):
    """Apply Pillow's image-area warning and fatal threshold."""
    max_image_pixels = _crop_max_image_pixels()
    if max_image_pixels is None:
        return None

    pixels = max(1, size[0]) * max(1, size[1])
    if pixels > 2 * max_image_pixels:
        limit = 2 * max_image_pixels
        raise DecompressionBombError(
            f"Image size ({pixels} pixels) exceeds limit of {limit} pixels, "
            "could be decompression bomb DOS attack."
        )
    if pixels > max_image_pixels:
        _warnings.warn(
            f"Image size ({pixels} pixels) exceeds limit of {max_image_pixels} "
            "pixels, could be decompression bomb DOS attack.",
            DecompressionBombWarning,
        )
    return max_image_pixels


# VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
def _crop_core_max_pixels(max_image_pixels):
    """Narrow the checked built-in setting for the Rust crop extent guard."""
    if type(max_image_pixels) is int and 0 <= max_image_pixels <= (1 << 64) - 1:
        return max_image_pixels
    return None


# VERIFY: source=reviewed@2027-01-02/execution-scope; parity=pass@2027-01-02/native-arm64-captured-routes; benchmark=pending
class _execution_context_scope:
    """Share a supplied or lazily captured Rust route across public calls.

    Retained execution owners may request their supplied route over an active
    scope so nested host callbacks stay aligned with that owner's Rust context.
    """
    __slots__ = ("image", "execution_context", "override", "token")

    def __init__(self, image, execution_context=None, *, override=False):
        self.image = image
        self.execution_context = execution_context
        self.override = override
        self.token = None

    def __enter__(self):
        if not isinstance(self.image, Image):
            return
        active_scope = _IMAGE_EXECUTION_CONTEXT.get()
        if active_scope is not None and (
            not self.override or (
                self.execution_context is not None
                and active_scope[1] is self.execution_context
            )
        ):
            return
        self.token = _IMAGE_EXECUTION_CONTEXT.set([self.image, self.execution_context])

    def __exit__(self, exc_type, exc_value, traceback):
        if self.token is not None:
            _IMAGE_EXECUTION_CONTEXT.reset(self.token)
            self.token = None


# VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=n/a
def _image_data_bands(mode):
    """Return the tuple width for an explicit Pillow-mode raw-byte adapter."""
    if mode in ("1", "L", "P", "I", "F", "I;16", "I;16L", "I;16B", "I;16N"):
        return 1
    if mode in ("LA", "La", "PA"):
        return 2
    if mode in ("RGB", "YCbCr", "HSV", "LAB"):
        return 3
    return 4


# VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
def _check_new_image_size(size):
    """Apply the Python size checks shared by Image.new and Transform."""
    if not isinstance(size, (list, tuple)):
        raise ValueError("Size must be a list or tuple")
    if len(size) != 2:
        raise ValueError("Size must be a sequence of length 2")
    if size[0] < 0 or size[1] < 0:
        raise ValueError("Width and height must be >= 0")


# VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
def _prepare_new_image_color(mode, color):
    """Apply Image.new color parsing and P-mode palette allocation."""
    if isinstance(color, str):
        from .imagecolor import getcolor

        color = getcolor(color, mode)

    palette = None
    if color is not None and RustImage._new_palette_lookup_required(mode, color):
        color_ints = tuple(color)
        from .imagepalette import ImagePalette

        palette = ImagePalette()
        color = palette.getcolor(color_ints)
    return color, palette


# VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
def _new_image_palette(mode, fill_palette):
    """Apply Image._new's indexed palette copy after raster allocation."""
    if mode not in ("P", "PA"):
        return None
    if fill_palette:
        return fill_palette.copy()
    from .imagepalette import ImagePalette

    return ImagePalette()


# VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
def _realize_palette_at_load(target, palette, info, after_alpha_commit=None):
    """Commit a dirty wrapper palette at its Pillow load boundary."""
    # Pillow short-circuits ``self.palette and self.palette.dirty`` in this
    # order; ImagePalette subclasses can make truth testing observable.
    if palette is None or not palette or not palette.dirty:
        return False

    rawmode, data = palette.getdata()
    target.attach_palette(data, rawmode, palette.mode)
    palette.dirty = 0
    palette.rawmode = None
    has_transparency = "transparency" in info()
    alpha_committed = rawmode in ("LA", "PA")
    if alpha_committed:
        target.commit_palette_alpha()
        if after_alpha_commit is not None:
            after_alpha_commit()
        if has_transparency:
            transparency = info()["transparency"]
            if isinstance(transparency, int):
                target.putpalettealpha(transparency, 0)
            else:
                target.putpalettealphas(transparency)
            palette.mode = "RGBA"
        elif palette.mode != rawmode:
            palette.palette = bytearray(
                target.getpalette_with_input(palette.mode) or []
            )
    elif palette.mode != rawmode:
        palette.palette = bytearray(target.getpalette_with_input(palette.mode) or [])
    return alpha_committed


# VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
def _rotate_affine_parameters(size, angle, expand, center, translate):
    """Build Pillow's reverse-affine matrix, output size, and angle value."""
    width, height = size
    post_translate = (0, 0) if translate is None else translate
    if center is None:
        center = (width / 2, height / 2)

    radians = -_math.radians(angle)
    normalized_angle = -_math.degrees(radians)
    matrix = [
        round(_math.cos(radians), 15),
        round(_math.sin(radians), 15),
        0.0,
        round(-_math.sin(radians), 15),
        round(_math.cos(radians), 15),
        0.0,
    ]

    def transform(x, y):
        a, b, c, d, e, f = matrix
        return a * x + b * y + c, d * x + e * y + f

    matrix[2], matrix[5] = transform(
        -center[0] - post_translate[0],
        -center[1] - post_translate[1],
    )
    matrix[2] += center[0]
    matrix[5] += center[1]

    expanded = bool(expand)
    if expanded:
        corners_x = []
        corners_y = []
        for x, y in ((0, 0), (width, 0), (width, height), (0, height)):
            transformed_x, transformed_y = transform(x, y)
            corners_x.append(transformed_x)
            corners_y.append(transformed_y)
        output_width = _math.ceil(max(corners_x)) - _math.floor(min(corners_x))
        output_height = _math.ceil(max(corners_y)) - _math.floor(min(corners_y))
        matrix[2], matrix[5] = transform(
            -(output_width - width) / 2.0,
            -(output_height - height) / 2.0,
        )
        width, height = output_width, output_height

    return (width, height), tuple(matrix), expanded, normalized_angle


# VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
def _transform_method_data(method, data, box_size):
    """Apply Pillow's non-mesh data shaping before filter validation."""
    width, height = box_size
    if method == Transform.AFFINE:
        return method, data[:6]
    if method == Transform.EXTENT:
        x0, y0, x1, y1 = data
        x_scale = (x1 - x0) / width
        y_scale = (y1 - y0) / height
        return Transform.AFFINE, (x_scale, 0, x0, 0, y_scale, y0)
    if method == Transform.PERSPECTIVE:
        return method, data[:8]
    if method == Transform.QUAD:
        # Preserve Pillow's sequence callbacks and operator order before it
        # validates resampling. Keep this expression in Python so custom
        # numeric values control subtraction and multiplication semantics.
        nw = data[:2]
        sw = data[2:4]
        se = data[4:6]
        ne = data[6:8]
        x0, y0 = nw
        As = 1.0 / width
        At = 1.0 / height
        return method, (
            x0,
            (ne[0] - x0) * As,
            (sw[0] - x0) * At,
            (se[0] - sw[0] - ne[0] + x0) * As * At,
            y0,
            (ne[1] - y0) * As,
            (sw[1] - y0) * At,
            (se[1] - sw[1] - ne[1] + y0) * As * At,
        )
    raise ValueError("unknown transformation method")


class _CompactImageDataSequence:
    """Lazy tuple view over compact interleaved byte samples."""

    __slots__ = ("_data", "_bands")

    def __init__(self, data, bands):
        self._data = data
        self._bands = bands

    def __len__(self):
        return len(self._data) // self._bands

    def __iter__(self):
        if len(self._data) % self._bands:
            # Preserve the previous behavior for malformed internal buffers:
            # keep the trailing partial tuple rather than letting
            # struct.iter_unpack raise.
            return (
                tuple(self._data[offset : offset + self._bands])
                for offset in range(0, len(self._data), self._bands)
            )
        return _iter_unpack(f"{self._bands}B", self._data)

    def __getitem__(self, index):
        if isinstance(index, slice):
            raise TypeError("sequence index must be integer, not 'slice'")
        try:
            index = _index(index)
        except TypeError:
            raise TypeError(
                f"sequence index must be integer, not '{type(index).__name__}'"
            ) from None
        if index > _MAX_INDEX or index < -_MAX_INDEX - 1:
            raise IndexError("cannot fit 'int' into an index-sized integer")
        if index < 0:
            index += len(self)
        if index < 0 or index >= len(self):
            raise IndexError("image index out of range")
        offset = index * self._bands
        return tuple(self._data[offset : offset + self._bands])


class _ImageDataSequence:
    """Pillow-style live sequence over one image's current pixel storage."""

    __slots__ = ("_image", "_bands", "_size", "_band", "_execution_context")

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def __init__(self, image, size, band=None, execution_context=None):
        self._image = image
        self._bands = image.bands
        self._size = size
        self._band = band
        self._execution_context = execution_context

    def __len__(self):
        return self._size[0] * self._size[1]

    # VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    def _materialized_values(self):
        values = self._image.getdata_formatted(self._band, self._execution_context)
        if isinstance(values, bytes) and self._bands > 1:
            return _CompactImageDataSequence(values, self._bands)
        return values

    def __iter__(self):
        return iter(self._materialized_values())

    # VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    def __getitem__(self, index):
        if isinstance(index, slice):
            raise TypeError("sequence index must be integer, not 'slice'")
        try:
            index = _index(index)
        except TypeError:
            raise TypeError(
                f"sequence index must be integer, not '{type(index).__name__}'"
            ) from None
        if index > _MAX_INDEX or index < -_MAX_INDEX - 1:
            raise IndexError("cannot fit 'int' into an index-sized integer")
        if index < 0:
            index += len(self)
        if index < 0 or index >= len(self):
            raise IndexError("image index out of range")
        x = index % self._size[0]
        y = index // self._size[0]
        value = self._image.getpixel_formatted((x, y), self._execution_context)
        if self._band is not None and isinstance(value, (tuple, list)):
            return value[self._band]
        return value


class ImagingCore:
    """Sequence view matching Pillow's internal ``ImagingCore`` contract."""

    __slots__ = ("_values", "mode", "size")

    # VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=n/a
    def __init__(self, values, mode=None, size=None):
        if isinstance(values, bytes) and mode is not None:
            # Raw host bytes carry no DynamicImage identity; use the supplied
            # Pillow mode only at this external ImagingCore boundary.
            bands = _image_data_bands(mode)
            if bands > 1:
                values = _CompactImageDataSequence(values, bands)
        self._values = values
        self.mode = mode
        self.size = size

    def __iter__(self):
        return iter(self._values)

    def __len__(self):
        return len(self._values)

    def __getitem__(self, index):
        if isinstance(index, slice):
            raise TypeError("sequence index must be integer, not 'slice'")
        try:
            index = _index(index)
        except TypeError:
            raise TypeError(
                f"sequence index must be integer, not '{type(index).__name__}'"
            ) from None
        if index > _MAX_INDEX or index < -_MAX_INDEX - 1:
            raise IndexError("cannot fit 'int' into an index-sized integer")
        length = len(self)
        if index < 0:
            index += length
        if index < 0 or index >= length:
            raise IndexError("image index out of range")
        return self._values[index]

    def __bytes__(self):
        """Expose scalar band data like Pillow's ImagingCore.

        ``bytes(ImagingCore)`` is only meaningful for a one-band sequence;
        Pillow does not flatten multiband tuples implicitly.
        """
        if isinstance(self._values, bytes):
            return self._values
        if isinstance(self._values, _CompactImageDataSequence):
            if not len(self._values):
                return self._values._data
            raise TypeError("'tuple' object cannot be interpreted as an integer")
        if isinstance(self._values, _ImageDataSequence):
            if self._values._bands > 1:
                if not len(self._values):
                    return b""
                raise TypeError("'tuple' object cannot be interpreted as an integer")
            values = self._values._materialized_values()
            if isinstance(values, bytes):
                return values
            return _core.imaging_core_to_bytes(values)
        return _core.imaging_core_to_bytes(self._values)

    def tobytes(self):
        return bytes(self)


class _ExifCompat:
    """Small Pillow ``Exif`` object shape for the public ``getexif`` result.

    The Rust core retains the encoded EXIF payload but deliberately does not
    expose Python's mutable ``Exif`` mapping type.  Keep the binding result
    shaped like Pillow's lazily-loaded object; tag decoding remains a future
    core concern and is not needed merely to expose the loaded record.
    """

    def __init__(self, raw=None, *, loaded_exif=True):
        self._data = {}
        self._hidden_data = {}
        self._ifds = {}
        self._info = None
        self.__dict__.update(_core.exif_compat_fields(raw, loaded_exif))


class UnidentifiedImageError(OSError):
    """Pillow-compatible class for bytes that no registered decoder accepts."""


class SupportsGetData(Protocol):
    """Protocol for Pillow's legacy transform-method data provider."""

    def getdata(self) -> Tuple[Transform, Sequence[int]]:
        """Return a transform method and the method-specific data."""
        ...


class ImageTransformHandler(ABC):
    """Base class for custom handlers passed to :meth:`Image.transform`."""

    @abstractmethod
    def transform(self, size: Tuple[int, int], image: "Image", **options: Any) -> "Image":
        """Return the transformed image using the provided Pillow options."""
        raise NotImplementedError


class ImagePointHandler(ABC):
    """Base class for custom handlers passed to :meth:`Image.point`."""

    @abstractmethod
    def point(self, image: "Image") -> "Image":
        """Return the image produced by this custom point operation."""
        raise NotImplementedError


class _ClosedImage:
    """Released image storage that preserves Pillow's closed-image error."""

    def close(self):
        return None

    def __getattr__(self, _name):
        raise ValueError("Operation on closed image")


class Image:
    """A high-performance image class backed by Rust.

    The public ``PIL.Image.Image`` facade aliases this class.  Keeping the
    implementation independent of an installed Pillow package prevents the
    target facade from importing the oracle namespace while it is being
    initialized.
    """

    # Resampling constants matching PIL.Image.<name> access pattern
    NEAREST = Resampling.NEAREST
    BILINEAR = Resampling.BILINEAR
    BICUBIC = Resampling.BICUBIC
    LANCZOS = Resampling.LANCZOS
    MKS2013 = Resampling.MKS2013
    MKS2021 = Resampling.MKS2021
    Resampling = Resampling
    Transform = Transform
    Transpose = Transpose
    AFFINE = Transform.AFFINE
    EXTENT = Transform.EXTENT
    PERSPECTIVE = Transform.PERSPECTIVE
    QUAD = Transform.QUAD
    MESH = Transform.MESH
    # Transpose constants matching PIL.Image.<name> access pattern
    FLIP_LEFT_RIGHT = Transpose.FLIP_LEFT_RIGHT
    FLIP_TOP_BOTTOM = Transpose.FLIP_TOP_BOTTOM
    ROTATE_90 = Transpose.ROTATE_90
    ROTATE_180 = Transpose.ROTATE_180
    ROTATE_270 = Transpose.ROTATE_270
    TRANSPOSE = Transpose.TRANSPOSE
    TRANSVERSE = Transpose.TRANSVERSE

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=n/a
    def __init__(self, rust_image=None):
        if RustImage is None:
            raise ImportError("pillow-rs Rust extension not available.")
        if rust_image is None:
            rust_image = RustImage()
        self._rust_image = rust_image
        self._readonly = 0
        # Decoder metadata is kept separately from Rust's pixel representation
        # so ``Image.info`` can preserve format-specific fields exposed by
        # Pillow (DPI, compression, animation defaults, and similar values).
        self._info = {}
        self._native_info = None
        # Set only for Image.new results, whose Rust metadata is known empty.
        self._native_info_known_empty = False
        self._native_info_rebaseline = False
        self._native_info_omitted = frozenset()
        self._transpose_loads_info = False
        self._verify_encoded_source = False
        self._has_getdata_views = False

    # Pillow exposes the core's read-only state through Image. Arrow imports
    # copy into owned Rust storage, so this wrapper state is cleared by load()
    # without needing a second raster representation.
    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=n/a
    @property
    def readonly(self):
        return self._rust_image.readonly or self._readonly

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=n/a
    @readonly.setter
    def readonly(self, value):
        self._readonly = value

    def _sync_observed_info(self):
        # A caller may retain the dictionary itself across an in-place core
        # mutation. Refresh that same dictionary, while unobserved metadata
        # stays lazy.
        if self._native_info is not None:
            self.info

    # VERIFY: source=reviewed@2026-11-22; parity=pending; benchmark=pending
    def _copy_info_state_from(self, source):
        """Copy the public info mapping and its lazy-merge bookkeeping.

        Pillow copies list values while retaining other nested object identities.
        The native snapshot stays shared until the result rebases it.
        """
        self._info = {
            key: value.copy() if isinstance(value, list) else value
            for key, value in source._info.items()
        }
        self._native_info = source._native_info
        self._native_info_rebaseline = True
        self._native_info_omitted = source._native_info_omitted

    def _capture_info_state(self):
        """Snapshot the shallow public info and lazy native merge baseline."""
        info = self.info.copy()
        return (
            info,
            self._native_info,
            self._native_info_omitted,
        )

    def _copy_info_state_from_snapshot(self, snapshot):
        """Copy info state captured before a callback-capable operation."""
        self._info = snapshot[0]
        self._native_info = snapshot[1]
        self._native_info_rebaseline = True
        self._native_info_omitted = snapshot[2]

    # TODO(pillow-rs#3ptb): parity-check callback-derived P/PA palette copy,
    # empty-default, mutation, and aliasing through public Filter cases.
    # VERIFY: source=reviewed@2027-01-02/loaded-composite-wrapper; parity=pass@2027-01-02/native-arm64-compositing; benchmark=fail@2027-01-02/native-arm64-compositing-latency
    def _new(self, rust_image, *, _loaded_nonindexed=False):
        """Wrap a derived image with Pillow's shallow metadata-copy semantics."""
        if (
            isinstance(rust_image, RustImage)
            and (not _loaded_nonindexed or self._transpose_loads_info)
            and _IMAGE_EXECUTION_CONTEXT.get() is None
        ):
            with _execution_context_scope(self):
                return Image._new(self, rust_image, _loaded_nonindexed=_loaded_nonindexed)
        # Pillow's _new reads the returned core's mode and size before palette
        # and info handling. Its P/PA branch reads mode again and copies the
        # source wrapper palette instead of trusting result storage.
        if _loaded_nonindexed:
            # The caller has already produced a loaded, nonindexed core image.
            output_mode = None
        else:
            rust_image.mode
            rust_image.size
            output_mode = rust_image.mode
        source_palette = self.palette if output_mode in ("P", "PA") else None
        palette = _new_image_palette(output_mode, source_palette)
        if self._transpose_loads_info:
            self.load()
            self.info
        # A freshly produced loaded raster has no pending graph to bind.
        if not _loaded_nonindexed and isinstance(rust_image, RustImage):
            rust_image = self._bind_current_execution_context(rust_image)
        result = Image(rust_image)
        if output_mode in ("P", "PA"):
            result._palette_object = palette
        result._copy_info_state_from(self)
        return result

    # VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    def _capture_execution_context(self):
        """Capture the Rust route for composed public image callbacks."""
        return self._rust_image._capture_execution_context()

    # VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    def _current_execution_context(self):
        """Lazily capture one route for nested public image callbacks."""
        scope = _IMAGE_EXECUTION_CONTEXT.get()
        if scope is None:
            return None
        if scope[1] is None:
            try:
                scope[1] = scope[0]._capture_execution_context()
            except Exception:
                # Route capture is advisory. Let the operation's original Rust
                # entry point resolve the route at its usual fault boundary.
                return None
        return scope[1]

    # VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    def _bind_current_execution_context(self, rust_image):
        """Bind a lazy Rust result to this composed call's selected route."""
        execution_context = self._current_execution_context()
        if execution_context is None:
            return rust_image
        return rust_image._with_execution_context(execution_context)

    def _ensure_materialized(self):
        """Ensure the underlying Rust image is materialized (not Paletted/Path)."""
        if hasattr(self._rust_image, 'materialize'):
            self._native_info_known_empty = False
            self._rust_image = self._rust_image.materialize()

    # TODO(pillow-rs#3ptb): verify configurable bomb limits and warnings while
    # preserving Pillow's lazy pixel load in the frozen open fault matrix.
    # VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    @classmethod
    def open(
        cls,
        fp: Union[str, Path, bytes],
        mode: Optional[str] = None,
        formats: Optional[list] = None,
    ) -> "Image":
        """Open an image file. Format detection and mode handling done in Rust."""
        # Keep validation outside the decode-error translation below; the
        # Rust core owns the rule, while Pillow exposes bad arguments directly
        # instead of relabeling them as an unidentified image.
        RustImage.validate_open_inputs(mode, formats)
        RustImage.validate_open_source(fp)
        try:
            rust_image = RustImage.open(fp, mode, formats)
        except (FileNotFoundError, IsADirectoryError):
            raise
        except Exception as exc:
            raise UnidentifiedImageError(f"cannot identify image file '{fp}'") from exc
        # Pillow applies its configurable bomb policy to the decoded header
        # before returning the image; this size read does not materialize pixels.
        _decompression_bomb_check(rust_image.size)
        result = cls(rust_image)
        result._verify_encoded_source = True
        # WebP frame timing becomes public metadata during Pillow's load in
        # transpose. Cache that decoder requirement once when opening the
        # file; ordinary images never need a format lookup in transpose.
        result._transpose_loads_info = rust_image.format == "WEBP"
        return result

    # VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    @classmethod
    def new(
        cls,
        mode: str,
        size: Tuple[int, int],
        color: Union[int, Tuple[int, ...], str, None] = None,
    ) -> "Image":
        # Keep Pillow's Python validation and color preprocessing ahead of the
        # native size and fill parser.
        _check_new_image_size(size)

        color, fill_palette = _prepare_new_image_color(mode, color)

        # TODO(pillow-rs#3ptb): freeze P list/tuple iteration faults, custom
        # mode equality, palette subclass callback faults, and palette/index
        # outputs.

        result = cls(RustImage.new(mode, size, color))
        output_mode = result.mode
        if output_mode in ("P", "PA"):
            result._palette_object = _new_image_palette(output_mode, fill_palette)
        # Image.new has no source format, decoder fields, or pending metadata.
        result._native_info_known_empty = True
        return result

    @classmethod
    def effect_noise(cls, size: Tuple[int, int], sigma: float) -> "Image":
        """Generate Gaussian noise image."""
        return cls(RustImage.effect_noise_from_size(size, sigma))

    def save(
        self, fp: Union[str, Path], format: Optional[str] = None, **options
    ) -> None:
        # This Image owns one still frame, so save_all has no sequence to add.
        # Preserve PNG's public compression override used by ImageShow viewers.
        # TODO(pillow-rs#3ptb): verify host path/format callback faults and the
        # route used by the before-encode load and terminal route provider in
        # the frozen CPU matrix.
        # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
        with _execution_context_scope(self):
            # PyO3 calls this provider only at the encode boundary, after save
            # callbacks and preflight have retained their original ordering.
            self._rust_image.save(
                fp,
                format,
                options.get("compress_level"),
                self.load,
                lambda: Image._current_execution_context(self),
            )

    # VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
    def _get_safe_box(self, size, resample, box):
        """Evaluate Pillow's overridable safe-box numeric protocol boundary."""
        filter_support = _core._resize_reducing_gap_filter_support(resample)
        scale_x = (box[2] - box[0]) / size[0]
        scale_y = (box[3] - box[1]) / size[1]
        support_x = filter_support * scale_x
        support_y = filter_support * scale_y
        return (
            max(0, int(box[0] - support_x)),
            max(0, int(box[1] - support_y)),
            min(self.size[0], _math.ceil(box[2] + support_x)),
            min(self.size[1], _math.ceil(box[3] + support_y)),
        )

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def resize(
        self,
        size: Tuple[int, int],
        resample: Union[int, str] = Resampling.BICUBIC,
        box=None,
        reducing_gap=None,
    ) -> "Image":
        with _execution_context_scope(self):
            return self._resize_with_execution_context(
                size, resample, box, reducing_gap
            )

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def _reduce_for_resize(self, factor, box):
        """Call a callable reducer override or Pillow's base fallback."""
        if callable(self.reduce):
            return self.reduce(factor, box=box)
        return Image.reduce(self, factor, box=box)

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def _resize_with_execution_context(
        self,
        size: Tuple[int, int],
        resample: Union[int, str] = Resampling.BICUBIC,
        box=None,
        reducing_gap=None,
    ) -> "Image":
        # Pillow validates the resampling member and reducing gap before it
        # normalizes size or enters the native resize implementation.
        filter_code = self._rust_image._resize_filter_code(resample)
        if reducing_gap is not None and reducing_gap < 1.0:
            raise ValueError("reducing_gap must be 1.0 or greater")
        # TODO(pillow-rs#3ptb): parity-check eager output/fault timing and
        # selected/fallback receipts; zero-axis and large finite factors,
        # large integer box coordinates, malformed/float/oversized sizes,
        # short/long/custom boxes, custom numbers, reducer faults, and the
        # non-callable `reduce` fallback.
        if box is None:
            box = (0, 0, *self.size)
        size = tuple(size)
        if self.size == size and box == (0, 0, *self.size):
            return self.copy()
        if self.mode in ("1", "P"):
            resample = Resampling.NEAREST
            filter_code = int(Resampling.NEAREST)
        if self.mode in ("LA", "RGBA") and resample != Resampling.NEAREST:
            instance_dict = object.__getattribute__(self, "__dict__")
            custom_conversion = (
                "convert" in instance_dict
                or getattr(type(self), "convert", None)
                is not _BASE_IMAGE_CONVERT_METHOD
            )
            custom_resize = (
                type(self) is not Image
                or "resize" in instance_dict
                or getattr(type(self), "resize", None)
                is not _BASE_IMAGE_RESIZE_METHOD
            )
            custom_reduce = reducing_gap is not None and (
                "reduce" in instance_dict
                or getattr(type(self), "reduce", None)
                is not _BASE_IMAGE_REDUCE_METHOD
            )
            if custom_conversion or custom_resize or custom_reduce:
                converted = self.convert({"LA": "La", "RGBA": "RGBa"}[self.mode])
                resized = converted.resize(size, resample, box, reducing_gap)
                return resized.convert(self.mode)
        palette = self.__dict__.get("_palette_object")
        dirty_palette = (
            palette is not None and palette.dirty and self.mode in ("P", "PA")
        )
        if dirty_palette:
            self._realize_dirty_palette()
        else:
            # Pillow loads the source before the native layer converts box and
            # reducing_gap values; keep those conversions behind this boundary.
            self.load()
        dispatch_box = box
        dispatch_gap = reducing_gap
        long_builtin_box = False
        if (
            reducing_gap is not None
            and filter_code != Resampling.NEAREST
        ):
            # Pillow computes both factors before its native resize parses
            # dimensions or the box, including for zero-axis requests.
            factor_x = int((box[2] - box[0]) / size[0] / reducing_gap) or 1
            factor_y = int((box[3] - box[1]) / size[1] / reducing_gap) or 1
            if factor_x > 1 or factor_y > 1:
                instance_dict = object.__getattribute__(self, "__dict__")
                custom_box_values = type(box) not in (list, tuple) or any(
                    type(value) not in (int, float, bool) for value in box[:4]
                )
                large_integer_box_coordinates = (
                    type(box) in (list, tuple)
                    and any(
                        type(value) is int and abs(value) > (1 << 53)
                        for value in box[:4]
                    )
                )
                # Pillow calls the reducer before `_imaging.resize` parses
                # exactly two C-int dimensions.
                size_requires_deferred_parse = len(size) != 2 or any(
                    type(value) not in (int, bool)
                    or (
                        type(value) is int
                        and not -(1 << 31) <= value < (1 << 31)
                    )
                    for value in size
                )
                custom_numeric_inputs = (
                    type(reducing_gap) not in (int, float, bool)
                    or size_requires_deferred_parse
                )
                custom_safe_box = (
                    "_get_safe_box" in instance_dict
                    or getattr(type(self), "_get_safe_box", None)
                    is not _BASE_IMAGE_SAFE_BOX_METHOD
                )
                if (
                    custom_box_values
                    or large_integer_box_coordinates
                    or custom_numeric_inputs
                    or custom_safe_box
                ):
                    # Preserve Python numeric and override protocols here;
                    # the ordinary built-in path keeps geometry and pixels in Rust.
                    # Large built-in integers also stay here because Pillow
                    # subtracts them before converting the span to float.
                    reduce_box = self._get_safe_box(size, resample, box)
                    factor = (factor_x, factor_y)
                    reduced = self._reduce_for_resize(factor, reduce_box)
                    translated_box = (
                        (box[0] - reduce_box[0]) / factor_x,
                        (box[1] - reduce_box[1]) / factor_y,
                        (box[2] - reduce_box[0]) / factor_x,
                        (box[3] - reduce_box[1]) / factor_y,
                    )
                    resized = reduced.im.resize(size, resample, translated_box)
                    resized.load(self._current_execution_context())
                    return reduced._new(resized)
                if type(box) in (list, tuple) and len(box) > 4:
                    # Pillow replaces a long box with four translated values
                    # after reducing, so the extra entries do not reach resize.
                    dispatch_box = tuple(box[:4])
                    long_builtin_box = True
            else:
                # Pillow proceeds directly to native resize once neither
                # integer factor selects a reduction.
                dispatch_gap = None
        result = self._rust_image._resize_dispatch(
            size, filter_code, dispatch_box, dispatch_gap
        )
        if isinstance(result, dict) and result.get("kind") == "reducing-gap":
            # These integral-valued floats preserve Python's arbitrary-size
            # integer callback arguments instead of narrowing them to i64.
            factor = tuple(int(value) for value in result["factor"])
            reduce_box = tuple(int(value) for value in result["reduce_box"])
            reduced = self._reduce_for_resize(factor, reduce_box)
            translated_box = _core._resize_reducing_gap_bounds(
                tuple(box[index] for index in range(4))
                if long_builtin_box
                else box,
                factor,
                reduce_box,
            )
            # Pillow's core resize has completed before _new observes the result.
            resized = reduced.im.resize(size, resample, translated_box)
            resized.load(self._current_execution_context())
            return reduced._new(resized)
        # The Rust resize graph stays lazy for direct callers. Pillow's public
        # method returns completed pixels and reports execution faults here.
        result.load(self._current_execution_context())
        return self._new(result)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
    def crop(self, box: Optional[Tuple[float, float, float, float]] = None) -> "Image":
        with _execution_context_scope(self):
            # Pillow copies None and an exact full-image box before comparing
            # coordinate pairs. Keep host equality and its possible user hooks.
            if box is None or box == (0, 0, *self.size):
                return self.copy()
            # Pillow rejects reversed coordinates before loading the source.
            if box[2] < box[0]:
                raise ValueError("Coordinate 'right' is less than 'left'")
            if box[3] < box[1]:
                raise ValueError("Coordinate 'lower' is less than 'upper'")
            # Pillow loads before calling round() and int() on each source
            # value. Keep those Python protocols here, then send exact C-int
            # coordinates without first projecting integers through f64.
            self.load()
            left, top, right, bottom = map(int, map(round, box))
            # Pillow checks arbitrary-precision output extents and applies the
            # mutable module policy before its native C-int coordinate parser.
            max_image_pixels = _decompression_bomb_check(
                (abs(right - left), abs(bottom - top))
            )
            box = (left, top, right, bottom)
            execution_context = self._current_execution_context()
            # Pillow completes the core crop before constructing the result
            # wrapper. Execute the queued Rust crop at that same boundary so
            # later source writes cannot change the returned snapshot.
            rust_image = self._rust_image._crop_with_max_pixels(
                box,
                _crop_core_max_pixels(max_image_pixels),
                execution_context,
            )
            rust_image.load(execution_context)
            return self._new(rust_image)

    # VERIFY: source=reviewed@2026-11-24; parity=pending; benchmark=pending
    def rotate(
        self,
        angle: float,
        resample: Union[int, str] = Resampling.NEAREST_INT,
        expand: bool = False,
        center: Optional[Tuple[float, float]] = None,
        translate: Optional[Tuple[float, float]] = None,
        fillcolor: Optional[Any] = None,
    ) -> "Image":
        with _execution_context_scope(self):
            return self._rotate_with_execution_context(
                angle, resample, expand, center, translate, fillcolor
            )

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def _rotate_with_execution_context(
        self,
        angle: float,
        resample: Union[int, str] = Resampling.NEAREST_INT,
        expand: bool = False,
        center: Optional[Tuple[float, float]] = None,
        translate: Optional[Tuple[float, float]] = None,
        fillcolor: Optional[Any] = None,
    ) -> "Image":
        angle = angle % 360.0
        if not (center or translate):
            if angle == 0:
                return self.copy()
            if angle == 180:
                return self.transpose(Transpose.ROTATE_180)
            if angle in (90, 270) and (expand or self.width == self.height):
                method = (
                    Transpose.ROTATE_90 if angle == 90 else Transpose.ROTATE_270
                )
                return self.transpose(method)
        # The fixed affine tuple is converted after load, matching Pillow's
        # PyFloat_AsDouble order. TODO(pillow-rs#3ptb): parity-check coefficient
        # callbacks that mutate the source, fill faults/output, allocation, and
        # selected/fallback receipts. Pillow evaluates the result before
        # returning; materialize the queued Rust operation at this boundary.
        output_size, affine, expanded, angle = _rotate_affine_parameters(
            self.size, angle, expand, center, translate
        )
        transform_method = self.transform
        instance_dict = object.__getattribute__(self, "__dict__")
        if (
            "transform" in instance_dict
            or getattr(transform_method, "__func__", transform_method)
            is not _BASE_IMAGE_TRANSFORM_METHOD
        ):
            # Pillow dispatches through self.transform after matrix creation.
            return transform_method(
                output_size,
                Transform.AFFINE,
                affine,
                resample,
                fillcolor=fillcolor,
            )

        source_loaded = False
        if self.mode in ("LA", "RGBA") and resample != Resampling.NEAREST:
            convert_method = self.convert
            premultiplied_mode = {"LA": "La", "RGBA": "RGBa"}[self.mode]
            if (
                "convert" in instance_dict
                or getattr(convert_method, "__func__", convert_method)
                is not _BASE_IMAGE_CONVERT_METHOD
            ):
                # Keep Python's virtual convert/transform/convert composition
                # observable for subclasses. The ordinary base Image path
                # stays in the native exact-mode Rotate strategy below.
                converted = convert_method(premultiplied_mode)
                rotated = converted.transform(
                    output_size,
                    Transform.AFFINE,
                    affine,
                    resample,
                    fillcolor=fillcolor,
                )
                return rotated.convert(self.mode)

            # Transform's built-in alpha route loads before fill and filter
            # preparation. The exact-mode Rotate strategy handles its native
            # premultiplied filtering without creating a converted raster.
            self.load()
            source_loaded = True
        plan = self._rust_image._prepare_rotate(
            angle, output_size, resample, expanded, fillcolor
        )
        if not source_loaded:
            # Pillow validates fill and resampling before loading, then
            # converts the affine values at the native boundary afterward.
            self.load()
        rust_image = self._rust_image._rotate_prepared(plan, affine)
        execution_context = self._current_execution_context()
        rust_image.load(execution_context)
        return self._new(rust_image)

    # TODO(pillow-rs#3ptb): freeze corrupt-source/invalid-method precedence,
    # dirty P/PA palette order, eager output faults, and ImageOps flip/mirror
    # override cases.
    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def transpose(self, method: Union[int, str]) -> "Image":
        with _execution_context_scope(self):
            # Pillow loads through the public method before core method parsing.
            # This keeps source decode errors ahead of invalid-method errors;
            # load() owns the P/PA palette commit point.
            self.load()
            if self._transpose_loads_info:
                self.info
            execution_context = self._current_execution_context()
            rust_image = self._rust_image.transpose(method)
            rust_image.load(execution_context)
            # Pillow's _new copies the mapping, while nested metadata values stay
            # shared. Native metadata remains lazy for images whose info was never
            # observed; the Rust transpose already retains that provenance.
            return self._new(rust_image)

    # VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    def convert(
        self,
        mode: Optional[str] = None,
        matrix: Optional[Tuple[float, ...]] = None,
        dither: Optional[str] = None,
        palette: str = Palette.WEB,
        colors: int = 256,
    ) -> "Image":
        with _execution_context_scope(self):
            return self._convert_with_execution_context(
                mode, matrix, dither, palette, colors
            )

    # VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    def _rebaseline_info_after_convert_source_mutation(self):
        """Keep wrapper-owned Image.info stable after a core palette mutation."""
        self._native_info = deepcopy(self._rust_image.compatibility_info())
        self._native_info_omitted = self._native_info_omitted.difference(
            {"transparency"}
        )
        self._native_info_rebaseline = False

    # TODO(pillow-rs#3ptb): parity-check P-to-alpha source palette and info
    # after success/failure, P-output palette callback exception scopes and
    # dirty commit/warning order, no-palette transparency, plus matrix and
    # transparent-alpha outputs and receipts.
    # VERIFY: source=pending; parity=pending; benchmark=pending
    def _convert_with_execution_context(
        self,
        mode: Optional[str],
        matrix: Optional[Tuple[float, ...]],
        dither: Optional[str],
        palette: str,
        colors: int,
    ) -> "Image":
        # Pillow's convert loads before resolving or validating the target.
        self.load()
        # Pillow snapshots transparency presence before interpreting mode or
        # matrix values; the binding re-reads the owner after callbacks when a
        # later conversion stage consumes the current value.
        transparency_info = self.info
        # Pillow routes identity conversions through the public copy method.
        # Keep palette-default resolution on the typed conversion path.
        host_mode = None
        check_output = False
        matrix_truthiness = None
        if mode is not None and type(mode) not in (
            str, bool, int, tuple, list
        ):
            from .convert_input import resolve_custom_mode

            original_mode = mode
            copy, mode, matrix, palette, check_output, matrix_truthiness = resolve_custom_mode(
                self.mode, mode, matrix, palette
            )
            if copy:
                return self.copy()
            if check_output == "normalize_cms":
                output = self.convert("RGB").convert("LAB")
                bool(original_mode == "P")
                return output
            if check_output:
                host_mode = original_mode
            if check_output == "ordinary" and mode == self.mode and not matrix_truthiness[1]:
                # The host already rejected identity equality, so execute the
                # native conversion without repeating its copy preflight.
                matrix_truthiness = (True, False)
        builtin_mode = type(mode) in (str, bool, int, tuple, list) or mode is None
        if builtin_mode and not mode and self.mode != "P":
            return self.copy()
        builtin_matrix = type(matrix) in (str, bool, int, tuple, list) or matrix is None
        if (host_mode is None and type(mode) is str and mode and mode == self.mode and builtin_matrix and not matrix):
            return self.copy()
        execution_context = self._current_execution_context()
        source_mutation_state = {"palette_alpha_mutated": False}
        try:
            if execution_context is None:
                converted = self._rust_image._convert_with_metadata(
                    mode,
                    matrix=matrix,
                    dither=dither,
                    palette=palette,
                    colors=colors,
                    transparency_info=transparency_info,
                    transparency_owner=self,
                    source_mutation_state=source_mutation_state,
                    matrix_truthiness=matrix_truthiness,
                )
            else:
                converted = self._rust_image._convert_with_metadata(
                    mode,
                    matrix=matrix,
                    dither=dither,
                    palette=palette,
                    colors=colors,
                    execution_context=execution_context,
                    transparency_info=transparency_info,
                    transparency_owner=self,
                    source_mutation_state=source_mutation_state,
                    matrix_truthiness=matrix_truthiness,
                )
        except BaseException:
            # A later conversion fault may follow Pillow's in-place P-alpha
            # palette update. Rebaseline metadata only when the core changed.
            if source_mutation_state["palette_alpha_mutated"]:
                self._rebaseline_info_after_convert_source_mutation()
            raise
        (
            rust_image,
            remove_transparency,
            transparency_value,
            palette_transparency_color,
            matrix_transparency_plan,
            source_palette_mutated,
            palette_callback_adaptive,
            copy_source_info,
            compare_output_palette,
        ) = converted
        if source_palette_mutated:
            self._rebaseline_info_after_convert_source_mutation()
        img = self._new(rust_image)
        if check_output == "cms":
            bool(host_mode == "P")
        elif check_output == "ordinary":
            compare_output_palette = host_mode in ("P", "PA")
        if compare_output_palette and palette != Palette.ADAPTIVE:
            # Pillow compares the palette again after creating the output.
            # This comparison can invoke a host-defined __ne__.
            from . import imagepalette

            img._palette_object = imagepalette.raw(
                "RGB", bytes(rust_image.getpalette_with_input("RGB") or [])
            )
        if not copy_source_info:
            # ImageCms constructs a fresh mapping with the generated profile.
            img.info = {"icc_profile": rust_image.compatibility_info()["icc_profile"]}
        if matrix_transparency_plan is not None:
            # Pillow applies matrix transparency to the copied Image.info only
            # after matrix pixels and _new have completed.
            img.info["transparency"] = rust_image._convert_matrix_transparency(
                matrix, img.info["transparency"], matrix_transparency_plan
            )
        elif remove_transparency:
            img._info.pop("transparency", None)
        elif transparency_value is not None:
            img._info["transparency"] = transparency_value
        elif palette_transparency_color is not None:
            # Pillow allocates P-output transparency only after _new, with
            # ImagePalette.getcolor observing the copied Image.info objects.
            if img.mode == "P" and img.palette:
                palette = img.palette
                try:
                    transparency_index = palette.getcolor(
                        palette_transparency_color, img
                    )
                except Exception as error:
                    if not palette_callback_adaptive:
                        if not isinstance(error, ValueError):
                            raise
                        del img.info["transparency"]
                        if str(error) != "cannot allocate more than 256 colors":
                            _warnings.warn(
                                "Couldn't allocate palette entry for transparency"
                            )
                    else:
                        del img.info["transparency"]
                        _warnings.warn("Couldn't allocate palette entry for transparency")
                else:
                    img.info["transparency"] = transparency_index
            else:
                img.info["transparency"] = palette_transparency_color
        return img

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def paste(
        self,
        im: Union["Image", Tuple[int, ...], int],
        box: Union[
            "Image", Tuple[int, int], Tuple[int, int, int, int], None
        ] = None,
        mask: Optional["Image"] = None,
    ) -> None:
        with _execution_context_scope(self):
            return self._paste_with_execution_context(im, box, mask)

    # TODO(pillow-rs#3ptb): parity-check eager destination pixels/faults,
    # mutation isolation, metadata, and the selected route after Paste.
    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def _paste_with_execution_context(
        self,
        im: Union["Image", Tuple[int, ...], int],
        box: Union[
            "Image", Tuple[int, int], Tuple[int, int, int, int], None
        ] = None,
        mask: Optional["Image"] = None,
    ) -> None:
        # Pillow handles Image-as-mask shorthand before normal box processing.
        if isinstance(box, Image):
            if mask is not None:
                raise ValueError(
                    "If using second argument as mask, third argument must be None"
                )
            mask = box
            box = None
        # Pillow inspects box length and expands a two-coordinate box before
        # resolving or loading the source, then passes coordinates after loads.
        if box is None:
            box = (0, 0)
        box_length = len(box)
        if box_length == 2:
            if isinstance(im, Image):
                size = im.size
            elif isinstance(mask, Image):
                size = mask.size
            else:
                raise ValueError("cannot determine region size; use 4-item box")
            box += (box[0] + size[0], box[1] + size[1])
            box_length = 4
        box_plan = self._rust_image._paste_prepare_box(
            box,
            mask is not None,
            isinstance(im, Image) or isinstance(mask, Image),
            box_length,
        )
        effective_mask = mask
        is_image_source = isinstance(im, Image)
        resolved_image_source = False
        source_core = None
        source_plan = None
        if is_image_source:
            im.load()
            requires_conversion = im.mode != self.mode and (
                self.mode != "RGB" or im.mode not in ("LA", "RGBA", "RGBa")
            )
            if not requires_conversion:
                resolved_image_source = True
            else:
                convert_method = im.convert
                # Preserve Pillow's public base-versus-override boundary:
                # base Convert completes before later destination/mask
                # callbacks, while an override owns its returned wrapper.
                if (
                    type(im) is not Image
                    or "convert" in getattr(im, "__dict__", {})
                    or getattr(convert_method, "__func__", convert_method)
                    is not _BASE_IMAGE_CONVERT_METHOD
                ):
                    # Let Python overrides run before destination and mask
                    # callbacks, as Pillow does. The public base converter
                    # also delegates mode strategy selection to Rust.
                    # TODO(pillow-rs#3ptb): parity-check unopened encoded
                    # sources, deferred Convert results, cached faults, and
                    # destination/mask precedence for this override boundary.
                    # Pillow 12.3.0 compatibility: its paste wrapper trusts a
                    # convert() override's returned mode, while the native
                    # paste path accepts matching physical pixel sizes. Keep
                    # that observable behavior without promising that arbitrary
                    # modes are interchangeable through the public API.
                    # Resolve the actual returned wrapper at Pillow's source
                    # capture boundary below.
                    im = convert_method(self.mode)
                    resolved_image_source = True
                else:
                    # Pillow's base Convert returns completed pixels before
                    # destination/mask callbacks. Rust mode-only Convert routes
                    # may queue, so materialize this result at the same boundary.
                    im = convert_method(self.mode)
                    im.load()
                    resolved_image_source = True
        # Image conversion and color-string resolution happen before the
        # destination load; raw numeric source coercion is retained for the
        # final core call, after destination and mask loading.
        if is_image_source and resolved_image_source:
            # Pillow reads the returned wrapper's core before loading the
            # destination. Distinguish unopened encoded input from a deferred
            # derived result and keep both at this source boundary.
            source_core = im.im
            if isinstance(source_core, RustImage):
                if source_core._is_unloaded_encoded_source():
                    raise AssertionError
                if not source_core._is_materialized():
                    source_core.load(self._current_execution_context())
                source_plan = self._rust_image._paste_prepare_resolved_image_source(
                    source_core
                )
        else:
            source_plan = self._rust_image._paste_prepare_source(
                im, is_image_source
            )
        self.load()
        self._native_info_known_empty = False
        mask_is_active = bool(effective_mask) if effective_mask is not None else False
        if mask_is_active:
            effective_mask.load()
        # Pillow evaluates mask.im before ImagingCore.paste parses the box,
        # mask type, or non-core source value. Preserve subclass overrides.
        effective_mask_core = effective_mask.im if mask_is_active else None
        if source_plan is None:
            source_plan = self._rust_image._paste_defer_resolved_source(source_core)
        execution_context = self._current_execution_context()
        self._rust_image._paste_apply_prepared(
            box_plan,
            source_plan,
            effective_mask_core,
            execution_context,
        )

    # TODO(pillow-rs#3ptb): parity-check per-band eager faults, exact output
    # modes, metadata, and selected/fallback receipts.
    # VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    def split(self) -> Tuple["Image", ...]:
        # Pillow loads pixel storage before splitting the bands.
        with _execution_context_scope(self):
            self.load()
            execution_context = self._current_execution_context()
            bands = self._rust_image.split()
            for band in bands:
                band.load(execution_context)
            return tuple(self._new(band) for band in bands)

    def getbands(self) -> Tuple[str, ...]:
        return self._rust_image.getbands()

    # VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    def copy(self) -> "Image":
        # Pillow materializes the source before copying it.
        self.load()
        return self._new(self._rust_image.copy())

    # VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    def filter(self, filter_type) -> "Image":
        with _execution_context_scope(self):
            return self._filter_with_execution_context(filter_type)

    # TODO(pillow-rs#3ptb): verify public Image.filter output, error order,
    # callback behavior, and selected/fallback receipts. Direct ImagingCore
    # methods used by wrapper callbacks are implementation dependencies and
    # are exercised through their public caller; they have no separate parity
    # lane. Public Image.transform has its own operation matrix above.
    # VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
    def _filter_with_execution_context(self, filter_type) -> "Image":
        from . import imagefilter

        # Pillow loads before validating the filter argument.
        self.load()
        if callable(filter_type):
            filter_type = filter_type()
        # Pillow accepts duck-typed filters; Filter inheritance is not checked.
        if not hasattr(filter_type, "filter"):
            raise TypeError(
                "filter argument should be ImageFilter.Filter instance or class"
            )

        # VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=pending
        def apply_filter(rust_image):
            execution_context = self._current_execution_context()
            if isinstance(filter_type, imagefilter.Filter):
                filtered = filter_type._filter_with_execution_context(
                    rust_image, execution_context
                )
            else:
                # Duck-typed filters receive the live ImagingCore carrier too;
                # context-aware PyImage methods resolve this active route.
                filtered = filter_type.filter(rust_image)
            # Pillow's ImagingCore filter methods return materialized pixels.
            # Keep a Rust filter graph from deferring faults past this callback.
            if isinstance(filtered, RustImage):
                filtered.load(self._current_execution_context())
            return filtered

        # Pass the native Rust image handle, not the public Image wrapper. The
        # built-in filters in this package use typed Rust operations directly.
        # Pillow's callback receives its private ImagingCore. PyImage mirrors
        # its mode, size, bands, readonly, flat sequence access, get/put pixel
        # and data, analysis and palette methods, band extraction and mutation,
        # direct paste, in-place `convert_into`, nearest-edge single-margin
        # `expand`, and cropped native `rankfilter`.
        # PixelAccess keeps the loaded PyImage handle and uses dedicated mapping
        # callbacks. Direct paste writes through the same live handle. Float
        # coordinates truncate in range, saturate at i32 bounds, and map NaN to
        # zero; freeze these adapter-defined edge results in parity. The raw C
        # pointer is outside the behavior target.
        if len(self._rust_image.getbands()) == 1 or isinstance(
            filter_type, imagefilter.MultibandFilter
        ):
            return self._new(apply_filter(self._rust_image))

        filtered_bands = []
        for band_index in range(self._rust_image.bands):
            # Pillow extracts each band immediately before invoking the
            # callback. A callback may mutate the source before the next band
            # is read, so do not snapshot all bands with split() up front.
            execution_context = self._current_execution_context()
            band = self._bind_current_execution_context(
                self._rust_image.getband(band_index, execution_context)
            )
            filtered_bands.append(self._new(apply_filter(band)))

        # Pillow wraps each callback result immediately and module-level merge
        # copies info state from the first wrapped band. Preserve that timing
        # and source when callbacks mutate metadata or return invalid results.
        from .operations import merge

        return merge(self.mode, filtered_bands)

    def thumbnail(
        self,
        size: Tuple[int, int],
        resample: Union[int, str] = Resampling.BICUBIC,
        reducing_gap=2.0,
    ) -> None:
        with _execution_context_scope(self):
            return self._thumbnail_with_execution_context(
                size, resample, reducing_gap
            )

    # VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    def _thumbnail_with_execution_context(
        self,
        size: Tuple[int, int],
        resample: Union[int, str],
        reducing_gap,
    ) -> None:
        """Scale image to fit within size. Aspect ratio handled in Rust."""
        provided_size = tuple(map(_floor, size))
        width, height = provided_size
        plan = self._rust_image._thumbnail_preflight((width, height))
        if plan is None:
            return
        box = None
        if reducing_gap is not None:
            draft = self.draft(
                None,
                (
                    int(size[0] * reducing_gap),
                    int(size[1] * reducing_gap),
                ),
            )
            if draft is not None:
                box = draft[1]
        # Pillow skips resize input conversion if draft changed the image to
        # the already selected target size.
        if self._rust_image.size == plan.output_size:
            return
        # Keep user-defined string conversion outside a PyImage borrow: a
        # custom filter can call back into this wrapper and mutate its image.
        filter_code = _core._thumbnail_filter_code(resample)
        if reducing_gap is not None and reducing_gap < 1.0:
            raise ValueError("reducing_gap must be 1.0 or greater")
        reducing_gap = _core._thumbnail_reducing_gap(reducing_gap)
        # Pillow's resize call loads the source after filter and gap
        # validation. Decode here so malformed lazy images fail at thumbnail
        # call time instead of when a later observation materializes output.
        self.load()
        palette = self.__dict__.get("_palette_object")
        if palette is not None and palette.dirty and self.mode in ("P", "PA"):
            # Commit Python-owned palette bytes only after Pillow's no-op,
            # geometry, filter, and reducing-gap checks have succeeded.
            self._realize_dirty_palette()
        self._native_info_known_empty = False
        if box is not None:
            resized = self._rust_image.resize(
                plan.output_size, filter_code, box, reducing_gap
            )
            self._rust_image = resized
        elif self._rust_image.size == plan.output_size:
            # Filter or gap coercion may resize this wrapper reentrantly after
            # the earlier target-size check. Pillow still completes its
            # already-entered resize call and replaces the core with the
            # current mode's identity-resized copy.
            self._rust_image = self._rust_image.resize(
                plan.output_size, filter_code, None, reducing_gap
            )
        else:
            # Pillow replaces its core during thumbnail. Existing getdata and
            # PixelAccess views retain the old core, so detach this wrapper
            # only after the resize branch is reached.
            current = self._rust_image
            replacement = current._clone_handle()
            replacement._thumbnail_apply_prepared(plan, filter_code, reducing_gap)
            self._rust_image = replacement
        self._rust_image = self._bind_current_execution_context(self._rust_image)

    # TODO(pillow-rs#3ptb): verify nested format callbacks, pending-pipeline
    # receipts, and raw encoder fault order in the frozen CPU matrix.
    # VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    def tobytes(self, encoder_name: str = "raw", *args) -> bytes:
        with _execution_context_scope(self):
            self._realize_dirty_palette()
            return self._rust_image.tobytes_encoded(
                encoder_name, args, self._current_execution_context()
            )

    # TODO(pillow-rs#3ptb): compare public fromarrow read-only/zero-copy
    # behavior and large-buffer latency. The Rust input path now validates and
    # copies Arrow C-data buffers into owned, mode-tagged raster storage; Pillow
    # retains the producer's immutable allocation for the image lifetime.
    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def __arrow_c_schema__(self):
        """Export this loaded image's Arrow C Data Interface schema."""
        with _execution_context_scope(self):
            self.load()
            return self._rust_image.__arrow_c_schema__()

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def __arrow_c_array__(self, requested_schema=None):
        """Export this loaded image as Arrow schema and array capsules."""
        # Pillow ignores requested_schema. Loading the public wrapper before
        # asking the PyO3 adapter preserves its lazy decode boundary.
        _ = requested_schema
        with _execution_context_scope(self):
            self.load()
            return self._rust_image.__arrow_c_array__()

    # VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
    def getpixel(self, xy: Tuple[int, int]):
        """Get pixel value at (x, y). Mode dispatch done in Rust."""
        # Pillow loads before converting the coordinate iterable to a tuple.
        with _execution_context_scope(self):
            self.load()
            return self._rust_image.getpixel_formatted(
                tuple(xy), self._current_execution_context()
            )

    # TODO(pillow-rs#3ptb): parity-check synchronous public mutation output,
    # palette callbacks, partial writes, and selected/fallback receipts.
    # VERIFY: source=reviewed@2027-01-02/owned-rgb-write; parity=pass@2027-01-02/native-arm64-putpixel; benchmark=fail@2027-01-02/native-arm64-putpixel-latency
    def putpixel(self, xy: Tuple[int, int], value):
        """Set pixel value at (x, y). Accepts int, tuple, or list.

        Multiband integers contain packed channel bytes. RGB(A) lists are
        accepted for palette colors; ordinary component values use tuples.
        Negative coordinates count from the right or bottom edge.
        """
        if _IMAGE_EXECUTION_CONTEXT.get() is None:
            with _execution_context_scope(self):
                return self.putpixel(xy, value)
        # Pillow's _ensure_mutable() loads before parsing coordinates or the
        # pixel value. This also materializes any pending Rust pipeline before
        # the in-place write becomes visible.
        self.load()
        original_value = value
        python_palette_resolved = False
        # Keep palette callbacks ahead of the core lookup so reentrant mode or
        # wrapper changes use the same post-callback target as Pillow.
        # TODO(pillow-rs#3ptb): verify palette mutation, callback faults, and
        # coordinate/value ordering in the frozen CPU parity matrix.
        # ImagePalette retains this callback boundary; its base implementation
        # delegates ordinary slot selection to Rust.
        if (
            self.mode in ("P", "PA")
            and isinstance(value, (list, tuple))
            and len(value) in [3, 4]
        ):
            if self.mode == "PA":
                alpha = value[3] if len(value) == 4 else 255
                value = value[:3]
            assert self.palette is not None
            palette_index = self.palette.getcolor(tuple(value), self)
            value = (palette_index, alpha) if self.mode == "PA" else palette_index
            python_palette_resolved = True
        execution_context = self._current_execution_context()
        try:
            core = self._rust_image
            written_in_place = core.putpixel_mode(
                xy, value, self._info, execution_context
            )
            # Coordinate and value callbacks can replace the wrapper's core.
            if not written_in_place or self._rust_image is not core:
                self._rust_image.load(execution_context)
        finally:
            # Low-level Rust calls can still allocate a palette color. Mirror
            # that core mutation for an already-retained Python palette; the
            # public P/PA route above keeps ImagePalette's own dirty state.
            palette = self.__dict__.get("_palette_object")
            if (
                not python_palette_resolved
                and palette is not None
                and isinstance(original_value, (tuple, list))
                and len(original_value) in (3, 4)
            ):
                palette.palette = bytearray(self.getpalette(palette.mode) or [])

    # VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    def quantize(self, colors: int = 256, method=None, kmeans: int = 0,
                 palette=None, dither: int = 1):
        with _execution_context_scope(self):
            return self._quantize_with_execution_context(
                colors, method, kmeans, palette, dither
            )

    # VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    def _quantize_with_execution_context(
        self, colors: int, method, kmeans: int, palette, dither: int
    ):
        """Reduce colors using median cut algorithm."""
        # Pillow loads the source before defaulting or validating the method.
        self.load()
        default_mode = None
        if method is None:
            default_mode = self.mode
            method = 2 if default_mode == "RGBA" else 0
        if self.mode == "RGBA" and method not in (2, 3):
            # Pillow rejects RGBA methods before evaluating palette truthiness
            # or invoking any palette callbacks.
            raise ValueError(
                "Fast Octree (method == 2) and libimagequant (method == 3) "
                "are the only valid methods for quantizing RGBA images"
            )

        if palette:
            # Pillow loads a reference palette only after its RGBA method
            # restriction, but before validating the reference/source modes.
            palette.load()
            if palette.mode != "P":
                raise ValueError("bad mode for palette image")
            if self.mode not in {"RGB", "L"}:
                raise ValueError("only RGB or L mode images can be quantized to a palette")
            native_method = method
            if default_mode == self._rust_image.mode:
                native_method = None
            # The native boundary accepts this binding's typed carrier and
            # adapts foreign Pillow-compatible ImagingCore palette metadata.
            quantized = self._rust_image.quantize(
                256,
                native_method,
                0,
                dither,
                palette.im,
                self.mode,
                self._current_execution_context(),
            )
            result = self._new(quantized)
            assert palette.palette is not None
            result._palette_object = palette.palette.copy()
            return result

        # Keep the core's exact-mode default for ordinary images, including
        # CoreOnly modes. A subclass can override ``mode``; in that case pass
        # Pillow's wrapper-resolved default through to the native strategy.
        native_method = method
        if default_mode == self._rust_image.mode:
            native_method = None
        # Pillow does not consume dither on its no-palette quantize path.
        return self._new(
            self._rust_image.quantize(
                colors,
                native_method,
                kmeans,
                None,
                None,
                self.mode,
                self._current_execution_context(),
            )
        )

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    def getbbox(self, *, alpha_only: bool = True):
        """Bounding box of non-zero regions."""
        # Pillow loads before coercing the native alpha_only argument.
        with _execution_context_scope(self):
            self.load()
            return self._rust_image.getbbox(
                alpha_only, self._current_execution_context()
            )

    # VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    def getextrema(self):
        """Min/max pixel values per band. Returns tuple matching PIL format."""
        # Pillow loads before querying sample extrema.
        with _execution_context_scope(self):
            self.load()
            return self._rust_image.getextrema_formatted(
                self._current_execution_context()
            )

    # TODO(pillow-rs#3ptb): parity-check histogram mode/getextrema callbacks,
    # mask faults, and extrema coercion order against the frozen fault matrix.
    # VERIFY: source=reviewed@2026-12-01; parity=pending; benchmark=pending
    def histogram(self, mask=None, extrema=None):
        """Image histogram per band, optionally ranged for I/F samples."""
        # Pillow loads the source before checking mask truthiness. A masked
        # histogram always uses (0, 0); an unmasked I/F histogram obtains a
        # missing range through the overridable public getextrema method.
        with _execution_context_scope(self):
            self.load()
            if mask:
                mask.load()
                mask = mask.im
                extrema = (0, 0)
            else:
                mask = None
                if self.mode in ("I", "F"):
                    if extrema is None:
                        extrema = self.getextrema()
                else:
                    extrema = None
            execution_context = self._current_execution_context()
            if execution_context is None:
                return self._rust_image.histogram_with_input(mask, extrema)
            return self._rust_image.histogram_with_input(
                mask, extrema, execution_context
            )

    # TODO(pillow-rs#3ptb): parity-check materialized output, mode rejection,
    # channel parsing/fault order, and exact-mode strategy receipts.
    # VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    def getchannel(self, channel):
        """Extract a channel, preserving native single-band and scalar modes."""
        # Pillow loads before parsing or resolving the selector.
        with _execution_context_scope(self):
            self.load()
            # Keep Pillow's Python tuple.index behavior for str subclasses and
            # their equality hooks; only integer parsing belongs in the binding.
            if isinstance(channel, str):
                try:
                    channel = self.getbands().index(channel)
                except ValueError as error:
                    raise ValueError(f'The image has no channel "{channel}"') from error
            execution_context = self._current_execution_context()
            if execution_context is None:
                extracted = self._rust_image.getchannel(channel)
            else:
                extracted = self._rust_image.getchannel(channel, execution_context)
            extracted.load(execution_context)
            return self._new(extracted)

    # VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    def putalpha(self, alpha):
        """Set/replace the alpha channel."""
        with _execution_context_scope(self):
            return self._putalpha_with_execution_context(alpha)

    # VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    def _putalpha_core_operation(self, operation):
        """Keep old PixelAccess handles when Pillow replaces the core."""
        current = self._rust_image
        if not current._putalpha_core_replacement_required():
            return operation(current)

        replacement = current._clone_handle()
        current_mode = current.mode
        try:
            result = operation(replacement)
        except BaseException:
            # Pillow installs a replacement core before later alpha parsing or
            # mask faults. Publish that state while retaining the former core
            # only when the operation actually performed the mode promotion.
            if replacement.mode != current_mode:
                self._rust_image = replacement
            raise
        self._rust_image = replacement
        return result

    # TODO(pillow-rs#3ptb): verify promotion-before-callback state, retained
    # PixelAccess identity by mode, partial mutation on errors, output pixels,
    # and selected/fallback receipts.
    # VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    def _putalpha_with_execution_context(self, alpha):
        """Apply Pillow's alpha contract under the destination's CPU route."""
        # Pillow's _ensure_mutable() loads the image before coercing alpha.
        self.load()
        execution_context = self._current_execution_context()
        self._native_info_known_empty = False
        self._sync_observed_info()
        try:
            if type(alpha) is Image:
                if alpha is self:
                    # Pillow promotes the destination before inspecting the
                    # mask mode. Aliasing makes that promotion change alpha's
                    # mode too, so preserve it before the core mask check.
                    self._putalpha_core_operation(
                        lambda image: image.prepare_putalpha_data_input(
                            execution_context
                        )
                    )
                    self._rust_image.load(execution_context)
                    self._rust_image.putalpha_image_input(
                        alpha._rust_image, execution_context
                    )
                    return
                # Pillow rejects unsupported destinations before loading the
                # mask. For supported 1/L masks, load the actual wrapper so its
                # materialized and observed-info state is retained.
                self._rust_image.validate_putalpha_data_destination()
                # Pillow promotes before reading the mask mode or calling its
                # load method. Make the target mode visible to those callbacks;
                # PutAlphaData later replaces this provisional alpha.
                self._putalpha_core_operation(
                    lambda image: image.prepare_putalpha_data_input(
                        execution_context
                    )
                )
                self._rust_image.load(execution_context)
                if alpha.mode in ("1", "L"):
                    alpha.load()
                self._rust_image.putalpha_image_input(
                    alpha._rust_image, execution_context
                )
            else:
                is_builtin_integer = type(alpha) is int or type(alpha) is bool
                if not is_builtin_integer:
                    # Pillow changes the destination mode before checking
                    # whether a non-scalar argument is an Image or coercing it.
                    self._putalpha_core_operation(
                        lambda image: image.prepare_putalpha_input(
                            execution_context
                        )
                    )
                    self._rust_image.load(execution_context)
                if isinstance(alpha, Image):
                    if alpha.mode not in ("1", "L"):
                        raise ValueError("illegal image mode")
                    alpha.load()
                    if alpha.mode == "1":
                        alpha = alpha.convert("L")
                    self._rust_image.putalpha_image_input(
                        alpha._rust_image, execution_context
                    )
                    return
                if is_builtin_integer:
                    self._putalpha_core_operation(
                        lambda image: image.putalpha_input(alpha, execution_context)
                    )
                elif not self._rust_image.putalpha_input_prepared(
                    alpha, execution_context
                ):
                    # Pillow resolves the module-level public ``new`` at this
                    # fallback point, then routes its result through putalpha.
                    pil_image = _modules.get("PIL.Image")
                    factory = (
                        getattr(pil_image, "new", Image.new)
                        if pil_image is not None
                        else Image.new
                    )
                    self.putalpha(factory("L", self.size, alpha))
        finally:
            # PutAlpha can promote the destination before a later host or
            # mask fault. Complete staged promotion/mutation before returning.
            self._rust_image.load(execution_context)
            # Pillow can promote the destination before rejecting an invalid
            # alpha input. Keep a retained public info mapping in sync even
            # when the core reports that later validation error.
            self._sync_observed_info()

    # TODO(pillow-rs#3ptb): parity-check eager pixels/fault timing and selected
    # /fallback receipts for each declared CPU architecture and exact mode.
    # Factor-one calls intentionally use Crop; they do not exercise Rust's
    # direct reduce_public factor-one contract.
    # TODO(pillow-rs#3ptb): verify list [1, 1] strict box checks and LA/RGBA
    # convert/reduce/convert outputs, callback order, and route receipts. The
    # Python list route now uses reduce_core_contract; direct Rust
    # reduce_public retains its separate public Crop contract.
    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    def reduce(
        self,
        factor: int | tuple[int, int],
        box: tuple[int, int, int, int] | None = None,
    ) -> "Image":
        """Reduce image by integer factor through the Rust core."""
        with _execution_context_scope(self):
            # Pillow normalizes scalars, then shortcuts only factor equality
            # with tuple (1, 1); list identities continue through Reduce.
            if not isinstance(factor, (list, tuple)):
                factor = (factor, factor)
            if factor == (1, 1):
                return self.crop(box)
            if box is None:
                box = (0, 0) + self.size
            if self.mode in ("LA", "RGBA"):
                premultiplied_mode = {"LA": "La", "RGBA": "RGBa"}[self.mode]
                instance_dict = object.__getattribute__(self, "__dict__")
                custom_conversion = (
                    "convert" in instance_dict
                    or getattr(type(self), "convert", None)
                    is not _BASE_IMAGE_CONVERT_METHOD
                )
                if custom_conversion or isinstance(factor, list):
                    converted = self.convert(premultiplied_mode)
                    reduced = converted.reduce(factor, box=box)
                    return reduced.convert(self.mode)
            # Pillow loads before its core parser converts factor and box items.
            self.load()
            execution_context = self._current_execution_context()
            reduced = self._rust_image.reduce(factor, box)
            reduced.load(execution_context)
            return self._new(reduced)

    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def load(self):
        """Load pixel data and return a mutable Pillow-style pixel view."""
        if _IMAGE_EXECUTION_CONTEXT.get() is None:
            with _execution_context_scope(self):
                return self._load_with_execution_context()
        return self._load_with_execution_context()

    # VERIFY: source=reviewed@2027-01-02/loaded-handle-state; parity=pass@2027-01-02/native-arm64-load-lifecycle; benchmark=fail@2027-01-02/native-arm64-compositing-latency
    def _load_with_execution_context(self):
        """Load the image and retain its selected route for PixelAccess."""
        self._native_info_known_empty = False
        if (
            type(self) is Image and self._native_info is None and self._readonly == 0
            and Image.readonly is _BASE_IMAGE_READONLY
            and self.__dict__.get("_palette_object") is None
            and type(self._rust_image) is RustImage
            and self._rust_image._is_loaded()
        ):
            return PixelAccess(self._rust_image, self._current_execution_context())
        if self._native_info is not None:
            self._sync_observed_info()
        # TODO(pillow-rs#3ptb): parity-check P/PA encoded-source fault order,
        # allocation/mmap failures, and wrapper mode overrides at load_prepare.
        # ImageFile.load_prepare commits dirty P palettes before decoding, but
        # PA reaches its final base load after decoding. Deferred Rust pipelines
        # already have an established mode, so commit before resolving their ops.
        has_palette = self.__dict__.get("_palette_object") is not None
        unopened_encoded_at_entry = (
            has_palette and self._rust_image._is_unloaded_encoded_source()
        )
        palette_before_decode = (
            unopened_encoded_at_entry and self._rust_image.mode == "P"
        )
        if has_palette and (not unopened_encoded_at_entry or palette_before_decode):
            self._realize_dirty_palette()
        execution_context = self._current_execution_context()
        self._rust_image.load(execution_context)
        if self.readonly:
            # Arrow pixels were copied into Rust-owned storage at import, so
            # this is the equivalent of Pillow's detach-on-load transition.
            self.readonly = 0
        if unopened_encoded_at_entry and not palette_before_decode:
            self._realize_dirty_palette()
        if self._native_info is not None:
            self._sync_observed_info()
        return PixelAccess(self._rust_image, execution_context)

    # VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    def alpha_composite(self, im, dest=(0, 0), source=(0, 0)):
        with _execution_context_scope(self):
            return self._alpha_composite_with_execution_context(im, dest, source)

    # VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    def _alpha_composite_with_execution_context(self, im, dest, source):
        """Composite through Pillow-compatible crop callbacks and Rust pixels."""
        # TODO(pillow-rs#3ptb): verify instance route receipts for full, cropped,
        # padded, and subclass-overridden paths.
        self._native_info_known_empty = False
        # Pillow's host method validates Sequence types and performs coordinate
        # arithmetic before dispatching to public crop/paste. Keep those host
        # protocols here; Rust owns only the alpha-composite pixel operation.
        if not isinstance(source, (list, tuple)):
            raise ValueError("Source must be a list or tuple")
        if not isinstance(dest, (list, tuple)):
            raise ValueError("Destination must be a list or tuple")
        if len(source) == 4:
            overlay_crop_box = tuple(source)
        elif len(source) == 2:
            overlay_crop_box = tuple(source) + im.size
        else:
            raise ValueError("Source must be a sequence of length 2 or 4")
        if len(dest) != 2:
            raise ValueError("Destination must be a sequence of length 2")
        if min(source) < 0:
            raise ValueError("Source must be non-negative")

        if overlay_crop_box == (0, 0, *im.size):
            overlay = im
        else:
            overlay = im.crop(overlay_crop_box)

        box = tuple(dest) + (dest[0] + overlay.width, dest[1] + overlay.height)
        if box == (0, 0, *self.size):
            background = self
        else:
            background = self.crop(box)
        from .operations import alpha_composite as _alpha_composite

        self.paste(_alpha_composite(background, overlay), box)

    # TODO(pillow-rs#3ptb): freeze GetColors outputs, mode-property override
    # faults, maxcolors comparison faults, and route receipts in CPU parity.
    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
    def getcolors(self, maxcolors=256):
        """Return list of [count, color] pairs or None if too many colors."""
        # Pillow loads before mode-specific maxcolors handling.
        with _execution_context_scope(self):
            self.load()
            # Pillow selects its histogram branch from the public, overridable
            # mode property. The bool preserves that decision; Rust selects its
            # pixel strategy from the actual DynamicImage identity.
            histogram_mode = self.mode in ("1", "L", "P")
            return self._rust_image.getcolors_formatted(
                maxcolors,
                histogram_mode,
                self._current_execution_context(),
            )

    # VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    def getdata(self, band=None):
        """Return pixel data through Pillow's ``ImagingCore`` sequence API."""
        # TODO(pillow-rs#3ptb): Run the full CPU architecture receipt matrix
        # for these modes after Stage 5 source closure. The focused 20-case
        # CPU-default output matrix has passed.
        # Pillow loads before validating an explicit band index.
        with _execution_context_scope(self):
            self.load()
            execution_context = self._current_execution_context()
            if band is not None:
                values = self._rust_image.getdata_formatted(band, execution_context)
                # Pillow keeps the original mode for single-band 1/L/P images;
                # selecting a channel from a multiband image produces an L core.
                result_mode = self.mode if self.mode in ("1", "L", "P") else "L"
                return ImagingCore(values, result_mode, self.size)
            mode, size = self.mode, self.size
            self._has_getdata_views = True
            values = _ImageDataSequence(
                self._rust_image, size, execution_context=execution_context
            )
            return ImagingCore(values, mode, size)

    # TODO(pillow-rs#3ptb): verify synchronous bulk outputs, callback order,
    # prefix writes after errors, and selected/fallback receipts.
    # VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=pending
    def putdata(self, data, scale=1.0, offset=0.0):
        """Replace pixels from scalar samples or multiband color tuples."""
        if _IMAGE_EXECUTION_CONTEXT.get() is None:
            with _execution_context_scope(self):
                return self.putdata(data, scale, offset)
        # Pillow's _ensure_mutable() loads before checking/coercing `data`.
        self.load()
        self._native_info_known_empty = False
        execution_context = self._current_execution_context()
        self._rust_image.putdata_formatted(
            data, scale, offset, execution_context
        )
        self._rust_image.load(execution_context)

    # VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
    def getprojection(self):
        """Return horizontal and vertical projections."""
        # Pillow loads before scanning projections.
        with _execution_context_scope(self):
            self.load()
            return self._rust_image.getprojection(
                self._current_execution_context()
            )

    # VERIFY: source=reviewed@2026-11-20; parity=pending; benchmark=pending
    def entropy(self, mask=None, extrema=None):
        """Calculate image entropy, optionally ranging native I/F samples."""
        # VERIFY: source=reviewed@2027-01-02/entropy-single-mode-read; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=pending
        # NO_PILLOW_SUPPORT: Pillow's Image.entropy accepts only a mask.
        # Pillow loads the source before checking mask truthiness, then loads
        # a truthy mask before handing both cores to the entropy operation.
        with _execution_context_scope(self):
            self.load()
            if mask:
                mask.load()
                extrema = None
            else:
                mask = None
                if self.mode in ("I", "F"):
                    if extrema is None:
                        extrema = self.getextrema()
                else:
                    extrema = None
            return self._rust_image.entropy_with_input(
                mask, extrema, self._current_execution_context()
            )

    def seek(self, frame):
        """Seek to frame in multi-frame image."""
        self._native_info_known_empty = False
        self._rust_image.seek(frame)

    def tell(self):
        """Return current frame number."""
        return self._rust_image.tell()

    def close(self):
        """Close the image file and release resources."""
        if isinstance(self._rust_image, _ClosedImage):
            return None
        self._native_info_known_empty = False
        self._rust_image.close()
        self._rust_image = _ClosedImage()

    # TODO(pillow-rs#3ptb): verify handler load/callback order, returned-object
    # identity, exception propagation, target-only L-to-RGB outputs/faults,
    # eager LUT output, and strategy receipts.
    # VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
    def point(self, lut, mode=None):
        """Apply lookup table or function to each pixel."""
        with _execution_context_scope(self):
            self.load()
            if isinstance(lut, ImagePointHandler):
                return lut.point(self)
            execution_context = self._current_execution_context()
            if execution_context is None:
                result = self._rust_image.point(lut, mode)
            else:
                result = self._rust_image.point(lut, mode, execution_context)
            result.load(execution_context)
            return self._new(result)

    # TODO(pillow-rs#3ptb): freeze source decode, RNG order, output/fault timing,
    # and selected/fallback receipts for EffectSpread in the CPU matrix.
    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def effect_spread(self, distance):
        """Simple spread/blur effect."""
        with _execution_context_scope(self):
            self.load()
            execution_context = self._current_execution_context()
            spread = self._rust_image.effect_spread(distance)
            spread.load(execution_context)
            return self._new(spread)

    # VERIFY: source=reviewed@2026-11-22; parity=pending; benchmark=pending
    def apply_transparency(self):
        """Commit P-mode transparency to its palette without changing pixels."""
        with _execution_context_scope(self):
            if self.mode == "P" and "transparency" in self.info:
                self._realize_dirty_palette()
            self._native_info_known_empty = False
            self._sync_observed_info()
            result = self._rust_image.apply_transparency()
            self._sync_observed_info()
            self.__dict__.pop("_palette_object", None)
            return result

    def get_child_images(self):
        """Return list of child images (multi-frame)."""
        return list(map(Image, self._rust_image.get_child_images()))

    # VERIFY: source=reviewed@2026-12-10; parity=pass@migration-parity-dee7a1fa052b47138d0e3c735ad78c01; benchmark=pending
    def get_flattened_data(self, band=None):
        """Return flattened pixel data matching PIL format."""
        if band is not None:
            return tuple(self.getdata(band))
        with _execution_context_scope(self):
            self.load()
            # Match getdata's existing view bookkeeping and eager load boundary,
            # but avoid routing an eager tuple result through ImagingCore and its
            # Python per-pixel slicing iterator.
            self._has_getdata_views = True
            values = self._rust_image.getdata_formatted(
                None, self._current_execution_context()
            )
            if not isinstance(values, bytes):
                return tuple(values)
            bands = self._rust_image.bands
            if bands == 1:
                return tuple(values)
            return tuple(_iter_unpack(f"{bands}B", values))

    def getexif(self):
        """Return EXIF data as dict, matching PIL's Image.Exif."""
        raw = bytes(self._rust_image.getexif())
        return _ExifCompat(raw, loaded_exif=self.format != "TIFF")

    # VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
    def getim(self):
        """Return the live Rust-owned internal-image handle."""
        return self._rust_image.getim()

    # VERIFY: source=reviewed@2026-12-16; parity=pass@230ec2f13e2948f68ee415446a56ddc9; benchmark=n/a
    def getpalette(self, rawmode="RGB"):
        """Return the retained palette, or None when no palette is attached.

        Preserve the exact retained bytes. WEB palette has 226 colors (678
        bytes), while encoded and explicitly attached palettes may retain
        trailing black entries.
        """
        # Pillow loads and realizes dirty palette metadata before reading it.
        self.load()
        palette = self._rust_image.getpalette_with_input(rawmode)
        if palette is not None:
            return palette
        wrapper_palette = self.__dict__.get("_palette_object")
        if wrapper_palette is None:
            return None
        from .imagepalette import ImagePalette

        if type(wrapper_palette) is not ImagePalette:
            return None
        palette_mode, data = wrapper_palette.getdata()
        if palette_mode != rawmode:
            return None
        return list(data)

    # VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    def _rebase_native_info_after_palette_commit(self):
        """Keep public metadata aligned after committing raw palette alpha."""
        self._native_info = deepcopy(self._rust_image.compatibility_info())
        self._native_info_omitted = self._native_info_omitted.difference(
            {"transparency"}
        )
        self._native_info_rebaseline = False

    # VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    def _realize_dirty_palette(self):
        """Commit Python ImagePalette bytes when Pillow would load the image."""
        # TODO(pillow-rs#3ptb): verify dirty-palette Transform fill and output
        # metadata against the frozen CPU matrix, including absent-versus-empty
        # getpalette results. Save invokes this through
        # Image.load after resolving its format. Paste realizes source,
        # destination, and active mask in Pillow's order; source-core aliasing
        # and subclass convert hooks are tracked at the Paste owner. Thumbnail
        # preflights geometry and filter
        # before palette commit; explicit-source RemapPalette delays load until
        # after dest_map parsing.
        palette = self.__dict__.get("_palette_object")
        if palette is None:
            return
        _realize_palette_at_load(
            self._rust_image,
            palette,
            lambda: self.info,
            self._rebase_native_info_after_palette_commit,
        )

    # VERIFY: source=reviewed@2026-11-15; parity=pass@migration-parity-7c21795fe4c64b9fb62b5c0f747ef248; benchmark=n/a
    def getxmp(self, *, strip_namespaces=True):
        """Return XMP metadata. Returns empty dict."""
        return dict(self._rust_image.getxmp())

    # VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    def putpalette(self, data, rawmode="RGB"):
        """Attach a palette to the image."""
        # TODO(pillow-rs#3ptb): freeze mode/palette override callbacks,
        # lazy/materialized L/LA transitions, rawmode faults, retained state,
        # and route receipts.
        # Pillow checks the wrapper mode before constructing ImagePalette.raw;
        # keep this host-boundary check ahead of those palette operations.
        with _execution_context_scope(self):
            from PIL import ImagePalette

            source_mode = self.mode
            if source_mode not in ("L", "LA", "P", "PA"):
                raise ValueError("illegal image mode")
            if isinstance(data, ImagePalette.ImagePalette):
                # Pillow re-wraps the source bytes instead of copying the
                # palette object's mode and dirty bookkeeping.
                palette = ImagePalette.raw(data.rawmode or "RGB", data.palette)
            else:
                palette = ImagePalette.raw(rawmode, data)

            self._native_info_known_empty = False
            self._palette_object = palette
            # Core derives the P/PA identity from the typed raster mode. Its
            # result also captures Pillow's existing-image load requirement.
            mode_transition_requires_load = (
                self._rust_image.stage_palette_attachment()
            )
            if rawmode.startswith("CMYK"):
                palette.mode = "CMYK"
            elif "A" in rawmode:
                palette.mode = "RGBA"
            if palette.mode == palette.rawmode:
                palette.rawmode = None

            if mode_transition_requires_load or palette.rawmode:
                if mode_transition_requires_load:
                    # An existing Pillow core realizes dirty palette state
                    # before its load returns, even if Rust stages the mode
                    # change as a deferred pipeline to preserve shared pixels.
                    self._realize_dirty_palette()
                # Pillow commits a pending raw palette immediately when its
                # layout needs decoding. For an unopened encoded source, load()
                # decodes first and commits the raw palette afterward.
                self.load()
            self._sync_observed_info()

    def show(self, title=None):
        """Display the image using the registered :mod:`PIL.ImageShow` viewers."""
        from PIL import ImageShow

        ImageShow.show(self, title)

    @staticmethod
    def _qt_imports():
        """Return (QImage, qRgb, QPixmap) from the already-loaded Qt binding.

        Detects which Qt binding is present in sys.modules first, so we never
        load a second binding into the same process (which would abort Qt).
        Prefers the binding that created the QApplication instance.
        """
        import sys

        # Determine which binding created the QApplication (if any)
        app_binding = None
        for binding, widget_mod in [
            ("PyQt6", "PyQt6.QtWidgets"),
            ("PyQt5", "PyQt5.QtWidgets"),
            ("PySide6", "PySide6.QtWidgets"),
            ("PySide2", "PySide2.QtWidgets"),
        ]:
            if widget_mod in sys.modules:
                try:
                    mod = sys.modules[widget_mod]
                    app = mod.QApplication.instance()
                    if app is not None:
                        app_binding = binding
                        break
                except Exception:
                    pass

        # Try app_binding first, then any loaded binding, then fallback
        for binding, mod_names in [
            ("PyQt6",     ("PyQt6.QtGui",)),
            ("PyQt5",     ("PyQt5.QtGui",)),
            ("PySide6",   ("PySide6.QtGui",)),
            ("PySide2",   ("PySide2.QtGui",)),
        ]:
            if app_binding and binding != app_binding:
                continue
            try:
                mod = __import__(mod_names[0], fromlist=["QImage", "qRgb", "QPixmap"])
                return mod.QImage, mod.qRgb, mod.QPixmap
            except ImportError:
                continue

        raise ImportError("Qt bindings are not installed")

    @staticmethod
    def _align8to32(data: bytes, width: int, mode: str) -> bytes:
        """Convert each scanline from 8-bit to 32-bit aligned (PIL / Qt compatibility).

        Delegates to Rust core for row alignment padding logic.
        """
        bits_per_pixel = {"1": 1, "L": 8, "P": 8}.get(mode, 8)
        return _core.align_row_to_32(data, width, bits_per_pixel)

    def toqimage(self):
        """Convert to Qt QImage. Matches PIL's ImageQt._toqclass_helper format mapping."""
        QImage, qRgb, _QPixmap = self._qt_imports()

        mode = self.mode
        w, h = self.size
        colortable = list(
            map(
                lambda color: qRgb(*color),
                self._rust_image.indexed_color_table(),
            )
        )

        if mode == "1":
            raw_data = self.tobytes("raw", "1")
            raw_data = self._align8to32(raw_data, w, "1")
            fmt = QImage.Format_Mono
        elif mode == "L":
            raw_data = self.tobytes("raw", "L")
            raw_data = self._align8to32(raw_data, w, "L")
            fmt = QImage.Format_Indexed8
        elif mode == "P":
            raw_data = self.tobytes("raw", "P")
            raw_data = self._align8to32(raw_data, w, "P")
            fmt = QImage.Format_Indexed8
        elif mode == "RGB":
            # Match PIL: convert to RGBA, use BGRA byte order, Format_RGB32
            rgba = self.convert("RGBA")
            raw_data = rgba.tobytes("raw", "BGRA")
            fmt = QImage.Format_RGB32
        elif mode == "RGBA":
            raw_data = self.tobytes("raw", "BGRA")
            fmt = QImage.Format_ARGB32
        else:
            # Convert unsupported modes to RGBA first
            return self.convert("RGBA").toqimage()

        qimg = QImage(raw_data, w, h, fmt)
        if mode in ("L", "P"):
            qimg.setColorTable(colortable)
        return qimg

    def toqpixmap(self):
        """Convert to Qt QPixmap. Requires PyQt5, PyQt6, PySide2, or PySide6."""
        _QImage, _qRgb, QPixmap = self._qt_imports()
        return QPixmap.fromImage(self.toqimage())

    # VERIFY: source=reviewed@2027-01-02/raw-luma-metadata; parity=pass@2027-01-02/merge-loaded-arm64; benchmark=pending
    def frombytes(self, data, decoder_name="raw", *args):
        """Create image from raw pixel bytes or replace in-place.

        Supports both calling patterns matching PIL API:
        - Image.frombytes(mode, size, data) → creates new image (class method)
        - im.frombytes(data) → replaces pixel data in-place (instance method)
        """
        # TODO(pillow-rs#3ptb): verify class/instance faults, P/PA palette
        # construction order, retained-view/metadata updates, reentrant buffer
        # callbacks, and partial decoder writes.
        from ._core import Image as RustImage

        # Detect class method: Image.frombytes(mode, size, data, ...)
        # Positional args after self shift: data=mode, decoder_name=size, args[0]=pixel_data
        # Also handles: img.frombytes(data) where self is an instance with _rust_image
        if hasattr(self, '_rust_image'):
            # Instance method: im.frombytes(data, decoder_name, *args)
            size = self.size
            if size[0] == 0 or size[1] == 0:
                return None
            mode = self.mode
            self._rust_image._frombytes_in_place(
                mode, size, data, decoder_name, *args
            )
            self._native_info_known_empty = False
            return None

        # Class method: Image.frombytes(mode, size, data, ...)
        mode = self if isinstance(self, str) else data
        size = data if isinstance(self, str) else decoder_name
        pixel_data = decoder_name if isinstance(self, str) else args[0] if args else None
        decoder = args[0] if isinstance(self, str) and args else "raw"
        raw_args = args[1:] if isinstance(self, str) and args else ()
        result = Image(RustImage.frombytes(mode, size, pixel_data, decoder, *raw_args))
        if mode in ("P", "PA"):
            from .imagepalette import ImagePalette

            result._palette_object = ImagePalette()
        # A raw L raster has no decoder metadata or palette to realize.
        if type(mode) is str and mode == "L" and type(decoder) is str and decoder == "raw" and not raw_args:
            result._native_info_known_empty = True
        return result

    @classmethod
    def fromarray(cls, obj, mode=None):
        """Create an image from an object implementing ``__array_interface__``."""
        from .operations import fromarray as _fromarray
        return _fromarray(obj, mode)

    @classmethod
    def linear_gradient(cls, mode: str) -> "Image":
        """Generate 256x256 linear gradient from black to white, top to bottom."""
        from .operations import linear_gradient as _linear_gradient
        return _linear_gradient(mode)

    @classmethod
    def radial_gradient(cls, mode: str) -> "Image":
        """Generate 256x256 radial gradient from black to white, centre to edge."""
        from .operations import radial_gradient as _radial_gradient
        return _radial_gradient(mode)

    @classmethod
    def effect_mandelbrot(
        cls,
        size: Tuple[int, int],
        extent: Tuple[float, float, float, float],
        quality: int,
    ) -> "Image":
        """Generate a Mandelbrot set covering the given extent."""
        from .operations import effect_mandelbrot as _effect_mandelbrot
        return _effect_mandelbrot(size, extent, quality)

    @classmethod
    def frombuffer(cls, mode: str, size: Tuple[int, int], data, decoder_name: str = "raw", *args) -> "Image":
        """Create an image from pixel data in a byte buffer. Delegates to frombytes."""
        from .operations import frombuffer as _frombuffer
        return _frombuffer(mode, size, data, decoder_name, *args)

    @staticmethod
    def eval(image, *args):
        """Apply a function to each pixel through Image.point."""
        return image.point(args[0])

    # TODO(pillow-rs#3ptb): verify pending-pipeline route receipts and mode
    # rejection order for XBM export in the frozen CPU matrix.
    # VERIFY: source=reviewed@2026-11-21; parity=pending; benchmark=pending
    def tobitmap(self, name="image"):
        """Convert to X11 bitmap format."""
        with _execution_context_scope(self):
            self._realize_dirty_palette()
            return self._rust_image.tobitmap(self._current_execution_context())

    # TODO(pillow-rs#3ptb): verify intermediate mode/palette mutation,
    # palette.tobytes, virtual Convert/final PutPalette, and callback faults.
    # self.copy() preserves the virtual copy/_new boundary.
    # VERIFY: source=reviewed@2026-11-26; parity=pass@migration-parity-31c07518eeb643f49dc41529b17d807f; benchmark=pending
    def remap_palette(self, dest_map, source_palette=None):
        """Remap image palette using destination map."""
        from PIL import ImagePalette

        with _execution_context_scope(self):
            if self.mode not in ("L", "P"):
                raise ValueError("illegal image mode")
            # Pillow loads P before reading its implicit palette. The binding
            # snapshots that palette or reads explicit length before map iteration.
            if self.mode == "P" and source_palette is None:
                self.load()
            original_dest_map = dest_map
            remap_plan = self._rust_image.remap_palette_prepare(
                dest_map, source_palette
            )
            # Pillow copies after map preparation. Keep its virtual copy/_new
            # route, install the intermediate palette in typed core state,
            # then preserve public Convert and final PutPalette dispatch.
            palette_mode = remap_plan.palette_mode
            copied = self.copy()
            copied._rust_image.stage_palette_attachment()
            mapping_palette = remap_plan.mapping_palette
            copied.palette = ImagePalette.ImagePalette(
                palette_mode, palette=mapping_palette
            )
            # Pillow installs this intermediate through ImagingCore directly;
            # it does not call the wrapper's virtual putpalette method here.
            mapping_palette_data = copied.palette.tobytes()
            copied._rust_image.attach_palette(
                mapping_palette_data, remap_plan.mapping_rawmode, palette_mode
            )
            remapped = copied.convert("L")
            remapped.putpalette(remap_plan.selected_palette, palette_mode)
            if "transparency" in self.info:
                try:
                    remapped.info["transparency"] = original_dest_map.index(
                        self.info["transparency"]
                    )
                except ValueError:
                    if "transparency" in remapped.info:
                        del remapped.info["transparency"]
            return remapped

    def draft(self, mode, size):
        """Configure decoder for draft mode. Returns None matching PIL."""
        return None

    # VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=pending
    def transform(
        self,
        size: tuple[int, int],
        method: Transform | ImageTransformHandler | SupportsGetData,
        data: Sequence[Any] | None = None,
        resample: int = Resampling.NEAREST,
        fill: int = 1,
        fillcolor: float | tuple[float, ...] | str | None = None,
    ) -> "Image":
        with _execution_context_scope(self):
            return self._transform_with_execution_context(
                size, method, data, resample, fill, fillcolor
            )

    # VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    def _transform_with_execution_context(
        self,
        size: tuple[int, int],
        method: Transform | ImageTransformHandler | SupportsGetData,
        data: Sequence[Any] | None = None,
        resample: int = Resampling.NEAREST,
        fill: int = 1,
        fillcolor: float | tuple[float, ...] | str | None = None,
    ) -> "Image":
        """Apply a built-in transform or dispatch a Pillow method object."""
        if self.mode in ("LA", "RGBA") and resample != Resampling.NEAREST:
            premultiplied_mode = {"LA": "La", "RGBA": "RGBa"}[self.mode]
            return (
                self.convert(premultiplied_mode)
                .transform(size, method, data, resample, fill, fillcolor)
                .convert(self.mode)
            )

        if isinstance(method, ImageTransformHandler):
            return method.transform(size, self, resample=resample, fill=fill)

        if hasattr(method, "getdata"):
            method, data = method.getdata()
        if data is None:
            raise ValueError("missing method data")

        source = self._rust_image
        mode = self.mode
        # Image.transform constructs its destination with Image.new, whose
        # host size checks precede fill color and palette callbacks.
        _check_new_image_size(size)
        # Image.new resolves string colors for every mode and P tuple colors
        # before native destination allocation.
        native_fillcolor, fill_palette = _prepare_new_image_color(mode, fillcolor)

        # Pillow's Image.new allocates the destination before _new copies its
        # temporary palette; source-palette replacement follows that copy.
        plan = source._transform_prepare(
            size, mode, native_fillcolor, self._current_execution_context()
        )
        output_palette = _new_image_palette(mode, fill_palette)
        assign_output_palette = mode in ("P", "PA")
        # Pillow reads self.mode again after Image.new has returned. Keep that
        # second read separate from the mode captured for the new raster.
        if self.mode in ("P", "PA"):
            palette = self.palette
            # Pillow copies P and PA palettes before transforming, including
            # palette subclasses and empty mesh data.
            if palette:
                output_palette = palette.copy()
                assign_output_palette = True
                # Pillow assigns the copied wrapper palette to the new Image;
                # a clean copy does not attach that metadata to the core raster.
                plan._clear_palette_for_wrapper_copy()
        # TODO(pillow-rs#3ptb): verify wrapper-mode changes across mode reads,
        # output/error order, fill callbacks, handler/getdata/MESH behavior;
        # P fill/source palette precedence and constructor/copy callback order
        # now follow Image.new/_new; verify callback results/faults, empty
        # outputs, dirty realization, PA metadata, and selected/fallback
        # receipts across declared mode/architecture.
        # The direct low-level self.im.transform method is internal and is not
        # this parity target.
        info_snapshot = self._capture_info_state()
        palette_alpha_committed = False

        def note_palette_alpha_commit():
            nonlocal palette_alpha_committed
            palette_alpha_committed = True

        method_is_mesh = method == Transform.MESH
        method_box_size = None
        if not method_is_mesh:
            box = (0, 0) + size
            method_box_size = (box[2] - box[0], box[3] - box[1])

        if not method_is_mesh:
            method, data = _transform_method_data(method, data, method_box_size)

        if method_is_mesh:
            # Pillow allocates the destination before requesting the first mesh
            # item, then transforms and pastes each quad before advancing.
            mesh_state = source._transform_mesh_begin(plan)
            for box, quad in data:
                quad_size = (box[2] - box[0], box[3] - box[1])
                _, coefficients = _transform_method_data(
                    Transform.QUAD, quad, quad_size
                )
                current_source = self._rust_image
                current_source._transform_validate_filter(resample)
                # Pillow's transform helper loads its source before loading
                # the destination whose copied palette may still be dirty.
                self.load()
                current_source = self._rust_image
                _realize_palette_at_load(
                    mesh_state,
                    output_palette,
                    lambda: info_snapshot[0],
                    note_palette_alpha_commit,
                )
                # A callback may replace the source between records. The Rust
                # core checks this captured source against the output mode.
                current_source._transform_mesh_record(
                    mesh_state, box, coefficients, resample
                )
            rust_image = self._rust_image._transform_mesh_finish(mesh_state)
        else:
            current_source = self._rust_image
            current_source._transform_validate_filter(resample)
            self.load()
            current_source = self._rust_image
            _realize_palette_at_load(
                plan,
                output_palette,
                lambda: info_snapshot[0],
                note_palette_alpha_commit,
            )
            data_plan = current_source._transform_data(method, data, resample)
            rust_image = current_source._transform_apply(plan, data_plan)

        result = Image(rust_image)
        result._copy_info_state_from_snapshot(info_snapshot)
        if assign_output_palette:
            result._palette_object = output_palette
        if palette_alpha_committed:
            result._rebase_native_info_after_palette_commit()
        return result

    def verify(self):
        """Verify file contents. Raises exception if corrupted."""
        # Pillow's base Image.verify() is a no-op; file-backed ImageFile
        # instances provide the verification behavior. Derived and in-memory
        # images use the base contract, even when their Rust representation is
        # a deferred pipeline.
        if self._verify_encoded_source:
            self._rust_image.verify()

    # VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
    @property
    def size(self) -> Tuple[int, int]:
        return self._rust_image.size

    @property
    def width(self) -> int:
        return self._rust_image.width

    @property
    def height(self) -> int:
        return self._rust_image.height

    @property
    def has_transparency_data(self) -> bool:
        """Whether the image has transparency data."""
        return self._rust_image.has_transparency_data()

    # TODO(pillow-rs#3ptb): preserve codec-exposed rawmode and raw palette bytes
    # when encoded header metadata retains only normalized entries.
    # VERIFY: source=reviewed@2026-12-08; parity=pending; benchmark=pending
    @property
    def palette(self):
        """Image palette, if any."""
        if hasattr(self, "_palette_object"):
            return self._palette_object
        # Pillow stores the palette as an image attribute. Check the Rust
        # raster identity only when lazily deriving a missing wrapper object;
        # reading the public mode here would add another observable mode read
        # during Transform's source-palette branch.
        if self._rust_image.mode not in ("P", "PA"):
            return None
        if not self._rust_image.has_attached_palette():
            return None
        from .imagepalette import ImagePalette
        mode = self._rust_image.palette_mode() or "RGB"
        palette = ImagePalette(mode)
        # Pillow keeps palette metadata available without loading pixel data.
        # Image.getpalette() is the eager, source-loading accessor.
        palette.palette = self._rust_image.getpalette_with_input(mode) or []
        if self._rust_image._is_unloaded_encoded_source():
            # Pillow's file-backed palette wrappers are dirty before load.
            # Rust retains normalized entries; this lets Transform realize
            # those entries into its output core at the same load boundary.
            palette.dirty = 1
        self._palette_object = palette
        return palette

    # VERIFY: source=reviewed@2026-11-23; parity=pending; benchmark=pending
    @palette.setter
    def palette(self, value):
        self.__dict__["_palette_object"] = value

    # VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=pending
    @property
    def mode(self) -> str:
        return self._rust_image.mode

    # Public Image operations are the parity targets. Their wrapper paths may
    # use direct ImagingCore methods internally, but those methods have no
    # separate output/fault contract. Image.transform uses the prepared
    # mode/architecture route; direct self.transform remains an implementation
    # detail. Public Contrast/Color fallback outputs and route receipts remain
    # pending parity.
    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    @property
    def im(self):
        """Expose the native raster carrier used by Pillow's image methods."""
        return self._rust_image

    @property
    def format(self) -> Optional[str]:
        return self._rust_image.format

    @property
    def info(self) -> dict:
        if self._native_info_known_empty:
            return self._info
        native = self._rust_image.compatibility_info()
        previous = self._native_info
        if previous is not None:
            if self._native_info_rebaseline:
                self._native_info_omitted = self._native_info_omitted.union(
                    previous.keys() - native.keys()
                )
            # A lazy geometry child can temporarily omit loaded decoder
            # fields. Retain their native baseline until they reappear, so a
            # later load also preserves user edits and deleted-key tombstones.
            self._native_info_omitted = self._native_info_omitted.difference(native)
            native.update(
                (key, previous[key]) for key in self._native_info_omitted
            )
        if previous is None:
            for key, value in native.items():
                self._info.setdefault(key, value)
        elif self._native_info_rebaseline:
            # Geometry retains the source's public metadata, even when the
            # child is a lazy pipeline and native decoder fields temporarily
            # disappear (for example loaded WebP frame timing). Existing
            # native keys also include tombstones deleted by the caller.
            for key, value in native.items():
                if key not in previous:
                    self._info.setdefault(key, value)
        elif native != previous:
            # Core mutations can add/remove transparency or load decoder
            # fields. Unchanged native values must not overwrite user edits
            # or restore keys the user deleted from the public mapping.
            for key in previous.keys() - native.keys():
                self._info.pop(key, None)
            for key, value in native.items():
                if key not in previous or value != previous[key]:
                    self._info[key] = value
        if previous is None or native != previous:
            # Lists exposed in info remain mutable. The comparison snapshot
            # must not share those values with the public dictionary.
            self._native_info = deepcopy(native)
        self._native_info_rebaseline = False
        return self._info

    @info.setter
    def info(self, value: dict) -> None:
        self._info = value
        self._native_info_known_empty = False
        self._native_info = self._rust_image.compatibility_info()
        self._native_info_rebaseline = False
        self._native_info_omitted = frozenset()

    def __repr__(self) -> str:
        return self._rust_image.__repr__()

    def __eq__(self, other) -> bool:
        if not isinstance(other, Image):
            return False
        return (
            self.size == other.size
            and self.mode == other.mode
            and self.tobytes() == other.tobytes()
        )


_BASE_IMAGE_CONVERT_METHOD = Image.convert
_BASE_IMAGE_SAFE_BOX_METHOD = Image._get_safe_box
_BASE_IMAGE_REDUCE_METHOD = Image.reduce
_BASE_IMAGE_RESIZE_METHOD = Image.resize
_BASE_IMAGE_TRANSFORM_METHOD = Image.transform
_BASE_IMAGE_READONLY = Image.readonly
_BASE_IMAGE_NEW_METHOD = Image._new
_BASE_IMAGE_LOAD_METHOD = Image.load
_BASE_IMAGE_LOAD_WITH_EXECUTION_CONTEXT = Image._load_with_execution_context
_BASE_IMAGE_CURRENT_EXECUTION_CONTEXT = Image._current_execution_context
_BASE_IMAGE_CAPTURE_EXECUTION_CONTEXT = Image._capture_execution_context
_BASE_COMPOSITE_METHODS = (Image.load, Image.copy, Image.paste, Image._new)
# ImageEnhance uses these identities to bypass wrapper calls only for the base route.
_BASE_IMAGE_COLOR_METHODS = (
    ("getbands", Image.getbands),
    ("mode", Image.mode),
    ("convert", _BASE_IMAGE_CONVERT_METHOD),
    ("load", Image.load),
    ("_new", Image._new),
)


class PixelAccess:
    """Mutable pixel view matching Pillow's ``PixelAccess`` behavior."""

    __slots__ = ("_image", "_execution_context")

    def __init__(self, rust_image, execution_context=None):
        self._image = rust_image
        self._execution_context = execution_context

    # VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
    def __getitem__(self, xy):
        # PixelAccess uses the low-level core path, not public getpixel logic.
        return self._image.pixel_access_getpixel(xy, self._execution_context)

    # TODO(pillow-rs#3ptb): parity-check PixelAccess writes and faults at the
    # public load boundary, including selected/fallback route receipts.
    # VERIFY: source=reviewed@2026-11-25; parity=pending; benchmark=pending
    def __setitem__(self, xy, value):
        self._image.pixel_access_putpixel(xy, value, self._execution_context)
        self._image.load(self._execution_context)

    # VERIFY: source=reviewed@2026-12-03; parity=pending; benchmark=pending
    def __delitem__(self, xy):
        self._image.pixel_access_delete(xy)

    def __str__(self):
        return f'<PixelAccess object at 0x{id(self):x}>'

    def __repr__(self):
        return str(self)
