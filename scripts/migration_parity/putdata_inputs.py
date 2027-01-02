"""Mode-aligned public PutData cases for the AVX-512F byte-prefix guard."""

from __future__ import annotations

from typing import Any

_PILLOW_MODES: tuple[tuple[str, int, int], ...] = (
    ("1", 1, 1),
    ("L", 1, 1),
    ("LA", 2, 2),
    ("La", 2, 2),
    ("P", 1, 1),
    ("PA", 2, 2),
    ("RGB", 3, 3),
    ("RGBA", 4, 4),
    ("RGBa", 4, 4),
    ("RGBX", 4, 4),
    ("CMYK", 4, 4),
    ("YCbCr", 3, 3),
    ("LAB", 3, 3),
    ("HSV", 3, 3),
    ("I", 1, 4),
    ("F", 1, 4),
)

_MODE_IDS = {"La": "la-premultiplied", "RGBa": "rgba-premultiplied"}


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _mode_id(mode: str) -> str:
    return _MODE_IDS.get(mode, mode.lower())


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def _prefix_lengths(bytes_per_pixel: int) -> tuple[int, int, int, int]:
    below = (64 - 1) // bytes_per_pixel * bytes_per_pixel
    first_eligible = (64 + bytes_per_pixel - 1) // bytes_per_pixel * bytes_per_pixel
    return 0, below, first_eligible, first_eligible + bytes_per_pixel


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _pixel_value(mode: str, channels: int, index: int) -> Any:
    if mode == "1":
        return index & 1
    if mode == "I":
        return index * 7919 - 300_000
    if mode == "F":
        return (index - 19) * 0.375
    if channels == 1:
        return (index * 73 + 29) & 0xFF
    return [
        (index * 31 + channel * 67 + 23) & 0xFF
        for channel in range(channels)
    ]


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def putdata_avx512f_boundary_cases(surface_id: str) -> list[dict[str, Any]]:
    """Exercise empty and 64-byte PutData prefixes for each native mode layout."""

    if surface_id != "PIL.Image.Image":
        return []

    cases: list[dict[str, Any]] = []
    for mode, channels, bytes_per_pixel in _PILLOW_MODES:
        mode_id = _mode_id(mode)
        for prefix_bytes in _prefix_lengths(bytes_per_pixel):
            replaced_pixels = prefix_bytes // bytes_per_pixel
            values = [
                _pixel_value(mode, channels, index)
                for index in range(replaced_pixels)
            ]
            case_id = (
                f"{surface_id}.putdata.avx512f-prefix.{mode_id}."
                f"{prefix_bytes}-bytes"
            )
            cases.append(
                {
                    "case_id": case_id,
                    "surface": surface_id,
                    "operation": "putdata",
                    "covers": [
                        "PIL.Image.Image.putdata.behavior.default",
                        f"PIL.Image.Image.putdata.mode.{mode_id}",
                    ],
                    "assets": [],
                    "steps": [
                        {
                            "step_id": "setup-image",
                            "surface": "PIL.Image",
                            "operation": "new",
                            "receiver": None,
                            "arguments": {
                                "mode": {"kind": "literal", "value": mode},
                                "size": {
                                    "kind": "literal",
                                    "value": [replaced_pixels + 1, 1],
                                },
                                "color": {"kind": "literal", "value": 0},
                            },
                        },
                        {
                            "step_id": "call",
                            "surface": surface_id,
                            "operation": "putdata",
                            "receiver": {"kind": "binding", "step_id": "setup-image"},
                            "arguments": {
                                "data": {
                                    "kind": "literal",
                                    "value": {"protocol": "list", "items": values},
                                }
                            },
                        },
                        {
                            "step_id": "observe-receiver",
                            "surface": "PIL.Image.Image",
                            "operation": "tobytes",
                            "receiver": {"kind": "binding", "step_id": "setup-image"},
                            "arguments": {},
                        },
                    ],
                    "observations": ["call", "observe-receiver"],
                }
            )
    return cases
