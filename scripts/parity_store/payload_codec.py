"""Versioned, lossless binary encoding for compact parity input payloads.

This codec stores typed values as one canonical blob per case instead of
expanding every nested value into relational node and edge rows. Selection
metadata and content-addressed assets remain separate PostgreSQL relations.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
import hashlib
import struct
from typing import Any
import zlib

from .model import (
    AssetReference,
    CaseRecord,
    CaseStep,
    ExpectedObservation,
    FaultContract,
    ObservationSelector,
    StepBinding,
)

_MAGIC = b"PRYV\x01"
_MAX_DEPTH = 128
_MAX_NODES = 5_000_000
_MAX_VARINT_BYTES = 1_000_000
_MAX_RAW_LENGTH = 1_073_741_824

_NULL = 0
_FALSE = 1
_TRUE = 2
_INTEGER = 3
_FLOAT64 = 4
_TEXT = 5
_BYTES = 6
_LIST = 7
_TUPLE = 8
_MAPPING = 9
_ASSET_REFERENCE = 10
_STEP_BINDING = 11


@dataclass(frozen=True, slots=True)
class CasePayloadContent:
    """Non-selector input payload restored from one compressed case blob."""

    payload: Mapping[str, Any]
    steps: tuple[CaseStep, ...]
    observation_selectors: tuple[ObservationSelector, ...]
    expected_observations: tuple[ExpectedObservation, ...]
    fault_contract: FaultContract | None


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def encode_payload(value: Any) -> bytes:
    """Encode supported parity values with stable tags and container order."""

    output = bytearray(_MAGIC)
    active_containers: set[int] = set()
    node_count = 0

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def ensure_capacity(additional: int) -> None:
        if len(output) + additional > _MAX_RAW_LENGTH:
            raise ValueError("parity payload exceeds the 1 GiB codec limit")

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def write_tag(tag: int) -> None:
        ensure_capacity(1)
        output.append(tag)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def write_uvarint(number: int) -> None:
        if number < 0:
            raise ValueError("unsigned parity payload integer cannot be negative")
        if number.bit_length() > _MAX_VARINT_BYTES * 7:
            raise ValueError("parity payload integer exceeds the codec limit")
        while number >= 0x80:
            ensure_capacity(1)
            output.append((number & 0x7F) | 0x80)
            number >>= 7
        ensure_capacity(1)
        output.append(number)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def write_bytes(raw: bytes) -> None:
        write_uvarint(len(raw))
        ensure_capacity(len(raw))
        output.extend(raw)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def write_text(text: str) -> None:
        write_bytes(text.encode("utf-8", "surrogatepass"))

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def visit(item: Any, depth: int) -> None:
        nonlocal node_count
        if depth > _MAX_DEPTH:
            raise ValueError(f"typed payload exceeds maximum depth {_MAX_DEPTH}")
        node_count += 1
        if node_count > _MAX_NODES:
            raise ValueError(f"typed payload exceeds maximum node count {_MAX_NODES}")

        if item is None:
            write_tag(_NULL)
        elif item is False:
            write_tag(_FALSE)
        elif item is True:
            write_tag(_TRUE)
        elif isinstance(item, int):
            write_tag(_INTEGER)
            zigzag = item * 2 if item >= 0 else -item * 2 - 1
            write_uvarint(zigzag)
        elif isinstance(item, float):
            write_tag(_FLOAT64)
            ensure_capacity(8)
            output.extend(struct.pack(">d", item))
        elif isinstance(item, str):
            write_tag(_TEXT)
            write_text(item)
        elif isinstance(item, (bytes, bytearray, memoryview)):
            write_tag(_BYTES)
            write_bytes(bytes(item))
        elif isinstance(item, AssetReference):
            write_tag(_ASSET_REFERENCE)
            write_text(item.asset_id)
        elif isinstance(item, StepBinding):
            write_tag(_STEP_BINDING)
            write_text(item.step_id)
        elif isinstance(item, Mapping):
            identity = id(item)
            if identity in active_containers:
                raise ValueError("cyclic parity payloads cannot be stored")
            active_containers.add(identity)
            try:
                write_tag(_MAPPING)
                write_uvarint(len(item))
                for key, child in item.items():
                    if not isinstance(key, str):
                        raise TypeError("parity payload mapping keys must be strings")
                    write_text(key)
                    visit(child, depth + 1)
            finally:
                active_containers.remove(identity)
        elif isinstance(item, Sequence):
            identity = id(item)
            if identity in active_containers:
                raise ValueError("cyclic parity payloads cannot be stored")
            active_containers.add(identity)
            try:
                if isinstance(item, tuple):
                    write_tag(_TUPLE)
                else:
                    write_tag(_LIST)
                write_uvarint(len(item))
                for child in item:
                    visit(child, depth + 1)
            finally:
                active_containers.remove(identity)
        else:
            raise TypeError(f"unsupported typed payload: {type(item).__name__}")

    visit(value, 0)
    return bytes(output)


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def decode_payload(raw: bytes) -> Any:
    """Decode a payload and reject unknown tags, truncation, or trailing data."""

    if not raw.startswith(_MAGIC):
        raise ValueError("parity payload has an unsupported codec version")
    offset = len(_MAGIC)
    node_count = 0

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def read_exact(length: int) -> bytes:
        nonlocal offset
        if length < 0 or offset + length > len(raw):
            raise ValueError("parity payload is truncated")
        value = raw[offset : offset + length]
        offset += length
        return value

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def read_uvarint() -> int:
        nonlocal offset
        number = 0
        shift = 0
        while True:
            if offset >= len(raw):
                raise ValueError("parity payload integer is truncated")
            byte = raw[offset]
            offset += 1
            number |= (byte & 0x7F) << shift
            if not byte & 0x80:
                return number
            shift += 7
            if shift > _MAX_VARINT_BYTES * 7:
                raise ValueError("parity payload integer exceeds the codec limit")

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def read_bytes() -> bytes:
        length = read_uvarint()
        return read_exact(length)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def read_text() -> str:
        try:
            return read_bytes().decode("utf-8", "surrogatepass")
        except UnicodeDecodeError as exc:
            raise ValueError("parity payload text is not valid UTF-8") from exc

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def visit(depth: int) -> Any:
        nonlocal node_count, offset
        if depth > _MAX_DEPTH:
            raise ValueError(f"typed payload exceeds maximum depth {_MAX_DEPTH}")
        node_count += 1
        if node_count > _MAX_NODES:
            raise ValueError(f"typed payload exceeds maximum node count {_MAX_NODES}")
        tag = read_exact(1)[0]

        if tag == _NULL:
            return None
        if tag == _FALSE:
            return False
        if tag == _TRUE:
            return True
        if tag == _INTEGER:
            encoded = read_uvarint()
            return encoded // 2 if encoded % 2 == 0 else -(encoded // 2) - 1
        if tag == _FLOAT64:
            return struct.unpack(">d", read_exact(8))[0]
        if tag == _TEXT:
            return read_text()
        if tag == _BYTES:
            return read_bytes()
        if tag == _ASSET_REFERENCE:
            return AssetReference(read_text())
        if tag == _STEP_BINDING:
            return StepBinding(read_text())
        if tag in {_LIST, _TUPLE}:
            count = read_uvarint()
            items = [visit(depth + 1) for _ in range(count)]
            return tuple(items) if tag == _TUPLE else items
        if tag == _MAPPING:
            count = read_uvarint()
            result: dict[str, Any] = {}
            for _ in range(count):
                key = read_text()
                if key in result:
                    raise ValueError("parity payload mapping contains duplicate keys")
                result[key] = visit(depth + 1)
            return result
        raise ValueError(f"parity payload contains unknown type tag {tag}")

    value = visit(0)
    if offset != len(raw):
        raise ValueError("parity payload contains trailing bytes")
    return value


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def encode_compressed_payload(value: Any) -> tuple[bytes, int, str, bytes]:
    """Return raw digest, raw length, compression name, and stored bytes."""

    raw = encode_payload(value)
    digest = hashlib.sha256(raw).digest()
    compressed = zlib.compress(raw, level=6)
    if len(compressed) >= len(raw):
        return digest, len(raw), "none", raw
    return digest, len(raw), "zlib", compressed


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def _case_payload_value(case: CaseRecord) -> dict[str, Any]:
    fault = case.fault_contract
    return {
        "schema": "parity-case-payload@1",
        "payload": case.payload,
        "steps": tuple(
            {
                "step_id": step.step_id,
                "surface_id": step.surface_id,
                "operation_id": step.operation_id,
                "arguments": step.arguments,
                "receiver_step_id": step.receiver_step_id,
            }
            for step in case.steps
        ),
        "observation_selectors": tuple(
            {"step_id": selector.step_id, "field_path": selector.field_path}
            for selector in case.observation_selectors
        ),
        "expected_observations": tuple(
            {"step_id": item.step_id, "value": item.value}
            for item in case.expected_observations
        ),
        "fault_contract": None
        if fault is None
        else {
            "contract_id": fault.contract_id,
            "injection_point": fault.injection_point,
            "fault_value": fault.fault_value,
        },
    }


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def case_payload_raw_length(case: CaseRecord) -> int:
    """Return the raw typed-blob length used for bounded page accounting."""

    return len(encode_payload(_case_payload_value(case)))


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def encode_case_payload(case: CaseRecord) -> tuple[bytes, int, str, bytes]:
    """Encode every typed execution field in a case as one deterministic blob."""

    return encode_compressed_payload(_case_payload_value(case))


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def decode_case_payload(
    digest: bytes, raw_length: int, compression: str, stored: bytes
) -> CasePayloadContent:
    """Decode a case blob and validate its exact schema before hydration."""

    value = decode_compressed_payload(digest, raw_length, compression, stored)
    expected_keys = {
        "schema",
        "payload",
        "steps",
        "observation_selectors",
        "expected_observations",
        "fault_contract",
    }
    if not isinstance(value, dict) or set(value) != expected_keys:
        raise ValueError("stored parity case payload has an invalid shape")
    if value["schema"] != "parity-case-payload@1":
        raise ValueError("stored parity case payload has an unsupported schema")
    if not isinstance(value["payload"], Mapping):
        raise ValueError("stored parity case payload body is not a mapping")
    if not isinstance(value["steps"], tuple):
        raise ValueError("stored parity case steps are not an ordered tuple")
    if not isinstance(value["observation_selectors"], tuple):
        raise ValueError("stored parity case selectors are not an ordered tuple")
    if not isinstance(value["expected_observations"], tuple):
        raise ValueError("stored parity expected observations are not an ordered tuple")

    steps = tuple(_decode_case_step(item) for item in value["steps"])
    selectors = tuple(
        _decode_observation_selector(item)
        for item in value["observation_selectors"]
    )
    expected = tuple(
        _decode_expected_observation(item)
        for item in value["expected_observations"]
    )
    fault_value = value["fault_contract"]
    fault = None
    if fault_value is not None:
        if not isinstance(fault_value, dict) or set(fault_value) != {
            "contract_id",
            "injection_point",
            "fault_value",
        }:
            raise ValueError("stored parity fault contract has an invalid shape")
        fault = FaultContract(
            contract_id=_required_text(fault_value["contract_id"], "contract_id"),
            injection_point=_required_text(
                fault_value["injection_point"], "injection_point"
            ),
            fault_value=fault_value["fault_value"],
        )
    return CasePayloadContent(
        payload=value["payload"],
        steps=steps,
        observation_selectors=selectors,
        expected_observations=expected,
        fault_contract=fault,
    )


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _decode_case_step(value: Any) -> CaseStep:
    keys = {
        "step_id",
        "surface_id",
        "operation_id",
        "arguments",
        "receiver_step_id",
    }
    if not isinstance(value, dict) or set(value) != keys:
        raise ValueError("stored parity case step has an invalid shape")
    if not isinstance(value["arguments"], Mapping):
        raise ValueError("stored parity case step arguments are not a mapping")
    receiver = value["receiver_step_id"]
    if receiver is not None and not isinstance(receiver, str):
        raise ValueError("stored parity case receiver is not text or null")
    return CaseStep(
        step_id=_required_text(value["step_id"], "step_id"),
        surface_id=_required_text(value["surface_id"], "surface_id"),
        operation_id=_required_text(value["operation_id"], "operation_id"),
        arguments=value["arguments"],
        receiver_step_id=receiver,
    )


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _decode_observation_selector(value: Any) -> ObservationSelector:
    if not isinstance(value, dict) or set(value) != {"step_id", "field_path"}:
        raise ValueError("stored parity observation selector has an invalid shape")
    path = value["field_path"]
    if path is not None and not isinstance(path, str):
        raise ValueError("stored parity selector path is not text or null")
    return ObservationSelector(
        step_id=_required_text(value["step_id"], "step_id"), field_path=path
    )


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _decode_expected_observation(value: Any) -> ExpectedObservation:
    if not isinstance(value, dict) or set(value) != {"step_id", "value"}:
        raise ValueError("stored parity expected observation has an invalid shape")
    return ExpectedObservation(
        step_id=_required_text(value["step_id"], "step_id"), value=value["value"]
    )


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _required_text(value: Any, field: str) -> str:
    if not isinstance(value, str):
        raise ValueError(f"stored parity {field} is not text")
    return value


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def decode_compressed_payload(
    digest: bytes,
    raw_length: int,
    compression: str,
    stored: bytes,
    *,
    maximum_raw_length: int = 1_073_741_824,
) -> Any:
    """Verify and decode a compressed blob with a bounded expansion size."""

    if len(digest) != 32:
        raise ValueError("parity payload digest must be SHA-256")
    if raw_length < len(_MAGIC) or raw_length > maximum_raw_length:
        raise ValueError("parity payload raw length is outside the supported range")
    if compression == "none":
        raw = stored
    elif compression == "zlib":
        decoder = zlib.decompressobj()
        raw = decoder.decompress(stored, raw_length + 1)
        if len(raw) <= raw_length:
            raw += decoder.flush(raw_length + 1 - len(raw))
        if not decoder.eof or decoder.unused_data or decoder.unconsumed_tail:
            raise ValueError("parity payload has invalid compressed framing")
    else:
        raise ValueError(f"unknown parity payload compression: {compression}")
    if len(raw) != raw_length or hashlib.sha256(raw).digest() != digest:
        raise ValueError("parity payload failed length or SHA-256 verification")
    return decode_payload(raw)
