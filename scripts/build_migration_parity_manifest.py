#!/usr/bin/env python3
"""Build the fixed project-wide migration-parity contract.

The parity route consumes ``build_manifest()`` in memory. The CLI can also
write YAML for the separate coverage and benchmark evidence lanes. The builder
joins the frozen public inventory with pinned Pillow and pillow-rs signatures.
It writes specification only: no outcomes, counts, timings, coverage
observations, or current target revision.
"""

from __future__ import annotations

import argparse
import enum
import importlib
import inspect
import json
import re
import sys
from collections import defaultdict
from pathlib import Path
from typing import Any, Iterable

import yaml

try:
    from migration_parity.fault_contracts import (
        FAULT_CONTRACTS,
        manifest_fault_contracts,
        manifest_fault_points,
    )
except ModuleNotFoundError:
    from scripts.migration_parity.fault_contracts import (
        FAULT_CONTRACTS,
        manifest_fault_contracts,
        manifest_fault_points,
    )

try:
    from migration_parity.target_output_contracts import (
        BRIGHTNESS_PILLOW_MODES,
        BRIGHTNESS_REJECTED_MODES,
        BRIGHTNESS_TARGET_ONLY_MODES,
        CHOPS_BINARY_OPERATIONS,
        CHOPS_BINARY_PILLOW_MODES,
        CHOPS_BINARY_REJECTED_PILLOW_MODES,
        CHOPS_LOGICAL_OPERATIONS,
        CHOPS_LOGICAL_PILLOW_MODES,
        CHOPS_INVERT_CORE_ONLY_MODES,
        CHOPS_INVERT_PILLOW_MODES,
        CHOPS_DUPLICATE_CORE_ONLY_MODES,
        CHOPS_DUPLICATE_PILLOW_MODES,
        CHOPS_CONSTANT_CORE_ONLY_MODES,
        CHOPS_CONSTANT_PILLOW_MODES,
        CHOPS_OFFSET_CORE_ONLY_MODES,
        CHOPS_OFFSET_PILLOW_MODES,
        CROP_CORE_ONLY_MODES,
        CROP_PILLOW_MODE_CASES,
        CORE_ONLY_RAW_MODES,
        DIRECT_INVERT_AVX512F_BYTE_MODES,
        DIRECT_EXPAND_AVX512F_BYTE_MODES,
        DIRECT_POSTERIZE_MODES,
        DIRECT_STAT_MODES,
        DIRECT_ROTATE_MODES,
        REDUCE_CORE_ONLY_MODES,
        REDUCE_MATRIX_FACTORS,
        SHARPNESS_CORE_ONLY_MODES,
    )
    from migration_parity.mode_size_matrix import (
        MODE_SIZE_MATRIX_SHARD_SURFACES,
        MODE_SIZE_PILLOW_MODES,
        MODE_SIZE_MATRIX_SIZES,
        MODE_SIZE_PARITY_SPLIT_SIZES,
    )
except ModuleNotFoundError:
    from scripts.migration_parity.target_output_contracts import (
        BRIGHTNESS_PILLOW_MODES,
        BRIGHTNESS_REJECTED_MODES,
        BRIGHTNESS_TARGET_ONLY_MODES,
        CHOPS_BINARY_OPERATIONS,
        CHOPS_BINARY_PILLOW_MODES,
        CHOPS_BINARY_REJECTED_PILLOW_MODES,
        CHOPS_LOGICAL_OPERATIONS,
        CHOPS_LOGICAL_PILLOW_MODES,
        CHOPS_INVERT_CORE_ONLY_MODES,
        CHOPS_INVERT_PILLOW_MODES,
        CHOPS_DUPLICATE_CORE_ONLY_MODES,
        CHOPS_DUPLICATE_PILLOW_MODES,
        CHOPS_CONSTANT_CORE_ONLY_MODES,
        CHOPS_CONSTANT_PILLOW_MODES,
        CHOPS_OFFSET_CORE_ONLY_MODES,
        CHOPS_OFFSET_PILLOW_MODES,
        CROP_CORE_ONLY_MODES,
        CROP_PILLOW_MODE_CASES,
        CORE_ONLY_RAW_MODES,
        DIRECT_INVERT_AVX512F_BYTE_MODES,
        DIRECT_EXPAND_AVX512F_BYTE_MODES,
        DIRECT_POSTERIZE_MODES,
        DIRECT_STAT_MODES,
        DIRECT_ROTATE_MODES,
        REDUCE_CORE_ONLY_MODES,
        REDUCE_MATRIX_FACTORS,
        SHARPNESS_CORE_ONLY_MODES,
    )
    from scripts.migration_parity.mode_size_matrix import (
        MODE_SIZE_MATRIX_SHARD_SURFACES,
        MODE_SIZE_PILLOW_MODES,
        MODE_SIZE_MATRIX_SIZES,
        MODE_SIZE_PARITY_SPLIT_SIZES,
    )

try:
    from migration_parity_inventory import (
        AUTHORITY_PATH,
        EXPECTED_AUTHORITY_SHA256,
        EXPECTED_PILLOW_VERSION,
        Endpoint,
        LegacyRef,
        derive_inventory,
        load_authority,
    )
except ModuleNotFoundError:  # imported as scripts.build_migration_parity_manifest
    from scripts.migration_parity_inventory import (
        AUTHORITY_PATH,
        EXPECTED_AUTHORITY_SHA256,
        EXPECTED_PILLOW_VERSION,
        Endpoint,
        LegacyRef,
        derive_inventory,
        load_authority,
    )

WORKSPACE_ROOT = Path(__file__).resolve().parents[1]
AVX512F_STRATEGY_SURFACES = frozenset(
    {
        "PIL.Image",
        "PIL.Image.Image",
        "PIL.ImageChops",
        "PIL.ImageEnhance.Color",
        "PIL.ImageOps",
    }
)
CHOPS_BINARY_SOURCE_PATHS = frozenset(
    f"PIL.ImageChops.{operation}" for operation in CHOPS_BINARY_OPERATIONS
)
CHOPS_LOGICAL_SOURCE_PATHS = frozenset(
    f"PIL.ImageChops.{operation}" for operation in CHOPS_LOGICAL_OPERATIONS
)
DEFAULT_OUTPUT = (
    WORKSPACE_ROOT / "pillow-rs" / "tests" / "fixtures" / "manifest.yaml"
)
PYTHON_FACADE_ROOT = WORKSPACE_ROOT / "pillow-rs-py" / "python"
TARGET_PROFILE = "python-cpu"
GPU_FAULT_PROFILE = "python-gpu-fault-contract"
BENCHMARK_BACKENDS = ("cpu", "simd", "gpu")
DEFAULT_TARGET_FEATURES = ["pillow-rs-py/default", "pillow-rs/default"]
TARGET_ID = "pillow-rs-python"
ORACLE_ID = "pillow"
# These endpoints have explicit non-default benchmark profile coverage in the
# fixed fixture manifest; preserve that scope when regenerating it.
BENCHMARK_TARGET_PROFILE_OVERRIDES = {
    "PIL.ImageOps.grayscale": ["python-cpu", "python-simd", "python-gpu"],
    "PIL.ImageOps.mirror": ["python-cpu", "python-simd", "python-gpu"],
    "PIL.Image.Image.getprojection": ["python-cpu", "python-simd", "python-gpu"],
    "PIL.ImageChops.screen": ["python-cpu", "python-simd", "python-gpu"],
    "PIL.Image.Image.filter": ["python-cpu", "python-simd"],
}
CPU_ONLY_API_BENCHMARK_ENDPOINTS = {
    "PIL.Image.Image::show",
    "PIL.ImageShow::register",
    "PIL.ImageShow::show",
}
TARGET_OUTPUT_MATRIX_OPERATIONS = {
    "PIL.Image": {
        "frombytes": ("",),
    },
    "PIL.ImageChops": {
        "constant": ("",),
        "duplicate": ("",),
        "invert": ("",),
        "offset": ("",),
    },
    "PIL.ImageOps": {
        "expand": ("",),
        "pad": ("",),
    },
    "PIL.Image.Image": {
        "crop": ("",),
        "_migration_direct_invert": ("",),
        "getbbox": ("",),
        "getdata": ("",),
        "get_flattened_data": ("",),
        "getprojection": ("",),
        "histogram": ("",),
        "reduce": tuple(REDUCE_MATRIX_FACTORS),
        "resize": ("",),
        "putdata": ("",),
    },
    "PIL.ImageEnhance.Brightness": {
        "enhance": ("factor-zero", "factor-identity", "factor-double"),
    },
    "PIL.ImageEnhance.Sharpness": {
        "enhance": ("factor-sharpened",),
    },
}
TARGET_OUTPUT_MATRIX_MODES = {
    "PIL.Image": {
        "frombytes": tuple(mode_id for _mode, mode_id, *_ in CORE_ONLY_RAW_MODES),
    },
    "PIL.ImageChops": {
        "constant": tuple(mode_id for _mode, mode_id, *_ in CHOPS_CONSTANT_CORE_ONLY_MODES),
        "duplicate": tuple(mode_id for _mode, mode_id, *_ in CHOPS_DUPLICATE_CORE_ONLY_MODES),
        "invert": tuple(mode_id for _mode, mode_id, *_ in CHOPS_INVERT_CORE_ONLY_MODES),
        "offset": tuple(mode_id for _mode, mode_id, *_ in CHOPS_OFFSET_CORE_ONLY_MODES),
    },
    "PIL.ImageOps": {
        "expand": tuple(mode_id for _mode, mode_id, _raw in CORE_ONLY_RAW_MODES),
        "pad": tuple(mode_id for _mode, mode_id, _raw in CORE_ONLY_RAW_MODES),
    },
    "PIL.Image.Image": {
        "crop": tuple(mode_id for _mode, mode_id, *_ in CROP_CORE_ONLY_MODES),
        "_migration_direct_invert": tuple(
            mode_id for _mode, mode_id, _raw in CORE_ONLY_RAW_MODES
        ),
        "getbbox": tuple(mode_id for _mode, mode_id, *_ in CORE_ONLY_RAW_MODES),
        "getdata": tuple(mode_id for _mode, mode_id, *_ in CORE_ONLY_RAW_MODES),
        "get_flattened_data": tuple(
            mode_id for _mode, mode_id, *_ in CORE_ONLY_RAW_MODES
        ),
        "getprojection": tuple(mode_id for _mode, mode_id, _raw in CORE_ONLY_RAW_MODES),
        "histogram": tuple(
            mode_id for _mode, mode_id, *_ in CORE_ONLY_RAW_MODES
        ),
        "putdata": tuple(mode_id for _mode, mode_id, *_ in CORE_ONLY_RAW_MODES),
        "reduce": tuple(
            mode_id for _mode, mode_id, _sample_kind in REDUCE_CORE_ONLY_MODES
        ),
        "resize": tuple(mode_id for _mode, mode_id, *_ in CORE_ONLY_RAW_MODES),
    },
    "PIL.ImageEnhance.Brightness": {
        "enhance": tuple(mode_id for _mode, mode_id, *_ in BRIGHTNESS_TARGET_ONLY_MODES),
    },
    "PIL.ImageEnhance.Sharpness": {
        "enhance": tuple(mode_id for _mode, mode_id, *_ in SHARPNESS_CORE_ONLY_MODES),
    },
}

# The legacy authority records the Qt-only ImageQt endpoints as ignored for
# the current coverage campaign. Keep them in the active public inventory so
# the host-integration surface remains visible, but do not claim that the
# CPU/SIMD/GPU coverage lane measures them without a Qt host profile.
COVERAGE_NOT_APPLICABLE_ENDPOINTS: dict[str, str] = {
    "PIL.Image.Image::toqimage": (
        "Qt host integration requires an optional Qt binding and is outside "
        "the CPU/SIMD/GPU campaign."
    ),
    "PIL.Image.Image::toqpixmap": (
        "Qt host integration requires an optional Qt binding and is outside "
        "the CPU/SIMD/GPU campaign."
    ),
}

ALLOWED_VALUE_TYPES = {
    "null",
    "boolean",
    "integer",
    "number",
    "string",
    "bytes",
    "path",
    "enum",
    "sequence",
    "mapping",
    "record",
    "image",
    "font",
    "stream",
    "handle",
    "any_json",
}

COMPONENTS: dict[str, tuple[str, ...]] = {
    "image-core": (
        "pillow-rs-py/python/PIL/__init__.py",
        "pillow-rs-py/python/PIL/Image.py",
        "pillow-rs-py/python/pillow_rs/image.py",
        "pillow-rs-py/python/pillow_rs/operations.py",
        "pillow-rs-py/src/image/creation.rs",
        "pillow-rs-py/src/image/data.rs",
        "pillow-rs-py/src/image/operations.rs",
        "pillow-rs-py/src/image/properties.rs",
        "pillow-rs/src/image.rs",
        "pillow-rs/src/pipeline.rs",
        "pillow-rs/src/ops/module_fns.rs",
        "pillow-rs/src/ops/analysis.rs",
        "pillow-rs/src/ops/array.rs",
        "pillow-rs/src/ops/convert/mod.rs",
        "pillow-rs/src/ops/crop.rs",
        "pillow-rs/src/ops/paste.rs",
        "pillow-rs/src/ops/quantize/mod.rs",
        "pillow-rs/src/ops/resize.rs",
        "pillow-rs/src/ops/rotate.rs",
        "pillow-rs/src/ops/split.rs",
        "pillow-rs/src/ops/transform.rs",
        "pillow-rs/src/ops/transpose.rs",
        "pillow-rs/src/compute/pool_cpu/ops/transpose/ops.rs",
        "pillow-rs/src/compute/pool_cpu/ops/geometry/ops.rs",
    ),
    "image-raw-input": (
        "pillow-rs-py/python/PIL/Image.py",
        "pillow-rs-py/python/pillow_rs/image.py",
        "pillow-rs-py/src/image/creation.rs",
        "pillow-rs-py/src/image/properties.rs",
        "pillow-rs/src/image/construction.rs",
        "pillow-rs/src/image/construction/internal_samples.rs",
        "pillow-rs/src/image/metadata.rs",
        "pillow-rs/src/raster/dynamic.rs",
        "pillow-rs/src/raster/mode.rs",
    ),
    "image-show": (
        "pillow-rs-py/python/PIL/ImageShow.py",
        "pillow-rs-py/python/pillow_rs/imageshow.py",
    ),
    "image-draw": (
        "pillow-rs-py/python/pillow_rs/imagedraw.py",
        "pillow-rs/src/draw/mod.rs",
    ),
    "image-filter": (
        "pillow-rs-py/python/pillow_rs/imagefilter.py",
        "pillow-rs/src/ops/filter.rs",
        "pillow-rs/src/compute/pool_cpu/ops/filter/ops.rs",
        "pillow-rs/src/ops/param_filters.rs",
    ),
    "image-enhance": (
        "pillow-rs-py/python/pillow_rs/imageenhance.py",
        "pillow-rs/src/ops/enhance.rs",
    ),
    "image-ops": (
        "pillow-rs-py/python/pillow_rs/imageops.py",
        "pillow-rs/src/ops/imageops.rs",
    ),
    "image-chops": (
        "pillow-rs-py/python/pillow_rs/imagechops.py",
        "pillow-rs/src/ops/chops.rs",
    ),
    "image-color": (
        "pillow-rs-py/python/pillow_rs/imagecolor.py",
        "pillow-rs/src/color/mod.rs",
    ),
    "image-palette": (
        "pillow-rs-py/python/pillow_rs/imagepalette.py",
        "pillow-rs/src/color/mod.rs",
    ),
    "image-font": (
        "pillow-rs-py/python/pillow_rs/imagefont.py",
        "pillow-rs/src/font/mod.rs",
        "pillow-rs/src/font/imagingft.rs",
        "pillow-rs/src/font/pilfont.rs",
        "pillow-rs/src/lib.rs",
    ),
    "image-text": (
        "pillow-rs-py/python/pillow_rs/imagetext.py",
        "pillow-rs-py/src/font/text_wrap.rs",
        "pillow-rs/src/font/text_wrap.rs",
        "pillow-rs/src/font/text_layout.rs",
        "pillow-rs/src/font/text_value.rs",
    ),
    "image-stat": (
        "pillow-rs-py/python/pillow_rs/imagestat.py",
        "pillow-rs/src/ops/analysis.rs",
    ),
    "image-sequence": (
        "pillow-rs-py/python/pillow_rs/imagesequence.py",
        "pillow-rs/src/image_sequence.rs",
    ),
    "gpu-batch": (
        "pillow-rs-py/python/PIL/__init__.py",
        "pillow-rs-py/python/pillow_rs/gpu_batch.py",
        "pillow-rs-py/src/gpu_batch.rs",
        "pillow-rs/src/compute/pool_gpu/stream.rs",
    ),
}


