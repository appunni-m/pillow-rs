"""Public Paste source/destination/mask contracts for native CPU runners."""

import inspect
import json
import subprocess
import sys


def paste_public_cases(image_type):
    """Capture destination pixels and metadata after Paste or a fault."""
    import hashlib

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    results = []
    for destination, channels in modes.items():
        for source in ("L", "LA", "P", "PA", "RGB", "RGBA", "RGBa", "CMYK", "LAB", "I;16"):
            for mask_mode in (None, "L", "1", "RGBA"):
                image = image_type.frombytes(destination, (7, 5), bytes(
                    (i * 37 + 11) % 256 for i in range(35 * channels)))
                patch = image_type.frombytes(source, (3, 2), bytes(
                    (i * 53 + 91) % 256 for i in range(6 * modes[source])))
                if destination in ("P", "PA"):
                    image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
                if source in ("P", "PA"):
                    patch.putpalette(bytes((i * 17 + 3) % 256 for i in range(768)))
                image.info["comment"] = b"destination"
                patch.info["comment"] = b"source"
                mask = image_type.new(mask_mode, (3, 2), 127) if mask_mode else None
                try:
                    image.paste(patch, (2, 1), mask)
                    palette = image.getpalette()
                    result = ["ok", image.mode, hashlib.sha256(image.tobytes()).hexdigest(),
                              hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                              repr(sorted(image.info.items()))]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([destination, source, mask_mode, result])
    return results


def paste_public_oracle_cases():
    """Collect the same public workflows from isolated Pillow."""
    program = (inspect.getsource(paste_public_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(paste_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_paste_public(image_type, selector, expected):
    """Compare destination state and public exceptions with Pillow."""
    actual = paste_public_cases(image_type)
    failures = [(observed[:3], observed[3][:2], reference[3][:2])
                for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} Paste differs in {len(failures)} cases: {failures[:8]}")


# VERIFY: source=reviewed@2027-01-02/paste-follow-on; parity=pending; benchmark=n/a
def paste_follow_on_cases(image_type):
    """Observe physical lanes through public operations and an unconverted Paste."""
    import hashlib
    from PIL import ImageChops, ImageOps

    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    def raw_view(image):
        wrapper = Unconverted()
        wrapper.__dict__.update(image.__dict__)
        return wrapper

    results = []
    for mode in ("RGB", "LA", "La", "PA", "YCbCr", "LAB", "HSV"):
        for width in (1, 7, 8, 9, 15, 16, 17, 33):
            size = (width, 3)
            raw = bytes((i * 37 + 11) & 255 for i in range(width * 3 * 4))
            source = image_type.frombytes("RGBA", size, raw)
            image = image_type.new(mode, size)
            if mode == "PA":
                image.putpalette(bytes(range(256)) * 3)
            image.paste(raw_view(source), (0, 0))
            other = image.copy()
            operations = (
                ("copy", lambda: image.copy()),
                ("imageops-invert", lambda: ImageOps.invert(image)),
                ("chops-invert", lambda: ImageChops.invert(image)),
                ("add", lambda: ImageChops.add(image, other)),
                ("subtract", lambda: ImageChops.subtract(image, other, 2, 7)),
                ("multiply", lambda: ImageChops.multiply(image, other)),
                ("screen", lambda: ImageChops.screen(image, other)),
                ("offset", lambda: ImageChops.offset(image, 1, 1)),
                ("invert-twice", lambda: ImageOps.invert(ImageChops.invert(image))),
            )
            for name, operation in operations:
                try:
                    output = operation()
                    destination = image_type.new("CMYK", size)
                    destination.paste(raw_view(output), (0, 0))
                    result = ["ok", hashlib.sha256(destination.tobytes()).hexdigest()]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, width, name, result])
    for mode in ("RGB", "LA", "La", "PA", "YCbCr", "LAB", "HSV"):
        for width in (7, 16, 17):
            size = (width + 2, 5)
            image = image_type.new(mode, size)
            if mode == "PA":
                image.putpalette(bytes(range(256)) * 3)
            initial = image_type.frombytes("RGBA", size, bytes(
                (i * 37 + 11) & 255 for i in range(size[0] * size[1] * 4)))
            image.paste(raw_view(initial), (0, 0))
            patch_size = (width, 3)
            patch = image_type.frombytes("RGBA", patch_size, bytes(
                (i * 53 + 91) & 255 for i in range(width * 3 * 4)))
            weights = bytes((i * 71) & 255 for i in range(width * 3))
            gray = image_type.frombytes("L", patch_size, weights)
            alpha = image_type.frombytes("RGBA", patch_size, bytes(
                value for weight in weights for value in (13, 29, 47, weight)))
            masks = (("L", gray), ("1", gray.convert("1", dither=0)),
                     ("RGBA", alpha), ("RGBa", alpha.convert("RGBa")))
            for mask_name, mask in masks:
                for offset in ((-2, 1), (1, -1)):
                    try:
                        output = image.copy()
                        output.paste(raw_view(patch), offset, mask)
                        destination = image_type.new("CMYK", size)
                        destination.paste(raw_view(output), (0, 0))
                        result = ["ok", hashlib.sha256(destination.tobytes()).hexdigest()]
                    except (ValueError, TypeError, OSError, OverflowError) as error:
                        result = [type(error).__name__, str(error)]
                    results.append([mode, width, [mask_name, list(offset)], result])
    for mode in ("RGB", "LA", "La", "PA", "YCbCr", "LAB", "HSV"):
        size = (19, 4)
        channels = 2 if mode in ("LA", "La", "PA") else 3
        source = image_type.frombytes(mode, size, bytes(
            (i * 43 + 17) & 255 for i in range(size[0] * size[1] * channels)))
        destination = image_type.new(mode, size)
        if mode == "PA":
            source.putpalette(bytes(range(256)) * 3)
            destination.putpalette(bytes(range(256)) * 3)
        altered = destination.copy()
        altered.paste(raw_view(image_type.frombytes("RGBA", size, bytes(
            (i * 29 + 7) & 255 for i in range(size[0] * size[1] * 4)))))
        for label, base in (("canonical", destination), ("retained", altered)):
            for weight in (0, 1, 127, 128, 254, 255):
                try:
                    output = base.copy()
                    output.paste(source, (-1, 1), image_type.new("L", size, weight))
                    observed = image_type.new("CMYK", size)
                    observed.paste(raw_view(output))
                    result = ["ok", hashlib.sha256(observed.tobytes()).hexdigest()]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, label, weight, result])
    # Constant physical padding must survive clipped copies and mask blends.
    for mode in ("RGB", "YCbCr", "LAB", "HSV"):
        for source_kind in ("new", "raw"):
            for mask_mode in (None, "1", "L", "RGBA", "RGBa"):
                size = (17, 4)
                destination = image_type.new(mode, size)
                source = (image_type.new(mode, size, (31, 63, 127))
                          if source_kind == "new" else
                          image_type.frombytes(mode, size, bytes(range(3)) * (17 * 4)))
                mask = (None if mask_mode is None else
                        image_type.new(mask_mode, size, 127))
                try:
                    destination.paste(source, (-1, 1), mask)
                    observed = image_type.new("CMYK", size)
                    observed.paste(raw_view(destination))
                    result = ["ok", hashlib.sha256(observed.tobytes()).hexdigest()]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, source_kind, mask_mode, result])
    return results


