"""Generated parity inputs for native projection operations."""

from __future__ import annotations

import base64
import hashlib
import sys
from typing import Any, Callable


def getprojection_cmyk_parity_cases(
    surface_id: str, *, literal: Callable[[Any], Any], binding: Callable[[str], Any]
) -> list[dict[str, Any]]:
    """Cover native CMYK band scans, including a material-size benchmark input."""
    if surface_id != "PIL.Image.Image":
        return []

    cases: list[dict[str, Any]] = []
    for channel, name in enumerate(("cyan", "magenta", "yellow", "black")):
        color = [0, 0, 0, 0]
        color[channel] = 1
        cases.append(
            {
                "case_id": f"{surface_id}.getprojection.nuanced.cmyk-{name}-only",
                "surface": surface_id,
                "operation": "getprojection",
                "covers": [f"{surface_id}.getprojection.behavior.default"],
                "assets": [],
                "steps": [
                    {
                        "step_id": "image",
                        "surface": "PIL.Image",
                        "operation": "new",
                        "receiver": None,
                        "arguments": {
                            "mode": literal("CMYK"),
                            "size": literal([4, 5]),
                            "color": literal([0, 0, 0, 0]),
                        },
                    },
                    {
                        "step_id": "channel-pixel",
                        "surface": "PIL.Image.Image",
                        "operation": "putpixel",
                        "receiver": binding("image"),
                        "arguments": {
                            "xy": literal([2, 3]),
                            "value": literal(color),
                        },
                    },
                    {
                        "step_id": "call",
                        "surface": surface_id,
                        "operation": "getprojection",
                        "receiver": binding("image"),
                        "arguments": {},
                    },
                ],
                "observations": ["call"],
            }
        )

    cases.append(
        {
            "case_id": f"{surface_id}.getprojection.nuanced.material-cmyk-1024x768",
            "surface": surface_id,
            "operation": "getprojection",
            "covers": [f"{surface_id}.getprojection.behavior.default"],
            "assets": [],
            "steps": [
                {
                    "step_id": "image",
                    "surface": "PIL.Image",
                    "operation": "new",
                    "receiver": None,
                    "arguments": {
                        "mode": literal("CMYK"),
                        "size": literal([1024, 768]),
                        "color": literal([17, 83, 149, 211]),
                    },
                },
                {
                    "step_id": "call",
                    "surface": surface_id,
                    "operation": "getprojection",
                    "receiver": binding("image"),
                    "arguments": {},
                },
            ],
            "observations": ["call"],
        }
    )

    sparse_steps = [
        {
            "step_id": "image",
            "surface": "PIL.Image",
            "operation": "new",
            "receiver": None,
            "arguments": {
                "mode": literal("CMYK"),
                "size": literal([1024, 768]),
                "color": literal([0, 0, 0, 0]),
            },
        }
    ]
    for index, (xy, value) in enumerate(
        (
            ([0, 0], [1, 0, 0, 0]),
            ([400, 100], [0, 1, 0, 0]),
            ([1023, 767], [0, 0, 0, 1]),
        )
    ):
        sparse_steps.append(
            {
                "step_id": f"pixel-{index}",
                "surface": "PIL.Image.Image",
                "operation": "putpixel",
                "receiver": binding("image"),
                "arguments": {"xy": literal(xy), "value": literal(value)},
            }
        )
    sparse_steps.append(
        {
            "step_id": "call",
            "surface": surface_id,
            "operation": "getprojection",
            "receiver": binding("image"),
            "arguments": {},
        }
    )
    cases.append(
        {
            "case_id": f"{surface_id}.getprojection.nuanced.sparse-cmyk-1024x768",
            "surface": surface_id,
            "operation": "getprojection",
            "covers": [f"{surface_id}.getprojection.behavior.default"],
            "assets": [],
            "steps": sparse_steps,
            "observations": ["call"],
        }
    )
    return cases