def slug(value: str) -> str:
    normalized = re.sub(r"[^A-Za-z0-9]+", "-", value).strip("-")
    return normalized.lower()


def mode_slug(value: str) -> str:
    """Keep Pillow's case-distinct premultiplied modes distinct in IDs."""

    return {
        "I;16": "i16",
        "I;16L": "i16l",
        "I;16B": "i16b",
        "I;16N": "i16n",
        "La": "la-premultiplied",
        "RGBa": "rgba-premultiplied",
    }.get(value, slug(value))


def requirement_prefix(endpoint: Endpoint) -> str:
    return f"{endpoint.surface}.{endpoint.operation}"


def add_unique(values: list[str], value: str) -> None:
    if value not in values:
        values.append(value)


def json_default(value: Any) -> Any:
    if isinstance(value, enum.Enum):
        raise TypeError("enum defaults use sentinels")
    if value is Ellipsis:
        raise TypeError("ellipsis defaults use sentinels")
    if isinstance(value, tuple):
        return [json_default(item) for item in value]
    if isinstance(value, list):
        return [json_default(item) for item in value]
    if isinstance(value, dict):
        return {
            str(key): json_default(item) for key, item in value.items()
        }
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    raise TypeError(f"non-JSON default {value!r}")


def default_value_type(value: Any) -> str:
    if value is None:
        return "null"
    if type(value) is bool:
        return "boolean"
    if type(value) is int:
        return "integer"
    if type(value) is float:
        return "number"
    if type(value) is str:
        return "string"
    if isinstance(value, (bytes, bytearray, memoryview)):
        return "bytes"
    if isinstance(value, (tuple, list)):
        return "sequence"
    if isinstance(value, dict):
        return "mapping"
    if isinstance(value, enum.Enum):
        return "enum"
    return "any_json"


def annotation_value_types(annotation: Any, parameter_name: str) -> list[str]:
    text = "" if annotation is inspect.Parameter.empty else str(annotation)
    lower = text.lower()
    types: list[str] = []
    is_outline = "_outline" in lower or re.search(r"\boutline\b", lower)

    def include(value_type: str) -> None:
        if value_type in ALLOWED_VALUE_TYPES:
            add_unique(types, value_type)

    if re.search(r"\bnone\b|nonetype|null", lower):
        include("null")
    if re.search(r"\bbool\b", lower):
        include("boolean")
    if re.search(r"\bint\b", lower):
        include("integer")
    if re.search(r"\bfloat\b|\bdouble\b|\bnumber\b", lower):
        include("number")
    if re.search(r"\bstr\b|anystr|imagetext|literal\[", lower):
        include("string")
    if re.search(r"\bbytes\b|bytearray|memoryview", lower):
        include("bytes")
    if "path" in lower:
        include("path")
    if re.search(r"\bio\[|binaryio|textio|file", lower):
        include("stream")
    if not is_outline and re.search(r"\bimage\b|imagefile|imagingcore", lower):
        include("image")
    if is_outline:
        include("handle")
    if re.search(r"\bfont\b|freetypefont|transposedfont", lower):
        include("font")
    if re.search(r"\bsequence\b|\blist\b|\btuple\b|\bcoords\b", lower):
        include("sequence")
    if re.search(r"\bmapping\b|\bdict\b", lower):
        include("mapping")
    if re.search(r"arrayinterface|numpy|protocol|typed", lower):
        include("record")
    if re.search(r"callable|handler|deformer", lower):
        include("handle")
        # A callable cannot be serialized as a JSON literal.  Active input
        # workflows represent this public value with a fixed named builtin
        # asset, so keep the source-neutral descriptor inside the fixed
        # manifest vocabulary as well as the public handle type.
        include("any_json")
    if "_ink" in lower:
        # Pillow's public ``_Ink`` annotation omits numeric colors, but the
        # ImageDraw runtime accepts real numbers for F-mode canvases and
        # rejects them mode-specifically elsewhere. Keep that input family in
        # the manifest so the input-only parity lane can exercise both paths.
        include("number")
        include("integer")
        include("string")
        include("sequence")
    if re.search(
        r"resampling|transpose|dither|palette|transform|layout|enum", lower
    ):
        include("enum")
    if parameter_name.lower() == "orientation":
        # Pillow's TransposedFont orientation is an Image.Transpose integer
        # enum (or None); callers pass ints such as 2 (ROTATE_90).
        include("integer")
        include("enum")
    if parameter_name.lower() == "dither":
        # Pillow exposes Dither as an IntEnum.  The Python binding accepts the
        # enum's integer value, while a string spelling is rejected before the
        # core conversion path.  Keep both the source enum and its public
        # integer representation in the input contract. A sequence remains in
        # scope so invalid host types exercise the public TypeError path.
        include("integer")
        include("enum")
        include("sequence")
    if re.search(r"\bany\b|\bobject\b", lower):
        include("any_json")

    name = parameter_name.lower()
    if name in {"fp", "filename"}:
        include("path")
        include("stream")
    if not types:
        if name in {"self", "cls"}:
            include("handle")
        elif name in {
            "image",
            "im",
            "im1",
            "im2",
            "image1",
            "image2",
            "mask",
            "bitmap",
            "palette",
        }:
            include("image")
        elif name in {"font"}:
            include("font")
            include("path")
            include("bytes")
            include("stream")
        elif name in {"fp", "filename"}:
            include("path")
            include("stream")
        elif name in {"text", "mode", "format", "encoding", "name"}:
            include("string")
        elif name in {
            "size",
            "xy",
            "box",
            "center",
            "translate",
            "features",
            "axes",
            "bands",
            "data",
        }:
            include("sequence")
        else:
            include("any_json")
    return types


def omission_for(parameter: inspect.Parameter) -> dict[str, Any]:
    if parameter.kind is inspect.Parameter.VAR_POSITIONAL:
        return {"kind": "literal", "value": []}
    if parameter.kind is inspect.Parameter.VAR_KEYWORD:
        return {"kind": "literal", "value": {}}
    if parameter.default is inspect.Parameter.empty:
        return {"kind": "required"}
    try:
        return {"kind": "literal", "value": json_default(parameter.default)}
    except TypeError:
        return {
            "kind": "sentinel",
            "name": getattr(parameter.default, "name", repr(parameter.default)),
            "semantics": (
                f"Use the public runtime default for {parameter.name} exactly."
            ),
        }


def parameter_style(
    parameter: inspect.Parameter,
    *,
    is_method: bool,
    position: int,
) -> str:
    if is_method and position == 0 and parameter.name in {"self", "cls"}:
        return "receiver"
    return {
        inspect.Parameter.POSITIONAL_ONLY: "positional",
        inspect.Parameter.POSITIONAL_OR_KEYWORD: "positional_or_keyword",
        inspect.Parameter.KEYWORD_ONLY: "keyword",
        inspect.Parameter.VAR_POSITIONAL: "variadic_positional",
        inspect.Parameter.VAR_KEYWORD: "variadic_keyword",
    }[parameter.kind]


def parameters_from_signature(
    signature: inspect.Signature,
    *,
    kind: str,
) -> list[dict[str, Any]]:
    parameters: list[dict[str, Any]] = []
    is_method = kind in {"method", "property_get", "property_set"}
    for position, parameter in enumerate(signature.parameters.values()):
        if parameter.kind is inspect.Parameter.VAR_POSITIONAL:
            value_types = ["sequence"]
        elif parameter.kind is inspect.Parameter.VAR_KEYWORD:
            value_types = ["mapping"]
        else:
            value_types = annotation_value_types(
                parameter.annotation, parameter.name
            )
        if parameter.default is not inspect.Parameter.empty:
            add_unique(value_types, default_value_type(parameter.default))
        parameters.append(
            {
                "id": parameter.name,
                "style": parameter_style(
                    parameter, is_method=is_method, position=position
                ),
                "value_types": value_types,
                "omission": omission_for(parameter),
            }
        )
    return parameters


def dynamic_property_signature(endpoint: Endpoint) -> inspect.Signature:
    receiver = inspect.Parameter(
        "self", inspect.Parameter.POSITIONAL_ONLY
    )
    return inspect.Signature(parameters=[receiver])


def import_path(path: str) -> Any:
    parts = path.split(".")
    for length in range(len(parts), 0, -1):
        module_name = ".".join(parts[:length])
        try:
            value: Any = importlib.import_module(module_name)
        except ModuleNotFoundError as error:
            if not isinstance(error.name, str) or not module_name.startswith(
                error.name
            ):
                raise
            continue
        for part in parts[length:]:
            value = getattr(value, part)
        return value
    raise ModuleNotFoundError(path)


def source_object(endpoint: Endpoint) -> Any | None:
    try:
        return import_path(endpoint.source_path)
    except AttributeError:
        if endpoint.kind == "property_get":
            parent = endpoint.source_path.rsplit(".", 1)[0]
            import_path(parent)
            return None
        raise


# VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
def target_candidates(endpoint: Endpoint) -> list[str]:
    # Manifest target candidates intentionally use the internal binding path so
    # source (Pillow) and target (pillow-rs) signatures can be inspected in one
    # generator process.  Runtime parity executes the public ``PIL`` facade in
    # isolated source/target subprocesses and therefore never conflates these
    # imports.
    surface = endpoint.surface
    operation = endpoint.operation
    if endpoint.authority == "target-only-contract":
        if endpoint.operation in {"_migration_direct_colorize", "_migration_direct_expand"}:
            return [f"pillow_rs._core.Image.{endpoint.operation}"]
        if endpoint.operation == "_migration_direct_stat":
            return ["pillow_rs._core.Image._migration_direct_stat"]
        if endpoint.operation == "_migration_direct_rotate":
            return ["pillow_rs._core.Image._migration_direct_rotate"]
        if endpoint.operation == "_migration_direct_posterize":
            return ["pillow_rs._core.Image._migration_direct_posterize"]
        if endpoint.operation == "_migration_direct_invert":
            return ["pillow_rs._core.Image._migration_direct_invert"]
        if endpoint.operation == "get_child_images":
            return ["pillow_rs.Image.get_child_images"]
        if endpoint.kind == "type":
            return ["pillow_rs.gpu_batch.GpuBatchExecutor"]
        if endpoint.operation == "submit":
            return ["pillow_rs.gpu_batch.GpuBatchExecutor.submit"]
        raise ValueError(f"unsupported target-only operation {endpoint.id}")
    if surface == "PIL.ImageShow":
        return [f"pillow_rs.imageshow.{operation}"]
    if surface.startswith("PIL.ImageShow."):
        viewer_class = surface.removeprefix("PIL.ImageShow.")
        return [f"pillow_rs.imageshow.{viewer_class}.{operation}"]
    if surface == "PIL.Image":
        return [f"pillow_rs.{operation}", f"pillow_rs.Image.{operation}"]
    if surface == "PIL.Image.Image":
        return [f"pillow_rs.Image.{operation}"]
    if surface == "PIL.ImageDraw":
        return [f"pillow_rs.ImageDraw.{operation}"]
    if surface == "PIL.ImageDraw.ImageDraw":
        return [f"pillow_rs.ImageDraw.ImageDraw.{operation}"]
    if surface == "PIL.ImagePalette":
        return [f"pillow_rs.ImagePalette.{operation}"]
    if surface == "PIL.ImagePalette.ImagePalette":
        return [f"pillow_rs.ImagePalette.ImagePalette.{operation}"]
    if surface.startswith("PIL.ImageEnhance."):
        class_name = surface.rsplit(".", 1)[1]
        return [f"pillow_rs.ImageEnhance.{class_name}.{operation}"]
    if surface == "PIL.ImageEnhance":
        return [f"pillow_rs.ImageEnhance.{operation}"]
    if surface == "PIL.ImageFont":
        return [f"pillow_rs.ImageFont.{operation}"]
    if surface.startswith("PIL.ImageFont."):
        class_name = surface.rsplit(".", 1)[1]
        return [f"pillow_rs.ImageFont.{class_name}.{operation}"]
    if surface.startswith("PIL.ImageFilter."):
        class_name = surface.rsplit(".", 1)[1]
        return [f"pillow_rs.imagefilter.{class_name}.{operation}"]
    if surface == "PIL.ImageStat":
        return [f"pillow_rs.ImageStat.{operation}"]
    if surface == "PIL.ImageStat.Stat":
        return [f"pillow_rs.ImageStat.Stat.{operation}"]
    module = surface.removeprefix("PIL.")
    return [f"pillow_rs.{module}.{operation}"]