# VERIFY: source=reviewed@2027-01-02/paste-follow-on-oracle; parity=pending; benchmark=n/a
def paste_follow_on_oracle():
    """Collect the same physical-lane observations from isolated Pillow."""
    program = (inspect.getsource(paste_follow_on_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(paste_follow_on_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/paste-follow-on-probe; parity=pending; benchmark=n/a
def probe_paste_follow_on(image_type, selector, expected):
    """Compare composed public outputs, including retained physical lanes."""
    actual = paste_follow_on_cases(image_type)
    failures = [(a[:3], a[3], b[3]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Paste follow-on differs in {len(failures)} cases: {failures[:8]}")


def paste_captured_route_cases(image_type, receipts=None, selector=None):
    """Exercise Paste with a captured route after the global selector changes."""
    import hashlib
    from contextlib import nullcontext

    if receipts is not None:
        from pillow_rs import _core
        from pillow_rs.image import _execution_context_scope

    results = []
    for mode in ("L", "LA", "P", "PA", "RGB", "RGBA", "YCbCr", "HSV"):
        for mask_mode in (None, "L", "RGBA", "RGBa"):
            destination = image_type.new(mode, (37, 5))
            source = image_type.new(mode, (33, 3), 71)
            mask = image_type.new(mask_mode, source.size, 127) if mask_mode else None
            scope = None
            if receipts is not None:
                _core._set_migration_target_architecture(selector)
                context = destination._capture_execution_context()
                _core._set_migration_target_architecture("default")
                scope = _execution_context_scope(destination, context, override=True)
                receipts.take_pipeline_telemetry()
            with (scope if scope is not None else nullcontext()):
                try:
                    destination.paste(source, (2, 1), mask)
                    result = ["ok", hashlib.sha256(destination.tobytes()).hexdigest()]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                receipt = receipts.take_pipeline_telemetry() if receipts is not None else None
            if receipts is not None and result[0] == "ok":
                selections = [selection for op in (receipt or {}).get("operation_telemetry", ())
                              if op.get("operation") == "Paste"
                              for selection in op.get("strategy_selections", ())]
                if len(selections) != 1 or selections[0]["mode"] != mode:
                    raise RuntimeError(f"{selector} captured Paste {mode}/{mask_mode} lost its route")
            results.append([mode, mask_mode, result])
    if receipts is not None:
        _core._set_migration_target_architecture(selector)
    return results


def paste_captured_route_oracle():
    """Generate captured-route public Paste results with isolated Pillow."""
    program = (inspect.getsource(paste_captured_route_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(paste_captured_route_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_paste_captured_routes(image_type, receipts, selector, expected):
    """Verify public Paste output and retained CPU route selections."""
    actual = paste_captured_route_cases(image_type, receipts, selector)
    if actual != expected:
        raise RuntimeError(f"{selector} captured Paste differs from Pillow")


# VERIFY: source=reviewed@2027-01-02/paste-live-alias; parity=pending; benchmark=n/a
def paste_alias_cases(image_type, receipts=None, selector="default"):
    """Check live source and mask aliases through overlapping public Paste."""
    import hashlib

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}

    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    def physical_digest(image):
        if image.mode not in ("RGB", "LA", "La", "PA", "YCbCr", "LAB", "HSV"):
            return None
        raw = Unconverted()
        raw.__dict__.update(image.__dict__)
        observed = image_type.new("CMYK", image.size)
        observed.paste(raw)
        return hashlib.sha256(observed.tobytes()).hexdigest()

    results = []
    for mode, channels in modes.items():
        for offset in ((0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (2, 1), (-2, -1)):
            for kind in ("self", "self-1", "self-L", "self-LA", "self-RGBA",
                         "self-RGBa", "destination-mask", "source-mask"):
                image = image_type.frombytes(mode, (9, 5), bytes(
                    (i * 37 + 11) & 255 for i in range(45 * channels)))
                other = image_type.frombytes(mode, (9, 5), bytes(
                    (i * 53 + 91) & 255 for i in range(45 * channels)))
                if mode in ("P", "PA"):
                    image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
                    other.putpalette(bytes((i * 17 + 3) & 255 for i in range(768)))
                source = image if kind.startswith("self") else other
                if kind == "self":
                    mask = None
                elif kind.startswith("self-"):
                    mask_mode = kind[5:]
                    count = {"1": 1, "L": 1, "LA": 2, "RGBA": 4, "RGBa": 4}[mask_mode]
                    mask = image_type.frombytes(mask_mode, (9, 5), bytes(
                        (i * 71 + 13) & 255 for i in range(45 * count)))
                else:
                    mask = image if kind == "destination-mask" else other
                if receipts is not None:
                    receipts.take_pipeline_telemetry()
                try:
                    image.paste(source, offset, mask)
                    receipt = receipts.take_pipeline_telemetry() if receipts is not None else None
                    if receipts is not None and mask is not None and (
                        source is image or mask is image
                    ):
                        selections = [selection
                                      for op in (receipt or {}).get("operation_telemetry", ())
                                      if op.get("operation") == "Paste"
                                      for selection in op.get("strategy_selections", ())]
                        if len(selections) != 1 or selections[0]["architecture"] != "default":
                            raise RuntimeError(f"{selector} aliased Paste omitted ordered strategy")
                    result = ["ok", hashlib.sha256(image.tobytes()).hexdigest(),
                              physical_digest(image), hashlib.sha256(other.tobytes()).hexdigest()]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, list(offset), kind, result])
    return results


def paste_alias_oracle():
    """Collect the live-alias contract from isolated Pillow."""
    program = (inspect.getsource(paste_alias_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(paste_alias_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_paste_alias(image_type, receipts, selector, expected):
    """Verify overlapping Paste results and ordered CPU selection."""
    actual = paste_alias_cases(image_type, receipts, selector)
    failures = [(a[:3], a[3], b[3]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} aliased Paste differs in {len(failures)} cases: {failures[:6]}")


# VERIFY: source=reviewed@2027-01-02/paste-shared-rgb; parity=pending; benchmark=n/a
def paste_full_rgb_cases(image_type):
    """Check full-canvas RGB Paste and subsequent independent mutations."""
    import hashlib

    def state(image):
        return [image.mode, list(image.size), hashlib.sha256(image.tobytes()).hexdigest(),
                repr(sorted(image.info.items())), image.format]

    results = []
    for size in ((1, 1), (16, 16), (37, 5)):
        for source_first in (False, True):
            for position in ((0, 0), (1, 0), (-1, 1)):
                count = size[0] * size[1] * 3
                source = image_type.frombytes("RGB", size, bytes((i * 53 + 91) & 255 for i in range(count)))
                destination = image_type.frombytes("RGB", size, bytes((i * 37 + 11) & 255 for i in range(count)))
                source.info["comment"] = b"source"
                destination.info["comment"] = b"destination"
                destination.paste(source, position)
                before = (state(destination), state(source))
                first, second = (source, destination) if source_first else (destination, source)
                first.putpixel((0, 0), (7, 9, 13))
                middle = (state(destination), state(source))
                second.putpixel((0, 0), (19, 23, 29))
                results.append([list(size), source_first, list(position), before, middle,
                                (state(destination), state(source))])
    return results


def paste_full_rgb_oracle():
    """Collect full-canvas RGB mutation results from isolated Pillow."""
    program = (inspect.getsource(paste_full_rgb_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(paste_full_rgb_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_paste_full_rgb(image_type, core, selector, expected):
    """Check the shared-pixel route with telemetry disabled."""
    previous = core.set_pipeline_telemetry(False)
    try:
        actual = json.loads(json.dumps(paste_full_rgb_cases(image_type)))
    finally:
        core.set_pipeline_telemetry(previous)
    if actual != expected:
        raise RuntimeError(f"{selector} full RGB Paste mutation differs from Pillow")
