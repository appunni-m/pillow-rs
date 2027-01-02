"""Compare public pixel writes, including protocol callbacks and palette effects."""

import inspect
import json
import subprocess
import sys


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
                    if result[0] == "ok" and not any(
                        op.get("operation") in ("PutAlpha", "PutAlphaData")
                        for op in receipt.get("operation_telemetry", ())
                    ):
                        raise RuntimeError(f"{selector} PutAlpha {mode}/{width}/{mask_mode} omitted strategy")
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
