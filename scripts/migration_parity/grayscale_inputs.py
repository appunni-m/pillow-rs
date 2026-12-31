"""Generated exhaustive RGB-domain parity inputs for grayscale conversion."""

from __future__ import annotations

import hashlib
from pathlib import Path
from typing import Any, Callable


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def rgb_domain_cases(
    surface_id: str,
    *,
    assets_root: Path,
    binding: Callable[[str], dict[str, str]],
    literal: Callable[[Any], dict[str, Any]],
    asset_value: Callable[[str], dict[str, str]],
    write_asset: Callable[[bytes, Path], tuple[str, str]],
) -> list[dict[str, Any]]:
    """Cover all 16,777,216 RGB triples in 256 materialized input cases."""

    if surface_id != "PIL.ImageOps":
        return []

    width = height = 256
    blue_values = bytes(range(width))
    cases = []
    for red in range(width):
        row = bytearray(width * 3)
        row[0::3] = bytes((red,)) * width
        row[2::3] = blue_values
        raw = bytearray()
        for green in range(height):
            row[1::3] = bytes((green,)) * width
            raw.extend(row)
        content = bytes(raw)
        asset_id = f"rgb-domain-red-{red:03d}"
        relative, digest = write_asset(content, assets_root)
        image_step = "source"
        grayscale_step = "grayscale"
        cases.append(
            {
                "case_id": (
                    f"{surface_id}.grayscale.nuanced.rgb-domain-red-{red:03d}"
                ),
                "surface": surface_id,
                "operation": "grayscale",
                "covers": [f"{surface_id}.grayscale.behavior.default"],
                "assets": [
                    {
                        "id": asset_id,
                        "kind": "ref_bytes",
                        "path": relative,
                        "sha256": digest,
                        "media_type": "application/octet-stream",
                    }
                ],
                "steps": [
                    {
                        "step_id": image_step,
                        "surface": "PIL.Image",
                        "operation": "frombytes",
                        "receiver": None,
                        "arguments": {
                            "mode": literal("RGB"),
                            "size": literal([width, height]),
                            "data": asset_value(asset_id),
                        },
                    },
                    {
                        "step_id": grayscale_step,
                        "surface": surface_id,
                        "operation": "grayscale",
                        "receiver": None,
                        "arguments": {"image": binding(image_step)},
                    },
                    {
                        "step_id": "materialize",
                        "surface": "PIL.Image.Image",
                        "operation": "tobytes",
                        "receiver": binding(grayscale_step),
                        "arguments": {},
                    },
                ],
                "observations": [grayscale_step, "materialize"],
            }
        )
    return cases
