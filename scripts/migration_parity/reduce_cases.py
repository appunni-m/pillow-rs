"""Focused public Reduce comparisons for native CPU strategies."""

from __future__ import annotations

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/reduce-large-fallback; parity=pass@2027-01-02/native-arm64-reduce; benchmark=n/a
def reduce_cases(image_type, core=None, selector="oracle"):
    """Capture native samples, palette state, and errors at reduction boundaries."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F")
    factors = (1, 2, (2, 3), (3, 2), (4, 4), (1, 3), (3, 1), 0, -1)
    results = []
    for mode in modes:
        image = image_type.new(mode, (67, 9))
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
        for y in range(9):
            for x in range(67):
                value = (x * 37 + y * 19 + 11) % 256
                if mode in ("LA", "La", "PA"):
                    value = (value, 255 - value)
                elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                    value = (value, (value + 23) % 256, (value + 47) % 256)
                elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                    value = (value, (value + 23) % 256, (value + 47) % 256, 255 - value)
                elif mode == "I":
                    value = (value - 128) * 100003
                elif mode == "F":
                    value = (value - 128) / 31
                image.putpixel((x, y), value)
        image.info["reduce_guard"] = "preserved"
        for box in (None, (1, 1, 66, 8), (0, 0, 64, 8), (3, 2, 4, 3)):
            for factor in factors:
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    output = image.reduce(factor, box)
                    pixels = output.tobytes()
                    palette = output.getpalette()
                    result = ["ok", output.mode, list(output.size),
                              hashlib.sha256(pixels).hexdigest(),
                              hashlib.sha256(bytes(palette)).hexdigest() if palette is not None else None,
                              output.info.get("reduce_guard")]
                except (ValueError, TypeError, OverflowError, ZeroDivisionError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    if result[0] == "ok" and factor == 2 and mode not in ("LA", "RGBA"):
                        operations = [item for item in receipt.get("operation_telemetry", [])
                                      if item.get("operation") == "Reduce"]
                        if (len(operations) != 1 or not operations[0].get("strategy_selections")
                                or operations[0]["strategy_selections"][0]["mode"] != mode):
                            raise RuntimeError(f"{selector} Reduce {mode} omitted its strategy")
                results.append([mode, box, factor, result])
    # The reciprocal becomes zero above 2^24 samples. This also exercises
    # the vector guard's serial fallback without retaining a large fixture.
    if core is not None:
        core.take_pipeline_telemetry()
    image = image_type.new("L", (4097, 4096), 1)
    output = image.reduce((4097, 4096))
    result = ["ok", output.mode, list(output.size), output.tobytes().hex()]
    if core is not None:
        receipt = core.take_pipeline_telemetry() or {}
        selections = [selection for operation in receipt.get("operation_telemetry", [])
                      if operation.get("operation") == "Reduce"
                      for selection in operation.get("strategy_selections", [])]
        if (len(selections) != 1 or selections[0].get("mode") != "L"
                or selections[0].get("architecture") != "default"
                or selections[0].get("requested_architecture") != selector
                or (selector != "default" and not selections[0].get("fallback"))):
            raise RuntimeError(f"{selector} Reduce large-block fallback omitted its receipt")
    results.append(["L", None, [4097, 4096], result])
    return results


# VERIFY: source=reviewed@2027-01-01/reduce-oracle; parity=pending; benchmark=n/a
def reduce_oracle_cases():
    """Capture public Reduce results from isolated Pillow."""
    program = (inspect.getsource(reduce_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(reduce_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/reduce-probe; parity=pending; benchmark=n/a
def probe_reduce(image_type, core, selector, expected):
    """Compare public Reduce outputs and faults with the pinned oracle."""
    failures = [(actual[:3], actual[3], reference[3])
                for actual, reference in zip(reduce_cases(image_type, core, selector),
                                             expected, strict=True)
                if json.dumps(actual) != json.dumps(reference)]
    if failures:
        raise RuntimeError(f"{selector} Reduce differs in {len(failures)} cases: {failures[:8]}")
