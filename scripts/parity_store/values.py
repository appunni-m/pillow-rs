"""Typed value-tree encoding shared by project adapters and PostgreSQL."""

from __future__ import annotations

from array import array
from dataclasses import dataclass
import hashlib
import math
import struct
from collections.abc import Mapping, Sequence
import sys
from typing import Any
import zlib

from .model import AssetReference, StepBinding

MAX_VALUE_DEPTH = 128
MAX_VALUE_NODES = 5_000_000
PACKED_ARRAY_THRESHOLD = 256


@dataclass(slots=True)
class FlatValue:
    local_id: int
    path: tuple[str | int, ...]
    kind: str
    text_value: str | None = None
    integer_value: int | None = None
    boolean_value: bool | None = None
    float64_bits: bytes | None = None
    blob_sha256: bytes | None = None
    blob_raw: bytes | None = None
    reference_id: str | None = None
    numeric_array_dtype: str | None = None
    numeric_array_shape: tuple[int, ...] | None = None
    value_digest: bytes | None = None


@dataclass(frozen=True, slots=True)
class FlatChild:
    parent_local_id: int
    child_ordinal: int
    object_key: str | None
    child_local_id: int


@dataclass(slots=True)
class FlatTree:
    nodes: list[FlatValue]
    children: list[FlatChild]
    path_ids: dict[tuple[str | int, ...], int]
    root_local_id: int


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def flatten_value(root: Any) -> FlatTree:
    nodes: list[FlatValue] = []
    children: list[FlatChild] = []
    path_ids: dict[tuple[str | int, ...], int] = {}
    active_containers: set[int] = set()

    def visit(
        value: Any, path: tuple[str | int, ...], depth: int
    ) -> tuple[int, bytes]:
        if depth > MAX_VALUE_DEPTH:
            raise ValueError(f"typed value exceeds maximum depth {MAX_VALUE_DEPTH}")
        if len(nodes) >= MAX_VALUE_NODES:
            raise ValueError(f"typed value exceeds maximum node count {MAX_VALUE_NODES}")

        local_id = len(nodes)
        node = _flat_scalar(local_id, path, value)
        nodes.append(node)
        path_ids[path] = local_id

        child_digests: list[tuple[str | None, bytes]] = []
        if isinstance(value, Mapping):
            _enter_container(value, active_containers)
            try:
                for ordinal, (key, child) in enumerate(value.items()):
                    if not isinstance(key, str):
                        raise TypeError("object keys must be strings")
                    child_id, child_digest = visit(child, path + (key,), depth + 1)
                    children.append(FlatChild(local_id, ordinal, key, child_id))
                    child_digests.append((key, child_digest))
            finally:
                active_containers.remove(id(value))
        elif (
            node.numeric_array_dtype is None
            and isinstance(value, Sequence)
            and not isinstance(value, (str, bytes, bytearray))
        ):
            _enter_container(value, active_containers)
            try:
                for ordinal, child in enumerate(value):
                    child_id, child_digest = visit(child, path + (ordinal,), depth + 1)
                    children.append(FlatChild(local_id, ordinal, None, child_id))
                    child_digests.append((None, child_digest))
            finally:
                active_containers.remove(id(value))
        node.value_digest = _flat_value_digest(node, child_digests)
        return local_id, node.value_digest

    root_local_id, _root_digest = visit(root, (), 0)
    return FlatTree(nodes, children, path_ids, root_local_id)


def _flat_scalar(local_id: int, path: tuple[str | int, ...], value: Any) -> FlatValue:
    if value is None:
        return FlatValue(local_id, path, "null")
    if isinstance(value, bool):
        return FlatValue(local_id, path, "boolean", boolean_value=value)
    if isinstance(value, int):
        return FlatValue(local_id, path, "integer", integer_value=value)
    if isinstance(value, float):
        return FlatValue(
            local_id,
            path,
            "float64",
            float64_bits=struct.pack(">d", value),
        )
    if isinstance(value, str):
        return FlatValue(local_id, path, "text", text_value=value)
    if isinstance(value, (bytes, bytearray, memoryview)):
        raw = bytes(value)
        return FlatValue(
            local_id,
            path,
            "bytes",
            blob_sha256=hashlib.sha256(raw).digest(),
            blob_raw=raw,
        )
    packed = _pack_numeric_array(value)
    if packed is not None:
        raw, dtype, shape = packed
        return FlatValue(
            local_id,
            path,
            "array",
            blob_sha256=hashlib.sha256(raw).digest(),
            blob_raw=raw,
            numeric_array_dtype=dtype,
            numeric_array_shape=shape,
        )
    if isinstance(value, AssetReference):
        return FlatValue(local_id, path, "asset-reference", reference_id=value.asset_id)
    if isinstance(value, StepBinding):
        return FlatValue(local_id, path, "step-binding", reference_id=value.step_id)
    if isinstance(value, Mapping):
        return FlatValue(local_id, path, "object")
    if isinstance(value, Sequence):
        return FlatValue(local_id, path, "array")
    raise TypeError(f"unsupported typed value: {type(value).__name__}")


