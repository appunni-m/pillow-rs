"""Check random effects in fresh processes with the native default RNG stream."""

import inspect
import json
import os
from pathlib import Path
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/effects-stream; parity=pending; benchmark=n/a
def effect_cases(image_type, core=None, selector="oracle", native_u16=False):
    """Capture ordered noise and spread outputs and their strategy receipts."""
    import hashlib
    import struct

    results = []

    def observe(operation, mode, arguments, action):
        if core is not None:
            core.take_pipeline_telemetry()
        try:
            image = action()
            palette = image.getpalette() if image.mode in ("P", "PA") else None
            result = ["ok", image.mode, list(image.size),
                      hashlib.sha256(image.tobytes()).hexdigest(),
                      hashlib.sha256(bytes(palette)).hexdigest() if palette else None]
        except (ValueError, TypeError, OverflowError, OSError) as error:
            result = [type(error).__name__, str(error)]
        if core is not None:
            receipt = core.take_pipeline_telemetry() or {}
            if result[0] == "ok":
                selections = [selection for item in receipt.get("operation_telemetry", ())
                              if item.get("operation") == operation
                              for selection in item.get("strategy_selections", ())]
                if len(selections) != 1 or selections[0].get("mode") != mode:
                    raise RuntimeError(f"{selector} {operation}/{mode}/{arguments} omitted selection")
        results.append([operation, mode, arguments, result])

    for size, sigma in (((7, 3), 10.0), ((8, 2), 0.0), ((17, 2), 120.0),
                        ((5, 5), -25.0), ((33, 3), 0.1), ((1, 1), 255.0)):
        observe("EffectNoise", "L", [size, sigma],
                lambda: image_type.effect_noise(size, sigma))

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    for mode, bands in modes.items():
        for size in ((1, 1), (7, 3), (17, 2)):
            count = size[0] * size[1] * bands
            if mode == "F":
                raw = struct.pack("<" + "f" * count, *((i * 17 - 100) / 7 for i in range(count)))
            else:
                raw = bytes((i * 37 + 11) & 255 for i in range(count))
            image = image_type.frombytes(mode, size, raw)
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
            for distance in (0, 1, 2, 3, 8):
                def spread():
                    if native_u16 and mode.startswith("I;16"):
                        # TODO(pillow-rs#3ptb): confirm the 16-bit Spread contract.
                        # Pillow 13 writes only width bytes per 16-bit row.
                        # Its I-mode spread supplies the same relocation decisions
                        # for the existing native whole-sample Rust extension.
                        # This checks that extension independently of Pillow's
                        # undefined 16-bit output.
                        samples = [int.from_bytes(raw[i:i + 2], "little")
                                   for i in range(0, len(raw), 2)]
                        carrier = image_type.new("I", size)
                        carrier.putdata(samples)
                        output = carrier.effect_spread(distance)
                        values = struct.unpack("<" + "i" * (count // 2), output.tobytes())
                        data = b"".join(value.to_bytes(2, "little") for value in values)
                        return image_type.frombytes(mode, size, data)
                    return image.effect_spread(distance)

                observe("EffectSpread", mode, [size, distance],
                        spread)
    return results


# VERIFY: source=reviewed@2027-01-02/effects-process; parity=pending; benchmark=n/a
def probe_effects_public(selector):
    """Compare fresh oracle and target processes without resetting either RNG."""
    source = inspect.getsource(effect_cases)
    oracle = source + "\nimport json\nfrom PIL import Image\nprint(json.dumps(effect_cases(Image, native_u16=True)))"
    target = source + """
import json, os
from PIL import Image
from pillow_rs import _core
from scripts.migration_parity.cpu_strategy_receipts import AuditedCpuReceipts
selector = os.environ["EFFECT_SELECTOR"]
_core._set_migration_target_architecture(selector)
_core.set_pipeline_telemetry(True)
print(json.dumps(effect_cases(Image, AuditedCpuReceipts(_core, selector), selector)))
"""
    expected = json.loads(subprocess.run([sys.executable, "-I", "-c", oracle],
                                         capture_output=True, text=True, check=True).stdout)
    root = Path(__file__).resolve().parents[2]
    python_path = os.pathsep.join((str(root / "pillow-rs-py" / "python"), str(root)))
    actual = json.loads(subprocess.run([sys.executable, "-c", target],
                                       env=dict(os.environ, EFFECT_SELECTOR=selector,
                                                PYTHONPATH=python_path),
                                       capture_output=True, text=True, check=True).stdout)
    failures = [(a[:3], a[3][:2], b[3][:2]) for a, b in zip(actual, expected, strict=True)
                if a != b]
    if failures:
        raise RuntimeError(f"{selector} random effects differ in {len(failures)} cases: {failures[:8]}")
