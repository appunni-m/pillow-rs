"""Compare public image analysis and ImageStat results with pinned Pillow."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/stat-child-receipt; parity=pending; benchmark=n/a
def probe_direct_stat(image_type, image_stat, core, selector):
    """Check the native Stat owner against ImageStat and its executed child."""
    from scripts.migration_parity.target_output_contracts import DIRECT_STAT_MODES, _direct_stat_input

    names = ("count", "sum", "sum2", "mean", "median", "rms", "var", "stddev", "extrema")

    def observe(action):
        try:
            return "ok", action()
        except (ValueError, TypeError, OSError, OverflowError, ZeroDivisionError) as error:
            return type(error).__name__, str(error)

    def image_stat_values(image, mask):
        stat = image_stat.Stat(image, mask)
        return {name: getattr(stat, name) for name in names}

    for mode, _mode_id in DIRECT_STAT_MODES:
        size, raw = _direct_stat_input(mode)
        for repeat in (1, 3):
            dimensions = (size[0] * repeat, size[1])
            image = image_type.frombytes(mode, dimensions, raw * repeat)
            count = dimensions[0] * dimensions[1]
            masks = (None, bytes([1] * count), bytes(count),
                     bytes(255 if i % 2 == 0 else 0 for i in range(count)))
            for mask_bytes in masks:
                mask = (None if mask_bytes is None else
                        image_type.frombytes("L", dimensions, mask_bytes))
                expected = observe(lambda: image_stat_values(image, mask))
                core.take_pipeline_telemetry()
                actual = observe(lambda: image.im._migration_direct_stat(
                    None if mask is None else mask.im))
                receipt = core.take_pipeline_telemetry() or {}
                if actual != expected:
                    raise RuntimeError(f"{selector} native Stat {mode} {dimensions} mask differs")
                if actual[0] != "ok":
                    continue
                operations = [op for op in receipt.get("operation_telemetry", ())
                              if op.get("operation") == "Stat"]
                selections = [selection for op in operations
                              for selection in op.get("strategy_selections", ())]
                children = [] if mask is None and mode in ("I", "F") else ["Histogram"]
                if ([s["operation"] for s in selections] != children + ["Stat"]
                        or any(s["mode"] != mode for s in selections)):
                    raise RuntimeError(f"{selector} native Stat {mode} omitted its child selection")


def stat_public_cases(image_type, image_stat):
    """Capture analysis values, errors, and cached property behavior."""
    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    results = []

    def observe(action):
        try:
            return ["ok", repr(action())]
        except (ValueError, TypeError, OSError, OverflowError, ZeroDivisionError, RuntimeError,
                IndexError, NotImplementedError) as error:
            return [type(error).__name__, str(error)]

    class List(list):
        pass

    histograms = (
        [], [0] * 256, [1] * 768, [0, 3, 0] + [0] * 253,
        [0] * 255 + [2**70], [-3, 2] + [0] * 254,
        [0.5] + [0.0] * 255,
        List([0, 1] + [0] * 254), [0] * 257,
    )
    for index, histogram in enumerate(histograms):
        stat = image_stat.Stat(histogram)
        for name in ("count", "sum", "sum2", "mean", "median", "rms", "var",
                     "stddev", "extrema"):
            results.append(["histogram", index, name, observe(lambda: getattr(stat, name))])

    # Cached dependencies remain usable even when the original histogram is
    # subsequently replaced. Count/sum do not consult the public band list.
    stat = image_stat.Stat([1, 2] + [0] * 254)
    for name in ("count", "sum", "sum2"):
        getattr(stat, name)
    stat.h = None
    for name in ("mean", "rms", "var", "stddev"):
        results.append(["cached-histogram", name, None, observe(lambda: getattr(stat, name))])
    stat = image_stat.Stat([1, 2] + [0] * 254)
    stat.bands = None
    for name in ("count", "sum", "sum2", "extrema"):
        results.append(["unused-bands", name, None, observe(lambda: getattr(stat, name))])
    for bins, count in (([1, object()], 0), ([0, 1, object()], 0),
                        ([0] * 255, 0), ([2**64 - 1, 1], 2**65),
                        ([-1, 4], 2), ([0.5, 1.0], 1.0)):
        stat = image_stat.Stat([0] * 256)
        stat.h = bins
        stat.count = [count]
        results.append(["cached-median", len(bins), repr(count),
                        observe(lambda: stat.median)])

    class Integer(int):
        pass

    class ArithmeticInteger(int):
        def __add__(self, other):
            return 42

        def __mul__(self, other):
            return 17

    for label, histogram in (
        ("integer-subclass", [Integer(1)] + [0] * 255),
        ("arithmetic-subclass", [0, ArithmeticInteger(2)] + [0] * 254),
        ("mixed-numeric", [1, 0.5] + [0] * 254),
        ("compensated-float", [1e16, 1.0, -1e16] + [0.0] * 253),
        ("missing", None),
        ("text", "x"),
        ("short", [0, 1]),
    ):
        for name in ("count", "sum", "sum2", "mean", "median", "rms", "var",
                     "stddev", "extrema"):
            stat = image_stat.Stat([0] * 256)
            stat.h = histogram
            results.append(["reassigned-histogram", label, name,
                            observe(lambda: getattr(stat, name))])

    for bands in (None, [-1], ["0"], [3], [True], [0, 0], [0.0]):
        for name in ("mean", "median", "rms", "var", "stddev"):
            stat = image_stat.Stat([1] + [0] * 255)
            stat.bands = bands
            results.append(["reassigned-bands", repr(bands), name,
                            observe(lambda: getattr(stat, name))])
    for name in ("mean", "median", "rms", "var", "stddev"):
        for values in ([], [0], [0, 0]):
            stat = image_stat.Stat([1] + [0] * 255)
            stat.bands = iter(values)
            results.append(["iterated-bands", repr(values), name,
                            observe(lambda: getattr(stat, name))])

    class Index:
        def __index__(self):
            return 2

    class FailingIndex:
        def __index__(self):
            raise RuntimeError("index failed")

    # The histogram modes compare maxcolors in Python. Other modes parse a
    # signed C int, including the index protocol and its overflow ordering.
    limits = (0, 1, 2, 3, 256, -1, None, 2.0, "2", Index(), FailingIndex(),
              2**40, -2**40, 2**80, -2**80)
    for mode in modes:
        for size in ((0, 0), (7, 2)):
            image = image_type.new(mode, size)
            if size != (0, 0):
                bands = len(image.getbands())
                for index in range(14):
                    value = index % 3
                    image.putpixel((index % 7, index // 7),
                                   (value,) * bands if bands > 1 else value)
            for index, limit in enumerate(limits):
                # Pillow's low-level hash table can hang for negative limits
                # once it fills. These images contain at most three colors.
                results.append(["getcolors-limit", mode, list(size), index,
                                observe(lambda: image.getcolors(limit))])

    class VisibleMode(image_type.Image):
        @property
        def mode(self):
            return self.visible_mode

        @mode.setter
        def mode(self, value):
            self.visible_mode = value

    class Comparison:
        def __gt__(self, other):
            raise RuntimeError("comparison failed")

        def __index__(self):
            return 2

    for actual_mode in ("L", "LA", "RGB", "I;16"):
        for visible_mode in ("L", "P", "RGB", "unknown"):
            base = image_type.new(actual_mode, (2, 1))
            image = VisibleMode()
            image.__dict__.update(base.__dict__)
            image.visible_mode = visible_mode
            for index, limit in enumerate((0, 2, None, 2.0, Comparison())):
                results.append(["getcolors-visible-mode", actual_mode, visible_mode, index,
                                observe(lambda: image.getcolors(limit))])

    import struct

    # The low-level F table keys the physical float bits, including signed
    # zero and NaN payloads. Compare the returned samples by bits as well.
    float_patterns = (
        (0, 0x80000000, 0, 0x80000000),
        (0x7F800000, 0xFF800000, 0x3F800000, 0x7F800000),
        (0x7FC00000, 0x7FC00001, 0xFFC00000, 0x7FC00000),
        (1, 0x80000001, 0x007FFFFF, 0x00800000),
    )
    for pattern_index, bits in enumerate(float_patterns):
        image = image_type.frombytes("F", (len(bits), 1), struct.pack("=4I", *bits))
        for limit in (1, 2, 3, 4, 256):
            def float_colors():
                colors = image.getcolors(limit)
                return (None if colors is None else
                        [(count, struct.pack("=f", value).hex()) for count, value in colors])
            results.append(["getcolors-float-bits", pattern_index, limit,
                            observe(float_colors)])

    for mode, channels in modes.items():
        image = image_type.frombytes(mode, (9, 3), bytes(
            (i * 37 + 11) % 256 for i in range(27 * channels)))
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
        for limit in (0, 1, 8, 256):
            results.append([mode, "getcolors", limit, observe(lambda: image.getcolors(limit))])
        for method in ("getextrema", "entropy"):
            results.append([mode, method, None, observe(lambda: getattr(image, method)())])
        for mask_mode in (None, "L", "1", "RGB"):
            mask = image_type.new(mask_mode, (9, 3), 127) if mask_mode else None
            for method in ("histogram", "entropy"):
                results.append([mode, method, mask_mode,
                                observe(lambda: getattr(image, method)(mask))])
            try:
                stat = image_stat.Stat(image, mask)
                for name in ("count", "sum", "sum2", "mean", "median", "rms", "var",
                             "stddev", "extrema"):
                    results.append([mode, "stat." + name, mask_mode,
                                    observe(lambda: getattr(stat, name))])
            except (ValueError, TypeError, OSError, OverflowError) as error:
                results.append([mode, "stat.init", mask_mode, [type(error).__name__, str(error)]])
    return results


def stat_public_oracle_cases():
    """Collect matching results from an isolated Pillow interpreter."""
    program = (inspect.getsource(stat_public_cases)
               + "\nimport json\nfrom PIL import Image, ImageStat\n"
               + "print(json.dumps(stat_public_cases(Image, ImageStat)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_stat_public(image_type, image_stat, selector, expected):
    """Compare public analysis outputs and exceptions with Pillow."""
    actual = stat_public_cases(image_type, image_stat)
    failures = [(observed[:3], observed[3], reference[3])
                for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} image statistics differ in {len(failures)} cases: {failures[:8]}")
