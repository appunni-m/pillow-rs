"""Focused public Transform comparisons for native CPU strategies."""

from __future__ import annotations

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-01/transform-contract; parity=pending; benchmark=n/a
def transform_cases(image_type, core=None, selector="oracle"):
    """Capture public Transform pixels, palettes, metadata, and errors."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    methods = (
        ("affine", (1, 0.125, -0.5, -0.25, 1, 0.75)),
        ("perspective", (1, 0.125, -0.5, -0.25, 1, 0.75, 0.0125, -0.025)),
        ("quad", (0, 0, 1, 6, 8, 5, 7, 0)),
        ("mesh", [((1, 1, 6, 5), (0, 0, 1, 6, 8, 5, 7, 0))]),
        ("empty_mesh", []),
    )
    results = []
    for mode in modes:
        if mode.startswith("I;16"):
            raw = bytes((i * 37 + 11) % 256 for i in range(9 * 7 * 2))
            image = image_type.frombytes(mode, (9, 7), raw)
        else:
            image = image_type.new(mode, (9, 7))
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
            for y in range(7):
                for x in range(9):
                    value = (x * 17 + y * 31 + 11) % 256
                    if mode in ("LA", "La", "PA"):
                        value = (value, 255 - value)
                    elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (value, (value + 23) % 256, (value + 47) % 256)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (value, (value + 23) % 256, (value + 47) % 256, 255 - value)
                    image.putpixel((x, y), value)
        image.info["transform_guard"] = "preserved"
        for method, data in methods:
            native_method = getattr(image_type.Transform, "MESH" if method == "empty_mesh"
                                    else method.upper())
            for size in ((8, 6), (0, 3), (4, 0)):
                for resample in (0, 2, 3):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        output = image.transform(size, native_method, data, resample)
                        palette = output.getpalette()
                        result = ["ok", output.mode, list(output.size),
                                  hashlib.sha256(output.tobytes()).hexdigest(),
                                  hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                                  output.info.get("transform_guard")]
                    except (ValueError, TypeError, OverflowError, ZeroDivisionError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        operations = [item for item in receipt.get("operation_telemetry", [])
                                      if item.get("operation") == "Transform"]
                        if (result[0] == "ok" and size == (8, 6) and method != "empty_mesh"
                                and not (mode in ("LA", "RGBA") and resample != 0)):
                            if not operations:
                                raise RuntimeError(f"{selector} Transform {mode}/{method} omitted its strategy")
                    results.append([mode, method, size, resample, result])
    return results


# VERIFY: source=reviewed@2027-01-01/transform-probe; parity=pending; benchmark=n/a
def probe_transform(image_type, core, selector, expected):
    """Compare public Transform output and faults with the pinned oracle."""
    failures = [(actual[:4], actual[4][:2], reference[4][:2])
                for actual, reference in zip(transform_cases(image_type, core, selector),
                                             expected, strict=True)
                if json.dumps(actual) != json.dumps(reference)]
    if failures:
        raise RuntimeError(f"{selector} Transform differs in {len(failures)} cases: {failures[:12]}")


# VERIFY: source=reviewed@2027-01-01/transform-oracle; parity=pending; benchmark=n/a
def transform_oracle_cases():
    """Capture Transform results in the isolated Pillow process."""
    program = (inspect.getsource(transform_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transform_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)