def _flat_value_digest(
    node: FlatValue, children: Sequence[tuple[str | None, bytes]]
) -> bytes:
    """Return a stable digest for one typed node and its ordered child edges."""

    kind = "numeric-array" if node.numeric_array_dtype is not None else node.kind
    digest = hashlib.sha256(b"parity-typed-value-node-v2\0")

    def feed(raw: bytes) -> None:
        digest.update(len(raw).to_bytes(8, "big"))
        digest.update(raw)

    feed(kind.encode("ascii"))
    if kind == "boolean":
        digest.update(b"\x01" if node.boolean_value else b"\x00")
    elif kind == "integer":
        feed(str(node.integer_value).encode("ascii"))
    elif kind == "float64":
        feed(node.float64_bits or b"")
    elif kind == "text":
        feed((node.text_value or "").encode("utf-8", "surrogatepass"))
    elif kind in {"bytes", "numeric-array"}:
        raw = node.blob_raw or b""
        digest.update(len(raw).to_bytes(8, "big"))
        digest.update(hashlib.sha256(raw).digest())
        if kind == "numeric-array":
            feed((node.numeric_array_dtype or "").encode("ascii"))
            shape = node.numeric_array_shape or ()
            digest.update(len(shape).to_bytes(8, "big"))
            for dimension in shape:
                digest.update(dimension.to_bytes(8, "big"))
    elif kind in {"asset-reference", "step-binding"}:
        feed((node.reference_id or "").encode("utf-8", "surrogatepass"))
    elif kind in {"array", "object"}:
        digest.update(len(children).to_bytes(8, "big"))
        for object_key, child_digest in children:
            if kind == "object":
                feed((object_key or "").encode("utf-8", "surrogatepass"))
            feed(child_digest)
    elif kind != "null":
        raise ValueError(f"unsupported typed value node: {kind!r}")
    return digest.digest()


def _enter_container(value: Any, active: set[int]) -> None:
    identity = id(value)
    if identity in active:
        raise ValueError("cyclic values cannot be stored")
    active.add(identity)


def _pack_numeric_array(value: Any) -> tuple[bytes, str, tuple[int, ...]] | None:
    """Pack large rectangular numeric sequences while preserving their values."""

    info = _numeric_array_info(value, set())
    if info is None:
        return None
    scalar_type, shape, item_count = info
    if item_count < PACKED_ARRAY_THRESHOLD:
        return None

    if scalar_type is float:
        packed = array("d", _iter_numeric_items(value))
        if packed.itemsize != 8:
            return None
        if sys.byteorder != "little":
            packed.byteswap()
        return packed.tobytes(), "f64le", shape

    minimum: int | None = None
    maximum: int | None = None
    for item in _iter_numeric_items(value):
        minimum = item if minimum is None else min(minimum, item)
        maximum = item if maximum is None else max(maximum, item)
    if minimum is None or maximum is None:
        return None
    dtype = _integer_array_dtype(minimum, maximum)
    if dtype is None:
        return None
    typecode, width = _ARRAY_TYPES[dtype]
    packed = array(typecode, _iter_numeric_items(value))
    if packed.itemsize != width:
        return None
    if sys.byteorder != "little":
        packed.byteswap()
    return packed.tobytes(), dtype, shape


def _numeric_array_info(
    value: Any, active: set[int], depth: int = 0
) -> tuple[type, tuple[int, ...], int] | None:
    if depth > MAX_VALUE_DEPTH:
        return None
    if not isinstance(value, (list, tuple)) or not value:
        return None
    identity = id(value)
    if identity in active:
        return None
    active.add(identity)
    try:
        first = value[0]
        if type(first) in {int, float}:
            scalar_type = type(first)
            if any(type(item) is not scalar_type for item in value):
                return None
            return scalar_type, (len(value),), len(value)
        if not isinstance(first, (list, tuple)):
            return None
        first_info = _numeric_array_info(first, active, depth + 1)
        if first_info is None:
            return None
        scalar_type, child_shape, child_count = first_info
        for child in value[1:]:
            child_info = _numeric_array_info(child, active, depth + 1)
            if child_info is None or child_info[:2] != first_info[:2]:
                return None
        return scalar_type, (len(value), *child_shape), len(value) * child_count
    finally:
        active.remove(identity)


def _iter_numeric_items(value: Any):
    if isinstance(value, (list, tuple)):
        for child in value:
            yield from _iter_numeric_items(child)
    else:
        yield value


