"""Compare public pixel writes, including protocol callbacks and palette effects."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/in-place-format; parity=pending; benchmark=n/a
def mutation_format_cases(image_type, encoded):
    """Observe container format across in-place writes and derived images."""
    import base64
    import io

    results = []
    for label, payload in encoded:
        data = base64.b64decode(payload)
        for action in ("paste", "partial", "masked", "putpixel", "putdata", "putalpha",
                       "alpha-mask", "bad-alpha", "copy", "crop", "convert"):
            image = image_type.open(io.BytesIO(data))
            initial = [image.mode, image.format]
            output = None
            try:
                if action in ("paste", "partial", "masked"):
                    size = image.size if action == "paste" else (2, 2)
                    patch = image_type.new(image.mode, size)
                    mask = image_type.new("L", size, 127) if action == "masked" else None
                    image.paste(patch, (0, 0), mask)
                elif action == "putpixel":
                    image.putpixel((0, 0), 7)
                elif action == "putdata":
                    image.putdata([7])
                elif action == "putalpha":
                    image.putalpha(42)
                elif action == "alpha-mask":
                    image.putalpha(image_type.new("L", image.size, 42))
                elif action == "bad-alpha":
                    image.putalpha("x")
                elif action == "copy":
                    output = image.copy()
                elif action == "crop":
                    output = image.crop((0, 0, 2, 2))
                else:
                    output = image.convert("L")
                result = ["ok"]
            except (ValueError, TypeError, OSError, OverflowError) as error:
                result = [type(error).__name__]
            after = [image.mode, image.format]
            image.load()
            loaded = [image.mode, image.format]
            derived = [output.mode, output.format] if output is not None else None
            results.append([label, action, initial, result, after, loaded, derived])
    return results


def mutation_format_oracle():
    """Generate encoded inputs and observe Pillow in an isolated process."""
    generator = """
import base64, io, json
from PIL import Image
encoded = []
for fmt, mode in (("PNG", "RGB"), ("PNG", "L"), ("PNG", "RGBA"),
                  ("PNG", "LA"), ("PNG", "P"), ("JPEG", "RGB"),
                  ("BMP", "RGB"), ("TIFF", "RGB")):
    buffer = io.BytesIO()
    Image.new(mode, (7, 5)).save(buffer, format=fmt)
    encoded.append([fmt + "/" + mode, base64.b64encode(buffer.getvalue()).decode()])
