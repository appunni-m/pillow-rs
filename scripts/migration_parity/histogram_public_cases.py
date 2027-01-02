"""Public Histogram and Entropy range parsing and mask precedence contracts."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/entropy-child-receipt; parity=pending; benchmark=n/a
def probe_entropy_children(image_type, core, selector):
    """Check executed Histogram children and the zero-fill Entropy shortcut."""
    import platform
    from scripts.migration_parity.target_output_contracts import DIRECT_STAT_MODES, _direct_stat_input

    baseline = "aarch64" if platform.machine().lower() in ("arm64", "aarch64") else "default"

    def check(image, mask, mode, expected):
        core.take_pipeline_telemetry()
        image.entropy(mask)
        receipt = core.take_pipeline_telemetry() or {}
        operations = [op for op in receipt.get("operation_telemetry", ())
                      if op.get("operation") == "Entropy"]
        selections = [selection for op in operations
                      for selection in op.get("strategy_selections", ())]
        if ([s["operation"] for s in selections] != expected
                or any(s["mode"] != mode for s in selections)):
            raise RuntimeError(f"{selector} {mode} Entropy omitted its executed child")
        if selections[-1]["architecture"] != baseline:
            raise RuntimeError(f"{selector} {mode} Entropy omitted its target baseline")

    for mode, _mode_id in DIRECT_STAT_MODES:
        size, raw = _direct_stat_input(mode)
        image = image_type.frombytes(mode, size, raw)
        masks = (None,) if mode in ("I", "F") else (
            None, image_type.new("L", size, 1), image_type.new("L", size, 0))
        for mask in masks:
            check(image, mask, mode, ["Histogram", "Entropy"])
    for mode in ("RGB", "CMYK"):
        image = image_type.new(mode, (17, 3), 0)
        check(image, None, mode, ["Entropy"])
        check(image, image_type.new("L", image.size, 1), mode, ["Histogram", "Entropy"])
        image.putpixel((0, 0), (1, 2, 3) if mode == "RGB" else (1, 2, 3, 4))
        check(image, None, mode, ["Histogram", "Entropy"])


# VERIFY: source=reviewed@2027-01-02/histogram-public-ranges; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=n/a
def histogram_public_cases(image_type, core=None):
    """Capture public range errors, coercion and mask precedence."""
    import hashlib

    class Index:
        def __index__(self):
            return 2

    class Float:
        def __float__(self):
            return 2.0

    class Failing:
        def __index__(self):
            raise RuntimeError("index failed")

        def __float__(self):
            raise RuntimeError("float failed")

    ranges = (None, (), (0,), (0, 1, 2), [0, 1], "ab", 3, (0, 1),
              (0.0, 1.0), (1.5, 3.5), (2**40, 0), (-2**40, 0),
              (float("nan"), 1), (0, float("inf")), (0, float("nan")),
              (-float("inf"), 1), (-float("inf"), float("inf")), ("0", "1"), (None, 1),
              (Index(), 10), (Float(), 10), (Failing(), 10))
    results = []
    for mode in ("L", "I", "F", "I;16", "RGB"):
        image = image_type.new(mode, (3, 1))
        image.putpixel((1, 0), 2 if mode != "RGB" else (2, 3, 4))
        image.putpixel((2, 0), 7 if mode != "RGB" else (7, 8, 9))
        masks = (None, image_type.new("L", (3, 1), 255),
                 image_type.new("RGB", (3, 1)), image_type.new("L", (2, 1)))
        for mask_index, mask in enumerate(masks):
            for range_index, extrema in enumerate(ranges):
                for method in ("histogram", "entropy"):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        value = getattr(image, method)(mask=mask, extrema=extrema)
                        if method == "histogram":
                            value = hashlib.sha256(repr(value).encode()).hexdigest()
                        else:
                            value = repr(value)
                        result = ["ok", value]
                    except (ValueError, TypeError, OverflowError, RuntimeError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        core.take_pipeline_telemetry()
                    results.append([mode, mask_index, range_index, method, result])
    # Nonfinite samples exercise native float-to-bin behavior as well as
    # nonfinite explicit bounds. The isolated oracle runs on the same host.
    import struct
    values = (-float("inf"), -2.0, -0.0, 0.0, 1.0, 2.0, float("inf"), float("nan"))
    image = image_type.frombytes("F", (len(values), 1), struct.pack("=8f", *values))
    for extrema in ranges[7:16]:
        for method in ("histogram", "entropy"):
            try:
                value = getattr(image, method)(extrema=extrema)
                if method == "histogram":
                    value = hashlib.sha256(repr(value).encode()).hexdigest()
                else:
                    value = repr(value)
                result = ["ok", value]
            except (ValueError, TypeError, OverflowError, RuntimeError) as error:
                result = [type(error).__name__, str(error)]
            results.append(["F-nonfinite", repr(extrema), method, "unmasked", result])
            if core is not None:
                core.take_pipeline_telemetry()

    # Converted and copied two-band images can retain physical pixel lanes
    # that ordinary putpixel-created images do not exercise.
    source = image_type.frombytes("RGBA", (17, 5), bytes(
        (i * 37 + 17) % 256 for i in range(17 * 5 * 4)))
    for origin in ("L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
                   "CMYK", "YCbCr", "LAB", "HSV"):
        for mode in ("LA", "La", "PA"):
            for route in ("convert", "copy", "transpose", "resize", "paste"):
                try:
                    if origin in ("P", "PA"):
                        base = image_type.frombytes(origin, (17, 5), bytes(
                            (i * 37 + 17) % 256
                            for i in range(85 * (2 if origin == "PA" else 1))))
                        base.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
                    else:
                        base = source.convert(origin)
                    image = base.convert(mode)
                    if route == "copy":
                        image = image.copy()
                    elif route == "transpose":
                        image = image.transpose(image_type.Transpose.FLIP_LEFT_RIGHT)
                    elif route == "resize":
                        image = image.resize((17, 5), image_type.Resampling.BILINEAR)
                    elif route == "paste":
                        destination = image_type.new(mode, (17, 5))
                        destination.paste(image)
                        image = destination
                    for kind in ("all", "sparse", "none"):
                        mask = image_type.frombytes("L", (17, 5), bytes(
                            255 if kind == "all" or (kind == "sparse" and i % 3 == 0) else 0
                            for i in range(85)))
                        bins = image.histogram(mask)
                        results.append(["two-band", origin, mode, route, kind,
                                        hashlib.sha256(repr(bins).encode()).hexdigest()])
                        if core is not None:
                            core.take_pipeline_telemetry()
                except (ValueError, TypeError, RuntimeError, NotImplementedError) as error:
                    results.append(["two-band", origin, mode, route,
                                    type(error).__name__, str(error)])

    # Exercise entropy accumulation with multiple occupied bins and bands.
    import random
    import struct
    random_values = random.Random(71834)
    for mode, channels in (("L", 1), ("RGB", 3), ("RGBA", 4), ("CMYK", 4),
                           ("LA", 2), ("I", 4), ("F", 4)):
        for size in ((1, 1), (3, 7), (16, 16), (31, 17), (64, 33), (257, 4)):
            for palette in (2, 3, 7, 32, 256):
                pixels = size[0] * size[1]
                if mode in ("I", "F"):
                    fmt = "=i" if mode == "I" else "=f"
                    data = b"".join(struct.pack(fmt, random_values.randrange(palette))
                                    for _ in range(pixels))
                else:
                    data = bytes(random_values.randrange(palette)
                                 for _ in range(pixels * channels))
                image = image_type.frombytes(mode, size, data)
                mask = image_type.frombytes("L", size, bytes(
                    random_values.randrange(2) * 255 for _ in range(pixels)))
                for masked in (False, True):
                    try:
                        result = repr(image.entropy(mask if masked else None))
                    except (ValueError, TypeError, RuntimeError) as error:
                        result = type(error).__name__ + str(error)
                    results.append(["entropy-distribution", mode, list(size), palette, masked, result])
                    if core is not None:
                        core.take_pipeline_telemetry()

    class RangeImage(image_type.Image):
        def getextrema(self):
            calls.append("getextrema")
            if isinstance(answer, Exception):
                raise answer
            return answer

    for mode in ("I", "F", "L"):
        source = image_type.new(mode, (0, 1))
        image = RangeImage()
        image.__dict__.update(source.__dict__)
        for answer in (None, (0, 1), (), ValueError("range callback")):
            for masked in (False, True):
                for method in ("histogram", "entropy"):
                    calls = []
                    mask = image_type.new("L", (0, 1)) if masked else None
                    try:
                        value = getattr(image, method)(mask=mask)
                        result = ["ok", hashlib.sha256(repr(value).encode()).hexdigest()]
                    except (ValueError, TypeError, RuntimeError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        core.take_pipeline_telemetry()
                    results.append([mode, repr(answer), masked, method, result, calls])
    return results


# VERIFY: source=reviewed@2027-01-02/histogram-public-oracle; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=n/a
def histogram_public_oracle_cases():
    """Collect the matching results from the isolated Pillow oracle."""
    program = (inspect.getsource(histogram_public_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(histogram_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/histogram-public-probe; parity=pass@2027-01-02/native-arm64-histogram-ranges; benchmark=n/a
def probe_histogram_public(image_type, core, selector, expected):
    """Compare public range behavior and validate any emitted CPU receipts."""
    failures = [(actual[:4], actual[4:], reference[4:])
                for actual, reference in zip(histogram_public_cases(image_type, core),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} Histogram/Entropy ranges differ in "
                           f"{len(failures)} cases: {failures[:8]}")
