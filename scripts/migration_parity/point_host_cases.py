"""Focused Point host-protocol and native scalar contract probes."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/point-sequence-protocol; parity=pass@2027-01-02/native-arm64-point-host; benchmark=n/a
def point_host_cases(image_type):
    """Capture Point's mode validation and numeric protocol ordering."""
    events = []

    class ModeValue:
        def __ne__(self, other):
            events.append(["ne", other])
            return True

    class Sample:
        def __round__(self):
            events.append(["round"])
            return 7

    class StringMode(str):
        pass

    class UnroundedMode(str):
        def __ne__(self, other):
            events.append(["ne", other])
            return False

    class LutEvents:
        def __len__(self):
            events.append(["len"])
            return super().__len__()

        def __iter__(self):
            events.append(["iter"])
            return super().__iter__()

        def __getitem__(self, index):
            events.append(["get", index])
            return super().__getitem__(index)

    class ListLut(LutEvents, list):
        pass

    class TupleLut(LutEvents, tuple):
        pass

    results = []
    for sequence_type in (ListLut, TupleLut):
        for mode in ("F", "L", None):
            events.clear()
            try:
                output = image_type.new("L", (1, 1), 7).point(sequence_type(range(256)), mode)
                result = ["ok", output.mode, output.tobytes().hex()]
            except (TypeError, ValueError, OverflowError) as error:
                result = [type(error).__name__, str(error)]
            results.append([sequence_type.__name__, mode, result, list(events)])

    for mode in (1, False, [], {}, b"RGB", ModeValue(), StringMode("L"), "unknown", "F"):
        events.clear()
        try:
            output = image_type.new("L", (1, 1), 0).point([Sample()] * 256, mode)
            result = ["ok", output.mode, output.tobytes().hex()]
        except (TypeError, ValueError) as error:
            result = [type(error).__name__, str(error)]
        results.append([type(mode).__name__, result, list(events)])
    for source, mode, length in (("L", "RGB", 768), ("RGB", "RGB", 768),
                                 ("L", "L", 256), ("I", "L", 65536)):
        events.clear()
        try:
            output = image_type.new(source, (1, 1), 0).point([1.5] * length, UnroundedMode(mode))
            output.load()
            result = ["ok", output.mode]
        except (TypeError, ValueError, OverflowError) as error:
            result = [type(error).__name__, str(error)]
        results.append([source, mode, length, result, list(events)])
    # Length is checked before converting rounded Python integers to C long.
    for source, mode, length in (
        ("L", None, 1), ("L", None, 256), ("L", "RGB", 256),
        ("L", "RGB", 768), ("RGB", None, 256), ("RGB", None, 768),
        ("RGB", "L", 256), ("RGBA", "RGB", 768),
        ("I", "L", 256), ("I", None, 256), ("I;16", "L", 256),
        ("LA", None, 512), ("L", "I", 256),
    ):
        try:
            output = image_type.new(source, (1, 1), 0).point([10**100] * length, mode)
            output.load()
            result = ["ok", output.mode]
        except (TypeError, ValueError, OverflowError) as error:
            result = [type(error).__name__, str(error)]
        results.append([source, mode, length, result])
    for source in ("I", "F", "I;16"):
        for name, callback in (("multiply", lambda x: x * x),
                               ("divide", lambda x: x / x),
                               ("reverse-divide", lambda x: 1 / x),
                               ("power", lambda x: x ** 2),
                               ("float", lambda x: float(x))):
            try:
                output = image_type.new(source, (1, 1), 0).point(callback)
                output.load()
                result = ["ok", output.mode]
            except (TypeError, ValueError, ZeroDivisionError) as error:
                result = [type(error).__name__, str(error)]
            results.append([source, name, result])
    # I;16 affine Point narrows through a signed intermediate before u16.
    image = image_type.frombytes("I;16", (8, 1),
                                 bytes.fromhex("000001000200ff00ff7f0080feffffff"))
    for scale, offset in ((1, -1), (2, 3), (-1, 0), (0.5, -0.5), (3.25, 100000)):
        output = image.point(lambda _: image_type.ImagePointTransform(scale, offset))
        results.append(["I;16", scale, offset, output.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-01/point-host-oracle; parity=pending; benchmark=n/a
def point_host_oracle_cases():
    """Capture mode and numeric protocol behavior from pinned Pillow."""
    program = (inspect.getsource(point_host_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(point_host_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/point-host-probe; parity=pending; benchmark=n/a
def probe_point_host(image_type, selector, expected):
    """Compare host conversion errors and callback order without pixel dispatch."""
    actual = point_host_cases(image_type)
    if actual != expected:
        raise RuntimeError(f"{selector} Point host protocol differs: "
                           f"{[(a[:2], b[:2]) for a, b in zip(actual, expected) if a != b]}")
    # NO_PILLOW_SUPPORT: endian-specific affine Point is a Rust extension.
    import struct
    samples = (0, 1, 255, 32768, 65535)
    expected_samples = tuple((2 * value - 3) & 65535 for value in samples)
    for mode, endian in (("I;16L", "<"), ("I;16B", ">"), ("I;16N", "=")):
        fmt = endian + "5H"
        image = image_type.frombytes(mode, (5, 1), struct.pack(fmt, *samples))
        output = image.point(lambda value: 2 * value - 3)
        if output.mode != mode or output.tobytes() != struct.pack(fmt, *expected_samples):
            raise RuntimeError(f"{selector} {mode} affine Point output differs")