print(json.dumps(encoded))
"""
    encoded = json.loads(subprocess.check_output([sys.executable, "-I", "-c", generator], text=True))
    program = (inspect.getsource(mutation_format_cases)
               + "\nimport json,sys\nfrom PIL import Image\n"
               + "print(json.dumps(mutation_format_cases(Image,json.load(sys.stdin))))")
    result = subprocess.run([sys.executable, "-I", "-c", program], input=json.dumps(encoded),
                            capture_output=True, text=True, check=True)
    return encoded, json.loads(result.stdout)


def probe_mutation_formats(image_type, selector, expected):
    """Compare original and derived format identities after public operations."""
    encoded, reference = expected
    actual = mutation_format_cases(image_type, encoded)
    failures = [(a, b) for a, b in zip(actual, reference, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} mutation formats differ in {len(failures)} cases: {failures[:6]}")


# VERIFY: source=reviewed@2027-01-02/putpixel-public; parity=pending; benchmark=n/a
def putpixel_public_cases(image_type):
    """Capture pixels, palette, callback order and errors after public writes."""
    results = []
    modes = ("1", "L", "P", "LA", "La", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    for mode in modes:
        for case in ("scalar", "tuple", "short", "long", "negative", "overflow",
                     "float", "bad", "index", "coordinate", "outside"):
            image = image_type.new(mode, (3, 2))
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
            events = []

            class Number:
                def __index__(self):
                    events.append(["index"])
                    return 7

                def __float__(self):
                    events.append(["float"])
                    return 7.0

            class Coordinate:
                def __index__(self):
                    events.append(["coordinate"])
                    return 1

            channels = {"LA": 2, "La": 2, "PA": 2, "RGB": 3, "YCbCr": 3, "LAB": 3,
                        "HSV": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4}.get(mode, 1)
            values = {
                "scalar": 7, "tuple": (7,) * channels, "short": (7, 8),
                "long": (1, 2, 3, 4, 5), "negative": -1, "overflow": 2**80,
                "float": 1.5, "bad": "x", "index": Number(),
                "coordinate": (7,) * channels, "outside": (7,) * channels,
            }
            xy = (Coordinate(), 0) if case == "coordinate" else ((9, 0) if case == "outside" else (1, 0))
            try:
                image.putpixel(xy, values[case])
                result = ["ok"]
            except (ValueError, TypeError, RuntimeError, OSError, OverflowError, SystemError, IndexError) as error:
                result = [type(error).__name__, str(error)]
            palette = image.getpalette() if mode in ("P", "PA") else None
            results.append([mode, case, events, result, image.tobytes().hex(), palette])
    return results


# VERIFY: source=reviewed@2027-01-02/putpixel-public-oracle; parity=pending; benchmark=n/a
def putpixel_public_oracle():
    """Collect pixel-write cases in the isolated Pillow process."""
    program = (inspect.getsource(putpixel_public_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putpixel_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putpixel-public-probe; parity=pending; benchmark=n/a
def probe_putpixel_public(image_type, selector, expected):
    """Compare public pixel-write outcomes with the pinned oracle."""
    actual = putpixel_public_cases(image_type)
    failures = [(a[:3], a[3:5], b[3:5]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutPixel differs in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/rgb-write-ownership; parity=pending; benchmark=n/a
def putpixel_rgb_ownership_cases(image_type):
    """Check RGB writes with unique, shared, and noncanonical physical storage."""
    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    def raw_view(image):
        wrapper = Unconverted()
        wrapper.__dict__.update(image.__dict__)
        return wrapper

    results = []
    for size in ((1, 1), (9, 3), (33, 5)):
        for storage in ("new", "bytes", "opaque", "noncanonical"):
            for shared in (False, True):
                image = image_type.new("RGB", size)
                if storage == "bytes":
                    image = image_type.frombytes("RGB", size, bytes(
                        (i * 37 + 11) & 255 for i in range(size[0] * size[1] * 3)))
                elif storage in ("opaque", "noncanonical"):
                    pixels = bytes(value for i in range(size[0] * size[1])
                                   for value in (i & 255, 29, 47,
                                                 255 if storage == "opaque" else i & 255))
                    image.paste(raw_view(image_type.frombytes("RGBA", size, pixels)))
                other = image.copy() if shared else None
                for xy, color in (((0, 0), 0x071103),
                                  ((0, 0), (3, 17, 251)),
                                  ((0, size[1] - 1), (7, 13, 29, 41)),
                                  ((size[0] - 1, 0), -1),
                                  ((size[0] - 1, size[1] - 1), (41, 0, 93))):
                    image.putpixel(xy, color)
                observed = image_type.new("CMYK", size)
                observed.paste(raw_view(image))
                results.append([size, storage, shared, image.tobytes().hex(),
                                observed.tobytes().hex(),
                                image.getprojection(), image.entropy(),
                                other.tobytes().hex() if other is not None else None])
    return results


# VERIFY: source=reviewed@2027-01-02/rgb-write-ownership; parity=pending; benchmark=n/a
def putpixel_rgb_ownership_oracle():
    """Run the RGB storage contract against the isolated Pillow oracle."""
    program = (inspect.getsource(putpixel_rgb_ownership_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putpixel_rgb_ownership_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/rgb-write-ownership; parity=pending; benchmark=n/a
def probe_putpixel_rgb_ownership(image_type, receipts, selector, expected):
    """Exercise the non-instrumented write path while restoring telemetry."""
    core = receipts.core
    previous = core.set_pipeline_telemetry(False)
    try:
        actual = json.loads(json.dumps(putpixel_rgb_ownership_cases(image_type)))
    finally:
        core.set_pipeline_telemetry(previous)
    failures = [(a[:3], b[:3]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} RGB PutPixel storage differs in {len(failures)} cases: {failures[:5]}")
    previous = core.set_pipeline_telemetry(True)
    try:
        core.take_pipeline_telemetry()
        image = image_type.new("RGB", (9, 3))
        image.putpixel((8, 2), (3, 17, 251))
        receipt = receipts.take_pipeline_telemetry() or {}
        if not any(op.get("operation") == "PutPixel" and op.get("strategy_selections")
                   for op in receipt.get("operation_telemetry", ())):
            raise RuntimeError(f"{selector} RGB PutPixel omitted its selected strategy")
    finally:
        core.set_pipeline_telemetry(previous)


# VERIFY: source=reviewed@2027-01-02/putpixel-palette-callbacks; parity=pending; benchmark=n/a
def putpixel_palette_cases(image_type):
    """Observe palette allocation and coordinate callbacks in public PutPixel."""
    results = []
    for mode in ("P", "PA", "RGB", "RGBA"):
        for color_kind in ("rgb", "rgba", "short", "bad", "index"):
            for location in ("inside", "outside", "bad-coordinate"):
                image = image_type.new(mode, (2, 1))
                if mode in ("P", "PA"):
                    image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
                events = []

                class Number:
                    def __index__(self):
                        events.append(["index"])
                        return 7

                class Coordinate:
                    def __index__(self):
                        events.append(["coordinate"])
                        if location == "bad-coordinate":
                            raise ValueError("coordinate")
                        return 9 if location == "outside" else 1

                color = {"rgb": (10, 20, 30), "rgba": (10, 20, 30, 40),
                         "short": (10, 20), "bad": (10, "x", 30), "index": Number()}[color_kind]
                try:
                    image.putpixel((Coordinate(), 0), color)
                    result = ["ok"]
                except (ValueError, TypeError, RuntimeError, OSError, OverflowError, SystemError, IndexError) as error:
                    result = [type(error).__name__, str(error)]
                palette = image.getpalette() if mode in ("P", "PA") else None
                results.append([mode, color_kind, location, events, result, image.tobytes().hex(), palette])
    return results


# VERIFY: source=reviewed@2027-01-02/putpixel-palette-oracle; parity=pending; benchmark=n/a
def putpixel_palette_oracle():
    """Collect palette callback behavior in the isolated Pillow process."""
    program = (inspect.getsource(putpixel_palette_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putpixel_palette_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putpixel-palette-probe; parity=pending; benchmark=n/a
def probe_putpixel_palette(image_type, selector, expected):
    """Compare palette mutation and coordinate error ordering."""
    actual = putpixel_palette_cases(image_type)
    failures = [(a[:3], a[3:6], b[3:6]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutPixel palette callbacks differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putalpha-mask-boundaries; parity=pending; benchmark=n/a
def putalpha_mask_boundary_cases(image_type, core=None, selector="oracle"):
    """Capture bilevel and luma masks at vector boundaries across destination modes."""
    import hashlib

    channels = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
                "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
                "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
                "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    results = []
    for mode, count in channels.items():
        for width in (1, 15, 16, 17, 31, 32, 33):
            for mask_mode in ("1", "L"):
                size = (width, 2)
                raw = bytes((i * 37 + 11) & 255 for i in range(width * 2 * count))
                image = image_type.frombytes(mode, size, raw)
                if mode in ("P", "PA"):
                    image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
                mask = image_type.new(mask_mode, size)
                # putdata preserves noncanonical bilevel byte values in both APIs.
                mask.putdata([(0, 1, 127, 128, 254, 255)[i % 6] for i in range(width * 2)])
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    image.putalpha(mask)
                    palette = image.getpalette() if image.mode in ("P", "PA") else None
                    result = ["ok", image.mode, hashlib.sha256(image.tobytes()).hexdigest(),
                              hashlib.sha256(bytes(palette)).hexdigest() if palette else None]
                except (ValueError, TypeError, OSError, OverflowError, SystemError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = receipt.get("operation_telemetry", ())
                    if result[0] == "ok" and not any(
                        op.get("operation") in ("PutAlpha", "PutAlphaData")
                        for op in operations
                    ):
                        raise RuntimeError(f"{selector} PutAlpha {mode}/{width}/{mask_mode} omitted strategy")
                    if selector == "neon" and mode in ("L", "P", "LA", "PA", "RGB", "RGBA", "RGBX") and result[0] == "ok":
                        for op in operations:
                            if op.get("operation") != "PutAlphaData":
                                continue
                            for selection in op.get("strategy_selections", ()):
                                selected_mode = selection.get("mode")
                                if selected_mode not in ("LA", "PA", "RGB", "RGBA", "RGBX"):
                                    continue
                                if not core.has_declared_architecture("PutAlphaData", selected_mode):
                                    continue
                                pixels = width * 2
                                arch = "neon" if pixels >= 16 else "default"
                                if selection.get("architecture") != arch:
                                    raise RuntimeError(f"{selector} PutAlpha {mode}/{width} expected {arch}")
                                if arch == "neon" and (
                                    op.get("vector_block_count", 0) != pixels // 16
                                    or op.get("scalar_tail_count", 0) != pixels % 16
                                ):
                                    raise RuntimeError(f"{selector} PutAlpha {mode}/{width} omitted block proof")
                results.append([mode, width, mask_mode, result])
    return results


# VERIFY: source=reviewed@2027-01-02/putalpha-mask-boundary-oracle; parity=pending; benchmark=n/a
def putalpha_mask_boundary_oracle():
    """Capture mask boundary results in the isolated Pillow process."""
    program = (inspect.getsource(putalpha_mask_boundary_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putalpha_mask_boundary_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putalpha-mask-boundary-probe; parity=pending; benchmark=n/a
def probe_putalpha_mask_boundaries(image_type, core, selector, expected):
    """Compare alpha mask outputs and check execution receipts."""
    actual = putalpha_mask_boundary_cases(image_type, core, selector)
    failures = [(a[:3], a[3][:2], b[3][:2]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutAlpha mask boundaries differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putalpha-bilevel-samples; parity=pending; benchmark=n/a
def putalpha_bilevel_cases(image_type, core=None, selector="oracle"):
    """Check noncanonical bilevel source and mask samples through public writes."""
    results = []
    for width in (1, 15, 16, 17, 31, 32, 33, 65):
        for mask_mode in (None, "1", "L"):
            size = (width, 2)
            values = [(0, 1, 2, 127, 128, 254, 255)[i % 7] for i in range(width * 2)]
            image = image_type.new("1", size)
            image.putdata(values)
            if mask_mode is None:
                alpha = 137
            else:
                alpha = image_type.new(mask_mode, size)
                alpha.putdata(list(reversed(values)))
            if core is not None:
                core.take_pipeline_telemetry()
            try:
                image.putalpha(alpha)
                result = ["ok", image.mode, image.tobytes().hex()]
            except (ValueError, TypeError, OSError, OverflowError, SystemError) as error:
                result = [type(error).__name__, str(error)]
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                if result[0] == "ok" and not any(
                    op.get("operation") in ("PutAlpha", "PutAlphaData")
                    for op in receipt.get("operation_telemetry", ())
                ):
                    raise RuntimeError(f"{selector} bilevel PutAlpha {width}/{mask_mode} omitted strategy")
            results.append([width, mask_mode, result])
    return results


# VERIFY: source=reviewed@2027-01-02/putalpha-bilevel-oracle; parity=pending; benchmark=n/a
def putalpha_bilevel_oracle():
    """Capture bilevel source and mask results in isolated Pillow."""
    program = (inspect.getsource(putalpha_bilevel_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putalpha_bilevel_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putalpha-bilevel-probe; parity=pending; benchmark=n/a
def probe_putalpha_bilevel(image_type, core, selector, expected):
    """Compare bilevel alpha insertion and strategy receipts."""
    actual = putalpha_bilevel_cases(image_type, core, selector)
    failures = [(a[:2], a[2], b[2]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} bilevel PutAlpha differs in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-callback-order; parity=pending; benchmark=n/a
def putdata_callback_cases(image_type):
    """Capture public PutData callback ordering and the pixels left after faults."""
    results = []
    for mode in ("1", "L", "P", "LA", "RGB", "RGBA", "I", "F", "I;16", "I;16B"):
        for protocol in ("list", "tuple", "sequence", "iterator", "short", "long"):
            for fault in ("", "length", "iterate", "coerce"):
                image = image_type.new(mode, (3, 1))
                events = []
                values = []

                class Number:
                    def __float__(self):
                        events.append(["float", repr(image.getpixel((0, 0)))])
                        if fault == "coerce":
                            raise ValueError("coerce")
                        return 7.0

                    def __index__(self):
                        events.append(["index", repr(image.getpixel((0, 0)))])
                        if fault == "coerce":
                            raise ValueError("coerce")
                        return 7

                class Sequence:
                    def __len__(self):
                        events.append(["len"])
                        if fault == "length":
                            raise ValueError("length")
                        return 3

                    def __getitem__(self, index):
                        events.append(["item", index])
                        if fault == "iterate" and index == 1:
                            raise ValueError("iterate")
                        return values[index]

                class IteratorSequence(Sequence):
                    def __iter__(self):
                        events.append(["iter"])
                        for index, value in enumerate(values):
                            if fault == "iterate" and index == 1:
                                raise ValueError("iterate")
                            yield value

                def pixel(value):
                    if mode in ("LA", "RGB", "RGBA"):
                        count = {"LA": 2, "RGB": 3, "RGBA": 4}[mode]
                        return (value,) * count
                    return value

                values[:] = [pixel(3), pixel(Number()), pixel(9)]
                if protocol == "short":
                    values.pop()
                elif protocol == "long":
                    values.append(pixel(11))
                if protocol == "list":
                    data = values
                elif protocol == "tuple":
                    data = tuple(values)
                elif protocol == "iterator":
                    data = IteratorSequence()
                else:
                    data = Sequence()
                try:
                    image.putdata(data)
                    result = ["ok"]
                except (ValueError, TypeError, RuntimeError, OSError, OverflowError, SystemError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, protocol, fault, events, result, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-callback-oracle; parity=pending; benchmark=n/a
def putdata_callback_oracle():
    """Run the callback cases in the isolated Pillow interpreter."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_callback_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-callback-probe; parity=pending; benchmark=n/a
