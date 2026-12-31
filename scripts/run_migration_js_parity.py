#!/usr/bin/env python3
"""Run the public migration-parity workflows through the JS/WASM facade.

The active workflow documents are shared with the Python lane. Every selected
case is read from PostgreSQL in a page of at most 100 and sent to JavaScript,
including cases whose values or operations are not yet implemented by the
current wasm-bindgen API. Those cases must still produce a completed workflow
result (normally a structured public target error), so the execution
denominator is honest. Raw outcomes remain transient; compact success counts
and failed-case errors are retained for completed run windows.

Pillow remains the oracle: every selected case is executed by the existing
source adapter and by one selected WASM host, then compared with the
canonical parity comparison policy. PostgreSQL stores immutable inputs and
compact completed-run summaries.
The Node and browser hosts use the same
workflow adapter and the same input payload.  Browser WebGPU capability is
reported separately; a capability probe is not counted as a shader dispatch.
"""

from __future__ import annotations

import argparse
import base64
import collections
import copy
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import selectors
import subprocess
import struct
import sys
from typing import Any, Callable

try:
    from run_migration_parity import (
        builtin_asset_sha256,
        build_operation_index,
        compare_case,
        case_ids_from_stdin,
        classify_pipeline_case,
        comparison_policy,
        load_manifest,
        open_postgres_snapshot,
        failure_record,
        comparison_failure_record,
        receipt_is_meaningful,
        receipt_terminal_complete,
        kill_process_group,
        process_group_options,
        reject_parity_file_outputs,
        run_side_subprocess,
    )
except ModuleNotFoundError:  # imported as ``scripts.run_migration_js_parity``
    from scripts.run_migration_parity import (
        builtin_asset_sha256,
        build_operation_index,
        compare_case,
        case_ids_from_stdin,
        classify_pipeline_case,
        comparison_policy,
        load_manifest,
        open_postgres_snapshot,
        failure_record,
        comparison_failure_record,
        receipt_is_meaningful,
        receipt_terminal_complete,
        kill_process_group,
        process_group_options,
        reject_parity_file_outputs,
        run_side_subprocess,
    )


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_MANIFEST = ROOT / "pillow-rs" / "tests" / "fixtures" / "manifest.yaml"
NODE_RUNNER = ROOT / "pillow-rs-js" / "scripts" / "run_parity.mjs"
BROWSER_RUNNER = ROOT / "pillow-rs-js" / "scripts" / "run_browser_parity.mjs"


IMAGE_METHODS = {
    "alpha_composite",
    "apply_transparency",
    "box_blur",
    "close",
    "convert",
    "copy",
    "crop",
    "draft",
    "effect_spread",
    "entropy",
    "filter",
    "gaussian_blur",
    "getbands",
    "getbbox",
    "getchannel",
    "getcolors",
    "getdata",
    "getextrema",
    "getpalette",
    "getprojection",
    "get_flattened_data",
    "histogram",
    "load",
    "max_filter",
    "median_filter",
    "min_filter",
    "mode_filter",
    "point",
    "putalpha",
    "putdata",
    "putpalette",
    "putpixel",
    "quantize",
    "reduce",
    "remap_palette",
    "resize",
    "rotate",
    "show",
    "split",
    "thumbnail",
    "tobitmap",
    "tobytes",
    "transform",
    "transpose",
    "unsharp_mask",
    "verify",
}
IMAGE_PROPERTIES = {"height", "info", "mode", "size", "width"}
CHOPS_METHODS = {
    "add",
    "add_modulo",
    "blend",
    "composite",
    "constant",
    "darker",
    "difference",
    "duplicate",
    "hard_light",
    "invert",
    "lighter",
    "logical_and",
    "logical_or",
    "logical_xor",
    "multiply",
    "offset",
    "overlay",
    "screen",
    "soft_light",
    "subtract",
    "subtract_modulo",
}
OPS_METHODS = {
    "autocontrast",
    "contain",
    "cover",
    "crop",
    "equalize",
    "expand",
    "fit",
    "flip",
    "grayscale",
    "invert",
    "mirror",
    "pad",
    "posterize",
    "scale",
    "solarize",
}
DRAW_METHODS = {
    "arc",
    "chord",
    "circle",
    "ellipse",
    "line",
    "pieslice",
    "point",
    "polygon",
    "rectangle",
    "rounded_rectangle",
}
IMAGE_FUNCTIONS = {"blend", "composite", "merge"}
# Static operations with concrete dispatch in the shared WASM workflow.
IMAGE_STATIC_OPERATIONS = {
    "new",
    "open",
    "fromarray",
    "frombuffer",
    "frombytes",
    "alpha_composite",
    "effect_mandelbrot",
    "effect_noise",
    "eval",
    "linear_gradient",
    "radial_gradient",
    *IMAGE_FUNCTIONS,
}

# These operations consume the process-global Darwin-compatible RNG in the
# Rust core.  Restarting the JS host between ordinary chunks resets that
# state, so workflows containing either operation must be replayed together in
# one host process.  Other workflows do not consume this RNG and can remain
# chunked for failure isolation.
PROCESS_GLOBAL_STATE_OPS = {
    ("PIL.Image", "effect_noise"),
    ("PIL.Image.Image", "effect_spread"),
}


def case_digest(cases: list[dict[str, Any]]) -> str:
    ids = sorted(case["case_id"] for case in cases)
    return hashlib.sha256(("\n".join(ids) + "\n").encode()).hexdigest()


def uses_process_global_state(case: dict[str, Any]) -> bool:
    return any(
        (step["surface"], step["operation"]) in PROCESS_GLOBAL_STATE_OPS
        for step in case.get("steps", [])
    )


def plain_json(value: Any) -> bool:
    """Return whether a literal has no host protocol or callable semantics."""

    if value is None or isinstance(value, (bool, int, float, str)):
        return True
    if isinstance(value, list):
        return all(plain_json(item) for item in value)
    return False


def literal_value(descriptor: dict[str, Any]) -> Any:
    return descriptor.get("value") if descriptor.get("kind") == "literal" else None


def js_json_value(value: Any) -> Any:
    """Encode non-finite public numbers without relying on non-JSON tokens."""

    if isinstance(value, float) and not math.isfinite(value):
        return {
            "__pillow_rs_nonfinite_number__": (
                "NaN" if math.isnan(value) else "Infinity" if value > 0 else "-Infinity"
            )
        }
    if isinstance(value, list):
        return [js_json_value(item) for item in value]
    if isinstance(value, dict):
        return {key: js_json_value(item) for key, item in value.items()}
    return value


