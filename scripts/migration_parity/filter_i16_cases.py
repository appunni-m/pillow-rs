"""Focused public I;16 Kernel comparisons with the pinned Pillow oracle."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-01/i16-filter-contract; parity=pending; benchmark=n/a
def filter_i16_cases(image_type, filters, core=None):
    """Exercise native 16-bit clipping, rounding, row order and borders."""
    import hashlib
    import struct

    results = []
    samples = (0, 1, 127, 128, 254, 255, 256, 257, 511, 512, 32767, 32768, 65534, 65535)
    for mode, endian in (("I;16", "<"), ("I;16L", "<"), ("I;16B", ">"), ("I;16N", "=")):
        for width, height in ((2, 3), (3, 3), (5, 5), (7, 8), (16, 9)):
            data = struct.pack(endian + str(width * height) + "H",
                               *(samples[(i * 7 + i // width * 3) % len(samples)]
                                 for i in range(width * height)))
            image = image_type.frombytes(mode, (width, height), data)
            for size in (3, 5):
                count = size * size
                identity = [0] * count
                identity[count // 2] = 1
                asymmetric = [((i * 7) % 11 - 5) / 4 for i in range(count)]
                for name, kernel, scale, offset in (
                    ("identity", identity, 1, 0),
                    ("half", identity, 2, 0),
                    ("positive", [1] * count, 3, 0.5),
                    ("negative", [-1] * count, 3, -100),
                    ("offset", [0] * count, 1, 255.5),
                    ("asymmetric", asymmetric, 2.5, 17.25),
                    ("zero-scale", identity, 0, 0),
                ):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        output = image.filter(filters.Kernel((size, size), kernel, scale, offset))
                        result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
                    except (ValueError, TypeError, ZeroDivisionError, OverflowError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        if result[0] == "ok" and width >= size and height >= size:
                            operations = [op for op in receipt.get("operation_telemetry", [])
                                          if op.get("operation") in ("Filter3x3", "Filter5x5")]
                            if not operations:
                                raise RuntimeError(f"{mode} {size}x{size} Kernel omitted its strategy")
                    results.append([mode, width, height, size, name, result])
    # Fractional coefficients expose architecture-dependent row contraction.
    # Keep a fixed set of inputs that distinguished fused and separate sums.
    import random

    random_source = random.Random(2381)
    selected = {12, 111, 138, 193, 263, 265, 273, 310, 336, 343, 392, 421, 487, 662}
    for size in (3, 5):
        for index in range(400):
            raw = struct.pack("<49H", *(random_source.randrange(65536) for _ in range(49)))
            kernel = [random_source.randrange(-1000, 1001) / random_source.choice((3, 7, 11, 19, 31, 100))
                      for _ in range(size * size)]
            scale = random_source.choice((1, 3, 7, 11, 19, 31, 100))
            offset = random_source.randrange(-1000, 1000) / 7
            if index + (400 if size == 5 else 0) not in selected:
                continue
            image = image_type.frombytes("I;16", (7, 7), raw)
            output = image.filter(filters.Kernel((size, size), kernel, scale, offset))
            results.append(["I;16", size, index, hashlib.sha256(output.tobytes()).hexdigest()])
    return results


# VERIFY: source=reviewed@2027-01-01/i16-filter-oracle; parity=pending; benchmark=n/a
def filter_i16_oracle_cases():
    """Collect the same public filter outputs in isolated Pillow."""
    program = (inspect.getsource(filter_i16_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(filter_i16_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/i16-filter-probe; parity=pending; benchmark=n/a
def probe_filter_i16(image_type, filters, core, selector, expected):
    """Compare exact mode, pixels and errors for each native filter case."""
    actual = filter_i16_cases(image_type, filters, core)
    for observed, reference in zip(actual, expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} I;16 Kernel differs for {observed[:-1]} "
                               f"with {observed[-1]} versus {reference[-1]}")