def getprojection_hidden_lane_parity_cases(
    surface_id: str,
    *,
    literal: Callable[[Any], Any],
    binding: Callable[[str], Any],
    asset_value: Callable[[str], Any],
) -> list[dict[str, Any]]:
    """Cover Pillow's physical padding lanes in two-band projection modes."""
    target = "PIL.Image.Image"
    if surface_id != target:
        return []

    cases = []
    for mode, slug in (("LA", "la"), ("La", "premultiplied-la"), ("PA", "pa")):
        case_id = f"{target}.getprojection.nuanced.{slug}-hidden-lane-nonzero"
        destination_asset = f"getprojection-{slug}-destination"
        source_asset = f"getprojection-{slug}-source-rgba"
        cases.append(
            {
                "case_id": case_id,
                "surface": target,
                "operation": "getprojection",
                "covers": [f"{target}.getprojection.behavior.default"],
                "assets": [
                    {
                        "id": destination_asset,
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(bytes((0, 0))).decode("ascii"),
                        "sha256": hashlib.sha256(bytes((0, 0))).hexdigest(),
                        "media_type": "application/octet-stream",
                    },
                    {
                        "id": source_asset,
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(bytes((0, 0, 0, 7))).decode("ascii"),
                        "sha256": hashlib.sha256(bytes((0, 0, 0, 7))).hexdigest(),
                        "media_type": "application/octet-stream",
                    },
                ],
                "steps": [
                    {
                        "step_id": "destination",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": literal(mode),
                            "size": literal([1, 1]),
                            "data": asset_value(destination_asset),
                        },
                    },
                    {
                        "step_id": "source",
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": literal("RGBA"),
                            "size": literal([1, 1]),
                            "data": asset_value(source_asset),
                        },
                    },
                    {
                        "step_id": "paste",
                        "surface": target,
                        "operation": "paste",
                        "receiver": binding("destination"),
                        "arguments": {
                            "im": literal(
                                {
                                    "protocol": "paste-convert-override",
                                    "image_step_id": "source",
                                }
                            ),
                            "box": literal([0, 0]),
                        },
                    },
                    {
                        "step_id": "projection",
                        "surface": target,
                        "operation": "getprojection",
                        "receiver": binding("destination"),
                        "arguments": {},
                    },
                ],
                "observations": ["projection"],
            }
        )
    return cases


def getprojection_i16_prefix_parity_cases(
    surface_id: str,
    *,
    literal: Callable[[Any], Any],
    binding: Callable[[str], Any],
    asset_value: Callable[[str], Any],
) -> list[dict[str, Any]]:
    """Cover Pillow's row-byte prefix for all four typed I;16 identities."""
    target = "PIL.Image.Image"
    if surface_id != target:
        return []

    cases = []
    samples = (0x0100, 0, 0, 0, 0, 1)
    modes = (
        ("I;16", "i16", sys.byteorder),
        ("I;16L", "i16l", "little"),
        ("I;16B", "i16b", "big"),
        ("I;16N", "i16n", sys.byteorder),
    )
    for mode, slug, byteorder in modes:
        payload = b"".join(sample.to_bytes(2, byteorder) for sample in samples)
        asset_id = f"getprojection-{slug}-byte-prefix"
        cases.append(
            {
                "case_id": f"{target}.getprojection.nuanced.{slug}-byte-prefix",
                "surface": target,
                "operation": "getprojection",
                "covers": [
                    f"{target}.getprojection.behavior.default",
                    f"{target}.getprojection.mode.{slug}",
                ],
                "assets": [
                    {
                        "id": asset_id,
                        "kind": "inline",
                        "encoding": "base64",
                        "data": base64.b64encode(payload).decode("ascii"),
                        "sha256": hashlib.sha256(payload).hexdigest(),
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
                            "mode": literal(mode),
                            "size": literal([3, 2]),
                            "data": asset_value(asset_id),
                        },
                    },
                    {
                        "step_id": "projection",
                        "surface": target,
                        "operation": "getprojection",
                        "receiver": binding("image"),
                        "arguments": {},
                    },
                ],
                "observations": ["projection"],
            }
        )
    return cases


def getprojection_avx512f_tail_vertical_cases(
    surface_id: str,
    *,
    literal: Callable[[Any], Any],
    binding: Callable[[str], Any],
) -> list[dict[str, Any]]:
    """Keep a repeated AVX-512F scalar-tail column visible on every row axis."""
    target = "PIL.Image.Image"
    if surface_id != target:
        return []

    image = {
        "step_id": "image",
        "surface": "PIL.Image",
        "operation": "new",
        "receiver": None,
        "arguments": {
            "mode": literal("RGBA"),
            "size": literal([17, 2]),
            "color": literal((0, 0, 0, 0)),
        },
    }
    cases = [image]
    for y in range(2):
        cases.append(
            {
                "step_id": f"tail-pixel-row-{y}",
                "surface": target,
                "operation": "putpixel",
                "receiver": binding("image"),
                "arguments": {
                    "xy": literal([16, y]),
                    "value": literal((1, 0, 0, 0)),
                },
            }
        )
    cases.append(
        {
            "step_id": "projection",
            "surface": target,
            "operation": "getprojection",
            "receiver": binding("image"),
            "arguments": {},
        }
    )
    return [
        {
            "case_id": f"{target}.getprojection.nuanced.avx512f-tail-repeated-column",
            "surface": target,
            "operation": "getprojection",
            "covers": [
                f"{target}.getprojection.behavior.default",
                f"{target}.getprojection.mode.rgba",
                f"{target}.getprojection.nuanced.avx512f-tail-repeated-column",
            ],
            "assets": [],
            "steps": cases,
            "observations": ["projection"],
        }
    ]