def probe_putdata_callbacks(image_type, selector, expected):
    """Compare callback order, error outcomes and partial writes."""
    import json

    actual = json.loads(json.dumps(putdata_callback_cases(image_type)))
    failures = [(a[:3], a[3:], b[3:]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutData callbacks differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-mode-callbacks; parity=pending; benchmark=n/a
def putdata_mode_callback_cases(image_type):
    """Observe mode changes made during public PutData protocol callbacks."""
    results = []
    for mode in ("L", "P", "RGB", "RGBA"):
        for phase in ("length", "iteration", "coercion"):
            for change in ("alpha", "palette"):
                image = image_type.new(mode, (3, 1))
                events = []

                def mutate():
                    events.append(["change", image.mode])
                    if change == "alpha":
                        image.putalpha(137)
                    else:
                        image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
                    events.append(["changed", image.mode])

                class Number:
                    def __float__(self):
                        events.append(["float", image.mode])
                        if phase == "coercion":
                            mutate()
                        return 7.0

                    def __index__(self):
                        events.append(["index", image.mode])
                        if phase == "coercion":
                            mutate()
                        return 7

                class Data:
                    def __len__(self):
                        events.append(["length", image.mode])
                        if phase == "length":
                            mutate()
                        return 3

                    def __getitem__(self, index):
                        if index >= 3:
                            raise IndexError
                        return value(index)

                    def __iter__(self):
                        events.append(["iteration", image.mode])
                        if phase == "iteration":
                            mutate()
                        for index in range(3):
                            yield value(index)

                def value(index):
                    item = Number() if index == 1 else index + 3
                    if mode == "RGB":
                        return (item, item, item)
                    if mode == "RGBA":
                        return (item, item, item, item)
                    return item

                try:
                    image.putdata(Data())
                    result = ["ok"]
                except (ValueError, TypeError, RuntimeError, OSError, OverflowError, SystemError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, phase, change, events, result, image.mode, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-mode-callbacks; parity=pending; benchmark=n/a
def putdata_mode_callback_oracle():
    """Run the mode-mutating callbacks against the isolated Pillow oracle."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_mode_callback_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_mode_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-mode-callbacks; parity=pending; benchmark=n/a
def probe_putdata_mode_callbacks(image_type, selector, expected):
    """Compare mode mutations, error ordering and remaining pixels."""
    import json

    actual = json.loads(json.dumps(putdata_mode_callback_cases(image_type)))
    failures = [(a[:3], a[3:], b[3:]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutData mode callbacks differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-bytes-subclass; parity=pending; benchmark=n/a
def putdata_bytes_subclass_cases(image_type):
    """Capture bytes-subclass sizing and iteration across pixel layouts."""
    results = []
    for mode in ("1", "L", "P", "LA", "RGB", "RGBA", "I", "F", "I;16", "I;16B"):
        for behavior in ("normal", "short", "long", "length-error", "iter-error"):
            image = image_type.new(mode, (3, 1))
            events = []

            class Data(bytes):
                def __len__(self):
                    events.append(["len"])
                    if behavior == "length-error":
                        raise ValueError("length")
                    return {"short": 1, "long": 5}.get(behavior, super().__len__())

                def __iter__(self):
                    events.append(["iter"])
                    if behavior == "iter-error":
                        raise ValueError("iteration")
                    return iter((3, 7, 11))

            try:
                image.putdata(Data(b"abc"))
                result = ["ok"]
            except (ValueError, TypeError, RuntimeError, OSError, OverflowError, SystemError) as error:
                result = [type(error).__name__, str(error)]
            results.append([mode, behavior, events, result, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-bytes-subclass-oracle; parity=pending; benchmark=n/a
def putdata_bytes_subclass_oracle():
    """Collect bytes-subclass behavior in the isolated Pillow process."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_bytes_subclass_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_bytes_subclass_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-bytes-subclass-probe; parity=pending; benchmark=n/a
def probe_putdata_bytes_subclass(image_type, selector, expected):
    """Compare bytes-subclass callback and output contracts."""
    actual = putdata_bytes_subclass_cases(image_type)
    failures = [(a[:2], a[2:], b[2:]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutData bytes subclasses differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-scale-boundaries; parity=pending; benchmark=n/a
def putdata_scale_cases(image_type, core=None, selector="oracle"):
    """Capture finite scaled writes at clipping and native sample boundaries."""
    results = []
    numbers = (-65537, -257, -256, -1, 0, 1, 127, 128, 255, 256, 257, 65535)
    for mode in ("1", "L", "P", "LA", "RGB", "RGBA", "I", "F", "I;16", "I;16B"):
        for width in (3, 16, 33):
            for scale, offset in ((1.0, 0.0), (0.5, 0.0), (-1.0, 255.0), (1.25, -0.5)):
                image = image_type.new(mode, (width, 2))
                values = [numbers[i % len(numbers)] for i in range(width * 2)]
                channels = {"LA": 2, "RGB": 3, "RGBA": 4}.get(mode)
                if channels:
                    values = [tuple((value + band * 53) & 255 for band in range(channels))
                              for value in values]
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    image.putdata(values, scale, offset)
                    result = ["ok", image.tobytes().hex()]
                except (ValueError, TypeError, OSError, OverflowError, SystemError) as error:
                    result = [type(error).__name__, str(error), image.tobytes().hex()]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    if result[0] == "ok":
                        selections = [s for op in receipt.get("operation_telemetry", ())
                                      for s in op.get("strategy_selections", ())]
                        if not selections or any(s["mode"] != mode for s in selections):
                            raise RuntimeError(f"{selector} PutData {mode}/{width} omitted selection")
                results.append([mode, width, scale, offset, result])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-scale-oracle; parity=pending; benchmark=n/a
def putdata_scale_oracle():
    """Collect finite scaled writes in the isolated Pillow process."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_scale_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_scale_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-scale-probe; parity=pending; benchmark=n/a
def probe_putdata_scale(image_type, core, selector, expected):
    """Compare scaled write outputs and verify selected strategies."""
    import json

    actual = json.loads(json.dumps(putdata_scale_cases(image_type, core, selector)))
    failures = [(a[:4], a[4][:2], b[4][:2]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} scaled PutData differs in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-sequence-mutation; parity=pending; benchmark=n/a
def putdata_sequence_mutation_cases(image_type):
    """Observe exact sequence mutation during per-pixel host coercion."""
    results = []
    for mode in ("L", "P", "I", "F", "LA", "RGB", "RGBA"):
        # Pillow's native list path can read beyond the list after shrinking
        # during coercion. Only exercise mutations that retain all entries.
        for mutation in ("replace", "append"):
            for container in ("list", "tuple"):
                image = image_type.new(mode, (3, 1))
                events = []
                values = []

                class Number:
                    def change(self):
                        events.append(["change", image.tobytes().hex()])
                        if mutation == "replace":
                            values[2] = pixel(99)
                        elif mutation == "append":
                            values.append(pixel(99))

                    def __float__(self):
                        self.change()
                        return 7.0

                    def __index__(self):
                        self.change()
                        return 7

                def pixel(value):
                    channels = {"LA": 2, "RGB": 3, "RGBA": 4}.get(mode)
                    return (value,) * channels if channels else value

                values[:] = [pixel(3), pixel(Number()), pixel(9)]
                data = values if container == "list" else tuple(values)
                try:
                    image.putdata(data)
                    result = ["ok"]
                except (ValueError, TypeError, RuntimeError, OSError, OverflowError,
                        SystemError, IndexError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, mutation, container, events, result, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-packed-rgb; parity=pending; benchmark=n/a
def putdata_packed_rgb_cases(image_type):
    """Observe packed RGB writes, including the fourth internal ink byte."""
    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    results = []
    inks = (-2**63, -65537, -1, 0, 1, 0x123456, 0xAB123456, 2**63 - 1)
    for size in ((1, 1), (9, 3), (33, 5)):
        count = size[0] * size[1]
        for length in (0, 1, count // 2, count):
            for container in (list, tuple):
                image = image_type.new("RGB", size, (19, 29, 39))
                shared = image.copy()
                image.putdata(container(inks[i % len(inks)] for i in range(length)), 0.5, 7)
                raw = Unconverted()
                raw.__dict__.update(image.__dict__)
                observed = image_type.new("CMYK", size)
                observed.paste(raw)
                results.append([size, length, container.__name__, image.tobytes().hex(),
                                observed.tobytes().hex(), shared.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-packed-rgb-oracle; parity=pending; benchmark=n/a
def putdata_packed_rgb_oracle():
    """Collect packed RGB outcomes from the isolated Pillow interpreter."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_packed_rgb_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_packed_rgb_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-packed-rgb-probe; parity=pending; benchmark=n/a
def probe_putdata_packed_rgb(image_type, core, selector, expected):
    """Compare packed RGB public writes and their retained physical lanes."""
    import json

    # Telemetry deliberately uses the ordinary materialization path. Disable
    # it here to exercise the owned-storage path, then restore the caller's
    # setting for the remaining strategy-receipt probes.
    previous = core.set_pipeline_telemetry(False)
    try:
        actual = json.loads(json.dumps(putdata_packed_rgb_cases(image_type)))
    finally:
        core.set_pipeline_telemetry(previous)
    failures = [(a[:3], a[3:5], b[3:5]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} packed RGB PutData differs in {len(failures)} cases: {failures[:3]}")


# VERIFY: source=reviewed@2027-01-02/scalar-alpha-callback; parity=pending; benchmark=n/a
def putalpha_scalar_callback_cases(image_type):
    """Capture scalar coercion, reentrant writes, and faults after promotion."""
    results = []
    for mode in ("L", "LA", "RGB", "RGBA", "RGBX", "RGBa", "P", "PA"):
        for outcome in ("value", "overflow", "raise"):
            image = image_type.new(mode, (3, 2))
            events = []

            class Alpha:
                def __index__(self):
                    events.append([image.mode, image.tobytes().hex()])
                    image.putpixel((0, 0), 1)
                    if outcome == "raise":
                        raise TypeError("alpha callback")
                    return 2**80 if outcome == "overflow" else 73

            try:
                image.putalpha(Alpha())
                result = ["ok"]
            except (ValueError, TypeError, OverflowError, OSError) as error:
                result = [type(error).__name__, str(error)]
            results.append([mode, outcome, events, result, image.mode, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/scalar-alpha-callback-oracle; parity=pending; benchmark=n/a
def putalpha_scalar_callback_oracle():
    """Collect scalar callback outcomes from the isolated Pillow process."""
    program = (inspect.getsource(putalpha_scalar_callback_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putalpha_scalar_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/scalar-alpha-callback-probe; parity=pending; benchmark=n/a
def probe_putalpha_scalar_callbacks(image_type, selector, expected):
    """Compare public scalar callback order and resulting pixels."""
    actual = putalpha_scalar_callback_cases(image_type)
    failures = [(a[:2], a[3:5], b[3:5]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutAlpha callbacks differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-sequence-mutation-oracle; parity=pending; benchmark=n/a
def putdata_sequence_mutation_oracle():
    """Run sequence mutation inputs in the isolated Pillow process."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_sequence_mutation_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_sequence_mutation_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-sequence-mutation-probe; parity=pending; benchmark=n/a
def probe_putdata_sequence_mutations(image_type, selector, expected):
    """Compare sequence mutation and partial-write results."""
    import json

    actual = json.loads(json.dumps(putdata_sequence_mutation_cases(image_type)))
    failures = [(a[:3], a[3:], b[3:]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutData sequence mutations differ in {len(failures)} cases: {failures[:5]}")
