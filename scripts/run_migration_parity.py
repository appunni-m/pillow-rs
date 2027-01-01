#!/usr/bin/env python3
"""Run the fixed migration-parity input contract against Pillow and pillow-rs.

Versioned source defines the operation contract, and PostgreSQL supplies
immutable parity cases. This module executes source/target workflows and
compares outputs in memory. Target-only expected
outputs are explicit contracts; verified Pillow-supported modes use live comparisons.

The side runner is invoked in a fresh Python process for each implementation.
The source process imports the installed Pillow package and the target process
imports the checkout's ``PIL`` facade; both therefore exercise the exact public
import path without sharing object graphs, temporary files, or exceptions.
"""

from __future__ import annotations

import argparse
import base64
import binascii
from contextlib import contextmanager, nullcontext
from concurrent.futures import ThreadPoolExecutor
import datetime as _dt
import errno
from functools import lru_cache, wraps
import gc
import gzip
import hashlib
import importlib
import io
from itertools import chain
import json
import math
import os
from pathlib import Path
import platform
import re
import signal
import struct
import subprocess
import sys
import tempfile
import time
import types
import uuid
from typing import Any, Iterable, Iterator, Mapping, Sequence

# The side runner is launched by file path, so Python adds ``scripts/`` rather
# than the repository root to ``sys.path``. Keep package imports working in
# both the orchestrator and its source/target child processes.
ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

import yaml
from scripts.migration_parity.seed_assets import BUILTIN_ASSET_SHA256, builtin_asset_sha256

try:
    from migration_parity.fixture_io import sha256 as fixture_sha256
    from validate_migration_parity_contract import validate_manifest as validate_fixed_manifest
    from migration_parity.fault_contracts import FAULT_CONTRACTS, FAULT_POINTS
    from migration_parity.display import (
        DISPLAY_PROTOCOLS,
        build_capture_viewer,
        build_platform_viewer,
        isolated_viewer_registry,
    )
    from migration_parity.pipeline_contract import (
        PIPELINE_ALWAYS_OPS as _PIPELINE_ALWAYS_OPS,
        PIPELINE_MAYBE_OPS as _PIPELINE_MAYBE_OPS,
        PIPELINE_MUTATING_OPS as _PIPELINE_MUTATING_OPS,
        PIPELINE_RESULT_OPS as _PIPELINE_RESULT_OPS,
        TERMINAL_OBSERVATION_OPS as _TERMINAL_OBSERVATION_OPS,
        workflow_operation_is_proven_noop,
        workflow_pipeline_observation_gaps,
    )
except ModuleNotFoundError:  # imported as ``scripts.run_migration_parity`` in tests
    from scripts.migration_parity.fixture_io import sha256 as fixture_sha256
    from scripts.validate_migration_parity_contract import validate_manifest as validate_fixed_manifest
    from scripts.migration_parity.fault_contracts import FAULT_CONTRACTS, FAULT_POINTS
    from scripts.migration_parity.display import (
        DISPLAY_PROTOCOLS,
        build_capture_viewer,
        build_platform_viewer,
        isolated_viewer_registry,
    )
    from scripts.migration_parity.pipeline_contract import (
        PIPELINE_ALWAYS_OPS as _PIPELINE_ALWAYS_OPS,
        PIPELINE_MAYBE_OPS as _PIPELINE_MAYBE_OPS,
        PIPELINE_MUTATING_OPS as _PIPELINE_MUTATING_OPS,
        PIPELINE_RESULT_OPS as _PIPELINE_RESULT_OPS,
        TERMINAL_OBSERVATION_OPS as _TERMINAL_OBSERVATION_OPS,
        workflow_operation_is_proven_noop,
        workflow_pipeline_observation_gaps,
    )

try:
    from migration_execution_attestation import (
        AttestationCollector,
        write_child_attestation_from_environment,
    )
except ModuleNotFoundError:  # imported as ``scripts.run_migration_parity`` in tests
    from scripts.migration_execution_attestation import (
        AttestationCollector,
        write_child_attestation_from_environment,
    )


FIXTURE_ROOT = ROOT / "pillow-rs" / "tests" / "fixtures"
DEFAULT_MANIFEST = FIXTURE_ROOT / "manifest.yaml"
TARGET_ID = "pillow-rs-python"
ORACLE_ID = "pillow"
ORACLE_VERSION = os.environ.get("MIGRATION_ORACLE_VERSION", "13.0.0")
ORACLE_NAME = os.environ.get("MIGRATION_ORACLE_NAME", "Pillow")
# These source-supported Sharpness mode requirements predate live source
# comparison in the immutable input snapshot. Promote them during loading so
# the immutable input documents do not need to be rewritten.
_PILLOW_SOURCE_PARITY_OUTPUT_REQUIREMENTS = {
    ("PIL.ImageEnhance.Sharpness", "enhance"): frozenset(
        {
            "PIL.ImageEnhance.Sharpness.enhance.mode.core-only-la-premultiplied",
            "PIL.ImageEnhance.Sharpness.enhance.mode.core-only-rgb-premultiplied",
            "PIL.ImageEnhance.Sharpness.enhance.mode.core-only-ycbcr",
            "PIL.ImageEnhance.Sharpness.enhance.mode.core-only-hsv",
        }
    ),
}
TIMED_SOURCE_FLAG = "MIGRATION_PARITY_TIMED_SOURCE"
TARGET_BACKEND = os.environ.get("MIGRATION_TARGET_BACKEND", "cpu").strip().lower()
TARGET_PROFILE_OVERRIDE = os.environ.get("MIGRATION_TARGET_PROFILE", "").strip().lower()
TARGET_ARCHITECTURE_EXPLICIT = "MIGRATION_TARGET_ARCHITECTURE" in os.environ
TARGET_ARCHITECTURE = (
    os.environ.get("MIGRATION_TARGET_ARCHITECTURE", "default").strip().lower()
)
TARGET_GPU_ADAPTER_INDEX_EXPLICIT = (
    "MIGRATION_TARGET_GPU_ADAPTER_INDEX" in os.environ
)
TARGET_GPU_ADAPTER_INDEX = os.environ.get(
    "MIGRATION_TARGET_GPU_ADAPTER_INDEX", ""
).strip()
TARGET_ARCHITECTURE_NAMES = {
    "default",
    "aarch64",
    "x86",
    "x86_64",
    "neon",
    "sse2",
    "sse3",
    "ssse3",
    "avx",
    "avx2",
    "avx_fma",
    "avx2_fma",
    "avx512f",
    "wasm_simd128",
}
DETECTED_ARCHITECTURE_NAMES = TARGET_ARCHITECTURE_NAMES | {"x86", "wasm32"}
TARGET_FEATURES = ["pillow-rs-py/default", "pillow-rs/default"]
if "MIGRATION_TARGET_ARCHITECTURE" in os.environ:
    TARGET_FEATURES.extend(["pillow-rs-py/test-api", "pillow-rs/test-api"])
if TARGET_PROFILE_OVERRIDE == "parallel-cpu":
    TARGET_FEATURES.extend(["pillow-rs-py/parallel", "pillow-rs/parallel"])
elif TARGET_PROFILE_OVERRIDE == "gpu-fault-contract":
    TARGET_FEATURES.extend(["pillow-rs-py/test-api", "pillow-rs/test-api"])
STRICT_TARGET_BACKEND = (
    os.environ.get("MIGRATION_STRICT_TARGET_BACKEND", "0")
    .strip()
    .lower()
    in {"1", "true", "yes"}
)


def timed_source_identity() -> tuple[str, str]:
    """Return the measured source identity when distinct from the parity oracle."""

    if os.environ.get(TIMED_SOURCE_FLAG) != "1":
        return ORACLE_NAME, ORACLE_VERSION
    return (
        os.environ.get("MIGRATION_BENCHMARK_SOURCE_NAME", ORACLE_NAME),
        os.environ.get("MIGRATION_BENCHMARK_SOURCE_VERSION", ORACLE_VERSION),
    )


# The benchmark adapter activates exactly one backend and checks an untimed
# execution receipt from the same case using the same no-lock dispatch policy.
# Do not call the target-only locking helper in timed or proof runs: eager
# operations do not need it, and locking a lazy graph changes its cache state.
# Strict parity/capability runs retain the lock so an unsupported graph is
# forced through the requested route.
BENCHMARK_ADAPTER = os.environ.get(
    "MIGRATION_PARITY_BENCHMARK_ADAPTER", "0"
).strip().lower() in {"1", "true", "yes"}
DEFAULT_GPU_TIMEOUT_SECONDS = 120
MAX_GPU_TIMEOUT_SECONDS = 300
PROCESS_REAP_TIMEOUT_SECONDS = 10
GIT_COMMAND_TIMEOUT_SECONDS = 10

# These public operations consume process-global random state in Pillow and in
# the Rust implementation.  A parity case is a standalone public-input
# scenario, so keep its within-workflow random sequence intact while isolating
# it from every other case.  This is especially important for strict backend
# audits: an explicitly unsupported operation must not consume RNG state merely
# to keep a later case aligned with the oracle.
PROCESS_GLOBAL_STATE_OPS = {
    ("PIL.Image", "effect_noise"),
    ("PIL.Image.Image", "effect_spread"),
}


def uses_process_global_state(case: dict[str, Any]) -> bool:
    return any(
        (step["surface"], step["operation"]) in PROCESS_GLOBAL_STATE_OPS
        for step in case.get("steps", [])
    )


def target_profile_for_backend(backend: str) -> str:
    """Return the manifest profile that identifies one compute backend."""

    if backend not in {"cpu", "simd", "gpu"}:
        raise ValueError(f"unsupported target backend: {backend}")
    if TARGET_PROFILE_OVERRIDE:
        if TARGET_PROFILE_OVERRIDE == "parallel-cpu" and backend == "cpu":
            return "python-parallel-cpu"
        if TARGET_PROFILE_OVERRIDE == "gpu-fault-contract" and backend == "gpu":
            return "python-gpu-fault-contract"
        raise ValueError(
            f"MIGRATION_TARGET_PROFILE={TARGET_PROFILE_OVERRIDE} "
            f"does not support the {backend} backend"
        )
    return f"python-{backend}"


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def target_execution_selector(backend: str, identity: Mapping[str, Any]) -> str:
    """Identify the architecture or device reported by the target worker."""

    if identity.get("side") != "target" or identity.get("backend") != backend:
        raise RuntimeError("target adapter identity does not match the requested backend")
    backend_state = identity.get("backend_state")
    if not isinstance(backend_state, Mapping):
        raise RuntimeError("target adapter omitted backend selection identity")
    host_architecture = str(
        backend_state.get("detected_host_architecture", "")
    ).strip().lower()
    if host_architecture not in DETECTED_ARCHITECTURE_NAMES:
        raise RuntimeError(
            f"target extension returned an unknown host architecture: {host_architecture!r}"
        )
    if backend == "cpu":
        requested_architecture = backend_state.get("requested_architecture")
        if requested_architecture not in TARGET_ARCHITECTURE_NAMES:
            raise RuntimeError("target adapter omitted its requested CPU architecture")
        return f"requested:{requested_architecture};host:{host_architecture}"
    if backend == "simd":
        return f"architecture:{host_architecture}"
    if backend == "gpu":
        requested_index = backend_state.get("requested_gpu_adapter_index")
        requested_text = "auto" if requested_index is None else str(requested_index)
        adapter = backend_state.get("selected_gpu_adapter")
        if adapter is None:
            adapter_selector = "selected:none"
        else:
            if not isinstance(adapter, Mapping):
                raise RuntimeError("GPU adapter query returned an invalid identity")
            index = adapter.get("selection_index")
            index_text = "unknown" if index is None else str(index)
            identity_fields = (
                "name",
                "vendor",
                "device",
                "device_type",
                "backend",
                "driver",
                "driver_info",
            )
            identity_bytes = "\0".join(
                str(adapter.get(field, "")) for field in identity_fields
            ).encode("utf-8", "surrogatepass")
            identity_digest = hashlib.sha256(identity_bytes).hexdigest()
            adapter_selector = f"selected:{index_text}:sha256:{identity_digest}"
        return (
            f"requested:{requested_text};{adapter_selector};"
            f"host:{host_architecture}"
        )
    raise ValueError(f"unsupported target backend: {backend}")


def parity_attestation_context(
    *, side: str, execution_output: str | None
) -> dict[str, Any]:
    """Return the context the parity child records for this invocation."""

    observes_execution = side == "target" and bool(execution_output)
    return {
        "lifecycle": "warm",
        "boundary": "observed_steps" if observes_execution else None,
        "step_ids": sorted(effective_timing_steps(None)) if observes_execution else [],
        "repeat": 1,
    }


def parity_source_profile(implementation: str) -> str:
    """Map public source names to the stable profiles used by parity evidence."""

    profiles = {"Pillow": "pillow", "Pillow-SIMD": "pillow-simd"}
    try:
        return profiles[implementation]
    except KeyError as exc:
        raise ValueError(
            f"unsupported parity source implementation: {implementation!r}"
        ) from exc


def collect_child_attestation(
    collector: AttestationCollector | None,
    environment: dict[str, str],
) -> None:
    """Collect identity evidence without changing the adapter's result or error."""

    if collector is None:
        return
    try:
        collector.collect(environment)
    except Exception:
        # Attestation is a separate evidence channel. In particular, a broken
        # receipt must not replace the adapter's original failure.
        return


def effective_timing_steps(requested: Iterable[str] | None) -> set[str]:
    """Resolve explicit timing steps, preserving the CLI's historical default."""

    selected = set(requested or ())
    return selected if selected else {"call"}


def effective_adapter_timeout(requested_seconds: int) -> int:
    """Return a bounded adapter deadline for the selected target backend.

    A GPU driver failure must not inherit the parity lane's multi-hour default
    timeout. The parent process owns this deadline and kills the complete
    adapter process group when it expires, including native children spawned by
    the Python extension.
    """
    if requested_seconds <= 0:
        raise ValueError("adapter timeout must be positive")
    if TARGET_BACKEND != "gpu":
        return requested_seconds
    raw_limit = os.environ.get(
        "MIGRATION_GPU_TIMEOUT_SECONDS", str(DEFAULT_GPU_TIMEOUT_SECONDS)
    )
    try:
        configured_limit = int(raw_limit)
    except ValueError as exc:
        raise ValueError("MIGRATION_GPU_TIMEOUT_SECONDS must be an integer") from exc
    if configured_limit <= 0:
        raise ValueError("MIGRATION_GPU_TIMEOUT_SECONDS must be positive")
    return min(requested_seconds, configured_limit, MAX_GPU_TIMEOUT_SECONDS)


def process_group_options() -> dict[str, Any]:
    """Return platform options that isolate an adapter and its descendants."""

    if os.name == "nt":
        return {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP}
    return {"start_new_session": True}


def kill_process_group(process: subprocess.Popen[str]) -> None:
    """Hard-stop the child process and every descendant in its group."""

    if os.name == "nt":
        try:
            killer = subprocess.Popen(
                ["taskkill", "/PID", str(process.pid), "/T", "/F"],
                cwd=ROOT,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                **process_group_options(),
            )
        except OSError:
            process.kill()
            return
        try:
            killer.communicate(timeout=PROCESS_REAP_TIMEOUT_SECONDS)
        except subprocess.TimeoutExpired:
            killer.kill()
            killer.communicate(timeout=PROCESS_REAP_TIMEOUT_SECONDS)
        return
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass


