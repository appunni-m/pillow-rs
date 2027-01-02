"""Focused public Transform comparisons for native CPU strategies."""

from __future__ import annotations

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-01/transform-contract; parity=pending; benchmark=n/a
def transform_cases(image_type, core=None, selector="oracle"):
    """Capture public Transform pixels, palettes, metadata, and errors."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    methods = (
        ("affine", (1, 0.125, -0.5, -0.25, 1, 0.75)),
        ("extent", (-1.5, 0.25, 8.5, 6.75)),
        ("perspective", (1, 0.125, -0.5, -0.25, 1, 0.75, 0.0125, -0.025)),
        ("quad", (0, 0, 1, 6, 8, 5, 7, 0)),
        ("mesh", [((1, 1, 6, 5), (0, 0, 1, 6, 8, 5, 7, 0))]),
        ("empty_mesh", []),
    )
    results = []
    for mode in modes:
        if mode.startswith("I;16"):
            raw = bytes((i * 37 + 11) % 256 for i in range(9 * 7 * 2))
            image = image_type.frombytes(mode, (9, 7), raw)
        else:
            image = image_type.new(mode, (9, 7))
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
            for y in range(7):
                for x in range(9):
                    value = (x * 17 + y * 31 + 11) % 256
                    if mode in ("LA", "La", "PA"):
                        value = (value, 255 - value)
                    elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (value, (value + 23) % 256, (value + 47) % 256)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (value, (value + 23) % 256, (value + 47) % 256, 255 - value)
                    image.putpixel((x, y), value)
        image.info["transform_guard"] = "preserved"
        for method, data in methods:
            native_method = getattr(image_type.Transform, "MESH" if method == "empty_mesh"
                                    else method.upper())
            for size in ((8, 6), (0, 3), (4, 0)):
                for resample in (0, 2, 3):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        output = image.transform(size, native_method, data, resample)
                        palette = output.getpalette()
                        result = ["ok", output.mode, list(output.size),
                                  hashlib.sha256(output.tobytes()).hexdigest(),
                                  hashlib.sha256(bytes(palette)).hexdigest() if palette is not None else None,
                                  output.info.get("transform_guard")]
                    except (ValueError, TypeError, OverflowError, ZeroDivisionError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        operations = [item for item in receipt.get("operation_telemetry", [])
                                      if item.get("operation") == "Transform"]
                        if result[0] == "ok" and size == (8, 6) and method != "empty_mesh":
                            expected_mode = mode
                            if mode in ("LA", "RGBA") and resample != 0:
                                # The public conversion back consumes the lazy
                                # Transform receipt. Exercise its exact premultiplied
                                # child directly to audit the selected strategy.
                                expected_mode = {"LA": "La", "RGBA": "RGBa"}[mode]
                                child = image.convert(expected_mode)
                                child.tobytes()
                                core.take_pipeline_telemetry()
                                child.transform(size, native_method, data, resample).tobytes()
                                receipt = core.take_pipeline_telemetry() or {}
                                operations = [item for item in receipt.get("operation_telemetry", [])
                                              if item.get("operation") == "Transform"]
                            if (len(operations) != 1 or not operations[0].get("strategy_selections")
                                    or operations[0]["strategy_selections"][0]["mode"] != expected_mode):
                                raise RuntimeError(f"{selector} Transform {mode}/{method} omitted its strategy")
                    results.append([mode, method, size, resample, result])
    return results


# VERIFY: source=reviewed@2027-01-01/transform-probe; parity=pending; benchmark=n/a
def probe_transform(image_type, core, selector, expected):
    """Compare public Transform output and faults with the pinned oracle."""
    failures = [(actual[:4], actual[4][:2], reference[4][:2])
                for actual, reference in zip(transform_cases(image_type, core, selector),
                                             expected, strict=True)
                if json.dumps(actual) != json.dumps(reference)]
    if failures:
        raise RuntimeError(f"{selector} Transform differs in {len(failures)} cases: {failures[:12]}")


# VERIFY: source=reviewed@2027-01-01/transform-oracle; parity=pending; benchmark=n/a
def transform_oracle_cases():
    """Capture Transform results in the isolated Pillow process."""
    program = (inspect.getsource(transform_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transform_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/transform-float; parity=pending; benchmark=n/a
def transform_float_cases(image_type, core=None, selector="oracle"):
    """Capture raw F-mode samples at exceptional floating-point boundaries."""
    import struct

    bits = (0, 0x80000000, 1, 0x80000001, 0x3F800000, 0xBF800000,
            0x7F800000, 0xFF800000, 0x7FC00001, 0xFFC12345, 0x7F7FFFFF, 0x00800000)
    image = image_type.frombytes("F", (4, 3), struct.pack("<12I", *bits))
    methods = (
        ("AFFINE", (0.75, 0.125, -0.25, -0.125, 0.75, 0.5)),
        ("PERSPECTIVE", (0.75, 0.125, -0.25, -0.125, 0.75, 0.5, 0.01, -0.02)),
        ("QUAD", (0, 0, 0, 3, 4, 3, 4, 0)),
        ("MESH", [((0, 0, 5, 4), (0, 0, 0, 3, 4, 3, 4, 0))]),
    )
    results = []
    for method, data in methods:
        for resample in (0, 2, 3):
            if core is not None:
                core.take_pipeline_telemetry()
            output = image.transform((5, 4), getattr(image_type.Transform, method), data, resample)
            pixels = output.tobytes().hex()
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                operations = [item for item in receipt.get("operation_telemetry", [])
                              if item.get("operation") == "Transform"]
                if (len(operations) != 1 or not operations[0].get("strategy_selections")
                        or operations[0]["strategy_selections"][0]["mode"] != "F"):
                    raise RuntimeError(f"{selector} F Transform omitted its strategy")
            results.append([method, resample, pixels])
    return results


# VERIFY: source=reviewed@2027-01-01/transform-float-oracle; parity=pending; benchmark=n/a
def transform_float_oracle_cases():
    """Capture exceptional F-mode Transform results in isolated Pillow."""
    program = (inspect.getsource(transform_float_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transform_float_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/transform-float-probe; parity=pending; benchmark=n/a
def probe_transform_float(image_type, core, selector, expected):
    """Compare F-mode Transform sample bits with the pinned oracle."""
    failures = [(actual[:2], actual[2], reference[2])
                for actual, reference in zip(transform_float_cases(image_type, core, selector),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} F Transform differs in {len(failures)} cases: {failures[:3]}")


# VERIFY: source=reviewed@2027-01-01/transform-fill; parity=pending; benchmark=n/a
def transform_fill_cases(image_type, core=None, selector="oracle"):
    """Capture Transform fill colors and indexed palette precedence."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    colors = (None, 0, 17, 255, (17, 29), (17, 29, 43), (17, 29, 43, 59), "red", "invalid")
    results = []
    for mode in modes:
        for palette in ("absent", "attached") if mode in ("P", "PA") else ("absent",):
            image = image_type.new(mode, (3, 2))
            if palette == "attached":
                image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
                image.load()
            for color in colors:
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    output = image.transform((5, 4), image_type.Transform.AFFINE,
                                             (1, 0, -2, 0, 1, -1), fillcolor=color)
                    data = output.tobytes()
                    table = output.getpalette()
                    result = ["ok", output.mode, hashlib.sha256(data).hexdigest(),
                              hashlib.sha256(bytes(table)).hexdigest() if table is not None else None]
                except (ValueError, TypeError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    core.take_pipeline_telemetry()
                results.append([mode, palette, color, result])
    return results


# VERIFY: source=reviewed@2027-01-01/transform-fill-oracle; parity=pending; benchmark=n/a
def transform_fill_oracle_cases():
    """Capture fill-color outcomes in isolated Pillow."""
    program = (inspect.getsource(transform_fill_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transform_fill_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/transform-fill-probe; parity=pending; benchmark=n/a
def probe_transform_fill(image_type, core, selector, expected):
    """Compare public Transform fill outcomes and faults."""
    failures = [(actual[:3], actual[3], reference[3])
                for actual, reference in zip(transform_fill_cases(image_type, core, selector),
                                             expected, strict=True)
                if json.dumps(actual) != json.dumps(reference)]
    if failures:
        raise RuntimeError(f"{selector} Transform fills differ in {len(failures)} cases: {failures[:8]}")


# VERIFY: source=reviewed@2027-01-01/transform-vector-guards; parity=pending; benchmark=n/a
def transform_wide_cases(image_type, core=None, selector="oracle"):
    """Capture typed Transform results across vector and scalar tail widths."""
    import hashlib
    import struct

    results = []
    methods = (
        ("AFFINE", (0.875, 0.0625, -1.25, -0.03125, 0.9375, 0.75)),
        ("PERSPECTIVE", (0.875, 0.0625, -1.25, -0.03125, 0.9375, 0.75, 0.001, -0.002)),
        ("QUAD", (0, 0, 1, 11, 71, 12, 70, 0)),
        ("MESH", [((0, 0, 65, 9), (0, 0, 1, 11, 71, 12, 70, 0))]),
    )
    for mode in ("I", "F"):
        values = [((i * 7919) % 200003) - 100001 for i in range(71 * 12)]
        samples = (struct.pack("<" + "i" * len(values), *values) if mode == "I" else
                   struct.pack("<" + "f" * len(values), *(v / 8192 for v in values)))
        image = image_type.frombytes(mode, (71, 12), samples)
        for method, data in methods:
            for width in (15, 16, 17, 31, 32, 33, 65):
                for resample in (0, 2, 3):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    # Mesh record extent controls its vector admission.
                    method_data = ([((0, 0, width, 9), data[0][1])]
                                   if method == "MESH" else data)
                    output = image.transform((width, 9), getattr(image_type.Transform, method),
                                             method_data, resample)
                    digest = hashlib.sha256(output.tobytes()).hexdigest()
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        operations = [item for item in receipt.get("operation_telemetry", [])
                                      if item.get("operation") == "Transform"]
                        if len(operations) != 1 or not operations[0].get("strategy_selections"):
                            raise RuntimeError(f"{selector} wide {mode}/{method} omitted its strategy")
                        selection = operations[0]["strategy_selections"][0]
                        # Bilinear uses eight-lane interpolation blocks. Nearest
                        # uses sixteen-lane gathers for I and F MESH only.
                        available = core.has_declared_architecture("Transform", mode) if selector == "avx512f" else False
                        eligible = available and resample == 2 and width >= 8
                        eligible |= available and resample == 0 and width >= 16 and (mode == "I" or method == "MESH")
                        if selector == "avx512f" and (selection["architecture"] == selector) != eligible:
                            raise RuntimeError(
                                f"{selector} wide {mode}/{method}/{width}/{resample} "
                                f"selected {selection['architecture']} with eligibility {eligible}")
                    results.append([mode, method, width, resample, digest])
    return results


# VERIFY: source=reviewed@2027-01-01/transform-wide-oracle; parity=pending; benchmark=n/a
def transform_wide_oracle_cases():
    """Capture wide typed Transform results from isolated Pillow."""
    program = (inspect.getsource(transform_wide_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transform_wide_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/transform-wide-probe; parity=pending; benchmark=n/a
def probe_transform_wide(image_type, core, selector, expected):
    """Compare typed Transform vector boundaries and scalar tails."""
    failures = [(actual[:4], actual[4], reference[4])
                for actual, reference in zip(transform_wide_cases(image_type, core, selector),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} wide Transform differs in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/transform-palette-raw; parity=pending; benchmark=n/a
def transform_palette_cases(image_type, core=None, selector="oracle"):
    """Observe indexed Transform palette copies, realization, and callback order."""
    import hashlib
    from PIL import ImagePalette

    results = []
    for mode in ("P", "PA"):
        for state in ("absent", "empty", "clean", "dirty", "false", "copy-error",
                      "raw-rgba", "raw-la-transparent", "raw-pa-transparent",
                      "raw-la-rgba-transparent", "raw-bgr"):
            for method, data in (
                ("affine", (1, 0, -1, 0, 1, 0)),
                ("mesh", []),
                ("mesh", [((0, 0, 2, 1), (0, 0, 0, 1, 2, 1, 2, 0))]),
            ):
                events = []

                class ObservedPalette(ImagePalette.ImagePalette):
                    def __bool__(self):
                        events.append("bool")
                        return state != "false"

                    def copy(self):
                        events.append("copy")
                        if state == "copy-error":
                            raise ValueError("palette copy failed")
                        return super().copy()

                    def getdata(self):
                        events.append("getdata")
                        return super().getdata()

                raw = bytes((1, 2)) if mode == "P" else bytes((1, 255, 2, 128))
                image = image_type.frombytes(mode, (2, 1), raw)
                if state == "absent":
                    image.palette = None
                else:
                    palette = ObservedPalette(
                        palette=bytearray() if state == "empty" else bytearray((10, 20, 30, 40, 50, 60))
                    )
                    palette.dirty = int(state == "dirty")
                    if state.startswith("raw-"):
                        palette.rawmode = {"raw-rgba": "RGBA", "raw-la-transparent": "LA",
                                           "raw-pa-transparent": "PA", "raw-la-rgba-transparent": "LA",
                                           "raw-bgr": "BGR"}[state]
                        palette.palette = bytearray((10, 20, 30, 40, 50, 60, 70, 80))
                        palette.mode = "RGBA" if state in ("raw-rgba", "raw-la-rgba-transparent") else "RGB"
                        palette.dirty = 1
                        if state.endswith("transparent"):
                            image.info["transparency"] = 1
                    image.palette = palette
                if core is not None:
                    core.take_pipeline_telemetry()
                events.clear()
                try:
                    output = image.transform(
                        (3, 2), getattr(image_type.Transform, method.upper()), data,
                        fillcolor=(17, 29, 43) if mode == "P" else (17, 29),
                    )
                    before_load = list(events)
                    pixels = output.tobytes()
                    palette_data = output.getpalette()
                    result = [
                        "ok", output.mode, hashlib.sha256(pixels).hexdigest(),
                        hashlib.sha256(bytes(palette_data)).hexdigest() if palette_data is not None else None,
                        before_load, list(events), output.info.get("transparency"),
                    ]
                except (ValueError, TypeError, OverflowError) as error:
                    result = [type(error).__name__, str(error), list(events)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    if result[0] == "ok" and data:
                        if mode in ("LA", "RGBA") and resample:
                            child = image.convert(expected_mode)
                            child.tobytes()
                            core.take_pipeline_telemetry()
                            child.transform((5, 4), image_type.Transform.MESH, mesh, resample,
                                            fillcolor=fill).tobytes()
                            receipt = core.take_pipeline_telemetry() or {}
                        selections = [
                            selection
                            for operation in receipt.get("operation_telemetry", [])
                            if operation.get("operation") == "Transform"
                            for selection in operation.get("strategy_selections", [])
                        ]
                        if not selections or any(item["mode"] != mode for item in selections):
                            raise RuntimeError(f"{selector} Transform {mode}/{state} omitted its strategy")
                results.append([mode, state, method, bool(data), result])
    return results


# VERIFY: source=reviewed@2027-01-02/transform-palette-oracle; parity=pending; benchmark=n/a
def transform_palette_oracle_cases():
    """Capture indexed Transform behavior in isolated Pillow."""
    program = (inspect.getsource(transform_palette_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transform_palette_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/transform-palette-probe; parity=pending; benchmark=n/a
def probe_transform_palette(image_type, core, selector, expected):
    """Compare indexed Transform palette state and callback ordering."""
    failures = [(actual[:4], actual[4], reference[4])
                for actual, reference in zip(transform_palette_cases(image_type, core, selector),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} Transform palettes differ in {len(failures)} cases: {failures[:8]}")


# VERIFY: source=reviewed@2027-01-02/transform-exceptional-coordinates; parity=pending; benchmark=n/a
def transform_coordinate_cases(image_type, core=None, selector="oracle"):
    """Capture public Transform sampling with exceptional coefficients."""
    import hashlib

    results = []
    for mode in ("L", "P", "LA", "RGB", "RGBA", "I", "F", "I;16", "I;16L", "I;16B", "I;16N"):
        image = image_type.new(mode, (3, 2))
        for y in range(2):
            for x in range(3):
                value = 11 + x * 37 + y * 19
                pixel = ((value, 255 - value) if mode == "LA" else
                         (value, value + 1, value + 2) if mode == "RGB" else
                         (value, value + 1, value + 2, 255) if mode == "RGBA" else
                         float(value) if mode == "F" else value)
                image.putpixel((x, y), pixel)
        for value_name, value in (("nan", float("nan")), ("positive", float("inf")),
                                  ("negative", -float("inf"))):
            for method, data in (
                ("affine", (1, 0, value, 0, 1, 0)),
                ("perspective", (1, 0, 0, 0, 1, 0, value, 0)),
                ("quad", (value, 0, 0, 2, 3, 2, 3, 0)),
                ("mesh", [((0, 0, 3, 2), (value, 0, 0, 2, 3, 2, 3, 0))]),
            ):
                for resample in (0, 2, 3):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        output = image.transform((3, 2), getattr(image_type.Transform, method.upper()),
                                                 data, resample)
                        result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
                    except (ValueError, TypeError, OverflowError, ZeroDivisionError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        core.take_pipeline_telemetry()
                    results.append([mode, value_name, method, resample, result])
    return results


# VERIFY: source=reviewed@2027-01-02/transform-coordinate-oracle; parity=pending; benchmark=n/a
def transform_coordinate_oracle_cases():
    """Capture exceptional Transform coordinates in isolated Pillow."""
    program = (inspect.getsource(transform_coordinate_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transform_coordinate_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/transform-coordinate-probe; parity=pending; benchmark=n/a
def probe_transform_coordinates(image_type, core, selector, expected):
    """Compare public exceptional-coordinate outputs and errors."""
    failures = [(actual[:4], actual[4], reference[4])
                for actual, reference in zip(transform_coordinate_cases(image_type, core, selector),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} Transform coordinates differ in {len(failures)} cases: {failures[:8]}")


# VERIFY: source=reviewed@2027-01-02/transform-mesh-overlap; parity=pending; benchmark=n/a
def transform_mesh_overlap_cases(image_type, core=None, selector="oracle"):
    """Observe clipping and fill across successive public MESH records."""
    import hashlib

    meshes = (
        [((0, 0, 4, 3), (0, 0, 0, 3, 4, 3, 4, 0)),
         ((1, 1, 5, 4), (8, 8, 8, 11, 12, 11, 12, 8))],
        [((-2, -1, 4, 3), (-1, -1, -1, 4, 6, 4, 6, -1)),
         ((2, 0, 7, 4), (0.2, 0.3, 0.2, 4, 5, 4, 5, 0.3))],
        [((0, 0, 5, 4), (0.5, 0.5, 0.5, 3.5, 4.5, 3.5, 4.5, 0.5)),
         ((1, 0, 4, 4), (0, 0, 0, 4, 5, 4, 5, 0))],
    )
    results = []
    for mode in ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa",
                 "RGBX", "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16",
                 "I;16L", "I;16B", "I;16N"):
        image = image_type.new(mode, (5, 4))
        for y in range(4):
            for x in range(5):
                value = 11 + x * 21 + y * 13
                pixel = ((value, 255 - value) if mode in ("LA", "La", "PA") else
                         (value, value + 1, value + 2) if mode in ("RGB", "YCbCr", "LAB", "HSV") else
                         (value, value + 1, value + 2, 255) if mode in ("RGBA", "RGBa", "RGBX", "CMYK") else value)
                image.putpixel((x, y), pixel)
        for fill in (None, 0):
            for resample in (0, 2, 3):
                for mesh_index, mesh in enumerate(meshes):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        output = image.transform((5, 4), image_type.Transform.MESH, mesh,
                                                 resample, fillcolor=fill)
                        result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
                    except (ValueError, TypeError, OverflowError, ZeroDivisionError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        expected_mode = {"LA": "La", "RGBA": "RGBa"}.get(mode, mode) if resample else mode
                        if mode in ("LA", "RGBA") and resample:
                            child = image.convert(expected_mode)
                            child.tobytes()
                            core.take_pipeline_telemetry()
                            child.transform((5, 4), image_type.Transform.MESH, mesh, resample,
                                            fillcolor=fill).tobytes()
                            receipt = core.take_pipeline_telemetry() or {}
                        selections = [
                            selection
                            for operation in receipt.get("operation_telemetry", [])
                            if operation.get("operation") == "Transform"
                            for selection in operation.get("strategy_selections", [])
                        ]
                        if result[0] == "ok" and (not selections or any(
                            item["mode"] != expected_mode for item in selections
                        )):
                            raise RuntimeError(f"{selector} Transform mesh {mode} omitted its strategy")
                    results.append([mode, fill, resample, mesh_index, result])
    return results


# VERIFY: source=reviewed@2027-01-02/transform-mesh-oracle; parity=pending; benchmark=n/a
def transform_mesh_overlap_oracle_cases():
    """Capture overlapping public MESH outcomes in isolated Pillow."""
    program = (inspect.getsource(transform_mesh_overlap_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transform_mesh_overlap_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/transform-mesh-probe; parity=pending; benchmark=n/a
def probe_transform_mesh_overlap(image_type, core, selector, expected):
    """Compare overlapping public MESH outcomes with the reference."""
    failures = [(actual[:4], actual[4], reference[4])
                for actual, reference in zip(transform_mesh_overlap_cases(image_type, core, selector),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} Transform meshes differ in {len(failures)} cases: {failures[:8]}")