def python_numeric_js_value(value: Any) -> Any:
    """Preserve Python numeric types that JSON/JavaScript would otherwise erase.

    The target adapter needs numeric type identity for parameters whose Python
    contract distinguishes integers from floats. Encoding remains limited to
    those declared parameter inputs, so ordinary JavaScript numbers keep their
    established host representation.
    """

    if isinstance(value, bool):
        return value
    if isinstance(value, int) and abs(value) > (1 << 53) - 1:
        return {"__pillow_rs_python_int__": str(value)}
    if isinstance(value, float):
        if math.isnan(value):
            encoded = "NaN"
        elif math.isinf(value):
            encoded = "Infinity" if value > 0 else "-Infinity"
        else:
            encoded = repr(value)
        return {"__pillow_rs_python_float__": encoded}
    if isinstance(value, list):
        return [python_numeric_js_value(item) for item in value]
    if isinstance(value, dict):
        return {key: python_numeric_js_value(item) for key, item in value.items()}
    return value


def typed_putpixel_cases(cases: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Tag numeric literals only where Python putpixel's type checks need them."""

    prepared = copy.deepcopy(cases)
    for case in prepared:
        for step in case.get("steps", []):
            if step.get("surface") != "PIL.Image.Image" or step.get("operation") != "putpixel":
                continue
            for name in ("xy", "value"):
                descriptor = step.get("arguments", {}).get(name)
                if isinstance(descriptor, dict) and descriptor.get("kind") == "literal":
                    descriptor["value"] = python_numeric_js_value(
                        descriptor.get("value")
                    )
    return prepared


def typed_imagechops_offset_cases(
    cases: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    """Retain Python integer/float identity for ImageChops offset inputs."""

    prepared = copy.deepcopy(cases)
    for case in prepared:
        for step in case.get("steps", []):
            if (
                step.get("surface") != "PIL.ImageChops"
                or step.get("operation") not in {"add", "subtract"}
            ):
                continue
            descriptor = step.get("arguments", {}).get("offset")
            if (
                isinstance(descriptor, dict)
                and descriptor.get("kind") == "literal"
            ):
                descriptor["value"] = python_numeric_js_value(
                    descriptor.get("value")
                )
    return prepared


def typed_image_transform_fill_cases(cases: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Preserve Python integer/float identity for Image.transform fill colors."""

    prepared = copy.deepcopy(cases)
    for case in prepared:
        for step in case.get("steps", []):
            if (
                step.get("surface") != "PIL.Image.Image"
                or step.get("operation") != "transform"
            ):
                continue
            descriptor = step.get("arguments", {}).get("fillcolor")
            if isinstance(descriptor, dict) and descriptor.get("kind") == "literal":
                descriptor["value"] = python_numeric_js_value(
                    descriptor.get("value")
                )
    return prepared


def decode_js_result(value: Any) -> Any:
    """Restore tagged floating-point results after JSON transport."""

    if isinstance(value, dict):
        if set(value) == {"__pillow_rs_float_result__"}:
            return float(value["__pillow_rs_float_result__"])
        if set(value) == {"__pillow_rs_nan_payload_result__"}:
            encoded = value["__pillow_rs_nan_payload_result__"]
            if not isinstance(encoded, str) or len(encoded) != 16:
                raise ValueError("JavaScript NaN payload marker must contain 16 hex digits")
            try:
                bits = int(encoded, 16)
            except (TypeError, ValueError) as error:
                raise ValueError("invalid JavaScript NaN payload bits") from error
            exponent = bits & 0x7FF0000000000000
            mantissa = bits & 0x000FFFFFFFFFFFFF
            if (
                format(bits, "016x") != encoded.lower()
                or exponent != 0x7FF0000000000000
                or mantissa == 0
            ):
                raise ValueError("JavaScript NaN payload marker is not a binary64 NaN")
            return {"$float64_bits": encoded.lower()}
        if set(value) == {"__pillow_rs_nonfinite_result__"}:
            marker = value["__pillow_rs_nonfinite_result__"]
            if marker not in {"NaN", "Infinity", "-Infinity"}:
                raise ValueError(f"unknown JS non-finite result marker: {marker!r}")
            bits = {
                "NaN": "7ff8000000000000",
                "Infinity": "7ff0000000000000",
                "-Infinity": "fff0000000000000",
            }[marker]
            return {"$float64_bits": bits}
        return {key: decode_js_result(item) for key, item in value.items()}
    if isinstance(value, list):
        return [decode_js_result(item) for item in value]
    return value


def normalize_js_observable(
    value: Any, *, preserve_nan_payload: bool = False
) -> Any:
    """Normalize non-finite values unless the comparison requires NaN bits."""

    if isinstance(value, dict):
        if set(value) == {"$float64_bits"}:
            try:
                bits = int(value["$float64_bits"], 16)
            except (TypeError, ValueError):
                return value
            exponent = bits & 0x7FF0000000000000
            mantissa = bits & 0x000FFFFFFFFFFFFF
            if exponent == 0x7FF0000000000000:
                if mantissa:
                    return (
                        value
                        if preserve_nan_payload
                        else {"$float64_special": "NaN"}
                    )
                return {
                    "$float64_special": "-Infinity"
                    if bits & 0x8000000000000000
                    else "Infinity"
                }
        if set(value) == {"$float64_special"} and value["$float64_special"] in {
            "NaN",
            "Infinity",
            "-Infinity",
        }:
            return value
        return {
            key: normalize_js_observable(
                item, preserve_nan_payload=preserve_nan_payload
            )
            for key, item in value.items()
        }
    if isinstance(value, list):
        return [
            normalize_js_observable(
                item, preserve_nan_payload=preserve_nan_payload
            )
            for item in value
        ]
    if isinstance(value, float):
        if math.isnan(value):
            if preserve_nan_payload:
                return {"$float64_bits": struct.pack(">d", value).hex()}
            return {"$float64_special": "NaN"}
        if math.isinf(value):
            return {"$float64_special": "Infinity" if value > 0 else "-Infinity"}
    return value


def normalize_js_workflow(
    case: dict[str, Any],
    workflow: dict[str, Any],
    operation_index: dict[tuple[str, str], dict[str, Any]],
) -> dict[str, Any]:
    """Apply the case's NaN policy to JS results before parity comparison."""

    normalized = copy.deepcopy(workflow)
    observations = {
        item["step_id"]: item
        for item in normalized.get("observations", [])
        if isinstance(item, dict) and isinstance(item.get("step_id"), str)
    }
    for step in case.get("steps", []):
        observation = observations.get(step["step_id"])
        if observation is None or "value" not in observation:
            continue
        policy = comparison_policy(operation_index, step, case)
        preserve_nan_payload = policy.get("kind", "exact") in {
            "exact",
            "ordered",
            "unordered",
        }
        observation["value"] = normalize_js_observable(
            observation["value"], preserve_nan_payload=preserve_nan_payload
        )
    return normalized


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def js_asset_payload(
    cases: list[dict[str, Any]],
) -> tuple[list[dict[str, Any]], dict[str, dict[str, Any]]]:
    """Embed input assets for the JS hosts without embedding oracle outputs.

    PostgreSQL pages carry referenced asset bytes with each case. The host
    adapter transports those bytes (or an explicit protocol marker) without
    reopening fixture files. Asset IDs are shared by generated cases;
    duplicate definitions must remain byte-for-byte identical.
    """

    payload: dict[str, dict[str, Any]] = {}
    target_cases: list[dict[str, Any]] = []
    def add(asset_id: str, value: dict[str, Any]) -> None:
        existing = payload.get(asset_id)
        if existing is not None and existing != value:
            raise ValueError(f"asset id has conflicting JS payloads: {asset_id}")
        payload[asset_id] = value

    for case in cases:
        stored_assets = case.get("_parity_asset_contents")
        auxiliary_assets = case.get("_parity_auxiliary_asset_contents", {})
        if not isinstance(stored_assets, dict) or not isinstance(auxiliary_assets, dict):
            raise ValueError("JS/WASM parity requires PostgreSQL-resolved asset bytes")

        # Asset IDs are only unique within a workflow.  The shared JS
        # envelope is batch-scoped, so two unrelated workflows may both use
        # names such as ``image-asset`` for different bytes.  Give each
        # workflow a private transport key and rewrite only the descriptors
        # sent to the JS host.  The source case and its identity remain
        # untouched, so this is transport normalization rather than a fixture
        # change.
        target_case = copy.deepcopy(case)
        asset_ids: dict[str, str] = {}
        rewritten_assets: list[dict[str, Any]] = []
        for asset in case.get("assets", []):
            source_id = asset["id"]
            transport_id = f"{case['case_id']}::{source_id}"
            asset_ids[source_id] = transport_id
            rewritten_asset = dict(asset)
            rewritten_asset["id"] = transport_id
            rewritten_assets.append(rewritten_asset)
        target_case["assets"] = rewritten_assets

        # Pillow treats a bytes object passed as Image.open(fp) as a
        # filesystem path, while the same bytes passed to decoder/data
        # parameters are an in-memory buffer. Preserve that distinction in
        # the JS transport without changing the public fixture.
        open_fp_asset_ids = {
            step["arguments"]["fp"]["asset_id"]
            for step in case.get("steps", [])
            if step.get("surface") == "PIL.Image"
            and step.get("operation") == "open"
            and isinstance(step.get("arguments", {}).get("fp"), dict)
            and step["arguments"]["fp"].get("kind") == "asset"
        }

        def rewrite_descriptor(value: Any) -> Any:
            if isinstance(value, dict):
                if value.get("kind") == "asset":
                    rewritten = dict(value)
                    asset_id = value.get("asset_id")
                    if asset_id in asset_ids:
                        rewritten["asset_id"] = asset_ids[asset_id]
                    return rewritten
                return {key: rewrite_descriptor(item) for key, item in value.items()}
            if isinstance(value, list):
                return [rewrite_descriptor(item) for item in value]
            return value

        target_case["steps"] = rewrite_descriptor(target_case.get("steps", []))
        target_cases.append(target_case)

        for asset in case.get("assets", []):
            source_id = asset["id"]
            asset_id = asset_ids[source_id]
            kind = asset["kind"]
            if kind == "inline":
                if asset.get("encoding") != "base64":
                    raise ValueError(f"unsupported inline encoding: {asset_id}")
                add(
                    asset_id,
                    {
                        # AssetStore materializes inline encoded images before
                        # passing them to Image.open; transport those as image
                        # bytes so the JS facade decodes them.  Non-image
                        # inline bytes remain Python ``bytes`` path inputs.
                        "kind": (
                            "path-bytes"
                            if source_id in open_fp_asset_ids
                            and not asset.get("media_type", "").startswith("image/")
                            else "bytes"
                        ),
                        "data_base64": asset["data"],
                        "media_type": asset.get("media_type"),
                    },
                )
            elif kind == "ref_bytes":
                encoded = stored_assets.get(source_id)
                if not isinstance(encoded, str):
                    raise ValueError(f"PostgreSQL omitted JS input asset: {source_id}")
                add(
                    asset_id,
                    {
                        "kind": (
                            "path-bytes"
                            if source_id in open_fp_asset_ids
                            and not asset.get("media_type", "").startswith("image/")
                            else "bytes"
                        ),
                        "data_base64": encoded,
                        "media_type": asset.get("media_type"),
                    },
                )
            elif kind == "ref":
                encoded = stored_assets.get(source_id)
                if not isinstance(encoded, str):
                    raise ValueError(f"PostgreSQL omitted JS input asset: {source_id}")
                if asset.get("media_type") == "application/x-pilfont":
                    glyph_id = f"__pillow_rs_support__/{source_id}/glyph"
                    glyph_encoded = auxiliary_assets.get(glyph_id)
                    if not isinstance(glyph_encoded, str):
                        raise ValueError(
                            f"PostgreSQL omitted PILfont glyph input: {source_id}"
                        )
                    add(
                        asset_id,
                        {
                            "kind": "pilfont",
                            "metrics_base64": encoded,
                            "glyph_base64": glyph_encoded,
                        },
                    )
                else:
                    add(
                        asset_id,
                        {
                            "kind": "bytes",
                            "data_base64": encoded,
                            "media_type": asset.get("media_type"),
                        },
                    )
            elif kind == "missing":
                add(asset_id, {"kind": "missing", "path": asset.get("path")})
            elif kind == "builtin":
                name = asset.get("name")
                if isinstance(name, str) and builtin_asset_sha256(name) is not None:
                    encoded = stored_assets.get(source_id)
                    if not isinstance(encoded, str):
                        raise ValueError(
                            f"PostgreSQL omitted JS built-in input asset: {source_id}"
                        )
                    add(
                        asset_id,
                        {
                            "kind": "bytes",
                            "data_base64": encoded,
                        },
                    )
                elif name in {
                    "identity-callable",
                    "clamp-shift-callable",
                    "point-affine-shift-callable",
                    "point-affine-scale-callable",
                    "point-byte-float-callable",
                    "color3dlut-generate-identity",
                    "color3dlut-transform-identity",
                    "color3dlut-transform-rgba",
                    "color3dlut-short-result",
                }:
                    add(asset_id, {"kind": "callable", "name": name})
                elif name in {"font-byte-stream", "in-memory-byte-stream"}:
                    add(asset_id, {"kind": "bytes", "data_base64": ""})
                elif name in {
                    "temporary-output-path",
                    "temporary-output-no-extension-path",
                    "read-only-directory",
                }:
                    add(asset_id, {"kind": "path", "name": name})
                else:
                    raise ValueError(f"unsupported JS builtin asset: {name}")
            else:
                raise ValueError(f"unsupported JS asset kind: {kind}")
    return target_cases, payload


def integer_sequence(value: Any, length: int | None = None) -> bool:
    return (
        isinstance(value, list)
        and (length is None or len(value) == length)
        and all(type(item) is int for item in value)
    )


def compatible_case(
    case: dict[str, Any],
    operation_index: dict[tuple[str, str], dict[str, Any]],
) -> str | None:
    """Return a stable diagnostic hint, or ``None`` when no hint applies."""

    for step in case.get("steps", []):
        key = (step["surface"], step["operation"])
        if key not in operation_index:
            return "unknown-manifest-operation"
        surface, operation = key
        if surface == "PIL.Image.Image":
            if operation in IMAGE_PROPERTIES:
                pass
            elif operation not in IMAGE_METHODS:
                return f"image-method-not-exported:{operation}"
        elif surface == "PIL.ImageDraw.ImageDraw":
            if operation not in DRAW_METHODS:
                return f"draw-method-not-exported:{operation}"
        elif surface == "PIL.ImageChops":
            if operation not in CHOPS_METHODS:
                return f"chops-method-not-exported:{operation}"
        elif surface == "PIL.ImageOps":
            if operation not in OPS_METHODS:
                return f"imageops-method-not-exported:{operation}"
        elif surface == "PIL.Image" and operation in IMAGE_STATIC_OPERATIONS:
            pass
        elif surface == "PIL.ImageDraw" and operation == "Draw":
            pass
        elif surface == "PIL.ImageShow" and operation in {"register", "show"}:
            pass
        else:
            return f"surface-not-exported:{surface}.{operation}"

        descriptors = list(step.get("arguments", {}).items())
        if step.get("receiver") is not None:
            descriptors.append((None, step["receiver"]))
        for argument_name, descriptor in descriptors:
            if descriptor["kind"] in {"binding", "bindings"}:
                continue
            if descriptor["kind"] == "asset":
                # Assets are transported by ``js_asset_payload`` and are part
                # of the same public input workflow.  They are not pending.
                continue
            if (
                surface == "PIL.ImageShow"
                and operation == "register"
                and argument_name == "viewer"
                and descriptor["kind"] == "literal"
                and isinstance(descriptor.get("value"), dict)
                and descriptor["value"].get("protocol")
                in {"capture-viewer", "capture-platform-viewer"}
            ):
                # This bounded host protocol is validated in parity inputs and
                # resolved by the WASM workflow adapter; it is not an arbitrary
                # host object embedded in a literal.
                continue
            if (
                surface == "PIL.ImageShow"
                and operation == "show"
                and argument_name == "options"
                and descriptor["kind"] == "literal"
                and isinstance(descriptor.get("value"), dict)
                and all(
                    isinstance(name, str) and plain_json(value)
                    for name, value in descriptor["value"].items()
                )
            ):
                continue
            if descriptor["kind"] != "literal" or not plain_json(descriptor.get("value")):
                return "host-value-not-representable-in-js"

        arguments = step.get("arguments", {})
        if surface == "PIL.Image" and operation == "new":
            mode = literal_value(arguments.get("mode", {}))
            size = literal_value(arguments.get("size", {}))
            color = literal_value(arguments.get("color", {"kind": "literal", "value": 0}))
            if not isinstance(mode, str) or not integer_sequence(size, 2):
                return "image-new-shape-not-supported"
            if not (type(color) in {int, float} or integer_sequence(color)):
                return "image-new-color-not-supported"
        if surface == "PIL.Image.Image" and operation in {"putpixel", "putdata"}:
            for name in ("value", "data"):
                if name not in arguments:
                    continue
                descriptor = arguments[name]
                if descriptor["kind"] == "binding":
                    return f"{operation}-binding-not-supported"
                value = literal_value(descriptor)
                if operation == "putdata" and not isinstance(value, list):
                    return "putdata-shape-not-supported"
        if surface == "PIL.ImageDraw.ImageDraw" and operation == "line":
            xy = literal_value(arguments.get("xy", {}))
            if not integer_sequence(xy, 4):
                return "draw-line-only-flat-four-coordinate-js-api"
            if "joint" in arguments:
                return "draw-line-joint-not-exported"
        if surface == "PIL.Image.Image" and operation == "filter":
            return "image-filter-object-not-exported"
        if surface == "PIL.Image.Image" and operation == "point" and "mode" in arguments:
            mode = literal_value(arguments["mode"])
            if mode != "F":
                return "image-point-output-mode-not-exported"
        if surface == "PIL.Image.Image" and operation == "tobytes":
            if set(arguments) - {"encoder_name", "args"}:
                return "encoded-tobytes-not-exported"
            if "encoder_name" in arguments:
                encoder = literal_value(arguments["encoder_name"])
                if encoder not in {None, "raw"}:
                    return "encoded-tobytes-not-exported"
        if surface == "PIL.Image.Image" and operation in {"info", "format", "getim"}:
            return f"image-metadata-not-exported:{operation}"
    return None


def select_oracle_parity_cases(
    cases: list[dict[str, Any]], *, explicitly_selected: set[str]
) -> list[dict[str, Any]]:
    """Keep target-only fault contracts out of the source/WASM parity lane."""

    target_only = [
        case
        for case in cases
        if case.get("verification", "parity") != "parity"
    ]
    explicitly_selected_target_only = sorted(
        case["case_id"]
        for case in target_only
        if case["case_id"] in explicitly_selected
    )
    if explicitly_selected_target_only:
        raise ValueError(
            "target-only fault-contract cases cannot run in JS/WASM parity: "
            + ", ".join(explicitly_selected_target_only)
        )
    return [
        case
        for case in cases
        if case.get("verification", "parity") == "parity"
    ]


def operation_payload(
    cases: list[dict[str, Any]],
    operation_index: dict[tuple[str, str], dict[str, Any]],
) -> dict[str, dict[str, Any]]:
    payload: dict[str, dict[str, Any]] = {}
    for case in cases:
        for step in case["steps"]:
            key = f"{step['surface']}::{step['operation']}"
            opdef = operation_index[(step["surface"], step["operation"])]
            result = opdef["source"]["result"]
            observations = result.get("observations", [])
            comparison = observations[0].get("comparison", {"kind": "exact"}) if observations else {"kind": "exact"}
            payload[key] = {
                "kind": opdef["kind"],
                "shape": result["shape"],
                "comparison": comparison,
            }
    return payload


def _host_payload(
    cases: list[dict[str, Any]],
    operation_index: dict[tuple[str, str], dict[str, Any]],
    assets: dict[str, dict[str, Any]],
) -> str:
    return json.dumps(
        js_json_value(
            {
                "cases": typed_image_transform_fill_cases(
                    typed_imagechops_offset_cases(typed_putpixel_cases(cases))
                ),
                "operations": operation_payload(cases, operation_index),
                "assets": assets,
            }
        ),
        allow_nan=False,
        separators=(",", ":"),
    )


def _parse_host_result(
    result: Any,
    cases: list[dict[str, Any]],
    host_name: str,
) -> tuple[
    dict[str, Any],
    dict[str, dict[str, Any]],
    dict[str, Any] | None,
    dict[str, list[dict[str, Any]]] | None,
]:
    if isinstance(result, dict) and isinstance(result.get("error"), dict):
        error = result["error"]
        error_class = str(error.get("class", "Error"))
        message = str(error.get("message", "unknown adapter error"))
        raise RuntimeError(f"{host_name} WASM adapter failed: {error_class}: {message}")
    if not isinstance(result, dict) or not {"identity", "results"}.issubset(result):
        raise RuntimeError(f"{host_name} WASM adapter emitted an invalid handshake envelope")
    unexpected = set(result) - {"identity", "results", "capabilities", "execution"}
    if unexpected:
        raise RuntimeError(
            f"{host_name} WASM adapter emitted unexpected envelope fields: "
            f"{sorted(unexpected)}"
        )
    results = decode_js_result(result["results"])
    if not isinstance(results, list):
        raise RuntimeError(f"{host_name} WASM adapter emitted a non-array result set")
    by_id = {item["case_id"]: item for item in results}
    expected = {case["case_id"] for case in cases}
    if len(by_id) != len(cases) or set(by_id) != expected:
        raise RuntimeError(
            f"{host_name} WASM adapter result IDs/count do not match selected cases"
        )
    capabilities = result.get("capabilities")
    if capabilities is not None and not isinstance(capabilities, dict):
        raise RuntimeError(f"{host_name} WASM adapter capabilities must be an object")
    execution = result.get("execution")
    if execution is not None:
        if not isinstance(execution, dict):
            raise RuntimeError(f"{host_name} WASM adapter execution evidence must be an object")
        for case_id, receipts in execution.items():
            if not isinstance(case_id, str) or not isinstance(receipts, list):
                raise RuntimeError(
                    f"{host_name} WASM adapter execution evidence has invalid case receipts"
                )
    return result["identity"], by_id, capabilities, execution


def run_host(
    cases: list[dict[str, Any]],
    operation_index: dict[tuple[str, str], dict[str, Any]],
    timeout_seconds: int,
    *,
    runner: Path,
    host_name: str,
    assets: dict[str, dict[str, Any]],
) -> tuple[
    dict[str, Any],
    dict[str, dict[str, Any]],
    dict[str, Any] | None,
    dict[str, list[dict[str, Any]]] | None,
]:
    payload = _host_payload(cases, operation_index, assets)
    process = subprocess.Popen(
        ["node", str(runner)],
        cwd=ROOT,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        stdout, stderr = process.communicate(input=payload, timeout=timeout_seconds)
    except subprocess.TimeoutExpired as exc:
        process.kill()
        stdout, stderr = process.communicate()
        detail = (stderr or stdout).strip().replace("\n", " ")[-800:]
        raise RuntimeError(f"{host_name} WASM adapter timed out: {detail}") from exc
    if process.returncode != 0:
        details = []
        if stderr.strip():
            details.append(f"stderr: {stderr.strip().replace(chr(10), ' ')[-1200:]}")
        if stdout.strip():
            details.append(f"stdout: {stdout.strip().replace(chr(10), ' ')[-1200:]}")
        detail = " | ".join(details) or "no adapter diagnostics"
        raise RuntimeError(f"{host_name} WASM adapter exited {process.returncode}: {detail}")
    try:
        result = json.loads(stdout)
    except json.JSONDecodeError as exc:
        raise RuntimeError(f"{host_name} WASM adapter emitted malformed JSON") from exc
    # The adapter envelope contains the serialized public corpus and can be
    # very large.  Release the raw text before retaining parsed case records.
    del stdout
    return _parse_host_result(result, cases, host_name)


class BrowserWorker:
    """Keep Chromium alive while giving every parity batch a fresh document.

    Process-global Pillow/Rust RNG state still requires one WASM instance per
    isolated batch.  Reusing the browser and reloading one page removes the
    hosted-runner startup cost without changing that semantic boundary.
    """

    def __init__(self) -> None:
        environment = os.environ.copy()
        environment["MIGRATION_BROWSER_WORKER"] = "1"
        self.process = subprocess.Popen(
            ["node", str(BROWSER_RUNNER)],
            cwd=ROOT,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
            env=environment,
            **process_group_options(),
        )
        self.closed = False
        self.failure_detail = ""

    def _stop(self) -> None:
        if self.closed:
            return
        kill_process_group(self.process)
        try:
            self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(timeout=10)
        self.closed = True

    def _stderr_tail(self) -> str:
        """Drain available diagnostics without waiting on orphaned descendants."""
        if self.process.stderr is None or self.process.poll() is None:
            return ""
        try:
            os.set_blocking(self.process.stderr.fileno(), False)
        except (OSError, ValueError):
            return ""
        chunks: list[bytes] = []
        while sum(len(chunk) for chunk in chunks) < 64 * 1024:
            try:
                chunk = os.read(self.process.stderr.fileno(), 64 * 1024)
            except BlockingIOError:
                break
            except OSError:
                break
            if not chunk:
                break
            chunks.append(chunk)
        return b"".join(chunks).decode("utf-8", errors="replace").strip().replace(
            "\n", " "
        )[-1200:]

    def _failure_suffix(self) -> str:
        """Capture the worker status and any available stderr tail."""
        details = []
        returncode = self.process.returncode
        if returncode is not None:
            details.append(f"exit={returncode}")
        stderr = self._stderr_tail()
        if stderr:
            details.append(f"stderr: {stderr}")
        return f": {' | '.join(details)}" if details else ""

    def run(
        self,
        cases: list[dict[str, Any]],
        operation_index: dict[tuple[str, str], dict[str, Any]],
        timeout_seconds: int,
        assets: dict[str, dict[str, Any]],
    ) -> tuple[
        dict[str, Any],
        dict[str, dict[str, Any]],
        dict[str, Any] | None,
        dict[str, list[dict[str, Any]]] | None,
    ]:
        if self.closed:
            suffix = f": {self.failure_detail}" if self.failure_detail else ""
            raise RuntimeError(
                f"browser WASM worker exited before receiving a batch{suffix}"
            )
        if self.process.poll() is not None:
            suffix = self._failure_suffix()
            self.failure_detail = suffix[2:] if suffix.startswith(": ") else suffix
            raise RuntimeError(
                f"browser WASM worker exited before receiving a batch{suffix}"
            )
        payload = _host_payload(cases, operation_index, assets)
        try:
            assert self.process.stdin is not None
            assert self.process.stdout is not None
            self.process.stdin.write(payload)
            self.process.stdin.write("\n")
            self.process.stdin.flush()
        except (BrokenPipeError, OSError) as exc:
            self._stop()
            raise RuntimeError(f"browser WASM worker input failed: {exc}") from exc

        selector = selectors.DefaultSelector()
        try:
            selector.register(self.process.stdout, selectors.EVENT_READ)
            events = selector.select(timeout_seconds)
            if not events:
                self._stop()
                raise RuntimeError(
                    f"browser WASM adapter timed out after {timeout_seconds}s"
                )
            line = self.process.stdout.readline()
        finally:
            selector.close()
        if not line:
            suffix = self._failure_suffix()
            self.failure_detail = suffix[2:] if suffix.startswith(": ") else suffix
            self._stop()
            raise RuntimeError(f"browser WASM worker exited without a response{suffix}")
        try:
            result = json.loads(line)
        except json.JSONDecodeError as exc:
            raise RuntimeError("browser WASM worker emitted malformed JSON") from exc
        return _parse_host_result(result, cases, "browser")

    def close(self) -> None:
        if self.closed:
            return
        try:
            if self.process.stdin is not None:
                self.process.stdin.close()
            self.process.wait(timeout=30)
        except (BrokenPipeError, OSError):
            self._stop()
        except subprocess.TimeoutExpired:
            self._stop()
        finally:
            self.closed = True


def run_node(
    cases: list[dict[str, Any]],
    operation_index: dict[tuple[str, str], dict[str, Any]],
    timeout_seconds: int,
    assets: dict[str, dict[str, Any]],
) -> tuple[
    dict[str, Any],
    dict[str, dict[str, Any]],
    dict[str, Any] | None,
    dict[str, list[dict[str, Any]]] | None,
]:
    return run_host(
        cases,
        operation_index,
        timeout_seconds,
        runner=NODE_RUNNER,
        host_name="Node",
        assets=assets,
    )


def run_browser(
    cases: list[dict[str, Any]],
    operation_index: dict[tuple[str, str], dict[str, Any]],
    timeout_seconds: int,
    assets: dict[str, dict[str, Any]],
) -> tuple[
    dict[str, Any],
    dict[str, dict[str, Any]],
    dict[str, Any] | None,
    dict[str, list[dict[str, Any]]] | None,
]:
    return run_host(
        cases,
        operation_index,
        timeout_seconds,
        runner=BROWSER_RUNNER,
        host_name="browser",
        assets=assets,
    )


def execution_evidence_document(
    cases: list[dict[str, Any]],
    identity: dict[str, Any] | None,
    execution: dict[str, list[dict[str, Any]]],
    results: dict[str, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """Summarize WASM receipts collected beside the public parity results."""

    case_ids = sorted(case["case_id"] for case in cases)
    actual_backend_counts: dict[str, int] = {}
    fallback_reason_counts: dict[str, int] = {}
    completed_receipts = 0
    terminal_complete_receipts = 0
    receipt_cases = 0
    not_recorded_cases = 0
    terminal_incomplete_cases = 0
    pipeline_case_status: dict[str, dict[str, str]] = {}
    pipeline_status_counts = {
        "complete": 0,
        "missing_receipt": 0,
        "partial_receipt": 0,
        "not_applicable": 0,
        "indeterminate": 0,
    }
    cases_by_id = {case["case_id"]: case for case in cases}
    for case_id in case_ids:
        receipts = execution.get(case_id, [])
        completed = [
            receipt
            for receipt in receipts
            if isinstance(receipt, dict) and receipt.get("status") == "completed"
        ]
        has_receipt = any(
            isinstance(receipt, dict)
            and receipt.get("status") not in {"not_recorded", "not_applicable"}
            for receipt in receipts
        )
        if not has_receipt:
            not_recorded_cases += 1
        else:
            receipt_cases += 1
            completed_receipts += len(completed)
        meaningful = [
            receipt
            for receipt in receipts
            if isinstance(receipt, dict) and receipt_is_meaningful(receipt)
        ]
        terminal = [
            receipt
            for receipt in meaningful
            if receipt_terminal_complete(receipt)
        ]
        terminal_complete_receipts += len(terminal)
        classification = classify_pipeline_case(
            cases_by_id[case_id],
            receipts,
            result=(results or {}).get(case_id),
        )
        pipeline_case_status[case_id] = classification
        pipeline_status_counts[classification["status"]] += 1
        # A non-terminal receipt can belong to setup/validation telemetry
        # outside the deferred pipeline partition.  Keep the aggregate in
        # lockstep with the per-case classification so pre-materialization
        # public errors do not become phantom partial pipeline gaps.
        if classification["status"] == "partial_receipt":
            terminal_incomplete_cases += 1
        for receipt in terminal:
            backend = receipt.get("actual_backend")
            if isinstance(backend, str):
                actual_backend_counts[backend] = (
                    actual_backend_counts.get(backend, 0) + 1
                )
            else:
                # Operation-only telemetry is still useful, but it does not
                # prove which backend produced pixels. Count it explicitly
                # instead of dropping it or guessing CPU/SIMD.
                actual_backend_counts["unattributed"] = (
                    actual_backend_counts.get("unattributed", 0) + 1
                )
        # A no-fallback claim applies to the complete workflow, not merely the
        # final observation receipt.  A host-controlled prefix can be followed
        # by a terminal receipt, so retain every fallback reason in the case
        # history for backend-coverage gating, matching the Python evidence
        # writer.
        for receipt in receipts:
            reason = receipt.get("fallback_reason")
            if isinstance(reason, str) and reason:
                fallback_reason_counts[reason] = (
                    fallback_reason_counts.get(reason, 0) + 1
                )

    return {
        "schema": "migration-parity/pipeline-execution-evidence@2",
        "status": "measured" if identity is not None else "not_measured",
        "reason": (
            "The shared Node/browser WASM workflow collected completed receipts "
            "for workflow calls and observations.  Each selected case also "
            "carries an explicit pipeline/receipt classification; only "
            "high-confidence non-pipeline cases are outside the backend-proof "
            "cohort, while missing, partial, and indeterminate cases remain "
            "gaps."
            if identity is not None
            else "The WASM facade did not expose pipeline execution telemetry."
        ),
        "identity": identity,
        "scope": {
            "kind": "public-parity-corpus",
            "selected": len(case_ids),
            "case_ids_sha256": case_digest(cases),
        },
        "summary": {
            "selected": len(case_ids),
            "receipt_cases": receipt_cases,
            "not_recorded_cases": not_recorded_cases,
            "completed_receipts": completed_receipts,
            "terminal_complete_receipts": terminal_complete_receipts,
            "terminal_incomplete_cases": terminal_incomplete_cases,
            "pipeline_applicable_cases": (
                pipeline_status_counts["complete"]
                + pipeline_status_counts["missing_receipt"]
                + pipeline_status_counts["partial_receipt"]
            ),
            "pipeline_complete_cases": pipeline_status_counts["complete"],
            "pipeline_missing_receipt_cases": pipeline_status_counts[
                "missing_receipt"
            ],
            "pipeline_partial_receipt_cases": pipeline_status_counts[
                "partial_receipt"
            ],
            "pipeline_not_applicable_cases": pipeline_status_counts[
                "not_applicable"
            ],
            "pipeline_indeterminate_cases": pipeline_status_counts[
                "indeterminate"
            ],
            "actual_backend_counts": dict(sorted(actual_backend_counts.items())),
            "fallback_reason_counts": dict(sorted(fallback_reason_counts.items())),
        },
        "pipeline_case_status": pipeline_case_status,
        "cases": {case_id: execution.get(case_id, []) for case_id in case_ids},
    }


def _record_postgres_js_batch(
    args: argparse.Namespace,
    manifest_path: Path,
    operation_index: dict[tuple[str, str], dict[str, Any]],
    browser_worker: BrowserWorker | None,
    cases: list[dict[str, Any]],
    state: dict[str, Any],
) -> None:
    """Compare one bounded PostgreSQL page, isolating adapter failures by case."""

    if not cases:
        return
    try:
        source_identity, source_results = run_side_subprocess(
            "source", manifest_path, cases, args.timeout
        )
        target_batch, target_assets = js_asset_payload(cases)
        if args.host == "browser":
            assert browser_worker is not None
            target_identity, target_results, _capabilities, _execution = browser_worker.run(
                target_batch, operation_index, args.timeout, target_assets
            )
        else:
            target_identity, target_results, _capabilities, _execution = run_node(
                target_batch, operation_index, args.timeout, target_assets
            )
    except RuntimeError as exc:
        if len(cases) > 1:
            midpoint = len(cases) // 2
            _record_postgres_js_batch(
                args, manifest_path, operation_index, browser_worker,
                cases[:midpoint], state,
            )
            _record_postgres_js_batch(
                args, manifest_path, operation_index, browser_worker,
                cases[midpoint:], state,
            )
            return
        state["infrastructure_errors"] += 1
        state["failed"] += 1
        state["failures"].append(
            failure_record(cases[0]["case_id"], "adapter_failure", str(exc))
        )
        return

    if state["source_identity"] is None:
        state["source_identity"] = source_identity
    if state["target_identity"] is None:
        state["target_identity"] = target_identity
    if (
        source_identity != state["source_identity"]
        or target_identity != state["target_identity"]
    ):
        state["infrastructure_errors"] += 1
        state["failed"] += len(cases)
        state["failures"].extend(
            failure_record(
                case["case_id"], "adapter_identity_changed",
                "adapter identity changed during the PostgreSQL run",
            )
            for case in cases
        )
        return

    for case in cases:
        case_id = case["case_id"]
        outcome, diffs = compare_case(
            case,
            normalize_js_workflow(case, source_results[case_id], operation_index),
            normalize_js_workflow(case, target_results[case_id], operation_index),
            operation_index,
        )
        state["executed"] += 1
        if outcome == "pass":
            state["passed"] += 1
        elif outcome == "fail":
            state["failed"] += 1
            state["failures"].append(comparison_failure_record(case_id, diffs))
        else:
            state["not_run"] += 1
            state["not_run_case_ids"].append(case_id)


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _run_postgres_js_window(
    args: argparse.Namespace,
    manifest: dict[str, Any],
    manifest_path: Path,
    operation_index: dict[tuple[str, str], dict[str, Any]],
    store: Any,
    project_id: str,
    specification_digest: bytes,
    snapshot_validation: tuple[str, bytes, str, str] | None,
    target_profile: str,
    case_ids: list[str] | None,
    after_case_id: str | None,
    window_limit: int,
    browser_worker: BrowserWorker | None,
) -> tuple[dict[str, Any], str, bool]:
    """Execute at most 10,000 selected inputs using PostgreSQL pages of 100."""

    from scripts.migration_parity.pillow_fixture_adapter import record_to_runner_case
    from scripts.parity_store import MAX_CASE_BATCH_SIZE

    verification_kind = None if case_ids is not None else "parity"
    pages = iter(store.iter_case_pages(
        project_id,
        specification_digest,
        maximum_cases=MAX_CASE_BATCH_SIZE,
        after_case_id=after_case_id,
        surface_id=args.surface,
        verification_kind=verification_kind,
        case_ids=case_ids,
        case_limit=window_limit,
        snapshot_validation=snapshot_validation,
    ))
    first_page = next(pages, None)
    if first_page is None:
        raise ValueError("no active PostgreSQL parity cases selected")

    state: dict[str, Any] = {
        "selected": 0, "executed": 0, "passed": 0, "failed": 0,
        "not_run": 0, "infrastructure_errors": 0, "failures": [],
        "selected_case_ids": [], "not_run_case_ids": [],
        "source_identity": None, "target_identity": None,
    }
    last_case_id = ""
    has_more = False
    for records, _estimated_bytes, has_more in itertools.chain((first_page,), pages):
        if not 0 < len(records) <= MAX_CASE_BATCH_SIZE:
            raise ValueError("PostgreSQL JS/WASM page exceeded 100 cases")
        cases = [record_to_runner_case(record) for record in records]
        invalid = [
            case["case_id"] for case in cases
            if case.get("verification", "parity") != "parity"
        ]
        if invalid:
            raise ValueError(
                "target-only cases cannot run in JS/WASM parity: "
                + ", ".join(invalid)
            )
        if any(case.get("_parity_asset_contents") is None for case in cases):
            raise ValueError("PostgreSQL cases must keep all assets in memory")
        state["selected"] += len(cases)
        state["selected_case_ids"].extend(case["case_id"] for case in cases)
        last_case_id = cases[-1]["case_id"]
        _record_postgres_js_batch(
            args, manifest_path, operation_index, browser_worker, cases, state
        )
        del records, cases
    state.pop("source_identity")
    state.pop("target_identity")
    return state, last_case_id, has_more


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def run_postgres(args: argparse.Namespace) -> int:
    """Run JS/WASM parity from PostgreSQL and print transient summaries."""

    reject_parity_file_outputs()
    manifest_path = args.manifest
    manifest = load_manifest(input_store="postgres")
    requested = args.case_id or []
    if len(requested) != len(set(requested)):
        raise ValueError("duplicate explicit parity case IDs are not allowed")
    if args.limit is not None and args.limit <= 0:
        raise ValueError("PostgreSQL parity case limit must be positive")
    operation_index = build_operation_index(manifest)
    target_profile = (
        "browser-wasm-core" if args.host == "browser" else "javascript-wasm-core"
    )
    execution_selector = f"host:{args.host}"
    store, specification_digest, snapshot_validation = open_postgres_snapshot(
        manifest
    )
    from scripts.migration_parity.pillow_fixture_adapter import PROJECT_ID
    from scripts.parity_store import (
        CompactFailure,
        MAX_CASE_BATCH_SIZE,
        MAX_CASES_PER_WINDOW,
    )

    browser_worker = BrowserWorker() if args.host == "browser" else None
    total = {
        "selected": 0, "executed": 0, "passed": 0, "failed": 0,
        "not_run": 0, "infrastructure_errors": 0,
    }
    persisted_run_ids: list[str] = []
    snapshot_validation_pending = True

    retry_run_id = args.retry_failed_run
    if retry_run_id:
        if requested:
            raise ValueError(
                "--retry-failed-run cannot be combined with case-ID selection"
            )
        prior_run = store.get_compact_run(retry_run_id)
        if (
            prior_run is None
            or prior_run.project_id != PROJECT_ID
            or prior_run.specification_digest != specification_digest
            or prior_run.target_profile != target_profile
            or prior_run.execution_selector != execution_selector
            or prior_run.selection_sha256 is None
        ):
            raise ValueError(
                "retry run is missing or belongs to a different snapshot, profile, "
                "or lacks its execution/window identity"
            )

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def execute_window(
        execute: Callable[
            [tuple[str, bytes, str, str] | None], tuple[dict[str, Any], str, bool]
        ],
    ) -> tuple[dict[str, Any], str, bool]:
        nonlocal snapshot_validation_pending
        validation = snapshot_validation if snapshot_validation_pending else None
        summary, last_case_id, has_more = execute(validation)
        snapshot_validation_pending = False
        if summary["infrastructure_errors"]:
            summary.pop("failures", None)
            summary.pop("selected_case_ids", None)
            summary.pop("not_run_case_ids", None)
            return summary, last_case_id, has_more
        from scripts.parity_store.campaign import (
            case_selection_identity,
            validate_window_accounting,
        )

        selected_case_ids = summary.pop("selected_case_ids")
        not_run_case_ids = summary.pop("not_run_case_ids", [])
        validate_window_accounting(
            summary["selected"],
            {
                "pass": summary["passed"],
                "fail": summary["failed"],
                "not_run": summary["not_run"],
            },
            selected_case_ids,
            [case_id for case_id, _kind, _message in summary["failures"]],
            not_run_case_ids,
            infrastructure_errors=summary["infrastructure_errors"],
        )
        if summary["not_run"] == 0:
            selection_sha256 = case_selection_identity(selected_case_ids)
            persisted_run_ids.append(
                store.record_completed_run(
                    PROJECT_ID,
                    specification_digest,
                    target_profile,
                    execution_selector,
                    selection_sha256,
                    summary["selected"],
                    summary["passed"],
                    [
                        CompactFailure(case_id, kind, message)
                        for case_id, kind, message in summary["failures"]
                    ],
                )
            )
        summary.pop("failures", None)
        return summary, last_case_id, has_more

    try:
        if retry_run_id:
            from scripts.parity_store.campaign import iter_failed_case_windows

            retry_windows = iter_failed_case_windows(
                store.iter_compact_failure_pages(retry_run_id),
                maximum_cases=MAX_CASES_PER_WINDOW,
                case_limit=args.limit,
            )
            retried_any = False
            for window_ids in retry_windows:
                retried_any = True
                summary, _last, _more = execute_window(
                    lambda validation, ids=window_ids: _run_postgres_js_window(
                        args, manifest, manifest_path, operation_index, store,
                        PROJECT_ID, specification_digest, validation,
                        target_profile, list(ids), None, len(ids), browser_worker,
                    )
                )
                for key in total:
                    total[key] += summary[key]
            if not retried_any:
                raise ValueError("retry run has no failed cases")
        elif requested:
            selected_ids = sorted(requested)
            if args.limit is not None:
                selected_ids = selected_ids[:args.limit]
            for start in range(0, len(selected_ids), MAX_CASES_PER_WINDOW):
                window_ids = selected_ids[start : start + MAX_CASES_PER_WINDOW]
                summary, _last, _more = execute_window(
                    lambda validation: _run_postgres_js_window(
                        args, manifest, manifest_path, operation_index, store,
                        PROJECT_ID, specification_digest, validation,
                        target_profile, window_ids, None, len(window_ids), browser_worker,
                    )
                )
                for key in total:
                    total[key] += summary[key]
        else:
            cursor = None
            remaining = args.limit
            has_more = True
            while has_more and (remaining is None or remaining > 0):
                window_limit = (
                    MAX_CASES_PER_WINDOW if remaining is None
                    else min(MAX_CASES_PER_WINDOW, remaining)
                )
                summary, cursor, has_more = execute_window(
                    lambda validation: _run_postgres_js_window(
                        args, manifest, manifest_path, operation_index, store,
                        PROJECT_ID, specification_digest, validation,
                        target_profile, None, cursor, window_limit, browser_worker,
                    )
                )
                for key in total:
                    total[key] += summary[key]
                if remaining is not None:
                    remaining -= summary["selected"]
    finally:
        if browser_worker is not None:
            browser_worker.close()
        store.close()
    final_summary = {
        **total,
        "target_profile": target_profile,
        "run_ids": persisted_run_ids,
    }
    print(json.dumps(final_summary, sort_keys=True))
    return 1 if total["failed"] or total["not_run"] or total["infrastructure_errors"] else 0


def run(args: argparse.Namespace) -> int:
    return run_postgres(args)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    parser.add_argument(
        "--host",
        choices=("node", "browser"),
        default="node",
        help="WASM host to execute: Node or a real browser page",
    )
    parser.add_argument("--case-id", action="append")
    parser.add_argument(
        "--retry-failed-run",
        help="rerun failed case IDs from a compact PostgreSQL parity run",
    )
    parser.add_argument(
        "--case-ids-stdin",
        action="store_true",
        help="read explicit case IDs from stdin",
    )
    parser.add_argument("--surface")
    parser.add_argument("--limit", type=int)
    parser.add_argument("--timeout", type=int, default=3600)
    args = parser.parse_args()
    if args.case_ids_stdin:
        if args.case_id or args.retry_failed_run:
            raise ValueError(
                "--case-ids-stdin cannot be combined with case IDs or retry"
            )
        args.case_id = case_ids_from_stdin()
    return run(args)


if __name__ == "__main__":
    raise SystemExit(main())
