"""Focused public integer Kernel comparisons with the pinned Pillow oracle."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/i16-filter-nonfinite; parity=pending; benchmark=n/a
def filter_i16_cases(image_type, filters, core=None):
    """Exercise native 16-bit clipping, rounding, row order and borders."""
    import hashlib
    import struct

    results = []
    u16_samples = (0, 1, 127, 128, 254, 255, 256, 257, 511, 512, 32767, 32768, 65534, 65535)
    i32_samples = (-2147483648, -100000, -1, 0, 1, 127, 255, 65535, 16777215,
                   16777216, 2147483520, 2147483647)
    for mode, endian, sample_type, samples in (
        ("I;16", "<", "H", u16_samples), ("I;16L", "<", "H", u16_samples),
        ("I;16B", ">", "H", u16_samples), ("I;16N", "=", "H", u16_samples),
        ("I", "<", "i", i32_samples),
    ):
        for width, height in ((2, 3), (3, 3), (5, 5), (7, 8), (16, 9)):
            data = struct.pack(endian + str(width * height) + sample_type,
                               *(samples[(i * 7 + i // width * 3) % len(samples)]
                                 for i in range(width * height)))
            image = image_type.frombytes(mode, (width, height), data)
            for size in (3, 5):
                count = size * size
                identity = [0] * count
                identity[count // 2] = 1
                asymmetric = [((i * 7) % 11 - 5) / 4 for i in range(count)]
                cases = [
                    ("identity", identity, 1, 0),
                    ("half", identity, 2, 0),
                    ("positive", [1] * count, 3, 0.5),
                    ("negative", [-1] * count, 3, -100),
                    ("offset", [0] * count, 1, 255.5),
                    ("asymmetric", asymmetric, 2.5, 17.25),
                    ("zero-scale", identity, 0, 0),
                ]
                # Freeze the pinned oracle's observed nonfinite output, including
                # zero taps multiplied by infinity and signed infinite scales.
                for label, value in (("nan", float("nan")), ("inf", float("inf")),
                                     ("negative-inf", -float("inf"))):
                    special = identity.copy()
                    special[count // 2] = value
                    cases.extend(((f"kernel-{label}", special, 1, 0),
                                  (f"scale-{label}", identity, value, 0),
                                  (f"offset-{label}", identity, 1, value)))
                for label, value in (("large", 1e30), ("negative-large", -1e30)):
                    special = identity.copy()
                    special[count // 2] = value
                    cases.extend(((f"kernel-{label}", special, 1, 0),
                                  (f"scale-{label}", identity, value, 0),
                                  (f"offset-{label}", identity, 1, value)))
                for name, kernel, scale, offset in cases:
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
    # Cover scalar, vector and tail conversion of nonfinite I-mode results.
    import hashlib

    for width in (3, 6, 18, 19, 35):
        height = 7
        raw = struct.pack(f"<{width * height}i", *(
            i32_samples[(i * 7 + i // width) % len(i32_samples)]
            for i in range(width * height)))
        image = image_type.frombytes("I", (width, height), raw)
        for size in (3, 5):
            for label, scale, offset in (("zero", 0, 0), ("negative-zero", -0.0, 0),
                                         ("nan", 1, float("nan")),
                                         ("positive-inf", 1, float("inf")),
                                         ("negative-inf", 1, -float("inf"))):
                kernel = [0.0] * (size * size)
                kernel[size * size // 2] = 1
                if core is not None:
                    core.take_pipeline_telemetry()
                output = image.filter(filters.Kernel((size, size), kernel, scale, offset))
                digest = hashlib.sha256(output.tobytes()).hexdigest()
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    selections = [s for op in receipt.get("operation_telemetry", ())
                                  if op.get("operation") == f"Filter{size}x{size}"
                                  for s in op.get("strategy_selections", ())]
                    if width >= size and height >= size and (
                            not selections or any(s.get("mode") != "I" for s in selections)):
                        raise RuntimeError(f"I {size}x{size} nonfinite kernel omitted selection")
                results.append(["I", width, height, size, label, digest])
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
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                if not any(op.get("operation") == f"Filter{size}x{size}"
                           for op in receipt.get("operation_telemetry", ())):
                    raise RuntimeError(f"I;16 {size}x{size} Kernel omitted its strategy")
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


# VERIFY: source=reviewed@2027-01-01/blur-mode-contract; parity=pending; benchmark=n/a
def blur_mode_cases(image_type, filters, core=None):
    """Capture public blur admission, identity copies and native samples."""
    import hashlib

    results = []
    for mode, bands in (("1", 1), ("L", 1), ("P", 1), ("LA", 2), ("La", 2),
                        ("PA", 2), ("RGB", 3), ("RGBA", 4), ("RGBa", 4),
                        ("RGBX", 4), ("CMYK", 4), ("YCbCr", 3), ("LAB", 3),
                        ("HSV", 3), ("I", 4), ("F", 4), ("I;16", 2),
                        ("I;16L", 2), ("I;16B", 2), ("I;16N", 2)):
        size = 9 * 7
        length = ((9 + 7) // 8) * 7 if mode == "1" else size * bands
        raw = bytes((index * 37 + 11) % 256 for index in range(length))
        for radius in (0, 1, 1.5, (0, 1), (1, 0)):
            for kind in ("box", "gaussian"):
                try:
                    image = image_type.frombytes(mode, (9, 7), raw)
                    operation = filters.BoxBlur(radius) if kind == "box" else filters.GaussianBlur(radius)
                    if core is not None:
                        core.take_pipeline_telemetry()
                    output = image.filter(operation)
                    result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
                except (ValueError, TypeError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    core.take_pipeline_telemetry()
                results.append([mode, radius, kind, result])
    return results


# VERIFY: source=reviewed@2027-01-01/blur-mode-oracle; parity=pending; benchmark=n/a
def blur_mode_oracle_cases():
    """Collect public blur behavior from isolated Pillow."""
    program = (inspect.getsource(blur_mode_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(blur_mode_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/blur-mode-probe; parity=pending; benchmark=n/a
def probe_blur_modes(image_type, filters, core, selector, expected):
    """Check public blur outputs and rejection messages by mode."""
    for observed, reference in zip(blur_mode_cases(image_type, filters, core), expected, strict=True):
        # Tuple radii become lists in the oracle's JSON representation.
        if isinstance(observed[1], tuple):
            observed[1] = list(observed[1])
        if observed != reference:
            raise RuntimeError(f"{selector} blur differs for {observed[:3]} "
                               f"with {observed[3]} versus {reference[3]}")


# VERIFY: source=reviewed@2027-01-01/blur-boundaries; parity=pending; benchmark=n/a
def blur_boundary_cases(image_type, filters):
    """Capture public radius parsing and validation order on empty and nonempty images."""
    import hashlib

    radii = (None, "ab", [], [1], [1, 2, 3], ("x", 2), [1, None], {},
             [1, 2], 0, -1, float("nan"), float("inf"), -float("inf"), 1e10, 1e20)
    results = []
    for mode, bands in (("1", 1), ("L", 1), ("P", 1), ("PA", 2),
                        ("RGB", 3), ("RGBA", 4), ("I;16", 2), ("F", 4)):
        for width, height in ((0, 3), (1, 1), (9, 7)):
            if width == 0:
                image = image_type.new(mode, (width, height))
            else:
                length = ((width + 7) // 8) * height if mode == "1" else width * height * bands
                raw = bytes((index * 37 + 11) % 256 for index in range(length))
                image = image_type.frombytes(mode, (width, height), raw)
            for index, radius in enumerate(radii):
                for kind, constructor in (("box", filters.BoxBlur), ("gaussian", filters.GaussianBlur),
                                          ("unsharp", filters.UnsharpMask)):
                    try:
                        output = image.filter(constructor(radius))
                        result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
                    except (ValueError, TypeError, OverflowError) as error:
                        result = [type(error).__name__, str(error)]
                    results.append([mode, width, height, index, kind, result])
    return results


# VERIFY: source=reviewed@2027-01-01/blur-boundary-oracle; parity=pending; benchmark=n/a
def blur_boundary_oracle_cases():
    """Collect radius boundary behavior from the isolated Pillow oracle."""
    program = (inspect.getsource(blur_boundary_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(blur_boundary_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/blur-boundary-probe; parity=pending; benchmark=n/a
def probe_blur_boundaries(image_type, filters, selector, expected):
    """Check public radius conversion errors and outcomes against Pillow."""
    for observed, reference in zip(blur_boundary_cases(image_type, filters), expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} blur boundary differs for {observed[:-1]} "
                               f"with {observed[-1]} versus {reference[-1]}")


# VERIFY: source=reviewed@2027-01-01/rank-boundaries; parity=pending; benchmark=n/a
def rank_boundary_cases(image_type, filters):
    """Capture public rank and mode filter outcomes across window sizes."""
    import hashlib

    results = []
    for mode, bands in (("1", 1), ("L", 1), ("P", 1), ("LA", 2), ("La", 2),
                        ("PA", 2), ("RGB", 3), ("RGBA", 4), ("RGBa", 4),
                        ("RGBX", 4), ("CMYK", 4), ("YCbCr", 3), ("LAB", 3),
                        ("HSV", 3), ("I", 4), ("F", 4), ("I;16", 2)):
        for width, height in ((1, 1), (2, 3), (5, 4), (9, 7)):
            length = ((width + 7) // 8) * height if mode == "1" else width * height * bands
            raw = bytes((index * 37 + 11) % 256 for index in range(length))
            image = image_type.frombytes(mode, (width, height), raw)
            for kind, constructor in (("min", filters.MinFilter), ("max", filters.MaxFilter),
                                      ("median", filters.MedianFilter), ("rank", filters.RankFilter),
                                      ("mode", filters.ModeFilter)):
                for size in (-3, -1, 0, 1, 2, 3, 4, 5, 7):
                    try:
                        operation = constructor(size, 1) if kind == "rank" else constructor(size)
                        output = image.filter(operation)
                        result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
                    except (ValueError, TypeError, OverflowError) as error:
                        result = [type(error).__name__, str(error)]
                    results.append([mode, width, height, kind, size, result])
    return results


# VERIFY: source=reviewed@2027-01-01/rank-boundary-oracle; parity=pending; benchmark=n/a
def rank_boundary_oracle_cases():
    """Collect public rank filter behavior from isolated Pillow."""
    program = (inspect.getsource(rank_boundary_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(rank_boundary_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/rank-boundary-probe; parity=pending; benchmark=n/a
def probe_rank_boundaries(image_type, filters, selector, expected):
    """Compare public rank filter samples and errors with Pillow."""
    for observed, reference in zip(rank_boundary_cases(image_type, filters), expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} rank boundary differs for {observed[:-1]} "
                               f"with {observed[-1]} versus {reference[-1]}")


# VERIFY: source=reviewed@2027-01-01/rank-host-window; parity=pending; benchmark=n/a
def rank_host_cases(image_type, filters):
    """Capture public numeric protocols and rank window error ordering."""
    import hashlib

    class Index:
        def __index__(self):
            return 3

        def __mod__(self, other):
            return 1

        def __mul__(self, other):
            return 9

        def __floordiv__(self, other):
            return 1

        def __lt__(self, other):
            return False

        def __ge__(self, other):
            return False

    results = []
    for mode in ("L", "P", "RGB", "I", "F"):
        image = image_type.new(mode, (5, 5))
        for kind, constructor in (("min", filters.MinFilter), ("max", filters.MaxFilter),
                                  ("median", filters.MedianFilter), ("rank", filters.RankFilter),
                                  ("mode", filters.ModeFilter)):
            for label, size in (("none", None), ("string", "3"), ("float", 3.0),
                                ("fraction", 3.5), ("bool", True), ("index", Index()),
                                ("zero-float", 0.0), ("negative-float", -3.0),
                                ("list", []), ("large", 2**40)):
                try:
                    operation = constructor(size, 1) if kind == "rank" else constructor(size)
                    output = image.filter(operation)
                    result = ["ok", output.mode, list(output.size), hashlib.sha256(output.tobytes()).hexdigest()]
                except (ValueError, TypeError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, kind, label, result])
    image = image_type.frombytes("L", (7, 7), bytes((index * 73) % 256 for index in range(49)))
    for constructor in (filters.MinFilter, filters.MaxFilter, filters.MedianFilter, filters.RankFilter):
        for attribute, value in (("rank", 0), ("rank", 8), ("rank", 2),
                                 ("size", 5), ("size", 2), ("size", -1)):
            try:
                operation = constructor(3, 4) if constructor is filters.RankFilter else constructor(3)
                setattr(operation, attribute, value)
                output = image.filter(operation)
                result = ["ok", output.mode, list(output.size), hashlib.sha256(output.tobytes()).hexdigest()]
            except (ValueError, TypeError, OverflowError) as error:
                result = [type(error).__name__, str(error)]
            results.append(["L", constructor.__name__, [attribute, value], result])
    return results


# VERIFY: source=reviewed@2027-01-01/rank-host-oracle; parity=pending; benchmark=n/a
def rank_host_oracle_cases():
    """Collect the host numeric protocol cases from isolated Pillow."""
    program = (inspect.getsource(rank_host_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(rank_host_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/rank-host-probe; parity=pending; benchmark=n/a
def probe_rank_host(image_type, filters, selector, expected):
    """Compare public rank filter host protocol outcomes."""
    for observed, reference in zip(rank_host_cases(image_type, filters), expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} rank host differs for {observed[:-1]} "
                               f"with {observed[-1]} versus {reference[-1]}")


# VERIFY: source=reviewed@2027-01-02/filter-physical-lanes; parity=pending; benchmark=n/a
def filter_physical_lane_cases(image_type, filters, core=None):
    """Observe retained padding through public filters and a compatible paste."""
    import hashlib

    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    def raw_view(image):
        wrapper = Unconverted()
        wrapper.__dict__.update(image.__dict__)
        return wrapper

    results = []
    for mode in ("RGB", "RGBA", "RGBa", "RGBX", "LA", "La", "PA", "CMYK", "YCbCr", "LAB", "HSV"):
        for width, height in ((3, 3), (7, 6), (17, 9), (33, 12)):
            size = (width, height)
            canonical = image_type.new(mode, size)
            if mode == "PA":
                canonical.putpalette(bytes(range(256)) * 3)
            retained = canonical.copy()
            raw = bytes((i * 37 + i // 5 + 11) & 255 for i in range(width * height * 4))
            retained.paste(raw_view(image_type.frombytes("RGBA", size, raw)))
            for label, image in (("canonical", canonical), ("retained", retained)):
                for name, operation in (
                    ("kernel3", filters.Kernel((3, 3), [1, 2, 3, 4, 5, 6, 7, 8, 9], 45, 1)),
                    ("kernel5", filters.Kernel((5, 5), list(range(25)), 300, 2)),
                    ("box", filters.BoxBlur(1)), ("gaussian", filters.GaussianBlur(1)),
                    ("unsharp", filters.UnsharpMask(1, 150, 3)),
                    ("min", filters.MinFilter(3)), ("max", filters.MaxFilter(3)),
                    ("median", filters.MedianFilter(3)), ("mode", filters.ModeFilter(3)),
                ):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        output = image.filter(operation)
                        output.tobytes()
                        receipt = core.take_pipeline_telemetry() if core is not None else None
                        observed = image_type.new("CMYK", size)
                        observed.paste(raw_view(output))
                        result = ["ok", output.mode, hashlib.sha256(observed.tobytes()).hexdigest()]
                    except (ValueError, TypeError, OSError, OverflowError) as error:
                        receipt = None
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        core.take_pipeline_telemetry()
                        if result[0] == "ok" and (name != "kernel5" or min(size) >= 5):
                            selections = [s for op in (receipt or {}).get("operation_telemetry", ())
                                          for s in op.get("strategy_selections", ())]
                            if not selections or any(s.get("mode") != mode for s in selections):
                                raise RuntimeError(f"{mode} {size} {name} omitted its mode selection")
                    results.append([mode, width, height, label, name, result])
    return results


# VERIFY: source=reviewed@2027-01-02/filter-physical-oracle; parity=pending; benchmark=n/a
def filter_physical_lane_oracle():
    """Collect physical-lane observations from the isolated Pillow oracle."""
    program = (inspect.getsource(filter_physical_lane_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(filter_physical_lane_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/filter-physical-probe; parity=pending; benchmark=n/a
def probe_filter_physical_lanes(image_type, filters, core, selector, expected):
    """Compare the physical output and validate the selected CPU strategies."""
    for actual, reference in zip(filter_physical_lane_cases(image_type, filters, core),
                                 expected, strict=True):
        if actual != reference:
            raise RuntimeError(f"{selector} Filter differs for {actual[:-1]} "
                               f"with {actual[-1]} versus {reference[-1]}")


# VERIFY: source=reviewed@2027-01-02/la-gaussian-guard; parity=pending; benchmark=n/a
def la_gaussian_guard_cases(image_type, filters, core=None, selector=None):
    """Check both sides of the ARM LA GaussianBlur admission boundary."""
    import hashlib

    results = []
    for width, height in ((33, 12), (1023, 768), (1024, 768), (1536, 512)):
        raw = bytes(range(256)) * ((width * height * 2 + 255) // 256)
        image = image_type.frombytes("LA", (width, height), raw[:width * height * 2])
        if core is not None:
            core.take_pipeline_telemetry()
        output = image.filter(filters.GaussianBlur(2))
        results.append([width, height, output.mode, hashlib.sha256(output.tobytes()).hexdigest()])
        if core is not None:
            receipt = core.take_pipeline_telemetry() or {}
            selections = [s for op in receipt.get("operation_telemetry", ())
                          for s in op.get("strategy_selections", ())
                          if s.get("operation") == "GaussianBlur"]
            from scripts.migration_parity.cpu_strategy_receipts import declared_strategies
            # The build may admit SSE2, AVX, AVX2 or NEON under a wider policy.
            # Declarations are in the same preference order as the Rust registry.
            available = declared_strategies(core.core, "GaussianBlur", "LA", selector)
            selected = next((arch for arch, _ in available if arch != "default"), "default")
            if selected == "neon" and width * height >= 1024 * 768:
                selected = "default"
            if not selections or any(s.get("mode") != "LA" or s.get("architecture") != selected
                                     for s in selections):
                raise RuntimeError(f"{selector} LA GaussianBlur {width}x{height} selected incorrectly")
    return results


# VERIFY: source=reviewed@2027-01-02/la-gaussian-guard-oracle; parity=pending; benchmark=n/a
def la_gaussian_guard_oracle():
    """Collect the public LA GaussianBlur boundary outputs from Pillow."""
    program = (inspect.getsource(la_gaussian_guard_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(la_gaussian_guard_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/la-gaussian-guard-probe; parity=pending; benchmark=n/a
def probe_la_gaussian_guard(image_type, filters, core, selector, expected):
    """Verify the guarded output against the public Pillow result."""
    actual = la_gaussian_guard_cases(image_type, filters, core, selector)
    if actual != expected:
        raise RuntimeError(f"{selector} LA GaussianBlur differs at the admission boundary")


# VERIFY: source=reviewed@2027-01-02/filter-one-native; parity=pending; benchmark=n/a
def filter_one_native_cases(image_type, filters, core=None):
    """Observe noncanonical mode 1 storage after convolution and rank filters."""
    import hashlib

    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    def raw_view(image):
        wrapper = Unconverted()
        wrapper.__dict__.update(image.__dict__)
        return wrapper

    results = []
    for size in ((2, 3), (3, 3), (5, 5), (17, 9), (33, 12)):
        width, height = size
        image = image_type.new("1", size)
        source = image_type.frombytes("L", size, bytes(
            (i * 37 + i // 5 + 11) & 255 for i in range(width * height)))
        image.paste(raw_view(source))
        for name, operation in (
            ("kernel3", filters.Kernel((3, 3), [1] * 9, 9)),
            ("kernel5", filters.Kernel((5, 5), [1] * 25, 25)),
            ("min", filters.MinFilter(3)), ("max", filters.MaxFilter(3)),
            ("median", filters.MedianFilter(3)), ("mode", filters.ModeFilter(3)),
        ):
            if core is not None:
                core.take_pipeline_telemetry()
            output = image.filter(operation)
            output.tobytes()
            receipt = core.take_pipeline_telemetry() if core is not None else None
            observed = image_type.new("L", size)
            observed.paste(raw_view(output))
            results.append([size, name, output.mode, hashlib.sha256(observed.tobytes()).hexdigest()])
            if core is not None and (name != "kernel5" or min(size) >= 5) and min(size) >= 3:
                selections = [s for op in (receipt or {}).get("operation_telemetry", ())
                              for s in op.get("strategy_selections", ())]
                if not selections or any(s.get("mode") != "1" for s in selections):
                    raise RuntimeError(f"One {size} {name} omitted its mode selection")
    return results


# VERIFY: source=reviewed@2027-01-02/filter-one-oracle; parity=pending; benchmark=n/a
def filter_one_native_oracle():
    """Collect noncanonical mode 1 filter results from Pillow."""
    program = (inspect.getsource(filter_one_native_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(filter_one_native_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/filter-one-probe; parity=pending; benchmark=n/a
def probe_filter_one_native(image_type, filters, core, selector, expected):
    """Check native mode 1 filter bytes and selected strategies."""
    actual = filter_one_native_cases(image_type, filters, core)
    for observed, reference in zip(actual, expected, strict=True):
        if [list(observed[0]), *observed[1:]] != reference:
            raise RuntimeError(f"{selector} noncanonical One Filter differs for {observed[:2]}")


# VERIFY: source=reviewed@2027-01-02/filter-band-mutation; parity=pending; benchmark=n/a
def filter_protocol_cases(image_type, filters):
    """Observe public filter construction, callbacks, mutations and errors."""
    import hashlib

    results = []
    for mode in ("L", "LA", "RGB", "RGBA", "P"):
        for kind in ("instance", "class", "factory", "duck", "missing",
                     "constructor-error", "callback-error", "invalid-result", "mutate",
                     "band-mutate", "load-error"):
            events = []
            image = image_type.new(mode, (5, 4))

            class Callback:
                def __call__(self):
                    events.append("construct")
                    return self

                def filter(self, core):
                    events.append(["filter", core.mode, list(core.size), core.getpixel((0, 0))])
                    if kind == "callback-error":
                        raise ValueError("callback failed")
                    if kind == "invalid-result":
                        return None
                    if kind == "mutate":
                        bands = {"L": 1, "P": 1, "LA": 2, "RGB": 3, "RGBA": 4}[core.mode]
                        core.putpixel((0, 0), 73 if bands == 1 else (73,) * bands)
                    return core.copy()

            class Multiband(filters.MultibandFilter):
                def filter(self, core):
                    return Callback().filter(core)

            class Factory:
                def __init__(self):
                    events.append("construct")
                    if kind == "constructor-error":
                        raise ValueError("constructor failed")

                def filter(self, core):
                    return Callback().filter(core)

            class Bands(filters.Filter):
                def filter(self, core):
                    events.append(["band", core.mode, core.getpixel((0, 0))])
                    image.im.putpixel((0, 0), (19, 37, 59, 83)[:len(mode)]
                                      if mode in ("RGB", "RGBA") else
                                      (19, 37) if mode == "LA" else 19)
                    return core.copy()

            class FailingLoad(image_type.Image):
                def load(self):
                    events.append("load")
                    raise OSError("load failed")

            argument = {
                "instance": Multiband(), "class": Multiband, "factory": Factory,
                "duck": Callback(), "missing": object(), "constructor-error": Factory,
                "callback-error": Multiband(), "invalid-result": Multiband(),
                "mutate": Callback(),
                "band-mutate": Bands(), "load-error": Factory,
            }[kind]
            if kind == "load-error":
                failing = FailingLoad()
                failing.__dict__.update(image.__dict__)
                image = failing
            try:
                output = image.filter(argument)
                outcome = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
            except (ValueError, TypeError, AttributeError, OSError) as error:
                outcome = [type(error).__name__, str(error)]
            digest = None if kind == "load-error" else hashlib.sha256(image.tobytes()).hexdigest()
            results.append([mode, kind, events, outcome, digest])
    return results


# VERIFY: source=reviewed@2027-01-02/filter-public-protocol-oracle; parity=pending; benchmark=n/a
def filter_protocol_oracle():
    """Collect public filter protocol observations from Pillow."""
    program = (inspect.getsource(filter_protocol_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(filter_protocol_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/filter-public-protocol-probe; parity=pending; benchmark=n/a
def probe_filter_protocol(image_type, filters, selector, expected):
    """Compare public callback order, results and source mutation."""
    import json

    actual = json.loads(json.dumps(filter_protocol_cases(image_type, filters)))
    for observed, reference in zip(actual, expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} Image.filter protocol differs for {observed[:2]} "
                               f"with {observed[2:4]} versus {reference[2:4]}")


# VERIFY: source=reviewed@2027-01-02/kernel-host-protocol; parity=pending; benchmark=n/a
def kernel_host_cases(image_type, filters):
    """Capture Kernel construction and numeric conversion order."""
    import hashlib

    results = []
    for mode in ("L", "P", "I;16"):
        for size in ((2, 3), (7, 7)):
            image = image_type.new(mode, size)
            for kind in ("default", "bad-count", "bad-item", "bad-scale", "bad-offset",
                         "index", "sequence", "sequence-error", "mutated-size"):
                events = []

                class Number:
                    def __float__(self):
                        events.append("float")
                        return 1.0

                    def __radd__(self, other):
                        events.append("add")
                        return other + 1

                class Sequence:
                    def __len__(self):
                        events.append("len")
                        return 9

                    def __getitem__(self, index):
                        events.append(["item", index])
                        if kind == "sequence-error" and index == 2:
                            raise ValueError("sequence failed")
                        if index >= 9:
                            raise IndexError
                        return 1

                coefficients = [1] * 9
                scale, offset = 1, 0
                if kind == "default":
                    scale = None
                elif kind == "bad-count":
                    coefficients = [1]
                elif kind == "bad-item":
                    coefficients[2] = object()
                elif kind == "bad-scale":
                    scale = object()
                elif kind == "bad-offset":
                    offset = object()
                elif kind == "index":
                    coefficients[4] = Number()
                    scale = None
                elif kind in ("sequence", "sequence-error"):
                    coefficients = Sequence()
                try:
                    operation = filters.Kernel((3, 3), coefficients, scale, offset)
                    if kind == "mutated-size":
                        operation.filterargs = ((5, 5), scale, offset, coefficients)
                    output = image.filter(operation)
                    outcome = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
                except (ValueError, TypeError, OverflowError, AttributeError) as error:
                    outcome = [type(error).__name__, str(error)]
                results.append([mode, list(size), kind, events, outcome])
    for size in ((3, 3), (5, 5), (0, 0), (2, 3), (-1, -1), (2**40, 3),
                 (3.0, 3), (True, 3), (3,), [3], [], [3, 3], "33", b"33",
                 bytearray((3, 3)), {}, 3, None):
        image = image_type.new("L", (7, 7))
        operation = filters.Kernel((3, 3), [1] * 9, 1)
        operation.filterargs = (size, 1, 0, [1] * 9)
        try:
            output = image.filter(operation)
            outcome = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
        except (ValueError, TypeError, OverflowError, AttributeError) as error:
            outcome = [type(error).__name__, str(error)]
        results.append(["size", repr(size), "mutated", [], outcome])
    return results


# VERIFY: source=reviewed@2027-01-02/kernel-host-oracle; parity=pending; benchmark=n/a
def kernel_host_oracle():
    """Collect public Kernel argument behavior from Pillow."""
    program = (inspect.getsource(kernel_host_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(kernel_host_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/kernel-host-probe; parity=pending; benchmark=n/a
def probe_kernel_host(image_type, filters, selector, expected):
    """Compare public Kernel argument results and protocol calls."""
    for actual, reference in zip(kernel_host_cases(image_type, filters), expected, strict=True):
        if actual != reference:
            raise RuntimeError(f"{selector} Kernel protocol differs for {actual[:3]} "
                               f"with {actual[3:]} versus {reference[3:]}")


# VERIFY: source=reviewed@2027-01-02/mode-filter-palette; parity=pending; benchmark=n/a
def mode_filter_palette_cases(image_type, filters, core=None):
    """Compare indexed ModeFilter indices, palettes and rendered colors."""
    import hashlib

    results = []
    for mode in ("P", "PA"):
        for width, height in ((1, 1), (3, 2), (7, 6), (17, 9), (33, 12)):
            for pattern in ("ties", "dominant", "noise"):
                indices = bytes(
                    ((x + y) % 4 + 17 if pattern == "ties" else
                     201 if pattern == "dominant" and (x + y) % 5 else
                     (x * 37 + y * 19 + x * y * 7 + 11) & 255)
                    for y in range(height) for x in range(width)
                )
                raw = indices if mode == "P" else bytes(
                    value for index, pixel in enumerate(indices)
                    for value in (pixel, (index * 71 + 13) & 255))
                image = image_type.frombytes(mode, (width, height), raw)
                for palette_mode in ("RGB", "RGBA"):
                    channels = len(palette_mode)
                    palette = bytes((i * 13 + i // channels * 7 + 11) & 255
                                    for i in range(256 * channels))
                    image.putpalette(palette, rawmode=palette_mode)
                    for window in (-3, 0, 1, 2, 3, 4, 5, 7, 9, 15):
                        if core is not None:
                            core.take_pipeline_telemetry()
                        try:
                            output = image.filter(filters.ModeFilter(window))
                            if core is not None:
                                receipt = core.take_pipeline_telemetry() or {}
                                operation = "ModeFilter" if mode == "P" else "Merge"
                                selections = [s for op in receipt.get("operation_telemetry", ())
                                              if op.get("operation") == operation
                                              for s in op.get("strategy_selections", ())]
                                if not selections or any(s.get("mode") != mode or
                                                         s.get("architecture") != "default"
                                                         for s in selections):
                                    raise RuntimeError(f"{mode} {operation} selection missing")
                            pixels = output.tobytes()
                            colors = output.convert("RGBA").tobytes()
                            table = output.getpalette("RGBA")
                            result = ["ok", output.mode, hashlib.sha256(pixels).hexdigest(),
                                      hashlib.sha256(colors).hexdigest(),
                                      hashlib.sha256(bytes(table)).hexdigest() if table else None]
                        except (ValueError, TypeError, OSError, OverflowError) as error:
                            result = [type(error).__name__, str(error)]
                        if core is not None:
                            core.take_pipeline_telemetry()
                        results.append([mode, width, height, pattern, palette_mode, window, result])
    return results


# VERIFY: source=reviewed@2027-01-02/mode-filter-palette-oracle; parity=pending; benchmark=n/a
def mode_filter_palette_oracle():
    """Collect indexed ModeFilter results from Pillow."""
    program = (inspect.getsource(mode_filter_palette_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(mode_filter_palette_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/mode-filter-palette-probe; parity=pending; benchmark=n/a
def probe_mode_filter_palette(image_type, filters, core, selector, expected):
    """Compare indexed ModeFilter outputs against the public oracle."""
    for actual, reference in zip(mode_filter_palette_cases(image_type, filters, core),
                                 expected, strict=True):
        if actual != reference:
            raise RuntimeError(f"{selector} indexed ModeFilter differs for {actual[:-1]} "
                               f"with {actual[-1]} versus {reference[-1]}")


# VERIFY: source=reviewed@2027-01-02/mode-filter-matrix; parity=pending; benchmark=n/a
def mode_filter_matrix_cases(image_type, filters, core=None):
    """Check histogram ties, sparse values and wide windows in native modes."""
    import hashlib

    results = []
    for mode, channels in (("1", 1), ("L", 1), ("LA", 2), ("La", 2), ("RGB", 3),
                           ("RGBA", 4), ("RGBa", 4), ("RGBX", 4), ("CMYK", 4),
                           ("YCbCr", 3), ("LAB", 3), ("HSV", 3)):
        for width, height in ((1, 1), (3, 5), (15, 9), (33, 17)):
            count = ((width + 7) // 8 if mode == "1" else width * channels) * height
            for pattern in ("ties", "sparse", "noise"):
                raw = bytes(((i % 4) * 63 if pattern == "ties" else
                             (255 if i % 7 == 0 else 0) if pattern == "sparse" else
                             (i * 37 + i // 5 * 19 + 11) & 255) for i in range(count))
                image = image_type.frombytes(mode, (width, height), raw)
                for window in (1, 3, 5, 9, 15):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    output = image.filter(filters.ModeFilter(window))
                    digest = hashlib.sha256(output.tobytes()).hexdigest()
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        operation = "ModeFilter" if channels == 1 else "Merge"
                        selections = [s for op in receipt.get("operation_telemetry", ())
                                      if op.get("operation") == operation
                                      for s in op.get("strategy_selections", ())]
                        if not selections or any(s.get("mode") != mode for s in selections):
                            raise RuntimeError(f"{mode} ModeFilter omitted its strategy")
                    results.append([mode, width, height, pattern, window, output.mode, digest])
    return results


# VERIFY: source=reviewed@2027-01-02/mode-filter-matrix-oracle; parity=pending; benchmark=n/a
def mode_filter_matrix_oracle():
    """Collect native ModeFilter matrix outputs from Pillow."""
    program = (inspect.getsource(mode_filter_matrix_cases)
               + "\nimport json\nfrom PIL import Image, ImageFilter\n"
               + "print(json.dumps(mode_filter_matrix_cases(Image, ImageFilter)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/mode-filter-matrix-probe; parity=pending; benchmark=n/a
def probe_mode_filter_matrix(image_type, filters, core, selector, expected):
    """Compare the native histogram output and its selected strategy."""
    for actual, reference in zip(mode_filter_matrix_cases(image_type, filters, core),
                                 expected, strict=True):
        if actual != reference:
            raise RuntimeError(f"{selector} ModeFilter differs for {actual[:-1]}")