def reap_timed_out_process(
    process: subprocess.Popen[str],
) -> tuple[str, str]:
    """Kill an isolated process group and reap its direct child."""

    kill_process_group(process)
    try:
        return process.communicate(timeout=PROCESS_REAP_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired:
        process.kill()
        try:
            return process.communicate(timeout=PROCESS_REAP_TIMEOUT_SECONDS)
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError(
                "timed-out process group did not exit after hard termination"
            ) from exc

def sha256_bytes(value: bytes) -> str:
    return hashlib.sha256(value).hexdigest()


# VERIFY: source=reviewed@2026-11-14; parity=pending; benchmark=n/a
def sha256_file(path: Path) -> str:
    return fixture_sha256(path)[0].hex()


def now_rfc3339() -> str:
    return _dt.datetime.now(_dt.timezone.utc).isoformat().replace("+00:00", "Z")


def current_command_argv() -> list[str]:
    """Return the interpreter and arguments that actually invoked this runner."""

    return [sys.executable, *sys.argv]


def current_command_cwd() -> str:
    """Return the working directory of the process producing this report."""

    return os.getcwd()


def json_safe(value: Any) -> Any:
    """Convert values to JSON while preserving non-finite float identity."""

    if value is None or isinstance(value, (bool, int, str)):
        return value
    if isinstance(value, float):
        if math.isnan(value):
            # F-mode values expose NaN sign and payload through Python floats.
            return {"$float64_bits": struct.pack(">d", value).hex()}
        if math.isinf(value):
            return {"$float64_bits": struct.pack(">d", value).hex()}
        return value
    if isinstance(value, bytes):
        return {
            "kind": "bytes",
            "encoding": "base64",
            "data": base64.b64encode(value).decode("ascii"),
        }
    if isinstance(value, bytearray):
        return json_safe(bytes(value))
    if isinstance(value, (list, tuple)):
        return [json_safe(item) for item in value]
    if isinstance(value, dict):
        return {str(key): json_safe(item) for key, item in value.items()}
    return None


class ArrayInterfaceValue:
    """Small fixed array-interface stimulus used by Image.fromarray cases."""

    def __init__(self, descriptor: dict[str, Any]):
        self._shape = tuple(descriptor["shape"])
        self._typestr = descriptor["typestr"]
        self._data = base64.b64decode(descriptor["data_base64"])

    @property
    def __array_interface__(self) -> dict[str, Any]:
        return {
            "shape": self._shape,
            "typestr": self._typestr,
            "data": (self._data, False),
            "version": 3,
        }

    def tobytes(self) -> bytes:
        return self._data

    def __bytes__(self) -> bytes:
        return self._data


class BufferedArrayInterfaceValue(ArrayInterfaceValue):
    """Array-interface stimulus that also exports a bounded Python buffer."""

    def __buffer__(self, flags: int) -> memoryview:
        return memoryview(self._data)


class PublicSequenceValue:
    """Small public ``Sequence`` object that is not an exact list or tuple.

    The binding deliberately has separate fast paths for exact built-in
    sequences and the generic Python sequence protocol.  This object keeps
    that distinction in the input language without reaching into private
    target APIs or adding a native probe.
    """

    def __init__(self, items: tuple[Any, ...]):
        self._items = items

    def __len__(self) -> int:
        return len(self._items)

    def __getitem__(self, index: int) -> Any:
        return self._items[index]


class PutDataDynamicSequenceValue:
    """Sequence input whose indexed values can observe live public images."""

    def __init__(
        self,
        items: list[Any],
        *,
        bindings: dict[str, Any],
        reported_length: int | None = None,
    ):
        self._items = items
        self._bindings = bindings
        self._reported_length = reported_length

    def __len__(self) -> int:
        return (
            len(self._items)
            if self._reported_length is None
            else self._reported_length
        )

    def __getitem__(self, index: int) -> Any:
        if index < 0 or index >= len(self._items):
            raise IndexError(index)
        value = self._items[index]
        if isinstance(value, dict) and value.get("protocol") == "putdata-read-pixel":
            return _putdata_read_pixel(value, self._bindings)
        if isinstance(value, dict) and value.get("protocol") == "putdata-raise":
            raise RuntimeError(value["message"])
        return value


class PutDataListMutationValue:
    """Float-convertible value that mutates a later item in its source list."""

    def __init__(
        self,
        items: list[Any],
        *,
        target_index: int,
        replacement: Any,
        return_value: float,
    ):
        self._items = items
        self._target_index = target_index
        self._replacement = replacement
        self._return_value = return_value

    def __float__(self) -> float:
        self._items[self._target_index] = self._replacement
        return self._return_value


class PutDataImagePixelCoercion:
    """Float/index callback that reads a pixel through the public Image API."""

    def __init__(self, value: dict[str, Any], bindings: dict[str, Any]):
        self._value = value
        self._bindings = bindings

    def __float__(self) -> float:
        return float(_putdata_read_pixel(self._value, self._bindings))

    def __index__(self) -> int:
        return int(_putdata_read_pixel(self._value, self._bindings))


class PutDataGetItemOnlyValue:
    """Nested sequence protocol object without ``__len__`` or ``__iter__``."""

    def __init__(self, value: Any):
        self._value = value

    def __getitem__(self, index: int) -> Any:
        if index == 0:
            return self._value
        raise IndexError(index)


class PutDataIteratorOnlyValue:
    """Iterable input that deliberately lacks the Python sequence protocol."""

    def __init__(self, items: list[Any]):
        self._items = items

    def __iter__(self):
        return iter(self._items)


class PutDataBytesSubclass(bytes):
    """Bytes subclass with independent raw storage, length, and iteration."""

    def __new__(
        cls,
        values: list[int],
        reported_length: int,
        iteration_values: list[int],
    ):
        value = super().__new__(cls, bytes(values))
        value._reported_length = reported_length
        value._iteration_values = iteration_values
        return value

    def __len__(self) -> int:
        return self._reported_length

    def __iter__(self):
        return iter(self._iteration_values)


def _putdata_read_pixel(value: dict[str, Any], bindings: dict[str, Any]) -> Any:
    image = bindings[value["image_step_id"]]
    pixel = image.getpixel(tuple(value["xy"]))
    channel = value.get("channel")
    if channel is not None:
        pixel = pixel[channel] if isinstance(pixel, tuple) else pixel
    return pixel


def _decode_putdata_mutation_container(
    value: dict[str, Any],
    *,
    side: str,
    preserve_lists: bool,
    bindings: dict[str, Any] | None,
) -> Any:
    items = [
        decode_literal(item, side=side, preserve_lists=preserve_lists, bindings=bindings)
        for item in value["items"]
    ]
    mutation = value["mutation"]
    mutator = PutDataListMutationValue(
        items,
        target_index=mutation["target_index"],
        replacement=decode_literal(
            mutation["replacement"],
            side=side,
            preserve_lists=preserve_lists,
            bindings=bindings,
        ),
        return_value=mutation["return_value"],
    )
    items[mutation["trigger_index"]] = mutator
    if value["container"] == "list":
        return items
    return PutDataDynamicSequenceValue(
        items,
        bindings=bindings or {},
        reported_length=value.get("reported_length"),
    )


class PutDataCustomIndexValue:
    """Public scalar with ``__index__`` used to test putdata ordering."""

    def __init__(self, value: int):
        self._value = value

    def __index__(self) -> int:
        return self._value


class PublicIndexValue:
    """Public integer-like scalar exposing only Python's ``__index__``."""

    def __init__(self, value: int):
        self._value = value

    def __index__(self) -> int:
        return self._value


class PublicIndexErrorValue:
    """Public scalar whose ``__index__`` raises a requested Python error."""

    def __init__(self, error_type: str):
        self._error_type = error_type

    def __index__(self) -> int:
        error = {
            "AttributeError": AttributeError,
            "ValueError": ValueError,
        }.get(self._error_type)
        if error is None:
            raise ValueError("public-index-error requires AttributeError or ValueError")
        raise error("custom __index__ failure")


class FalseyFontValue:
    """Custom font value whose truthiness selects ImageText's default font."""

    def __bool__(self) -> bool:
        return False


class CustomFontMaskValue:
    """Truthy custom Font with a configured getmask2 result protocol."""

    def __init__(self, result_count: int | None, duplicate_keyword: str | None):
        self._result_count = result_count
        self._duplicate_keyword = duplicate_keyword

    def __bool__(self) -> bool:
        return True

    def getbbox(self, text: str | bytes, *_args: Any, **_kwargs: Any) -> tuple[int, int, int, int]:
        return (0, 0, max(1, len(text)), 8)

    def getmask2(self, *_args: Any, **_kwargs: Any) -> list[Any]:
        return [None] * (self._result_count or 0)


def decode_numpy_array(value: dict[str, Any]) -> Any:
    """Build a real buffer-backed array for valid ``fromarray`` parity."""

    import numpy as np

    data = base64.b64decode(value["data_base64"])
    array = np.frombuffer(data, dtype=np.dtype(value["typestr"]))
    return array.reshape(tuple(value["shape"]))


class DeformerValue:
    """Fixed object implementing Pillow's public getmesh protocol."""

    def __init__(self, descriptor: dict[str, Any]):
        self._mesh = descriptor["mesh"]

    def getmesh(self, image: Any) -> Any:
        return self._mesh


def decode_outline(value: dict[str, Any], *, side: str) -> Any:
    """Construct an Outline through each side's public ImageDraw surface."""

    # Both sides expose the public ``PIL`` path.  The subprocess environment
    # selects which implementation owns that path, so an outline is decoded
    # through the same import a downstream application uses.
    module_name = "PIL.ImageDraw"
    outline = getattr(importlib.import_module(module_name), "Outline")()
    for command in value["commands"]:
        method = getattr(outline, command["name"])
        arguments = [decode_literal(item, side=side) for item in command["args"]]
        method(*arguments)
    return outline


def decode_literal(
    value: Any,
    *,
    side: str = "source",
    preserve_lists: bool = False,
    bindings: dict[str, Any] | None = None,
) -> Any:
    if isinstance(value, list):
        converted = [
            decode_literal(
                item,
                side=side,
                preserve_lists=preserve_lists,
                bindings=bindings,
            )
            for item in value
        ]
        # JSON has one sequence representation.  The public Pillow contract
        # accepts both list and tuple for these values, while the PyO3 target
        # exposes tuples for size/box/bands/matrices/coordinates.  Canonicalize
        # the language-neutral sequence for both independent adapters so a
        # Python implementation detail does not make setup itself not-run.
        return converted if preserve_lists else tuple(converted)
    if isinstance(value, dict):
        protocol = value.get("protocol")
        if protocol == "falsey-font":
            if set(value) != {"protocol"}:
                raise ValueError("falsey-font protocol accepts no extra fields")
            return FalseyFontValue()
        if protocol == "custom-font-mask":
            result_count = value.get("result_count")
            duplicate_keyword = value.get("duplicate_keyword")
            if result_count not in {0, 1, 3, None} or duplicate_keyword not in {
                None,
                "start",
            }:
                raise ValueError("custom-font-mask protocol has unsupported behavior")
            return CustomFontMaskValue(result_count, duplicate_keyword)
        if protocol == "invalid-argument-type":
            if set(value) != {"protocol", "value"}:
                raise ValueError(
                    "invalid-argument-type requires only a value field"
                )
            return decode_literal(
                value["value"],
                side=side,
                preserve_lists=preserve_lists,
                bindings=bindings,
            )
        if protocol == "putdata-mutation-container":
            return _decode_putdata_mutation_container(
                value,
                side=side,
                preserve_lists=preserve_lists,
                bindings=bindings,
            )
        if protocol == "putdata-sequence":
            items = [
                decode_literal(
                    item,
                    side=side,
                    preserve_lists=preserve_lists,
                    bindings=bindings,
                )
                for item in value["items"]
            ]
            return PutDataDynamicSequenceValue(
                items,
                bindings=bindings or {},
                reported_length=value["reported_length"],
            )
        if protocol == "putdata-iterator-only":
            return PutDataIteratorOnlyValue(
                [
                    decode_literal(
                        item,
                        side=side,
                        preserve_lists=preserve_lists,
                        bindings=bindings,
                    )
                    for item in value["items"]
                ]
            )
        if protocol == "putdata-bytes-subclass":
            return PutDataBytesSubclass(
                value["values"],
                value["reported_length"],
                value["iteration"],
            )
        if protocol == "putdata-getitem-only":
            return PutDataGetItemOnlyValue(
                decode_literal(
                    value["value"],
                    side=side,
                    preserve_lists=preserve_lists,
                    bindings=bindings,
                )
            )
        if protocol == "putdata-image-pixel-coercion":
            if bindings is None:
                raise ValueError("putdata image pixel coercion requires workflow bindings")
            return PutDataImagePixelCoercion(value, bindings)
        if protocol == "paste-convert-override":
            if bindings is None:
                raise ValueError("paste convert override requires workflow bindings")
            try:
                image = bindings[value["image_step_id"]]
            except KeyError as exc:
                raise ValueError("paste convert override references an unknown image") from exc

            def return_same_image(_mode: Any) -> Any:
                return image

            # This is a deliberate instance-level override, matching the
            # subclass behavior observed in Pillow's Image.paste wrapper.
            image.convert = return_same_image
            return image
        if protocol == "font-metric-override":
            if bindings is None:
                raise ValueError("font metric override requires workflow bindings")
            try:
                font = bindings[value["font_step_id"]]
            except KeyError as exc:
                raise ValueError("font metric override references an unknown font") from exc
            method = value.get("method", "getbbox")
            if method not in {"getbbox", "getlength"}:
                raise ValueError("font metric override has an unsupported method")
            raise_on_call = value.get("raise_on_call")
            if raise_on_call is not None and (
                not isinstance(raise_on_call, int)
                or isinstance(raise_on_call, bool)
                or raise_on_call < 1
            ):
                raise ValueError("font metric override call index must be a positive integer")
            calls = 0

            def metric(text: str | bytes, *_args: Any) -> Any:
                nonlocal calls
                calls += 1
                if calls == raise_on_call:
                    raise ValueError(f"custom {method} failure")
                if method == "getbbox":
                    return (0, 0, len(text) * 10, 8)
                return float(len(text) * 10)

            # Instance assignment mirrors a user override. Text.wrap must
            # preserve this public metric protocol instead of using native
            # FreeType metrics directly. Draw.textlength uses the same route.
            setattr(font, method, metric)
            return font
        if protocol == "image-text-subclass-hook-override":
            if bindings is None:
                raise ValueError("ImageText subclass override requires workflow bindings")
            try:
                text_object = bindings[value["text_step_id"]]
            except KeyError as exc:
                raise ValueError(
                    "ImageText subclass override references an unknown Text object"
                ) from exc
            raise_on_call = value.get("raise_on_call")
            if raise_on_call is not None and (
                type(raise_on_call) is not int or raise_on_call < 1
            ):
                raise ValueError(
                    "ImageText subclass override call index must be a positive integer"
                )
            method = value.get("method", "_get_bbox")
            calls = 0

            def should_raise() -> None:
                nonlocal calls
                calls += 1
                if calls == raise_on_call:
                    raise ValueError("custom getbbox failure")

            def getbbox(
                self: Any, text: str | bytes, *_args: Any
            ) -> tuple[int, int, int, int]:
                should_raise()
                return (0, 0, len(text) * 10, 8)

            def getfontmode(self: Any) -> str:
                should_raise()
                return value.get("fontmode", "L")

            def split(
                self: Any,
                xy: Any = (0, 0),
                anchor: Any = None,
                align: str = "left",
                lines: Any = None,
            ) -> list[Any]:
                should_raise()
                positioned = text_base._split(
                    self, xy=xy, anchor=anchor, align=align, lines=lines
                )
                y_offset = value.get("y_offset", 0)
                return [
                    type(line)(line.x, line.y + y_offset, line.anchor, line.text)
                    for line in positioned
                ]

            text_base = type(text_object)
            overrides = {
                "_get_bbox": getbbox,
                "_get_fontmode": getfontmode,
                "_split": split,
            }
            text_subclass = type(
                f"{text_base.__name__}ParityHookSubclass",
                (text_base,),
                {method: overrides[method]},
            )
            text_object.__class__ = text_subclass
            return value["width"]
        if protocol in {"putdata-read-pixel", "putdata-raise"}:
            # The sequence adapter evaluates these protocol records when the
            # source's __getitem__ is called, preserving materialization order.
            return value
        if protocol == "outline":
            return decode_outline(value, side=side)
        if protocol == "numpy-array":
            return decode_numpy_array(value)
        if protocol == "array-interface":
            return ArrayInterfaceValue(value)
        if protocol == "buffered-array-interface":
            return BufferedArrayInterfaceValue(value)
        if protocol == "sequence":
            items = value.get("items")
            if not isinstance(items, list):
                raise ValueError("sequence requires an items list")
            return PublicSequenceValue(
                tuple(
                    decode_literal(
                        item,
                        side=side,
                        preserve_lists=preserve_lists,
                        bindings=bindings,
                    )
                    for item in items
                )
            )
        if protocol == "putdata-custom-index":
            value = value.get("value")
            if not isinstance(value, int) or isinstance(value, bool):
                raise ValueError("putdata-custom-index requires an integer value")
            return PutDataCustomIndexValue(value)
        if protocol == "public-index":
            value = value.get("value")
            if not isinstance(value, int) or isinstance(value, bool):
                raise ValueError("public-index requires an integer value")
            return PublicIndexValue(value)
        if protocol == "public-index-error":
            error_type = value.get("error_type")
            if error_type not in {"AttributeError", "ValueError"}:
                raise ValueError(
                    "public-index-error requires AttributeError or ValueError"
                )
            return PublicIndexErrorValue(error_type)
        if protocol == "list":
            items = value.get("items")
            if not isinstance(items, list):
                raise ValueError("list requires an items list")
            return [
                decode_literal(
                    item,
                    side=side,
                    preserve_lists=preserve_lists,
                    bindings=bindings,
                )
                for item in items
            ]
        if protocol == "getmesh":
            return DeformerValue(value)
        if protocol == "public-class":
            surface = value.get("surface")
            name = value.get("name")
            if not isinstance(surface, str) or not isinstance(name, str):
                raise ValueError(
                    "public-class requires string surface and name"
                )
            return getattr(import_surface(side, surface), name)
        if protocol == "image-with-info":
            # Input-only public object construction, identical on both sides.
            # This permits metadata-bearing receivers without storing any
            # expected result or using either implementation as a substitute.
            image = import_surface(side, "PIL.Image").new(
                value["mode"], tuple(value["size"]),
                decode_literal(value.get("color"), side=side),
            )
            metadata = decode_literal(value["info"], side=side)
            if value.get("assignment", "update") == "replace":
                image.info = metadata
            else:
                image.info.update(metadata)
            return image
        if protocol == "text-repeat":
            text = value.get("text")
            repeat = value.get("repeat")
            if (
                not isinstance(text, str)
                or not isinstance(repeat, int)
                or isinstance(repeat, bool)
                or repeat < 1
            ):
                raise ValueError("text-repeat requires text and a positive repeat")
            return text * repeat
        return {key: decode_literal(item, side=side) for key, item in value.items()}
    return value


class _NamedMemoryFile(io.BytesIO):
    """A file-like input or output whose bytes stay in process memory."""

    def __init__(self, data: bytes, name: str):
        super().__init__(data)
        self.name = name


class _MemoryDirectory:
    """Raise a directory error without creating an on-disk directory."""

    def __init__(self, name: str):
        self.name = name

    def read(self, _size: int = -1) -> bytes:
        raise IsADirectoryError(errno.EISDIR, os.strerror(errno.EISDIR), self.name)

    def write(self, _data: bytes) -> int:
        raise IsADirectoryError(errno.EISDIR, os.strerror(errno.EISDIR), self.name)


class _MissingMemoryFile:
    """Raise the normal missing-file error without probing a host path."""

    def __init__(self, name: str):
        self.name = name

    def read(self, _size: int = -1) -> bytes:
        raise FileNotFoundError(errno.ENOENT, os.strerror(errno.ENOENT), self.name)


class AssetStore:
    def __init__(
        self,
        assets: list[dict[str, Any]],
        root: Path,
        tempdir: Path | str,
        stored_contents: dict[str, str] | None = None,
    ):
        self._assets = {asset["id"]: asset for asset in assets}
        self._root = root
        self._tempdir = tempdir
        self._memory_only = stored_contents is not None
        self._resolved: dict[str, Any] = {}
        unknown_stored_assets = set(stored_contents or {}) - set(self._assets)
        if unknown_stored_assets:
            raise ValueError(
                "stored workflow content references unknown asset IDs: "
                + ", ".join(sorted(unknown_stored_assets))
            )
        self._stored_contents = {
            asset_id: base64.b64decode(encoded, validate=True)
            for asset_id, encoded in (stored_contents or {}).items()
        }

    def resolve(self, asset_id: str) -> Any:
        asset = self._assets.get(asset_id)
        if asset is None:
            raise ValueError(f"unknown workflow asset: {asset_id}")
        if asset_id in self._resolved and not self._is_fresh_memory_file(asset):
            return self._resolved[asset_id]
        kind = asset["kind"]
        if kind == "ref":
            if asset_id in self._stored_contents:
                value = self._materialize_asset(
                    asset_id,
                    self._stored_contents[asset_id],
                    Path(asset["path"]).suffix,
                    filename=str(self._root / asset["path"]),
                )
            elif self._memory_only:
                raise ValueError(f"database case omitted bytes for asset {asset_id!r}")
            else:
                value = str(self._root / asset["path"])
        elif kind == "ref_bytes":
            if asset_id in self._stored_contents:
                value = self._stored_contents[asset_id]
            elif self._memory_only:
                raise ValueError(f"database case omitted bytes for asset {asset_id!r}")
            else:
                value = (self._root / asset["path"]).read_bytes()
        elif kind == "inline":
            if asset.get("encoding") != "base64":
                raise ValueError(f"unsupported inline encoding: {asset_id}")
            value = base64.b64decode(asset["data"])
            if asset.get("media_type", "").startswith("image/"):
                # Image.open's public fp contract is a path or stream, not
                # raw encoded bytes. Present them as named in-memory streams
                # while retaining their content digest in the input identity.
                suffix = "." + asset["media_type"].split("/", 1)[1]
                value = self._materialize_asset(asset_id, value, suffix)
        elif kind == "missing":
            value = (
                _MissingMemoryFile(self._workspace_name(asset["path"]))
                if self._memory_only
                else self._workspace_name(asset["path"])
            )
        elif kind == "builtin":
            value = self._builtin(asset["name"], asset_id)
        else:
            raise ValueError(f"unsupported asset kind: {kind}")
        if not self._is_fresh_memory_file(asset):
            self._resolved[asset_id] = value
        return value

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def _is_fresh_memory_file(self, asset: dict[str, Any]) -> bool:
        if not self._memory_only:
            return False
        if asset["kind"] == "ref":
            return True
        if asset["kind"] == "inline":
            return asset.get("media_type", "").startswith("image/")
        name = asset.get("name")
        return (
            asset["kind"] == "builtin"
            and isinstance(name, str)
            and name.startswith("encoded-")
            and builtin_asset_sha256(name) is not None
        )

    def prepare_timed_input_assets(self) -> None:
        """Load serialized byte fixtures before timing public workflow calls."""
        for asset_id, asset in self._assets.items():
            if asset.get("kind") in {"inline", "ref_bytes"}:
                self.resolve(asset_id)

    def _workspace_name(self, relative: str) -> str:
        return f"{str(self._tempdir).rstrip('/')}/{relative}"

    def _materialize_asset(
        self,
        asset_id: str,
        data: bytes,
        suffix: str,
        *,
        filename: str | None = None,
    ) -> Any:
        if self._memory_only:
            return _NamedMemoryFile(
                data,
                filename or self._workspace_name(f"{asset_id}{suffix}"),
            )
        path = self._tempdir / f"{asset_id}{suffix}"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return str(path)

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def _builtin(self, name: str, asset_id: str) -> Any:
        expected_digest = builtin_asset_sha256(name)
        if expected_digest is not None:
            content = self._stored_contents.get(asset_id)
            if content is None:
                raise ValueError(
                    f"PostgreSQL omitted built-in parity input {name!r}"
                )
            if sha256_bytes(content) != expected_digest:
                raise ValueError(f"PostgreSQL built-in parity input changed: {name!r}")
            if name in {
                "frombytes-rgb-bytearray",
                "frombytes-rgb-throughput-bytearray",
            }:
                return bytearray(content)
            if name.endswith("-input-stream"):
                return io.BytesIO(content)
            return self._materialize_asset(asset_id, content, ".bin")
        if name == "temporary-output-path":
            if self._memory_only:
                return _NamedMemoryFile(
                    b"", self._workspace_name(f"{asset_id}.out")
                )
            return str(self._tempdir / f"{asset_id}.out")
        if name == "temporary-output-no-extension-path":
            if self._memory_only:
                return _NamedMemoryFile(b"", self._workspace_name(asset_id))
            return str(self._tempdir / asset_id)
        if name == "read-only-directory":
            if self._memory_only:
                return _MemoryDirectory(self._workspace_name(f"{asset_id}.dir"))
            path = self._tempdir / f"{asset_id}.dir"
            path.mkdir(parents=True, exist_ok=True)
            return str(path)
        if name == "identity-callable":
            return lambda value: value
        if name == "clamp-shift-callable":
            # Return values outside the [0, 255] LUT range so both adapters
            # exercise Pillow's CLIP8 saturation in `_imaging.c::_point`.
            return lambda value: value + 100
        if name == "point-affine-shift-callable":
            return lambda value: value + 1
        if name == "point-affine-scale-callable":
            return lambda value: value * 0.5
        if name == "point-byte-float-callable":
            return lambda value: value + 0.5
        if name == "color3dlut-generate-identity":
            return lambda *values: tuple(values[:3])
        if name == "color3dlut-transform-identity":
            return lambda *values: tuple(values[-3:])
        if name == "color3dlut-transform-rgba":
            return lambda *values: tuple(values[-3:]) + (1.0,)
        if name == "color3dlut-short-result":
            return lambda *values: tuple(values[:2])
        if name in {"font-byte-stream", "in-memory-byte-stream"}:
            return io.BytesIO()
        raise ValueError(f"unsupported builtin asset: {name}")


SOURCE_MODULES = {
    "PIL": "PIL",
    "PIL.Image": "PIL.Image",
    "PIL.ImageChops": "PIL.ImageChops",
    "PIL.ImageColor": "PIL.ImageColor",
    "PIL.ImageDraw": "PIL.ImageDraw",
    "PIL.ImageEnhance": "PIL.ImageEnhance",
    "PIL.ImageFilter": "PIL.ImageFilter",
    "PIL.ImageFont": "PIL.ImageFont",
    "PIL.ImageText": "PIL.ImageText",
    "PIL.ImageShow": "PIL.ImageShow",
    "PIL.ImageOps": "PIL.ImageOps",
    "PIL.ImagePalette": "PIL.ImagePalette",
    "PIL.ImageSequence": "PIL.ImageSequence",
    "PIL.ImageStat": "PIL.ImageStat",
}

TARGET_MODULES = {
    # The oracle and replacement intentionally share the public module names.
    # ``_run_side_subprocess_batch`` gives only the target process the
    # checkout's ``python/`` path, so these imports cannot resolve to the
    # target while the Pillow oracle is running.
    "PIL": "PIL",
    "PIL.Image": "PIL.Image",
    "PIL.ImageChops": "PIL.ImageChops",
    "PIL.ImageColor": "PIL.ImageColor",
    "PIL.ImageDraw": "PIL.ImageDraw",
    "PIL.ImageEnhance": "PIL.ImageEnhance",
    "PIL.ImageFilter": "PIL.ImageFilter",
    "PIL.ImageFont": "PIL.ImageFont",
    "PIL.ImageText": "PIL.ImageText",
    "PIL.ImageShow": "PIL.ImageShow",
    "PIL.ImageOps": "PIL.ImageOps",
    "PIL.ImagePalette": "PIL.ImagePalette",
    "PIL.ImageSequence": "PIL.ImageSequence",
    "PIL.ImageStat": "PIL.ImageStat",
}

TARGET_TYPES = {
    "PIL.GpuBatchExecutor": ("pillow_rs.gpu_batch", "GpuBatchExecutor"),
    "PIL.Image.Image": ("PIL.Image", "Image"),
    "PIL.ImageDraw.ImageDraw": ("PIL.ImageDraw", "ImageDraw"),
    "PIL.ImageText.Text": ("PIL.ImageText", "Text"),
    "PIL.ImageEnhance.Brightness": ("PIL.ImageEnhance", "Brightness"),
    "PIL.ImageEnhance.Color": ("PIL.ImageEnhance", "Color"),
    "PIL.ImageEnhance.Contrast": ("PIL.ImageEnhance", "Contrast"),
    "PIL.ImageEnhance.Sharpness": ("PIL.ImageEnhance", "Sharpness"),
    "PIL.ImageFilter.BoxBlur": ("PIL.ImageFilter", "BoxBlur"),
    "PIL.ImageFilter.Color3DLUT": ("PIL.ImageFilter", "Color3DLUT"),
    "PIL.ImageFilter.GaussianBlur": ("PIL.ImageFilter", "GaussianBlur"),
    "PIL.ImageFilter.Kernel": ("PIL.ImageFilter", "Kernel"),
    "PIL.ImageFilter.MaxFilter": ("PIL.ImageFilter", "MaxFilter"),
    "PIL.ImageFilter.MedianFilter": ("PIL.ImageFilter", "MedianFilter"),
    "PIL.ImageFilter.MinFilter": ("PIL.ImageFilter", "MinFilter"),
    "PIL.ImageFilter.ModeFilter": ("PIL.ImageFilter", "ModeFilter"),
    "PIL.ImageFilter.RankFilter": ("PIL.ImageFilter", "RankFilter"),
    "PIL.ImageFilter.UnsharpMask": ("PIL.ImageFilter", "UnsharpMask"),
    "PIL.ImageFont.FreeTypeFont": ("PIL.ImageFont", "FreeTypeFont"),
    "PIL.ImageFont.ImageFont": ("PIL.ImageFont", "ImageFont"),
    "PIL.ImageFont.TransposedFont": ("PIL.ImageFont", "TransposedFont"),
    "PIL.ImagePalette.ImagePalette": ("PIL.ImagePalette", "ImagePalette"),
    "PIL.ImageSequence.Iterator": ("PIL.ImageSequence", "Iterator"),
    "PIL.ImageStat.Stat": ("PIL.ImageStat", "Stat"),
}


def import_surface(side: str, surface: str) -> Any:
    if side == "source":
        if surface in SOURCE_MODULES:
            return importlib.import_module(SOURCE_MODULES[surface])
        parts = surface.rsplit(".", 1)
        module = importlib.import_module(SOURCE_MODULES[parts[0]])
        return getattr(module, parts[1])
    if surface in TARGET_MODULES:
        return importlib.import_module(TARGET_MODULES[surface])
    if surface in TARGET_TYPES:
        module_name, attr = TARGET_TYPES[surface]
        return getattr(importlib.import_module(module_name), attr)
    raise KeyError(f"unsupported target surface: {surface}")


def operation_definition(
    operation_index: dict[tuple[str, str], dict[str, Any]],
    surface: str,
    operation: str,
) -> dict[str, Any]:
    try:
        return operation_index[(surface, operation)]
    except KeyError as exc:
        raise KeyError(f"workflow references unknown operation {surface}.{operation}") from exc


def resolve_descriptor(
    descriptor: dict[str, Any],
    bindings: dict[str, Any],
    assets: AssetStore,
    *,
    side: str,
    preserve_lists: bool = False,
) -> Any:
    kind = descriptor["kind"]
    if kind == "literal":
        value = descriptor.get("value")
        if isinstance(value, dict) and value.get("protocol") == "capture-viewer":
            return build_capture_viewer(
                value,
                side=side,
                bindings=bindings,
                import_surface=import_surface,
            )
        if (
            isinstance(value, dict)
            and value.get("protocol") == "capture-platform-viewer"
        ):
            return build_platform_viewer(
                value,
                side=side,
                bindings=bindings,
                import_surface=import_surface,
            )
        return decode_literal(
            value,
            side=side,
            preserve_lists=preserve_lists,
            bindings=bindings,
        )
    if kind == "binding":
        return bindings[descriptor["step_id"]]
    if kind == "bindings":
        return [bindings[step_id] for step_id in descriptor["step_ids"]]
    if kind == "asset":
        return assets.resolve(descriptor["asset_id"])
    raise ValueError(f"unsupported workflow descriptor: {kind}")


def _call_arguments(
    opdef: dict[str, Any],
    descriptors: dict[str, dict[str, Any]],
    bindings: dict[str, Any],
    assets: AssetStore,
    *,
    side: str,
) -> tuple[list[Any], dict[str, Any]]:
    params = {param["id"]: param for param in opdef["source"]["parameters"]}
    # ``PIL.Image.eval(image, *args)`` is declared with a positional-or-keyword
    # image parameter followed by variadic LUT arguments. Passing the image as
    # a keyword and then expanding ``args`` makes Python report "multiple
    # values for argument 'image'". Keep the public signature metadata intact,
    # but emit this one mixed call positionally, as Pillow callers do.
    force_eval_positional = opdef["source"].get("path") == "PIL.Image.eval"
    # ``Image.Image.tobytes(encoder_name, *args)`` has the same mixed
    # positional shape. If ``encoder_name`` is emitted as a keyword while
    # ``args`` is expanded positionally, Python binds the first variadic value
    # to ``encoder_name`` and raises before the target implementation runs.
    force_tobytes_positional = (
        opdef["source"].get("path") == "PIL.Image.Image.tobytes"
        and "encoder_name" in descriptors
        and "args" in descriptors
    )
    force_frombytes_positional = (
        opdef["source"].get("path")
        in {"PIL.Image.frombytes", "PIL.Image.Image.frombytes"}
        and "args" in descriptors
    )
    positional: list[Any] = []
    keywords: dict[str, Any] = {}
    handled: set[str] = set()
    if force_frombytes_positional:
        # ``frombytes(..., *args)`` receives raw decoder arguments after its
        # ordinary parameters. Keep every preceding parameter positional so
        # the first raw decoder argument cannot bind to ``mode`` or another
        # earlier parameter a second time.
        for param in opdef["source"]["parameters"]:
            if param["style"] == "variadic_positional":
                break
            name = param["id"]
            if param["style"] not in {"positional", "positional_or_keyword"}:
                continue
            if name in descriptors:
                value = resolve_descriptor(
                    descriptors[name], bindings, assets, side=side
                )
            else:
                omission = param.get("omission", {})
                if omission.get("kind") != "literal":
                    continue
                value = omission["value"]
            positional.append(value)
            handled.add(name)
        positional.extend(
            resolve_descriptor(descriptors["args"], bindings, assets, side=side)
        )
        handled.add("args")
    elif force_tobytes_positional:
        encoder_descriptor = descriptors.get(
            "encoder_name", {"kind": "literal", "value": "raw"}
        )
        positional.append(
            resolve_descriptor(encoder_descriptor, bindings, assets, side=side)
        )
        positional.extend(
            resolve_descriptor(descriptors["args"], bindings, assets, side=side)
        )
        handled.update({"encoder_name", "args"})
    for name, descriptor in descriptors.items():
        if name in handled:
            continue
        # ``ImageStat.Stat`` deliberately accepts an exact ``list`` as a
        # precomputed histogram.  The generic JSON decoder canonicalizes
        # sequences to tuples for PyO3 coordinate/size parameters, but doing
        # that here changes this public type check into the same adapter-level
        # TypeError on both sides and prevents the Rust path from running.
        preserve_lists = (
            opdef["source"].get("path") == "PIL.ImageStat.Stat"
            and name == "image_or_list"
            and descriptor.get("kind") == "literal"
        )
        # ImageFont.FreeTypeFont.set_variation_by_axes has a list-only public
        # contract. Preserve that host sequence so the fixture reaches the
        # Rust variation setter instead of failing in the PyO3 type adapter.
        preserve_lists = preserve_lists or (
            opdef["source"].get("path")
            == "PIL.ImageFont.FreeTypeFont.set_variation_by_axes"
            and name == "axes"
            and descriptor.get("kind") == "literal"
        )
        # Image.open declares ``formats`` as list[str] | tuple[str, ...].
        # Preserve an explicit list so the PyO3 adapter's public list arm is
        # input-reachable; generic sequence inputs remain tuple-canonicalized.
        preserve_lists = preserve_lists or (
            opdef["source"].get("path") == "PIL.Image.open"
            and name == "formats"
            and descriptor.get("kind") == "literal"
            and isinstance(descriptor.get("value"), list)
        )
        value = resolve_descriptor(
            descriptor,
            bindings,
            assets,
            side=side,
            preserve_lists=preserve_lists,
        )
        param = params.get(name, {})
        if (
            side == "source"
            and name == "resample"
            and descriptor.get("kind") == "literal"
            and isinstance(value, str)
            and "enum" in param.get("value_types", [])
            and value in {"NEAREST", "LANCZOS", "BILINEAR", "BICUBIC", "BOX", "HAMMING"}
        ):
            # The input language records enum members by their stable public
            # name. Pillow materializes that name as an IntEnum, while the
            # target facade intentionally exposes the same member as a string
            # and lets Rust own the normalization. Keep this conversion in
            # the parity adapter so both sides receive the same public enum
            # member without teaching the Python wrapper test logic.
            value = getattr(import_surface("source", "PIL.Image").Resampling, value)
        style = param.get("style", "positional_or_keyword")
        if style == "positional" or (
            force_eval_positional and style == "positional_or_keyword"
        ):
            positional.append(value)
        elif style == "variadic_positional":
            # ``Image.eval`` declares ``args`` as variadic for inventory
            # compatibility, but its callable form receives one function,
            # not an iterable of arguments. Preserve that public callable
            # input while still expanding the tuple/list LUT representation.
            if force_eval_positional and callable(value):
                positional.append(value)
            else:
                positional.extend(value)
        elif style == "variadic_keyword":
            if not isinstance(value, dict):
                raise TypeError(f"variadic keyword argument {name} must be a mapping")
            keywords.update(value)
        else:
            keywords[name] = value
    return positional, keywords


def should_lock_target_backend(side: str) -> bool:
    """Return whether this strict target run must force lazy image routing."""

    return side == "target" and STRICT_TARGET_BACKEND and not BENCHMARK_ADAPTER


def call_workflow_step(
    side: str,
    step: dict[str, Any],
    opdef: dict[str, Any],
    bindings: dict[str, Any],
    assets: AssetStore,
    *,
    lock_backend: bool = True,
    pipeline_telemetry_api: Any | None = None,
) -> Any:
    receiver_desc = step.get("receiver")
    receiver = (
        resolve_descriptor(receiver_desc, bindings, assets, side=side)
        if receiver_desc is not None
        else None
    )
    positional, keywords = _call_arguments(
        opdef, step.get("arguments", {}), bindings, assets
        , side=side
    )
    operation = step["operation"]
    if should_lock_target_backend(side) and lock_backend:
        # Strict capability audits must lock every image participating in a
        # workflow before Python enters the public operation.  Locking only
        # ``tobytes`` misses static functions (for example ImageChops) and
        # non-byte observations (for example Image.size), allowing their
        # lazy inputs to be evaluated by automatic CPU segmentation first.
        lock_target_image_pipeline(receiver)
        for value in positional:
            lock_target_workflow_value(value)
        for value in keywords.values():
            lock_target_workflow_value(value)
    with pipeline_telemetry_origin(pipeline_telemetry_api, side, step):
        return _invoke_workflow_step(
            side, step, opdef, receiver, positional, keywords
        )


@contextmanager
def pipeline_telemetry_origin(
    telemetry_api: Any | None, side: str, step: dict[str, Any]
) -> Iterable[None]:
    """Attach the exact public workflow owner while the target call runs."""

    setter = (
        getattr(telemetry_api, "set_pipeline_telemetry_origin", None)
        if side == "target" and telemetry_api is not None
        else None
    )
    if not callable(setter):
        yield
        return
    previous = setter(step["step_id"], step["surface"], step["operation"])
    try:
        yield
    finally:
        setter(*(previous or (None, None, None)))


def _invoke_workflow_step(
    side: str,
    step: dict[str, Any],
    opdef: dict[str, Any],
    receiver: Any,
    positional: list[Any],
    keywords: dict[str, Any],
) -> Any:
    operation = step["operation"]
    if opdef["kind"] == "property_get":
        if receiver is None:
            raise TypeError(f"property {operation} requires a receiver")
        return getattr(receiver, operation)
    if opdef["kind"] == "constant":
        return getattr(import_surface(side, step["surface"]), operation)
    if (
        step["surface"] == "PIL.Image.Image"
        and operation == "tobytes"
        and receiver is not None
        and type(receiver).__name__ == "ImagingCore"
    ):
        # ``bytes(image.getdata())`` is a public observation of the returned
        # ImagingCore, not Image.Image.tobytes(). Reuse the existing bytes
        # result contract while invoking the receiver's actual public bytes
        # protocol on both oracle and target.
        return bytes(receiver)
    if receiver is not None:
        callable_value = getattr(receiver, operation)
    else:
        callable_value = getattr(import_surface(side, step["surface"]), operation)
    # A few source inventories classify public constants under the same
    # namespace/type bucket as constructors.  The value itself is the public
    # step result; attempting to call a string would turn a valid constant
    # workflow into an adapter-only ``TypeError``.
    if not callable(callable_value):
        return callable_value
    if side == "target" and step["surface"] == "PIL.Image.Image" and operation == "filter" and "filter" in keywords:
        # Pillow names this public parameter ``filter``; the thin target
        # facade avoids shadowing the Python built-in and calls it
        # ``filter_type``.  The workflow and manifest retain the oracle name.
        keywords["filter_type"] = keywords.pop("filter")
    return callable_value(*positional, **keywords)


def lock_target_image_pipeline(value: Any) -> Any:
    """Force benchmark materialization through the sole active backend."""

    rust_image = getattr(value, "_rust_image", None)
    lock = getattr(rust_image, "lock_active_backend", None)
    if callable(lock):
        # The Rust binding locks the existing handle in place. Replacing the
        # wrapper's handle here would detach retained live views such as
        # getdata() sequences from later in-place mutations.
        lock()
    return value


def lock_target_workflow_value(value: Any) -> None:
    """Lock target images nested in public workflow argument containers."""

    # Exact built-in scalars cannot carry an image pipeline. Strict backend
    # checks should not probe their attributes on every timed constructor or
    # operation call.
    if type(value) in (bool, int, float, complex, str, bytes, bytearray, type(None)):
        return
    if isinstance(value, (list, tuple)):
        for item in value:
            lock_target_workflow_value(item)
        return
    if isinstance(value, dict):
        for item in value.values():
            lock_target_workflow_value(item)
        return
    lock_target_image_pipeline(value)


def _metadata(value: Any, name: str) -> Any:
    try:
        return json_safe(getattr(value, name))
    except Exception:
        return None


# VERIFY: source=reviewed@2026-11-22; parity=pass@migration-parity-4c5d34d7b71049b6a1d55c9485e0e1e8; benchmark=n/a
def _serialized_palette(value: Any) -> Any:
    """Serialize the public palette table instead of its opaque wrapper."""

    if getattr(value, "mode", None) not in {"P", "PA"}:
        return None
    getpalette = getattr(value, "getpalette", None)
    if not callable(getpalette):
        return None
    try:
        palette = getpalette()
    except ValueError as error:
        if str(error) == "image has no palette":
            return None
        raise
    return None if palette is None else json_safe(bytes(palette))


def _decode_display_file_captures(
    value: Any,
    *,
    side: str,
    import_surface_fn: Any = import_surface,
) -> Any:
    """Compare captured viewer files by decoded pixels outside timed calls."""

    if not isinstance(value, dict):
        return value
    events = value.get("display_callbacks")
    if not isinstance(events, list) or not any(
        isinstance(event, dict) and "_encoded_file" in event for event in events
    ):
        return value

    image_module = None
    normalized_events = []
    for event in events:
        if not isinstance(event, dict) or "_encoded_file" not in event:
            normalized_events.append(event)
            continue
        encoded_file = event["_encoded_file"]
        if not isinstance(encoded_file, bytes):
            raise TypeError("captured viewer file must be bytes")
        decoded_record = _decode_binary_ppm_capture(encoded_file)
        if decoded_record is None:
            if image_module is None:
                image_module = import_surface_fn(side, "PIL.Image")
            decoded = image_module.open(io.BytesIO(encoded_file))
            try:
                decoded.load()
                decoded_record = {
                    "file_format": getattr(decoded, "format", None),
                    "mode": str(getattr(decoded, "mode", "")),
                    "size": getattr(decoded, "size", None),
                    "pixels": bytes(decoded.tobytes()),
                }
            finally:
                close = getattr(decoded, "close", None)
                if callable(close):
                    close()
        if decoded_record.get("file_format") == "PNG":
            flevel = _png_zlib_flevel(encoded_file)
            if flevel is not None:
                decoded_record["png_zlib_flevel"] = flevel
        normalized_event = {
            key: item for key, item in event.items() if key != "_encoded_file"
        }
        normalized_event.update(decoded_record)
        normalized_events.append(normalized_event)
    return {**value, "display_callbacks": normalized_events}


def _png_zlib_flevel(encoded_file: bytes) -> int | None:
    """Return the RFC 1950 compression hint from a PNG's first IDAT chunk."""
    if not encoded_file.startswith(b"\x89PNG\r\n\x1a\n"):
        return None
    cursor = 8
    while cursor + 12 <= len(encoded_file):
        length = int.from_bytes(encoded_file[cursor : cursor + 4], "big")
        chunk_type = encoded_file[cursor + 4 : cursor + 8]
        data_start = cursor + 8
        data_end = data_start + length
        chunk_end = data_end + 4
        if chunk_end > len(encoded_file):
            return None
        if chunk_type == b"IDAT":
            if length < 2:
                return None
            cmf, flg = encoded_file[data_start : data_start + 2]
            if cmf & 0x0F != 8 or ((cmf << 8) | flg) % 31 != 0:
                return None
            return (flg >> 6) & 0x03
        cursor = chunk_end
    return None


def _decode_binary_ppm_capture(encoded_file: bytes) -> dict[str, Any] | None:
    """Decode the P5/P6 display fallback without adding codecs to either side."""

    def token_at(cursor: int) -> tuple[bytes, int] | None:
        while cursor < len(encoded_file):
            if encoded_file[cursor] in b" \t\r\n\v\f":
                cursor += 1
                continue
            if encoded_file[cursor] == ord("#"):
                newline = encoded_file.find(b"\n", cursor)
                if newline < 0:
                    return None
                cursor = newline + 1
                continue
            break
        start = cursor
        while cursor < len(encoded_file) and encoded_file[cursor] not in b" \t\r\n\v\f#":
            cursor += 1
        if start == cursor:
            return None
        return encoded_file[start:cursor], cursor

    cursor = 0
    tokens: list[bytes] = []
    for _ in range(4):
        token = token_at(cursor)
        if token is None:
            return None
        value, cursor = token
        tokens.append(value)
    magic, width_bytes, height_bytes, maximum_bytes = tokens
    if magic not in (b"P5", b"P6"):
        return None
    try:
        width, height, maximum = (
            int(width_bytes), int(height_bytes), int(maximum_bytes)
        )
    except ValueError:
        return None
    if width < 1 or height < 1 or maximum != 255 or cursor >= len(encoded_file):
        return None
    if encoded_file[cursor] not in b" \t\r\n\v\f":
        return None
    if encoded_file[cursor : cursor + 2] == b"\r\n":
        cursor += 2
    else:
        cursor += 1
    channels = 1 if magic == b"P5" else 3
    pixels = encoded_file[cursor:]
    if len(pixels) != width * height * channels:
        return None
    return {
        "file_format": "PPM",
        "mode": "L" if channels == 1 else "RGB",
        "size": (width, height),
        "pixels": pixels,
    }


def _is_public_image(value: Any) -> bool:
    """Return whether a value exposes the public image record interface."""

    return (
        value is not None
        and callable(getattr(value, "tobytes", None))
        and hasattr(value, "mode")
        and hasattr(value, "size")
    )


# VERIFY: source=reviewed@2026-11-12; parity=pending; benchmark=n/a
def _serialize_image_record(
    value: Any,
    *,
    side: str,
    surface: str,
    operation: str,
) -> dict[str, Any] | None:
    """Serialize one public image, including strict backend materialization."""

    if value is None:
        # Pillow's nullable image results (for example
        # `ImageOps.exif_transpose` with `in_place=True`) serialize as
        # null; the comparison policy still applies to non-null values.
        return None
    if should_lock_target_backend(side):
        value = lock_target_image_pipeline(value)
    try:
        tobytes = getattr(value, "tobytes", None)
        if callable(tobytes):
            raw = bytes(tobytes())
        else:
            raw = bytes(value.tobytes_unpacked())
    except Exception:
        # A strict backend audit must preserve an explicit capability
        # failure as a public observation error.  Replacing the failed
        # materialization with empty bytes turns an unsupported SIMD
        # operation into a misleading image-byte mismatch and makes the
        # strict receipt impossible to classify.
        if side == "target" and STRICT_TARGET_BACKEND:
            raise
        raw = b""
    return {
        "kind": "image",
        "mode": str(getattr(value, "mode", "")),
        "size": json_safe(getattr(value, "size", None)),
        "format": _metadata(value, "format"),
        "info": _metadata(value, "info"),
        "palette": _serialized_palette(value),
        "bytes": base64.b64encode(raw).decode("ascii"),
    }


def _serialize_image_text_object(value: Any) -> Any:
    """Serialize Pillow's public ImageText state without object reprs."""

    if value is None:
        return None
    font = getattr(value, "font", None)
    return {
        "type": type(value).__name__,
        "text": json_safe(getattr(value, "text", None)),
        "mode": json_safe(getattr(value, "mode", None)),
        "spacing": json_safe(getattr(value, "spacing", None)),
        "direction": json_safe(getattr(value, "direction", None)),
        "features": json_safe(getattr(value, "features", None)),
        "language": json_safe(getattr(value, "language", None)),
        "embedded_color": json_safe(getattr(value, "embedded_color", None)),
        "stroke_width": json_safe(getattr(value, "stroke_width", None)),
        "stroke_fill": json_safe(getattr(value, "stroke_fill", None)),
        "font": {
            "type": type(font).__name__ if font is not None else None,
            "size": json_safe(getattr(font, "size", None)),
            "index": json_safe(getattr(font, "index", None)),
            "encoding": json_safe(getattr(font, "encoding", None)),
            "layout_engine": json_safe(getattr(font, "layout_engine", None)),
        },
    }


def serialize_value(
    value: Any,
    shape: str,
    *,
    side: str,
    surface: str,
    operation: str,
    expected_handle: Any = None,
    receiver: Any = None,
) -> Any:
    """Serialize the declared public result shape, never an implementation repr."""

    if shape == "none":
        return None
    if shape == "image":
        if isinstance(value, (list, tuple)) and (
            not value or all(_is_public_image(item) for item in value)
        ):
            # Image.split and Image.get_child_images return public sequences
            # of images.  Serialize each member independently; the sequence
            # itself has no tobytes() method and must never be materialized as
            # one image or forced through the strict backend lock.
            return [
                _serialize_image_record(
                    item,
                    side=side,
                    surface=surface,
                    operation=operation,
                )
                for item in value
            ]
        return _serialize_image_record(
            value,
            side=side,
            surface=surface,
            operation=operation,
        )
    if shape == "mask":
        pixels = None
        try:
            raw = bytes(value)
        except Exception:
            try:
                raw = bytes(value.tobytes())
            except Exception:
                raw = b""
                pixels = [json_safe(item) for item in value]
        result = {
            "kind": "mask",
            "mode": str(getattr(value, "mode", "")),
            "size": json_safe(getattr(value, "size", None)),
            "bytes": base64.b64encode(raw).decode("ascii"),
        }
        if pixels is not None:
            # Multiband ImagingCore values are tuples, so bytes(core) and
            # core.tobytes() both fail. Preserve their public sequence values
            # instead of recording identical empty-byte placeholders.
            result["pixels"] = pixels
        return result
    if shape == "mask_with_offset":
        mask, offset = value
        if str(getattr(mask, "mode", "")) == "RGBA":
            # Pillow's RGBA ImagingCore is iterable as 4-tuples but rejects
            # ``bytes(core)`` because those tuples are not integers. Preserve
            # the public pixels as tuples instead of turning a valid color
            # mask into an empty placeholder.
            rendered = {
                "kind": "mask",
                "mode": "RGBA",
                "size": json_safe(getattr(mask, "size", None)),
                "bytes": "",
                "pixels": [json_safe(item) for item in mask],
            }
        else:
            rendered = serialize_value(
                mask,
                "mask",
                side=side,
                surface=surface,
                operation=operation,
            )
        return {"mask": rendered, "offset": json_safe(offset)}
    if shape == "bytes":
        if value is None:
            return None
        try:
            raw = bytes(value)
        except Exception:
            raw = b""
        return {
            "kind": "bytes",
            "encoding": "base64",
            "data": base64.b64encode(raw).decode("ascii"),
        }
    if shape == "handle":
        if value is None:
            return None
        if surface == "PIL.ImageDraw" and operation == "Draw":
            expected_type = "ImageDraw"
            actual_type = type(value).__name__
            if actual_type != expected_type:
                raise TypeError(
                    f"ImageDraw.Draw returned {actual_type}, expected {expected_type} for {side}"
                )
            if expected_handle is None or getattr(value, "_image", None) is not expected_handle:
                raise TypeError("ImageDraw.Draw did not retain the supplied image")
            return {"type": "ImageDraw"}
        if surface == "PIL.Image.Image" and operation == "getim":
            expected_type = "PyCapsule" if side == "source" else "Image"
            actual_type = type(value).__name__
            if actual_type != expected_type:
                raise TypeError(
                    "getim returned "
                    f"{actual_type}, expected {expected_type} for {side}"
                )
            if side == "target" and value is not expected_handle:
                raise TypeError("getim did not return the receiver's live Rust image")
            # The reference returns an opaque PyCapsule; Rust bindings return
            # their live image object. Their process-local representations
            # cannot be compared, so verify the reference capsule type and
            # target receiver identity before comparing the portable handle
            # contract.
            return {"type": "ImageCoreHandle"}
        type_name = type(value).__name__
        return {"type": type_name}
    if shape == "value":
        return json_safe(value)
    if shape in {"sequence", "ordered", "metrics"}:
        if isinstance(value, (str, bytes, bytearray)):
            return json_safe(value)
        try:
            return [
                _serialize_image_record(
                    item,
                    side=side,
                    surface=surface,
                    operation=operation,
                )
                if _is_public_image(item)
                else json_safe(item)
                for item in value
            ]
        except TypeError:
            return json_safe(value)
    if shape in {"mapping", "record"}:
        if surface == "PIL.ImageText" and operation == "Text":
            return _serialize_image_text_object(value)
        if surface == "PIL.ImageText.Text" and operation == "wrap":
            return {
                "result": _serialize_image_text_object(value),
                # wrap() also mutates the receiver's public text and may
                # replace its font when scaling is requested. Preserve both
                # the method result and that public post-call state.
                "receiver_after": _serialize_image_text_object(receiver),
            }
        if isinstance(value, dict):
            if surface == "PIL.Image.Image" and operation == "info":
                value = _decode_display_file_captures(value, side=side)
            return json_safe(value)
        attrs = getattr(value, "__dict__", None)
        if isinstance(attrs, dict):
            return json_safe(attrs)
    if shape == "scalar":
        return json_safe(value)
    return json_safe(value)


def materialize_value_for_timing(value: Any, shape: str) -> None:
    """Force lazy public results without JSON or base64 serialization.

    The benchmark adapter does not serialize observations on its timed path.
    It must still perform the consumer work that makes a lazy image result
    comparable to Pillow's eager result, including output-buffer allocation,
    transfers, synchronization, and materialization.
    """

    if shape == "image":
        if isinstance(value, (list, tuple)) and (
            not value or all(_is_public_image(item) for item in value)
        ):
            for item in value:
                if item is not None:
                    item.tobytes()
            return
        if value is not None:
            value.tobytes()
        return
    if shape == "mask":
        try:
            bytes(value)
        except Exception:
            try:
                bytes(value.tobytes())
            except Exception:
                list(value)
        return
    if shape == "mask_with_offset":
        mask, _offset = value
        if str(getattr(mask, "mode", "")) == "RGBA":
            list(mask)
        else:
            materialize_value_for_timing(mask, "mask")
        return
    if shape == "bytes":
        if value is not None:
            bytes(value)
        return
    if shape in {"sequence", "ordered", "metrics"}:
        if isinstance(value, (str, bytes, bytearray)):
            return
        for item in value:
            if _is_public_image(item):
                item.tobytes()


def public_error(exc: BaseException) -> dict[str, Any]:
    if isinstance(exc, (FileNotFoundError, PermissionError, IsADirectoryError, OSError)):
        kind = "io_error"
    elif isinstance(exc, NotImplementedError):
        kind = "unsupported"
    elif isinstance(exc, TypeError):
        kind = "type_error"
    elif isinstance(exc, ValueError):
        kind = "invalid_argument"
    else:
        kind = "runtime_error"
    return {
        "class": type(exc).__name__,
        "kind": kind,
        "message": str(exc),
        "stage": "call",
        "code": None,
    }


_NAMED_MEMORY_FILE_REPR = re.compile(
    r"['\"]?<__main__\._NamedMemoryFile object at 0x[0-9a-fA-F]+>['\"]?"
)


# VERIFY: source=reviewed@2026-12-16; parity=pass@4d569acd790f4540a2506b885acacd30; benchmark=n/a
def normalize_memory_file_error_message(message: str) -> str:
    """Remove only process-specific addresses from parity's memory-file repr."""

    return _NAMED_MEMORY_FILE_REPR.sub("<memory-file>", message)


def receipt_terminal_complete(receipt: dict[str, Any]) -> bool:
    """Return whether a pipeline receipt covers a successful terminal boundary.

    Receipts written before the explicit bit was introduced remain readable by
    treating their completed/cached status as the legacy terminal signal.  New
    producers always write the bit, including false for drained prefixes and
    non-applicable/not-recorded markers.
    """

    value = receipt.get("terminal_complete")
    if value is None:
        return receipt.get("status") in {"completed", "cached"}
    return type(value) is bool and value


def receipt_has_pipeline_work(receipt: dict[str, Any]) -> bool:
    """Return whether a receipt records an executed pipeline operation.

    Successful observation calls can emit a completed telemetry record after
    the deferred operation has already been drained.  Those records carry no
    operation count or operation telemetry and are useful timing diagnostics,
    but they cannot prove which backend produced the observed pixels.
    """

    operation_count = receipt.get("operation_count")
    operation_telemetry = receipt.get("operation_telemetry")
    if operation_count is None:
        # Some diagnostics-only receipts omit the count field entirely.  A
        # backend identity or operation record still proves work for older
        # producers, but phase diagnostics alone do not.
        return bool(operation_telemetry) or isinstance(
            receipt.get("actual_backend"), str
        )
    return not (
        type(operation_count) is int
        and operation_count == 0
        and not operation_telemetry
    )


def receipt_is_meaningful(receipt: dict[str, Any]) -> bool:
    """Return whether a receipt is evidence for the deferred pipeline.

    Setup telemetry retained beside a proven pre-materialization validation
    error is deliberately annotated ``pipeline_relevant=false`` in the
    sidecar.  It remains useful operation telemetry, but must not force the
    public case into the partial pipeline partition.
    """

    return (
        receipt.get("pipeline_relevant") is not False
        and receipt.get("status") not in {"not_recorded", "not_applicable"}
        and receipt_has_pipeline_work(receipt)
    )


def set_receipt_terminal_complete(
    receipt: dict[str, Any], complete: bool = False
) -> dict[str, Any]:
    """Set the explicit terminal-completeness bit and return ``receipt``."""

    receipt["terminal_complete"] = bool(complete)
    return receipt


# ``PIL.ImageFilter`` entries are public parameter constructors. Their
# ``__init__`` methods only validate/store filter arguments; the image's
# ``filter`` call is what invokes the Rust pipeline.
_PIPELINE_FILTER_PARAMETER_OPS = {
    key for key in _PIPELINE_ALWAYS_OPS if key[0] == "PIL.ImageFilter"
}


def _benchmark_receipt_can_skip_observation_serialization(
    case: dict[str, Any], *, has_execution_output: bool
) -> bool:
    """Avoid replacing a measured terminal receipt with an intermediate read.

    The benchmark's parity preflight serializes every observation separately.
    Its untimed receipt proof only needs the route taken by the complete
    workflow. When that workflow already ends with a materializing observation,
    serializing intermediate image observations again can execute an earlier
    lazy prefix and overwrite the full-workflow receipt.
    """

    steps = case.get("steps")
    return (
        BENCHMARK_ADAPTER
        and has_execution_output
        and isinstance(steps, list)
        and bool(steps)
        and isinstance(steps[-1], dict)
        and steps[-1].get("operation") in _TERMINAL_OBSERVATION_OPS
    )


def _observation_materializes_pipeline(
    case: dict[str, Any], step: dict[str, Any]
) -> bool:
    """Return whether a successful observation proves a pipeline boundary.

    A workflow may expose an intermediate image and then continue into a
    later public error.  The observed image has already forced the preceding
    deferred operation to execute, so its receipt is terminal for that
    operation even though the complete workflow is not.  Filter parameter
    constructors and mutating setup calls are deliberately excluded: merely
    observing those values must not promote an unrelated earlier receipt.
    """

    if workflow_operation_is_proven_noop(case, step):
        return False
    key = (step.get("surface"), step.get("operation"))
    if key in _PIPELINE_FILTER_PARAMETER_OPS:
        return False
    if step.get("operation") in _TERMINAL_OBSERVATION_OPS:
        return True
    return key in _PIPELINE_RESULT_OPS and key not in _PIPELINE_MUTATING_OPS


def _descriptor_binding_steps(value: Any) -> set[str]:
    """Collect workflow step references from an input descriptor tree."""

    if isinstance(value, dict):
        if value.get("protocol") == "paste-convert-override":
            step_id = value.get("image_step_id")
            return {step_id} if isinstance(step_id, str) else set()
        if value.get("protocol") in DISPLAY_PROTOCOLS:
            image_step_id = value.get("image_step_id")
            return {image_step_id} if isinstance(image_step_id, str) else set()
        if value.get("kind") == "binding":
            step_id = value.get("step_id")
            return {step_id} if isinstance(step_id, str) else set()
        if value.get("kind") == "bindings":
            step_ids = value.get("step_ids")
            if isinstance(step_ids, list):
                return {step_id for step_id in step_ids if isinstance(step_id, str)}
            return set()
        return set().union(
            *(_descriptor_binding_steps(item) for item in value.values())
        )
    if isinstance(value, (list, tuple)):
        return set().union(*(_descriptor_binding_steps(item) for item in value))
    return set()


def _observation_needs_timed_materialization(
    case: dict[str, Any],
    step: dict[str, Any],
    result_shape: str,
    *,
    timed_through_index: int,
) -> bool:
    """Whether this observed result still needs a timed public consumer.

    A later terminal operation in the measured workflow can already consume
    this result, possibly through a chain of lazy pipeline steps. Avoid adding
    an extra intermediate image export in that case; materialize the final
    observed image only when the selected boundary has no such consumer.
    """

    materialized_shapes = {
        "image",
        "mask",
        "mask_with_offset",
        "bytes",
        "sequence",
        "ordered",
        "metrics",
    }
    if result_shape not in materialized_shapes:
        return False
    if step["operation"] in _TERMINAL_OBSERVATION_OPS:
        return False

    steps = case.get("steps", [])
    try:
        observed_index = next(
            index
            for index, candidate in enumerate(steps)
            if candidate["step_id"] == step["step_id"]
        )
    except StopIteration:
        return False
    timed_through_index = min(timed_through_index, len(steps) - 1)
    if timed_through_index <= observed_index:
        return True

    dependencies = {
        candidate["step_id"]: (
            _descriptor_binding_steps(candidate.get("receiver"))
            | _descriptor_binding_steps(candidate.get("arguments", {}))
        )
        for candidate in steps
    }

    def depends_on(step_id: str, target: str, seen: set[str]) -> bool:
        if step_id == target:
            return True
        if step_id in seen:
            return False
        seen.add(step_id)
        return any(
            depends_on(dependency, target, seen)
            for dependency in dependencies.get(step_id, set())
        )

    for candidate in steps[observed_index + 1 : timed_through_index + 1]:
        if candidate["operation"] in _TERMINAL_OBSERVATION_OPS and depends_on(
            candidate["step_id"], step["step_id"], set()
        ):
            return False
    return True


_IMMEDIATE_SCALAR_MODES = {
    "F",
    "I",
    "I;16",
    "I;16B",
    "I;16L",
    "I;16N",
}
_IMAGE_SOURCE_MODE_OPS = {
    ("PIL.Image", "new"),
    ("PIL.Image", "fromarray"),
    ("PIL.Image", "frombuffer"),
    ("PIL.Image", "frombytes"),
    ("PIL.Image", "fromstring"),
}
_PIPELINE_CASE_STATUSES = {
    "not_applicable",
    "complete",
    "missing_receipt",
    "partial_receipt",
    "indeterminate",
}


def _workflow_literal(arguments: Any, name: str) -> Any:
    if not isinstance(arguments, dict):
        return None
    value = arguments.get(name)
    if isinstance(value, dict) and value.get("kind") == "literal":
        return value.get("value")
    return None


def _workflow_modes(case: dict[str, Any]) -> set[str]:
    modes: set[str] = set()
    for step in case.get("steps", []):
        if not isinstance(step, dict):
            continue
        if (
            step.get("surface"),
            step.get("operation"),
        ) not in _IMAGE_SOURCE_MODE_OPS:
            continue
        mode = _workflow_literal(step.get("arguments"), "mode")
        if isinstance(mode, str):
            modes.add(mode)
    return modes


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=n/a
def _workflow_asset_bytes(
    assets_by_id: dict[str, dict[str, Any]],
    asset_id: str,
    stored_contents: dict[str, str] | None = None,
) -> bytes | None:
    """Return one in-memory workflow asset for a source-header proof.

    The receipt classifier normally reasons from the workflow graph alone.
    A few successful no-receipt cases intentionally start with
    ``Image.open``; for those cases the target's eager path depends on the
    mode/EXIF metadata that the encoded input header establishes. Referenced
    bytes must come from the PostgreSQL case batch; parity never reopens a
    fixture path.
    """

    asset = assets_by_id.get(asset_id)
    if asset is None:
        return None
    encoded = (stored_contents or {}).get(asset_id)
    if encoded is not None:
        try:
            return base64.b64decode(encoded, validate=True)
        except (ValueError, binascii.Error):
            return None
    kind = asset.get("kind")
    if kind == "inline":
        if asset.get("encoding") != "base64":
            return None
        data = asset.get("data")
        if not isinstance(data, str):
            return None
        try:
            return base64.b64decode(data, validate=True)
        except (ValueError, binascii.Error):
            return None
    if kind == "builtin":
        return None
    if kind not in {"ref", "ref_bytes"}:
        return None
    return None


def _encoded_header_mode(data: bytes) -> str | None:
    """Return a mode proved by a supported encoded image header.

    This deliberately mirrors only the header mappings used by the pinned
    ``image-slash-star`` decoder's ``codecs/png/inspect.rs::png_mode``. A PNG
    IHDR is enough to prove the P and unsigned-16 luma modes needed by the
    remaining successful no-receipt cases; unknown formats remain
    conservative.
    """

    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return None
    if len(data) < 29 or data[8:12] != b"\x00\x00\x00\r" or data[12:16] != b"IHDR":
        return None
    bit_depth = data[24]
    color_type = data[25]
    if color_type == 0 and bit_depth == 16:
        return "I;16"
    if color_type == 3 and bit_depth in {1, 2, 4, 8}:
        return "P"
    return None


def _opened_asset_descriptor(
    source: dict[str, Any], assets_by_id: dict[str, dict[str, Any]]
) -> dict[str, Any] | None:
    """Return the fixed asset passed as ``Image.open(fp=...)``."""

    if (source.get("surface"), source.get("operation")) != (
        "PIL.Image",
        "open",
    ):
        return None
    arguments = source.get("arguments")
    fp = arguments.get("fp") if isinstance(arguments, dict) else None
    if not isinstance(fp, dict) or fp.get("kind") != "asset":
        return None
    asset_id = fp.get("asset_id")
    return assets_by_id.get(asset_id) if isinstance(asset_id, str) else None


def _jpeg_exif_payload(data: bytes) -> bytes | None:
    """Extract the first Exif APP1 payload using the target's scanner rules."""

    if len(data) < 4 or data[:2] != b"\xff\xd8":
        return None
    offset = 2
    while offset + 4 <= len(data):
        if data[offset] != 0xFF:
            offset += 1
            continue
        marker = data[offset + 1]
        if marker == 0xD8 or 0xD0 <= marker <= 0xD7 or marker == 0x01:
            offset += 2
            continue
        if marker in {0xD9, 0xDA}:
            return None
        length = int.from_bytes(data[offset + 2 : offset + 4], "big")
        if length < 2:
            return None
        segment_end = offset + 2 + length
        if segment_end > len(data):
            return None
        if marker == 0xE1:
            payload = data[offset + 4 : segment_end]
            return (
                payload
                if len(payload) > 6 and payload.startswith(b"Exif\x00\x00")
                else None
            )
        offset = segment_end
    return None


def _exif_orientation(raw: bytes) -> int | None:
    """Read IFD0 Orientation with the target's intentionally narrow parser."""

    if len(raw) < 8:
        return None
    data = raw[6:] if raw.startswith(b"Exif\x00\x00") else raw
    if len(data) < 8 or data[:2] not in {b"II", b"MM"}:
        return None
    little_endian = data[:2] == b"II"
    byteorder = "little" if little_endian else "big"
    if int.from_bytes(data[2:4], byteorder) != 42:
        return None
    ifd_offset = int.from_bytes(data[4:8], byteorder)
    if ifd_offset > len(data) - 2:
        return None
    entries = int.from_bytes(data[ifd_offset : ifd_offset + 2], byteorder)
    for index in range(entries):
        entry_start = ifd_offset + 2 + index * 12
        if entry_start + 12 > len(data):
            break
        if int.from_bytes(data[entry_start : entry_start + 2], byteorder) != 0x0112:
            continue
        value = int.from_bytes(data[entry_start + 8 : entry_start + 10], byteorder)
        return value if 1 <= value <= 8 else None
    return None


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=n/a
def _opened_exif_is_known_noop(
    source: dict[str, Any],
    assets_by_id: dict[str, dict[str, Any]],
    asset_cache: dict[str, bytes | None],
    stored_contents: dict[str, str] | None,
) -> bool:
    """Prove opened EXIF transpose has no valid orientation to enqueue."""

    asset = _opened_asset_descriptor(source, assets_by_id)
    if asset is None:
        return False
    asset_id = asset.get("id")
    if not isinstance(asset_id, str):
        return False
    if asset_id not in asset_cache:
        asset_cache[asset_id] = _workflow_asset_bytes(
            assets_by_id, asset_id, stored_contents
        )
    data = asset_cache[asset_id]
    if data is None:
        return False
    if data.startswith(b"\xff\xd8"):
        raw_exif = _jpeg_exif_payload(data)
    elif data[:4] in {b"II*\x00", b"MM\x00*"}:
        raw_exif = data
    else:
        return False
    # Pillow's ImageOps.exif_transpose and the target core queue work only for
    # Orientation 2..8.  Orientation 1, malformed EXIF, and absent EXIF all
    # take the eager copy/no-op branch.  The result is safe only because the
    # fixed encoded source has been parsed above; unknown/opened sources stay
    # conservative.
    orientation = _exif_orientation(raw_exif) if raw_exif is not None else None
    return orientation not in {2, 3, 4, 5, 6, 7, 8}


def _workflow_has_public_error(result: dict[str, Any] | None) -> bool:
    if not isinstance(result, dict):
        return False
    if result.get("status") == "not_run":
        return True
    # Normal parity serialization deliberately keeps the public result
    # envelope small, but the target-side receipt writer also receives the
    # internal call/observation errors collected by ``run_case``.  An error
    # can occur in a setup step that is not listed in ``case.observations``;
    # ignoring that record leaves a validation failure looking like a deferred
    # backend gap.  Only a well-formed step-bound error is considered here;
    # adapter-level metadata remains conservative below.
    execution_errors = result.get("execution_errors")
    if isinstance(execution_errors, list) and any(
        isinstance(error, dict) and isinstance(error.get("step_id"), str)
        for error in execution_errors
    ):
        return True
    observations = result.get("observations", [])
    if not isinstance(observations, list):
        return False
    return any(
        isinstance(observation, dict)
        and observation.get("status") in {"error", "not_run"}
        for observation in observations
    )


def _workflow_error_before_deferred(
    case: dict[str, Any],
    deferred_indices: set[int],
    result: dict[str, Any] | None,
) -> bool:
    """Return whether an error prevented every deferred operation from running."""

    if not _workflow_has_public_error(result):
        return False
    observations = result.get("observations", [])
    if not isinstance(observations, list):
        observations = []
    step_indices = {
        step.get("step_id"): index
        for index, step in enumerate(case.get("steps", []))
        if isinstance(step, dict)
    }
    error_observations_by_step = {
        observation.get("step_id"): observation
        for observation in observations
        if isinstance(observation, dict)
        and observation.get("status") in {"error", "not_run"}
        and observation.get("step_id") in step_indices
    }
    execution_errors = result.get("execution_errors", [])
    if isinstance(execution_errors, list):
        # ``execution_errors`` contains failures from every workflow step,
        # including setup/call steps that are not public observations.  Treat
        # these as explicit errors (rather than dependency ``not_run``
        # markers), then apply the same deferred-index ordering proof.
        for error in execution_errors:
            if (
                isinstance(error, dict)
                and isinstance(error.get("step_id"), str)
                and error.get("step_id") in step_indices
            ):
                # Prefer an explicit call/setup error over a dependency
                # ``not_run`` observation for the same step.  The distinction
                # determines whether the first deferred operation was ever
                # materialized.
                error_observations_by_step[error["step_id"]] = {
                    "step_id": error["step_id"],
                    "status": "error",
                }
    error_observations = list(error_observations_by_step.values())
    error_indices = [step_indices[observation.get("step_id")] for observation in error_observations]
    if not error_indices:
        # An adapter-level not_run has no reliable step boundary. Keep the
        # evidence obligation conservative when a deferred operation exists.
        return not deferred_indices
    first_error = min(error_indices)
    has_blocked_observation = any(
        isinstance(observation, dict)
        and observation.get("status") == "not_run"
        for observation in observations
    )
    # Public operation wrappers validate their arguments before constructing
    # a deferred pipeline node.  When the first error is raised by that
    # operation itself and no earlier deferred node exists, the call cannot
    # have dispatched this workflow; requiring a receipt here was the first
    # divergence between the source validation boundary and this classifier.
    # Keep the strict ordering for a dependency-only ``not_run`` boundary:
    # without an explicit error, the adapter cannot distinguish validation
    # fallout from a call that reached a deferred operation.
    if has_blocked_observation:
        # A not_run observation can report a dependency failure rather than
        # the observed operation's own validation error.  Without an emitted
        # step-level error boundary, retain the old strict rule instead of
        # turning an earlier setup failure into not_applicable.  An explicit
        # error at the first deferred call is different: public wrappers
        # validate that call before constructing its lazy node, and the
        # following not_run observations are merely dependency fallout.  Keep
        # that source-level validation proof while retaining the conservative
        # ordering for a dependency-only not_run boundary.
        first_error_observation = min(
            error_observations,
            key=lambda observation: step_indices[observation.get("step_id")],
        )
        if first_error_observation.get("status") == "error":
            return not _workflow_materialization_boundary_before(
                case, deferred_indices, first_error
            )
        return all(deferred_index > first_error for deferred_index in deferred_indices)
    return not _workflow_materialization_boundary_before(
        case, deferred_indices, first_error
    )


def _workflow_materialization_boundary_before(
    case: dict[str, Any], deferred_indices: set[int], before_index: int
) -> bool:
    """Return whether an observed step materialized an earlier pipeline.

    A public error can follow a queued operation without ever executing that
    operation. Count only an observed terminal/result boundary before the
    error; an unobserved lazy call is not evidence that its pipeline ran. The
    receipt path remains authoritative for actual execution, so callers use
    this only when no meaningful receipt was recorded.
    """

    observations = set(case.get("observations", []))
    if not observations:
        return False
    for index, step in enumerate(case.get("steps", [])):
        if (
            not isinstance(step, dict)
            or index >= before_index
            or step.get("step_id") not in observations
        ):
            continue
        if workflow_operation_is_proven_noop(case, step):
            continue
        key = (step.get("surface"), step.get("operation"))
        operation = step.get("operation")
        if operation in _TERMINAL_OBSERVATION_OPS and any(
            index > deferred_index for deferred_index in deferred_indices
        ):
            return True
        if key in _PIPELINE_RESULT_OPS and key not in _PIPELINE_MUTATING_OPS and any(
            index >= deferred_index for deferred_index in deferred_indices
        ):
            return True
    return False


def _workflow_terminal_boundary(case: dict[str, Any], deferred_indices: set[int]) -> bool:
    return _workflow_materialization_boundary_before(
        case, deferred_indices, len(case.get("steps", []))
    )


def _receipts_are_pre_materialization_error(
    case: dict[str, Any],
    deferred_indices: set[int],
    receipts: list[dict[str, Any]],
    result: dict[str, Any] | None,
) -> bool:
    """Prove that meaningful receipts precede a public validation failure.

    The target telemetry API can return a partial record while a public call
    rejects its arguments.  That record is not evidence that the failed call
    materialized a deferred operation.  Accept this exception only when the
    explicit error is step-bound, no observed materialization boundary occurs
    before it, every earlier deferred receipt is a setup mutation, and any
    receipt on the failing step is the partial record emitted for that same
    error.  Receipts without a step ID remain authoritative so adapter-level
    ambiguity cannot be relabeled as a clean validation path.
    """

    if not _workflow_error_before_deferred(case, deferred_indices, result):
        return False
    steps = [step for step in case.get("steps", []) if isinstance(step, dict)]
    step_indices = {
        step.get("step_id"): index
        for index, step in enumerate(steps)
        if isinstance(step.get("step_id"), str)
    }
    steps_by_id = {
        step.get("step_id"): step
        for step in steps
        if isinstance(step.get("step_id"), str)
    }
    explicit_error_steps: set[str] = set()
    if isinstance(result, dict):
        execution_errors = result.get("execution_errors", [])
        if isinstance(execution_errors, list):
            explicit_error_steps.update(
                error.get("step_id")
                for error in execution_errors
                if isinstance(error, dict)
                and isinstance(error.get("step_id"), str)
            )
        observations = result.get("observations", [])
        if isinstance(observations, list):
            explicit_error_steps.update(
                observation.get("step_id")
                for observation in observations
                if isinstance(observation, dict)
                and observation.get("status") == "error"
                and isinstance(observation.get("step_id"), str)
            )
    if not explicit_error_steps:
        return False
    first_error = min(
        (
            step_indices[step_id]
            for step_id in explicit_error_steps
            if step_id in step_indices
        ),
        default=None,
    )
    if first_error is None:
        return False
    for receipt in receipts:
        if not isinstance(receipt, dict):
            continue
        step_id = receipt.get("step_id")
        if not isinstance(step_id, str) or step_id not in step_indices:
            return False
        step_index = step_indices[step_id]
        if step_index > first_error:
            return False
        if step_index < first_error and step_index in deferred_indices:
            # Mutating setup calls such as putpixel/paste can leave a queued
            # operation receipt behind when a later public call rejects its
            # arguments.  With no observed result boundary, those mutations
            # never materialized as the case's deferred image pipeline and
            # are safe to annotate outside the backend-proof partition.
            step = steps_by_id[step_id]
            key = (step.get("surface"), step.get("operation"))
            if key not in _PIPELINE_MUTATING_OPS:
                return False
        if step_index == first_error and (
            step_id not in explicit_error_steps
            or receipt.get("status") != "partial"
        ):
            return False
    for receipt in receipts:
        if isinstance(receipt, dict):
            # Preserve the operation telemetry in the evidence file while
            # making its non-pipeline scope explicit to downstream validators.
            receipt["pipeline_relevant"] = False
    return True


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=n/a
def classify_pipeline_case(
    case: dict[str, Any],
    receipts: list[dict[str, Any]],
    *,
    result: dict[str, Any] | None = None,
) -> dict[str, str]:
    """Classify one public case without shrinking the receipt denominator.

    A terminal or partial receipt is authoritative. For a case with no
    receipt, a workflow with no deferred operation (or one that never reached
    a materialization boundary) is ``not_applicable``. Mode-/argument-
    dependent paths remain ``indeterminate``; a known deferred operation with
    an observed boundary is ``missing_receipt``. All non-complete states stay
    backend-proof gaps in the aggregate report.
    """

    meaningful = [
        receipt
        for receipt in receipts
        if isinstance(receipt, dict)
        and receipt_is_meaningful(receipt)
    ]
    steps = [step for step in case.get("steps", []) if isinstance(step, dict)]
    modes = _workflow_modes(case)
    steps_by_id = {
        step.get("step_id"): step
        for step in steps
        if isinstance(step.get("step_id"), str)
    }
    assets_by_id = {
        asset.get("id"): asset
        for asset in case.get("assets", [])
        if isinstance(asset, dict) and isinstance(asset.get("id"), str)
    }
    asset_cache: dict[str, bytes | None] = {}
    stored_asset_contents = case.get("_parity_asset_contents")

    def receiver_binding(step: dict[str, Any]) -> str | None:
        receiver = step.get("receiver")
        if isinstance(receiver, dict) and receiver.get("kind") == "binding":
            value = receiver.get("step_id")
            return value if isinstance(value, str) else None
        return None

    def argument_binding(step: dict[str, Any], name: str) -> dict[str, Any] | None:
        arguments = step.get("arguments")
        if not isinstance(arguments, dict):
            return None
        value = arguments.get(name)
        if not isinstance(value, dict) or value.get("kind") != "binding":
            return None
        source_id = value.get("step_id")
        return steps_by_id.get(source_id) if isinstance(source_id, str) else None

    def receiver_source_mode(
        step: dict[str, Any], seen: tuple[str, ...] = ()
    ) -> str | None:
        """Resolve a literal/header-proven mode through the source chain."""

        source_id = receiver_binding(step)
        if source_id is None or source_id in seen:
            return None
        source = steps_by_id.get(source_id)
        if source is None:
            return None
        key = (source.get("surface"), source.get("operation"))
        if key == ("PIL.Image", "open"):
            asset = _opened_asset_descriptor(source, assets_by_id)
            asset_id = asset.get("id") if asset is not None else None
            if isinstance(asset_id, str):
                if asset_id not in asset_cache:
                    asset_cache[asset_id] = _workflow_asset_bytes(
                        assets_by_id, asset_id, stored_asset_contents
                    )
                data = asset_cache[asset_id]
                if data is not None:
                    return _encoded_header_mode(data)
            return None
        if key in _IMAGE_SOURCE_MODE_OPS:
            mode = _workflow_literal(source.get("arguments"), "mode")
            if isinstance(mode, str):
                return mode
            return None
        if key in {
            ("PIL.Image", "linear_gradient"),
            ("PIL.Image", "radial_gradient"),
        }:
            mode = _workflow_literal(source.get("arguments"), "mode")
            return mode if isinstance(mode, str) else None
        if key == ("PIL.Image.Image", "convert"):
            mode = _workflow_literal(source.get("arguments"), "mode")
            if isinstance(mode, str):
                return mode
            previous = receiver_source_mode(source, seen + (source_id,))
            # ``convert(mode=None)`` copies every source except P, whose
            # default target depends on palette transparency metadata.
            return previous if previous != "P" else None
        # These operations preserve the receiver's mode while returning an
        # image. Keep this list narrow so an unknown producer never becomes a
        # false source-mode proof for conversion classification.
        if key in {
            ("PIL.Image.Image", "copy"),
            ("PIL.Image.Image", "crop"),
            ("PIL.Image.Image", "resize"),
            ("PIL.Image.Image", "rotate"),
            ("PIL.Image.Image", "transform"),
            ("PIL.Image.Image", "transpose"),
            ("PIL.Image.Image", "filter"),
            ("PIL.Image.Image", "point"),
            ("PIL.Image.Image", "reduce"),
            ("PIL.Image.Image", "getchannel"),
        }:
            return receiver_source_mode(source, seen + (source_id,))
        return None

    def crop_discards_source(step: dict[str, Any]) -> bool:
        """Return whether ``Image::crop_signed`` produces a blank canvas."""

        # ``crop_signed`` in ``pillow-rs/src/ops/crop.rs`` routes empty or
        # fully out-of-source boxes to ``crop_canvas`` without reading pixels.
        if (step.get("surface"), step.get("operation")) != (
            "PIL.Image.Image",
            "crop",
        ):
            return False
        arguments = step.get("arguments")
        if (
            not isinstance(arguments, dict)
            or "box" not in arguments
            or _workflow_literal(arguments, "box") is None
        ):
            return False
        box = _workflow_literal(arguments, "box")
        source_id = receiver_binding(step)
        source = next(
            (
                item
                for item in steps
                if item.get("step_id") == source_id
                and item.get("surface") == "PIL.Image"
                and item.get("operation") == "new"
            ),
            None,
        )
        size = (
            _workflow_literal(source.get("arguments"), "size")
            if source is not None
            else None
        )
        if not (
            isinstance(box, (list, tuple))
            and len(box) == 4
            and all(isinstance(item, (int, float)) for item in box)
            and size is not None
        ):
            return False
        left, top, right, bottom = box
        width, height = size
        if right <= left or bottom <= top:
            return True
        clip_left = max(left, 0)
        clip_top = max(top, 0)
        clip_right = min(right, width)
        clip_bottom = min(bottom, height)
        return clip_right <= clip_left or clip_bottom <= clip_top

    def thumbnail_is_no_shrink(step: dict[str, Any]) -> bool:
        """Return whether literal thumbnail bounds contain a literal source."""

        if (step.get("surface"), step.get("operation")) != (
            "PIL.Image.Image",
            "thumbnail",
        ):
            return False
        source = steps_by_id.get(receiver_binding(step))
        source_size = (
            _workflow_literal(source.get("arguments"), "size")
            if source is not None
            and (source.get("surface"), source.get("operation"))
            in _IMAGE_SOURCE_MODE_OPS
            else None
        )
        requested_size = _workflow_literal(step.get("arguments"), "size")
        if not (
            isinstance(source_size, (list, tuple))
            and len(source_size) == 2
            and all(isinstance(value, int) and not isinstance(value, bool) for value in source_size)
            and isinstance(requested_size, (list, tuple))
            and len(requested_size) == 2
            and all(
                isinstance(value, int) and not isinstance(value, bool)
                for value in requested_size
            )
        ):
            return False
        source_width, source_height = source_size
        requested_width, requested_height = requested_size
        return (
            requested_width >= source_width
            and requested_height >= source_height
            and requested_width >= 0
            and requested_height >= 0
        )

    def paste_is_proven_noop(step: dict[str, Any]) -> bool:
        """Return whether a valid solid Paste returns without pixel work."""

        if (step.get("surface"), step.get("operation")) != (
            "PIL.Image.Image",
            "paste",
        ):
            return False
        arguments = step.get("arguments")
        if not isinstance(arguments, dict):
            return False
        source = arguments.get("im")
        box = _workflow_literal(arguments, "box")
        if isinstance(source, dict) and source.get("kind") == "binding":
            return False
        if not (
            isinstance(box, (list, tuple))
            and len(box) == 4
            and all(isinstance(value, int) and not isinstance(value, bool) for value in box)
        ):
            return False
        if box[2] <= box[0] or box[3] <= box[1]:
            return True

        color = source.get("value") if isinstance(source, dict) else None
        if not (
            isinstance(source, dict)
            and source.get("kind") == "literal"
            and isinstance(color, (list, tuple))
            and len(color) == 3
            and all(type(value) is int and 0 <= value <= 255 for value in color)
            and receiver_source_mode(step) == "RGB"
        ):
            return False
        mask = arguments.get("mask")
        if mask is not None and not (
            isinstance(mask, dict)
            and mask.get("kind") == "literal"
            and mask.get("value") is None
        ):
            return False
        destination = steps_by_id.get(receiver_binding(step))
        if destination is None or (
            destination.get("surface"), destination.get("operation")
        ) not in _IMAGE_SOURCE_MODE_OPS:
            return False
        size = _workflow_literal(destination.get("arguments"), "size")
        if not (
            isinstance(size, (list, tuple))
            and len(size) == 2
            and all(type(value) is int and value >= 0 for value in size)
        ):
            return False
        width, height = size
        left, top, right, bottom = box
        return left >= width or top >= height or right <= 0 or bottom <= 0

    def exif_transpose_is_known_noop(step: dict[str, Any]) -> bool:
        """Return whether a constructed image proves EXIF transpose is identity."""

        if (step.get("surface"), step.get("operation")) != (
            "PIL.ImageOps",
            "exif_transpose",
        ):
            return False
        arguments = step.get("arguments")
        image = arguments.get("image") if isinstance(arguments, dict) else None
        if isinstance(image, dict) and image.get("kind") == "literal":
            value = image.get("value")
            if isinstance(value, dict) and value.get("protocol") == "image-with-info":
                info = value.get("info")
                return not (isinstance(info, dict) and "exif" in info)

        source = argument_binding(step, "image")
        if source is None:
            return False
        if (source.get("surface"), source.get("operation")) in _IMAGE_SOURCE_MODE_OPS:
            return True
        if (source.get("surface"), source.get("operation")) != (
            "PIL.Image",
            "open",
        ):
            return False
        return _opened_exif_is_known_noop(
            source, assets_by_id, asset_cache, stored_asset_contents
        )

    def bitmap_unpaletted_tuple_fill_is_noop(step: dict[str, Any]) -> bool:
        """Return whether P-mode bitmap ink resolution leaves the image untouched."""

        if (step.get("surface"), step.get("operation")) != (
            "PIL.ImageDraw.ImageDraw",
            "bitmap",
        ):
            return False
        fill = _workflow_literal(step.get("arguments"), "fill")
        if not isinstance(fill, (list, tuple)) or len(fill) <= 1:
            return False

        draw = steps_by_id.get(receiver_binding(step))
        if draw is None or (draw.get("surface"), draw.get("operation")) != (
            "PIL.ImageDraw",
            "Draw",
        ):
            return False
        image = argument_binding(draw, "im")
        if image is None or (image.get("surface"), image.get("operation")) != (
            "PIL.Image",
            "new",
        ):
            return False
        if _workflow_literal(image.get("arguments"), "mode") != "P":
            return False

        # Image.new("P", ...) starts without an attached palette. Pillow's
        # multi-component bitmap fill resolver then returns no ink. A prior
        # palette mutation makes that conclusion unsafe, so keep such cases
        # in the ordinary backend-proof path.
        image_id = image.get("step_id")
        step_index = next(
            (index for index, candidate in enumerate(steps) if candidate is step),
            len(steps),
        )
        return not any(
            candidate.get("surface") == "PIL.Image.Image"
            and "palette" in str(candidate.get("operation", "")).lower()
            and receiver_binding(candidate) == image_id
            for candidate in steps[:step_index]
        )

    def definitely_eager(step: dict[str, Any]) -> bool:
        key = (step.get("surface"), step.get("operation"))
        if workflow_operation_is_proven_noop(case, step):
            return True
        if key == ("PIL.Image.Image", "paste"):
            return paste_is_proven_noop(step)
        if key == ("PIL.ImageDraw.ImageDraw", "bitmap"):
            return bitmap_unpaletted_tuple_fill_is_noop(step)
        if key == ("PIL.ImageDraw.ImageDraw", "line"):
            # The public line wrapper accepts one flat coordinate pair and
            # returns without queueing DrawLine when normalization yields
            # fewer than two points. Keep this successful no-op out of the
            # backend receipt denominator; non-degenerate line cases still
            # require the selected backend at their observed output boundary.
            points = _workflow_literal(step.get("arguments"), "xy")
            if (
                isinstance(points, (list, tuple))
                and len(points) == 2
                and all(isinstance(value, (int, float)) for value in points)
            ):
                return True
        if key in _PIPELINE_FILTER_PARAMETER_OPS:
            # Filter classes construct an eager descriptor.  Only applying the
            # descriptor to an image can create a deferred pipeline node.
            return True
        if key == ("PIL.ImageOps", "scale"):
            # ``ImageOps.scale`` returns ``image.copy()`` before parsing the
            # resampling argument when the factor is exactly one. That
            # identity path never constructs a lazy resize node, so a
            # successful observed result cannot require a backend receipt.
            factor = _workflow_literal(step.get("arguments"), "factor")
            return isinstance(factor, (int, float)) and factor == 1.0
        if key == ("PIL.ImageFilter", "ModeFilter"):
            # This step constructs the parameter object consumed by the
            # eager ``Image::mode_filter`` implementation in
            # ``pillow-rs/src/ops/param_filters.rs``; it is not itself a
            # deferred image-pipeline operation.
            return True
        if key == ("PIL.Image.Image", "crop"):
            # Pillow's optional box form is an independent copy, not a
            # deferred Crop node. Treat both omission and an explicit None as
            # non-pipeline; ordinary boxes stay conservative below.
            arguments = step.get("arguments")
            if (
                not isinstance(arguments, dict)
                or "box" not in arguments
                or _workflow_literal(arguments, "box") is None
            ):
                return True
            return crop_discards_source(step)
        if key == ("PIL.Image.Image", "filter"):
            # ``ImageFilter.ModeFilter`` is implemented as an eager core
            # operation (it materializes and reconstructs the result), unlike
            # the deferred convolution filters exposed through the same
            # Python method.  Follow its workflow binding rather than
            # treating every ``filter`` call as a pending pipeline node.
            arguments = step.get("arguments")
            filter_desc = (
                arguments.get("filter") if isinstance(arguments, dict) else None
            )
            if isinstance(filter_desc, dict) and filter_desc.get("kind") == "binding":
                filter_step_id = filter_desc.get("step_id")
                return any(
                    candidate.get("step_id") == filter_step_id
                    and candidate.get("surface") == "PIL.ImageFilter"
                    and candidate.get("operation") == "ModeFilter"
                    for candidate in steps
                )
            return False
        if key == ("PIL.Image.Image", "apply_transparency"):
            # ``Image::apply_transparency`` only commits palette metadata (or
            # returns a public validation error); it never queues an operation.
            # Any earlier deferred node remains in the denominator and still
            # requires its own receipt.
            return True
        if key == ("PIL.Image.Image", "convert"):
            # ``Image::convert_with_input`` returns a copy for mode=None on a
            # known non-P source and for a same-mode request without a matrix.
            # ``Image::convert`` then materializes all matrix, scalar I/F,
            # non-standard-source, and 1/P/PA target paths before any
            # PipelineOp::Convert is queued.  Resolve only a literal receiver
            # source chain; fixed PNG headers can prove the opened P/I;16
            # cases, while other opened/unknown images remain conservative.
            arguments = step.get("arguments")
            target_mode = _workflow_literal(arguments, "mode")
            matrix = _workflow_literal(arguments, "matrix")
            source_mode = receiver_source_mode(step)
            if matrix is not None:
                return True
            if target_mode is None:
                # ``convert_with_input`` chooses RGB/RGBA for a known P source
                # and still executes that conversion eagerly; an unknown
                # opened source is not resolved here and remains conservative.
                return source_mode is not None
            if source_mode is not None and target_mode == source_mode:
                return True
            if target_mode in {"1", "P", "PA"}:
                return True
            if source_mode in {"CMYK", "HSV", "YCbCr", "I", "F", "P", "PA"}:
                # PA->RGB is the one non-standard conversion deliberately
                # retained as a lazy byte converter in convert.rs.
                if source_mode == "PA" and target_mode == "RGB":
                    return False
                # HSV/YCbCr -> I/F normalize through RGB, then queue the
                # ordinary byte converter; do not claim eager execution.
                if source_mode in {"HSV", "YCbCr"} and target_mode in {"I", "F"}:
                    return False
                return True
            if source_mode in {"I;16", "I;16L", "I;16B", "I;16N"}:
                return target_mode == "CMYK"
            # The mode-1 source path expands to L before recursively
            # converting; only an L target becomes the eager same-mode copy.
            return source_mode == "1" and target_mode == "L"
        if key == ("PIL.Image.Image", "paste"):
            return paste_is_degenerate_solid(step)
        if key == ("PIL.Image.Image", "thumbnail"):
            # ``Image::thumbnail`` materializes synchronously and returns
            # before any division or queueing when the requested bounds do
            # not shrink a known source.
            return thumbnail_is_no_shrink(step)
        if key == ("PIL.ImageOps", "exif_transpose"):
            # ``ImageOps.exif_transpose`` copies a freshly-created image with
            # no EXIF record (or returns None in-place).  Fixed opened JPEG/
            # TIFF payloads can prove the same no-orientation branch by
            # mirroring ``Image::getexif`` and ``exif_get_orientation``;
            # unknown opened sources remain conservative.
            return exif_transpose_is_known_noop(step)
        if key == ("PIL.Image.Image", "putpixel"):
            # A degenerate/out-of-source crop creates a new blank canvas and
            # never reads the receiver.  A preceding queued PutPixel is
            # therefore not part of the observed result and cannot require a
            # backend receipt.  Restrict this proof to the same bound image.
            receiver = receiver_binding(step)
            step_index = next(
                (index for index, candidate in enumerate(steps) if candidate is step),
                len(steps),
            )
            if receiver_source_mode(step) in _IMMEDIATE_SCALAR_MODES:
                return True
            return receiver is not None and any(
                receiver_binding(later) == receiver
                and crop_discards_source(later)
                for later in steps[step_index + 1 :]
            )
        if key == ("PIL.Image.Image", "point"):
            # The Rust core mirrors Pillow's eager scalar affine path for
            # I/F/I;16* images. Byte LUTs still use the deferred Eval path.
            point_mode = _workflow_literal(step.get("arguments"), "mode")
            return point_mode == "F" or (
                bool(modes) and modes <= _IMMEDIATE_SCALAR_MODES
            )
        if key == ("PIL.Image.Image", "transform"):
            # An empty mesh is a direct filled image in Pillow, while affine,
            # extent, perspective, quad, and non-empty mesh transforms queue
            # a Transform node.
            method = _workflow_literal(step.get("arguments"), "method")
            data = _workflow_literal(step.get("arguments"), "data")
            return method == 4 and data == []
        return False

    always_indices = {
        index
        for index, step in enumerate(steps)
        if not definitely_eager(step)
        if (step.get("surface"), step.get("operation")) in _PIPELINE_ALWAYS_OPS
    }
    maybe_indices = {
        index
        for index, step in enumerate(steps)
        if not definitely_eager(step)
        if (step.get("surface"), step.get("operation")) in _PIPELINE_MAYBE_OPS
    }
    deferred_indices = always_indices | maybe_indices
    terminal = [
        receipt
        for receipt in receipts
        if receipt_terminal_complete(receipt) and receipt_is_meaningful(receipt)
    ]
    if terminal:
        return {"status": "complete", "reason": "terminal-complete receipt recorded"}
    if meaningful:
        if _receipts_are_pre_materialization_error(
            case, deferred_indices, meaningful, result
        ):
            return {
                "status": "not_applicable",
                "reason": "workflow ended in a public error before pipeline materialization",
            }
        return {
            "status": "partial_receipt",
            "reason": "receipt recorded without a terminal-complete boundary",
        }
    if _workflow_error_before_deferred(case, deferred_indices, result):
        return {
            "status": "not_applicable",
            "reason": "workflow ended in a public error before pipeline materialization",
        }
    if _workflow_has_public_error(result):
        return {
            "status": "indeterminate",
            "reason": "workflow errored after or during a potentially deferred operation",
        }
    if not deferred_indices:
        return {
            "status": "not_applicable",
            "reason": "workflow contains no deferred image-pipeline operation",
        }
    if not _workflow_terminal_boundary(case, deferred_indices):
        return {
            "status": "not_applicable",
            "reason": "workflow has no observed image-materialization boundary",
        }

    if maybe_indices and not always_indices:
        maybe_keys = {
            (steps[index].get("surface"), steps[index].get("operation"))
            for index in maybe_indices
        }
        if maybe_keys == {("PIL.Image.Image", "putpixel")} and modes and modes <= _IMMEDIATE_SCALAR_MODES:
            return {
                "status": "not_applicable",
                "reason": "putpixel uses immediate scalar storage for the declared image mode",
            }
        if (
            maybe_keys == {("PIL.Image.Image", "putpixel")}
            and modes
            and modes.isdisjoint(_IMMEDIATE_SCALAR_MODES)
        ):
            return {
                "status": "missing_receipt",
                "reason": "byte-oriented putpixel reached an observed boundary without a receipt",
            }
        return {
            "status": "indeterminate",
            "reason": "workflow may use an eager or deferred path; no receipt was recorded",
        }
    return {
        "status": "missing_receipt",
        "reason": "deferred image pipeline reached an observed boundary without a receipt",
    }


def strict_backend_pipeline_proof_error(
    side: str,
    case: dict[str, Any],
    receipts: list[dict[str, Any]],
    result: dict[str, Any],
) -> str | None:
    """Reject a successful strict SIMD/GPU workflow without terminal proof."""

    if (
        side != "target"
        or not STRICT_TARGET_BACKEND
        or BENCHMARK_ADAPTER
        or TARGET_BACKEND not in {"simd", "gpu"}
        or case.get("verification") == "fault-contract"
        or result.get("status") != "completed"
    ):
        return None
    classification = classify_pipeline_case(case, receipts, result=result)
    if classification["status"] == "not_applicable":
        # Deferred setup work that the public workflow never materializes does
        # not execute a backend and cannot require backend-selection proof.
        return None
    gaps = workflow_pipeline_observation_gaps(case)
    if gaps:
        steps = ", ".join(step_id for step_id, _ in gaps[:5])
        suffix = "…" if len(gaps) > 5 else ""
        return (
            f"strict {TARGET_BACKEND} parity has unobserved pipeline work "
            f"at step(s): {steps}{suffix}"
        )
    if classification["status"] in {
        "missing_receipt",
        "partial_receipt",
        "indeterminate",
    }:
        return (
            f"strict {TARGET_BACKEND} parity has no terminal backend proof: "
            f"{classification['reason']}"
        )
    return None


def append_strict_execution_error(result: dict[str, Any], message: str) -> None:
    """Turn a backend-proof gap into a case failure without changing pixels."""

    result["status"] = "not_run"
    errors = result.setdefault("execution_errors", [])
    error = {"step_id": None, "error": public_error(RuntimeError(message))}
    if error not in errors:
        errors.append(error)


# VERIFY: source=reviewed@2026-12-16; parity=pass@4d569acd790f4540a2506b885acacd30; benchmark=n/a
def normalized_public_error(
    exc: BaseException, *, side: str, step: dict[str, Any], tempdir: Path | str
) -> dict[str, Any]:
    """Normalize an error raised by either a workflow call or observation."""

    error = public_error(exc)
    error["message"] = error["message"].replace(str(tempdir), "<temporary>")
    error["message"] = normalize_memory_file_error_message(error["message"])
    if (
        side == "target"
        and step["surface"].startswith("PIL.ImageDraw")
        and error["message"].startswith("Draw.")
    ):
        error["message"] = "ImageDraw." + error["message"][len("Draw.") :]
    return error


def _isolate_display_workflow(function: Any) -> Any:
    """Scope viewer registry mutation to one independently-run workflow."""

    @wraps(function)
    def wrapped(*args: Any, **kwargs: Any) -> Any:
        side = args[0] if args else kwargs["side"]
        case = args[1] if len(args) > 1 else kwargs["case"]
        with isolated_viewer_registry(side, case, import_surface):
            return function(*args, **kwargs)

    return wrapped


def _arm_fault_contract_workflow(function: Any) -> Any:
    """Keep deterministic target faults in the same public workflow runner."""

    @wraps(function)
    def wrapped(side: str, case: dict[str, Any], *args: Any, **kwargs: Any) -> Any:
        if case.get("verification", "parity") != "fault-contract":
            return function(side, case, *args, **kwargs)
        if side == "source":
            return {
                "case_id": case["case_id"],
                "status": "not_applicable",
                "observations": [],
                "reason": "The fault contract is target-only; Pillow has no GPU batch API.",
            }
        fault_point = case["fault"]["point"]
        profile = target_profile_for_backend(TARGET_BACKEND)
        allowed = {
            item["id"]: item["target_profile"] for item in FAULT_POINTS
        }
        if allowed.get(fault_point) != profile:
            raise RuntimeError(
                f"fault point {fault_point!r} requires profile "
                f"{allowed.get(fault_point)!r}, selected {profile!r}"
            )
        test_api = importlib.import_module("pillow_rs._core")
        arm = getattr(test_api, "_arm_migration_test_fault", None)
        clear = getattr(test_api, "_clear_migration_test_fault", None)
        if not callable(arm) or not callable(clear):
            raise RuntimeError("target extension was built without the migration test-api")
        arm(fault_point)
        try:
            return function(side, case, *args, **kwargs)
        finally:
            clear()

    return wrapped


def direct_cpu_execution_receipt(
    side: str,
    step: dict[str, Any],
    *,
    requested_backend: str,
    requested_profile: str = "",
) -> dict[str, Any] | None:
    """Describe ImageDraw text's direct CPU route in the untimed proof run."""

    operation = step.get("operation")
    if (
        side != "target"
        or step.get("surface") != "PIL.ImageDraw.ImageDraw"
        or operation not in {"text", "multiline_text"}
    ):
        return None

    requested_backend = requested_backend.strip().lower()
    requested_profile = requested_profile.strip().lower()
    fallback_reason = None
    if requested_profile == "parallel-cpu":
        fallback_reason = (
            f"PIL.ImageDraw.ImageDraw.{operation} uses the serial direct CPU renderer; "
            "it does not execute the Parallel CPU strategy"
        )
    elif requested_backend != "cpu":
        fallback_reason = (
            f"PIL.ImageDraw.ImageDraw.{operation} uses the direct CPU renderer while "
            f"{requested_backend} was requested"
        )
    return {
        "status": "completed",
        "terminal_complete": False,
        "pipeline_relevant": False,
        "requested_backend": requested_backend,
        "actual_backend": "cpu",
        "operation_count": 1,
        "dispatch_count": 0,
        "fallback_reason": fallback_reason,
    }


def validate_cpu_strategy_receipts(receipts: list[dict[str, Any]]) -> None:
    """Check observed CPU selections against the injected architecture policy."""
    baseline = {
        "arm64": "aarch64", "aarch64": "aarch64",
        "x86_64": "x86_64", "AMD64": "x86_64", "i386": "x86",
    }.get(platform.machine())
    allowed = {
        "default": set(), "aarch64": {"aarch64"}, "neon": {"neon", "aarch64"},
        "x86": {"x86"}, "x86_64": {"x86_64"},
        "sse2": {"x86", "x86_64", "sse2"},
        "sse3": {"x86", "x86_64", "sse2", "sse3"},
        "ssse3": {"x86", "x86_64", "sse2", "sse3", "ssse3"},
        "avx": {"x86", "x86_64", "sse2", "sse3", "ssse3", "avx"},
        "avx_fma": {"x86", "x86_64", "sse2", "sse3", "ssse3", "avx", "avx_fma"},
        "avx2": {"x86", "x86_64", "sse2", "sse3", "ssse3", "avx", "avx2"},
        "avx2_fma": {"x86", "x86_64", "sse2", "sse3", "ssse3", "avx", "avx_fma", "avx2", "avx2_fma"},
        "avx512f": {"x86", "x86_64", "sse2", "sse3", "ssse3", "avx", "avx_fma", "avx2", "avx2_fma", "avx512f"},
        "wasm_simd128": {"wasm32", "wasm_simd128"},
    }
    permitted = allowed[TARGET_ARCHITECTURE] | {"default"}
    if baseline:
        permitted.add(baseline)
    for receipt in receipts:
        for operation in receipt.get("operation_telemetry") or ():
            selections = operation.get("strategy_selections")
            if selections is None:
                raise RuntimeError("CPU operation omitted strategy selection evidence")
            if operation.get("selected_architecture") and not selections:
                raise RuntimeError("CPU operation omitted its selected strategy")
            for selection in selections:
                selected = selection["architecture"]
                if selected not in permitted:
                    raise RuntimeError(
                        f"CPU strategy {selected!r} is outside requested "
                        f"architecture {TARGET_ARCHITECTURE!r}"
                    )
                if (selected != TARGET_ARCHITECTURE and TARGET_ARCHITECTURE != "default"
                        and not selection.get("fallback")):
                    raise RuntimeError(
                        f"CPU strategy {selected!r} omitted its fallback reason"
                    )


def strict_backend_fallback_error(
    side: str, receipt: dict[str, Any]
) -> str | None:
    """Explain why a strict SIMD/GPU run cannot accept this execution receipt."""

    if (
        side != "target"
        or not STRICT_TARGET_BACKEND
        or BENCHMARK_ADAPTER
        or TARGET_BACKEND not in {"simd", "gpu"}
    ):
        return None
    actual_backend = receipt.get("actual_backend")
    fallback_reason = receipt.get("fallback_reason")
    if fallback_reason:
        return (
            f"strict {TARGET_BACKEND} parity rejected CPU/backend fallback: "
            f"{fallback_reason}"
        )
    if not isinstance(actual_backend, str):
        if not receipt_has_pipeline_work(receipt):
            # Public wrappers can leave Python-copy phase diagnostics without
            # an executed pipeline operation. They are not backend receipts.
            return None
        return (
            f"strict {TARGET_BACKEND} parity has no actual-backend receipt "
            "for this execution"
        )
    # The runner verifies a singleton active backend in configure_target_backend.
    # Pipeline telemetry's requested_backend is intentionally None when that
    # backend was selected process-wide with enable_backend(); actual_backend
    # and the no-fallback receipt are the execution proof for that route.
    if actual_backend.lower() != TARGET_BACKEND:
        return (
            f"strict {TARGET_BACKEND} parity expected native {TARGET_BACKEND} "
            f"execution, but the receipt reports {actual_backend}"
        )
    return None


@_arm_fault_contract_workflow
@_isolate_display_workflow
def run_case(
    side: str,
    case: dict[str, Any],
    operation_index: dict[tuple[str, str], dict[str, Any]],
    tempdir: Path | str,
    *,
    timing_steps: set[str] | None = None,
    timing_sink: list[int] | None = None,
    telemetry_sink: list[dict[str, int]] | None = None,
    timing_boundary: str = "observed_steps",
    serialize_observations: bool = True,
    pipeline_execution_api: Any | None = None,
    pipeline_execution_sink: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    step_receipts: list[dict[str, int]] = []
    assets = AssetStore(
        case.get("assets", []),
        FIXTURE_ROOT / "assets",
        tempdir,
        case.get("_parity_asset_contents"),
    )
    if timing_sink is not None:
        # The manifest's base64 or external-file representation is harness
        # storage, not input work performed by either public implementation.
        # Resolve raw-byte fixtures before the workflow timer; keep public
        # Image.frombytes/open/filter/materialization calls inside it.
        assets.prepare_timed_input_assets()
    case_started_ns = time.perf_counter_ns()
    bindings: dict[str, Any] = {}
    step_results: dict[str, dict[str, Any]] = {}
    blocked_reason: str | None = None
    continue_independent_steps_after_error = (
        case.get("continue_independent_steps_after_error") is True
    )
    failed_step_ids: set[str] = set()
    terminal_receipt_index: int | None = None
    direct_execution_receipt_index: int | None = None
    fault_contract_observation: dict[str, Any] | None = None
    strict_execution_errors: list[dict[str, Any]] = []

    def append_execution_receipt(
        receipt: dict[str, Any], *, status: str, step_id: str
    ) -> None:
        nonlocal terminal_receipt_index
        receipt["status"] = status
        receipt["step_id"] = step_id
        if not receipt_has_pipeline_work(receipt):
            # Observation-only records describe the adapter boundary after a
            # deferred operation was drained.  Keep them in the sidecar, but
            # do not let them replace the real pipeline receipt candidate.
            receipt["pipeline_relevant"] = False
        set_receipt_terminal_complete(receipt)
        assert pipeline_execution_sink is not None
        pipeline_execution_sink.append(receipt)
        # A partial receipt is meaningful evidence of a pipeline attempt, but
        # it cannot become the terminal candidate for a successful observed
        # prefix.  Otherwise a later observation would mark that partial
        # record terminal and either violate the receipt contract or hide the
        # earlier completed backend identity.
        if status in {"completed", "cached"} and receipt_is_meaningful(receipt):
            terminal_receipt_index = len(pipeline_execution_sink) - 1
        strict_error = strict_backend_fallback_error(side, receipt)
        if strict_error is not None:
            strict_execution_errors.append(
                {
                    "step_id": step_id,
                    "error": public_error(RuntimeError(strict_error)),
                }
            )

    selected_indices = [
        index
        for index, step in enumerate(case["steps"])
        if timing_steps and step["step_id"] in timing_steps
    ]
    first_timed_index = selected_indices[0] if selected_indices else None
    last_timed_index = selected_indices[-1] if selected_indices else None
    group_started_ns = (
        time.perf_counter_ns()
        if timing_sink is not None and timing_boundary == "whole_workflow"
        else None
    )
    timed_materialized_observation_ids: set[str] = set()
    for step_index, step in enumerate(case["steps"]):
        step_id = step["step_id"]
        if blocked_reason is not None:
            if not continue_independent_steps_after_error:
                step_results[step_id] = {
                    "step_id": step_id,
                    "status": "not_run",
                    "reason": blocked_reason,
                }
                failed_step_ids.add(step_id)
                continue
            dependencies = (
                _descriptor_binding_steps(step.get("receiver"))
                | _descriptor_binding_steps(step.get("arguments", {}))
            )
            failed_dependencies = dependencies & failed_step_ids
            if failed_dependencies:
                failed_dependency = min(failed_dependencies)
                step_results[step_id] = {
                    "step_id": step_id,
                    "status": "not_run",
                    "reason": f"dependency step {failed_dependency} failed",
                }
                failed_step_ids.add(step_id)
                continue
        try:
            step_started_ns = time.perf_counter_ns()
            opdef = operation_definition(
                operation_index, step["surface"], step["operation"]
            )
            if (
                timing_sink is not None
                and timing_boundary == "observed_steps"
                and step_index == first_timed_index
            ):
                group_started_ns = time.perf_counter_ns()
            value = call_workflow_step(
                side,
                step,
                opdef,
                bindings,
                assets,
                pipeline_telemetry_api=pipeline_execution_api,
            )
            if (
                timing_sink is not None
                and step["surface"] == "PIL.Image.Image"
                and step["operation"] == "getdata"
                and (
                    timing_boundary == "whole_workflow"
                    or step_id in (timing_steps or set())
                )
            ):
                # Pillow returns a lazy ImagingCore sequence here, while a
                # target may eagerly allocate its result buffer during the
                # call. Consume the same public sequence on both sides before
                # stopping the timer so the benchmark includes equivalent
                # result materialization rather than comparing eager work to
                # a lazy view. Do not build a second list: iteration is the
                # consumer boundary and parity serialization remains separate.
                for _ in value:
                    pass
            if pipeline_execution_api is not None and pipeline_execution_sink is not None:
                receipt = pipeline_execution_api.take_pipeline_telemetry()
                if receipt is not None:
                    append_execution_receipt(
                        receipt, status="completed", step_id=step_id
                    )
                    if (
                        step_index == len(case["steps"]) - 1
                        and step_id not in case.get("observations", [])
                        and not receipt_is_meaningful(receipt)
                    ):
                        # A final eager/observation-only record cannot prove
                        # an earlier deferred operation that was never
                        # observed at this workflow boundary.
                        terminal_receipt_index = None
                elif (direct_receipt := direct_cpu_execution_receipt(
                    side,
                    step,
                    requested_backend=TARGET_BACKEND,
                    requested_profile=TARGET_PROFILE_OVERRIDE,
                )) is not None:
                    direct_receipt["step_id"] = step_id
                    pipeline_execution_sink.append(direct_receipt)
                    direct_execution_receipt_index = len(pipeline_execution_sink) - 1
                    strict_error = strict_backend_fallback_error(
                        side, direct_receipt
                    )
                    if strict_error is not None:
                        strict_execution_errors.append(
                            {
                                "step_id": step_id,
                                "error": public_error(RuntimeError(strict_error)),
                            }
                        )
                elif (
                    step_index == len(case["steps"]) - 1
                    and step_id not in case.get("observations", [])
                ):
                    # A missing receipt on a final pipeline operation must
                    # not inherit an earlier dispatch and masquerade as proof
                    # for this workflow.  An observed final result is the
                    # exception: its successful serialization is the boundary
                    # that proves the prior candidate ran, even when the
                    # result operation itself emits no separate receipt.
                    terminal_receipt_index = None
            step_elapsed_ns = time.perf_counter_ns() - step_started_ns
            if telemetry_sink is not None:
                step_receipts.append(
                    {"step_id": step_id, "duration_ns": step_elapsed_ns}
                )
            if (
                group_started_ns is not None
                and timing_sink is not None
                and timing_boundary == "observed_steps"
                and step_index == last_timed_index
            ):
                result_shape = opdef["source"]["result"]["shape"]
                observation_requires_materialization = (
                    step_id in case.get("observations", [])
                    and _observation_needs_timed_materialization(
                        case,
                        step,
                        result_shape,
                        timed_through_index=(
                            last_timed_index if last_timed_index is not None else -1
                        ),
                    )
                )
                if observation_requires_materialization:
                    observation_started_ns = time.perf_counter_ns()
                    materialize_value_for_timing(value, result_shape)
                    timed_materialized_observation_ids.add(step_id)
                    step_receipts.append(
                        {
                            "step_id": "__observation__",
                            "duration_ns": time.perf_counter_ns()
                            - observation_started_ns,
                        }
                    )
                    if (
                        pipeline_execution_api is not None
                        and pipeline_execution_sink is not None
                    ):
                        receipt = pipeline_execution_api.take_pipeline_telemetry()
                        if receipt is not None:
                            append_execution_receipt(
                                receipt, status="completed", step_id=step_id
                            )
                        if (
                            terminal_receipt_index is not None
                            and _observation_materializes_pipeline(case, step)
                        ):
                            set_receipt_terminal_complete(
                                pipeline_execution_sink[terminal_receipt_index], True
                            )
                timing_sink.append(time.perf_counter_ns() - group_started_ns)
                group_started_ns = None
            bindings[step_id] = value
            step_results[step_id] = {"step_id": step_id, "status": "ok", "_value": value}
        except BaseException as exc:  # public failures are part of the contract
            if pipeline_execution_api is not None and pipeline_execution_sink is not None:
                receipt = pipeline_execution_api.take_pipeline_telemetry()
                if receipt is not None:
                    append_execution_receipt(
                        receipt, status="partial", step_id=step_id
                    )
                if step_index == len(case["steps"]) - 1:
                    terminal_receipt_index = None
            error = normalized_public_error(
                exc, side=side, step=step, tempdir=tempdir
            )
            if (
                side == "target"
                and case.get("verification") == "fault-contract"
                and step_id
                == FAULT_CONTRACTS[case["fault"]["contract"]]["step_id"]
            ):
                contract = FAULT_CONTRACTS[case["fault"]["contract"]]
                fault_contract_observation = {
                    "contract_id": case["fault"]["contract"],
                    "step_id": step_id,
                    "observed": {
                        field: json_safe(getattr(exc, field, None))
                        for field in contract["observed_fields"]
                    },
                }
            step_results[step_id] = {
                "step_id": step_id,
                "status": "error",
                "error": error,
            }
            if blocked_reason is None:
                blocked_reason = f"dependency step {step_id} failed"
            failed_step_ids.add(step_id)

    if not serialize_observations:
        execution_errors = [
            {
                "step_id": step_id,
                "error": result.get("error"),
            }
            for step_id, result in step_results.items()
            if result.get("status") == "error"
        ]
        execution_errors.extend(strict_execution_errors)
        observation_ids = list(case.get("observations", []))
        timed_observation_errors: list[dict[str, Any]] = []
        for observation_index, observation_id in enumerate(observation_ids):
            result = step_results.get(observation_id)
            if result is None or result.get("status") != "ok":
                continue
            step = next(
                (item for item in case["steps"] if item["step_id"] == observation_id),
                None,
            )
            if step is None:
                continue
            if observation_id in timed_materialized_observation_ids:
                continue
            # GetData's public sequence is consumed in the measured call above.
            # Reiterating a sequence here would do duplicate work and would be
            # incorrect for a single-pass public iterator.
            if step["surface"] == "PIL.Image.Image" and step["operation"] == "getdata":
                continue
            if (
                timing_boundary == "observed_steps"
                and observation_id not in (timing_steps or set())
            ):
                continue
            opdef = operation_definition(
                operation_index, step["surface"], step["operation"]
            )
            shape = opdef["source"]["result"]["shape"]
            timed_through_index = (
                len(case["steps"]) - 1
                if timing_boundary == "whole_workflow"
                else last_timed_index
                if last_timed_index is not None
                else -1
            )
            if not _observation_needs_timed_materialization(
                case,
                step,
                shape,
                timed_through_index=timed_through_index,
            ):
                continue
            observation_started_ns = time.perf_counter_ns()
            try:
                materialize_value_for_timing(result["_value"], shape)
                if pipeline_execution_api is not None and pipeline_execution_sink is not None:
                    receipt = pipeline_execution_api.take_pipeline_telemetry()
                    if receipt is not None:
                        append_execution_receipt(
                            receipt, status="completed", step_id=observation_id
                        )
                    if (
                        terminal_receipt_index is not None
                        and _observation_materializes_pipeline(case, step)
                    ):
                        set_receipt_terminal_complete(
                            pipeline_execution_sink[terminal_receipt_index], True
                        )
            except BaseException as exc:  # materialization is a public observation
                if pipeline_execution_api is not None and pipeline_execution_sink is not None:
                    receipt = pipeline_execution_api.take_pipeline_telemetry()
                    if receipt is not None:
                        append_execution_receipt(
                            receipt, status="partial", step_id=observation_id
                        )
                    if observation_index == len(observation_ids) - 1:
                        terminal_receipt_index = None
                timed_observation_errors.append(
                    {
                        "step_id": observation_id,
                        "error": normalized_public_error(
                            exc, side=side, step=step, tempdir=tempdir
                        ),
                    }
                )
            finally:
                step_receipts.append(
                    {
                        "step_id": "__observation__",
                        "duration_ns": time.perf_counter_ns() - observation_started_ns,
                    }
                )
        execution_errors.extend(timed_observation_errors)
        if (
            group_started_ns is not None
            and timing_sink is not None
            and timing_boundary in {"whole_workflow", "observed_steps"}
        ):
            timing_sink.append(time.perf_counter_ns() - group_started_ns)
            group_started_ns = None
        phase_totals = _phase_totals(
            case, step_receipts, case_started_ns, timing_steps=timing_steps
        )
        if telemetry_sink is not None:
            telemetry_sink.append(phase_totals)
        if blocked_reason is None and terminal_receipt_index is not None:
            if pipeline_execution_sink is not None:
                set_receipt_terminal_complete(
                    pipeline_execution_sink[terminal_receipt_index], True
                )
        elif (
            blocked_reason is None
            and not timed_observation_errors
            and direct_execution_receipt_index is not None
            and pipeline_execution_sink is not None
        ):
            # The benchmark proof pass skips observation serialization after
            # parity has already established the result contract. A successful
            # eager direct operation still completes its own execution receipt.
            set_receipt_terminal_complete(
                pipeline_execution_sink[direct_execution_receipt_index], True
            )
        return {
            "case_id": case["case_id"],
            # Timing receipts are also the execution gate for benchmark-only
            # workflows.  Keep parity result serialization unchanged while
            # exposing a bounded failure state to the benchmark runner.
            "status": (
                "completed"
                if (
                    blocked_reason is None
                    and not timed_observation_errors
                    and not strict_execution_errors
                )
                else "not_run"
            ),
            "observations": [],
            "execution_errors": execution_errors,
            "phase_totals_ns": phase_totals,
            **(
                {"fault_contract_observation": fault_contract_observation}
                if case.get("verification") == "fault-contract"
                else {}
            ),
        }

    observations: list[dict[str, Any]] = []
    observation_ids = list(case.get("observations", []))
    # Keep the last successful pipeline receipt as a terminal candidate when
    # observation serialization itself emits no telemetry.  Each successful
    # observed result can mark that candidate terminal for its own deferred
    # boundary; a later unobserved public error does not erase that evidence.
    for observation_index, observation_id in enumerate(observation_ids):
        result = step_results.get(observation_id)
        if result is None:
            observations.append(
                {
                    "step_id": observation_id,
                    "status": "not_run",
                    "reason": "observation step is not present in workflow",
                }
            )
            continue
        if result["status"] != "ok":
            observations.append(result)
            continue
        step = next(item for item in case["steps"] if item["step_id"] == observation_id)
        opdef = operation_definition(operation_index, step["surface"], step["operation"])
        shape = opdef["source"]["result"]["shape"]
        try:
            expected_handle = None
            receiver_descriptor = step.get("receiver")
            if step["surface"] == "PIL.ImageDraw" and step["operation"] == "Draw":
                image_descriptor = step.get("arguments", {}).get("im")
                if (
                    isinstance(image_descriptor, dict)
                    and image_descriptor.get("kind") == "binding"
                ):
                    expected_handle = bindings[image_descriptor["step_id"]]
            elif (
                side == "target"
                and step["surface"] == "PIL.Image.Image"
                and step["operation"] == "getim"
                and isinstance(receiver_descriptor, dict)
                and receiver_descriptor.get("kind") == "binding"
            ):
                receiver = bindings[receiver_descriptor["step_id"]]
                expected_handle = getattr(receiver, "_rust_image", receiver)
            observed_receiver = None
            if (
                step["surface"] == "PIL.ImageText.Text"
                and step["operation"] == "wrap"
                and isinstance(receiver_descriptor, dict)
                and receiver_descriptor.get("kind") == "binding"
            ):
                observed_receiver = bindings[receiver_descriptor["step_id"]]
            value = serialize_value(
                result["_value"],
                shape,
                side=side,
                surface=step["surface"],
                operation=step["operation"],
                expected_handle=expected_handle,
                receiver=observed_receiver,
            )
            if pipeline_execution_api is not None and pipeline_execution_sink is not None:
                receipt = pipeline_execution_api.take_pipeline_telemetry()
                if receipt is not None:
                    append_execution_receipt(
                        receipt, status="completed", step_id=observation_id
                    )
                # An observed image/result is a real materialization boundary
                # even when a later, unrelated workflow step raises.  Mark
                # the receipt for that boundary now; a later unobserved
                # failure must not turn a completed prefix into a false gap.
                if (
                    terminal_receipt_index is not None
                    and _observation_materializes_pipeline(case, step)
                ):
                    set_receipt_terminal_complete(
                        pipeline_execution_sink[terminal_receipt_index], True
                    )
        except BaseException as exc:  # materialization is a public observation
            if pipeline_execution_api is not None and pipeline_execution_sink is not None:
                receipt = pipeline_execution_api.take_pipeline_telemetry()
                if receipt is not None:
                    append_execution_receipt(
                        receipt, status="partial", step_id=observation_id
                    )
                if observation_index == len(observation_ids) - 1:
                    # A failed final observation invalidates the candidate;
                    # earlier receipts must not masquerade as terminal proof.
                    terminal_receipt_index = None
            observations.append(
                {
                    "step_id": observation_id,
                    "status": "error",
                    "error": normalized_public_error(
                        exc, side=side, step=step, tempdir=tempdir
                    ),
                }
            )
            continue
        observations.append(
            {"step_id": observation_id, "status": "ok", "value": value}
        )
    workflow_complete = (
        blocked_reason is None
        and not strict_execution_errors
        and all(observation.get("status") == "ok" for observation in observations)
    )
    if (
        workflow_complete
        and terminal_receipt_index is not None
        and pipeline_execution_sink is not None
    ):
        set_receipt_terminal_complete(
            pipeline_execution_sink[terminal_receipt_index], True
        )
    elif (
        workflow_complete
        and direct_execution_receipt_index is not None
        and pipeline_execution_sink is not None
    ):
        set_receipt_terminal_complete(
            pipeline_execution_sink[direct_execution_receipt_index], True
        )
    if (
        group_started_ns is not None
        and timing_sink is not None
        and timing_boundary in {"whole_workflow", "observed_steps"}
    ):
        timing_sink.append(time.perf_counter_ns() - group_started_ns)
        group_started_ns = None
    phase_totals = _phase_totals(
        case, step_receipts, case_started_ns, timing_steps=timing_steps
    )
    if telemetry_sink is not None:
        telemetry_sink.append(phase_totals)
    execution_errors = [
        {
            "step_id": step_id,
            "error": step_result.get("error"),
        }
        for step_id, step_result in step_results.items()
        if step_result.get("status") == "error"
    ]
    execution_errors.extend(strict_execution_errors)
    return {
        "case_id": case["case_id"],
        "status": "completed" if workflow_complete else "not_run",
        "observations": observations,
        # This private diagnostic is consumed by the target-side receipt
        # evidence writer; ``run_side`` strips it from public observations.
        "execution_errors": execution_errors,
        **(
            {"fault_contract_observation": fault_contract_observation}
            if case.get("verification") == "fault-contract"
            else {}
        ),
    }


def _phase_totals(
    case: dict[str, Any],
    step_receipts: list[dict[str, int]] | None,
    case_started_ns: int,
    *,
    timing_steps: set[str] | None = None,
) -> dict[str, int]:
    """Aggregate adapter-visible setup, pipeline, terminal, and total phases."""

    timed_steps = timing_steps or set()
    durations = {
        item["step_id"]: int(item["duration_ns"])
        for item in (step_receipts or [])
    }
    setup = 0
    pipeline = 0
    terminal = 0
    for step in case.get("steps", []):
        step_id = step["step_id"]
        operation = step.get("operation")
        duration = durations.get(step_id, 0)
        if step_id == "materialize" or operation == "tobytes":
            terminal += duration
        elif (
            str(step_id).startswith("setup")
            or (
                step_id not in timed_steps
                and operation in {"new", "open", "load", "frombytes", "frombuffer"}
            )
        ):
            setup += duration
        else:
            pipeline += duration
    terminal += sum(
        int(item["duration_ns"])
        for item in (step_receipts or [])
        if item["step_id"] == "__observation__"
    )
    return {
        "setup_ns": setup,
        "pipeline_ns": pipeline,
        "terminal_ns": terminal,
        "total_ns": max(0, time.perf_counter_ns() - case_started_ns),
    }


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def load_manifest(
    path: Path | None = None, *, input_store: str = "postgres"
) -> dict[str, Any]:
    """Load the source contract or a YAML copy used by benchmark adapters."""

    selected_store = input_store.strip().lower()
    if selected_store not in {
        "",
        "postgres",
        "postgresql",
        "fixture",
        "fixtures",
        "file",
        "files",
    }:
        raise ValueError(f"unsupported parity input store: {input_store!r}")
    if selected_store in {"postgres", "postgresql"}:
        from scripts.build_migration_parity_manifest import build_manifest

        manifest = build_manifest()
        return validate_fixed_manifest(manifest)
    if path is None:
        raise ValueError("benchmark manifest loading requires a manifest path")
    manifest = yaml.safe_load(path.read_text(encoding="utf-8"))
    return validate_fixed_manifest(manifest, manifest_path=path)


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def selected_case_ids(args: argparse.Namespace) -> list[str]:
    """Return explicit case IDs supplied directly on the command line."""

    selected = [str(item).strip() for item in (args.case_id or [])]
    if any(not case_id for case_id in selected):
        raise ValueError("explicit case IDs must not be empty")
    if len(selected) != len(set(selected)):
        raise ValueError("explicit case selection contains duplicate IDs")
    return selected


# VERIFY: source=pending; parity=pending; benchmark=n/a
def load_cases(
    manifest: dict[str, Any],
    *,
    case_ids: set[str] | None,
    surface: str | None,
    manifest_path: Path | None = None,
    input_store: str = "postgres",
) -> tuple[list[dict[str, Any]], dict[str, str]]:
    selected_store = input_store.strip().lower()
    if selected_store not in {"postgres", "postgresql"}:
        raise ValueError("parity inputs are available only from PostgreSQL")

    from scripts.migration_parity.pillow_fixture_adapter import (
        PROJECT_ID,
        record_to_runner_case,
    )
    from scripts.parity_store import MAX_CASE_BATCH_SIZE

    store, specification_digest, snapshot_validation = open_postgres_snapshot(
        manifest
    )
    cases: list[dict[str, Any]] = []
    case_inputs: dict[str, str] = {}
    known_case_ids: set[str] = set()
    manifest_paths = set(manifest["input_index"]["parity"])
    requested_ids = sorted(case_ids) if case_ids else None
    # Explicit IDs are read without a surface predicate so that a known case
    # on another surface is not misreported as missing.
    query_surface = surface if requested_ids is None else None
    try:
        for records, _estimated_bytes in store.iter_case_batches(
            PROJECT_ID,
            specification_digest,
            maximum_cases=MAX_CASE_BATCH_SIZE,
            surface_id=query_surface,
            case_ids=requested_ids,
            snapshot_validation=snapshot_validation,
        ):
            for record in records:
                if record.source_document not in manifest_paths:
                    raise ValueError(
                        f"PostgreSQL case {record.case_id!r} references a document "
                        "outside the manifest"
                    )
                known_case_ids.add(record.case_id)
                case = record_to_runner_case(record)
                if surface and case["surface"] != surface:
                    continue
                if case["case_id"] in case_inputs:
                    raise ValueError(f"duplicate active case ID: {case['case_id']}")
                cases.append(case)
                case_inputs[case["case_id"]] = record.source_document
        unknown_case_ids = sorted((case_ids or set()) - known_case_ids)
        if unknown_case_ids:
            raise ValueError(
                "unknown requested parity case ID(s): "
                + ", ".join(unknown_case_ids)
            )
    finally:
        store.close()
    cases.sort(key=lambda item: item["case_id"])
    return _promote_source_parity_output_cases(cases), case_inputs


# VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=n/a
def _promote_source_parity_output_cases(
    cases: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    """Use Pillow for supported modes frozen as target-output cases."""

    for case in cases:
        if case.get("verification") != "expected-output":
            continue
        supported_requirements = _PILLOW_SOURCE_PARITY_OUTPUT_REQUIREMENTS.get(
            (case.get("surface"), case.get("operation")),
            frozenset(),
        )
        if supported_requirements.intersection(case.get("covers", [])):
            case["verification"] = "parity"
    return cases


# VERIFY: source=reviewed@2026-12-16; parity=pass@04eea6ab325749cf8011612b09845b6f; benchmark=n/a
def open_postgres_snapshot(
    manifest: dict[str, Any],
    *,
    specification_digest_override: bytes | None = None,
):
    """Open the active or explicitly selected immutable PostgreSQL snapshot."""

    repository_path = str(ROOT)
    if repository_path not in sys.path:
        sys.path.insert(0, repository_path)
    from scripts.migration_parity.pillow_fixture_adapter import (
        IMPORTER_SCHEMA,
        MANIFEST_SOURCE_REF,
        manifest_document_digest,
        parity_specification_digest,
    )
    from scripts.parity_store.connection import (
        DEFAULT_ENV_FILE,
        database_dsn,
        load_env_file,
    )
    from scripts.parity_store.compact_postgres import CompactPostgresStore

    env_file = Path(os.environ.get("PARITY_STORE_ENV_FILE", DEFAULT_ENV_FILE))
    load_env_file(env_file)
    store = CompactPostgresStore.connect(database_dsn())
    try:
        manifest_digest = manifest_document_digest(manifest)
        specification_digest = (
            parity_specification_digest(manifest)
            if specification_digest_override is None
            else specification_digest_override
        )
        supplied_digest = os.environ.get(
            "MIGRATION_PARITY_INPUT_SPECIFICATION_DIGEST", ""
        ).strip()
        if supplied_digest:
            try:
                supplied = bytes.fromhex(supplied_digest)
            except ValueError as exc:
                raise ValueError(
                    "MIGRATION_PARITY_INPUT_SPECIFICATION_DIGEST must be a SHA-256 hex digest"
                ) from exc
            if supplied != specification_digest:
                raise ValueError(
                    "MIGRATION_PARITY_INPUT_SPECIFICATION_DIGEST does not match "
                    "the selected PostgreSQL snapshot"
                )
        validation = (
            (
                MANIFEST_SOURCE_REF,
                manifest_digest,
                manifest["schema"],
                IMPORTER_SCHEMA,
            )
            if specification_digest_override is None
            else store.retry_snapshot_validation(
                "pillow-rs",
                specification_digest,
                MANIFEST_SOURCE_REF,
                manifest_digest,
                manifest["schema"],
                tuple(manifest["input_index"]["parity"]),
            )
        )
        return store, specification_digest, validation
    except BaseException:
        store.close()
        raise


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def parity_snapshot_identity(manifest: dict[str, Any]) -> dict[str, str]:
    """Identify the immutable PostgreSQL input snapshot for evidence receipts."""

    store, specification_digest, validation = open_postgres_snapshot(manifest)
    try:
        return {
            "project_id": "pillow-rs",
            "specification_sha256": specification_digest.hex(),
            "manifest_sha256": validation[1].hex(),
        }
    finally:
        store.close()


# VERIFY: source=pending; parity=pending; benchmark=pending
def build_operation_index(manifest: dict[str, Any]) -> dict[tuple[str, str], dict[str, Any]]:
    return {
        (surface["id"], operation["id"]): operation
        for surface in manifest["surfaces"]
        for operation in surface["operations"]
    }


@lru_cache(maxsize=1)
def parity_worker_operation_index() -> dict[tuple[str, str], dict[str, Any]]:
    """Validate the source contract once in the parity orchestrator."""
    return build_operation_index(load_manifest(input_store="postgres"))


def parity_worker_payload(cases: list[dict[str, Any]]) -> dict[str, Any]:
    """Send only the operations used by this in-memory adapter request."""
    index = parity_worker_operation_index()
    keys = {
        (step["surface"], step["operation"])
        for case in cases
        for step in case.get("steps", [])
    }
    keys.update((case["surface"], case["operation"]) for case in cases)
    return {
        "cases": cases,
        "operations": [
            [surface, operation, operation_definition(index, surface, operation)]
            for surface, operation in sorted(keys)
        ],
    }


def select_cases_for_profile(
    cases: list[dict[str, Any]],
    case_inputs: dict[str, str],
    operation_index: dict[tuple[str, str], dict[str, Any]],
    *,
    profile: str,
    explicitly_selected: set[str],
) -> tuple[list[dict[str, Any]], dict[str, str]]:
    """Route shared cases by operation applicability and runner profile."""

    selected: list[dict[str, Any]] = []
    for case in cases:
        if case.get("verification", "parity") != "fault-contract":
            if profile != "python-gpu-fault-contract":
                selected.append(case)
            elif case["case_id"] in explicitly_selected:
                raise ValueError(
                    f"{case['case_id']} is an ordinary parity case and cannot run "
                    "under the GPU fault-contract profile"
                )
            continue
        operation = operation_index[(case["surface"], case["operation"])]
        supported_profiles = operation["fault_contract"]["target_profiles"]
        if profile in supported_profiles:
            selected.append(case)
        elif case["case_id"] in explicitly_selected:
            raise ValueError(
                f"{case['case_id']} requires one of fault-contract profiles "
                f"{supported_profiles}, selected {profile}"
            )
    return selected, {
        case["case_id"]: case_inputs[case["case_id"]] for case in selected
    }


def configure_target_backend() -> dict[str, Any]:
    """Select one backend for a target-only parity or coverage process.

    The public target facade owns backend state; the harness only performs the
    process-local setup needed to collect a separate backend observation.  The
    CPU pool remains the implementation fallback for operations that the
    selected backend does not advertise.
    """

    target = importlib.import_module("pillow_rs")
    if TARGET_ARCHITECTURE not in TARGET_ARCHITECTURE_NAMES:
        raise ValueError(f"unknown target CPU architecture: {TARGET_ARCHITECTURE!r}")
    if TARGET_BACKEND != "cpu" and TARGET_ARCHITECTURE_EXPLICIT:
        raise ValueError("CPU architecture selection requires MIGRATION_TARGET_BACKEND=cpu")
    if TARGET_GPU_ADAPTER_INDEX_EXPLICIT and TARGET_BACKEND != "gpu":
        raise ValueError(
            "GPU adapter selection requires MIGRATION_TARGET_BACKEND=gpu"
        )
    requested_gpu_adapter_index = None
    if TARGET_GPU_ADAPTER_INDEX_EXPLICIT:
        try:
            requested_gpu_adapter_index = int(TARGET_GPU_ADAPTER_INDEX)
        except ValueError as exc:
            raise ValueError(
                "MIGRATION_TARGET_GPU_ADAPTER_INDEX must be a non-negative integer"
            ) from exc
        if requested_gpu_adapter_index < 0:
            raise ValueError(
                "MIGRATION_TARGET_GPU_ADAPTER_INDEX must be a non-negative integer"
            )
    parallel_enabled = bool(target.parallel_feature_enabled())
    wants_parallel_cpu = TARGET_PROFILE_OVERRIDE == "parallel-cpu"
    wants_gpu_fault_contract = TARGET_PROFILE_OVERRIDE == "gpu-fault-contract"
    if parallel_enabled != wants_parallel_cpu:
        expected = "parallel-cpu" if parallel_enabled else "default serial CPU"
        raise RuntimeError(
            f"target feature profile mismatch: expected {expected}; "
            "build with the matching Make target and MIGRATION_TARGET_PROFILE"
        )
    if wants_gpu_fault_contract:
        if TARGET_BACKEND != "gpu":
            raise RuntimeError("the GPU fault-contract profile requires the GPU backend")
        test_api = importlib.import_module("pillow_rs._core")
        if not all(
            callable(getattr(test_api, name, None))
            for name in (
                "_arm_migration_test_fault",
                "_clear_migration_test_fault",
            )
        ):
            raise RuntimeError(
                "GPU fault-contract profile requires a pillow-rs-py test-api build"
            )
    available = {str(name).lower() for name in target.available_backends()}
    if TARGET_BACKEND not in available:
        raise RuntimeError(
            f"requested target backend {TARGET_BACKEND!r} is not compiled; "
            f"available backends: {sorted(available)}"
        )
    for name in ("cpu", "simd", "gpu"):
        target.disable_backend(name)
    if not target.enable_backend(TARGET_BACKEND):
        raise RuntimeError(f"failed to activate target backend {TARGET_BACKEND!r}")
    active = [str(name).lower() for name in target.active_backends()]
    if active != [TARGET_BACKEND]:
        raise RuntimeError(
            f"requested target backend {TARGET_BACKEND!r}, but active backend state is {active!r}"
        )
    architecture_setter = getattr(
        importlib.import_module("pillow_rs._core"),
        "_set_migration_target_architecture",
        None,
    )
    if TARGET_ARCHITECTURE_EXPLICIT and architecture_setter is None:
        raise RuntimeError(
            "CPU architecture selection requires the test-api build; "
            "use make build-parity-cpu-architecture"
        )
    if TARGET_ARCHITECTURE_EXPLICIT:
        architecture_setter(TARGET_ARCHITECTURE)
    if TARGET_GPU_ADAPTER_INDEX_EXPLICIT:
        gpu_adapter_info = getattr(
            importlib.import_module("pillow_rs._core"),
            "_migration_gpu_adapter_info",
            None,
        )
        if not callable(gpu_adapter_info):
            raise RuntimeError(
                "the built GPU extension does not expose adapter identity; "
                "rebuild pillow-rs-py with the default GPU feature"
            )
    return {
        "requested": TARGET_BACKEND,
        "available": sorted(available),
        "active": active,
        "requested_architecture": (
            TARGET_ARCHITECTURE if TARGET_BACKEND == "cpu" else None
        ),
        "requested_gpu_adapter_index": requested_gpu_adapter_index,
    }


def gpu_adapter_identity(value: Any) -> dict[str, Any] | None:
    """Convert the target extension's adapter tuple into a receipt object."""

    if value is None:
        return None
    if not isinstance(value, (tuple, list)) or len(value) != 8:
        raise RuntimeError("GPU adapter query returned an invalid identity")
    index, name, vendor, device, device_type, backend, driver, driver_info = value
    if index is not None and (
        not isinstance(index, int) or isinstance(index, bool)
    ):
        raise RuntimeError("GPU adapter identity has an invalid selection index")
    return {
        "selection_index": index,
        "name": str(name),
        "vendor": int(vendor),
        "device": int(device),
        "device_type": str(device_type),
        "backend": str(backend),
        "driver": str(driver),
        "driver_info": str(driver_info),
    }


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def side_identity(side: str) -> dict[str, Any]:
    if side == "source":
        pil = importlib.import_module("PIL")
        version = str(getattr(pil, "__version__", ""))
        implementation, expected_version = timed_source_identity()
        if version != expected_version:
            raise RuntimeError(
                f"{implementation} source version {version!r}, expected {expected_version}"
            )
        oracle_path = Path(pil.__file__).resolve()
        expected_root = (ROOT / "pillow-rs-py" / "python").resolve()
        if expected_root in oracle_path.parents:
            raise RuntimeError(f"Pillow oracle imported from target checkout: {oracle_path}")
        return {
            "side": "source",
            "implementation": implementation,
            "version": version,
            "path": str(oracle_path),
            "public_module": "PIL",
        }
    backend_state = configure_target_backend()
    core = importlib.import_module("pillow_rs._core")
    backend_state["detected_host_architecture"] = str(
        core._migration_detected_architecture()
    ).strip().lower()
    target = importlib.import_module("pillow_rs")
    target_path = Path(target.__file__).resolve()
    expected_root = (ROOT / "pillow-rs-py" / "python").resolve()
    if expected_root not in target_path.parents:
        raise RuntimeError(f"target imported outside checkout: {target_path}")
    public = importlib.import_module("PIL")
    public_path = Path(public.__file__).resolve()
    if expected_root not in public_path.parents:
        raise RuntimeError(f"target public PIL imported outside checkout: {public_path}")
    public_version = str(getattr(public, "__version__", ""))
    target_version = str(getattr(target, "__version__", "unknown"))
    if public_version != target_version:
        raise RuntimeError(
            f"target public PIL version {public_version!r} differs from "
            f"pillow_rs version {target_version!r}"
        )
    return {
        "side": "target",
        "implementation": "pillow-rs",
        "version": target_version,
        "path": str(target_path),
        "public_module": "PIL",
        "public_path": str(public_path),
        "backend": TARGET_BACKEND,
        "backend_state": backend_state,
    }


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def _run_side_subprocess_batch(
    side: str,
    manifest_path: Path,
    cases: list[dict[str, Any]],
    timeout_seconds: int,
    *,
    environment: dict[str, str | None] | None = None,
    attestation: AttestationCollector | None = None,
) -> tuple[dict[str, str], dict[str, dict[str, Any]]]:
    if attestation is not None and not BENCHMARK_ADAPTER:
        raise ValueError("filesystem attestations are reserved for benchmark runs")
    if not BENCHMARK_ADAPTER:
        from scripts.parity_store import MAX_CASE_BATCH_SIZE

        if not 0 < len(cases) <= MAX_CASE_BATCH_SIZE:
            raise ValueError(
                "parity adapter requests must contain 1 to "
                f"{MAX_CASE_BATCH_SIZE} cases"
            )
    payload = json.dumps(
        cases if BENCHMARK_ADAPTER else parity_worker_payload(cases),
        separators=(",", ":"),
    )
    if side == "source" and os.environ.get(TIMED_SOURCE_FLAG) == "1":
        adapter_python = os.environ.get(
            "MIGRATION_BENCHMARK_SOURCE_PYTHON",
            os.environ.get("MIGRATION_ORACLE_PYTHON", sys.executable),
        )
    else:
        adapter_python = (
            os.environ.get("MIGRATION_ORACLE_PYTHON", sys.executable)
            if side == "source"
            else sys.executable
        )
    command = [adapter_python, str(Path(__file__).resolve()), "--side", side]
    if BENCHMARK_ADAPTER:
        command.extend(("--manifest", str(manifest_path)))
    env = os.environ.copy()
    # Parity workers import the checkout package directly.  Keep interpreter
    # caches out of that source tree so a later wheel build contains only
    # tracked package files.
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    overrides = dict(environment or {})
    execution_output = overrides.get(
        "MIGRATION_PARITY_EXECUTION_OUTPUT",
        os.environ.get("MIGRATION_PARITY_EXECUTION_OUTPUT"),
    )
    child_attestation_environment: dict[str, str] = {}
    if attestation is not None:
        profile = (
            parity_source_profile(timed_source_identity()[0])
            if side == "source"
            else target_profile_for_backend(TARGET_BACKEND)
        )
        child_attestation_environment = attestation.child_environment(
            side=side,
            profile=profile,
            role="parity",
            cases=cases,
            context=parity_attestation_context(
                side=side, execution_output=execution_output
            ),
        )
    # The collector owns its unique receipt bindings; retain the existing
    # execution and shader overrides beside them.
    overrides.update(child_attestation_environment)
    for key, value in overrides.items():
        if value is None:
            env.pop(key, None)
        else:
            env[key] = value
    target_python = str((ROOT / "pillow-rs-py" / "python").resolve())
    inherited_pythonpath = env.get("PYTHONPATH", "")
    if side == "target":
        env["PYTHONPATH"] = target_python + os.pathsep + inherited_pythonpath
    else:
        # A caller may have exported the target checkout path for an identity
        # or coverage command.  Remove exactly that path from the oracle
        # process so ``import PIL`` resolves to the installed Pillow package.
        retained = [
            item
            for item in inherited_pythonpath.split(os.pathsep)
            if item and str(Path(item).resolve()) != target_python
        ]
        if retained:
            env["PYTHONPATH"] = os.pathsep.join(retained)
        else:
            env.pop("PYTHONPATH", None)
    popen_kwargs: dict[str, Any] = {
        "stdin": subprocess.PIPE,
        "stdout": subprocess.PIPE,
        "stderr": subprocess.PIPE,
        "text": True,
        "env": env,
        "cwd": ROOT,
    }
    popen_kwargs.update(process_group_options())
    try:
        process = subprocess.Popen(command, **popen_kwargs)
    except OSError:
        collect_child_attestation(attestation, child_attestation_environment)
        raise
    try:
        stdout, stderr = process.communicate(input=payload, timeout=timeout_seconds)
    except subprocess.TimeoutExpired as exc:
        try:
            stdout, stderr = reap_timed_out_process(process)
        finally:
            collect_child_attestation(attestation, child_attestation_environment)
        detail = (stderr or stdout or "").strip().replace("\n", " ")[-800:]
        suffix = f": {detail}" if detail else ""
        raise RuntimeError(
            f"{side} adapter timed out after {timeout_seconds}s{suffix}"
        ) from exc
    collect_child_attestation(attestation, child_attestation_environment)
    if process.returncode != 0:
        detail = (stderr or "").strip().replace("\n", " ")[-800:]
        raise RuntimeError(f"{side} adapter exited {process.returncode}: {detail}")
    try:
        result = json.loads(stdout)
    except json.JSONDecodeError as exc:
        raise RuntimeError(f"{side} adapter emitted malformed JSON") from exc
    # The adapter envelope contains the complete serialized public corpus and
    # can exceed a gigabyte.  Release the raw text before retaining the parsed
    # case records so constrained CI runners do not keep both representations.
    del stdout
    required_envelope_keys = {"identity", "results"}
    optional_envelope_keys = {"timings_ns", "telemetry", "execution"}
    if (
        not required_envelope_keys.issubset(result)
        or set(result) - required_envelope_keys - optional_envelope_keys
    ):
        raise RuntimeError(f"{side} adapter emitted invalid handshake envelope")
    results = result["results"]
    by_id = {item["case_id"]: item for item in results}
    if len(by_id) != len(cases) or set(by_id) != {case["case_id"] for case in cases}:
        raise RuntimeError(f"{side} adapter result IDs/count do not match selected cases")
    return result["identity"], by_id


# VERIFY: source=reviewed@2026-12-02; parity=pass@cpu-default-batch-0001-402e8fe4; benchmark=n/a
def run_side_subprocess(
    side: str,
    manifest_path: Path,
    cases: list[dict[str, Any]],
    timeout_seconds: int,
    *,
    attestation: AttestationCollector | None = None,
    environment: dict[str, str | None] | None = None,
) -> tuple[dict[str, str], dict[str, dict[str, Any]]]:
    """Run one side while isolating process-global state per public case.

    Ordinary cases remain batched for throughput.  Cases that exercise
    process-global state run in one fresh adapter process each, preserving the
    stateful sequence within the workflow but preventing a preceding strict
    capability rejection from changing the random stream observed by a later
    case.  Any target-side execution or WGSL receipts are merged back into the
    caller's requested sidecars so the isolation is invisible to lane scope and
    telemetry accounting.
    """

    stateful_cases = [case for case in cases if uses_process_global_state(case)]
    ordinary_cases = [case for case in cases if not uses_process_global_state(case)]
    batches = ([ordinary_cases] if ordinary_cases else []) + [
        [case] for case in stateful_cases
    ]
    if len(batches) <= 1:
        return _run_side_subprocess_batch(
            side,
            manifest_path,
            cases,
            timeout_seconds,
            environment=environment,
            **({"attestation": attestation} if attestation is not None else {}),
        )

    overrides_from_caller = dict(environment or {})
    final_execution = overrides_from_caller.get(
        "MIGRATION_PARITY_EXECUTION_OUTPUT",
        os.environ.get("MIGRATION_PARITY_EXECUTION_OUTPUT"),
    )
    final_shader_coverage = overrides_from_caller.get(
        "MIGRATION_GPU_WGSL_COVERAGE_OUTPUT",
        os.environ.get("MIGRATION_GPU_WGSL_COVERAGE_OUTPUT"),
    )
    execution: dict[str, list[dict[str, Any]]] = {}
    shader_records: list[dict[str, Any]] = []
    shader_reason: str | None = None
    identity: dict[str, str] | None = None
    results: dict[str, dict[str, Any]] = {}

    workspace = (
        tempfile.TemporaryDirectory(prefix=f"migration-parity-{side}-stateful-")
        if final_execution or final_shader_coverage
        else nullcontext(None)
    )
    with workspace as root:
        root_path = Path(root) if root is not None else None
        for batch_index, batch in enumerate(batches):
            overrides: dict[str, str | None] = dict(overrides_from_caller)
            child_execution: Path | None = None
            child_shader: Path | None = None
            if final_execution:
                if root_path is None:
                    raise RuntimeError("sidecar output requires a temporary workspace")
                child_execution = root_path / f"execution-{batch_index}.json"
                overrides["MIGRATION_PARITY_EXECUTION_OUTPUT"] = str(child_execution)
            if final_shader_coverage:
                if root_path is None:
                    raise RuntimeError("shader coverage output requires a temporary workspace")
                child_shader = root_path / f"shader-{batch_index}.json"
                overrides["MIGRATION_GPU_WGSL_COVERAGE_OUTPUT"] = str(child_shader)
            batch_identity, batch_results = _run_side_subprocess_batch(
                side,
                manifest_path,
                batch,
                timeout_seconds,
                environment=overrides,
                **({"attestation": attestation} if attestation is not None else {}),
            )
            if identity is None:
                identity = batch_identity
            elif batch_identity != identity:
                raise RuntimeError(f"{side} adapter identity changed between isolated batches")
            results.update(batch_results)

            if child_execution is not None and child_execution.is_file():
                document = json.loads(child_execution.read_text(encoding="utf-8"))
                if isinstance(document, dict):
                    child_cases = document.get("cases", {})
                    if isinstance(child_cases, dict):
                        for case_id, receipts in child_cases.items():
                            if isinstance(receipts, list):
                                execution[case_id] = receipts
                    child_errors = document.get("errors", {})
                    if isinstance(child_errors, dict):
                        for case_id, case_errors in child_errors.items():
                            if not isinstance(case_errors, list):
                                continue
                            # The child envelope intentionally strips the
                            # internal ``execution_errors`` field before it
                            # is returned as public parity JSON.  Preserve
                            # those errors beside the merged receipts so the
                            # parent classifier can still prove a setup/call
                            # validation boundary after isolated batches are
                            # recombined.
                            prior = results.get(case_id)
                            if isinstance(prior, dict):
                                enriched = dict(prior)
                                enriched["execution_errors"] = case_errors
                                results[case_id] = enriched
            if child_shader is not None and child_shader.is_file():
                document = json.loads(child_shader.read_text(encoding="utf-8"))
                if isinstance(document, dict):
                    child_records = document.get("records", [])
                    if isinstance(child_records, list):
                        shader_records.extend(
                            record for record in child_records if isinstance(record, dict)
                        )
                    if isinstance(document.get("reason"), str):
                        shader_reason = document["reason"]

    if identity is None:
        raise RuntimeError(f"{side} adapter produced no batch identity")
    if set(results) != {case["case_id"] for case in cases}:
        raise RuntimeError(f"{side} isolated adapter result IDs/count do not match selected cases")

    if final_execution:
        write_pipeline_execution_evidence(
            Path(final_execution),
            cases,
            identity,
            execution,
            results=results,
        )
    if final_shader_coverage:
        write_gpu_shader_coverage(
            Path(final_shader_coverage),
            cases,
            shader_records,
            reason=shader_reason,
        )
    # Keep the internal error records available to the sidecar writer above,
    # but never leak them into the canonical parity envelope returned to the
    # orchestrator.  The public workflow schema intentionally contains only
    # case_id/status/observations.
    public_results = {
        case_id: {
            key: value
            for key, value in result.items()
            if key != "execution_errors"
        }
        for case_id, result in results.items()
    }
    return identity, public_results


def comparison_policy(
    operation_index: dict[tuple[str, str], dict[str, Any]],
    step: dict[str, Any],
    case: dict[str, Any] | None = None,
) -> dict[str, Any]:
    if case is not None:
        overrides = case.get("comparisons", {})
        if step["step_id"] in overrides:
            return overrides[step["step_id"]]
    result = operation_definition(operation_index, step["surface"], step["operation"])["source"]["result"]
    observations = result.get("observations", [])
    return observations[0].get("comparison", {"kind": "exact"}) if observations else {"kind": "exact"}


def _diff(path: str, kind: str, source: Any, target: Any, message: str) -> dict[str, Any]:
    return {
        "step_id": path.split(".", 1)[0],
        "path": path,
        "kind": kind,
        "source": source,
        "target": target,
        "message": message,
    }


def _icc_profile_datetime(profile: bytes) -> _dt.datetime | None:
    """Parse the live dateTimeNumber from supported canonical LittleCMS profiles."""

    profile_identity = (profile[12:16], profile[16:20], profile[20:24], len(profile))
    if profile_identity not in {
        (b"abst", b"Lab ", b"Lab ", 572),
        (b"mntr", b"RGB ", b"XYZ ", 588),
    } or (
        int.from_bytes(profile[:4], "big") != len(profile)
        or profile[4:8] != b"lcms"
        or profile[36:40] != b"acsp"
    ):
        return None
    fields = [
        int.from_bytes(profile[offset : offset + 2], "big")
        for offset in range(24, 36, 2)
    ]
    try:
        return _dt.datetime(*fields)
    except ValueError:
        return None


def _image_with_icc_profile_datetime_cleared(
    image: dict[str, Any], profile: bytes
) -> dict[str, Any]:
    """Copy an image record with only the ICC dateTimeNumber cleared."""

    normalized_profile = profile[:24] + bytes(12) + profile[36:]
    info = dict(image["info"])
    icc_profile = dict(info["icc_profile"])
    icc_profile["data"] = base64.b64encode(normalized_profile).decode("ascii")
    info["icc_profile"] = icc_profile
    normalized = dict(image)
    normalized["info"] = info
    return normalized


def _same_image_except_icc_creation_time(
    source: Any, target: Any, *, lab_only: bool = False
) -> bool:
    """Compare an image exactly except for its live ICC creation time."""

    if (
        not isinstance(source, dict)
        or not isinstance(target, dict)
        or source.get("mode") != target.get("mode")
        or (lab_only and source.get("mode") != "LAB")
    ):
        return False

    profiles: list[bytes] = []
    for image in (source, target):
        info = image.get("info")
        profile_record = info.get("icc_profile") if isinstance(info, dict) else None
        if (
            not isinstance(profile_record, dict)
            or profile_record.get("kind") != "bytes"
            or profile_record.get("encoding") != "base64"
            or not isinstance(profile_record.get("data"), str)
        ):
            return False
        try:
            profile = base64.b64decode(profile_record["data"], validate=True)
        except (ValueError, binascii.Error):
            return False
        if _icc_profile_datetime(profile) is None:
            return False
        profiles.append(profile)

    source_time = _icc_profile_datetime(profiles[0])
    target_time = _icc_profile_datetime(profiles[1])
    assert source_time is not None and target_time is not None
    # Pillow and pillow-rs execute in separate adapter processes. The profile
    # timestamp is therefore not a shared expected value; retain a bounded
    # check to reject stale profiles while allowing a midnight crossing.
    if abs(source_time - target_time) > _dt.timedelta(days=1):
        return False

    return _image_with_icc_profile_datetime_cleared(
        source, profiles[0]
    ) == _image_with_icc_profile_datetime_cleared(target, profiles[1])


def compare_value(source: Any, target: Any, policy: dict[str, Any], path: str) -> list[dict[str, Any]]:
    kind = policy.get("kind", "exact")
    if kind == "numeric":
        if isinstance(source, (int, float)) and isinstance(target, (int, float)):
            if math.isnan(source) or math.isnan(target):
                equal = policy.get("nan_policy") == "equal" and math.isnan(source) and math.isnan(target)
            else:
                delta = abs(float(source) - float(target))
                scale = max(abs(float(source)), abs(float(target)))
                equal = delta <= float(policy.get("absolute_tolerance", 0)) or delta <= float(policy.get("relative_tolerance", 0)) * scale
            return [] if equal else [_diff(path, "numeric_mismatch", source, target, "declared numeric tolerance exceeded")]
        return [_diff(path, "value_mismatch", source, target, "numeric observation is not numeric")]
    if kind == "ordered":
        if source == target:
            return []
        return [_diff(path, "value_mismatch", source, target, "ordered value mismatch")]
    if kind == "bytes":
        if source == target:
            return []
        return [_diff(path, "bytes_mismatch", source, target, "exact byte value mismatch")]
    if kind == "image":
        pixel_mode = policy.get("pixel_mode", "exact")
        metadata_mode = policy.get("metadata_mode", "exact")
        if pixel_mode == "nondeterministic":
            if not isinstance(source, dict) or not isinstance(target, dict):
                return [_diff(path, "image_mismatch", source, target, "nondeterministic image comparison requires image records")]
            if metadata_mode != "ignored":
                source_metadata = {key: value for key, value in source.items() if key != "bytes"}
                target_metadata = {key: value for key, value in target.items() if key != "bytes"}
                if source_metadata != target_metadata:
                    return [_diff(path, "image_metadata_mismatch", source, target, "stable image metadata mismatch")]
            source_bytes = source.get("bytes")
            target_bytes = target.get("bytes")
            if not isinstance(source_bytes, str) or not isinstance(target_bytes, str):
                return [_diff(path, "image_mismatch", source, target, "nondeterministic image comparison requires encoded bytes")]
            try:
                source_length = len(base64.b64decode(source_bytes, validate=True))
                target_length = len(base64.b64decode(target_bytes, validate=True))
            except (ValueError, binascii.Error):
                return [_diff(path, "image_mismatch", source_bytes, target_bytes, "nondeterministic image comparison requires valid encoded bytes")]
            if source_length != target_length:
                return [_diff(path, "image_size_mismatch", source_bytes, target_bytes, "stable image byte lengths differ")]
            return []
        if metadata_mode == "dynamic_lab_icc_datetime":
            if _same_image_except_icc_creation_time(source, target, lab_only=True):
                return []
            return [_diff(path, "image_mismatch", source, target, "LAB image pixels or stable metadata differ")]
        if metadata_mode == "dynamic_icc_datetime":
            if _same_image_except_icc_creation_time(source, target):
                return []
            return [_diff(path, "image_mismatch", source, target, "image pixels or stable ICC metadata differ")]
        if metadata_mode == "ignored" and isinstance(source, dict) and isinstance(target, dict):
            left = source.get("bytes")
            right = target.get("bytes")
            if left == right:
                return []
            return [_diff(path, "image_mismatch", source, target, "image pixel bytes mismatch")]
        if source == target:
            return []
        return [_diff(path, "image_mismatch", source, target, "declared image comparison mismatch")]
    if kind == "text":
        transforms = set(policy.get("transforms", []))
        left = str(source)
        right = str(target)
        if "normalize_newlines" in transforms:
            left = left.replace("\r\n", "\n").replace("\r", "\n")
            right = right.replace("\r\n", "\n").replace("\r", "\n")
        return [] if left == right else [_diff(path, "value_mismatch", source, target, "declared text comparison mismatch")]
    if kind == "unordered":
        try:
            left = sorted(source, key=lambda value: json.dumps(value, sort_keys=True))
            right = sorted(target, key=lambda value: json.dumps(value, sort_keys=True))
        except (TypeError, ValueError):
            left, right = source, target
        return [] if left == right else [_diff(path, "value_mismatch", source, target, "unordered value mismatch")]
    return [] if source == target else [_diff(path, "value_mismatch", source, target, "exact value mismatch")]


def compare_error(source: dict[str, Any], target: dict[str, Any], opdef: dict[str, Any], path: str) -> list[dict[str, Any]]:
    error_policy = opdef["source"]["result"].get("error", {})
    fields = error_policy.get("fields", ["class", "kind", "message", "stage", "code"])
    for field in fields:
        if source.get(field) != target.get(field):
            return [_diff(f"{path}.error.{field}", "error_mismatch", source.get(field), target.get(field), "declared public error field mismatch")]
    return []


# VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=n/a
def target_not_implemented_steps(target: dict[str, Any]) -> set[str]:
    """Return observed workflow steps whose target route is not implemented."""

    step_ids: set[str] = set()
    for observation in target.get("observations", []):
        error = observation.get("error")
        if (
            observation.get("status") == "error"
            and isinstance(error, dict)
            and error.get("class") == "NotImplementedError"
            and isinstance(observation.get("step_id"), str)
        ):
            step_ids.add(observation["step_id"])
    for execution_error in target.get("execution_errors", []):
        error = execution_error.get("error")
        if (
            isinstance(error, dict)
            and error.get("class") == "NotImplementedError"
            and isinstance(execution_error.get("step_id"), str)
        ):
            step_ids.add(execution_error["step_id"])
    return step_ids


# VERIFY: source=reviewed@2026-11-13; parity=pending; benchmark=n/a
def first_unimplemented_target_step(
    case: dict[str, Any],
    source: dict[str, Any],
    target: dict[str, Any],
    operation_index: dict[tuple[str, str], dict[str, Any]],
) -> str | None:
    """Find a target gap after an identical source/target observation prefix."""

    unimplemented = target_not_implemented_steps(target)
    source_observations = {
        item["step_id"]: item for item in source.get("observations", [])
    }
    target_observations = {
        item["step_id"]: item for item in target.get("observations", [])
    }
    steps = case.get("steps", [])

    for index, step in enumerate(steps):
        step_id = step["step_id"]
        if step_id not in unimplemented:
            continue
        if source_observations.get(step_id, {}).get("status") != "ok":
            continue

        for previous in steps[:index]:
            previous_id = previous["step_id"]
            left = source_observations.get(previous_id)
            right = target_observations.get(previous_id)
            if left is None and right is None:
                continue
            if left is None or right is None or left.get("status") != right.get("status"):
                break
            if left["status"] == "not_run":
                if left != right:
                    break
                continue
            opdef = operation_definition(
                operation_index, previous["surface"], previous["operation"]
            )
            if left["status"] == "error":
                if compare_error(left["error"], right["error"], opdef, previous_id):
                    break
            elif compare_value(
                left.get("value"),
                right.get("value"),
                comparison_policy(operation_index, previous, case),
                f"{previous_id}.value",
            ):
                break
        else:
            return step_id

    return None


# VERIFY: source=reviewed@2026-11-13; parity=pass@migration-parity-dee7a1fa052b47138d0e3c735ad78c01; benchmark=n/a
def compare_packed_pixel_output(
    expected: dict[str, Any],
    actual: Any,
    operation: str,
    path: str,
) -> list[dict[str, Any]]:
    """Compare compact target-only pixel bytes with public GetData values."""

    try:
        packed = base64.b64decode(expected["data"], validate=True)
    except (KeyError, TypeError, ValueError, binascii.Error):
        return [_diff(path, "packed_pixels_invalid", expected, actual, "expected packed pixel bytes are invalid")]

    mode = expected.get("mode")
    size = expected.get("size")
    bands = expected.get("bands")
    if (
        not isinstance(mode, str)
        or not isinstance(size, list)
        or len(size) != 2
        or not all(isinstance(dimension, int) and dimension >= 0 for dimension in size)
        or not isinstance(bands, int)
        or bands <= 0
        or len(packed) != size[0] * size[1] * bands
    ):
        return [_diff(path, "packed_pixels_invalid", expected, actual, "expected pixel shape and byte length are inconsistent")]

    if operation == "getdata":
        if not isinstance(actual, dict) or actual.get("kind") != "mask":
            return [_diff(path, "packed_pixels_shape_mismatch", "mask", actual, "GetData did not return a mask record")]
        metadata_diffs = []
        for field, expected_value in (("mode", mode), ("size", size)):
            if actual.get(field) != expected_value:
                metadata_diffs.append(
                    _diff(
                        f"{path}.{field}",
                        "packed_pixels_metadata_mismatch",
                        expected_value,
                        actual.get(field),
                        "GetData metadata differs from the expected mode and size",
                    )
                )
        if metadata_diffs:
            return metadata_diffs
        if actual.get("bytes"):
            try:
                observed = base64.b64decode(actual["bytes"], validate=True)
            except (TypeError, ValueError, binascii.Error):
                observed = None
        else:
            observed = _packed_u8_values(actual.get("pixels"), bands)
    elif operation == "get_flattened_data":
        observed = _packed_u8_values(actual, bands)
    else:
        return [_diff(path, "packed_pixels_operation_mismatch", "getdata or get_flattened_data", operation, "packed pixel output is only valid for GetData")]

    if observed is None:
        return [_diff(path, "packed_pixels_shape_mismatch", len(packed), None, "public pixel values do not have the declared byte shape")]
    if observed == packed:
        return []
    first_mismatch = next(
        (
            index
            for index, (left, right) in enumerate(zip(packed, observed))
            if left != right
        ),
        min(len(packed), len(observed)),
    )
    expected_summary = {
        "length": len(packed),
        "sha256": hashlib.sha256(packed).hexdigest(),
        "first_mismatch": first_mismatch,
        "value": packed[first_mismatch] if first_mismatch < len(packed) else None,
    }
    actual_summary = {
        "length": len(observed),
        "sha256": hashlib.sha256(observed).hexdigest(),
        "first_mismatch": first_mismatch,
        "value": observed[first_mismatch] if first_mismatch < len(observed) else None,
    }
    return [_diff(path, "packed_pixels_mismatch", expected_summary, actual_summary, "GetData pixel bytes differ from the recorded typed projection")]


# VERIFY: source=reviewed@2026-11-13; parity=pass@migration-parity-dee7a1fa052b47138d0e3c735ad78c01; benchmark=n/a
def _packed_u8_values(values: Any, bands: int) -> bytes | None:
    """Pack public byte-valued pixels after validating each logical band."""

    if isinstance(values, (bytes, bytearray)):
        return bytes(values)
    if not isinstance(values, (list, tuple)):
        return None
    packed = bytearray()
    for pixel in values:
        components = pixel if isinstance(pixel, (list, tuple)) else (pixel,)
        if len(components) != bands:
            return None
        for component in components:
            if not isinstance(component, int) or not 0 <= component <= 255:
                return None
            packed.append(component)
    return bytes(packed)


# VERIFY: source=reviewed@2026-11-13; parity=pass@migration-parity-dee7a1fa052b47138d0e3c735ad78c01; benchmark=n/a
def compare_case(
    case: dict[str, Any],
    source: dict[str, Any],
    target: dict[str, Any],
    operation_index: dict[tuple[str, str], dict[str, Any]],
) -> tuple[str, list[dict[str, Any]]]:
    if case.get("verification") == "fault-contract":
        contract_id = case["fault"]["contract"]
        contract = FAULT_CONTRACTS[contract_id]
        observations = {
            item["step_id"]: item for item in target.get("observations", [])
        }
        diffs: list[dict[str, Any]] = []
        for step_id in contract["required_steps"]:
            observation = observations.get(step_id)
            expected_status = "error" if step_id == contract["step_id"] else "ok"
            actual_status = None if observation is None else observation["status"]
            if actual_status != expected_status:
                diffs.append(
                    _diff(
                        f"{step_id}.status",
                        "fault_contract_step_mismatch",
                        expected_status,
                        actual_status,
                        "target-only fault workflow did not reach the declared public step",
                    )
                )
        actual_contract = target.get("fault_contract_observation")
        if not isinstance(actual_contract, dict):
            diffs.append(
                _diff(
                    "fault_contract_observation",
                    "fault_contract_missing",
                    contract_id,
                    None,
                    "runner did not observe the public fault contract",
                )
            )
        elif (
            actual_contract.get("contract_id") != contract_id
            or actual_contract.get("step_id") != contract["step_id"]
        ):
            diffs.append(
                _diff(
                    "fault_contract_observation.identity",
                    "fault_contract_identity_mismatch",
                    {"contract_id": contract_id, "step_id": contract["step_id"]},
                    {
                        "contract_id": actual_contract.get("contract_id"),
                        "step_id": actual_contract.get("step_id"),
                    },
                    "runner observed a different fault contract",
                )
            )
        else:
            observed_fields = actual_contract.get("observed", {})
            for field in contract["observed_fields"]:
                expected = contract["expected"][field]
                actual = observed_fields.get(field)
                if actual != expected:
                    diffs.append(
                        _diff(
                            f"{contract['step_id']}.fault.{field}",
                            "fault_contract_field_mismatch",
                            expected,
                            actual,
                            "stable public fault metadata differs",
                        )
                    )
        return ("pass" if not diffs else "fail"), diffs
    if case.get("verification") == "expected-output":
        if target_not_implemented_steps(target):
            # The output cannot be compared until this target route exists.
            # Keep the recorded observation in the result, but classify the
            # case as pending instead of a parity mismatch.
            return "not_run", []
        target_observations = {
            item["step_id"]: item for item in target.get("observations", [])
        }
        expected_observations = {
            item["step_id"]: item["value"]
            for item in case["target_expectation"]["observations"]
        }
        expects_error = any(
            expected.get("kind") == "expected_error"
            for expected in expected_observations.values()
            if isinstance(expected, dict)
        )
        expected_status = "not_run" if expects_error else "completed"
        diffs = []
        if target.get("status") != expected_status:
            diffs.append(
                _diff(
                    "status",
                    "expected_output_status_mismatch",
                    expected_status,
                    target.get("status"),
                    "target-only workflow status differs from its recorded contract",
                )
            )
        if set(target_observations) != set(expected_observations):
            diffs.append(
                _diff(
                    "observations",
                    "expected_output_observation_set_mismatch",
                    sorted(expected_observations),
                    sorted(target_observations),
                    "target observations differ from the recorded output contract",
                )
            )
        steps = {step["step_id"]: step for step in case["steps"]}
        for step_id, expected in expected_observations.items():
            actual = target_observations.get(step_id)
            expects_step_error = (
                isinstance(expected, dict)
                and expected.get("kind") == "expected_error"
            )
            expected_step_status = "error" if expects_step_error else "ok"
            if actual is None or actual.get("status") != expected_step_status:
                diffs.append(
                    _diff(
                        f"{step_id}.status",
                        "expected_output_step_mismatch",
                        expected_step_status,
                        None if actual is None else actual.get("status"),
                        "target-only step differs from its recorded contract",
                    )
                )
                continue
            if expects_step_error:
                expected_error = expected.get("error")
                actual_error = actual.get("error")
                if actual_error != expected_error:
                    diffs.append(
                        _diff(
                            f"{step_id}.error",
                            "expected_output_error_mismatch",
                            expected_error,
                            actual_error,
                            "target-only error differs from the recorded contract",
                        )
                    )
                continue
            step = steps[step_id]
            if isinstance(expected, dict) and expected.get("kind") == "packed_pixels":
                diffs.extend(
                    compare_packed_pixel_output(
                        expected,
                        actual.get("value"),
                        step["operation"],
                        f"{step_id}.value",
                    )
                )
            else:
                diffs.extend(
                    compare_value(
                        expected,
                        actual.get("value"),
                        comparison_policy(operation_index, step, case),
                        f"{step_id}.value",
                    )
                )
        return ("pass" if not diffs else "fail"), diffs
    if first_unimplemented_target_step(case, source, target, operation_index):
        # Source success plus an identical observed prefix proves that the
        # first divergence is a missing target implementation. Keep it visible
        # as pending; later implementation will make it an ordinary comparison.
        return "not_run", []
    if source["status"] != target["status"]:
        return "fail", [_diff("status", "status_mismatch", source["status"], target["status"], "workflow status mismatch")]
    source_obs = {item["step_id"]: item for item in source["observations"]}
    target_obs = {item["step_id"]: item for item in target["observations"]}
    if set(source_obs) != set(target_obs):
        return "fail", [_diff("observations", "observation_set_mismatch", sorted(source_obs), sorted(target_obs), "observation IDs differ")]
    diffs: list[dict[str, Any]] = []
    for step in case.get("steps", []):
        step_id = step["step_id"]
        if step_id not in source_obs:
            continue
        left = source_obs[step_id]
        right = target_obs[step_id]
        if left["status"] == "not_run" or right["status"] == "not_run":
            if left != right:
                diffs.append(_diff(f"{step_id}.status", "not_run_mismatch", left, right, "workflow observation was not run"))
            continue
        if left["status"] != right["status"]:
            diffs.append(_diff(f"{step_id}.status", "status_mismatch", left["status"], right["status"], "public observation status mismatch"))
            continue
        opdef = operation_definition(operation_index, step["surface"], step["operation"])
        if left["status"] == "error":
            diffs.extend(compare_error(left["error"], right["error"], opdef, step_id))
        else:
            diffs.extend(
                compare_value(
                    left.get("value"),
                    right.get("value"),
                    comparison_policy(operation_index, step, case),
                    f"{step_id}.value",
                )
            )
    return ("pass" if not diffs else "fail"), diffs


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def identity_asset_records(
    cases: Iterable[dict[str, Any]], case_inputs: dict[str, str]
) -> list[dict[str, Any]]:
    """Return lightweight input asset provenance without copying asset data."""

    assets: list[dict[str, Any]] = []
    for case in cases:
        input_path = case_inputs[case["case_id"]]
        for asset in case.get("assets", []):
            kind = asset["kind"]
            if kind in {"ref", "ref_bytes"}:
                locator = asset["path"]
                digest = asset.get("sha256")
            elif kind == "inline":
                locator = None
                digest = asset.get("sha256")
            elif kind == "builtin":
                locator = asset.get("name")
                builtin = asset.get("name")
                digest = (
                    builtin_asset_sha256(builtin)
                    if isinstance(builtin, str)
                    else None
                )
            else:
                locator = asset.get("path")
                digest = None
            assets.append(
                {
                    "input_path": input_path,
                    "item_id": case["case_id"],
                    "asset_id": asset["id"],
                    "kind": kind,
                    "locator": locator,
                    "sha256": digest,
                }
            )
    return assets


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def build_identity(
    manifest: dict[str, Any],
    input_paths: list[str],
    command: dict[str, Any],
    cases: list[dict[str, Any]],
    case_inputs: dict[str, str],
    *,
    target_dirty: bool,
    input_document_digests: dict[str, str] | None = None,
) -> dict[str, Any]:
    from scripts.migration_parity.pillow_fixture_adapter import (
        MANIFEST_SOURCE_REF,
        manifest_document_digest,
    )

    return {
        "run_id": f"migration-parity-{uuid.uuid4().hex}",
        "started_at": now_rfc3339(),
        "finished_at": now_rfc3339(),
        "manifest": {
            "source": MANIFEST_SOURCE_REF,
            "schema": manifest["schema"],
            "sha256": manifest_document_digest(manifest).hex(),
        },
        "inputs": [
            {
                "path": path,
                "schema": "migration-parity/parity-input@3",
                "sha256": (input_document_digests or {}).get(path)
                or sha256_file(ROOT / "pillow-rs" / "tests" / "fixtures" / path),
            }
            for path in input_paths
        ],
        "assets": identity_asset_records(cases, case_inputs),
        "oracles": [{"oracle_id": ORACLE_ID, "name": ORACLE_NAME, "version": ORACLE_VERSION, "runtime": "CPython 3.12"}],
        "targets": [{"target_profile": target_profile_for_backend(TARGET_BACKEND), "target_id": TARGET_ID, "revision": git_revision(), "dirty": target_dirty, "runtime": platform.python_version(), "backend": TARGET_BACKEND, "architecture": TARGET_ARCHITECTURE if TARGET_BACKEND == "cpu" else None, "features": TARGET_FEATURES.copy()}],
        "command": command,
    }


def git_output(arguments: list[str]) -> str | None:
    """Run a bounded Git identity query in its own process group."""

    try:
        process = subprocess.Popen(
            ["git", *arguments],
            cwd=ROOT,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            **process_group_options(),
        )
    except OSError:
        return None
    try:
        stdout, _stderr = process.communicate(timeout=GIT_COMMAND_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired:
        reap_timed_out_process(process)
        return None
    return stdout.strip() if process.returncode == 0 else None


def git_revision() -> str:
    return git_output(["rev-parse", "HEAD"]) or "unknown"


def git_dirty() -> bool:
    status = git_output(["status", "--porcelain"])
    return True if status is None else bool(status)


def verification_kind(case: dict[str, Any]) -> str:
    return {
        "parity": "parity",
        "fault-contract": "fault_contract",
        "expected-output": "expected_output",
    }[case.get("verification", "parity")]


def not_applicable_source_result(case: dict[str, Any]) -> dict[str, Any]:
    reason = (
        "Recorded target output contract; no live Pillow comparison is used for this case."
        if case.get("verification") == "expected-output"
        else "The fault contract is target-only; Pillow has no GPU batch API."
    )
    return {
        "case_id": case["case_id"],
        "status": "not_applicable",
        "observations": [],
        "reason": reason,
    }


def parity_summary(
    cases: list[dict[str, Any]],
    outcomes: dict[str, str],
    infrastructure_error_count: int,
) -> dict[str, Any]:
    per_kind: dict[str, dict[str, int]] = {}
    for kind in ("parity", "expected_output", "fault_contract"):
        members = [case for case in cases if verification_kind(case) == kind]
        member_outcomes = [outcomes[case["case_id"]] for case in members if case["case_id"] in outcomes]
        per_kind[kind] = {
            "selected": len(members),
            "executed": len(member_outcomes),
            "passed": member_outcomes.count("pass"),
            "failed": member_outcomes.count("fail"),
            "not_run": member_outcomes.count("not_run")
            + len(members)
            - len(member_outcomes),
        }
    totals = {
        field: sum(item[field] for item in per_kind.values())
        for field in ("selected", "executed", "passed", "failed", "not_run")
    }
    return {
        **totals,
        "infrastructure_errors": infrastructure_error_count,
        "parity_cases": per_kind["parity"],
        "expected_output_cases": per_kind["expected_output"],
        "fault_contracts": per_kind["fault_contract"],
    }


# VERIFY: source=pending; parity=pending; benchmark=pending
def compact_parity_summary(
    counts: Mapping[str, Mapping[str, int]],
    infrastructure_error_count: int,
    *,
    infer_unexecuted: bool = True,
) -> dict[str, Any]:
    """Summarize streamed outcomes without retaining one row per case."""

    per_kind: dict[str, dict[str, int]] = {}
    for kind in ("parity", "expected_output", "fault_contract"):
        values = counts[kind]
        selected = values["selected"]
        executed = values["executed"]
        passed = values["passed"]
        failed = values["failed"]
        per_kind[kind] = {
            "selected": selected,
            "executed": executed,
            "passed": passed,
            "failed": failed,
            "not_run": values["not_run"]
            + (selected - executed if infer_unexecuted else 0),
        }
    totals = {
        field: sum(item[field] for item in per_kind.values())
        for field in ("selected", "executed", "passed", "failed", "not_run")
    }
    return {
        **totals,
        "infrastructure_errors": infrastructure_error_count,
        "parity_cases": per_kind["parity"],
        "expected_output_cases": per_kind["expected_output"],
        "fault_contracts": per_kind["fault_contract"],
    }


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _accumulate_compact_summary(
    counts: dict[str, dict[str, int]], summary: Mapping[str, Any]
) -> None:
    """Combine transient summaries from the 10,000-case durable run windows."""

    for kind, key in (
        ("parity", "parity_cases"),
        ("expected_output", "expected_output_cases"),
        ("fault_contract", "fault_contracts"),
    ):
        for field in ("selected", "executed", "passed", "failed", "not_run"):
            counts[kind][field] += int(summary[key][field])


# VERIFY: source=reviewed@2026-11-13; parity=n/a; benchmark=n/a
def comparison_record(
    case: dict[str, Any],
    source: dict[str, Any],
    target: dict[str, Any],
    outcome: str,
    diffs: list[dict[str, Any]],
) -> dict[str, Any]:
    record = {
        "case_id": case["case_id"],
        "target_profile": target_profile_for_backend(TARGET_BACKEND),
        "requirements": case.get("covers", []),
        "verification": verification_kind(case),
        "source": source,
        "target": target,
        "outcome": outcome,
        "diffs": diffs,
    }
    if case.get("verification") == "fault-contract":
        record["fault_contract_id"] = case["fault"]["contract"]
    elif case.get("verification") == "expected-output":
        record["target_expectation"] = case["target_expectation"]
    return record


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def failure_record(
    case_id: str, error_kind: str, error_message: str
) -> tuple[str, str, str]:
    """Keep transient failure detail needed to diagnose or rerun a case."""

    return case_id, error_kind or "parity_failure", error_message or "no error detail"


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def comparison_failure_record(
    case_id: str, diffs: Sequence[Mapping[str, Any]]
) -> tuple[str, str, str]:
    """Reduce comparison differences to transient, case-selectable detail."""

    details = sorted(
        {
            (
                str(item.get("kind", "comparison_mismatch")),
                str(item.get("message", "public outputs differ")),
            )
            for item in diffs
        }
    )
    if not details:
        return failure_record(
            case_id, "comparison_mismatch", "public outputs differ"
        )
    error_kind = details[0][0] if len(details) == 1 else "multiple_comparison_mismatches"
    error_message = "\n".join(f"{kind}: {message}" for kind, message in details)
    return failure_record(case_id, error_kind, error_message)


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def case_ids_from_stdin() -> list[str]:
    """Read explicit case IDs from a transient stdin stream."""

    value = json.load(sys.stdin)
    if not isinstance(value, list):
        raise ValueError("stdin must contain a case-ID array")
    case_ids = value
    if not case_ids or any(not isinstance(case_id, str) or not case_id for case_id in case_ids):
        raise ValueError("stdin case-ID selection must contain non-empty strings")
    if len(case_ids) != len(set(case_ids)):
        raise ValueError("stdin case-ID selection contains duplicate IDs")
    return case_ids


_PARITY_FILE_OUTPUT_ENV_VARS = (
    # Reject names used by the former file-backed result contract as well as
    # the current receipt paths, so old commands fail visibly instead of
    # appearing to save a report that the PostgreSQL runner no longer writes.
    "MIGRATION_PARITY_OUTPUT",
    "MIGRATION_PARITY_OUTPUTS",
    "MIGRATION_PARITY_CASE_OUTPUT",
    "MIGRATION_GPU_FAULT_PARITY_OUTPUT",
    "MIGRATION_PARITY_EXECUTION_OUTPUT",
    "MIGRATION_EXECUTION_ATTESTATION_OUTPUT",
    "MIGRATION_PRODUCER_ATTESTATION_OUTPUT",
)


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def reject_parity_file_outputs() -> None:
    """Reject parity sidecars without blocking separate coverage artifacts."""

    if BENCHMARK_ADAPTER:
        return
    configured = [
        name for name in _PARITY_FILE_OUTPUT_ENV_VARS if os.environ.get(name)
    ]
    if configured:
        raise ValueError(
            "filesystem parity outputs are disabled: " + ", ".join(configured)
        )


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def run_orchestrator(args: argparse.Namespace) -> int:
    reject_parity_file_outputs()
    input_store = os.environ.get("MIGRATION_PARITY_INPUT_STORE", "postgres")
    input_store = input_store.strip().lower()
    if input_store not in {"postgres", "postgresql"}:
        raise ValueError(
            "filesystem-backed parity inputs/results are disabled; use PostgreSQL"
        )
    manifest_path = args.manifest
    manifest = load_manifest(input_store=input_store)
    selected_ids = selected_case_ids(args)
    operation_index = build_operation_index(manifest)
    target_timeout = effective_adapter_timeout(args.timeout)
    return run_orchestrator_postgres_streamed(
        args,
        manifest_path,
        manifest,
        selected_ids or None,
        operation_index,
        target_timeout,
    )


# VERIFY: source=reviewed@2026-12-16; parity=pass@04eea6ab325749cf8011612b09845b6f; benchmark=n/a
def iter_postgres_case_batches(
    store: Any,
    project_id: str,
    specification_digest: bytes,
    case_ids: list[str] | None,
    *,
    maximum_cases: int,
    after_case_id: str | None,
    snapshot_validation: tuple[str, bytes, str, str] | None,
    manifest_paths: set[str],
    operation_index: dict[tuple[str, str], dict[str, Any]],
    profile: str,
    surface: str | None,
    limit: int | None,
) -> Iterable[tuple[list[dict[str, Any]], bool]]:
    """Hydrate bounded pages and preserve PostgreSQL's continuation signal."""

    from scripts.build_migration_parity_inputs import (
        _match_expected_output_observations,
    )
    from scripts.migration_parity.pillow_fixture_adapter import record_to_runner_case

    selected = set(case_ids or ())
    input_digests: dict[str, str] = {}
    remaining = limit
    for records, _estimated_bytes, has_more in store.iter_case_pages(
        project_id,
        specification_digest,
        maximum_cases=maximum_cases,
        after_case_id=after_case_id,
        profile_id=profile,
        surface_id=surface,
        case_ids=case_ids,
        case_limit=limit,
        snapshot_validation=snapshot_validation,
    ):
        cases: list[dict[str, Any]] = []
        batch_case_inputs: dict[str, str] = {}
        batch_case_digests: dict[str, tuple[str, str]] = {}
        for record in records:
            if record.source_document not in manifest_paths:
                raise ValueError(
                    f"PostgreSQL case {record.case_id!r} references a document "
                    "outside the manifest"
                )
            case = record_to_runner_case(record)
            _match_expected_output_observations(case)
            batch_case_digests[record.case_id] = (
                record.source_document,
                record.source_document_digest.hex(),
            )
            if surface is None or case["surface"] == surface:
                cases.append(case)
                batch_case_inputs[case["case_id"]] = record.source_document
        cases, batch_case_inputs = select_cases_for_profile(
            cases,
            batch_case_inputs,
            operation_index,
            profile=profile,
            explicitly_selected=selected,
        )
        _promote_source_parity_output_cases(cases)
        if remaining is not None:
            cases = cases[:remaining]
            remaining -= len(cases)
        batch_case_inputs = {
            case["case_id"]: batch_case_inputs[case["case_id"]]
            for case in cases
        }
        for case in cases:
            document_path, document_digest = batch_case_digests[case["case_id"]]
            prior_digest = input_digests.setdefault(document_path, document_digest)
            if prior_digest != document_digest:
                raise ValueError(
                    f"PostgreSQL snapshot mixes source digests for "
                    f"{document_path!r}"
                )
        del records
        if cases:
            yield cases, has_more
        if remaining == 0:
            break
        del cases

# VERIFY: source=reviewed@2026-12-16; parity=pass@04eea6ab325749cf8011612b09845b6f; benchmark=n/a
def run_orchestrator_postgres_streamed(
    args: argparse.Namespace,
    manifest_path: Path,
    manifest: dict[str, Any],
    selected_ids: list[str] | None,
    operation_index: dict[tuple[str, str], dict[str, Any]],
    target_timeout: int,
) -> int:
    """Run bounded PostgreSQL windows; persist only completed counts and errors."""

    if selected_ids is not None and not selected_ids:
        raise ValueError("explicit PostgreSQL case selection must not be empty")
    if args.limit is not None and args.limit <= 0:
        raise ValueError("PostgreSQL parity case limit must be positive")

    # The stored input trees are acyclic. Reference counting releases each
    # bounded batch; automatic cyclic collection otherwise scans the complete
    # live batch repeatedly during deserialization.
    gc_was_enabled = gc.isenabled()
    gc.disable()
    from scripts.parity_store import MAX_CASE_BATCH_SIZE, MAX_CASES_PER_WINDOW

    try:
        store, specification_digest, snapshot_validation = open_postgres_snapshot(manifest)
    except BaseException:
        if gc_was_enabled:
            gc.enable()
        raise
    try:
        from scripts.migration_parity.pillow_fixture_adapter import PROJECT_ID
        from scripts.parity_store import CompactFailure

        profile = target_profile_for_backend(TARGET_BACKEND)
        ordered_ids = None if selected_ids is None else sorted(selected_ids)
        if ordered_ids is not None and args.limit is not None:
            ordered_ids = ordered_ids[: args.limit]
        manifest_paths = set(manifest["input_index"]["parity"])
        total_counts = {
            kind: {"selected": 0, "executed": 0, "passed": 0, "failed": 0, "not_run": 0}
            for kind in ("parity", "expected_output", "fault_contract")
        }
        total_infrastructure_errors = 0
        persisted_run_ids: list[str] = []
        maximum_run_cases = MAX_CASES_PER_WINDOW
        snapshot_validation_pending = True

        retry_run_id = args.retry_failed_run
        prior_run = None
        if retry_run_id:
            if selected_ids is not None:
                raise ValueError(
                    "--retry-failed-run cannot be combined with case-ID selection"
                )
            prior_run = store.get_compact_run(retry_run_id)
            if (
                prior_run is None
                or prior_run.project_id != PROJECT_ID
                or prior_run.target_profile != profile
                or prior_run.execution_selector is None
                or prior_run.selection_sha256 is None
            ):
                raise ValueError(
                    "retry run is missing, belongs to a different project/profile, "
                    "or lacks its execution/window identity"
                )
            if prior_run.specification_digest != specification_digest:
                retry_digest = prior_run.specification_digest
                store.close()
                store, specification_digest, snapshot_validation = (
                    open_postgres_snapshot(
                        manifest,
                        specification_digest_override=retry_digest,
                    )
                )
                prior_run = store.get_compact_run(retry_run_id)
            if (
                prior_run is None
                or prior_run.specification_digest != specification_digest
            ):
                raise ValueError(
                    "retry run does not match its immutable PostgreSQL input snapshot"
                )

        # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
        def run_window(
            window_ids: list[str] | None,
            after_case_id: str | None,
            window_limit: int,
        ) -> tuple[dict[str, Any], str, bool]:
            nonlocal snapshot_validation_pending
            batches = iter_postgres_case_batches(
                store,
                PROJECT_ID,
                specification_digest,
                window_ids,
                maximum_cases=MAX_CASE_BATCH_SIZE,
                after_case_id=after_case_id,
                snapshot_validation=(
                    snapshot_validation if snapshot_validation_pending else None
                ),
                manifest_paths=manifest_paths,
                operation_index=operation_index,
                profile=profile,
                surface=args.surface,
                limit=window_limit,
            )
            (
                summary,
                last_case_id,
                has_more,
                target_identity,
            ) = run_orchestrator_batched(
                args,
                manifest_path,
                operation_index,
                target_timeout,
                case_batches=batches,
            )
            snapshot_validation_pending = False
            if summary["infrastructure_errors"]:
                if os.environ.get("MIGRATION_PARITY_DIAGNOSTICS") == "1":
                    for failure in summary.get("infrastructure_failures", []):
                        print(
                            f"Parity infrastructure failure case={failure.get('id', '?')} "
                            f"kind={failure.get('kind', '?')}",
                            file=sys.stderr,
                        )
                summary.pop("infrastructure_failures", None)
                summary.pop("failure_records", None)
                summary.pop("selected_case_ids", None)
                summary.pop("not_run_case_ids", None)
                return summary, last_case_id, has_more
            if target_identity is None:
                raise RuntimeError("target adapter returned no execution identity")
            execution_selector = target_execution_selector(
                TARGET_BACKEND, target_identity
            )
            if retry_run_id and prior_run.execution_selector != execution_selector:
                raise ValueError(
                    "retry target execution selector differs from the recorded run"
                )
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
                [
                    case_id
                    for case_id, _kind, _message in summary["failure_records"]
                ],
                not_run_case_ids,
                infrastructure_errors=summary["infrastructure_errors"],
            )
            if summary["not_run"] == 0:
                selection_sha256 = case_selection_identity(selected_case_ids)
                persisted_run_ids.append(
                    store.record_completed_run(
                        PROJECT_ID,
                        specification_digest,
                        profile,
                        execution_selector,
                        selection_sha256,
                        summary["selected"],
                        summary["passed"],
                        [
                            CompactFailure(case_id, kind, message)
                            for case_id, kind, message in summary["failure_records"]
                        ],
                    )
                )
            summary.pop("failure_records", None)
            summary.pop("infrastructure_failures", None)
            return summary, last_case_id, has_more

        if retry_run_id:
            from scripts.parity_store.campaign import iter_failed_case_windows

            retry_windows = iter_failed_case_windows(
                store.iter_compact_failure_pages(retry_run_id),
                maximum_cases=maximum_run_cases,
                case_limit=args.limit,
            )
            retried_any = False
            for window_ids in retry_windows:
                retried_any = True
                window_summary, _last_case_id, _has_more = run_window(
                    list(window_ids), None, len(window_ids)
                )
                _accumulate_compact_summary(total_counts, window_summary)
                total_infrastructure_errors += window_summary["infrastructure_errors"]
            if not retried_any:
                raise ValueError("retry run has no failed cases")
        elif ordered_ids is not None:
            for start in range(0, len(ordered_ids), maximum_run_cases):
                window_ids = ordered_ids[start : start + maximum_run_cases]
                window_summary, _last_case_id, _has_more = run_window(
                    window_ids, None, len(window_ids)
                )
                _accumulate_compact_summary(total_counts, window_summary)
                total_infrastructure_errors += window_summary["infrastructure_errors"]
        else:
            after_case_id = None
            remaining = args.limit
            while remaining is None or remaining > 0:
                window_limit = (
                    maximum_run_cases
                    if remaining is None
                    else min(maximum_run_cases, remaining)
                )
                window_summary, after_case_id, has_more = run_window(
                    None, after_case_id, window_limit
                )
                _accumulate_compact_summary(total_counts, window_summary)
                total_infrastructure_errors += window_summary["infrastructure_errors"]
                if remaining is not None:
                    remaining -= window_summary["selected"]
                if remaining == 0 or not has_more:
                    break

        summary = compact_parity_summary(
            total_counts,
            total_infrastructure_errors,
            infer_unexecuted=False,
        )
        summary["run_ids"] = persisted_run_ids
        print(json.dumps(summary, sort_keys=True))
        if summary["infrastructure_errors"]:
            return 2
        return (
            0
            if summary["failed"] == 0 and summary["not_run"] == 0
            else 1
        )
    finally:
        store.close()
        if gc_was_enabled:
            gc.enable()


# VERIFY: source=reviewed@2026-12-16; parity=pass@04eea6ab325749cf8011612b09845b6f; benchmark=n/a
def run_orchestrator_batched(
    args: argparse.Namespace,
    manifest_path: Path,
    operation_index: dict[tuple[str, str], dict[str, Any]],
    target_timeout: int,
    *,
    case_batches: Iterable[tuple[list[dict[str, Any]], bool]],
) -> tuple[dict[str, Any], str, bool, dict[str, Any] | None]:
    """Compare one bounded window and return transient outcomes to its caller."""

    from scripts.parity_store import MAX_CASE_BATCH_SIZE

    pages = iter(case_batches)
    first_page = next(pages, None)
    if first_page is None:
        raise ValueError("no active parity cases selected")
    failure_records: list[tuple[str, str, str]] = []
    not_run_case_ids: list[str] = []
    source_handshake: dict[str, Any] | None = None
    target_handshake: dict[str, Any] | None = None
    target_handshake_initialized = False
    source_handshake_initialized = False
    compact_counts = {
        kind: {"selected": 0, "executed": 0, "passed": 0, "failed": 0, "not_run": 0}
        for kind in ("parity", "expected_output", "fault_contract")
    }
    infrastructure_errors: list[dict[str, Any]] = []
    last_case_id = ""
    last_has_more = False
    selected_case_ids: list[str] = []
    for batch, has_more in chain((first_page,), pages):
        if not 0 < len(batch) <= MAX_CASE_BATCH_SIZE:
            raise ValueError(
                "PostgreSQL parity pages must contain 1 to "
                f"{MAX_CASE_BATCH_SIZE} cases"
            )
        last_case_id = batch[-1]["case_id"]
        last_has_more = has_more
        selected_case_ids.extend(case["case_id"] for case in batch)
        for case in batch:
            if case.get("_parity_asset_contents") is None:
                raise ValueError(
                    "PostgreSQL parity cases must use in-memory asset inputs"
                )
            compact_counts[verification_kind(case)]["selected"] += 1

        batch_failures: list[tuple[str, str, str]] = []
        source_cases = [
            case for case in batch if verification_kind(case) == "parity"
        ]
        source_needed = bool(source_cases)
        try:
            if os.environ.get("MIGRATION_PARITY_SERIAL") == "1":
                if source_needed:
                    batch_source_handshake, source_results = run_side_subprocess(
                        "source", manifest_path, source_cases, args.timeout
                    )
                else:
                    batch_source_handshake = None
                    source_results = {
                        case["case_id"]: not_applicable_source_result(case)
                        for case in batch
                    }
                batch_target_handshake, target_results = run_side_subprocess(
                    "target", manifest_path, batch, target_timeout
                )
            else:
                with ThreadPoolExecutor(
                    max_workers=2, thread_name_prefix="parity-side"
                ) as executor:
                    source_future = (
                        executor.submit(
                            run_side_subprocess,
                            "source",
                            manifest_path,
                            source_cases,
                            args.timeout,
                        )
                        if source_needed
                        else None
                    )
                    target_future = executor.submit(
                        run_side_subprocess,
                        "target",
                        manifest_path,
                        batch,
                        target_timeout,
                    )
                    if source_future is not None:
                        batch_source_handshake, source_results = source_future.result()
                    else:
                        batch_source_handshake = None
                        source_results = {
                            case["case_id"]: not_applicable_source_result(case)
                            for case in batch
                        }
                    batch_target_handshake, target_results = target_future.result()
        except RuntimeError as exc:
            infrastructure_errors.append(
                {
                    "scope": "runner",
                    "id": batch[0]["case_id"],
                    "kind": "adapter_failure",
                    "message": str(exc),
                }
            )
            not_run_case_ids.extend(case["case_id"] for case in batch)
            continue

        if batch_target_handshake is None:
            raise RuntimeError("target adapter returned no identity handshake")
        if not target_handshake_initialized:
            target_handshake = batch_target_handshake
            target_handshake_initialized = True
        else:
            stable_target = dict(target_handshake)
            stable_batch_target = dict(batch_target_handshake)
            stable_target_state = dict(stable_target.get("backend_state", {}))
            stable_batch_state = dict(
                stable_batch_target.get("backend_state", {})
            )
            prior_adapter = stable_target_state.pop("selected_gpu_adapter", None)
            current_adapter = stable_batch_state.pop("selected_gpu_adapter", None)
            stable_target["backend_state"] = stable_target_state
            stable_batch_target["backend_state"] = stable_batch_state
            if stable_batch_target != stable_target:
                raise RuntimeError("adapter identity changed between parity batches")
            if (
                prior_adapter is not None
                and current_adapter is not None
                and prior_adapter != current_adapter
            ):
                raise RuntimeError("selected GPU adapter changed between parity batches")
            if prior_adapter is None and current_adapter is not None:
                target_handshake["backend_state"][
                    "selected_gpu_adapter"
                ] = current_adapter
        if source_needed:
            if batch_source_handshake is None:
                raise RuntimeError("source adapter returned no identity handshake")
            if batch_source_handshake.get("version") != ORACLE_VERSION:
                raise RuntimeError(
                    f"oracle identity handshake did not pin {ORACLE_NAME} {ORACLE_VERSION}"
                )
            if not source_handshake_initialized:
                source_handshake = batch_source_handshake
                source_handshake_initialized = True
            elif batch_source_handshake != source_handshake:
                raise RuntimeError("adapter identity changed between parity batches")

        for case in batch:
            if verification_kind(case) in {"fault_contract", "expected_output"}:
                source_results[case["case_id"]] = not_applicable_source_result(case)
        for case in batch:
            outcome, diffs = compare_case(
                case,
                source_results[case["case_id"]],
                target_results[case["case_id"]],
                operation_index,
            )
            case_counts = compact_counts[verification_kind(case)]
            case_counts["executed"] += 1
            if outcome == "pass":
                case_counts["passed"] += 1
            elif outcome == "fail":
                case_counts["failed"] += 1
                batch_failures.append(
                    comparison_failure_record(case["case_id"], diffs)
                )
            else:
                case_counts["not_run"] += 1
                not_run_case_ids.append(case["case_id"])
        failure_records.extend(batch_failures)
        del source_results, target_results, source_cases, batch

    if not any(values["selected"] for values in compact_counts.values()):
        raise ValueError("no active parity cases selected")
    summary = compact_parity_summary(compact_counts, len(infrastructure_errors))
    summary["selected_case_ids"] = selected_case_ids
    summary["failure_records"] = failure_records
    summary["not_run_case_ids"] = not_run_case_ids
    summary["infrastructure_failures"] = infrastructure_errors
    return summary, last_case_id, last_has_more, target_handshake


def write_result(path: Path, result: dict[str, Any]) -> None:
    path = path.resolve()
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.name.endswith(".gz"):
        with gzip.open(path, "wt", encoding="utf-8") as handle:
            json.dump(result, handle, indent=2, sort_keys=False)
            handle.write("\n")
    else:
        path.write_text(
            json.dumps(result, indent=2, sort_keys=False) + "\n", encoding="utf-8"
        )


def write_gpu_shader_coverage(
    path: Path,
    cases: list[dict[str, Any]],
    records: list[dict[str, Any]],
    *,
    reason: str | None = None,
) -> None:
    """Write the target-side WGSL dispatch receipt for one shared corpus.

    The core collector deliberately reports dispatches rather than pretending
    that GPU execution is equivalent to host-language source coverage. The
    all-backend campaign adds the checked-in shader inventory and records the
    still-unmeasured source-line/branch dimensions around this receipt.
    """

    case_ids = sorted(case["case_id"] for case in cases)
    digest = hashlib.sha256(("\n".join(case_ids) + "\n").encode()).hexdigest()
    records = sorted(
        records,
        key=lambda item: (str(item.get("shader_file", "")), str(item.get("variant_name", ""))),
    )
    measured = bool(records)
    if reason is None:
        reason = (
            "Embedded WGSL shader dispatches were collected from the same public parity corpus."
            if measured
            else "No embedded WGSL shader dispatch was observed for the selected corpus."
        )
    result = {
        "schema": "migration-parity/gpu-wgsl-coverage@1",
        "status": "measured" if measured else "not_measured",
        "reason": reason,
        "backend": TARGET_BACKEND,
        "scope": {
            "kind": "public-parity-corpus",
            "selected": len(case_ids),
            "case_ids_sha256": digest,
        },
        "execution": {
            "shader_variants_executed": len(records),
            "dispatches": sum(int(item.get("dispatches", 0)) for item in records),
            "workgroups": sum(int(item.get("workgroups", 0)) for item in records),
        },
        "records": records,
        "source_coverage": {
            "status": "not_measured",
            "reason": (
                "WGSL source line and branch instrumentation is not enabled; this receipt "
                "only proves runtime shader dispatch."
            ),
        },
    }
    write_result(path, result)


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def write_pipeline_execution_evidence(
    path: Path,
    cases: list[dict[str, Any]],
    identity: dict[str, Any],
    execution: dict[str, list[dict[str, Any]]],
    *,
    results: dict[str, dict[str, Any]] | None = None,
) -> None:
    """Write benchmark execution receipts as a separate evidence artifact.

    Ordinary parity keeps receipts in memory and rejects filesystem output
    paths. This writer is reserved for benchmark evidence collection.
    """

    if not BENCHMARK_ADAPTER:
        raise RuntimeError("pipeline execution receipts are not parity outputs")

    case_ids = sorted(case["case_id"] for case in cases)
    cases_by_id = {case["case_id"]: case for case in cases}
    digest = hashlib.sha256(("\n".join(case_ids) + "\n").encode()).hexdigest()
    actual_backend_counts: dict[str, int] = {}
    fallback_reason_counts: dict[str, int] = {}
    completed_receipts = 0
    terminal_complete_receipts = 0
    receipt_cases = 0
    not_recorded_cases = 0
    terminal_incomplete_cases = 0
    pipeline_case_status: dict[str, dict[str, str]] = {}
    pipeline_status_counts = {status: 0 for status in _PIPELINE_CASE_STATUSES}
    errors: dict[str, list[dict[str, Any]]] = {}
    for case_id in case_ids:
        receipts = execution.get(case_id, [])
        completed = [
            receipt
            for receipt in receipts
            if receipt.get("status") == "completed"
        ]
        has_receipt = any(
            receipt.get("status") not in {"not_recorded", "not_applicable"}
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
        # Keep this aggregate aligned with the pipeline partition.  A
        # non-terminal setup/validation receipt is intentionally outside the
        # deferred pipeline cohort; only a case classified as partial_receipt
        # is a terminal-incomplete backend proof gap.
        if classification["status"] == "partial_receipt":
            terminal_incomplete_cases += 1
        for receipt in terminal:
            backend = receipt.get("actual_backend")
            if isinstance(backend, str):
                actual_backend_counts[backend] = (
                    actual_backend_counts.get(backend, 0) + 1
                )
            else:
                # Some public operations currently emit operation-level
                # telemetry without a complete backend sample (for example,
                # a validation error after the operation path is classified).
                # Keep the receipt counted without inventing an executor.
                actual_backend_counts["unattributed"] = (
                    actual_backend_counts.get("unattributed", 0) + 1
                )
        # A no-fallback claim applies to the complete workflow, not merely the
        # final observation receipt.  An earlier host-controlled operation can
        # still be followed by a terminal GPU receipt, so retain every
        # fallback reason in the case history for backend-coverage gating.
        for receipt in receipts:
            reason = receipt.get("fallback_reason")
            if isinstance(reason, str) and reason:
                fallback_reason_counts[reason] = (
                    fallback_reason_counts.get(reason, 0) + 1
                )
        result = (results or {}).get(case_id)
        case_errors: list[dict[str, Any]] = []

        def record_case_error(error: Any) -> None:
            if isinstance(error, dict) and error not in case_errors:
                case_errors.append(error)

        if isinstance(result, dict):
            execution_errors = result.get("execution_errors")
            if isinstance(execution_errors, list):
                for item in execution_errors:
                    record_case_error(item)
            for observation in result.get("observations", []):
                if (
                    isinstance(observation, dict)
                    and observation.get("status") == "error"
                    and isinstance(observation.get("error"), dict)
                ):
                    record_case_error(
                        {
                            "step_id": observation.get("step_id"),
                            "error": observation["error"],
                        }
                    )
        if case_errors:
            errors[case_id] = case_errors

    result = {
        "schema": "migration-parity/pipeline-execution-evidence@2",
        "status": "measured",
        "reason": (
            "Normal parity workflows collected completed pipeline receipts "
            "for workflow calls and observations.  Each selected case also "
            "carries an explicit pipeline/receipt classification; only "
            "high-confidence non-pipeline cases are outside the backend-proof "
            "cohort, while missing, partial, and indeterminate cases remain "
            "gaps."
        ),
        "identity": {
            "side": identity.get("side"),
            "implementation": identity.get("implementation"),
            "backend": identity.get("backend"),
            "backend_state": identity.get("backend_state"),
        },
        "scope": {
            "kind": "public-parity-corpus",
            "selected": len(case_ids),
            "case_ids_sha256": digest,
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
        "errors": errors,
    }
    path = path.resolve()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def run_resident_case(
    side: str,
    case: dict[str, Any],
    operation_index: dict[tuple[str, str], dict[str, Any]],
    tempdir: Path | str,
    *,
    repeat: int,
    timing_steps: set[str],
    timing_sink: list[int],
    telemetry_sink: list[dict[str, int]],
    execution_sink: list[dict[str, Any]],
    timing_boundary: str,
    telemetry_api: Any | None,
) -> dict[str, Any]:
    """Construct one lazy graph, then repeat only its terminal observation.

    The regular side runner rebuilds a workflow for every sample.  That is the
    correct warm-process model, but it cannot measure a resident graph/cache.
    This benchmark-only path executes all non-terminal steps once and keeps the
    bindings alive while the selected terminal steps are observed repeatedly.
    """

    assets = AssetStore(
        case.get("assets", []),
        FIXTURE_ROOT / "assets",
        tempdir,
        case.get("_parity_asset_contents"),
    )
    bindings: dict[str, Any] = {}
    setup_errors: list[dict[str, Any]] = []

    def normalized_error(step: dict[str, Any], exc: BaseException) -> dict[str, Any]:
        error = public_error(exc)
        error["message"] = error["message"].replace(str(tempdir), "<temporary>")
        if (
            side == "target"
            and step["surface"].startswith("PIL.ImageDraw")
            and error["message"].startswith("Draw.")
        ):
            error["message"] = "ImageDraw." + error["message"][len("Draw.") :]
        return {"step_id": step["step_id"], "error": error}

    def record_execution_receipt(
        receipt: dict[str, Any], *, status: str, step_id: str
    ) -> str | None:
        receipt["status"] = status
        receipt["step_id"] = step_id
        if not receipt_has_pipeline_work(receipt):
            receipt["pipeline_relevant"] = False
        # Setup calls can enqueue work without executing it. The resident
        # iteration marks receipts terminal only after its output boundary
        # succeeds.
        set_receipt_terminal_complete(receipt, False)
        execution_sink.append(receipt)
        return strict_backend_fallback_error(side, receipt)

    terminal_steps = [
        step
        for step in case["steps"]
        if step["step_id"] in timing_steps
        or step.get("operation") in {"tobytes", "save"}
    ]
    for step in case["steps"]:
        if any(step["step_id"] == terminal["step_id"] for terminal in terminal_steps):
            continue
        try:
            opdef = operation_definition(
                operation_index, step["surface"], step["operation"]
            )
            bindings[step["step_id"]] = call_workflow_step(
                side,
                step,
                opdef,
                bindings,
                assets,
                pipeline_telemetry_api=telemetry_api,
            )
            if telemetry_api is not None:
                receipt = telemetry_api.take_pipeline_telemetry()
                if receipt is not None:
                    strict_error = record_execution_receipt(
                        receipt, status="completed", step_id=step["step_id"]
                    )
                elif (direct_receipt := direct_cpu_execution_receipt(
                    side,
                    step,
                    requested_backend=TARGET_BACKEND,
                    requested_profile=TARGET_PROFILE_OVERRIDE,
                )) is not None:
                    strict_error = record_execution_receipt(
                        direct_receipt,
                        status="completed",
                        step_id=step["step_id"],
                    )
                else:
                    strict_error = None
                if strict_error is not None:
                    setup_errors.append(
                        normalized_error(step, RuntimeError(strict_error))
                    )
                    break
        except BaseException as exc:  # public setup failures are benchmark data
            setup_errors.append(normalized_error(step, exc))
            break

    if setup_errors or not terminal_steps:
        if telemetry_api is not None and setup_errors:
            receipt = telemetry_api.take_pipeline_telemetry()
            if receipt is not None:
                record_execution_receipt(
                    receipt,
                    status="partial",
                    step_id=setup_errors[-1]["step_id"],
                )
        return {
            "case_id": case["case_id"],
            "status": "not_run",
            "observations": [],
            "execution_errors": setup_errors
            or [{"step_id": None, "error": {"message": "no resident terminal step"}}],
        }

    # Lock the resident graph once, before its first observation.  Re-locking
    # a Rust pipeline clones the handle and intentionally invalidates its
    # materialization cache so an explicit backend change is observable.  That
    # is correct for ordinary parity observations, but it would turn this
    # benchmark's resident lifecycle into repeated cold execution.  The
    # terminal calls below therefore skip the lock after this one setup.
    if should_lock_target_backend(side):
        locked_receivers: set[int] = set()
        for terminal in terminal_steps:
            receiver_desc = terminal.get("receiver")
            if receiver_desc is None:
                continue
            receiver = resolve_descriptor(
                receiver_desc, bindings, assets, side=side
            )
            receiver_identity = id(receiver)
            if receiver_identity in locked_receivers:
                continue
            lock_target_image_pipeline(receiver)
            locked_receivers.add(receiver_identity)

    execution_errors: list[dict[str, Any]] = []
    observed_execution = False
    for _ in range(repeat):
        iteration_start = len(execution_sink)
        iteration_failed = False
        for step in terminal_steps:
            if telemetry_api is not None:
                telemetry_api.take_pipeline_telemetry()
            started_ns = time.perf_counter_ns()
            try:
                opdef = operation_definition(
                    operation_index, step["surface"], step["operation"]
                )
                bindings[step["step_id"]] = call_workflow_step(
                    side,
                    step,
                    opdef,
                    bindings,
                    assets,
                    lock_backend=False,
                    pipeline_telemetry_api=telemetry_api,
                )
            except BaseException as exc:  # public terminal failures are benchmark data
                execution_errors.append(normalized_error(step, exc))
                iteration_failed = True
                if telemetry_api is not None:
                    receipt = telemetry_api.take_pipeline_telemetry()
                    if receipt is not None:
                        strict_error = record_execution_receipt(
                            receipt, status="partial", step_id=step["step_id"]
                        )
                        if strict_error is not None:
                            execution_errors.append(
                                normalized_error(step, RuntimeError(strict_error))
                            )
                continue
            elapsed_ns = time.perf_counter_ns() - started_ns
            timing_sink.append(elapsed_ns)
            telemetry_sink.append(
                {
                    "setup_ns": 0,
                    "pipeline_ns": 0,
                    "terminal_ns": elapsed_ns,
                    "total_ns": elapsed_ns,
                }
            )
            if telemetry_api is None:
                execution_sink.append(
                    {"status": "not_applicable", "terminal_complete": False}
                )
            else:
                receipt = telemetry_api.take_pipeline_telemetry()
                if receipt is None:
                    direct_receipt = direct_cpu_execution_receipt(
                        side,
                        step,
                        requested_backend=TARGET_BACKEND,
                        requested_profile=TARGET_PROFILE_OVERRIDE,
                    )
                    if direct_receipt is not None:
                        strict_error = record_execution_receipt(
                            direct_receipt,
                            status="completed",
                            step_id=step["step_id"],
                        )
                        if strict_error is not None:
                            execution_errors.append(
                                normalized_error(step, RuntimeError(strict_error))
                            )
                            iteration_failed = True
                            break
                    else:
                        execution_sink.append(
                            {
                                "status": "cached" if observed_execution else "not_recorded",
                                "terminal_complete": False,
                            }
                        )
                else:
                    strict_error = record_execution_receipt(
                        receipt, status="completed", step_id=step["step_id"]
                    )
                    observed_execution = True
                    if strict_error is not None:
                        execution_errors.append(
                            normalized_error(step, RuntimeError(strict_error))
                        )
                        iteration_failed = True
                        break
        if not iteration_failed:
            for receipt in execution_sink[iteration_start:]:
                if receipt.get("status") in {"completed", "cached"}:
                    set_receipt_terminal_complete(
                        receipt, receipt_is_meaningful(receipt)
                    )

    result = {
        "case_id": case["case_id"],
        "status": "completed" if not execution_errors else "not_run",
        "observations": [],
        "execution_errors": execution_errors,
    }
    if (proof_error := strict_backend_pipeline_proof_error(
        side, case, execution_sink, result
    )) is not None:
        append_strict_execution_error(result, proof_error)
    return result


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
@contextmanager
def _parity_run_workspace(cases: list[dict[str, Any]]) -> Iterator[str]:
    """Return the logical memory namespace for a PostgreSQL parity batch."""

    has_unmarked_case = any(
        case.get("_parity_asset_contents") is None for case in cases
    )
    if not cases or has_unmarked_case:
        raise ValueError("parity cases require the PostgreSQL in-memory asset marker")
    yield "<memory>/parity"


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
@contextmanager
def _parity_case_workspace(
    case: dict[str, Any], parent: str
) -> Iterator[str]:
    """Return a deterministic per-case logical path without creating a directory."""

    if case.get("_parity_asset_contents") is None:
        raise ValueError("parity case requires the PostgreSQL in-memory asset marker")
    case_key = hashlib.sha256(case["case_id"].encode("utf-8")).hexdigest()[:16]
    yield f"{parent.rstrip('/')}/case-{case_key}"


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
@contextmanager
def _side_run_workspace(
    cases: list[dict[str, Any]], side: str
) -> Iterator[Path | str]:
    """Use memory for parity and the benchmark lane's temporary filesystem."""

    if BENCHMARK_ADAPTER:
        with tempfile.TemporaryDirectory(
            prefix=f"migration-benchmark-{side}-"
        ) as workspace:
            yield Path(workspace)
        return
    with _parity_run_workspace(cases) as workspace:
        yield workspace


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
@contextmanager
def _side_case_workspace(
    case: dict[str, Any], parent: Path | str
) -> Iterator[Path | str]:
    """Isolate one case using its lane's workspace semantics."""

    if BENCHMARK_ADAPTER:
        with tempfile.TemporaryDirectory(prefix="case-", dir=parent) as workspace:
            yield Path(workspace)
        return
    with _parity_case_workspace(case, str(parent)) as workspace:
        yield workspace


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=pending
def run_side(args: argparse.Namespace) -> int:
    # The benchmark adapter reuses this worker for its separate timing and
    # execution-proof artifacts. Ordinary parity runs keep outcomes in memory
    # and print the transient summary without writing result rows or files.
    reject_parity_file_outputs()
    manifest_path = args.manifest.resolve() if BENCHMARK_ADAPTER else None
    request = json.loads(sys.stdin.read())
    if BENCHMARK_ADAPTER:
        manifest = load_manifest(manifest_path, input_store="fixtures")
        operation_index = build_operation_index(manifest)
        cases = request
    else:
        if not isinstance(request, dict) or set(request) != {"cases", "operations"}:
            raise ValueError("parity adapter requires an in-memory operation contract")
        cases = request["cases"]
        operation_index = {
            (surface, operation): definition
            for surface, operation, definition in request["operations"]
        }
    if not isinstance(cases, list):
        raise ValueError("adapter input must be a case list")
    if not BENCHMARK_ADAPTER:
        from scripts.parity_store import MAX_CASE_BATCH_SIZE

        if not 0 < len(cases) <= MAX_CASE_BATCH_SIZE:
            raise ValueError(
                "parity adapter input must contain 1 to "
                f"{MAX_CASE_BATCH_SIZE} cases"
            )
    if not BENCHMARK_ADAPTER and any(
        not isinstance(case, dict)
        or case.get("_parity_asset_contents") is None
        for case in cases
    ):
        raise ValueError("filesystem-backed parity cases/workspaces are disabled")
    handshake = side_identity(args.side)
    results: list[dict[str, Any]] = []
    evidence_results: dict[str, dict[str, Any]] = {}
    timings: dict[str, list[int]] = {}
    telemetry: dict[str, list[dict[str, int]]] = {}
    execution: dict[str, list[dict[str, Any]]] = {}
    telemetry_api = None
    shader_coverage_api = None
    execution_output = (
        os.environ.get("MIGRATION_PARITY_EXECUTION_OUTPUT")
        if args.side == "target"
        else None
    )
    strict_backend_audit = (
        args.side == "target"
        and STRICT_TARGET_BACKEND
        and not BENCHMARK_ADAPTER
        and TARGET_BACKEND in {"simd", "gpu"}
    )
    # Backend receipts are collected in a separate untimed adapter run.  When
    # timing only, leave pipeline telemetry disabled so its bookkeeping does
    # not become target-only work inside the measured public call.
    # Strict SIMD/GPU parity also needs receipts when no sidecar was requested:
    # eager operations can bypass lazy-image locking, so their actual backend
    # must be checked at the point where telemetry is taken.
    cpu_strategy_audit = (
        args.side == "target" and TARGET_BACKEND == "cpu"
        and os.environ.get("MIGRATION_CPU_STRATEGY_AUDIT") == "1"
    )
    if execution_output or strict_backend_audit or cpu_strategy_audit:
        telemetry_api = importlib.import_module("pillow_rs._core")
        telemetry_api.set_pipeline_telemetry(True)
    shader_coverage_output = os.environ.get("MIGRATION_GPU_WGSL_COVERAGE_OUTPUT")
    if args.side == "target" and shader_coverage_output:
        shader_coverage_api = importlib.import_module("pillow_rs._core")
        enable_shader_coverage = getattr(
            shader_coverage_api, "set_gpu_shader_coverage", None
        )
        if callable(enable_shader_coverage):
            enable_shader_coverage(True)
    with _side_run_workspace(cases, args.side) as run_tempdir:
        for case in cases:
            # Parity uses memory namespaces; the benchmark adapter retains its
            # isolated temporary paths for path-based timed operations.
            with _side_case_workspace(case, run_tempdir) as tempdir:
                sink: list[int] = []
                phase_sink: list[dict[str, int]] = []
                execution_sink: list[dict[str, Any]] = []
                result: dict[str, Any] | None = None
                if args.lifecycle == "resident":
                    result = run_resident_case(
                        args.side,
                        case,
                        operation_index,
                        tempdir,
                        repeat=args.repeat,
                        timing_steps=effective_timing_steps(args.timing_step),
                        timing_sink=sink,
                        telemetry_sink=phase_sink,
                        execution_sink=execution_sink,
                        timing_boundary=args.timing_boundary,
                        telemetry_api=telemetry_api,
                    )
                else:
                    for _ in range(args.repeat):
                        if telemetry_api is not None:
                            telemetry_api.take_pipeline_telemetry()
                        result = run_case(
                            args.side,
                            case,
                            operation_index,
                            tempdir,
                            timing_steps=effective_timing_steps(args.timing_step),
                            timing_sink=sink if args.timings else None,
                            telemetry_sink=phase_sink if args.timings else None,
                            timing_boundary=args.timing_boundary,
                            serialize_observations=(
                                not args.timings
                                and not _benchmark_receipt_can_skip_observation_serialization(
                                    case, has_execution_output=bool(execution_output)
                                )
                            ),
                            pipeline_execution_api=(
                                telemetry_api
                                if execution_output or strict_backend_audit or cpu_strategy_audit
                                else None
                            ),
                            pipeline_execution_sink=(
                                execution_sink
                                if execution_output or strict_backend_audit or cpu_strategy_audit
                                else None
                            ),
                        )
                        if telemetry_api is not None:
                            receipt = telemetry_api.take_pipeline_telemetry()
                            if receipt is not None:
                                has_errors = result.get("status") != "completed" or any(
                                    item.get("status") == "error"
                                    for item in result.get("observations", [])
                                ) or bool(result.get("execution_errors", []))
                                receipt["status"] = (
                                    "partial" if has_errors else "completed"
                                )
                                if not receipt_has_pipeline_work(receipt):
                                    receipt["pipeline_relevant"] = False
                                set_receipt_terminal_complete(
                                    receipt,
                                    not has_errors and receipt_is_meaningful(receipt),
                                )
                                execution_sink.append(receipt)
                                strict_error = strict_backend_fallback_error(
                                    args.side, receipt
                                )
                                if strict_error is not None:
                                    append_strict_execution_error(result, strict_error)
                            elif not execution_sink:
                                execution_sink.append(
                                    {
                                        "status": "not_recorded",
                                        "terminal_complete": False,
                                    }
                                )
                        elif args.timings:
                            execution_sink.append(
                                {
                                    "status": "not_applicable",
                                    "terminal_complete": False,
                                }
                            )
                assert result is not None
                if cpu_strategy_audit:
                    validate_cpu_strategy_receipts(execution_sink)
                if (proof_error := strict_backend_pipeline_proof_error(
                    args.side, case, execution_sink, result
                )) is not None:
                    append_strict_execution_error(result, proof_error)
                evidence_results[case["case_id"]] = result
                public_result = dict(result)
                public_result.pop("execution_errors", None)
                results.append(public_result)
                if execution_output or args.timings:
                    execution[case["case_id"]] = execution_sink
                if args.timings:
                    timings[case["case_id"]] = sink
                    telemetry[case["case_id"]] = phase_sink
    if args.side == "target" and TARGET_BACKEND == "gpu":
        adapter_info = getattr(
            importlib.import_module("pillow_rs._core"),
            "_migration_gpu_adapter_info",
            None,
        )
        if callable(adapter_info):
            selected_adapter = gpu_adapter_identity(adapter_info())
            handshake["backend_state"]["selected_gpu_adapter"] = selected_adapter
            requested_index = TARGET_GPU_ADAPTER_INDEX.strip()
            if (
                requested_index
                and selected_adapter is not None
                and selected_adapter["selection_index"] != int(requested_index)
            ):
                raise RuntimeError(
                    "selected GPU adapter index differs from requested index"
                )
    if shader_coverage_output:
        records: list[dict[str, Any]] = []
        reason = None
        if shader_coverage_api is None:
            reason = "GPU shader coverage was requested, but the target API was not initialized."
        else:
            take_shader_coverage = getattr(
                shader_coverage_api, "take_gpu_shader_coverage", None
            )
            if not callable(take_shader_coverage):
                reason = (
                    "The installed target extension does not expose GPU shader coverage; "
                    "rebuild pillow-rs-py before running this lane."
                )
            else:
                records = list(take_shader_coverage())
        write_gpu_shader_coverage(
            Path(shader_coverage_output),
            cases,
            records,
            reason=reason,
        )
    if execution_output:
        write_pipeline_execution_evidence(
            Path(execution_output),
            cases,
            handshake,
            execution,
            results=evidence_results,
        )
    attested_execution_scope = bool(args.timings or execution_output)
    write_child_attestation_from_environment(
        args.side,
        handshake,
        cases,
        context={
            "lifecycle": args.lifecycle,
            "boundary": (
                args.timing_boundary if attested_execution_scope else None
            ),
            "step_ids": (
                sorted(effective_timing_steps(args.timing_step))
                if attested_execution_scope
                else []
            ),
            "repeat": args.repeat,
        },
        declared_features=(TARGET_FEATURES.copy() if args.side == "target" else []),
    )
    envelope: dict[str, Any] = {"identity": handshake, "results": results}
    if args.timings or execution_output:
        envelope["timings_ns"] = timings
        envelope["telemetry"] = telemetry
        envelope["execution"] = execution
    sys.stdout.write(json.dumps(envelope, separators=(",", ":")) + "\n")
    return 0


def build_argument_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    parser.add_argument("--limit", type=int)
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
    parser.add_argument("--timeout", type=int, default=3600)
    parser.add_argument("--side", choices=("source", "target"))
    parser.add_argument("--identity", choices=("source", "target"))
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--timings", action="store_true")
    parser.add_argument(
        "--lifecycle",
        choices=("warm", "cold", "resident"),
        default="warm",
        help="benchmark lifecycle semantics for timing mode",
    )
    parser.add_argument(
        "--timing-boundary",
        choices=("observed_steps", "whole_workflow"),
        default="observed_steps",
    )
    parser.add_argument("--timing-step", action="append", default=[])
    return parser


def main() -> int:
    args = build_argument_parser().parse_args()
    if args.retry_failed_run and (args.side or args.identity):
        raise ValueError("--retry-failed-run applies only to parity orchestration")
    if args.case_ids_stdin:
        if args.case_id or args.retry_failed_run or args.side or args.identity:
            raise ValueError(
                "--case-ids-stdin cannot be combined with case IDs, retry, or adapter mode"
            )
        args.case_id = case_ids_from_stdin()
    if args.side:
        return run_side(args)
    if args.identity:
        print(json.dumps(side_identity(args.identity), sort_keys=True))
        return 0
    return run_orchestrator(args)


if __name__ == "__main__":
    raise SystemExit(main())