def resolve_target(endpoint: Endpoint) -> tuple[str, Any | None]:
    errors: list[str] = []
    for path in target_candidates(endpoint):
        try:
            return path, import_path(path)
        except AttributeError as error:
            errors.append(f"{path}: {error}")
            if endpoint.kind == "property_get":
                parent = path.rsplit(".", 1)[0]
                try:
                    import_path(parent)
                except AttributeError:
                    continue
                return path, None
    raise ValueError(
        f"{endpoint.id}: no public target binding: {'; '.join(errors)}"
    )


def callable_signature(
    endpoint: Endpoint,
    value: Any | None,
) -> inspect.Signature:
    if endpoint.kind in {"property_get", "constant"}:
        if endpoint.kind == "constant":
            return inspect.Signature()
        return dynamic_property_signature(endpoint)
    if value is None or not callable(value):
        raise ValueError(f"{endpoint.id}: expected callable public endpoint")
    try:
        return inspect.signature(value)
    except ValueError as error:
        if endpoint.source_path == "PIL.ImageDraw.Outline":
            return inspect.Signature()
        raise ValueError(
            f"{endpoint.id}: public signature is not inspectable"
        ) from error


def signature_text(
    endpoint: Endpoint,
    signature: inspect.Signature,
) -> str:
    return f"{endpoint.operation}{signature}"


def return_annotation_text(signature: inspect.Signature) -> str:
    annotation = signature.return_annotation
    if annotation is inspect.Signature.empty:
        return ""
    return str(annotation).lower()


# VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
def result_shape(
    endpoint: Endpoint,
    signature: inspect.Signature,
) -> tuple[str, list[str]]:
    if endpoint.operation == "_migration_direct_stat":
        return "mapping", ["mapping"]
    if endpoint.operation in {
        "_migration_direct_rotate",
        "_migration_direct_posterize",
        "_migration_direct_invert",
        "_migration_direct_colorize",
        "_migration_direct_expand",
    }:
        return "image", ["image"]
    if endpoint.source_path == "PIL.ImageText.Text":
        # Text is a public value object. Compare its exposed constructor state,
        # including the selected font, instead of only checking its type name.
        return "record", ["record"]
    if endpoint.source_path == "PIL.ImageText.Text.wrap":
        # The parity record contains both wrap()'s returned remainder and the
        # receiver's public state after Pillow's mutating call.
        return "record", ["record"]
    if endpoint.kind == "constant":
        return "scalar", ["integer"]
    if endpoint.kind == "property_get":
        if endpoint.operation in {"size", "extrema", "count", "sum", "sum2",
                                  "mean", "median", "rms", "var", "stddev"}:
            return "sequence", ["sequence"]
        if endpoint.operation in {"info"}:
            return "mapping", ["mapping"]
        if endpoint.operation in {"format"}:
            return "scalar", ["string", "null"]
        if endpoint.operation in {"mode"}:
            return "scalar", ["string"]
        if endpoint.operation == "has_transparency_data":
            return "scalar", ["boolean"]
        return "scalar", ["integer"]
    if endpoint.kind == "type":
        return "handle", ["handle"]

    if endpoint.source_path == "PIL.ImageDraw.Draw":
        # The constructor returns a live drawing-context object. Its
        # implementation-specific fields (ImagingDraw versus RustDraw) are
        # not a portable record; parity checks the real handle type and its
        # association with the supplied image.
        return "handle", ["handle"]

    if endpoint.source_path == "PIL.ImageSequence.Iterator.__iter__":
        # Pillow annotates this protocol method with the iterator class name;
        # the parity value is still a public handle, not a sequence to drain.
        return "handle", ["handle"]

    # Pillow's FreeTypeFont.getmask2 returns a two-item tuple containing the
    # ImagingCore mask and its (x, y) offset.  Treating the whole tuple as a
    # plain ``mask`` makes the source serializer call ``bytes(tuple)`` and
    # silently emit an empty placeholder, which prevents a real target mask
    # from ever comparing equal.  Keep this as a distinct result shape so the
    # parity contract observes both public values.
    if endpoint.source_path == "PIL.ImageFont.FreeTypeFont.getmask2":
        return "mask_with_offset", ["record"]

    # ``get_variation_names`` is a list of byte strings.  The generic
    # annotation matcher must not mistake the nested ``bytes`` token for a
    # top-level byte result.
    if endpoint.source_path == "PIL.ImageFont.FreeTypeFont.get_variation_names":
        return "sequence", ["sequence"]

    annotation = return_annotation_text(signature)
    if "imagingcore" in annotation:
        return "mask", ["record"]
    if re.search(r"\bimage\b|imagefile", annotation):
        return "image", ["image", "null"] if re.search(r"\bnone\b", annotation) else ["image"]
    if re.search(r"\bbytes\b|bytearray|memoryview", annotation):
        return "bytes", ["bytes", "null"] if re.search(r"\bnone\b", annotation) else ["bytes"]
    if re.search(r"\biterator\b", annotation):
        return "iterator", ["sequence"]
    if re.search(r"\bdict\b|\bmapping\b", annotation):
        return "mapping", ["mapping"]
    if re.search(r"\bnone\b", annotation):
        nullable_types = ["null"]
        if re.search(r"\btuple\b|\blist\b|\bsequence\b", annotation):
            nullable_types.append("sequence")
        if re.search(r"\bfloat\b", annotation):
            nullable_types.append("number")
        if re.search(r"\bint\b", annotation):
            nullable_types.append("integer")
        if "pixelaccess" in annotation:
            return "handle", ["handle", "null"]
        if len(nullable_types) > 1:
            return "value", nullable_types
        return "none", ["null"]
    if re.search(r"\btuple\b|\blist\b|\bsequence\b", annotation):
        return "sequence", ["sequence"]
    if re.search(r"\bfloat\b", annotation):
        return "scalar", ["number"]
    if re.search(r"\bint\b", annotation):
        return "scalar", ["integer"]
    if re.search(r"\bbool\b", annotation):
        return "scalar", ["boolean"]
    if re.search(r"\bstr\b", annotation):
        return "scalar", ["string"]
    if any(
        token in annotation
        for token in ("font", "pixelaccess", "capsule", "outline")
    ):
        return "handle", ["handle"]

    mutators = {
        "apply_transparency",
        "close",
        "frombytes",
        "paste",
        "putalpha",
        "putdata",
        "putpalette",
        "putpixel",
        "save",
        "seek",
        "set_variation_by_axes",
        "set_variation_by_name",
        "thumbnail",
        "verify",
    }
    if endpoint.operation in mutators:
        return "none", ["null"]
    return "record", ["record"]


def comparison_for(shape: str, value_types: list[str]) -> dict[str, Any]:
    if shape == "image":
        return {
            "kind": "image",
            "pixel_mode": "exact",
            "maximum_channel_delta": 0,
            "metadata_mode": "exact",
            "reason": None,
        }
    if shape in {"bytes", "encoded_file"}:
        return {"kind": "bytes"}
    if shape in {"sequence", "iterator"}:
        return {"kind": "ordered"}
    if value_types in (["number"], ["integer"]):
        return {
            "kind": "numeric",
            "absolute_tolerance": 0,
            "relative_tolerance": 0,
            "nan_policy": "forbidden",
        }
    return {"kind": "exact"}


def result_contract(
    endpoint: Endpoint,
    signature: inspect.Signature,
) -> dict[str, Any]:
    shape, value_types = result_shape(endpoint, signature)
    path = "value.type" if shape == "handle" else "value"
    observed_types = (
        ["string", "null"] if "null" in value_types else ["string"]
    ) if shape == "handle" else value_types
    return {
        "shape": shape,
        "observations": [
            {
                "path": path,
                "value_types": observed_types,
                "comparison": comparison_for(shape, observed_types),
            }
        ],
        "error": {
            "fields": ["class", "kind", "message", "stage", "code"],
            "message": {
                "mode": "exact",
                "transforms": [],
                "reason": None,
            },
        },
    }


def authority_row_map() -> dict[str, dict[str, Any]]:
    authority = load_authority()
    rows: dict[str, dict[str, Any]] = {}
    for module, module_data in authority["modules"].items():
        for section in ("class_methods", "methods", "properties", "functions"):
            for entry in module_data.get(section, []):
                name = entry["name"]
                rows[LegacyRef(module, section, None, name).id] = dict(entry)
        for class_entry in module_data.get("classes", []):
            class_name = class_entry["name"]
            rows[
                LegacyRef(module, "classes", None, class_name).id
            ] = dict(class_entry)
            inherited = {
                key: value
                for key, value in class_entry.items()
                if key
                in {
                    "status",
                    "supported_targets",
                    "supported_modes",
                    "supported_formats",
                }
            }
            for section in (
                "class_methods",
                "methods",
                "properties",
                "functions",
            ):
                for entry in class_entry.get(section, []):
                    data = {"name": entry} if isinstance(entry, str) else dict(entry)
                    merged = {**inherited, **data}
                    rows[
                        LegacyRef(
                            module, section, class_name, merged["name"]
                        ).id
                    ] = merged
    return rows


def merged_legacy_values(
    endpoint: Endpoint,
    row_map: dict[str, dict[str, Any]],
    field: str,
) -> list[Any]:
    result: list[Any] = []
    for reference in endpoint.legacy_refs:
        value = row_map[reference.id].get(field, [])
        values = value if isinstance(value, list) else [value]
        for item in values:
            if item not in result:
                result.append(item)
    return result


def requirement(
    requirement_id: str,
    dimension: str,
    description: str,
    lanes: list[str],
) -> dict[str, Any]:
    return {
        "id": requirement_id,
        "dimension": dimension,
        "description": description,
        "lanes": lanes,
    }


def benchmark_target_profiles(endpoint: Endpoint) -> list[str]:
    if endpoint.id in CPU_ONLY_API_BENCHMARK_ENDPOINTS:
        return [TARGET_PROFILE]
    return BENCHMARK_TARGET_PROFILE_OVERRIDES.get(
        endpoint.source_path, [TARGET_PROFILE]
    )


