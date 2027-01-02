"""Focused public parity and selection guards for native CPU strategies."""

from __future__ import annotations

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-01/point-public-contract; parity=pending; benchmark=n/a
def point_cases(image_type, core=None, selector="oracle"):
    """Capture public Point LUT, callable, mode and error behavior."""
    import hashlib
    import struct

    results = []
    for mode in ("1", "L", "P", "LA", "La", "PA", "RGB", "RGBA", "RGBa", "RGBX",
                 "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16"):
        count = 19 * 3
        if mode == "I":
            raw = struct.pack("<" + "i" * count, *(i * 17 - 300 for i in range(count)))
        elif mode == "F":
            raw = struct.pack("<" + "f" * count, *((i * 17 - 300) / 7 for i in range(count)))
        elif mode == "I;16":
            raw = struct.pack("<" + "H" * count, *(i * 997 for i in range(count)))
        elif mode == "1":
            raw = bytes((i * 37 + 11) % 256 for i in range(3 * 3))
        else:
            bands = {"L": 1, "P": 1, "LA": 2, "La": 2, "PA": 2, "RGB": 3,
                     "YCbCr": 3, "LAB": 3, "HSV": 3, "RGBA": 4, "RGBa": 4,
                     "RGBX": 4, "CMYK": 4}[mode]
            raw = bytes((i * 37 + 11) % 256 for i in range(count * bands))
            if bands == 3:
                # Pillow's explicit RGB point path leaves lookup lane 3
                # uninitialized. Compare only the three defined lanes.
                raw = bytes(value - 1 if value % 4 == 3 else value for value in raw)
            if bands == 2:
                # Explicit LA's packed lookup defines entries with residues
                # 0 and 1. Avoid the other entries in the reference.
                raw = bytes(value & 0xFD for value in raw)
        image = image_type.frombytes(mode, (19, 3), raw)
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
        targets = (None, "1", "L", "RGB", "F", mode)
        if mode in ("1", "L", "P"):
            targets += ("P", "LA", "La", "PA", "RGBA", "RGBa", "RGBX",
                        "CMYK", "YCbCr", "LAB", "HSV", "I")
        for target in dict.fromkeys(targets):
            kinds = ("byte-lut", "three-lut", "short-lut", "callable")
            if target == "I" and mode in ("1", "L", "P"):
                kinds += ("signed-lut",)
            for kind in kinds:
                calls = []
                def callback(value):
                    calls.append(value)
                    return value * 0.5 + 3
                lut = {"byte-lut": [(i * 73 + 19) % 256 for i in range(256)],
                       "three-lut": [(i * 73 + 19) % 256 for i in range(768)],
                       "short-lut": [1, 2, 3], "callable": callback,
                       "signed-lut": [i * 65537 - 8388608 for i in range(256)]}[kind]
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    output = image.point(lut, target)
                    palette = output.getpalette()
                    pixels = output.tobytes()
                    if target in ("LA", "La", "PA"):
                        # The explicit two-band path leaves alpha undefined.
                        pixels = pixels[::2]
                    result = ["ok", output.mode, hashlib.sha256(pixels).hexdigest(),
                              hashlib.sha256(bytes(palette)).hexdigest() if palette is not None else None]
                except (ValueError, TypeError, OverflowError, ZeroDivisionError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    core.take_pipeline_telemetry()
                results.append([mode, target, kind, result, len(calls)])
    return results


# VERIFY: source=reviewed@2027-01-01/point-public-oracle; parity=pending; benchmark=n/a
def point_oracle_cases():
    """Collect Point results from the isolated pinned Pillow oracle."""
    program = (inspect.getsource(point_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(point_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/point-public-probe; parity=pending; benchmark=n/a
def probe_point(image_type, core, selector, expected):
    """Compare public Point outcomes and callback counts."""
    failures = [(actual[:3], actual[3:], reference[3:])
                for actual, reference in zip(point_cases(image_type, core, selector),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} Point differs in {len(failures)} cases: {failures[:8]}")



# VERIFY: source=reviewed@2027-01-02/point-i-l; parity=pending; benchmark=n/a
def point_integer_luma_cases(image_type, core=None):
    """Capture I-to-L lookup behavior around clamp and vector boundaries."""
    import struct

    values = (-2147483648, -65536, -1, 0, 1, 127, 255, 256, 32767, 65534, 65535, 65536, 2147483647)
    lut = [((index * 73) ^ (index >> 7) ^ 19) & 255 for index in range(65536)]
    results = []
    for count in (1, 15, 16, 17, 31, 32, 33, 257):
        raw = struct.pack(f"={count}i", *(values[i % len(values)] for i in range(count)))
        image = image_type.frombytes("I", (count, 1), raw)
        if core is not None:
            core.take_pipeline_telemetry()
        output = image.point(lut, "L")
        pixels = output.tobytes()
        receipt = core.take_pipeline_telemetry() if core is not None else None
        results.append([count, output.mode, pixels.hex(), receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/point-i-l; parity=pending; benchmark=n/a
def point_integer_luma_oracle_cases():
    """Collect I-to-L lookup outputs from the isolated Pillow interpreter."""
    program = (inspect.getsource(point_integer_luma_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(point_integer_luma_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/point-i-l; parity=pending; benchmark=n/a
def probe_point_integer_luma(image_type, core, selector, expected):
    """Verify the I-to-L lookup and its selected architecture and vector tail."""
    for actual, reference in zip(point_integer_luma_cases(image_type, core), expected, strict=True):
        count, receipt = actual[0], actual[-1] or {}
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} I-to-L Point {count} differs from Pillow")
        operations = [op for op in receipt.get("operation_telemetry", ())
                      if op.get("operation") == "PointModeOutput"]
        selections = [selection for op in operations for selection in op.get("strategy_selections", ())]
        vector = selector == "avx512f" and count >= 16 and core.has_declared_architecture("PointModeOutput", "I")
        architecture = "avx512f" if vector else "default"
        if not selections or any(s["mode"] != "I" or s["architecture"] != architecture for s in selections):
            raise RuntimeError(f"{selector} I-to-L Point {count} selected the wrong strategy")
        if vector and not any(op.get("vector_block_count", 0) == count // 16
                              and op.get("scalar_tail_count", 0) == count % 16 for op in operations):
            raise RuntimeError(f"{selector} I-to-L Point {count} omitted vector/tail execution")

# VERIFY: source=reviewed@2027-01-01/point-l-rgb-oracle; parity=pending; benchmark=n/a
def probe_point_l_rgb(image_type: object, core: object, selector: str) -> None:
    """Verify L-to-RGB Point outputs and guarded architecture selections."""
    tables = [((sample * 73) + 19 + 61 * channel) & 255
              for channel in range(3) for sample in range(256)]
    for width in (1, 15, 16, 17, 4095, 4096, 4097):
        source = bytes((i * 37 + 11) % 256 for i in range(width))
        image = image_type.frombytes("L", (width, 1), source)
        for lut, expected_table in ((tables, tables),):
            expected = bytes(expected_table[channel * 256 + sample]
                             for sample in source for channel in range(3))
            core.take_pipeline_telemetry()
            output = image.point(lut, "RGB")
            actual = output.tobytes()
            receipt = core.take_pipeline_telemetry() or {}
            operations = [item for item in receipt.get("operation_telemetry", [])
                          if item.get("operation") == "PointModeOutput"]
            if output.mode != "RGB" or actual != expected or len(operations) != 1:
                raise RuntimeError(f"{selector} L-to-RGB Point {width} differs or omitted receipt")
            operation = operations[0]
            selections = operation.get("strategy_selections", [])
            if len(selections) != 1 or selections[0].get("mode") != "L":
                raise RuntimeError(f"{selector} L-to-RGB Point {width} omitted its selection")
            if selector == "avx512f":
                eligible = width >= 4096 and core.has_declared_architecture("PointModeOutput", "L")
                if (selections[0]["architecture"] == selector) != eligible:
                    raise RuntimeError(f"{selector} L-to-RGB Point {width} selected "
                                       f"{selections[0]['architecture']}, eligible={eligible}")
                if eligible and operation.get("vector_block_count", 0) != width // 16:
                    raise RuntimeError(f"{selector} L-to-RGB Point {width} omitted vector blocks")
        try:
            image.point(lambda value: min(value + 100, 255), "RGB")
        except ValueError as error:
            if str(error) != "wrong number of lut entries":
                raise
        else:
            raise RuntimeError(f"{selector} callable L-to-RGB Point accepted a short LUT")


# VERIFY: source=reviewed@2027-01-01/rotate-contract; parity=pending; benchmark=n/a
def rotate_cases(image_type, core=None, selector="oracle"):
    """Capture public rotation output across modes, filters and geometry."""
    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for mode in modes:
        if mode.startswith("I;16"):
            data = bytes((i * 37 + 11) % 256 for i in range(9 * 7 * 2))
            image = image_type.frombytes(mode, (9, 7), data)
        else:
            image = image_type.new(mode, (9, 7))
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
        for angle in (0, 90, 180, 270, 360, 17, -33, 89.5):
            for resample in (0, 2, 3):
                for expand in (False, True):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        output = image.rotate(angle, resample, expand)
                        result = ["ok", output.mode, list(output.size), output.tobytes().hex()]
                    except (ValueError, TypeError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        if result[0] == "ok" and angle in (17, -33, 89.5):
                            operations = [item for item in receipt.get("operation_telemetry", [])
                                          if item.get("operation") == "Rotate"]
                            selections = operations[0].get("strategy_selections", []) if operations else []
                            if len(selections) != 1 or selections[0].get("mode") != mode:
                                raise RuntimeError(f"{selector} Rotate {mode} omitted its strategy")
                    results.append([mode, angle, resample, expand, result])
    return results


# VERIFY: source=reviewed@2027-01-01/rotate-probe; parity=pending; benchmark=n/a
def probe_rotate(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native Rotate output and faults with the pinned Pillow oracle."""
    actual = rotate_cases(image_type, core, selector)
    failures = []
    for observed, reference in zip(actual, expected, strict=True):
        if observed == reference:
            continue
        detail = None
        if observed[4][0] == reference[4][0] == "ok":
            actual_bytes, expected_bytes = map(bytes.fromhex, (observed[4][3], reference[4][3]))
            detail = next(((i, a, b) for i, (a, b) in enumerate(zip(actual_bytes, expected_bytes))
                           if a != b), None)
        failures.append((observed[:4], observed[4][0], reference[4][0], detail))
    if failures:
        raise RuntimeError(f"{selector} Rotate differs from Pillow in {len(failures)} cases: "
                           f"{failures[:12]}")


# VERIFY: source=reviewed@2027-01-01/rotate-oracle; parity=pending; benchmark=n/a
def rotate_oracle_cases() -> list:
    """Capture public Rotate results in the isolated Pillow process."""
    program = (inspect.getsource(rotate_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(rotate_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/transpose-contract; parity=pending; benchmark=n/a
def transpose_cases(image_type, core=None, selector="oracle"):
    """Capture every public transpose method on native layouts and thin images."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for mode in modes:
        for size in ((19, 3), (1, 7), (0, 3)):
            if mode.startswith("I;16"):
                data = bytes((i * 37 + 11) % 256 for i in range(size[0] * size[1] * 2))
                image = image_type.frombytes(mode, size, data) if data else image_type.new(mode, size)
            else:
                image = image_type.new(mode, size)
                for y in range(size[1]):
                    for x in range(size[0]):
                        value = (x * 17 + y * 31 + 11) % 256
                        if mode in ("LA", "La", "PA"):
                            value = (value, 255 - value)
                        elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                            value = (value, (value + 23) % 256, (value + 47) % 256)
                        elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                            value = (value, (value + 23) % 256, (value + 47) % 256, 255 - value)
                        image.putpixel((x, y), value)
            for method in range(7):
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    output = image.transpose(method)
                    result = ["ok", output.mode, list(output.size),
                              hashlib.sha256(output.tobytes()).hexdigest()]
                except (ValueError, TypeError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "Transpose"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if result[0] == "ok" and (len(selections) != 1 or selections[0].get("mode") != mode):
                        raise RuntimeError(f"{selector} Transpose {mode} omitted its strategy")
                results.append([mode, size, method, result])
    return results


# VERIFY: source=reviewed@2027-01-01/transpose-probe; parity=pending; benchmark=n/a
def probe_transpose(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare public Transpose output and errors with the pinned Pillow oracle."""
    for observed, reference in zip(transpose_cases(image_type, core, selector), expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} Transpose {observed[:3]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/transpose-oracle; parity=pending; benchmark=n/a
def transpose_oracle_cases() -> list:
    """Capture public Transpose results in the isolated Pillow process."""
    program = (inspect.getsource(transpose_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transpose_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/crop-contract; parity=pending; benchmark=n/a
def crop_cases(image_type, core=None, selector="oracle"):
    """Capture public crop results, metadata and exact-mode execution receipts."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    boxes = ((1, 1, 66, 4), (2, 0, 10, 2), (1, 0, 8, 2), (1, 0, 9, 2),
             (1, 0, 10, 2), (0, 0, 1, 1), (-2, -1, 12, 3), (70, 3, 76, 7),
             (80, 8, 83, 11), (2, 1, 2, 3), (3, 2, 1, 3))
    results = []
    for mode in modes:
        if mode.startswith("I;16"):
            data = bytes((i * 37 + 11) % 256 for i in range(72 * 5 * 2))
            image = image_type.frombytes(mode, (72, 5), data)
        else:
            image = image_type.new(mode, (72, 5))
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
            for y in range(5):
                for x in range(72):
                    value = (x * 17 + y * 31 + 19) % 256
                    if mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (value, (value + 23) % 256, (value + 47) % 256)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (value, (value + 23) % 256, (value + 47) % 256, 255)
                    elif mode in ("LA", "La", "PA"):
                        value = (value, 255)
                    image.putpixel((x, y), value)
        image.info["crop_guard"] = "preserved"
        for box in boxes:
            if core is not None:
                core.take_pipeline_telemetry()
            try:
                output = image.crop(box)
                pixels = hashlib.sha256(output.tobytes()).hexdigest()
                palette = output.getpalette()
                palette = hashlib.sha256(bytes(palette)).hexdigest() if palette else None
                result = ["ok", output.mode, list(output.size), pixels, palette,
                          output.info.get("crop_guard")]
            except (ValueError, TypeError) as error:
                result = [type(error).__name__, str(error)]
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                if result[0] == "ok" and box in boxes[:6]:
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "Crop"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} Crop {mode} {box} omitted its strategy")
                    if (mode.startswith("I;16") and selections[0].get("architecture")
                            in ("sse2", "neon", "wasm_simd128")
                            and operations[0].get("vector_block_count", 0) < 1):
                        raise RuntimeError(f"{selector} Crop {mode} {box} omitted vector blocks")
            results.append([mode, list(box), result])
    return results


# VERIFY: source=reviewed@2027-01-01/crop-probe; parity=pending; benchmark=n/a
def probe_crop_modes(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare crop boundaries, native samples, palettes and metadata."""
    actual = crop_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} Crop {observed[0]} {observed[1]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/crop-oracle; parity=pending; benchmark=n/a
def crop_oracle_cases() -> list:
    """Run the same input construction in the isolated Pillow environment."""
    program = (inspect.getsource(crop_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(crop_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)



# VERIFY: source=reviewed@2027-01-02/crop-i16-rows; parity=pass@2027-01-02/native-arm64-crop-i16; benchmark=n/a
def crop_i16_row_cases(image_type, core=None):
    """Capture native I;16 crop rows at vector and tail boundaries."""
    import hashlib

    results = []
    for mode in ("I;16", "I;16L", "I;16B", "I;16N"):
        raw = bytes((i * 73 + (i // 5) * 11 + 19) & 255 for i in range(72 * 5 * 2))
        image = image_type.frombytes(mode, (72, 5), raw)
        for width in (1, 2, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65):
            if core is not None:
                core.take_pipeline_telemetry()
            output = image.crop((2, 1, 2 + width, 4))
            pixels = hashlib.sha256(output.tobytes()).hexdigest()
            receipt = core.take_pipeline_telemetry() if core is not None else None
            results.append([mode, width, output.mode, list(output.size), pixels, receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/crop-i16-rows; parity=pass@2027-01-02/native-arm64-crop-i16; benchmark=n/a
def crop_i16_row_oracle_cases():
    """Collect exact I;16 crop row outputs from pinned Pillow."""
    program = (inspect.getsource(crop_i16_row_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(crop_i16_row_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/crop-i16-rows; parity=pass@2027-01-02/native-arm64-crop-i16; benchmark=n/a
def probe_crop_i16_rows(image_type, core, selector, expected):
    """Verify row copy selections, block counts and exact I;16 pixels."""
    for actual, reference in zip(crop_i16_row_cases(image_type, core), expected, strict=True):
        mode, width, receipt = actual[0], actual[1], actual[-1] or {}
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} Crop {mode} width {width} differs from Pillow")
        operations = [op for op in receipt.get("operation_telemetry", ()) if op.get("operation") == "Crop"]
        selections = [s for op in operations for s in op.get("strategy_selections", ())]
        if len(selections) != 1 or selections[0].get("mode") != mode:
            raise RuntimeError(f"{selector} Crop {mode} width {width} omitted its selection")
        if selections[0]["architecture"] != "default":
            blocks = ((width * 2 + 15) // 16) * 3
            if not any(op.get("vector_block_count", 0) == blocks for op in operations):
                raise RuntimeError(f"{selector} Crop {mode} width {width} omitted row blocks")

# VERIFY: source=reviewed@2027-01-01/crop-coordinate-boundary; parity=pending; benchmark=n/a
def crop_coordinate_cases(image_type):
    """Capture public crop results at signed coordinate boundaries."""
    results = []
    for mode in ("L", "P", "PA", "RGB", "I;16", "F"):
        for size in ((5, 3), (1, 1), (0, 3), (5, 0), (0, 0)):
            image = image_type.new(mode, size)
            for axis in (0, 1):
                for delta in range(9):
                    origin = -(2**31) + delta
                    for extent in (0, 1):
                        box = ((origin, 0, origin + extent, 1) if axis == 0
                               else (0, origin, 1, origin + extent))
                        try:
                            output = image.crop(box)
                            result = ["ok", output.mode, list(output.size), output.tobytes().hex()]
                        except (ValueError, OverflowError) as error:
                            result = [type(error).__name__, str(error)]
                        results.append([mode, list(size), list(box), result])
    return results


# VERIFY: source=reviewed@2027-01-01/crop-coordinate-oracle; parity=pending; benchmark=n/a
def crop_coordinate_oracle_cases():
    """Capture coordinate-boundary results in the isolated Pillow process."""
    program = (inspect.getsource(crop_coordinate_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(crop_coordinate_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/crop-coordinate-probe; parity=pending; benchmark=n/a
def probe_crop_coordinates(image_type, selector, expected):
    """Compare signed crop boundary outcomes with the pinned Pillow oracle."""
    for observed, reference in zip(crop_coordinate_cases(image_type), expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} Crop coordinate {observed[:3]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/paste-i16-contract; parity=pending; benchmark=n/a
def paste_i16_cases(image_type, core=None, selector="oracle"):
    """Capture native I;16 paste across byte orders, masks and clipping."""
    import hashlib

    modes = ("I;16", "I;16L", "I;16B", "I;16N")
    regions = (((19, 5), (1, 1)), ((19, 5), (-3, -1)), ((19, 5), (16, 3)),
               ((2, 2), (0, 0)), ((7, 2), (2, 0)), ((8, 2), (2, 0)),
               ((9, 2), (2, 0)), ((1, 1), (30, 9)))
    results = []

    def source_image(mode, size, seed):
        data = bytes((i * 37 + seed) % 256 for i in range(size[0] * size[1] * 2))
        return image_type.frombytes(mode, size, data)

    def mask_image(mode, size):
        if mode is None:
            return None
        if mode == "1":
            return image_type.new(mode, size, 1)
        if mode == "RGBa":
            data = bytes((i * 47 + 13) % 256 for i in range(size[0] * size[1] * 4))
            return image_type.frombytes("RGBA", size, data).convert("RGBa")
        bands = {"L": 1, "LA": 2, "RGBA": 4}[mode]
        data = bytes((i * 47 + 13) % 256 for i in range(size[0] * size[1] * bands))
        return image_type.frombytes(mode, size, data)

    for destination in modes:
        for source in modes:
            for size, box in regions:
                for mask_mode in (None, "1", "L", "LA", "RGBA", "RGBa"):
                    target = source_image(destination, (23, 7), 5)
                    image = source_image(source, size, 11)
                    mask = mask_image(mask_mode, size)
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        target.paste(image, box, mask)
                        result = ["ok", target.mode, hashlib.sha256(target.tobytes()).hexdigest()]
                    except (ValueError, TypeError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        if result[0] == "ok" and box[0] < 23 and box[1] < 7:
                            operations = [item for item in receipt.get("operation_telemetry", [])
                                          if item.get("operation") == "Paste"]
                            selections = operations[0].get("strategy_selections", []) if operations else []
                            if len(selections) != 1 or selections[0].get("mode") != destination:
                                raise RuntimeError(f"{selector} I;16 Paste {destination}<-{source} "
                                                   f"{size} {box} {mask_mode} omitted its strategy")
                    results.append([destination, source, list(size), list(box), mask_mode, result])
    return results


# VERIFY: source=reviewed@2027-01-01/paste-i16-probe; parity=pending; benchmark=n/a
def probe_paste_i16(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare public I;16 paste output and errors with the pinned oracle."""
    actual = paste_i16_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} I;16 Paste {observed[:-1]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/paste-i16-oracle; parity=pending; benchmark=n/a
def paste_i16_oracle_cases() -> list:
    """Generate the same I;16 paste inputs in an isolated Pillow process."""
    program = (inspect.getsource(paste_i16_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(paste_i16_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/imageops-crop; parity=pending; benchmark=n/a
def imageops_crop_cases(image_type, imageops, core=None, selector="oracle"):
    """Capture public ImageOps crop geometry, faults and metadata."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    borders = (0, 1, 2, 3, 4, 5, -1, (1, 2), (1, 2, 3, 4), (1,), (), (1, 2, 3))
    results = []
    for mode in modes:
        image = image_type.new(mode, (8, 6))
        image.info["crop_guard"] = "preserved"
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
        for border in borders:
            if core is not None:
                core.take_pipeline_telemetry()
            try:
                output = imageops.crop(image, border)
                palette = output.getpalette()
                result = ["ok", output.mode, list(output.size),
                          hashlib.sha256(output.tobytes()).hexdigest(),
                          hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                          output.info.get("crop_guard")]
            except (ValueError, TypeError) as error:
                result = [type(error).__name__, str(error)]
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                if result[0] == "ok" and border == 1:
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "Crop"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} ImageOps Crop {mode} omitted its strategy")
            results.append([mode, border, result])
    return results


# VERIFY: source=reviewed@2027-01-01/imageops-crop-probe; parity=pending; benchmark=n/a
def probe_imageops_crop(image_type: object, imageops: object, core: object,
                        selector: str, expected: list) -> None:
    """Compare ImageOps crop public results and error order with Pillow."""
    actual = imageops_crop_cases(image_type, imageops, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        # JSON converts tuple borders into lists.
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} ImageOps Crop {observed[:2]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/imageops-crop-oracle; parity=pending; benchmark=n/a
def imageops_crop_oracle_cases() -> list:
    """Capture ImageOps crop results from the isolated Pillow oracle."""
    program = (inspect.getsource(imageops_crop_cases)
               + "\nimport json\nfrom PIL import Image, ImageOps"
               + "\nprint(json.dumps(imageops_crop_cases(Image, ImageOps)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/bbox-contract; parity=pending; benchmark=n/a
def bbox_cases(image_type, core=None, selector="oracle"):
    """Capture public bounding boxes for sparse pixels and alpha boundaries."""
    import struct

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for mode in modes:
        for position in ((0, 0), (64, 3), (7, 2), None):
            if mode.startswith("I;16"):
                data = bytearray(65 * 4 * 2)
                if position:
                    data[(position[1] * 65 + position[0]) * 2] = 23
                image = image_type.frombytes(mode, (65, 4), bytes(data))
            else:
                image = image_type.new(mode, (65, 4))
                if position:
                    value = 17
                    if mode in ("LA", "La", "PA"):
                        value = (17, 0)
                    elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (17, 0, 0)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (17, 0, 0, 0)
                    image.putpixel(position, value)
            for alpha in (True, False):
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    result = ["ok", image.getbbox(alpha_only=alpha)]
                except (ValueError, TypeError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "GetBBox"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} GetBBox {mode} omitted its strategy")
                results.append([mode, position, alpha, result])
    for bits in (0x80000000, 0x7FC00001, 0x7F800000, 0xFF800000, 1):
        image = image_type.frombytes("F", (3, 2), struct.pack("<6I", 0, 0, 0, 0, bits, 0))
        for alpha in (True, False):
            try:
                result = ["ok", image.getbbox(alpha_only=alpha)]
            except (ValueError, TypeError) as error:
                result = [type(error).__name__, str(error)]
            results.append(["Fbits", bits, alpha, result])
    return results


# VERIFY: source=reviewed@2027-01-01/bbox-probe; parity=pending; benchmark=n/a
def probe_bbox(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native GetBBox strategies with the pinned Pillow oracle."""
    actual = bbox_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} GetBBox {observed[:3]} differs from Pillow: "
                               f"{observed[3]} != {reference[3]}")


# VERIFY: source=reviewed@2027-01-01/bbox-oracle; parity=pending; benchmark=n/a
def bbox_oracle_cases() -> list:
    """Capture public GetBBox results from the isolated Pillow process."""
    program = (inspect.getsource(bbox_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(bbox_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/projection-derived; parity=pass@2027-01-02/native-arm64-projection-derived; benchmark=n/a
def projection_cases(image_type, core=None, selector="oracle"):
    """Capture public projection axes across layouts and vector boundaries."""
    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for mode in modes:
        for size in ((65, 4), (1, 1), (0, 3), (7, 2)):
            if mode.startswith("I;16"):
                data = bytes((i * 37 + 11) % 256 for i in range(size[0] * size[1] * 2))
                image = image_type.frombytes(mode, size, data) if size[0] else image_type.new(mode, size)
            else:
                image = image_type.new(mode, size)
                for y in range(size[1]):
                    for x in range(size[0]):
                        value = (x * 17 + y * 31) % 256 if (x + y) % 3 == 0 else 0
                        if mode in ("LA", "La", "PA"):
                            value = (value, 0)
                        elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                            value = (value, 0, 0)
                        elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                            value = (value, 0, 0, 0)
                        image.putpixel((x, y), value)
            if core is not None:
                core.take_pipeline_telemetry()
            try:
                result = ["ok", image.getprojection()]
            except (ValueError, TypeError) as error:
                result = [type(error).__name__, str(error)]
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                operations = [item for item in receipt.get("operation_telemetry", [])
                              if item.get("operation") == "GetProjection"]
                selections = operations[0].get("strategy_selections", []) if operations else []
                if len(selections) != 1 or selections[0].get("mode") != mode:
                    raise RuntimeError(f"{selector} GetProjection {mode} omitted its strategy")
                if (selections[0].get("architecture") != "default"
                        and operations[0].get("vector_block_count", 0) < 1):
                    raise RuntimeError(f"{selector} GetProjection {mode} omitted vector blocks")
            results.append([mode, size, result])
    source = image_type.frombytes("RGBA", (17, 5), bytes(
        (i * 37 + 17) % 256 for i in range(17 * 5 * 4)))
    for origin in ("L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
                   "CMYK", "YCbCr", "LAB", "HSV"):
        for mode in ("LA", "La", "PA", "RGB", "RGBX", "YCbCr", "LAB", "HSV"):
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
                    if core is not None:
                        core.take_pipeline_telemetry()
                    result = ["ok", image.getprojection()]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        operations = [item for item in receipt.get("operation_telemetry", [])
                                      if item.get("operation") == "GetProjection"]
                        selections = operations[0].get("strategy_selections", []) if operations else []
                        if len(selections) != 1 or selections[0].get("mode") != mode:
                            raise RuntimeError(f"{selector} derived projection omitted {mode} strategy")
                except (ValueError, TypeError, NotImplementedError) as error:
                    result = [type(error).__name__, str(error)]
                results.append(["derived", origin, mode, route, result])
    import random
    import struct
    random_values = random.Random(9021)
    for mode in ("I", "F", "I;16", "I;16L", "I;16B", "I;16N"):
        for width, height in ((1, 1), (2, 2), (3, 3), (5, 4), (15, 3),
                              (16, 3), (17, 3), (31, 4), (32, 4), (33, 4), (65, 3)):
            count = width * height
            if mode == "I":
                values = [random_values.choice((-2147483648, -1, 0, 0, 0, 1, 2147483647))
                          for _ in range(count)]
                data = struct.pack(f"={count}i", *values)
            elif mode == "F":
                values = [random_values.choice((-0.0, 0.0, 0.0, 1.0, -1.0, float("nan"), float("inf")))
                          for _ in range(count)]
                data = struct.pack(f"={count}f", *values)
            else:
                data = bytes(random_values.choice((0, 0, 0, 0, 1, 2, 128, 255))
                             for _ in range(count * 2))
            image = image_type.frombytes(mode, (width, height), data)
            if core is not None:
                core.take_pipeline_telemetry()
            result = ["ok", image.getprojection()]
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                operations = [item for item in receipt.get("operation_telemetry", [])
                              if item.get("operation") == "GetProjection"]
                selections = operations[0].get("strategy_selections", []) if operations else []
                if len(selections) != 1 or selections[0].get("mode") != mode:
                    raise RuntimeError(f"{selector} scalar projection omitted {mode} strategy")
            results.append(["scalar", mode, [width, height], result])
    return results


# VERIFY: source=reviewed@2027-01-01/projection-probe; parity=pending; benchmark=n/a
def probe_projection(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native GetProjection strategies with the pinned Pillow oracle."""
    actual = projection_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} GetProjection {observed[:2]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/projection-oracle; parity=pending; benchmark=n/a
def projection_oracle_cases() -> list:
    """Capture public GetProjection results from the isolated Pillow process."""
    program = (inspect.getsource(projection_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(projection_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/projection-fusion-receipt; parity=pass@2027-01-02/native-arm64-projection-fusion; benchmark=n/a
def projection_fusion_cases(image_type, receipts=None):
    """Compare sparse projection results and audit the fused strategy owner."""
    results = []
    for mode in ("RGB", "CMYK"):
        for size in ((1, 1), (17, 3), (33, 5), (65, 4)):
            width, height = size
            image = image_type.new(mode, size)
            colors = ((1, 2, 3), (0, 0, 0), (0, 7, 0)) if mode == "RGB" else (
                (1, 2, 3, 4), (0, 0, 0, 0), (0, 7, 0, 0)
            )
            writes = (((width - 1, height - 1), colors[0]), ((0, 0), colors[0]),
                      ((0, 0), colors[1]), ((width // 2, height // 2), colors[2]))
            if receipts is None:
                for xy, color in writes:
                    image.putpixel(xy, color)
                axes = image.getprojection()
            else:
                # Queue the same writes at the core boundary to exercise the
                # sparse terminal fusion that public Python putpixel loads.
                core_image = image._rust_image
                context = image._capture_execution_context()
                for xy, color in writes:
                    core_image.putpixel_mode(xy, color, {}, context)
                receipts.take_pipeline_telemetry()
                axes = core_image.getprojection(context)
                receipt = receipts.take_pipeline_telemetry() or {}
                operations = receipt.get("operation_telemetry", ())
                writes_reported = [op for op in operations if op.get("operation") == "PutPixel"]
                projections = [op for op in operations if op.get("operation") == "GetProjection"]
                if (len(writes_reported) != len(writes)
                        or any(op.get("strategy_selections") for op in writes_reported)
                        or len(projections) != 1
                        or len(projections[0].get("strategy_selections", ())) != 1
                        or projections[0]["strategy_selections"][0]["operation"] != "GetProjection"):
                    raise RuntimeError(f"{mode}/{size} misreported its fused projection strategy")
            results.append([mode, size, list(axes[0]), list(axes[1])])
    return results


def projection_fusion_oracle():
    """Collect sparse projection results from the isolated Pillow oracle."""
    program = (inspect.getsource(projection_fusion_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(projection_fusion_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


def probe_projection_fusion(image_type, receipts, selector, expected):
    """Check sparse projection outputs and receipt attribution together."""
    actual = projection_fusion_cases(image_type, receipts)
    if json.loads(json.dumps(actual)) != expected:
        raise RuntimeError(f"{selector} fused projection differs from Pillow")


# VERIFY: source=reviewed@2027-01-02/point-fusion-receipts; parity=pending; benchmark=n/a
def point_fusion_cases(image_type, core=None):
    """Compare composed point outputs and attribute the executed Eval kernel."""
    import hashlib
    from PIL import ImageOps

    results = []
    for mode, channels in (("L", 1), ("RGB", 3)):
        for size in ((1, 1), (7, 3), (16, 2), (33, 3)):
            data = bytes((i * 37 + 11) & 255 for i in range(size[0] * size[1] * channels))
            for bits in ((4, 3), (8, 8), (8, 3), (2, 5, 1)):
                image = image_type.frombytes(mode, size, data)
                if core is None:
                    for bit in bits:
                        image = ImageOps.posterize(image, bit)
                    pixels = image.tobytes()
                else:
                    result = image._rust_image
                    for bit in bits:
                        result = result._migration_direct_posterize(bit)
                    core.take_pipeline_telemetry()
                    result.load()
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = receipt.get("operation_telemetry", ())
                    identity = all(bit == 8 for bit in bits)
                    if len(operations) != len(bits) or any(op["operation"] != "Posterize" for op in operations):
                        raise RuntimeError(f"{mode}/{size}/{bits} lost point fusion receipt order")
                    for index, op in enumerate(operations):
                        selections = op.get("strategy_selections", ())
                        if identity or index < len(bits) - 1:
                            if selections or op["vector_block_count"] or op["scalar_tail_count"]:
                                raise RuntimeError(f"{mode}/{size}/{bits} attributed work to a composed LUT")
                        elif len(selections) != 1 or selections[0].get("operation") != "Eval":
                            raise RuntimeError(f"{mode}/{size}/{bits} omitted the fused Eval selection")
                    pixels = result.tobytes()
                results.append([mode, size, bits, hashlib.sha256(pixels).hexdigest()])
    return results


def point_fusion_oracle():
    """Collect composed point results from the isolated Pillow process."""
    program = (inspect.getsource(point_fusion_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(point_fusion_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


def probe_point_fusion(image_type, core, selector, expected):
    """Compare point results and check the actual fused strategy attribution."""
    actual = point_fusion_cases(image_type, core)
    if json.loads(json.dumps(actual)) != expected:
        raise RuntimeError(f"{selector} fused point output differs from Pillow")


# VERIFY: source=reviewed@2027-01-02/transpose-fusion-receipts; parity=pending; benchmark=n/a
def transpose_fusion_cases(image_type, core=None):
    """Check composed transpose pixels, identity and single-kernel receipts."""
    import hashlib

    results = []
    for mode, channels in (("L", 1), ("LA", 2), ("RGB", 3), ("RGBA", 4)):
        for size in ((1, 1), (7, 3), (33, 5)):
            data = bytes((i * 37 + 11) & 255 for i in range(size[0] * size[1] * channels))
            for first in range(7):
                for second in range(7):
                    image = image_type.frombytes(mode, size, data)
                    if core is None:
                        output = image.transpose(first).transpose(second)
                        pixels, out_size = output.tobytes(), list(output.size)
                    else:
                        output = image._rust_image.transpose(first).transpose(second)
                        core.take_pipeline_telemetry()
                        output.load()
                        receipt = core.take_pipeline_telemetry() or {}
                        operations = receipt.get("operation_telemetry", ())
                        if len(operations) != 2 or any(op["operation"] != "Transpose" for op in operations):
                            raise RuntimeError(f"{mode}/{size}/{first}/{second} lost transpose receipts")
                        initial, final = operations
                        if (initial["strategy_selections"] or initial["vector_block_count"]
                                or initial["scalar_tail_count"]):
                            raise RuntimeError("composed transpose attributed work to its first operation")
                        selections = final["strategy_selections"]
                        if not selections:
                            if any(op["path"] != "native-identity" for op in operations):
                                raise RuntimeError("transpose fusion omitted its executed selection")
                        elif len(selections) != 1 or selections[0]["operation"] != "Transpose":
                            raise RuntimeError("transpose fusion reported an incorrect selection")
                        pixels, out_size = output.tobytes(), list(output.size)
                    results.append([mode, list(size), first, second, out_size, hashlib.sha256(pixels).hexdigest()])
    return results


def transpose_fusion_oracle():
    """Collect composed transpose results from the isolated Pillow process."""
    program = (inspect.getsource(transpose_fusion_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(transpose_fusion_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


def probe_transpose_fusion(image_type, core, selector, expected):
    """Compare all method pairs with Pillow and audit their receipts."""
    actual = transpose_fusion_cases(image_type, core)
    if actual != expected:
        failures = [(a[:4], b[:4]) for a, b in zip(actual, expected, strict=True) if a != b]
        raise RuntimeError(f"{selector} transpose fusion differs in {len(failures)} cases: {failures[:4]}")





# VERIFY: source=reviewed@2027-01-02/histogram-coreonly-masks; parity=pass@2027-01-02/native-arm64-coreonly-histogram; benchmark=n/a
def probe_histogram_coreonly_masks(image_type, core, selector):
    """Check native multiband histogram bins and masks with independent bin counts."""
    import struct
    from scripts.migration_parity.target_output_contracts import (
        CORE_ONLY_CHANNELS, CORE_ONLY_RAW_MODES, _core_only_histogram_matrix_value,
    )

    for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES:
        channels = CORE_ONLY_CHANNELS[mode]
        is_float = mode in ("ImageRgb32F", "ImageRgba32F")
        values = ((float("nan"), -float("inf"), -1.0, -0.0, 0.0, 0.5, 1.0, float("inf"))
                  if is_float else (0, 1, 127, 128, 129, 256, 257, 32768, 65534, 65535))
        pixel_format = f"={channels}{'f' if is_float else 'H'}"
        for width in (1, 3, 15, 16, 17, 33):
            height = 3
            pixels = [struct.pack(pixel_format, *(values[(index * 3 + lane * 5) % len(values)]
                                                   for lane in range(channels)))
                      for index in range(width * height)]
            image = image_type.frombytes(mode, (width, height), b"".join(pixels))
            masks = (None, bytes(width * height),
                     bytes(255 if i % 3 == 0 else 0 for i in range(width * height)),
                     bytes((i * 37 + 1) & 255 for i in range(width * height)))
            for mask_bytes in masks:
                mask = (None if mask_bytes is None
                        else image_type.frombytes("L", (width, height), mask_bytes))
                included = b"".join(pixel for i, pixel in enumerate(pixels)
                                    if mask_bytes is None or mask_bytes[i] != 0)
                expected = _core_only_histogram_matrix_value(
                    mode, "f32n" if is_float else "u16n", included
                )
                core.take_pipeline_telemetry()
                actual = image.histogram(mask=mask)
                receipt = core.take_pipeline_telemetry() or {}
                operations = [op for op in receipt.get("operation_telemetry", ())
                              if op.get("operation") == "Histogram"]
                selections = [s for op in operations for s in op.get("strategy_selections", ())]
                if actual != expected or not selections or any(s["mode"] != mode for s in selections):
                    raise RuntimeError(f"{selector} {mode} histogram width {width} mask differs")

# VERIFY: source=reviewed@2027-01-02/histogram-scalar-extremes; parity=pass@2027-01-02/native-arm64-i32-extremes; benchmark=n/a
def histogram_scalar_cases(image_type, core=None):
    """Capture signed and float histogram scaling around bin and extrema boundaries."""
    import hashlib
    import struct

    values = {
        "I": (-1000000, -65536, -257, -256, -1, 0, 1, 127, 255, 256, 65535, 1000000),
        "F": (-1000.5, -255.9, -1.01, -0.5, -0.0, 0.01, 0.5, 1.0, 127.5, 255.9, 1000.5),
    }
    results = []
    for mode, samples in values.items():
        code = "i" if mode == "I" else "f"
        for count in (1, 2, 15, 16, 17, 33, 257):
            raw = struct.pack(f"={count}{code}", *(samples[i % len(samples)] for i in range(count)))
            image = image_type.frombytes(mode, (count, 1), raw)
            for extrema in (None, (-1000000, 1000000) if mode == "I" else (-1001.0, 1001.0),
                            (-256, 256) if mode == "I" else (-256.0, 256.0), (0, 0)):
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    bins = image.histogram(extrema=extrema)
                    result = ["ok", len(bins), hashlib.sha256(repr(bins).encode()).hexdigest()]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                receipt = core.take_pipeline_telemetry() if core is not None else None
                results.append([mode, count, extrema, result, receipt])
    import random
    random_values = random.Random(40)
    extremes = (-2147483648, -2147483647, -2000000000, -1073741824, -65536,
                -1, 0, 1, 65535, 1073741824, 2000000000, 2147483646, 2147483647)
    bounds = (None, (-2147483648, 2147483647), (-2147483648, 0),
              (-1, 2147483647), (-2000000000, 2000000000), (0, 1),
              (2147483646, 2147483647))
    for count in (1, 2, 3, 15, 16, 17, 33, 257):
        for pattern in range(12):
            samples = [random_values.choice(extremes) for _ in range(count)]
            image = image_type.frombytes("I", (count, 1), struct.pack(f"={count}i", *samples))
            for extrema in bounds:
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    bins = image.histogram(extrema=extrema)
                    result = ["ok", len(bins), hashlib.sha256(repr(bins).encode()).hexdigest()]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                receipt = core.take_pipeline_telemetry() if core is not None else None
                results.append(["I-extremes", [count, pattern], extrema, result, receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/histogram-scalar; parity=pending; benchmark=n/a
def histogram_scalar_oracle_cases():
    """Collect finite I and F histogram results from pinned Pillow."""
    program = (inspect.getsource(histogram_scalar_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(histogram_scalar_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/histogram-scalar; parity=pending; benchmark=n/a
def probe_histogram_scalar(image_type, core, selector, expected):
    """Compare scalar histogram outputs and require typed execution receipts."""
    for actual, reference in zip(histogram_scalar_cases(image_type, core), expected, strict=True):
        if json.dumps(actual[:-1]) != json.dumps(reference[:-1]):
            raise RuntimeError(f"{selector} scalar Histogram {actual[:3]} differs from Pillow")
        operations = [op for op in (actual[-1] or {}).get("operation_telemetry", ())
                      if op.get("operation") == "Histogram"]
        if actual[3][0] == "ok" and not any(
            selection.get("mode") == ("I" if actual[0] == "I-extremes" else actual[0])
            for op in operations for selection in op.get("strategy_selections", ())
        ):
            raise RuntimeError(f"{selector} scalar Histogram {actual[:3]} omitted its mode")

# VERIFY: source=reviewed@2027-01-02/histogram-i16-rows; parity=pass@2027-01-02/native-arm64-i16-histogram; benchmark=n/a
def histogram_i16_row_cases(image_type, core=None):
    """Capture I;16 histogram byte prefixes across row and mask boundaries."""
    import hashlib

    results = []
    for mode in ("I;16", "I;16L", "I;16B", "I;16N"):
        for width in (1, 2, 3, 4, 15, 16, 17, 33):
            height = 3
            raw = bytes((i * 73 + (i // 5) * 11 + 19) & 255 for i in range(width * height * 2))
            image = image_type.frombytes(mode, (width, height), raw)
            masks = (("none", None),
                     ("varying", bytes((i * 37 + 1) & 255 for i in range(width * height))),
                     ("sparse", bytes(255 if i % 3 == 0 else 0 for i in range(width * height))))
            for mask_kind, mask_bytes in masks:
                mask = (None if mask_bytes is None
                        else image_type.frombytes("L", (width, height), mask_bytes))
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    counts = image.histogram(mask=mask)
                    digest = hashlib.sha256(bytes().join(int(n).to_bytes(4, "little") for n in counts)).hexdigest()
                    result = ["ok", len(counts), digest]
                except (ValueError, TypeError, OSError) as error:
                    result = [type(error).__name__, str(error)]
                receipt = core.take_pipeline_telemetry() if core is not None else None
                results.append([mode, width, mask_kind, result, receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/histogram-i16-rows; parity=pass@2027-01-02/native-arm64-i16-histogram; benchmark=n/a
def histogram_i16_row_oracle_cases():
    """Collect I;16 row-prefix histogram outputs from pinned Pillow."""
    program = (inspect.getsource(histogram_i16_row_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(histogram_i16_row_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/histogram-i16-rows; parity=pass@2027-01-02/native-arm64-i16-histogram; benchmark=n/a
def probe_histogram_i16_rows(image_type, core, selector, expected):
    """Check typed I;16 histogram outputs and selected CPU routes."""
    for actual, reference in zip(histogram_i16_row_cases(image_type, core), expected, strict=True):
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} I;16 histogram {actual[:3]} differs from Pillow")
        receipt = actual[-1] or {}
        operations = [op for op in receipt.get("operation_telemetry", ())
                      if op.get("operation") == "Histogram"]
        if not operations or not any(op.get("strategy_selections") for op in operations):
            raise RuntimeError(f"{selector} I;16 histogram {actual[:3]} omitted its selection")

# VERIFY: source=reviewed@2027-01-01/histogram-contract; parity=pending; benchmark=n/a
def histogram_cases(image_type, core=None, selector="oracle"):
    """Capture public histogram bins, mask validation and extrema handling."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for mode in modes:
        if mode.startswith("I;16"):
            data = bytes((i * 37 + 11) % 256 for i in range(17 * 5 * 2))
            image = image_type.frombytes(mode, (17, 5), data)
        else:
            image = image_type.new(mode, (17, 5))
            for y in range(5):
                for x in range(17):
                    value = (x * 17 + y * 31) % 256
                    if mode in ("LA", "La", "PA"):
                        value = (value, 255 - value)
                    elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (value, (value + 31) % 256, (value + 63) % 256)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (value, (value + 31) % 256, (value + 63) % 256, 255 - value)
                    image.putpixel((x, y), value)
        for mask_kind in (None, "1", "L", "LA", "RGBA", "badsize"):
            mask = None
            if mask_kind == "badsize":
                mask = image_type.new("L", (16, 5))
            elif mask_kind is not None:
                mask = image_type.new(mask_kind, (17, 5))
                for y in range(5):
                    for x in range(17):
                        value = (x * 29 + y * 13) % 256
                        if mask_kind == "LA":
                            value = (value, 255 - value)
                        elif mask_kind == "RGBA":
                            value = (value, value, value, 255 - value)
                        mask.putpixel((x, y), value)
            for extrema in (None, (0, 255), (-10, 300)):
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    bins = image.histogram(mask=mask, extrema=extrema)
                    result = ["ok", len(bins), hashlib.sha256(repr(bins).encode()).hexdigest()]
                except (ValueError, TypeError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "Histogram"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if result[0] == "ok" and (len(selections) != 1 or selections[0].get("mode") != mode):
                        raise RuntimeError(f"{selector} Histogram {mode} omitted its strategy")
                results.append([mode, mask_kind, extrema, result])
    return results


# VERIFY: source=reviewed@2027-01-01/histogram-probe; parity=pending; benchmark=n/a
def probe_histogram(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native Histogram strategies with the pinned Pillow oracle."""
    actual = histogram_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} Histogram {observed[:3]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/histogram-oracle; parity=pending; benchmark=n/a
def histogram_oracle_cases() -> list:
    """Capture public Histogram results from the isolated Pillow process."""
    program = (inspect.getsource(histogram_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(histogram_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/alpha-composite-uniform; parity=pass@2027-01-02/alpha-uniform-arm64; benchmark=n/a
def alpha_composite_cases(image_type, core=None, selector="oracle"):
    """Capture public alpha compositing outputs and unsupported-mode errors."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")

    def source(mode, size, seed):
        if mode.startswith("I;16"):
            data = bytes((i * 37 + seed) % 256 for i in range(size[0] * size[1] * 2))
            return image_type.frombytes(mode, size, data) if data else image_type.new(mode, size)
        image = image_type.new(mode, size)
        for y in range(size[1]):
            for x in range(size[0]):
                value = (x * 17 + y * 31 + seed) % 256
                if mode in ("LA", "La", "PA"):
                    value = (value, 255 - value)
                elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                    value = (value, (value + 23) % 256, (value + 47) % 256)
                elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                    value = (value, (value + 23) % 256, (value + 47) % 256, 255 - value)
                image.putpixel((x, y), value)
        return image

    results = []
    for first in modes:
        for second in (first, "LA", "RGBA"):
            for size in ((19, 3), (1, 1), (0, 3), (15, 2), (16, 2), (17, 2),
                         (31, 2), (32, 2), (33, 2)):
                a, b = source(first, size, 11), source(second, size, 37)
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    output = image_type.alpha_composite(a, b)
                    result = ["ok", output.mode, list(output.size),
                              hashlib.sha256(output.tobytes()).hexdigest()]
                except (ValueError, TypeError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "AlphaComposite"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if result[0] == "ok" and (len(selections) != 1 or selections[0].get("mode") != first):
                        raise RuntimeError(f"{selector} AlphaComposite {first} omitted its strategy")
                results.append([first, second, size, result])
    # Exhaust every source/destination alpha pair with varying color values.
    for mode, channels in (("LA", 2), ("RGBA", 4)):
        left, right = bytearray(), bytearray()
        for source_alpha in range(256):
            for destination_alpha in range(256):
                for channel in range(channels - 1):
                    left.append((source_alpha * 37 + destination_alpha * 13 + channel * 71) & 255)
                    right.append((source_alpha * 17 + destination_alpha * 29 + channel * 47) & 255)
                left.append(source_alpha)
                right.append(destination_alpha)
        a = image_type.frombytes(mode, (256, 256), bytes(left))
        b = image_type.frombytes(mode, (256, 256), bytes(right))
        if core is not None:
            core.take_pipeline_telemetry()
        output = image_type.alpha_composite(a, b)
        digest = hashlib.sha256(output.tobytes()).hexdigest()
        if core is not None:
            receipt = core.take_pipeline_telemetry() or {}
            selections = [selection for item in receipt.get("operation_telemetry", ())
                          if item.get("operation") == "AlphaComposite"
                          for selection in item.get("strategy_selections", ())]
            if len(selections) != 1 or selections[0].get("mode") != mode:
                raise RuntimeError(f"{selector} AlphaComposite {mode} omitted selection")
        results.append([mode, mode, "all-alpha-pairs", ["ok", mode, [256, 256], digest]])
    # Exercise uniform native pixels and each side's first/last mismatch.
    # These also guard the scalar path when only one input is uniform.
    for mode, colors in (("LA", ((37, 83), (193, 127))),
                         ("RGBA", ((37, 71, 109, 83), (193, 151, 43, 127)))):
        for size in ((1, 1), (7, 3), (16, 2), (33, 5), (257, 3)):
            for changed_side, position in ((None, None), (0, (0, 0)), (1, (0, 0)),
                                           (0, (size[0] - 1, size[1] - 1)),
                                           (1, (size[0] - 1, size[1] - 1))):
                images = [image_type.new(mode, size, color) for color in colors]
                if changed_side is not None:
                    images[changed_side].putpixel(position, tuple(reversed(colors[changed_side])))
                if core is not None:
                    core.take_pipeline_telemetry()
                output = image_type.alpha_composite(*images)
                digest = hashlib.sha256(output.tobytes()).hexdigest()
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    selections = [s for op in receipt.get("operation_telemetry", ())
                                  if op.get("operation") == "AlphaComposite"
                                  for s in op.get("strategy_selections", ())]
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} uniform AlphaComposite omitted selection")
                results.append([mode, mode, [list(size), changed_side, position],
                                ["ok", mode, list(size), digest]])
    # Observe physical LA lanes as well as logical pixels through a compatible paste.
    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    for size in ((1, 1), (17, 3), (33, 2)):
        for source_alpha, destination_alpha in ((0, 255), (1, 0), (83, 127), (255, 19)):
            for varying in (False, True):
                a = image_type.new("LA", size, (37, destination_alpha))
                b = image_type.new("LA", size, (193, source_alpha))
                if varying:
                    b.putpixel((0, 0), (99, (source_alpha + 1) & 255))
                if core is not None:
                    core.take_pipeline_telemetry()
                output = image_type.alpha_composite(a, b)
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    selections = [s for op in receipt.get("operation_telemetry", ())
                                  if op.get("operation") == "AlphaComposite"
                                  for s in op.get("strategy_selections", ())]
                    if len(selections) != 1 or selections[0].get("mode") != "LA":
                        raise RuntimeError(f"{selector} AlphaComposite LA omitted selection")
                raw_view = Unconverted()
                raw_view.__dict__.update(output.__dict__)
                physical = image_type.new("CMYK", size)
                physical.paste(raw_view)
                digest = hashlib.sha256(output.tobytes() + physical.tobytes()).hexdigest()
                results.append(["LA", "LA", [list(size), source_alpha, destination_alpha, varying],
                                ["ok", "LA", list(size), digest]])
    return results


# VERIFY: source=reviewed@2027-01-01/alpha-composite-probe; parity=pending; benchmark=n/a
def probe_alpha_composite(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native AlphaComposite results and failures with Pillow."""
    actual = alpha_composite_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} AlphaComposite {observed[:3]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/alpha-composite-oracle; parity=pending; benchmark=n/a
def alpha_composite_oracle_cases() -> list:
    """Capture AlphaComposite results from the isolated Pillow process."""
    program = (inspect.getsource(alpha_composite_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(alpha_composite_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/resize-contract; parity=pending; benchmark=n/a
def resize_box_cases(image_type, core=None, selector="oracle"):
    """Capture public Resize box, pass-elision, alpha and float boundary outputs."""
    import hashlib
    import struct

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    boxes = (None, (0, 0, 11, 9), (1, 2, 10, 8), (0.5, 1.25, 10.5, 8.5),
             (0, 2, 11, 8), (1, 0, 10, 9))
    sizes = ((11, 9), (11, 5), (6, 9), (5, 4), (15, 13))
    results = []
    for mode in modes:
        if mode.startswith("I;16"):
            raw = bytes((i * 37 + 11) % 256 for i in range(11 * 9 * 2))
            image = image_type.frombytes(mode, (11, 9), raw)
        elif mode == "F":
            samples = [((i * 17) % 101 - 50) / 7 for i in range(11 * 9)]
            image = image_type.frombytes(mode, (11, 9), struct.pack("=" + "f" * len(samples), *samples))
        else:
            image = image_type.new(mode, (11, 9))
            for y in range(9):
                for x in range(11):
                    value = (x * 17 + y * 31 + 11) % 256
                    if mode in ("LA", "La", "PA"):
                        value = (value, 255 - value)
                    elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (value, (value + 23) % 256, (value + 47) % 256)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (value, (value + 23) % 256, (value + 47) % 256, 255 - value)
                    image.putpixel((x, y), value)
        sources = [("finite", image)]
        if mode == "F":
            samples[0:5] = [float("nan"), float("inf"), -float("inf"), -0.0, 0.0]
            raw = struct.pack("=" + "f" * len(samples), *samples)
            sources.append(("nonfinite", image_type.frombytes(mode, (11, 9), raw)))
        for pattern, source in sources:
            for size in sizes:
                for box in boxes:
                    for resample in (0, 2, 3):
                        if core is not None:
                            core.take_pipeline_telemetry()
                        try:
                            output = source.resize(size, resample, box=box)
                            result = ["ok", output.mode, list(output.size),
                                      hashlib.sha256(output.tobytes()).hexdigest()]
                        except (ValueError, TypeError, OverflowError) as error:
                            result = [type(error).__name__, str(error)]
                        if core is not None:
                            receipt = core.take_pipeline_telemetry() or {}
                            operations = [item for item in receipt.get("operation_telemetry", [])
                                          if item.get("operation") in ("Resize", "ResizeBoxed")]
                            if result[0] == "ok" and size != (11, 9) and not operations:
                                raise RuntimeError(f"{selector} Resize {mode} omitted its strategy")
                        results.append([mode, pattern, size, box, resample, result])
    return results


# VERIFY: source=reviewed@2027-01-01/resize-probe; parity=pending; benchmark=n/a
def probe_resize_boxes(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare boxed Resize outputs and errors with the pinned Pillow oracle."""
    failures = [observed[:5] for observed, reference in zip(
        resize_box_cases(image_type, core, selector), expected, strict=True)
        if json.dumps(observed) != json.dumps(reference)]
    if failures:
        raise RuntimeError(f"{selector} Resize differs from Pillow in {len(failures)} cases: "
                           f"{failures[:12]}")


# VERIFY: source=reviewed@2027-01-01/resize-oracle; parity=pending; benchmark=n/a
def resize_box_oracle_cases() -> list:
    """Capture boxed Resize results from the isolated Pillow process."""
    program = (inspect.getsource(resize_box_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(resize_box_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/putalpha-contract; parity=pending; benchmark=n/a
def putalpha_cases(image_type, core=None, selector="oracle"):
    """Capture public alpha replacement, promotion, and fault outcomes."""
    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    samples = {
        "LA": (40, 100), "La": (40, 100), "PA": (20, 100),
        "RGB": (20, 40, 60), "RGBA": (20, 40, 60, 100),
        "RGBa": (20, 40, 60, 100), "RGBX": (20, 40, 60, 100),
        "CMYK": (20, 40, 60, 100), "YCbCr": (50, 120, 140),
        "LAB": (50, 120, 140), "HSV": (50, 120, 140),
        "I": 1234, "F": 1.25, "I;16": 1234, "I;16L": 1234,
        "I;16B": 1234, "I;16N": 1234,
    }
    results = []
    for mode in modes:
        for mask in ("zero", "one", "white", "luma", "wrong", "constant", "invalid", "size"):
            image = image_type.new(mode, (3, 2))
            if mode in ("1", "L", "P"):
                for x, value in enumerate((0, 1, 255)):
                    image.putpixel((x, 0), value)
            else:
                image.putpixel((0, 0), samples[mode])
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
            if mask in ("zero", "one", "white", "luma", "wrong", "size"):
                mask_image = image_type.new("1" if mask in ("zero", "one", "white") else
                                            "RGB" if mask == "wrong" else "L",
                                            (2, 2) if mask == "size" else (3, 2))
                if mask in ("one", "white", "luma"):
                    for y in range(2):
                        for x, value in enumerate((0, 1, 255)):
                            mask_image.putpixel((x, y), 255 if mask == "white" else value)
                alpha = mask_image
            else:
                alpha = 37 if mask == "constant" else "invalid"
            if core is not None:
                core.take_pipeline_telemetry()
            try:
                image.putalpha(alpha)
                outcome = ["ok"]
            except (ValueError, TypeError, SystemError) as error:
                outcome = [type(error).__name__, str(error)]
            outcome.extend([image.mode, image.tobytes().hex()])
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                operations = [item for item in receipt.get("operation_telemetry", [])
                              if item.get("operation") in ("PutAlpha", "PutAlphaData")]
                if outcome[0] == "ok":
                    operation = "PutAlpha" if mask == "constant" else "PutAlphaData"
                    # Scalar writes select against the original mode. Image
                    # masks select after the destination's alpha promotion.
                    selected_mode = mode if mask == "constant" else image.mode
                    selections = [selection for item in operations
                                  if item.get("operation") == operation
                                  for selection in item.get("strategy_selections", ())]
                    if (len(selections) != 1 or selections[0].get("operation") != operation
                            or selections[0].get("mode") != selected_mode):
                        raise RuntimeError(
                            f"{selector} PutAlpha {mode}/{mask} omitted its "
                            f"{operation}/{selected_mode} strategy"
                        )
            results.append([mode, mask, outcome])
    return results


# VERIFY: source=reviewed@2027-01-01/putalpha-probe; parity=pending; benchmark=n/a
def probe_putalpha(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare public PutAlpha outputs and errors with the pinned oracle."""
    failures = [(actual[:2], actual[2][:2], reference[2][:2])
                for actual, reference in zip(putalpha_cases(image_type, core, selector),
                                             expected, strict=True) if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} PutAlpha differs in {len(failures)} cases: {failures[:12]}")


# VERIFY: source=reviewed@2027-01-01/putalpha-oracle; parity=pending; benchmark=n/a
def putalpha_oracle_cases() -> list:
    """Capture alpha replacement cases in the isolated Pillow process."""
    program = (inspect.getsource(putalpha_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putalpha_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putalpha-constant-blocks; parity=pending; benchmark=n/a
def putalpha_constant_block_cases(image_type, core=None):
    """Capture native alpha replacement at vector boundaries."""
    import hashlib

    results = []
    for mode, channels in (("LA", 2), ("PA", 2), ("RGB", 3), ("RGBA", 4)):
        for width in (0, 1, 3, 4, 15, 16, 17, 31, 32, 33, 65, 4097):
            raw = bytes((i * 37 + 11) & 255 for i in range(width * channels))
            for alpha in (0, 127, 255):
                image = image_type.frombytes(mode, (width, 1), raw)
                if mode == "PA":
                    image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
                if core is not None:
                    core.take_pipeline_telemetry()
                image.putalpha(alpha)
                output = hashlib.sha256(image.tobytes()).hexdigest()
                receipt = core.take_pipeline_telemetry() if core is not None else None
                palette = image.getpalette() if mode == "PA" else None
                results.append([mode, width, alpha, image.mode, output, palette, receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/putalpha-constant-block-oracle; parity=pending; benchmark=n/a
def putalpha_constant_block_oracle():
    """Collect the isolated Pillow reference for constant-alpha blocks."""
    program = (inspect.getsource(putalpha_constant_block_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(putalpha_constant_block_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putalpha-constant-block-probe; parity=pending; benchmark=n/a
def probe_putalpha_constant_blocks(image_type, core, selector, expected):
    """Check output, selected mode and NEON block and tail counts."""
    for actual, reference in zip(putalpha_constant_block_cases(image_type, core), expected,
                                 strict=True):
        mode, width, alpha = actual[:3]
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} PutAlpha {mode}/{width}/{alpha} differs from Pillow")
        operations = [op for op in (actual[-1] or {}).get("operation_telemetry", ())
                      if op.get("operation") == "PutAlpha"]
        selections = [s for op in operations for s in op.get("strategy_selections", ())]
        if len(selections) != 1 or selections[0].get("mode") != mode:
            raise RuntimeError(f"{selector} PutAlpha {mode}/{width} omitted its selection")
        if selector == "neon" and core.has_declared_architecture("PutAlpha", mode):
            expected_arch = "neon" if width >= 16 else "default"
            if selections[0].get("architecture") != expected_arch:
                raise RuntimeError(f"{selector} PutAlpha {mode}/{width} expected {expected_arch}")
        if selections[0].get("architecture") == "neon":
            block = 4 if mode == "RGBA" else 16
            if not any(op.get("vector_block_count", 0) == width // block
                       and op.get("scalar_tail_count", 0) == width % block for op in operations):
                raise RuntimeError(f"{selector} PutAlpha {mode}/{width} omitted block/tail proof")