_ARRAY_TYPES = {
    "u8": ("B", 1),
    "u16": ("H", 2),
    "u32": ("I", 4),
    "u64": ("Q", 8),
    "i8": ("b", 1),
    "i16": ("h", 2),
    "i32": ("i", 4),
    "i64": ("q", 8),
    "f64le": ("d", 8),
}


def _integer_array_dtype(minimum: int, maximum: int) -> str | None:
    if minimum >= 0:
        for bits in (8, 16, 32, 64):
            if maximum < 1 << bits:
                return f"u{bits}"
        return None
    for bits in (8, 16, 32, 64):
        if -(1 << (bits - 1)) <= minimum and maximum < 1 << (bits - 1):
            return f"i{bits}"
    return None


def unpack_numeric_array(raw: bytes, dtype: str, shape: Sequence[int]) -> Any:
    """Rebuild the original nested list from its canonical little-endian blob."""

    try:
        typecode, width = _ARRAY_TYPES[dtype]
    except KeyError as exc:
        raise ValueError(f"unknown packed numeric array type: {dtype!r}") from exc
    if not shape or any(type(length) is not int or length <= 0 for length in shape):
        raise ValueError("packed numeric array shape must contain positive dimensions")
    item_count = math.prod(shape)
    if len(raw) != item_count * width:
        raise ValueError("packed numeric array byte length does not match its shape")
    packed = array(typecode)
    packed.frombytes(raw)
    if packed.itemsize != width:
        raise ValueError("packed numeric array host type width is unsupported")
    if sys.byteorder != "little":
        packed.byteswap()
    flat = packed.tolist()

    def rebuild(offset: int, dimension: int) -> tuple[Any, int]:
        length = shape[dimension]
        if dimension == len(shape) - 1:
            return flat[offset : offset + length], offset + length
        result = []
        for _ in range(length):
            child, offset = rebuild(offset, dimension + 1)
            result.append(child)
        return result, offset

    value, end = rebuild(0, 0)
    if end != item_count:
        raise ValueError("packed numeric array reconstruction did not consume its values")
    return value


def compress_blob(raw: bytes) -> tuple[str, bytes]:
    compressed = zlib.compress(raw, level=6)
    if len(compressed) < len(raw):
        return "zlib", compressed
    return "none", raw


def expand_blob(compression: str, payload: bytes, expected_length: int, digest: bytes) -> bytes:
    if compression == "none":
        value = payload
    elif compression == "zlib":
        value = zlib.decompress(payload)
    else:
        raise ValueError(f"unknown parity blob compression: {compression}")
    if len(value) != expected_length or hashlib.sha256(value).digest() != digest:
        raise ValueError("parity blob failed length or SHA-256 verification")
    return value


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def canonical_value_digest(value: Any) -> bytes:
    """Hash a typed value tree without JSON, preserving ordered containers."""

    active_containers: set[int] = set()

    def visit(item: Any, depth: int) -> bytes:
        if depth > MAX_VALUE_DEPTH:
            raise ValueError(f"typed value exceeds maximum depth {MAX_VALUE_DEPTH}")
        node = _flat_scalar(0, (), item)
        if node.numeric_array_dtype is not None:
            return _flat_value_digest(node, ())
        if isinstance(item, Mapping):
            _enter_container(item, active_containers)
            try:
                children = []
                for key, child in item.items():
                    if not isinstance(key, str):
                        raise TypeError("object keys must be strings")
                    children.append(
                        (key, visit(child, depth + 1))
                    )
            finally:
                active_containers.remove(id(item))
            return _flat_value_digest(node, children)
        if isinstance(item, Sequence) and not isinstance(
            item, (str, bytes, bytearray)
        ):
            _enter_container(item, active_containers)
            try:
                children = [
                    (None, visit(child, depth + 1)) for child in item
                ]
            finally:
                active_containers.remove(id(item))
            return _flat_value_digest(node, children)
        return _flat_value_digest(node, ())

    return visit(value, 0)