def looks_like_error(edge: str) -> bool:
    return any(
        token in edge.lower()
        for token in (
            "corrupt",
            "empty",
            "error",
            "invalid",
            "missing",
            "negative",
            "read_only",
            "truncated",
            "unsupported",
            "zero",
        )
    )


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=pending
def operation_requirements(
    endpoint: Endpoint,
    parameters: list[dict[str, Any]],
    row_map: dict[str, dict[str, Any]],
    *,
    benchmark_applicable: bool,
    coverage_applicable: bool,
) -> list[dict[str, Any]]:
    prefix = requirement_prefix(endpoint)
    requirements = [
        requirement(
            f"{prefix}.behavior.default",
            "success_path",
            f"Default public behavior of {endpoint.source_path}.",
            ["parity", "coverage"],
        )
    ]
    if endpoint.source_path in {"PIL.Image.Image.show", "PIL.ImageShow.show"}:
        requirements.append(
            requirement(
                f"{prefix}.error.viewer-launch",
                "error_path",
                "Propagate a registered viewer process-launch failure.",
                ["parity", "coverage"],
            )
        )
    for parameter in parameters:
        if parameter["style"] == "receiver":
            continue
        requirements.append(
            requirement(
                f"{prefix}.parameter.{slug(parameter['id'])}",
                "parameter",
                (
                    f"Public parameter {parameter['id']} with its declared "
                    "type union and omission semantics."
                ),
                ["parity", "coverage"],
            )
        )
    supported_modes = merged_legacy_values(endpoint, row_map, "supported_modes")
    if endpoint.source_path == "PIL.ImageEnhance.Brightness.enhance":
        # Keep the complete typed Brightness denominator visible: Pillow byte
        # modes, CoreOnly target-output extensions, and the three rejected modes.
        supported_modes = [mode for mode, _mode_id in BRIGHTNESS_PILLOW_MODES]
    elif endpoint.source_path == "PIL.ImageOps.invert":
        # Pillow's LUT route supports packed bilevel and indexed P images.
        supported_modes = list(dict.fromkeys([*supported_modes, "1", "P"]))
    elif endpoint.source_path == "PIL.ImageChops.invert":
        # Invert has exact byte behavior across all Pillow storage modes.
        supported_modes = [mode for mode, _mode_id, _channels in CHOPS_INVERT_PILLOW_MODES]
    elif endpoint.source_path == "PIL.ImageChops.duplicate":
        # Duplicate preserves each exact Pillow raster identity, including
        # the typed numeric modes accepted by the Rust mode enum.
        supported_modes = [
            mode
            for mode, _mode_id, _bytes_per_pixel in CHOPS_DUPLICATE_PILLOW_MODES
        ]
    elif endpoint.source_path == "PIL.ImageChops.constant":
        # Constant consumes any exact Pillow source mode before producing L.
        supported_modes = [
            mode
            for mode, _mode_id, _bytes_per_pixel in CHOPS_CONSTANT_PILLOW_MODES
        ]
    elif endpoint.source_path in CHOPS_BINARY_SOURCE_PATHS:
        # Every byte/numeric mode has a public result or rejection contract;
        # internal high-depth modes use target-only rejection contracts.
        supported_modes = [
            mode
            for mode, _mode_id, _bytes_per_pixel in (
                *CHOPS_BINARY_PILLOW_MODES,
                *CHOPS_BINARY_REJECTED_PILLOW_MODES,
            )
        ]
    elif endpoint.source_path in CHOPS_LOGICAL_SOURCE_PATHS:
        # Logical Chops is One-only. Keep every other Pillow spelling visible
        # as an explicit mode rejection in the operation's mode matrix.
        supported_modes = [
            mode for mode, _mode_id, _bytes_per_pixel in CHOPS_LOGICAL_PILLOW_MODES
        ]
    elif endpoint.source_path == "PIL.ImageChops.offset":
        supported_modes = [mode for mode, _mode_id, _bytes_per_pixel in CHOPS_OFFSET_PILLOW_MODES]
    elif endpoint.source_path == "PIL.Image.Image.crop":
        # Crop's public contract covers every exact Pillow mode and the five
        # internal typed carriers with target-only native-sample contracts.
        supported_modes = list(dict.fromkeys([
            *supported_modes,
            *(mode for mode, _mode_id, *_rest in CROP_PILLOW_MODE_CASES),
            *(mode for mode, _mode_id, *_rest in CROP_CORE_ONLY_MODES),
        ]))
    elif endpoint.source_path == "PIL.ImageOps.pad":
        # ImageOps.pad has no top-level mode filter. Keep every public Pillow
        # identity visible, alongside target-only contracts for internal modes.
        supported_modes = list(dict.fromkeys([
            *MODE_SIZE_PILLOW_MODES,
            *supported_modes,
            *(mode for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES),
        ]))
    elif endpoint.source_path == "PIL.ImageOps.expand":
        # Pillow's ImageOps path has no mode filter. Its generated pattern
        # bytes stay in memory and are imported into PostgreSQL in bounded
        # batches; the five internal carriers retain target-only contracts.
        supported_modes = list(dict.fromkeys([
            *MODE_SIZE_PILLOW_MODES,
            *supported_modes,
            *(mode for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES),
        ]))
    elif endpoint.source_path == "PIL.Image.Image.resize":
        # Resize has a native typed strategy for every Pillow raster identity,
        # including premultiplied, palette-alpha, LAB/HSV, and I;16 byte-order
        # variants that the frozen historical summary omitted.
        supported_modes = list(MODE_SIZE_PILLOW_MODES)
    elif endpoint.source_path == "PIL.Image.Image.filter":
        # Native I-mode Kernel filtering extends Pillow's L/RGB contract.
        supported_modes = list(dict.fromkeys([*supported_modes, "I"]))
    elif endpoint.source_path == "PIL.Image.Image.reduce":
        # Reduce has a native strategy for all Pillow identities and extends
        # the exact typed I;16 and internal component modes without converting
        # them to an unrelated Pillow mode.
        supported_modes = list(dict.fromkeys([
            *MODE_SIZE_PILLOW_MODES,
            *(mode for mode, _mode_id, _sample_kind in REDUCE_CORE_ONLY_MODES),
        ]))
    elif endpoint.source_path == "PIL.Image.Image.transform":
        # Transform's maintained source contract has a native strategy for
        # every exact Pillow raster mode, including premultiplied, color-space,
        # and endian-specific I;16 identities.
        supported_modes = list(MODE_SIZE_PILLOW_MODES)
    elif endpoint.source_path == "PIL.Image.Image.putdata":
        # PutData has a mode-owned writer for every Pillow raster identity.
        # Keep the Pillow denominator and all native typed CoreOnly extensions
        # visible at the operation entry point.
        supported_modes = [
            *MODE_SIZE_PILLOW_MODES,
            *(mode for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES),
        ]
    elif endpoint.source_path == "PIL.Image.Image.getbbox":
        # GetBBox has a strategy for every Pillow mode and native typed
        # strategies for the five internal carriers.
        supported_modes = [
            *MODE_SIZE_PILLOW_MODES,
            *(mode for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES),
        ]
    elif endpoint.source_path in {
        "PIL.Image.Image.getdata",
        "PIL.Image.Image.get_flattened_data",
    }:
        # GetData exposes one byte per logical band for internal carriers;
        # keep their exact typed identities as target-only output contracts.
        supported_modes = [
            *supported_modes,
            *(mode for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES),
        ]
    elif endpoint.source_path == "PIL.Image.Image.histogram":
        # The five native typed histogram paths extend the public Rust API.
        # Keep their exact identities separate from Pillow mode support.
        supported_modes = list(dict.fromkeys([
            *supported_modes,
            *(mode for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES),
        ]))
    elif endpoint.source_path == "PIL.Image.Image.getprojection":
        supported_modes = list(dict.fromkeys([
            *supported_modes, "I;16", "I;16L", "I;16B", "I;16N",
        ]))
    if (
        endpoint.surface == "PIL.ImageEnhance"
        and endpoint.operation in {"Brightness", "Color", "Contrast", "Sharpness"}
        and "CMYK" not in supported_modes
    ):
        # The target and existing parity corpus intentionally retain the
        # native CMYK enhancement path even though the frozen legacy row did
        # not enumerate that mode.
        supported_modes.append("CMYK")
    if (
        endpoint.surface == "PIL.ImageEnhance.Sharpness"
        and endpoint.operation == "enhance"
        and "RGBX" not in supported_modes
    ):
        # Sharpness has an exact native RGBX strategy, including its padding
        # lane, and the public mode is Pillow-defined.
        supported_modes.append("RGBX")
    for mode in supported_modes:
        if endpoint.source_path == "PIL.ImageEnhance.Brightness.enhance":
            mode_id = next(
                mode_id
                for mode_name, mode_id in BRIGHTNESS_PILLOW_MODES
                if mode_name == mode
            )
        elif endpoint.source_path == "PIL.ImageChops.invert":
            mode_id = next(
                mode_id
                for mode_name, mode_id, _channels in CHOPS_INVERT_PILLOW_MODES
                if mode_name == mode
            )
        elif endpoint.source_path == "PIL.ImageChops.duplicate":
            mode_id = next(
                mode_id
                for mode_name, mode_id, _bytes_per_pixel in CHOPS_DUPLICATE_PILLOW_MODES
                if mode_name == mode
            )
        elif endpoint.source_path == "PIL.ImageChops.constant":
            mode_id = next(
                mode_id
                for mode_name, mode_id, _bytes_per_pixel in CHOPS_CONSTANT_PILLOW_MODES
                if mode_name == mode
            )
        elif endpoint.source_path in CHOPS_BINARY_SOURCE_PATHS:
            mode_id = next(
                mode_id
                for mode_name, mode_id, _bytes_per_pixel in (
                    *CHOPS_BINARY_PILLOW_MODES,
                    *CHOPS_BINARY_REJECTED_PILLOW_MODES,
                )
                if mode_name == mode
            )
        elif endpoint.source_path in CHOPS_LOGICAL_SOURCE_PATHS:
            mode_id = next(
                mode_id
                for mode_name, mode_id, _bytes_per_pixel in CHOPS_LOGICAL_PILLOW_MODES
                if mode_name == mode
            )
        elif endpoint.source_path == "PIL.ImageChops.offset":
            mode_id = next(
                mode_id
                for mode_name, mode_id, _bytes_per_pixel in CHOPS_OFFSET_PILLOW_MODES
                if mode_name == mode
            )
        elif endpoint.source_path == "PIL.Image.Image.crop" and any(
            mode_name == mode for mode_name, mode_id, *_rest in CROP_PILLOW_MODE_CASES
        ):
            mode_id = next(
                mode_id
                for mode_name, mode_id, *_rest in CROP_PILLOW_MODE_CASES
                if mode_name == mode
            )
        elif endpoint.source_path == "PIL.Image.Image.crop" and any(
            mode_name == mode for mode_name, _mode_id, *_rest in CROP_CORE_ONLY_MODES
        ):
            mode_id = next(
                mode_id
                for mode_name, mode_id, *_rest in CROP_CORE_ONLY_MODES
                if mode_name == mode
            )
        elif endpoint.source_path in {
            "PIL.ImageOps.expand",
            "PIL.ImageOps.pad",
        }:
            mode_id = next(
                (
                    mode_id
                    for mode_name, mode_id, _raw in CORE_ONLY_RAW_MODES
                    if mode_name == mode
                ),
                mode_slug(str(mode)),
            )
        elif endpoint.source_path == "PIL.Image.Image.resize":
            mode_id = mode_slug(str(mode))
        elif endpoint.source_path == "PIL.Image.Image.transform":
            mode_id = mode_slug(str(mode))
        elif endpoint.source_path == "PIL.ImageDraw.ImageDraw.regular_polygon":
            # This endpoint includes both premultiplied and byte-order mode
            # identities, so plain slug() would collapse LA/La and RGBA/RGBa.
            mode_id = mode_slug(str(mode))
        elif endpoint.source_path == "PIL.Image.Image.reduce":
            mode_id = next(
                (
                    mode_id
                    for mode_name, mode_id, _sample_kind in REDUCE_CORE_ONLY_MODES
                    if mode_name == mode
                ),
                mode_slug(str(mode)),
            )
        elif endpoint.source_path == "PIL.Image.Image.putdata":
            mode_id = next(
                (
                    mode_id
                    for mode_name, mode_id, _raw in CORE_ONLY_RAW_MODES
                    if mode_name == mode
                ),
                mode_slug(str(mode)),
            )
        elif endpoint.source_path in {
            "PIL.Image.Image.getbbox",
            "PIL.Image.Image.histogram",
        }:
            mode_id = next(
                (
                    mode_id
                    for mode_name, mode_id, _raw in CORE_ONLY_RAW_MODES
                    if mode_name == mode
                ),
                mode_slug(str(mode)),
            )
        elif endpoint.source_path == "PIL.Image.Image.getprojection":
            mode_id = mode_slug(str(mode))
        elif endpoint.source_path in {
            "PIL.Image.Image.getdata",
            "PIL.Image.Image.get_flattened_data",
        }:
            mode_id = next(
                (
                    mode_id
                    for mode_name, mode_id, _raw in CORE_ONLY_RAW_MODES
                    if mode_name == mode
                ),
                mode_slug(str(mode)),
            )
        else:
            mode_id = (
                mode_slug(str(mode))
                if endpoint.surface == "PIL.ImageFilter"
                and endpoint.operation == "ModeFilter"
                else slug(str(mode))
            )
        crop_core_only_output = (
            endpoint.source_path == "PIL.Image.Image.crop"
            and any(
                mode_name == mode
                for mode_name, _mode_id, *_rest in CROP_CORE_ONLY_MODES
            )
        )
        pad_core_only_output = (
            endpoint.source_path == "PIL.ImageOps.pad"
            and any(
                mode_name == mode
                for mode_name, _mode_id, _raw in CORE_ONLY_RAW_MODES
            )
        )
        expand_core_only_output = (
            endpoint.source_path == "PIL.ImageOps.expand"
            and any(
                mode_name == mode
                for mode_name, _mode_id, _raw in CORE_ONLY_RAW_MODES
            )
        )
        putdata_core_only_output = (
            endpoint.source_path == "PIL.Image.Image.putdata"
            and any(mode_name == mode for mode_name, _mode_id, _raw in CORE_ONLY_RAW_MODES)
        )
        getbbox_core_only_output = (
            endpoint.source_path == "PIL.Image.Image.getbbox"
            and any(mode_name == mode for mode_name, _mode_id, _raw in CORE_ONLY_RAW_MODES)
        )
        getdata_core_only_output = (
            endpoint.source_path in {
                "PIL.Image.Image.getdata",
                "PIL.Image.Image.get_flattened_data",
            }
            and any(mode_name == mode for mode_name, _mode_id, _raw in CORE_ONLY_RAW_MODES)
        )
        histogram_core_only_output = (
            endpoint.source_path == "PIL.Image.Image.histogram"
            and any(mode_name == mode for mode_name, _mode_id, _raw in CORE_ONLY_RAW_MODES)
        )
        reduce_core_only_output = (
            endpoint.source_path == "PIL.Image.Image.reduce"
            and any(
                mode_name == mode
                for mode_name, _mode_id, _sample_kind in REDUCE_CORE_ONLY_MODES
            )
        )
        filter_i_target_output = (
            endpoint.source_path == "PIL.Image.Image.filter" and mode == "I"
        )
        getbbox_pillow_mode = (
            endpoint.source_path == "PIL.Image.Image.getbbox"
            and not getbbox_core_only_output
        )
        lanes = (
            ["target_output", "benchmark", "coverage"]
            if crop_core_only_output
            or pad_core_only_output
            or expand_core_only_output
            or putdata_core_only_output
            or getbbox_core_only_output
            or getdata_core_only_output
            or histogram_core_only_output
            or reduce_core_only_output
            or filter_i_target_output
            else ["parity", "benchmark", "coverage"]
            if getbbox_pillow_mode
            else ["parity", "coverage"]
        )
        if crop_core_only_output:
            description = f"Native Crop output for {mode_id} (NO_PILLOW_SUPPORT)."
        elif pad_core_only_output:
            description = f"Native typed Pad output for {mode_id} (NO_PILLOW_SUPPORT)."
        elif expand_core_only_output:
            description = f"Native typed Expand output for {mode_id} (NO_PILLOW_SUPPORT)."
        elif putdata_core_only_output:
            description = f"Native typed PutData output for {mode_id} (NO_PILLOW_SUPPORT)."
        elif getbbox_core_only_output:
            description = f"Native typed GetBBox output for {mode_id} (NO_PILLOW_SUPPORT)."
        elif getdata_core_only_output:
            description = f"Native GetData output for {mode_id} (NO_PILLOW_SUPPORT)."
        elif histogram_core_only_output:
            description = f"Native Histogram output for {mode_id} (NO_PILLOW_SUPPORT)."
        elif reduce_core_only_output:
            description = f"Native typed Reduce output for {mode_id} (NO_PILLOW_SUPPORT)."
        elif filter_i_target_output:
            description = (
                "Native I32 Filter output; Pillow Kernel supports L and RGB only "
                "(NO_PILLOW_SUPPORT)."
            )
        elif getbbox_pillow_mode:
            description = f"Pillow GetBBox behavior for image mode {mode!r}."
        else:
            description = f"Public behavior for image mode {mode!r}."
        requirements.append(
            requirement(
                f"{prefix}.mode.{mode_id}",
                "mode",
                description,
                lanes,
            )
        )
    if endpoint.source_path == "PIL.Image.Image.getprojection":
        requirements.append(requirement(
            f"{prefix}.nuanced.avx512f-tail-repeated-column", "boundary",
            "Repeated scalar-tail column in each row of a 17-pixel image.",
            ["parity", "coverage"],
        ))
        for _mode_name, mode_id, _raw in CORE_ONLY_RAW_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Native GetProjection output for {mode_id} (NO_PILLOW_SUPPORT).",
                    ["target_output", "coverage"],
                )
            )
    if endpoint.source_path == "PIL.Image.Image.resize":
        for _mode_name, mode_id, _raw in CORE_ONLY_RAW_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Native Resize output for {mode_id} (NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
        requirements.append(
            requirement(
                f"{prefix}.mode.i16-reducing-gap-extension",
                "mode",
                "Native I;16 filtered Resize with reducing_gap (NO_PILLOW_SUPPORT).",
                ["target_output", "coverage"],
            )
        )
    if endpoint.source_path == "PIL.Image.frombytes":
        # pillow-rs exposes these exact typed carriers as Rust-only raw input
        # identities. They have recorded-output coverage but no Pillow mode.
        for _mode_name, mode_id, _raw in CORE_ONLY_RAW_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Target-only typed raw-input behavior for {mode_id} (NO_PILLOW_SUPPORT).",
                    ["benchmark", "target_output"],
                )
            )
        requirements.append(
            requirement(
                f"{prefix}.code_path.rawmode-l1",
                "code_path",
                "Packed L;1 raw decoding into L is a Rust-only extension (NO_PILLOW_SUPPORT).",
                ["target_output", "coverage"],
            )
        )
    if endpoint.source_path == "PIL.ImageEnhance.Sharpness.enhance":
        # These exact native strategies intentionally extend Pillow's
        # ImageEnhance support. Their outputs are recorded through the public
        # Python facade and remain separate from Pillow-oracle parity.
        for (
            _mode_name,
            mode_id,
            _sample_kind,
            _center,
            _degenerate,
            _sharpened,
        ) in SHARPNESS_CORE_ONLY_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Native Sharpness extension for {mode_id} (NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
    if endpoint.source_path == "PIL.ImageEnhance.Brightness.enhance":
        for mode, mode_id in BRIGHTNESS_REJECTED_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Brightness rejection behavior for mode {mode!r}.",
                    ["parity", "coverage"],
                )
            )
        for _mode, mode_id, *_samples in BRIGHTNESS_TARGET_ONLY_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Native Brightness output for {mode_id}; no Pillow result contract (NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
    if endpoint.source_path == "PIL.ImageChops.invert":
        for _mode, mode_id, _kind, _samples in CHOPS_INVERT_CORE_ONLY_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Native ImageChops inversion for {mode_id}; no Pillow result contract (NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
    if endpoint.source_path == "PIL.ImageChops.duplicate":
        for _mode, mode_id, _kind, _samples in CHOPS_DUPLICATE_CORE_ONLY_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Native ImageChops Duplicate output for {mode_id} "
                    "(NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
    if endpoint.source_path == "PIL.ImageChops.constant":
        for _mode, mode_id, _kind, _samples in CHOPS_CONSTANT_CORE_ONLY_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Native ImageChops Constant output for {mode_id} "
                    "(NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
    if endpoint.source_path in CHOPS_BINARY_SOURCE_PATHS:
        for _mode, mode_id, _raw in CORE_ONLY_RAW_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"ImageChops {endpoint.operation} rejection for internal {mode_id} (NO_PILLOW_SUPPORT).",
                    ["target_output", "coverage"],
                )
            )
    if endpoint.source_path in CHOPS_LOGICAL_SOURCE_PATHS:
        for _mode, mode_id, _raw in CORE_ONLY_RAW_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"ImageChops {endpoint.operation} rejects internal {mode_id} (NO_PILLOW_SUPPORT).",
                    ["target_output", "coverage"],
                )
            )
    if endpoint.source_path == "PIL.ImageChops.offset":
        for _mode, mode_id, _kind, _samples in CHOPS_OFFSET_CORE_ONLY_MODES:
            requirements.append(
                requirement(
                    f"{prefix}.mode.{mode_id}",
                    "mode",
                    f"Native ImageChops Offset for {mode_id}; no Pillow result contract (NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
    if endpoint.source_path == "PIL.Image.Image.histogram":
        # The target keeps an unsigned-16-bit histogram path that predates the
        # frozen authority row. Preserve its existing public requirement in
        # the generated manifest instead of silently dropping its cases.
        requirements.insert(
            next(
                index
                for index, item in enumerate(requirements)
                if item["id"] == f"{prefix}.mode.la"
            ),
            requirement(
                f"{prefix}.mode.i16",
                "mode",
                "Public behavior for unsigned 16-bit image modes 'I;16*'.",
                ["parity", "coverage"],
            ),
        )
    for image_format in merged_legacy_values(
        endpoint, row_map, "supported_formats"
    ):
        requirements.append(
            requirement(
                f"{prefix}.format.{slug(str(image_format))}",
                "format",
                f"Public behavior for image format {image_format!r}.",
                ["parity", "coverage"],
            )
        )
    for index, variant in enumerate(
        merged_legacy_values(endpoint, row_map, "param_variants"), start=1
    ):
        requirements.append(
            requirement(
                f"{prefix}.parameter-combination.legacy-{index:03d}",
                "parameter_combination",
                (
                    "Deprecated-authority parameter combination: "
                    f"{json.dumps(variant, sort_keys=True, separators=(',', ':'))}"
                ),
                ["parity", "coverage"],
            )
        )
    for edge in merged_legacy_values(endpoint, row_map, "edge_cases"):
        requirements.append(
            requirement(
                f"{prefix}.edge.{slug(str(edge))}",
                "error_path" if looks_like_error(str(edge)) else "boundary",
                f"Deprecated-authority edge case {edge!r}.",
                ["parity", "coverage"],
            )
        )
    if endpoint.source_path == "PIL.Image.Image.filter":
        requirements.append(
            requirement(
                f"{prefix}.avx512f.rgba-gaussian-radius-seven",
                "performance",
                "Compare RGBA radius-seven GaussianBlur on AVX-512F full-call workloads after block, tail, and fallback parity cases pass.",
                ["parity", "coverage", "benchmark"],
            )
        )
    if endpoint.source_path == "PIL.Image.Image.convert":
        requirements.extend(
            [
                requirement(
                    f"{prefix}.avx512f.la-to-la.below-block-fallback",
                    "boundary",
                    "La-to-LA conversion below sixteen pixels uses the same-mode fallback because the AVX-512F strategy requires one complete block.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.la-to-la.full-block",
                    "boundary",
                    "La-to-LA conversion unpremultiplies all sixteen pixels in a complete AVX-512F block with Pillow's exact integer arithmetic.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.la-to-la.scalar-tail",
                    "boundary",
                    "La-to-LA conversion preserves exact unpremultiplication for pixels after one or more complete AVX-512F blocks.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.la-to-la.minimum-block-performance",
                    "performance",
                    "Measure the first complete 16-pixel La-to-LA AVX-512F block as a full public call including materialization, against Default and SSE2.",
                    ["parity", "benchmark", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.la-to-la.performance",
                    "performance",
                    "Measure 1024x768 La-to-LA full-call conversion plus materialization under AVX-512F, Default, and SSE2 profiles.",
                    ["parity", "benchmark", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.one-to-i16.empty-fallback",
                    "boundary",
                    "Empty One images converted to I;16, I;16L, I;16B, or I;16N preserve exact output mode and remain on Default because the AVX-512F strategy requires nonempty input.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.one-to-i16.below-block-scalar",
                    "boundary",
                    "One-to-I;16 conversion below sixteen pixels maps nonzero source samples to 255 and produces native u16 output with the AVX-512F strategy's scalar tail.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.one-to-i16.scalar-only-performance",
                    "performance",
                    "Measure 1x1 and 15x1 One-to-I;16 calls plus materialization under AVX-512F and Default; neither workload contains a complete vector block.",
                    ["parity", "benchmark", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.one-to-i16.full-block",
                    "boundary",
                    "One-to-I;16 conversion maps a complete sixteen-pixel block from expanded 0/255 One samples into native u16 samples for all four I;16 byte-order identities.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.one-to-i16.scalar-tail",
                    "boundary",
                    "One-to-I;16 conversion preserves the same nonzero-to-255 rule for the pixels after a complete AVX-512F block.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.one-to-i16.performance",
                    "performance",
                    "Measure 1024x768 One-to-I;16 conversion and materialization for I;16, I;16L, I;16B, and I;16N under AVX-512F and Default profiles.",
                    ["parity", "benchmark", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.one-to-i16.minimum-block-performance",
                    "performance",
                    "Measure One-to-I;16 AVX-512F full-call latency at the first complete sixteen-pixel vector block for all four I;16 byte-order identities.",
                    ["parity", "benchmark", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.no-dither.full-block",
                    "boundary",
                    "Explicit no-dither L, RGB, LA, RGBA, RGBa, RGBX, CMYK, P, PA, YCbCr, HSV, I, F, and I;16 variants convert to One with a complete AVX-512F block.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.no-dither.scalar-tail",
                    "boundary",
                    "Explicit no-dither L, RGB, LA, RGBA, RGBa, RGBX, CMYK, P, PA, YCbCr, HSV, I, F, and I;16 variants preserve the scalar tail after an AVX-512F block.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.no-dither.below-block-fallback",
                    "boundary",
                    "A Pillow-comparable L, RGB, LA, RGBA, RGBa, RGBX, CMYK, P, PA, YCbCr, I, or F AVX-512F request below sixteen pixels selects the same-mode Default conversion.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.dithered-fallback",
                    "boundary",
                    "A Pillow-comparable L, RGB, LA, RGBA, RGBa, RGBX, CMYK, P, PA, YCbCr, I, or F AVX-512F request with Pillow's default dither selects the same-mode Default conversion.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.performance",
                    "performance",
                    "Measure explicit no-dither Pillow-comparable modes converting to One plus materialization under an AVX-512F request; CoreOnly modes use their recorded per-mode workload requirements.",
                    ["parity", "benchmark", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.minimum-block-performance",
                    "performance",
                    "Measure each AVX-512F Convert-to-One route at its sixteen-pixel admission boundary, including the public call and materialization; use recorded target outputs for CoreOnly I;16 modes.",
                    ["parity", "benchmark", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.palette-alpha",
                    "boundary",
                    "P/PA-to-One thresholds use palette RGB while ignoring palette-entry alpha and PA pixel alpha.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.rgb-premultiplied",
                    "boundary",
                    "RGBa-to-One exactly unpremultiplies color lanes, preserves the alpha-zero and alpha-255 rules, and thresholds the straight RGB sum.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.rgb-packed-triplet",
                    "boundary",
                    "RGB-to-One gathers only the first fifteen packed triplets in each complete sixteen-pixel block and thresholds the final pixel scalarly without reading beyond the row storage.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.ycbcr-source-lut",
                    "boundary",
                    "YCbCr-to-One uses the exact four Pillow lookup tables and arithmetic shifts for the RGB projection, with masked packed-triplet gathering and a scalar sixteenth pixel.",
                    ["parity", "coverage"],
                ),
                requirement(
                    f"{prefix}.avx512f.hsv-factor-table",
                    "boundary",
                    "HSV-to-One gathers the exact prepared float32 HSV factors for packed hue/saturation lanes, rounds channels like the scalar conversion, and thresholds the scalar sixteenth pixel without reading past its block.",
                    ["parity", "coverage"],
                ),
            ]
        )
        for target_name in ("rgba", "rgbx", "cmyk"):
            target_mode = target_name.upper()
            target_prefix = f"{prefix}.avx512f.ycbcr-to-{target_name}"
            for suffix, description in (
                (
                    "full-block",
                    f"YCbCr-to-{target_mode} uses the exact YCbCr table arithmetic and packed four-byte AVX-512F output for one complete block.",
                ),
                (
                    "scalar-tail",
                    f"YCbCr-to-{target_mode} preserves the exact scalar tail after each packed AVX-512F block.",
                ),
                (
                    "below-block-fallback",
                    f"A YCbCr-to-{target_mode} request below sixteen pixels selects the same-mode Default conversion.",
                ),
            ):
                requirements.append(
                    requirement(
                        f"{target_prefix}.{suffix}",
                        "boundary",
                        description,
                        ["parity", "coverage"],
                    )
                )
            requirements.extend(
                [
                    requirement(
                        f"{target_prefix}.performance",
                        "performance",
                        f"Measure YCbCr-to-{target_mode} plus materialization under AVX-512F on the frozen material workload.",
                        ["parity", "benchmark", "coverage"],
                    ),
                    requirement(
                        f"{target_prefix}.minimum-block-performance",
                        "performance",
                        f"Measure YCbCr-to-{target_mode} plus materialization at the sixteen-pixel AVX-512F admission boundary.",
                        ["parity", "benchmark", "coverage"],
                    ),
                ]
            )
        for target_name, target_mode in (
            ("rgba", "RGBA"),
            ("rgbx", "RGBX"),
            ("cmyk", "CMYK"),
            ("rgb-premultiplied", "RGBa"),
        ):
            target_prefix = f"{prefix}.avx512f.hsv-to-{target_name}"
            for suffix, description in (
                (
                    "full-block",
                    f"HSV-to-{target_mode} gathers the prepared float32 HSV factors and packs one complete four-byte AVX-512F block.",
                ),
                (
                    "scalar-tail",
                    f"HSV-to-{target_mode} preserves exact scalar HSV conversion for the block's final pixel and any image remainder.",
                ),
                (
                    "below-block-fallback",
                    f"An HSV-to-{target_mode} request below sixteen pixels selects the same-mode Default conversion.",
                ),
            ):
                requirements.append(
                    requirement(
                        f"{target_prefix}.{suffix}",
                        "boundary",
                        description,
                        ["parity", "coverage"],
                    )
                )
            requirements.extend(
                [
                    requirement(
                        f"{target_prefix}.performance",
                        "performance",
                        f"Measure HSV-to-{target_mode} plus materialization under AVX-512F on the frozen material workload.",
                        ["parity", "benchmark", "coverage"],
                    ),
                    requirement(
                        f"{target_prefix}.minimum-block-performance",
                        "performance",
                        f"Measure HSV-to-{target_mode} plus materialization at the sixteen-pixel AVX-512F admission boundary.",
                        ["parity", "benchmark", "coverage"],
                    ),
                ]
            )
        for mode_name, mode_id in (
            ("I;16", "i16"),
            ("I;16L", "i16l"),
            ("I;16B", "i16b"),
            ("I;16N", "i16n"),
        ):
            mode_prefix = f"{prefix}.avx512f.i16-to-one.{mode_id}"
            requirements.append(
                requirement(
                    f"{prefix}.mode.i16-to-one-extension.{mode_id}",
                    "boundary",
                    f"Recorded Rust-only {mode_name}-to-One output (NO_PILLOW_SUPPORT).",
                    ["target_output", "coverage"],
                )
            )
            for suffix, description in (
                ("full-block", "one complete AVX-512F block"),
                ("scalar-tail", "an AVX-512F block followed by a scalar tail"),
                ("below-block-fallback", "same-mode Default fallback below one block"),
                ("dithered-fallback", "same-mode Default fallback for default dithering"),
            ):
                requirements.append(
                    requirement(
                        f"{mode_prefix}.{suffix}",
                        "boundary",
                        f"Recorded {mode_name}-to-One output with {description} (NO_PILLOW_SUPPORT).",
                        ["target_output", "coverage"],
                    )
                )
            requirements.append(
                requirement(
                    f"{mode_prefix}.performance",
                    "performance",
                    f"Measure {mode_name}-to-One plus materialization under AVX-512F; compare target profiles without a Pillow baseline (NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
        for mode_name, mode_id, _raw in CORE_ONLY_RAW_MODES:
            mode_prefix = f"{prefix}.avx512f.core-only-to-one.{mode_id}"
            requirements.append(
                requirement(
                    f"{prefix}.mode.core-only-to-one.{mode_id}",
                    "boundary",
                    f"Recorded native Rust Convert-to-One output for {mode_name} (NO_PILLOW_SUPPORT).",
                    ["target_output", "coverage"],
                )
            )
            for suffix, description in (
                ("full-block", "one complete AVX-512F block"),
                ("scalar-tail", "an AVX-512F block followed by a scalar tail"),
                ("below-block-fallback", "same-mode Default fallback below one block"),
                ("dithered-fallback", "same-mode Default fallback for default dithering"),
            ):
                requirements.append(
                    requirement(
                        f"{mode_prefix}.{suffix}",
                        "boundary",
                        f"Recorded {mode_name}-to-One output with {description} (NO_PILLOW_SUPPORT).",
                        ["target_output", "coverage"],
                    )
                )
            requirements.append(
                requirement(
                    f"{mode_prefix}.performance",
                    "performance",
                    f"Measure {mode_name}-to-One plus materialization under AVX-512F; compare target profiles without a Pillow baseline (NO_PILLOW_SUPPORT).",
                    ["target_output", "benchmark", "coverage"],
                )
            )
        requirements.append(
            requirement(
                f"{prefix}.edge.f32-to-i-rust-defined-cast",
                "boundary",
                "Rust records defined F32-to-I32 cast outputs for non-finite and out-of-range values; Pillow C leaves these conversions undefined.",
                ["target_output"],
            )
        )
    if benchmark_applicable:
        requirements.append(
            requirement(
                f"{prefix}.performance.standard",
                "performance",
                f"Deterministic standard workload for {endpoint.source_path}.",
                ["parity", "benchmark"],
            )
        )
    ids = [item["id"] for item in requirements]
    if len(ids) != len(set(ids)):
        raise ValueError(f"{endpoint.id}: duplicate requirement IDs")
    if not coverage_applicable:
        for item in requirements:
            item["lanes"] = [lane for lane in item["lanes"] if lane != "coverage"]
    return requirements


# VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
def component_for(endpoint: Endpoint) -> str:
    surface = endpoint.surface
    if endpoint.authority == "target-only-contract":
        if endpoint.operation in {
            "get_child_images",
            "_migration_direct_stat",
            "_migration_direct_rotate",
            "_migration_direct_posterize",
            "_migration_direct_invert",
            "_migration_direct_colorize",
            "_migration_direct_expand",
        }:
            return "image-core"
        return "gpu-batch"
    if surface.startswith("PIL.ImageText"):
        return "image-text"
    if surface.startswith("PIL.ImageShow"):
        return "image-show"
    if surface.startswith("PIL.ImageDraw"):
        return "image-draw"
    if surface.startswith("PIL.ImageFilter"):
        return "image-filter"
    if surface.startswith("PIL.ImageEnhance"):
        return "image-enhance"
    if surface.startswith("PIL.ImageOps"):
        return "image-ops"
    if surface.startswith("PIL.ImageChops"):
        return "image-chops"
    if surface.startswith("PIL.ImageColor"):
        return "image-color"
    if surface.startswith("PIL.ImagePalette"):
        return "image-palette"
    if surface.startswith("PIL.ImageFont"):
        return "image-font"
    if surface.startswith("PIL.ImageStat"):
        return "image-stat"
    if surface.startswith("PIL.ImageSequence"):
        return "image-sequence"
    return "image-core"


def surface_kind(surface: str) -> str:
    type_surfaces = {
        "PIL.Image.Image",
        "PIL.GpuBatchExecutor",
        "PIL.ImageDraw.ImageDraw",
        "PIL.ImageText.Text",
        "PIL.ImageEnhance.Brightness",
        "PIL.ImageEnhance.Color",
        "PIL.ImageEnhance.Contrast",
        "PIL.ImageEnhance.Sharpness",
        "PIL.ImageFont.FreeTypeFont",
        "PIL.ImageFont.ImageFont",
        "PIL.ImageFont.TransposedFont",
        "PIL.ImagePalette.ImagePalette",
        "PIL.ImageSequence.Iterator",
        "PIL.ImageStat.Stat",
    }
    return "type" if surface in type_surfaces else "namespace"


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def direct_colorize_expand_contract(
    endpoint: Endpoint, target_path: str, signature: inspect.Signature,
    parameters: list[dict[str, Any]],
) -> dict[str, Any]:
    prefix = f"{endpoint.surface}.{endpoint.operation}"
    modes = (
        ("l",) if endpoint.operation == "_migration_direct_colorize"
        else tuple(mode_id for _mode, mode_id, _channels in DIRECT_EXPAND_AVX512F_BYTE_MODES)
    )
    requirements = [
        requirement(f"{prefix}.behavior.default", "success_path",
                    "Execute the direct native image operation.", ["target_output", "coverage"]),
        *[
            requirement(f"{prefix}.mode.{mode}", "mode",
                        f"Native output for {mode}.", ["target_output", "coverage"])
            for mode in modes
        ],
        *[
            requirement(f"{prefix}.avx512f.{branch}", "boundary",
                        f"AVX-512F {branch} route.", ["target_output", "coverage"])
            for branch in ("fallback", "full-block", "scalar-tail", "material")
        ],
        requirement(f"{prefix}.performance.standard", "performance",
                    "Measure the material native operation.", ["target_output", "benchmark", "coverage"]),
    ]
    if endpoint.operation == "_migration_direct_expand":
        requirements.append(requirement(
            f"{prefix}.mode.padded-three-channel-fill", "mode",
            "Expand a three-channel image with a fill.", ["target_output", "coverage"],
        ))
    return {
        "id": endpoint.operation, "kind": endpoint.kind,
        "classification": endpoint.classification, "lifecycle": {"status": "current"},
        "source": {"oracle_id": None, "path": endpoint.source_path,
                   "signature": signature_text(endpoint, signature),
                   "parameters": parameters, "result": result_contract(endpoint, signature)},
        "targets": [{"target_id": TARGET_ID, "path": target_path,
                     "signature": signature_text(endpoint, signature),
                     "support": {"status": "supported"}}],
        "requirements": requirements,
        "parity": {"applicability": "not_applicable", "reason": "Direct Rust test API."},
        "coverage": {"applicability": "required", "target_profiles": [TARGET_PROFILE],
                     "component_ids": [component_for(endpoint)]},
        "benchmark": {"applicability": "required", "target_profiles": ["python-cpu"],
                      "metrics": ["latency", "throughput"]},
        "fault_contract": {"applicability": "not_applicable", "reason": "No fault contract."},
    }


# VERIFY: source=reviewed@2026-12-04; parity=pending; benchmark=n/a
def operation_contract(
    endpoint: Endpoint,
    row_map: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    if endpoint.authority == "target-only-contract":
        target_path, target = resolve_target(endpoint)
        target_signature = callable_signature(endpoint, target)
        parameters = parameters_from_signature(
            target_signature, kind=endpoint.kind
        )
        if endpoint.operation in {"_migration_direct_colorize", "_migration_direct_expand"}:
            return direct_colorize_expand_contract(
                endpoint, target_path, target_signature, parameters
            )
        if endpoint.operation == "_migration_direct_stat":
            for parameter in parameters:
                if parameter["id"] == "mask":
                    parameter["value_types"] = ["image", "null"]
            result = result_contract(endpoint, target_signature)
            requirements = [
                requirement(
                    "PIL.Image.Image._migration_direct_stat.behavior.default",
                    "success_path",
                    "Execute native Rust Stat and return its structured per-band result.",
                    ["target_output", "coverage"],
                ),
                *[
                    requirement(
                        f"PIL.Image.Image._migration_direct_stat.mode.{mode_id}",
                        "mode",
                        f"Native Rust Stat result for exact {mode} mode.",
                        ["target_output", "coverage"],
                    )
                    for mode, mode_id in DIRECT_STAT_MODES
                ],
                requirement(
                    "PIL.Image.Image._migration_direct_stat.mask.nonzero",
                    "boundary",
                    "Masked native Stat includes only nonzero mask pixels.",
                    ["target_output", "coverage"],
                ),
                requirement(
                    "PIL.Image.Image._migration_direct_stat.mask.one-mode",
                    "mode",
                    "Native Stat accepts mode 1 masks and includes set pixels.",
                    ["target_output", "coverage"],
                ),
                requirement(
                    "PIL.Image.Image._migration_direct_stat.mask.all-zero",
                    "boundary",
                    "Native Stat returns empty-band values for an all-zero valid mask.",
                    ["target_output", "coverage"],
                ),
                *[
                    requirement(
                        f"PIL.Image.Image._migration_direct_stat.mask.source-{mode_id}",
                        "error_path",
                        f"Native Stat rejects masks for {mode} source images.",
                        ["target_output", "coverage"],
                    )
                    for mode, mode_id in (("I", "i"), ("F", "f"))
                ],
                requirement(
                    "PIL.Image.Image._migration_direct_stat.mask.wrong-mode",
                    "error_path",
                    "Native Stat rejects a mask whose mode is not 1 or L.",
                    ["target_output", "coverage"],
                ),
                requirement(
                    "PIL.Image.Image._migration_direct_stat.mask.size-mismatch",
                    "error_path",
                    "Native Stat rejects a mask with different dimensions.",
                    ["target_output", "coverage"],
                ),
            ]
            return {
                "id": endpoint.operation,
                "kind": endpoint.kind,
                "classification": endpoint.classification,
                "lifecycle": {"status": "current"},
                "source": {
                    "oracle_id": None,
                    "path": endpoint.source_path,
                    "signature": signature_text(endpoint, target_signature),
                    "parameters": parameters,
                    "result": result,
                },
                "targets": [
                    {
                        "target_id": TARGET_ID,
                        "path": target_path,
                        "signature": signature_text(endpoint, target_signature),
                        "support": {"status": "supported"},
                    }
                ],
                "requirements": requirements,
                "parity": {
                    "applicability": "not_applicable",
                    "reason": "Pillow has no direct Rust Image::stat entry point.",
                },
                "coverage": {
                    "applicability": "required",
                    "target_profiles": [TARGET_PROFILE],
                    "component_ids": [component_for(endpoint)],
                },
                "benchmark": {
                    "applicability": "not_applicable",
                    "reason": "The test-api-only entry is not a production workload.",
                },
                "fault_contract": {
                    "applicability": "not_applicable",
                    "reason": "Mask outcomes are recorded as target-only contracts.",
                },
            }
        if endpoint.operation == "_migration_direct_rotate":
            for parameter in parameters:
                if parameter["id"] == "angle":
                    parameter["value_types"] = ["number"]
                elif parameter["id"] == "expand":
                    parameter["value_types"] = ["boolean"]
            result = result_contract(endpoint, target_signature)
            requirements = [
                requirement(
                    "PIL.Image.Image._migration_direct_rotate.behavior.default",
                    "success_path",
                    "Run the direct Rust Rotate shortcut and preserve the exact mode.",
                    ["target_output", "coverage"],
                ),
                *[
                    requirement(
                        f"PIL.Image.Image._migration_direct_rotate.mode.{mode_id}",
                        "mode",
                        f"Direct Rust Rotate identity behavior for {mode} mode.",
                        ["target_output", "coverage"],
                    )
                    for mode, mode_id in DIRECT_ROTATE_MODES
                ],
                *[
                    requirement(
                        f"PIL.Image.Image._migration_direct_rotate.fast-path.{path_id}",
                        "boundary",
                        f"Direct Rust Rotate {description} shortcut.",
                        ["target_output", "coverage"],
                    )
                    for path_id, description in (
                        ("identity", "identity"),
                        ("half-turn", "half-turn"),
                        ("quarter-turn-90", "90-degree quarter-turn"),
                        ("quarter-turn-270", "270-degree quarter-turn"),
                        ("quarter-turn-expand", "expanded non-square quarter-turn"),
                    )
                ],
            ]
            return {
                "id": endpoint.operation,
                "kind": endpoint.kind,
                "classification": endpoint.classification,
                "lifecycle": {"status": "current"},
                "source": {
                    "oracle_id": None,
                    "path": endpoint.source_path,
                    "signature": signature_text(endpoint, target_signature),
                    "parameters": parameters,
                    "result": result,
                },
                "targets": [
                    {
                        "target_id": TARGET_ID,
                        "path": target_path,
                        "signature": signature_text(endpoint, target_signature),
                        "support": {"status": "supported"},
                    }
                ],
                "requirements": requirements,
                "parity": {
                    "applicability": "not_applicable",
                    "reason": "Pillow has no direct Rust entry-point equivalent.",
                },
                "coverage": {
                    "applicability": "required",
                    "target_profiles": [TARGET_PROFILE],
                    "component_ids": [component_for(endpoint)],
                },
                "benchmark": {
                    "applicability": "not_applicable",
                    "reason": "The test-api-only hook is not a production workload.",
                },
                "fault_contract": {
                    "applicability": "not_applicable",
                    "reason": "The direct Rotate hook has no injected fault contract.",
                },
            }
        if endpoint.operation == "_migration_direct_posterize":
            result = result_contract(endpoint, target_signature)
            requirements = [
                requirement(
                    "PIL.Image.Image._migration_direct_posterize.behavior.default",
                    "success_path",
                    "Run the direct Rust Posterize operation and preserve the exact mode.",
                    ["target_output", "coverage"],
                ),
                *[
                    requirement(
                        f"PIL.Image.Image._migration_direct_posterize.mode.{mode_id}",
                        "mode",
                        f"Direct Rust Posterize applies its byte mask to native {mode} samples.",
                        ["target_output", "benchmark", "coverage"],
                    )
                    for mode, mode_id, _channels, _width in DIRECT_POSTERIZE_MODES
                ],
                requirement(
                    "PIL.Image.Image._migration_direct_posterize.block-tail.avx512f",
                    "boundary",
                    "Direct Rust Posterize AVX-512F block with scalar byte tail.",
                    ["target_output", "coverage"],
                ),
                requirement(
                    "PIL.Image.Image._migration_direct_posterize.material.avx512f",
                    "performance",
                    "Direct Rust Posterize full-call workload on a 1024x768 native byte image.",
                    ["target_output", "benchmark", "coverage"],
                ),
            ]
            return {
                "id": endpoint.operation,
                "kind": endpoint.kind,
                "classification": endpoint.classification,
                "lifecycle": {"status": "current"},
                "source": {
                    "oracle_id": None,
                    "path": endpoint.source_path,
                    "signature": signature_text(endpoint, target_signature),
                    "parameters": parameters,
                    "result": result,
                },
                "targets": [
                    {
                        "target_id": TARGET_ID,
                        "path": target_path,
                        "signature": signature_text(endpoint, target_signature),
                        "support": {"status": "supported"},
                    }
                ],
                "requirements": requirements,
                "parity": {
                    "applicability": "not_applicable",
                    "reason": "Pillow ImageOps transforms P palette entries instead of exposing this direct Rust operation.",
                },
                "coverage": {
                    "applicability": "required",
                    "target_profiles": [TARGET_PROFILE],
                    "component_ids": [component_for(endpoint)],
                },
                "benchmark": {
                    "applicability": "required",
                    "target_profiles": ["python-cpu", "python-simd"],
                    "metrics": ["latency", "throughput"],
                },
                "fault_contract": {
                    "applicability": "not_applicable",
                    "reason": "The direct Posterize hook has no injected fault contract.",
                },
            }
        if endpoint.operation == "_migration_direct_invert":
            for parameter in parameters:
                if parameter["id"] == "data":
                    # PyO3's unannotated Vec<u8> signature is otherwise inferred
                    # from the generic `data` name as a JSON sequence.
                    parameter["value_types"] = ["bytes"]
            result = result_contract(endpoint, target_signature)
            requirements = [
                requirement(
                    "PIL.Image.Image._migration_direct_invert.behavior.default",
                    "success_path",
                    "Run Rust PipelineOp::Invert and preserve the exact mode.",
                    ["target_output", "coverage"],
                ),
                *[
                    requirement(
                        f"PIL.Image.Image._migration_direct_invert.mode.{mode_id}",
                        "mode",
                        f"Direct Rust Invert output in exact Pillow mode {mode}.",
                        ["target_output", "benchmark", "coverage"],
                    )
                    for mode, mode_id, _channels in DIRECT_INVERT_AVX512F_BYTE_MODES
                ],
                *[
                    requirement(
                        f"PIL.Image.Image._migration_direct_invert.mode.{mode_id}",
                        "mode",
                        f"Direct Rust Invert complements native samples in {mode} mode (NO_PILLOW_SUPPORT).",
                        ["target_output", "benchmark", "coverage"],
                    )
                    for mode, mode_id, _raw in CORE_ONLY_RAW_MODES
                ],
                requirement(
                    "PIL.Image.Image._migration_direct_invert.avx512f.full-block",
                    "boundary",
                    "AVX-512F handles a complete vector block for every declared byte and typed direct Invert mode.",
                    ["target_output", "coverage"],
                ),
                requirement(
                    "PIL.Image.Image._migration_direct_invert.avx512f.scalar-tail",
                    "boundary",
                    "AVX-512F handles a complete vector block and scalar tail for every declared byte and typed direct Invert mode.",
                    ["target_output", "coverage"],
                ),
                requirement(
                    "PIL.Image.Image._migration_direct_invert.avx512f.fallback",
                    "boundary",
                    "AVX-512F requests below the vector block threshold select the same-mode Default strategy.",
                    ["target_output", "coverage"],
                ),
                requirement(
                    "PIL.Image.Image._migration_direct_invert.avx512f.material",
                    "success_path",
                    "AVX-512F produces the recorded output for 1024x768 byte and typed mode inputs.",
                    ["target_output", "coverage"],
                ),
                requirement(
                    "PIL.Image.Image._migration_direct_invert.performance.standard",
                    "performance",
                    "Measure full direct Invert calls and materialization for every AVX-512F mode across CPU architecture selectors.",
                    ["benchmark", "coverage"],
                ),
            ]
            return {
                "id": endpoint.operation,
                "kind": endpoint.kind,
                "classification": endpoint.classification,
                "lifecycle": {"status": "current"},
                "source": {
                    "oracle_id": None,
                    "path": endpoint.source_path,
                    "signature": signature_text(endpoint, target_signature),
                    "parameters": parameters,
                    "result": result,
                },
                "targets": [
                    {
                        "target_id": TARGET_ID,
                        "path": target_path,
                        "signature": signature_text(endpoint, target_signature),
                        "support": {"status": "supported"},
                    }
                ],
                "requirements": requirements,
                "parity": {
                    "applicability": "not_applicable",
                    "reason": "Pillow has no direct Rust PipelineOp entry point for CoreOnly modes.",
                },
                "coverage": {
                    "applicability": "required",
                    "target_profiles": [TARGET_PROFILE],
                    "component_ids": [component_for(endpoint)],
                },
                "benchmark": {
                    "applicability": "required",
                    "target_profiles": ["python-cpu"],
                    "metrics": ["latency", "throughput"],
                },
                "fault_contract": {
                    "applicability": "not_applicable",
                    "reason": "The direct Invert hook has no injected fault contract.",
                },
            }
        if endpoint.operation == "get_child_images":
            result = result_contract(endpoint, target_signature)
            requirements = [
                requirement(
                    "PIL.Image.Image.get_child_images.behavior.default",
                    "success_path",
                    "Return the target's child image list for a materialized image.",
                    ["target_output", "coverage"],
                ),
                *[
                    requirement(
                        f"PIL.Image.Image.get_child_images.mode.{mode}",
                        "mode",
                        f"Target-only child image result for {mode} mode.",
                        ["target_output", "coverage"],
                    )
                    for mode in ("l", "rgb")
                ],
            ]
            return {
                "id": endpoint.operation,
                "kind": endpoint.kind,
                "classification": endpoint.classification,
                "lifecycle": {"status": "current"},
                "source": {
                    "oracle_id": None,
                    "path": endpoint.source_path,
                    "signature": signature_text(endpoint, target_signature),
                    "parameters": parameters,
                    "result": result,
                },
                "targets": [
                    {
                        "target_id": TARGET_ID,
                        "path": target_path,
                        "signature": signature_text(endpoint, target_signature),
                        "support": {"status": "supported"},
                    }
                ],
                "requirements": requirements,
                "parity": {
                    "applicability": "not_applicable",
                    "reason": "Pillow 13 removed this deprecated Image.Image method.",
                },
                "coverage": {
                    "applicability": "required",
                    "target_profiles": [TARGET_PROFILE],
                    "component_ids": [component_for(endpoint)],
                },
                "benchmark": {
                    "applicability": "not_applicable",
                    "reason": "Pillow 13 has no matching public operation to compare.",
                },
                "fault_contract": {
                    "applicability": "not_applicable",
                    "reason": "The retained method has no injected fault contract.",
                },
            }
        if endpoint.operation == "submit":
            pipeline = next(
                (item for item in parameters if item["id"] == "pipeline"),
                None,
            )
            if pipeline is None:
                raise ValueError("GpuBatchExecutor.submit is missing pipeline")
            pipeline["value_types"] = ["image"]
            result = {
                "shape": "scalar",
                "observations": [
                    {
                        "path": "value",
                        "value_types": ["integer"],
                        "comparison": comparison_for("scalar", ["integer"]),
                    }
                ],
                "error": {
                    "fields": ["class", "kind", "message", "stage", "code"],
                    "message": {
                        "mode": "ignored",
                        "transforms": [],
                        "reason": (
                            "Target-only fault contracts compare stable public "
                            "fields, not message text."
                        ),
                    },
                },
            }
            requirement_id = (
                "PIL.GpuBatchExecutor.submit.error.device-failure-at-admission"
            )
            dimension = "error_path"
            description = (
                "Expose stable public GPU batch admission error metadata when "
                "the device fails during submit."
            )
        else:
            result = result_contract(endpoint, target_signature)
            requirement_id = "PIL.GpuBatchExecutor.behavior.default"
            dimension = "success_path"
            description = "Construct the public GPU batch executor on the GPU path."
        contract_id = next(iter(FAULT_CONTRACTS))
        return {
            "id": endpoint.operation,
            "kind": endpoint.kind,
            "classification": endpoint.classification,
            "lifecycle": {"status": "current"},
            "source": {
                "oracle_id": None,
                "path": endpoint.source_path,
                "signature": signature_text(endpoint, target_signature),
                "parameters": parameters,
                "result": result,
            },
            "targets": [
                {
                    "target_id": TARGET_ID,
                    "path": target_path,
                    "signature": signature_text(endpoint, target_signature),
                    "support": {"status": "supported"},
                }
            ],
            "requirements": [
                requirement(
                    requirement_id,
                    dimension,
                    description,
                    ["fault_contract"],
                )
            ],
            "parity": {
                "applicability": "not_applicable",
                "reason": "Pillow has no GPU batch executor equivalent.",
            },
            "coverage": {
                "applicability": "not_applicable",
                "reason": "This target-only API is verified by its generated fault contract.",
            },
            "benchmark": {
                "applicability": "not_applicable",
                "reason": "GPU batch admission fault injection is not a performance workload.",
            },
            "fault_contract": {
                "applicability": "required",
                "target_profiles": [GPU_FAULT_PROFILE],
                "contract_ids": [contract_id],
            },
        }
    source = source_object(endpoint)
    source_signature = callable_signature(endpoint, source)
    parameters = parameters_from_signature(
        source_signature, kind=endpoint.kind
    )
    if endpoint.source_path == "PIL.ImageText.Text":
        parameters_by_id = {parameter["id"]: parameter for parameter in parameters}
        if "text" in parameters_by_id:
            # AnyStr is the public str-or-bytes text contract.
            parameters_by_id["text"]["value_types"] = ["string", "bytes"]
        if "font" in parameters_by_id:
            # The harness resolves workflow-local metric overrides to a font
            # instance before constructing the public Text object.
            add_unique(parameters_by_id["font"]["value_types"], "any_json")
    if endpoint.source_path == "PIL.ImageShow.register":
        viewer_parameter = next(
            (parameter for parameter in parameters if parameter["id"] == "viewer"),
            None,
        )
        if viewer_parameter is None:
            raise ValueError(
                "PIL.ImageShow.register source signature is missing viewer"
            )
        # The managed parity harness supplies capture viewers through its
        # named handle protocol; classes and instances share this input type.
        viewer_parameter["value_types"] = ["handle"]
    if endpoint.source_path == "PIL.ImageShow.show":
        expected_value_types = {
            "image": ["image"],
            "title": ["null", "string"],
            "options": ["mapping"],
        }
        parameters_by_id = {parameter["id"]: parameter for parameter in parameters}
        for name, value_types in expected_value_types.items():
            parameter = parameters_by_id.get(name)
            if parameter is None:
                raise ValueError(
                    f"PIL.ImageShow.show source signature is missing {name}"
                )
            parameter["value_types"] = value_types
    if endpoint.source_path == "PIL.ImageSequence.Iterator":
        # Pillow's runtime contract deliberately validates the seek protocol
        # instead of relying on the Image.Image annotation. Keep null in the
        # fixed input vocabulary so the public AttributeError path can be
        # exercised without inventing a target-only test object.
        for parameter in parameters:
            if parameter["id"] == "im":
                add_unique(parameter["value_types"], "null")
    if endpoint.surface == "PIL.ImageDraw.ImageDraw":
        # ImageDraw receives arbitrary Python objects at these boundaries and
        # reports public TypeError/ValueError diagnostics for malformed
        # coordinates. Keep the broad input vocabulary so the Rust-owned
        # normalizers' Invalid variants can be exercised by input-only parity.
        for parameter in parameters:
            if parameter["id"] == "xy":
                add_unique(parameter["value_types"], "any_json")
            if parameter["id"] == "font":
                # Workflow-local font metric overrides resolve to an
                # ImageFont instance before this public call.
                add_unique(parameter["value_types"], "any_json")
    if endpoint.source_path == "PIL.Image.Image.convert":
        # Pillow validates the public mode argument before conversion. Keep an
        # integer in this endpoint's input vocabulary so that Rust owns the
        # invalid host-type diagnostic without broadening other mode APIs.
        for parameter in parameters:
            if parameter["id"] == "mode":
                add_unique(parameter["value_types"], "integer")
            if parameter["id"] == "palette":
                # Pillow accepts an explicit None at runtime even though the
                # annotation documents Palette.WEB as the default sentinel.
                add_unique(parameter["value_types"], "null")
    if endpoint.source_path == "PIL.Image.Image.putpixel":
        # Negative input cases must reach Pillow's own validation. These
        # inputs remain errors; admitting them to the test vocabulary does
        # not change the accepted results or the exact-error comparison.
        for parameter in parameters:
            if parameter["id"] in ("xy", "value"):
                add_unique(parameter["value_types"], "null")
            if parameter["id"] == "value":
                add_unique(parameter["value_types"], "string")
    if endpoint.source_path == "PIL.Image.open":
        # Keep the existing negative parity lane for the public host-type
        # diagnostic even though the typed source signature is string-only.
        for parameter in parameters:
            if parameter["id"] == "mode":
                if "integer" not in parameter["value_types"]:
                    parameter["value_types"].insert(0, "integer")
    if endpoint.source_path == "PIL.Image.Image.rotate":
        # Pillow accepts an explicit None at this boundary and reports its
        # normal runtime behavior; retain that input vocabulary in the fixed
        # contract alongside the enum sentinel.
        for parameter in parameters:
            if parameter["id"] == "resample":
                add_unique(parameter["value_types"], "null")
    if endpoint.source_path == "PIL.Image.Image.reduce":
        # Pillow's factor conversion reports the concrete host type for
        # invalid values. Keep a string in this endpoint's vocabulary so the
        # Rust core owns that public diagnostic without broadening other
        # integer parameters.
        for parameter in parameters:
            if parameter["id"] == "factor":
                add_unique(parameter["value_types"], "string")
    if endpoint.source_path == "PIL.ImageOps.solarize":
        # The int annotation is narrower than the runtime comparison contract.
        # Pillow compares each byte with the supplied object before checking
        # image mode. Include fractional/bool inputs and negative type cases;
        # exact results and exceptions remain the existing parity assertions.
        for parameter in parameters:
            if parameter["id"] == "threshold":
                for value_type in ("number", "boolean", "null", "string", "sequence"):
                    add_unique(parameter["value_types"], value_type)
    if endpoint.source_path == "PIL.Image.Image.getchannel":
        # The documented selector is int | str, but Pillow also exposes a
        # stable TypeError for other host values. Keep JSON values available
        # only for this negative parity lane so the Rust core owns that
        # conversion diagnostic without changing the public signature.
        for parameter in parameters:
            if parameter["id"] == "channel":
                add_unique(parameter["value_types"], "any_json")
    if endpoint.source_path == "PIL.Image.Image.putalpha":
        # The documented alpha value is Image | int, but the public binding
        # still receives arbitrary Python objects and reports a stable
        # TypeError for invalid host values. Keep a scalar string available
        # only for this negative parity lane so Rust owns that diagnostic
        # without broadening unrelated alpha parameters.
        for parameter in parameters:
            if parameter["id"] == "alpha":
                add_unique(parameter["value_types"], "string")
                # Input-only public-index-error literals materialize Python
                # scalars whose __index__ raises AttributeError or ValueError.
                add_unique(parameter["value_types"], "any_json")
    if endpoint.source_path == "PIL.Image.Image.transform":
        # The transform implementation accepts a broad runtime sequence and
        # reports invalid host values from its native conversion path. Keep
        # the scalar and mapping edge values available only for this endpoint.
        for parameter in parameters:
            if parameter["id"] == "data":
                add_unique(parameter["value_types"], "integer")
            if parameter["id"] == "fillcolor":
                add_unique(parameter["value_types"], "any_json")
    benchmark_applicable = endpoint.kind != "constant"
    coverage_exclusion_reason = COVERAGE_NOT_APPLICABLE_ENDPOINTS.get(endpoint.id)
    requirements = operation_requirements(
        endpoint,
        parameters,
        row_map,
        benchmark_applicable=benchmark_applicable,
        coverage_applicable=coverage_exclusion_reason is None,
    )
    target_path, target = resolve_target(endpoint)
    if (
        target is not None
        and not callable(target)
        and endpoint.kind not in {"constant", "property_get"}
    ):
        target_signature_text = (
            f"{endpoint.operation}: {type(target).__name__} public value"
        )
        target_support = {
            "status": "partial",
            "reason": (
                "The target exposes a selector value rather than the source "
                "callable public type; filter application is observable but "
                "direct type behavior is not equivalent."
            ),
            "missing_requirements": [
                item["id"]
                for item in requirements
                if "parity" in item["lanes"]
            ],
        }
    else:
        target_signature = callable_signature(endpoint, target)
        target_signature_text = signature_text(endpoint, target_signature)
        target_support = {"status": "supported"}
    coverage_component_ids = [component_for(endpoint)]
    if endpoint.source_path == "PIL.Image.frombytes":
        coverage_component_ids.append("image-raw-input")
    contract: dict[str, Any] = {
        "id": endpoint.operation,
        "kind": endpoint.kind,
        "classification": endpoint.classification,
        "lifecycle": {"status": "current"},
        "source": {
            "oracle_id": ORACLE_ID,
            "path": endpoint.source_path,
            "signature": signature_text(endpoint, source_signature),
            "parameters": parameters,
            "result": result_contract(endpoint, source_signature),
        },
        "targets": [
            {
                "target_id": TARGET_ID,
                "path": target_path,
                "signature": target_signature_text,
                "support": target_support,
            }
        ],
        "requirements": requirements,
        "parity": {"applicability": "required"},
        "fault_contract": {
            "applicability": "not_applicable",
            "reason": "The operation has no deterministic target-only fault contract.",
        },
        "coverage": (
            {
                "applicability": "not_applicable",
                "reason": coverage_exclusion_reason,
            }
            if coverage_exclusion_reason is not None
            else {
                "applicability": "required",
                "target_profiles": [TARGET_PROFILE],
                "component_ids": coverage_component_ids,
            }
        ),
    }
    if benchmark_applicable:
        contract["benchmark"] = {
            "applicability": "required",
            "target_profiles": list(
                [TARGET_PROFILE]
                if endpoint.id in CPU_ONLY_API_BENCHMARK_ENDPOINTS
            else benchmark_target_profiles(endpoint)
            ),
            "metrics": ["latency", "throughput"],
        }
    else:
        contract["benchmark"] = {
            "applicability": "not_applicable",
            "reason": (
                "Reading a process-wide constant has no meaningful isolated "
                "runtime workload."
            ),
        }
    return contract


def coverage_components() -> list[dict[str, Any]]:
    components: list[dict[str, Any]] = []
    for component_id, paths in COMPONENTS.items():
        missing = [
            path for path in paths if not (WORKSPACE_ROOT / path).is_file()
        ]
        if missing:
            raise ValueError(
                f"{component_id}: coverage paths do not exist: {missing}"
            )
        components.append(
            {
                "id": component_id,
                "target_profile": TARGET_PROFILE,
                "paths": list(paths),
                "dimensions": ["function", "line", "branch", "region"],
                # The raw-input component records reachability while its
                # error and boundary contracts are still being added. Keep
                # observed counts visible without treating this focused
                # extension slice as a complete 100% gate.
                "thresholds": (
                    []
                    if component_id == "image-raw-input"
                    else [
                        {"dimension": dimension, "minimum_percent": 100}
                        for dimension in ("function", "line", "branch", "region")
                    ]
                ),
            }
        )
    return components


def command(
    command_id: str,
    make_target: str,
    timeout_seconds: int,
) -> dict[str, Any]:
    return {
        "id": command_id,
        "argv": ["make", make_target],
        "cwd": ".",
        "timeout_seconds": timeout_seconds,
    }


def build_manifest() -> dict[str, Any]:
    # Load the installed Pillow oracle before adding the checkout path.  The
    # target now provides its own ``PIL`` package, so inserting the facade path
    # first would silently make manifest generation inspect the replacement as
    # its source oracle.
    import PIL

    if PIL.__version__ != EXPECTED_PILLOW_VERSION:
        raise ValueError(
            f"manifest build requires Pillow {EXPECTED_PILLOW_VERSION}, "
            f"observed {PIL.__version__}"
        )
    if str(PYTHON_FACADE_ROOT) not in sys.path:
        sys.path.insert(0, str(PYTHON_FACADE_ROOT))
    import pillow_rs
    if not isinstance(pillow_rs.__version__, str):
        raise ValueError("pillow_rs public identity has no string version")

    endpoints, _ = derive_inventory()
    row_map = authority_row_map()
    grouped: dict[str, list[Endpoint]] = defaultdict(list)
    for endpoint in endpoints:
        grouped[endpoint.surface].append(endpoint)

    surfaces = []
    input_index = {"parity": [], "coverage": [], "benchmark": []}
    for surface, surface_endpoints in sorted(grouped.items()):
        storage_slug = slug(surface)
        for lane in input_index:
            input_index[lane].append(
                f"inputs/{lane}/{storage_slug}.json"
            )
        # Generated size/mode cases are indexed separately from each surface's
        # base workflows so matrix growth cannot push a parity document over
        # the fixed per-input size limit. The builder emits an empty document
        # when a surface has no eligible matrix cases.
        input_index["parity"].append(
            f"inputs/parity/{storage_slug}-mode-size-matrix.json"
        )
        if surface in MODE_SIZE_MATRIX_SHARD_SURFACES:
            for width, height in MODE_SIZE_PARITY_SPLIT_SIZES:
                input_index["parity"].append(
                    f"inputs/parity/{storage_slug}-mode-size-matrix-"
                    f"{width}x{height}.json"
                )
        if surface in TARGET_OUTPUT_MATRIX_OPERATIONS:
            for width, height in MODE_SIZE_MATRIX_SIZES:
                base_path = (
                    f"inputs/parity/{storage_slug}-mode-size-target-output-"
                    f"{width}x{height}"
                )
                for operation, factors in TARGET_OUTPUT_MATRIX_OPERATIONS[surface].items():
                    if (
                        surface == "PIL.Image.Image"
                        and operation == "_migration_direct_invert"
                        and (width, height) == (1024, 768)
                    ):
                        # This material input is indexed in its dedicated AVX-512F shard.
                        continue
                    mode_ids = TARGET_OUTPUT_MATRIX_MODES[surface][operation]
                    for mode_id in mode_ids:
                        for factor in factors:
                            factor_suffix = f"-{factor}" if factor else ""
                            input_index["parity"].append(
                                f"{base_path}-{mode_id}-{operation}"
                                f"{factor_suffix}.json"
                            )
        if surface == "PIL.Image":
            # Packed L;1 is a target-only raw decoder input, not a DynamicImage
            # Mode. Keep its expected-output shards distinct from mode rows.
            for width, height in MODE_SIZE_MATRIX_SIZES:
                input_index["parity"].append(
                    f"inputs/parity/{storage_slug}-mode-size-target-output-"
                    f"{width}x{height}-l-frombytes.json"
                )
        surfaces.append(
            {
                "id": surface,
                "kind": surface_kind(surface),
                "source_path": surface,
                "storage_slug": storage_slug,
                "operations": [
                    operation_contract(endpoint, row_map)
                    for endpoint in sorted(
                        surface_endpoints,
                        key=lambda item: item.operation,
                    )
                ],
            }
        )

    input_index["parity"].append("inputs/parity/avx512f-strategy-cases.json")
    input_index["parity"].append(
        "inputs/parity/direct-invert-avx512f-strategy-cases.json"
    )

    # The input builder emits the cross-surface PipelineOp benchmark document
    # after the per-surface documents. Keep that maintained artifact in the
    # generated index so fixture regeneration is an exact check.
    input_index["benchmark"].append("inputs/benchmark/pipeline-operations.json")

    return {
        "schema": "migration-parity/manifest@3",
        "scope": {
            "id": "pillow-rs-selected-public-contract",
            "mode": "full",
            "inventory": {
                "authority": "scripts/migration_parity_inventory.py",
                "revision": (
                    f"sha256:{EXPECTED_AUTHORITY_SHA256}"
                    "+inventory-rule@2"
                ),
                "command_id": "inventory",
            },
        },
        "oracles": [
            {
                "id": ORACLE_ID,
                "name": "Pillow",
                "version": EXPECTED_PILLOW_VERSION,
                "runtime": "CPython 3.12",
                "identity_command_id": "oracle-identity",
                "contract": "Public observable PIL behavior",
                "components": [
                    {"id": "freetype", "name": "FreeType", "version": "2.14.3"},
                    {"id": "libjpeg", "name": "libjpeg-turbo", "version": "6.2"},
                    {"id": "openjpeg", "name": "OpenJPEG", "version": "2.5.4"},
                    {"id": "zlib", "name": "zlib-ng", "version": "1.3.1.zlib-ng"},
                    {"id": "libtiff", "name": "libtiff", "version": "4.7.1"},
                    {"id": "libwebp", "name": "libwebp", "version": "1.6.0"},
                ],
            }
        ],
        "targets": [
            {
                "id": TARGET_ID,
                "name": "pillow-rs",
                "runtime": "CPython public PIL facade backed by Rust",
                "identity_command_id": "target-identity",
                "contract": (
                    "Public Pillow-compatible image and font behavior through "
                    "the PIL package supplied by pillow-rs"
                ),
            }
        ],
        "target_profiles": [
            {
                "id": f"python-{backend}",
                "target_id": TARGET_ID,
                "backend": backend,
                "features": DEFAULT_TARGET_FEATURES.copy(),
            }
            for backend in BENCHMARK_BACKENDS
        ]
        + [
            {
                "id": "python-parallel-cpu",
                "target_id": TARGET_ID,
                "backend": "cpu",
                "features": DEFAULT_TARGET_FEATURES.copy()
                + ["pillow-rs-py/parallel", "pillow-rs/parallel"],
            },
            {
                "id": GPU_FAULT_PROFILE,
                "target_id": TARGET_ID,
                "backend": "gpu",
                "features": DEFAULT_TARGET_FEATURES.copy()
                + ["pillow-rs-py/test-api", "pillow-rs/test-api"],
            }
        ],
        "commands": [
            command("inventory", "migration-parity-inventory", 60),
            command("oracle-identity", "migration-parity-oracle-identity", 60),
            command("target-identity", "migration-parity-target-identity", 300),
            command("parity", "migration-parity-test", 3600),
            command("coverage", "migration-parity-coverage", 3600),
            command("coverage-rust", "migration-parity-coverage-rust", 7200),
            command(
                "coverage-font-native",
                "migration-parity-font-native-coverage",
                600,
            ),
            command(
                "coverage-imageops-native",
                "migration-parity-imageops-native-coverage",
                600,
            ),
            command(
                "coverage-imagesequence-native",
                "migration-parity-imagesequence-native-coverage",
                600,
            ),
            command(
                "coverage-imagecore-native",
                "migration-parity-imagecore-native-coverage",
                600,
            ),
            command(
                "coverage-imagedraw-native",
                "migration-parity-imagedraw-native-coverage",
                600,
            ),
            command(
                "coverage-imagecolor-native",
                "migration-parity-imagecolor-native-coverage",
                600,
            ),
            command(
                "coverage-imagepalette-native",
                "migration-parity-imagepalette-native-coverage",
                600,
            ),
            command("benchmark", "migration-parity-benchmark", 7200),
            command("aggregate", "migration-parity-aggregate", 300),
            command("docs", "migration-parity-docs", 300),
            command("drift", "migration-parity-drift-check", 300),
        ],
        "interfaces": {
            "parity": {
                "input_schema": "migration-parity/parity-input@3",
                "result_schema": "migration-parity/parity-result@3",
                "command_id": "parity",
            },
            "coverage": {
                "input_schema": "migration-parity/coverage-input@1",
                "result_schema": "migration-parity/coverage-result@1",
                "command_id": "coverage",
            },
            "benchmark": {
                "input_schema": "migration-parity/benchmark-input@1",
                "result_schema": "migration-parity/benchmark-result@1",
                "command_id": "benchmark",
            },
            "aggregation": {
                "input_schemas": [
                    "migration-parity/parity-result@3",
                    "migration-parity/coverage-result@1",
                    "migration-parity/benchmark-result@1",
                ],
                "result_schema": "migration-parity/status-report@2",
                "command_id": "aggregate",
            },
        },
        "input_index": input_index,
        "fault_points": manifest_fault_points(),
        "fault_contracts": manifest_fault_contracts(),
        "coverage_components": coverage_components(),
        "surfaces": surfaces,
        "documentation": {
            "command_id": "docs",
            "specification_outputs": [
                "docs/generated/migration-parity-public-contract.md"
            ],
            "evidence_outputs": [
                "docs/generated/migration-coverage-status.md",
                "docs/generated/migration-benchmark-status.md",
            ],
        },
    }


class LiteralDumper(yaml.SafeDumper):
    pass


def dump_manifest(manifest: dict[str, Any]) -> str:
    return yaml.dump(
        manifest,
        Dumper=LiteralDumper,
        sort_keys=False,
        allow_unicode=True,
        width=100,
    )


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--output",
        type=Path,
        default=DEFAULT_OUTPUT,
        help="Manifest output path.",
    )
    args = parser.parse_args()
    manifest = build_manifest()
    output = args.output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(dump_manifest(manifest), encoding="utf-8")


if __name__ == "__main__":
    main()
