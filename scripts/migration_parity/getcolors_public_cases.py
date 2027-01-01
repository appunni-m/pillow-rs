"""Compare scalar GetColors table strategies with Pillow on boundary workloads."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/getcolors-scalar-matrix; parity=pending; benchmark=n/a
def getcolors_scalar_cases(image_type, core=None):
    """Capture ordered color counts and exact scalar bits across table sizes."""
    import hashlib
    import random
    import struct

    results = []
    for mode in ("I", "F"):
        for size in (1, 15, 16, 17, 255, 256, 4095, 4096, 4097):
            for pattern in range(5):
                random_values = random.Random(157 + pattern)
                if mode == "I":
                    samples = [
                        random_values.randrange(-128, 128) if pattern == 0 else
                        index % 13 - 6 if pattern == 1 else
                        index % 65536 - 32768 if pattern == 2 else
                        (0 if index % 100 else 1000000) if pattern == 3 else
                        random_values.randrange(-2**31, 2**31)
                        for index in range(size)
                    ]
                    raw = struct.pack(f"={size}i", *samples)
                else:
                    bits = [
                        random_values.randrange(0x3F000000, 0x40800000) if pattern == 0 else
                        (0, 0x80000000, 0x7FC00001, 0xFFC00001)[index % 4] if pattern == 1 else
                        struct.unpack("=I", struct.pack("=f", float(index - 2048)))[0]
                        if pattern == 2 else
                        (0x3F800000 if index % 100 else 0x7F800000) if pattern == 3 else
                        random_values.randrange(0x7F800000)
                        for index in range(size)
                    ]
                    raw = struct.pack(f"={size}I", *bits)
                image = image_type.frombytes(mode, (size, 1), raw)
                for limit in (0, 1, 2, 4, 16, 256, 65536):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    colors = image.getcolors(limit)
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        selections = [
                            selection
                            for operation in receipt.get("operation_telemetry", ())
                            if operation.get("operation") == "GetColors"
                            for selection in operation.get("strategy_selections", ())
                        ]
                        if len(selections) != 1 or selections[0].get("mode") != mode:
                            raise RuntimeError(f"{mode} GetColors omitted its CPU strategy")
                    if colors is None:
                        digest = None
                    else:
                        value_format = "=i" if mode == "I" else "=f"
                        data = b"".join(struct.pack("=I", count) + struct.pack(value_format, value)
                                        for count, value in colors)
                        digest = hashlib.sha256(data).hexdigest()
                    results.append([mode, size, pattern, limit, digest])
    return results


# VERIFY: source=reviewed@2027-01-02/getcolors-scalar-oracle; parity=pending; benchmark=n/a
def getcolors_scalar_oracle():
    """Evaluate the identical inputs in an isolated Pillow process."""
    program = (inspect.getsource(getcolors_scalar_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(getcolors_scalar_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/getcolors-scalar-probe; parity=pending; benchmark=n/a
def probe_getcolors_scalar(image_type, core, selector, expected):
    """Check scalar GetColors output and ordering against the live oracle."""
    actual = getcolors_scalar_cases(image_type, core)
    for observed, reference in zip(actual, expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} GetColors differs at {observed[:4]} "
                               f"with digest {observed[4]} instead of {reference[4]}")