def case_set_digest(cases: Sequence[tuple[str, bytes]]) -> bytes:
    """Hash an ordered-by-ID case selection and each immutable case digest."""

    ordered = sorted(cases, key=lambda item: item[0])
    if len({case_id for case_id, _digest in ordered}) != len(ordered):
        raise ValueError("case selection contains duplicate IDs")
    digest = hashlib.sha256(b"parity-case-set-v1\0")
    for case_id, case_digest in ordered:
        if len(case_digest) != 32:
            raise ValueError(f"case {case_id!r} does not have a SHA-256 digest")
        encoded_id = case_id.encode("utf-8")
        digest.update(len(encoded_id).to_bytes(8, "big"))
        digest.update(encoded_id)
        digest.update(case_digest)
    return digest.digest()


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def rebuild_value_tree(
    root_id: int,
    rows: Sequence[Mapping[str, Any]],
    children: Mapping[int, Sequence[tuple[int, str | None, int]]],
    blobs: Mapping[bytes, bytes],
) -> Any:
    by_id = {int(row["value_id"]): row for row in rows}
    active: set[int] = set()

    def build(value_id: int) -> tuple[Any, bytes]:
        if value_id in active:
            raise ValueError("stored parity value graph contains a cycle")
        try:
            row = by_id[value_id]
        except KeyError as exc:
            raise ValueError(f"stored parity value {value_id} is missing") from exc
        active.add(value_id)
        kind = row["value_kind"]
        try:
            edges = sorted(children.get(value_id, ()))
            ordinals = [ordinal for ordinal, _key, _child in edges]
            if ordinals != list(range(len(edges))):
                raise ValueError(
                    f"stored parity value {value_id} has unordered child ordinals"
                )
            child_values = []
            child_digests: list[tuple[str | None, bytes]] = []
            for _ordinal, key, child_id in edges:
                child_value, child_digest = build(child_id)
                child_values.append(child_value)
                child_digests.append((key, child_digest))

            if kind == "numeric-array":
                if edges:
                    raise ValueError("packed numeric arrays cannot have child edges")
                blob_digest = bytes(row["blob_sha256"])
                try:
                    raw = blobs[blob_digest]
                except KeyError as exc:
                    raise ValueError(
                        "packed numeric array references a missing blob"
                    ) from exc
                value = unpack_numeric_array(
                    raw, row["numeric_array_dtype"], row["numeric_array_shape"]
                )
                flat = FlatValue(
                    value_id,
                    (),
                    "array",
                    blob_sha256=blob_digest,
                    blob_raw=raw,
                    numeric_array_dtype=row["numeric_array_dtype"],
                    numeric_array_shape=tuple(row["numeric_array_shape"]),
                )
            elif kind == "null":
                value = None
                flat = FlatValue(value_id, (), "null")
            elif kind == "boolean":
                value = bool(row["boolean_value"])
                flat = FlatValue(value_id, (), "boolean", boolean_value=value)
            elif kind == "integer":
                value = int(row["integer_value"])
                flat = FlatValue(value_id, (), "integer", integer_value=value)
            elif kind == "float64":
                bits = bytes(row["float64_bits"])
                value = struct.unpack(">d", bits)[0]
                flat = FlatValue(value_id, (), "float64", float64_bits=bits)
            elif kind == "text":
                stored_text = row["text_value"]
                if isinstance(stored_text, str):
                    value = stored_text
                else:
                    value = bytes(stored_text).decode("utf-8", "surrogatepass")
                flat = FlatValue(value_id, (), "text", text_value=value)
            elif kind == "bytes":
                blob_digest = bytes(row["blob_sha256"])
                try:
                    value = blobs[blob_digest]
                except KeyError as exc:
                    raise ValueError("byte value references a missing blob") from exc
                flat = FlatValue(
                    value_id,
                    (),
                    "bytes",
                    blob_sha256=blob_digest,
                    blob_raw=value,
                )
            elif kind == "asset-reference":
                value = AssetReference(row["reference_id"])
                flat = FlatValue(
                    value_id, (), "asset-reference", reference_id=row["reference_id"]
                )
            elif kind == "step-binding":
                value = StepBinding(row["reference_id"])
                flat = FlatValue(
                    value_id, (), "step-binding", reference_id=row["reference_id"]
                )
            elif kind == "array":
                if any(key is not None for _ordinal, key, _child in edges):
                    raise ValueError("stored array value has object keys")
                value = child_values
                flat = FlatValue(value_id, (), "array")
            elif kind == "object":
                if any(key is None for _ordinal, key, _child in edges):
                    raise ValueError("stored object value is missing a key")
                keys = [key for _ordinal, key, _child in edges]
                if len(keys) != len(set(keys)):
                    raise ValueError("stored object value has duplicate keys")
                value = dict(zip(keys, child_values, strict=True))
                flat = FlatValue(value_id, (), "object")
            else:
                raise ValueError(f"unknown parity value kind: {kind}")

            if kind not in {"array", "object", "numeric-array"} and edges:
                raise ValueError(f"scalar parity value {value_id} has child edges")
            digest = _flat_value_digest(flat, child_digests)
            expected_digest = row.get("value_digest")
            if expected_digest is not None and bytes(expected_digest) != digest:
                raise ValueError(
                    f"stored parity value {value_id} failed its content digest"
                )
            return value, digest
        finally:
            active.remove(value_id)

    return build(root_id)[0]
