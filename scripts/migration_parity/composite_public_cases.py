"""Compare public Blend and Composite outcomes with the pinned Pillow oracle."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/blend-vector-boundaries; parity=pending; benchmark=n/a
def blend_boundary_cases(image_type, core=None, selector="oracle"):
    """Capture Blend outputs around vector boundaries and float32 endpoints."""
    import hashlib
    import struct

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    pairs = [(mode, mode) for mode in modes] + [
        ("RGB", "HSV"), ("HSV", "RGB"), ("RGB", "YCbCr"), ("LAB", "RGB"),
        ("RGBA", "RGBa"), ("RGBa", "RGBX"), ("CMYK", "RGBA"), ("LA", "La"),
    ]

    def source(mode, width, seed):
        count = width * 2 * modes[mode]
        if mode == "F":
            raw = struct.pack(f"<{count}f", *((i * 37 + seed - 200) / 7 for i in range(count)))
        else:
            raw = bytes((i * 37 + seed) & 255 for i in range(count))
        image = image_type.frombytes(mode, (width, 2), raw)
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + seed) & 255 for i in range(768)))
        return image

    results = []
    for first, second in pairs:
        for width in (1, 7, 15, 16, 17, 31, 32, 33, 65):
            a, b = source(first, width, 11), source(second, width, 37)
            for alpha in (-0.5, 0.0, 0.09999999999999999, 0.5, 0.999999999,
                          1.0, 1.5, float("nan"), float("inf")):
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    output = image_type.blend(a, b, alpha)
                    palette = output.getpalette() if output.mode in ("P", "PA") else None
                    result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest(),
                              hashlib.sha256(bytes(palette)).hexdigest() if palette else None]
                except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    if result[0] == "ok":
                        selections = [s for op in receipt.get("operation_telemetry", ())
                                      if op.get("operation") == "BlendModule"
                                      for s in op.get("strategy_selections", ())]
                        if len(selections) != 1 or selections[0].get("mode") != first:
                            raise RuntimeError(f"{selector} Blend {first}/{second}/{width} omitted selection")
                results.append([first, second, width, repr(alpha), result])
    return results


# VERIFY: source=reviewed@2027-01-02/blend-vector-boundaries; parity=pending; benchmark=n/a
def blend_boundary_oracle_cases():
    """Capture the same boundary inputs from the isolated Pillow oracle."""
    program = (inspect.getsource(blend_boundary_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(blend_boundary_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/blend-vector-boundaries; parity=pending; benchmark=n/a
def probe_blend_boundaries(image_type, core, selector, expected):
    """Compare boundary outputs and validate the selected CPU strategy."""
    failures = [(a[:4], a[4], b[4])
                for a, b in zip(blend_boundary_cases(image_type, core, selector), expected, strict=True)
                if a != b]
    if failures:
        raise RuntimeError(f"{selector} Blend boundaries differ in {len(failures)} cases: {failures[:8]}")


# VERIFY: source=reviewed@2027-01-02/composite-preflight-order; parity=pending; benchmark=n/a
def probe_direct_composite(image_type, core, selector):
    """Check the native CompositeModule against the public composite result."""
    import hashlib

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}

    def source(mode, size, seed):
        raw = bytes((i * 37 + seed) & 255 for i in range(size[0] * size[1] * modes[mode]))
        image = image_type.frombytes(mode, size, raw)
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + seed) & 255 for i in range(768)))
        return image

    def observe(action):
        try:
            output = action()
            palette = output.getpalette() if output.mode in ("P", "PA") else None
            return ("ok", output.mode, output.size, hashlib.sha256(output.tobytes()).digest(),
                    bytes(palette) if palette is not None else None)
        except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
            return type(error).__name__, str(error)

    for mode in modes:
        for width in (1, 15, 16, 17, 33):
            size = (width, 2)
            foreground = source(mode, size, 11)
            destination = source(mode, size, 37)
            for mask_mode in ("1", "L", "LA", "RGBA", "RGBa"):
                mask = source(mask_mode, size, 71)
                expected = observe(lambda: image_type.composite(foreground, destination, mask))
                core.take_pipeline_telemetry()
                actual = observe(lambda: foreground.im._migration_direct_composite(
                    destination.im, mask.im))
                receipt = core.take_pipeline_telemetry() or {}
                if actual != expected:
                    raise RuntimeError(f"{selector} native CompositeModule {mode}/{mask_mode}/{size} differs")
                if actual[0] == "ok":
                    selections = [s for op in receipt.get("operation_telemetry", ())
                                  if op.get("operation") == "CompositeModule"
                                  for s in op.get("strategy_selections", ())]
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} native CompositeModule {mode} omitted selection")
    # Cross-mode requests use Paste's conversion and physical pixel rules.
    for source_mode in modes:
        for destination_mode in modes:
            foreground = source(source_mode, (17, 2), 11)
            for size in ((17, 2), (9, 1)):
                destination = source(destination_mode, size, 37)
                for mask_mode, mask_size in (("L", (17, 2)), ("L", (9, 1)),
                                             ("RGB", (17, 2)), ("RGB", (9, 1))):
                    mask = source(mask_mode, mask_size, 71)
                    expected = observe(lambda: image_type.composite(foreground, destination, mask))
                    core.take_pipeline_telemetry()
                    actual = observe(lambda: foreground.im._migration_direct_composite(
                        destination.im, mask.im))
                    core.take_pipeline_telemetry()
                    if actual != expected:
                        raise RuntimeError(f"{selector} native Composite {source_mode}/{destination_mode}/{size} "
                                           f"{mask_mode}/{mask_size} differs: {actual[:2]} vs {expected[:2]}")


# VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
def composite_public_cases(image_type, core=None, selector="oracle"):
    """Capture public pixel, palette, metadata and exception contracts."""
    import hashlib

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}

    def source(mode, size, seed):
        if mode == "F":
            import struct

            # Keep cross-mode conversions in the defined float-to-int range.
            # Pillow's C cast has platform-dependent results outside it;
            # Rust's explicit saturation contract is tested separately.
            count = size[0] * size[1]
            data = struct.pack("<" + "f" * count,
                               *((i * 37 + seed - 200) / 7 for i in range(count)))
        else:
            data = bytes((i * 37 + seed) % 256
                         for i in range(size[0] * size[1] * modes[mode]))
        image = image_type.frombytes(mode, size, data)
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + seed) % 256 for i in range(768)))
        image.info["comment"] = bytes([seed])
        return image

    def observe(action):
        try:
            output = action()
            palette = output.getpalette()
            return ["ok", output.mode, list(output.size),
                    hashlib.sha256(output.tobytes()).hexdigest(),
                    hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                    repr(sorted(output.info.items()))]
        except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
            return [type(error).__name__, str(error)]

    results = []
    for first in modes:
        a = source(first, (5, 3), 11)
        for second in modes:
            for size in ((5, 3), (3, 2)):
                b = source(second, size, 37)
                for alpha in (-0.5, 0.0, 0.1, 0.5, 0.999999999, 1.0, 1.5,
                              float("nan"), float("inf"), -float("inf"), 1e100):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    result = observe(lambda: image_type.blend(a, b, alpha))
                    if core is not None and result[0] == "ok":
                        receipt = core.take_pipeline_telemetry() or {}
                        operations = [item for item in receipt.get("operation_telemetry", [])
                                      if item.get("operation") == "BlendModule"]
                        selections = operations[0].get("strategy_selections", []) if operations else []
                        if len(selections) != 1 or selections[0].get("mode") != first:
                            raise RuntimeError(f"{selector} Blend {first}/{second} omitted its strategy")
                    results.append(["blend", first, second, size, repr(alpha),
                                    result])
                for mask_mode in ("L", "1", "RGBA", "RGB"):
                    for mask_size in ((5, 3), (3, 2)):
                        mask = source(mask_mode, mask_size, 71)
                        results.append(["composite", first, second, size, [mask_mode, mask_size],
                                        observe(lambda: image_type.composite(a, b, mask))])
        for mask_mode in modes:
            mask = source(mask_mode, (5, 3), 71)
            b = source(first, (5, 3), 37)
            results.append(["mask", first, mask_mode, (5, 3), None,
                            observe(lambda: image_type.composite(a, b, mask))])
    if core is not None:
        # Validate the final case under its own selector before switching routes.
        core.take_pipeline_telemetry()
    return results


def composite_public_oracle_cases():
    """Execute the same workflows in an isolated Pillow interpreter."""
    program = (inspect.getsource(composite_public_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(composite_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_composite_public(image_type, core, selector, expected):
    """Compare public Blend and Composite outputs and errors."""
    actual = json.loads(json.dumps(composite_public_cases(image_type, core, selector)))
    failures = [(observed[:5], observed[5][:2], reference[5][:2])
                for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} compositing differs in {len(failures)} cases: {failures[:8]}")
