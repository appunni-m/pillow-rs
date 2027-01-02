"""Compare public mode conversion across Pillow's supported identities."""

import inspect
import json
import subprocess
import sys


def convert_public_cases(image_type, receipts=None):
    """Capture pixels, palettes, metadata and errors for direct conversions."""
    import hashlib
    import random
    import struct

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    results = []
    for size in ((7, 3), (19, 11), (17, 19), (257, 1)):
        count = size[0] * size[1]
        for source, channels in modes.items():
            if size in ((17, 19), (257, 1)):
                # A fixed seed exercises nonuniform pixels in complete vector
                # blocks and tails, including row boundaries.
                rng = random.Random(718231)
                if source == "F":
                    data = struct.pack("<" + "f" * count, *(rng.uniform(-1000, 1000) for _ in range(count)))
                elif source == "I":
                    data = struct.pack("<" + "i" * count, *(rng.randrange(-100000, 100000) for _ in range(count)))
                elif source == "1":
                    data = rng.randbytes(((size[0] + 7) // 8) * size[1])
                else:
                    data = rng.randbytes(count * channels)
            elif source == "F":
                data = struct.pack("<" + "f" * count, *((i * 37 % 401 - 50) / 3 for i in range(count)))
            elif source == "I":
                data = struct.pack("<" + "i" * count, *(i * 997 - 4000 for i in range(count)))
            else:
                data = bytes((i * 37 + 11) % 256 for i in range(count * channels))
            image = image_type.frombytes(source, size, data)
            if source in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
            image.info["comment"] = b"convert"
            image.info["icc_profile"] = b"source profile"
            for target in (*modes, "XYZ", ""):
                if receipts is not None:
                    receipts.take_pipeline_telemetry()
                try:
                    output = image.convert(target)
                    palette = output.getpalette("RGBA")
                    info = {}
                    for key, value in output.info.items():
                        # Generated ICC profiles record the wall-clock creation
                        # time. Compare every other byte of the profile.
                        generated = (source != target and (target == "LAB" or
                                     (source == "LAB" and target in ("RGB", "RGBA", "RGBX"))))
                        if key == "icc_profile" and generated and isinstance(value, bytes):
                            value = value[:24] + bytes(12) + value[36:]
                        info[key] = hashlib.sha256(value).hexdigest() if isinstance(value, bytes) else value
                    result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest(),
                              hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                              repr(sorted(info.items()))]
                except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
                    result = [type(error).__name__, str(error)]
                finally:
                    if receipts is not None:
                        # Validate every executed selection, including routes
                        # that fail after preparing a child operation.
                        receipts.take_pipeline_telemetry()
                results.append([source, target, size, result])
    return results


def convert_public_oracle_cases():
    """Collect matching results from the isolated Pillow interpreter."""
    program = (inspect.getsource(convert_public_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_public(image_type, receipts, selector, expected):
    """Compare public conversion results and errors with Pillow."""
    failures = [(actual[:3], actual[3][:2], reference[3][:2])
                for actual, reference in zip(json.loads(json.dumps(convert_public_cases(image_type, receipts))),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} Convert differs in {len(failures)} cases: {failures[:12]}")


def convert_scalar_rgbx_cases(image_type, receipts=None):
    """Capture scalar-to-RGBX output around clamp and vector boundaries."""
    import struct

    samples = {
        "I": ("i", (-2147483648, -256, -1, 0, 1, 127, 128, 254, 255, 256, 2147483647)),
        "F": ("f", (-1000., -1., -0.5, 0., 0.5, 1.9, 127.9, 128., 254.9, 255., 256., 1e20)),
    }
    results = []
    for mode, (format_code, values) in samples.items():
        for count in (1, 15, 16, 17, 31, 32, 33, 257):
            data = struct.pack(f"={count}{format_code}", *(values[i % len(values)] for i in range(count)))
            image = image_type.frombytes(mode, (count, 1), data)
            image.info["comment"] = b"scalar RGBX"
            if receipts is not None:
                receipts.take_pipeline_telemetry()
            output = image.convert("RGBX")
            receipt = receipts.take_pipeline_telemetry() if receipts is not None else None
            pixels = output.tobytes().hex()
            rgba = output.convert("RGBA").tobytes().hex()
            if receipts is not None:
                # Drain the chained conversion under the same selector.
                receipts.take_pipeline_telemetry()
            selection = (mode, count, receipt or {}) if receipts is not None else None
            results.append((mode, count, output.mode, list(output.size), pixels, rgba,
                            repr(sorted(output.info.items())), selection))
    return results


def convert_scalar_rgbx_oracle_cases():
    """Collect the scalar RGBX oracle in the isolated Pillow interpreter."""
    program = (inspect.getsource(convert_scalar_rgbx_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_scalar_rgbx_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_scalar_rgbx(image_type, receipts, selector, expected):
    """Verify output identity and the executed CPU strategy or fallback."""
    for actual, reference in zip(convert_scalar_rgbx_cases(image_type, receipts), expected, strict=True):
        if list(actual[:-1]) != reference[:-1]:
            raise RuntimeError(f"{selector} scalar RGBX {actual[:2]} differs from Pillow")
        mode, count, receipt = actual[-1]
        selections = [selection for operation in receipt.get("operation_telemetry", ())
                      if operation.get("operation") == "Convert"
                      for selection in operation.get("strategy_selections", ())]
        if not selections or any(selection["mode"] != mode for selection in selections):
            raise RuntimeError(f"{selector} scalar RGBX {mode}/{count} omitted its typed selection")
        use_vector = (mode == "F" and count >= 16 and selector == "avx512f"
                      and receipts.has_declared_architecture("Convert", mode))
        selected = "avx512f" if use_vector else "default"
        if any(selection["architecture"] != selected for selection in selections):
            raise RuntimeError(f"{selector} scalar RGBX {mode}/{count} selected the wrong strategy")
        if use_vector and not any(operation.get("vector_block_count", 0) > 0
                                  for operation in receipt["operation_telemetry"]):
            raise RuntimeError(f"{selector} scalar RGBX {mode}/{count} omitted vector execution")


def convert_float_integer_cases(image_type, receipts=None):
    """Capture finite F-to-I conversions at scalar and vector boundaries."""
    import struct

    samples = (-2147483648., -2147483520., -100000.9, -255.9, -1.9, -0.9,
               0., 0.9, 1.9, 255.9, 100000.9, 2147483520.)
    results = []
    for count in (1, 15, 16, 17, 31, 32, 33, 257):
        raw = struct.pack(f"={count}f", *(samples[i % len(samples)] for i in range(count)))
        image = image_type.frombytes("F", (count, 1), raw)
        if receipts is not None:
            receipts.take_pipeline_telemetry()
        output = image.convert("I")
        pixels = output.tobytes()
        receipt = receipts.take_pipeline_telemetry() if receipts is not None else None
        results.append([count, output.mode, list(output.size), pixels.hex(), receipt])
    return results


def convert_float_integer_oracle_cases():
    """Collect finite F-to-I outputs from the isolated Pillow interpreter."""
    program = (inspect.getsource(convert_float_integer_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_float_integer_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_float_integer(image_type, receipts, selector, expected):
    """Verify F-to-I pixels and actual vector-block and scalar-tail selection."""
    for actual, reference in zip(convert_float_integer_cases(image_type, receipts), expected, strict=True):
        count = actual[0]
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} F-to-I {count} differs from Pillow")
        check_float_integer_selection(actual[-1], count, receipts, selector)


def check_float_integer_selection(receipt, count, receipts, selector):
    """Check actual F-to-I selection and the sixteen-pixel vector boundary."""
    operations = [op for op in (receipt or {}).get("operation_telemetry", ())
                  if op.get("operation") == "Convert"]
    selections = [selection for op in operations for selection in op.get("strategy_selections", ())]
    if not selections or any(selection["mode"] != "F" for selection in selections):
        raise RuntimeError(f"{selector} F-to-I {count} omitted its typed selection")
    vector = selector == "avx512f" and count >= 16 and receipts.has_declared_architecture("Convert", "F")
    neon = selector == "neon" and count > 0 and receipts.has_declared_architecture("Convert", "F")
    architecture = "avx512f" if vector else "neon" if neon else "default"
    if any(selection["architecture"] != architecture for selection in selections):
        raise RuntimeError(f"{selector} F-to-I {count} selected the wrong strategy")
    if vector and not any(op.get("vector_block_count", 0) == count // 16
                          and op.get("scalar_tail_count", 0) == count % 16 for op in operations):
        raise RuntimeError(f"{selector} F-to-I {count} omitted vector/tail execution")
    if neon and not any(op.get("vector_block_count", 0) == count // 4
                        and op.get("scalar_tail_count", 0) == count % 4 for op in operations):
        raise RuntimeError(f"{selector} F-to-I {count} omitted NEON block/tail execution")


def probe_convert_float_integer_defined(image_type, receipts, selector):
    """Check Rust's defined casts on inputs Pillow leaves platform-dependent."""
    import struct

    bits = (0x7FC12345, 0x7F800000, 0xFF800000, 0x4F000000, 0xCF000001,
            0x4EFFFFFF, 0xCF000000, 0xBFCCCCCD)
    integers = (0, 2147483647, -2147483648, 2147483647, -2147483648,
                2147483520, -2147483648, -1)
    for count in (15, 16, 17, 32, 33):
        source = struct.pack(f"={count}I", *(bits[i % len(bits)] for i in range(count)))
        expected = struct.pack(f"={count}i", *(integers[i % len(integers)] for i in range(count)))
        image = image_type.frombytes("F", (count, 1), source)
        receipts.take_pipeline_telemetry()
        output = image.convert("I")
        pixels = output.tobytes()
        receipt = receipts.take_pipeline_telemetry()
        if output.mode != "I" or pixels != expected:
            raise RuntimeError(f"{selector} F-to-I {count} differs from Rust's defined cast")
        check_float_integer_selection(receipt, count, receipts, selector)


def convert_integer_float_cases(image_type, receipts=None):
    """Capture I-to-F rounding at the f32 precision and vector boundaries."""
    import struct

    samples = (-2147483648, -16777219, -16777217, -1, 0, 1, 16777215,
               16777217, 16777219, 2147483647)
    results = []
    for count in (1, 3, 4, 5, 15, 16, 17, 31, 32, 33, 257):
        data = struct.pack(f"={count}i", *(samples[i % len(samples)] for i in range(count)))
        image = image_type.frombytes("I", (count, 1), data)
        if receipts is not None:
            receipts.take_pipeline_telemetry()
        output = image.convert("F")
        pixels = output.tobytes()
        receipt = receipts.take_pipeline_telemetry() if receipts is not None else None
        results.append([count, output.mode, list(output.size), pixels.hex(), receipt])
    return results


def convert_integer_float_oracle_cases():
    """Collect I-to-F output from the isolated Pillow interpreter."""
    program = (inspect.getsource(convert_integer_float_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_integer_float_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_integer_float(image_type, receipts, selector, expected):
    """Verify I-to-F output and the selected native block/tail path."""
    for actual, reference in zip(convert_integer_float_cases(image_type, receipts), expected, strict=True):
        count = actual[0]
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} I-to-F {count} differs from Pillow")
        operations = [op for op in (actual[-1] or {}).get("operation_telemetry", ())
                      if op.get("operation") == "Convert"]
        selections = [selection for op in operations for selection in op.get("strategy_selections", ())]
        neon = selector == "neon" and count > 0 and receipts.has_declared_architecture("Convert", "I")
        architecture = "neon" if neon else "default"
        if not selections or any(s["mode"] != "I" or s["architecture"] != architecture for s in selections):
            raise RuntimeError(f"{selector} I-to-F {count} selected the wrong strategy")
        if neon and not any(op.get("vector_block_count", 0) == count // 4
                            and op.get("scalar_tail_count", 0) == count % 4 for op in operations):
            raise RuntimeError(f"{selector} I-to-F {count} omitted vector/tail execution")




def convert_integer_luma_cases(image_type, receipts=None, core=None):
    """Capture I-to-L saturation and vector boundaries."""
    import struct

    values = (-2147483648, -256, -1, 0, 1, 127, 128, 254, 255, 256, 65536, 2147483647)
    results = []
    for count in (1, 15, 16, 17, 31, 32, 33, 257):
        data = struct.pack(f"={count}i", *(values[i % len(values)] for i in range(count)))
        image = image_type.frombytes("I", (count, 1), data)
        if receipts is not None:
            receipts.take_pipeline_telemetry()
        output = (image.convert("L") if core is None
                  else image._new(core.ops_grayscale(image._rust_image)))
        pixels = output.tobytes()
        receipt = receipts.take_pipeline_telemetry() if receipts is not None else None
        results.append([count, output.mode, list(output.size), pixels.hex(), receipt])
    return results


def convert_integer_luma_oracle_cases():
    """Collect I-to-L output from the isolated Pillow interpreter."""
    program = (inspect.getsource(convert_integer_luma_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_integer_luma_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_integer_luma(image_type, receipts, selector, expected):
    """Check I-to-L output and selection for Convert and native Grayscale."""
    from pillow_rs import _core

    for core in (None, _core):
        operation = "Convert" if core is None else "Grayscale"
        for actual, reference in zip(convert_integer_luma_cases(image_type, receipts, core), expected, strict=True):
            count, receipt = actual[0], actual[-1] or {}
            if actual[:-1] != reference[:-1]:
                raise RuntimeError(f"{selector} I-to-L {operation} {count} differs from Pillow")
            operations = [op for op in receipt.get("operation_telemetry", ())
                          if op.get("operation") == operation]
            selections = [selection for op in operations for selection in op.get("strategy_selections", ())]
            architecture = "default"
            if not selections or any(s["mode"] != "I" or s["architecture"] != architecture for s in selections):
                raise RuntimeError(f"{selector} I-to-L {operation} {count} selected the wrong strategy")


def convert_float_luma_cases(image_type, receipts=None, core=None, values=None):
    """Capture F-to-L casts at clamp, truncation, and vector boundaries."""
    import struct

    if values is None:
        values = (-1e30, -1.1, -0.0, 0.5, 1.9, 127.99, 128.0, 254.99, 255.0, 256.0, 1e30)
    results = []
    for count in (1, 15, 16, 17, 31, 32, 33, 257):
        data = struct.pack(f"={count}f", *(values[i % len(values)] for i in range(count)))
        image = image_type.frombytes("F", (count, 1), data)
        if receipts is not None:
            receipts.take_pipeline_telemetry()
        output = (image.convert("L") if core is None
                  else image._new(core.ops_grayscale(image._rust_image)))
        pixels = output.tobytes()
        receipt = receipts.take_pipeline_telemetry() if receipts is not None else None
        results.append([count, output.mode, list(output.size), pixels.hex(), receipt])
    return results


def convert_float_luma_oracle_cases():
    """Collect finite F-to-L output from the isolated Pillow interpreter."""
    program = (inspect.getsource(convert_float_luma_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_float_luma_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_float_luma(image_type, receipts, selector, expected):
    """Check F-to-L output, selection, and complete NEON blocks and tails."""
    for actual, reference in zip(convert_float_luma_cases(image_type, receipts), expected, strict=True):
        count, receipt = actual[0], actual[-1] or {}
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} F-to-L {count} differs from Pillow")
        operations = [op for op in receipt.get("operation_telemetry", ())
                      if op.get("operation") == "Convert"]
        selections = [selection for op in operations for selection in op.get("strategy_selections", ())]
        neon = selector == "neon" and receipts.has_declared_architecture("Convert", "F")
        vector = selector == "avx512f" and count >= 16 and receipts.has_declared_architecture("Convert", "F")
        architecture = "neon" if neon else "avx512f" if vector else "default"
        if not selections or any(s["mode"] != "F" or s["architecture"] != architecture for s in selections):
            raise RuntimeError(f"{selector} F-to-L {count} selected the wrong strategy")
        if (neon or vector) and not any(op.get("vector_block_count", 0) == count // 16
                                      and op.get("scalar_tail_count", 0) == count % 16 for op in operations):
            raise RuntimeError(f"{selector} F-to-L {count} omitted vector/tail execution")



def probe_float_luma_nonfinite(image_type, receipts, selector):
    """Check the Rust-defined nonfinite cast contract for both public routes."""
    from pillow_rs import _core

    values = (float("nan"), float("inf"), -float("inf"), -1.0, 0.0, 255.0)
    expected = bytes((0, 255, 0, 0, 0, 255))
    for core in (None, _core):
        for count, mode, size, pixels, receipt in convert_float_luma_cases(
            image_type, receipts, core, values
        ):
            target = (expected * ((count + len(expected) - 1) // len(expected)))[:count]
            if mode != "L" or size != [count, 1] or bytes.fromhex(pixels) != target:
                raise RuntimeError(f"{selector} F-to-L {count} nonfinite cast differs")
            if not (receipt or {}).get("operation_telemetry"):
                raise RuntimeError(f"{selector} F-to-L {count} omitted execution receipt")

def probe_grayscale_float_luma(image_type, receipts, selector, expected):
    """Verify the Rust Grayscale strategy against public Pillow F-to-L output."""
    from pillow_rs import _core

    for actual, reference in zip(convert_float_luma_cases(image_type, receipts, _core), expected, strict=True):
        count, receipt = actual[0], actual[-1] or {}
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} F Grayscale {count} differs from Pillow")
        operations = [op for op in receipt.get("operation_telemetry", ())
                      if op.get("operation") == "Grayscale"]
        selections = [selection for op in operations for selection in op.get("strategy_selections", ())]
        neon = selector == "neon" and count >= 16 and receipts.has_declared_architecture("Grayscale", "F")
        vector = selector == "avx512f" and count >= 16 and receipts.has_declared_architecture("Grayscale", "F")
        architecture = "neon" if neon else "avx512f" if vector else "default"
        if not selections or any(s["mode"] != "F" or s["architecture"] != architecture for s in selections):
            raise RuntimeError(f"{selector} F Grayscale {count} selected the wrong strategy")
        if (neon or vector) and not any(op.get("vector_block_count", 0) == count // 16
                                      and op.get("scalar_tail_count", 0) == count % 16 for op in operations):
            raise RuntimeError(f"{selector} F Grayscale {count} omitted vector/tail execution")


# VERIFY: source=reviewed@2027-01-02/grayscale-f-nonfinite; parity=pending; benchmark=n/a
def probe_grayscale_float_nonfinite(image_type, receipts, selector):
    """Check the Rust-defined F-to-L saturation contract and selected kernels."""
    from pillow_rs import _core

    values = (float("nan"), float("inf"), -float("inf"), -1.0, 0.0, 255.0)
    expected = bytes((0, 255, 0, 0, 0, 255))
    for count, mode, size, pixels, receipt in convert_float_luma_cases(
        image_type, receipts, _core, values
    ):
        target = (expected * ((count + len(expected) - 1) // len(expected)))[:count]
        operations = [op for op in (receipt or {}).get("operation_telemetry", ())
                      if op.get("operation") == "Grayscale"]
        selections = [s for op in operations for s in op.get("strategy_selections", ())]
        neon = selector == "neon" and count >= 16 and receipts.has_declared_architecture("Grayscale", "F")
        avx = selector == "avx512f" and count >= 16 and receipts.has_declared_architecture("Grayscale", "F")
        architecture = "neon" if neon else "avx512f" if avx else "default"
        if (mode != "L" or size != [count, 1] or bytes.fromhex(pixels) != target
                or not selections or any(s["mode"] != "F" or s["architecture"] != architecture
                                         for s in selections)):
            raise RuntimeError(f"{selector} F Grayscale {count} nonfinite contract differs")
        if (neon or avx) and not any(op.get("vector_block_count", 0) == count // 16
                                     and op.get("scalar_tail_count", 0) == count % 16
                                     for op in operations):
            raise RuntimeError(f"{selector} F Grayscale {count} omitted vector/tail proof")


# VERIFY: source=reviewed@2027-01-02/grayscale-rgb-blocks; parity=pending; benchmark=n/a
def grayscale_rgb_block_cases(image_type, receipts=None):
    """Capture native RGB-family grayscale at vector boundaries."""
    import hashlib
    from PIL import ImageOps

    results = []
    for mode, channels in (("RGB", 3), ("RGBA", 4), ("RGBX", 4), ("RGBa", 4)):
        for count in (1, 15, 16, 17, 31, 32, 33, 257, 4097):
            raw = bytes((i * 37 + 11) & 255 for i in range(count * channels))
            image = image_type.frombytes(mode, (count, 1), raw)
            if receipts is None:
                output = ImageOps.grayscale(image)
                receipt = None
            else:
                from pillow_rs import _core
                receipts.take_pipeline_telemetry()
                output = image._new(_core.ops_grayscale(image._rust_image))
            digest = hashlib.sha256(output.tobytes()).hexdigest()
            if receipts is not None:
                receipt = receipts.take_pipeline_telemetry()
            results.append([mode, count, output.mode, digest, receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/grayscale-rgb-oracle; parity=pending; benchmark=n/a
def grayscale_rgb_block_oracle():
    """Collect RGB-family grayscale outputs from the isolated Pillow oracle."""
    program = (inspect.getsource(grayscale_rgb_block_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(grayscale_rgb_block_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/grayscale-rgb-probe; parity=pending; benchmark=n/a
def probe_grayscale_rgb_blocks(image_type, receipts, selector, expected):
    """Check native RGB-family grayscale values and NEON execution receipts."""
    for actual, reference in zip(grayscale_rgb_block_cases(image_type, receipts), expected, strict=True):
        mode, count = actual[:2]
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} {mode} Grayscale {count} differs from Pillow")
        operations = [op for op in (actual[-1] or {}).get("operation_telemetry", ())
                      if op.get("operation") == "Grayscale"]
        selections = [s for op in operations for s in op.get("strategy_selections", ())]
        if not selections or any(s.get("mode") != mode for s in selections):
            raise RuntimeError(f"{selector} {mode} Grayscale {count} omitted its mode")
        if selector == "neon" and receipts.has_declared_architecture("Grayscale", mode):
            blocks = (count + 15) // 16 if mode == "RGB" else count // 16
            tail = 0 if mode == "RGB" else count % 16
            if (any(s.get("architecture") != "neon" for s in selections)
                    or not any(op.get("vector_block_count", 0) == blocks
                               and op.get("scalar_tail_count", 0) == tail for op in operations)):
                raise RuntimeError(f"{selector} {mode} Grayscale {count} omitted block proof")


# VERIFY: source=reviewed@2027-01-02/grayscale-premultiplied-alpha; parity=pending; benchmark=n/a
def grayscale_premultiplied_alpha_cases(image_type, receipts=None):
    """Exercise every alpha with channel values around division boundaries."""
    import hashlib
    from PIL import ImageOps

    raw = bytes(
        value
        for alpha in range(256)
        for red in range(256)
        for value in (red, (red + alpha) & 255, (red * 3 + 1) & 255, alpha)
    )
    image = image_type.frombytes("RGBa", (256, 256), raw)
    if receipts is None:
        output = ImageOps.grayscale(image)
        receipt = None
    else:
        from pillow_rs import _core
        receipts.take_pipeline_telemetry()
        output = image._new(_core.ops_grayscale(image._rust_image))
    digest = hashlib.sha256(output.tobytes()).hexdigest()
    if receipts is not None:
        receipt = receipts.take_pipeline_telemetry()
    return [output.mode, list(output.size), digest, receipt]


# VERIFY: source=reviewed@2027-01-02/grayscale-premultiplied-oracle; parity=pending; benchmark=n/a
def grayscale_premultiplied_alpha_oracle():
    """Collect the isolated Pillow premultiplied grayscale output."""
    program = (inspect.getsource(grayscale_premultiplied_alpha_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(grayscale_premultiplied_alpha_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/grayscale-premultiplied-probe; parity=pending; benchmark=n/a
def probe_grayscale_premultiplied_alpha(image_type, receipts, selector, expected):
    """Check RGBa grayscale rounding and its selected implementation."""
    actual = grayscale_premultiplied_alpha_cases(image_type, receipts)
    if actual[:-1] != expected[:-1]:
        raise RuntimeError(f"{selector} RGBa Grayscale differs from Pillow")
    operations = [op for op in (actual[-1] or {}).get("operation_telemetry", ())
                  if op.get("operation") == "Grayscale"]
    selections = [s for op in operations for s in op.get("strategy_selections", ())]
    if not selections or any(s.get("mode") != "RGBa" for s in selections):
        raise RuntimeError(f"{selector} RGBa Grayscale omitted its selection")
    if selector == "neon" and receipts.has_declared_architecture("Grayscale", "RGBa") and not any(
        op.get("vector_block_count", 0) == 4096
        and any(s.get("architecture") == "neon" for s in op.get("strategy_selections", ()))
        for op in operations
    ):
        raise RuntimeError(f"{selector} RGBa Grayscale omitted NEON block proof")


# VERIFY: source=reviewed@2027-01-02/grayscale-la-blocks; parity=pending; benchmark=n/a
def grayscale_la_block_cases(image_type, receipts=None):
    """Capture native LA grayscale while varying the ignored alpha band."""
    import hashlib
    from PIL import ImageOps

    results = []
    for count in (1, 15, 16, 17, 31, 32, 33, 257, 4097):
        raw = bytes(value for i in range(count) for value in ((i * 37) & 255, (i * 71) & 255))
        image = image_type.frombytes("LA", (count, 1), raw)
        if receipts is None:
            output = ImageOps.grayscale(image)
            receipt = None
        else:
            from pillow_rs import _core
            receipts.take_pipeline_telemetry()
            output = image._new(_core.ops_grayscale(image._rust_image))
        digest = hashlib.sha256(output.tobytes()).hexdigest()
        if receipts is not None:
            receipt = receipts.take_pipeline_telemetry()
        results.append([count, output.mode, digest, receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/grayscale-la-oracle; parity=pending; benchmark=n/a
def grayscale_la_block_oracle():
    """Collect isolated Pillow LA grayscale results."""
    program = (inspect.getsource(grayscale_la_block_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(grayscale_la_block_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/grayscale-la-probe; parity=pending; benchmark=n/a
def probe_grayscale_la_blocks(image_type, receipts, selector, expected):
    """Check LA grayscale values and native vector execution."""
    for actual, reference in zip(grayscale_la_block_cases(image_type, receipts), expected, strict=True):
        count, receipt = actual[0], actual[-1] or {}
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} LA Grayscale {count} differs from Pillow")
        operations = [op for op in receipt.get("operation_telemetry", ())
                      if op.get("operation") == "Grayscale"]
        selections = [s for op in operations for s in op.get("strategy_selections", ())]
        if not selections or any(s.get("mode") != "LA" for s in selections):
            raise RuntimeError(f"{selector} LA Grayscale {count} omitted its selection")
        if selector == "neon" and receipts.has_declared_architecture("Grayscale", "LA") and (
            any(s.get("architecture") != "neon" for s in selections)
            or not any(op.get("vector_block_count", 0) == count // 16
                       and op.get("scalar_tail_count", 0) == count % 16 for op in operations)
        ):
            raise RuntimeError(f"{selector} LA Grayscale {count} omitted block proof")


# VERIFY: source=reviewed@2027-01-02/grayscale-lab-extension; parity=pending; benchmark=n/a
def probe_grayscale_lab_extension(image_type, receipts, selector):
    """Check the Rust-only LAB route against RGB projection and fixed-point luma."""
    from pillow_rs import _core

    for count in (1, 15, 16, 17, 257, 4097):
        raw = bytes((i * 37 + i // 7 + 11) & 255 for i in range(count * 3))
        image = image_type.frombytes("LAB", (count, 1), raw)
        rgb = image.convert("RGB").tobytes()
        expected = bytes((19595 * rgb[i] + 38470 * rgb[i + 1] + 7471 * rgb[i + 2] + 32768) >> 16
                         for i in range(0, len(rgb), 3))
        receipts.take_pipeline_telemetry()
        output = image._new(_core.ops_grayscale(image._rust_image))
        actual = output.tobytes()
        receipt = receipts.take_pipeline_telemetry() or {}
        selections = [s for op in receipt.get("operation_telemetry", ())
                      if op.get("operation") == "Grayscale" for s in op.get("strategy_selections", ())]
        if (output.mode != "L" or actual != expected or not selections
                or any(s.get("mode") != "LAB" or s.get("architecture") != "default" for s in selections)):
            raise RuntimeError(f"{selector} LAB Grayscale {count} differs from native extension contract")


# VERIFY: source=reviewed@2027-01-02/grayscale-palette; parity=pending; benchmark=n/a
def grayscale_palette_cases(image_type, receipts=None):
    """Capture indexed grayscale with absent, RGB, RGBA and CMYK palettes."""
    import hashlib
    from PIL import ImageOps

    results = []
    for mode in ("P", "PA"):
        for palette in (None, "RGB", "RGBA", "CMYK"):
            for count in (1, 15, 16, 17, 256, 513):
                channels = 2 if mode == "PA" else 1
                raw = bytes((i * 37 + i // 5 + 11) & 255 for i in range(count * channels))
                image = image_type.frombytes(mode, (count, 1), raw)
                if palette:
                    lanes = 3 if palette == "RGB" else 4
                    image.putpalette(bytes((i * 13 + 7) & 255 for i in range(256 * lanes)),
                                     rawmode=palette)
                if receipts is None:
                    output = ImageOps.grayscale(image)
                    receipt = None
                else:
                    from pillow_rs import _core
                    # Direct Rust Grayscale consumes committed palette metadata.
                    # Public ImageOps.grayscale reaches the same load boundary
                    # through Image.convert.
                    image.load()
                    receipts.take_pipeline_telemetry()
                    output = image._new(_core.ops_grayscale(image._rust_image))
                digest = hashlib.sha256(output.tobytes()).hexdigest()
                if receipts is not None:
                    receipt = receipts.take_pipeline_telemetry()
                results.append([mode, palette, count, output.mode, digest, receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/grayscale-palette-oracle; parity=pending; benchmark=n/a
def grayscale_palette_oracle():
    """Collect indexed grayscale outputs from isolated Pillow."""
    program = (inspect.getsource(grayscale_palette_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(grayscale_palette_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/grayscale-palette-probe; parity=pending; benchmark=n/a
def probe_grayscale_palette(image_type, receipts, selector, expected):
    """Check indexed output and same-mode Default fallback."""
    for actual, reference in zip(grayscale_palette_cases(image_type, receipts), expected, strict=True):
        mode, palette, count = actual[:3]
        selections = [s for op in (actual[-1] or {}).get("operation_telemetry", ())
                      if op.get("operation") == "Grayscale" for s in op.get("strategy_selections", ())]
        if (actual[:-1] != reference[:-1] or not selections
                or any(s.get("mode") != mode or s.get("architecture") != "default" for s in selections)):
            raise RuntimeError(f"{selector} {mode}/{palette}/{count} Grayscale differs from Pillow")


# VERIFY: source=reviewed@2027-01-02/grayscale-mode-matrix; parity=pending; benchmark=n/a
def grayscale_mode_cases(image_type, receipts=None):
    """Capture direct grayscale and public Pillow outcomes across supported modes."""
    import hashlib
    from PIL import ImageOps

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    results = []
    for mode, channels in modes.items():
        if mode == "LAB":
            continue  # The native extension has its own target-only contract.
        for count in (15, 16, 17, 257):
            raw = bytes((i * 37 + i // 7 + 11) & 255 for i in range(count * channels))
            if mode == "1":
                raw = bytes((i * 37 + 11) & 255 for i in range((count + 7) // 8))
            image = image_type.frombytes(mode, (count, 1), raw)
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
            if receipts is not None:
                from pillow_rs import _core
                image.load()
                receipts.take_pipeline_telemetry()
            try:
                output = (ImageOps.grayscale(image) if receipts is None
                          else image._new(_core.ops_grayscale(image._rust_image)))
                outcome = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
            except ValueError as error:
                outcome = [type(error).__name__, str(error)]
            receipt = receipts.take_pipeline_telemetry() if receipts is not None else None
            results.append([mode, count, outcome, receipt])
    return results


# VERIFY: source=reviewed@2027-01-02/grayscale-mode-oracle; parity=pending; benchmark=n/a
def grayscale_mode_oracle():
    """Collect the isolated public grayscale mode matrix."""
    program = (inspect.getsource(grayscale_mode_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(grayscale_mode_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/grayscale-mode-probe; parity=pending; benchmark=n/a
def probe_grayscale_modes(image_type, receipts, selector, expected):
    """Compare grayscale outcomes and require the exact source-mode selection."""
    for actual, reference in zip(grayscale_mode_cases(image_type, receipts), expected, strict=True):
        mode, count, outcome, receipt = actual
        if actual[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} {mode}/{count} Grayscale differs from Pillow")
        selections = [s for op in (receipt or {}).get("operation_telemetry", ())
                      if op.get("operation") == "Grayscale" for s in op.get("strategy_selections", ())]
        if outcome[0] == "ok" and (not selections or any(s.get("mode") != mode for s in selections)):
            raise RuntimeError(f"{selector} {mode}/{count} Grayscale omitted its selection")


# VERIFY: source=reviewed@2027-01-02/grayscale-native-matrix; parity=pending; benchmark=n/a
def probe_grayscale_native(receipts, selector):
    """Check Rust-only typed grayscale without converting the source raster."""
    import math
    import struct
    from pillow_rs import _core

    # NO_PILLOW_SUPPORT: These modes have no Pillow oracle.
    for mode, channels, sample in (
        ("ImageLumaA16", 2, "H"), ("ImageRgb16", 3, "H"),
        ("ImageRgba16", 4, "H"), ("ImageRgb32F", 3, "f"),
        ("ImageRgba32F", 4, "f"),
    ):
        values = ((0, 1, 127, 128, 129, 256, 257, 32767, 65534, 65535)
                  if sample == "H" else
                  (0.0, -1.0, 0.5, 1.0, 2.0, 0.003, 0.499, float("nan"),
                   float("inf"), -float("inf")))
        for count in (1, 15, 16, 17, 257):
            pixels = [values[(i * 7 + i // 3) % len(values)] for i in range(count * channels)]
            source = struct.pack(f"={len(pixels)}{sample}", *pixels)
            pixels = struct.unpack(f"={len(pixels)}{sample}", source)

            def byte(value):
                if sample == "H":
                    return (value + 128) // 257
                if math.isnan(value):
                    return 255
                value = min(1.0, max(0.0, value))
                scaled = struct.unpack("=f", struct.pack("=f", value * 255))[0]
                return math.floor(scaled + 0.5)

            expected = bytearray()
            for i in range(0, len(pixels), channels):
                if channels == 2:
                    expected.append(byte(pixels[i]))
                else:
                    r, g, b = (byte(v) for v in pixels[i:i + 3])
                    expected.append((19595 * r + 38470 * g + 7471 * b + 32768) >> 16)
            image = _core.Image._migration_native_frombytes(mode, (count, 1), source)
            receipts.take_pipeline_telemetry()
            output = _core.ops_grayscale(image)
            actual = output.tobytes()
            receipt = receipts.take_pipeline_telemetry() or {}
            selections = [s for op in receipt.get("operation_telemetry", ())
                          if op.get("operation") == "Grayscale" for s in op.get("strategy_selections", ())]
            if (output.mode != "L" or actual != expected or not selections
                    or any(s.get("mode") != mode or s.get("architecture") != "default" for s in selections)):
                raise RuntimeError(f"{selector} {mode}/{count} native Grayscale differs")


def convert_captured_route_cases(image_type, receipts=None, selector=None):
    """Compare eager and lazy Convert paths with a captured CPU route."""
    import hashlib
    import warnings
    from contextlib import nullcontext

    if receipts is not None:
        from pillow_rs import _core
        from pillow_rs.image import _execution_context_scope

    cases = (("L", "RGB", {}, None), ("RGB", "L", {}, None),
             ("RGB", "RGB", {}, None), ("RGB", "L", {"matrix": (.3, .59, .11, 0)}, None),
             ("RGB", "P", {"colors": 8}, None), ("P", "RGBA", {}, bytes((0, 128, 255))),
             ("L", "RGBA", {}, 17), ("I", "RGBX", {}, None))
    results = []
    for source, target, options, transparency in cases:
        bands = {"L": 1, "RGB": 3, "P": 1, "I": 4}[source]
        data = bytes((i * 37 + 11) % 256 for i in range(33 * 2 * bands))
        image = image_type.frombytes(source, (33, 2), data)
        if source == "P":
            image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
        image.info["comment"] = b"captured route"
        if transparency is not None:
            image.info["transparency"] = transparency
        scope = None
        if receipts is not None:
            _core._set_migration_target_architecture(selector)
            context = image._capture_execution_context()
            _core._set_migration_target_architecture("default")
            scope = _execution_context_scope(image, context, override=True)
            receipts.take_pipeline_telemetry()
        with (scope if scope is not None else nullcontext()):
            with warnings.catch_warnings(record=True) as caught:
                warnings.simplefilter("always")
                try:
                    output = image.convert(target, **options)
                    immediate = receipts.take_pipeline_telemetry() if receipts is not None else None
                    pixels = hashlib.sha256(output.tobytes()).hexdigest()
                    palette = output.getpalette("RGBA")
                    info = repr(sorted(output.info.items()))
                    result = ["ok", output.mode, pixels, palette, info]
                except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
                    result = [type(error).__name__, str(error)]
                    immediate = None
                terminal = receipts.take_pipeline_telemetry() if receipts is not None else None
        results.append([source, target, result, [(type(w.message).__name__, str(w.message)) for w in caught],
                        [immediate or {}, terminal or {}] if receipts is not None else None])
    if receipts is not None:
        _core._set_migration_target_architecture(selector)
    return results


def convert_captured_route_oracle_cases():
    """Collect public Convert results without the target's routing context."""
    program = (inspect.getsource(convert_captured_route_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_captured_route_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_captured_routes(image_type, receipts, selector, expected):
    """Check results and ensure captured routes survive eager and lazy work."""
    actual = convert_captured_route_cases(image_type, receipts, selector)
    phases = {0: (1, "Convert"), 1: (1, "Grayscale"), 3: (0, "Convert"),
              4: (0, "Convert"), 5: (1, "Convert"),
              6: (0, "ImagingCoreConvertTransparent"), 7: (0, "Convert")}
    for case_index, (case, reference) in enumerate(zip(actual, expected, strict=True)):
        if case[:-1] != reference[:-1]:
            raise RuntimeError(f"{selector} captured Convert {case[:2]} differs from Pillow")
        phase = phases.get(case_index)
        if phase is not None:
            index, name = phase
            operations = case[-1][index].get("operation_telemetry", ())
            if not any(operation.get("operation") == name and operation.get("strategy_selections")
                       for operation in operations):
                raise RuntimeError(f"{selector} captured Convert {case[:2]} omitted {name}")
            # These two routes have eligible NEON kernels on ARM. The global
            # selector was reset after capture, so selecting NEON proves handoff.
            if (selector == "neon" and case_index in (0, 1)
                    and receipts.has_declared_architecture(name, case[0])):
                selections = [selection for operation in operations if operation.get("operation") == name
                              for selection in operation.get("strategy_selections", ())]
                if not any(selection["architecture"] == "neon" for selection in selections):
                    raise RuntimeError(f"captured Convert {case[:2]} lost its NEON route")


def convert_palette_options_cases(image_type, receipts=None):
    """Compare adaptive admission and RGBA palette conversions at several sizes."""
    import hashlib
    import warnings

    results = []
    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2, "RGB": 3,
             "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4, "YCbCr": 3, "HSV": 3}
    for size in ((0, 2), (3, 2), (7, 5), (19, 11)):
        for source, channels in modes.items():
            data = bytes((i * 79 + 13) % 256 for i in range(size[0] * size[1] * channels))
            image = image_type.frombytes(source, size, data)
            if source in ("P", "PA"):
                image.putpalette(bytes((i * 17) % 256 for i in range(768)))
            image.info["comment"] = b"palette options"
            for target in ("P", "PA"):
                for palette, colors in ((0, 1), (0, 3), (1, 3), (1, 256), (1, 0), (1, 257)):
                    if receipts is not None:
                        receipts.take_pipeline_telemetry()
                    with warnings.catch_warnings(record=True) as caught:
                        warnings.simplefilter("always")
                        try:
                            output = image.convert(target, palette=palette, colors=colors)
                            table = output.getpalette("RGBA")
                            result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest(),
                                      hashlib.sha256(bytes(table)).hexdigest() if table else None,
                                      repr(sorted(output.info.items()))]
                        except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
                            result = [type(error).__name__, str(error)]
                    if receipts is not None:
                        receipts.take_pipeline_telemetry()
                    results.append([size, source, target, palette, colors, result,
                                    [(type(w.message).__name__, str(w.message)) for w in caught]])
    return results


def convert_palette_options_oracle_cases():
    """Collect palette-option behavior from the isolated Pillow oracle."""
    program = (inspect.getsource(convert_palette_options_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_palette_options_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_palette_options(image_type, receipts, selector, expected):
    """Compare palette indices, palette entries, metadata and errors."""
    actual = json.loads(json.dumps(convert_palette_options_cases(image_type, receipts)))
    failures = [(a[:5], a[5][:2], b[5][:2]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Convert palette options differ in {len(failures)} cases: {failures[:12]}")


def convert_argument_boundary_cases(image_type):
    """Observe conversion argument validation, including signed C-int overflow."""
    import hashlib
    import warnings

    results = []
    for source, channels in {"L": 1, "LA": 2, "P": 1, "PA": 2, "RGB": 3, "RGBA": 4}.items():
        image = image_type.frombytes(source, (7, 5), bytes((i * 79 + 13) % 256 for i in range(35 * channels)))
        if source in ("P", "PA"):
            image.putpalette(bytes((i * 17) % 256 for i in range(768)))
        for target in ("P", "PA", "L", "RGB", "RGBA", "1"):
            for options in ({"dither": "bad"}, {"dither": []}, {"dither": -1},
                            {"dither": 2**31}, {"dither": -(2**31)-1}, {"dither": 2**100},
                            {"palette": 1, "colors": "bad"}, {"palette": 1, "colors": None},
                            {"palette": 1, "colors": 1.5}, {"palette": 1, "colors": 2**40},
                            {"palette": 1, "colors": -(2**40)}, {"palette": "ADAPTIVE", "colors": 3}):
                with warnings.catch_warnings(record=True) as caught:
                    warnings.simplefilter("always")
                    try:
                        output = image.convert(target, **options)
                        palette = output.getpalette("RGBA")
                        result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest(),
                                  hashlib.sha256(bytes(palette)).hexdigest() if palette else None]
                    except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
                        result = [type(error).__name__, str(error)]
                results.append([source, target, repr(options), result,
                                [(type(w.message).__name__, str(w.message)) for w in caught]])
    return results


def convert_argument_boundary_oracle_cases():
    """Collect argument validation from the isolated Pillow oracle."""
    program = (inspect.getsource(convert_argument_boundary_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_argument_boundary_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_argument_boundaries(image_type, selector, expected):
    """Compare argument error classes, messages and successful outputs."""
    actual = json.loads(json.dumps(convert_argument_boundary_cases(image_type)))
    failures = [(a[:3], a[3][:2], b[3][:2]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Convert argument boundaries differ in {len(failures)} cases: {failures[:12]}")


def convert_palette_callback_cases(image_type):
    """Capture palette comparison order, exceptions and resulting pixels."""
    import hashlib

    class PaletteProbe:
        def __init__(self, eq, ne):
            self.eq, self.ne, self.calls = eq, ne, []

        def __eq__(self, other):
            self.calls.append("eq")
            if self.eq == "error":
                raise RuntimeError("eq failed")
            return self.eq

        def __ne__(self, other):
            self.calls.append("ne")
            if self.ne == "error":
                raise RuntimeError("ne failed")
            return self.ne

    results = []
    for source in ("L", "P", "PA", "RGB", "RGBA"):
        image = image_type.new(source, (3, 2))
        for target in ("P", "PA", "L", "RGB", "RGBA"):
            for eq, ne in ((False, True), (False, False), (True, False),
                           (True, True), ("error", True), (False, "error")):
                palette = PaletteProbe(eq, ne)
                try:
                    output = image.convert(target, palette=palette, colors=3)
                    table = output.getpalette("RGBA")
                    result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest(),
                              hashlib.sha256(bytes(table)).hexdigest() if table else None]
                except (ValueError, TypeError, OSError, OverflowError, RuntimeError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([source, target, eq, ne, palette.calls, result])
    return results


def convert_palette_callback_oracle_cases():
    """Collect palette comparison behavior from the isolated Pillow oracle."""
    program = (inspect.getsource(convert_palette_callback_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_palette_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_palette_callbacks(image_type, selector, expected):
    """Compare callback ordering and results against Pillow."""
    actual = convert_palette_callback_cases(image_type)
    failures = [(a[:5], b[:5], a[5][:2], b[5][:2])
                for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Convert palette callbacks differ in {len(failures)} cases: {failures[:12]}")


def convert_matrix_callback_cases(image_type):
    """Observe matrix sequence access and numeric conversion at the host boundary."""
    class Number:
        def __init__(self, fail):
            self.fail, self.calls = fail, []

        def __float__(self):
            self.calls.append("float")
            if self.fail:
                raise RuntimeError("float failed")
            return 0.5

    class Sequence:
        def __init__(self, values):
            self.values, self.calls = values, []

        def __bool__(self):
            self.calls.append("bool")
            return True

        def __len__(self):
            self.calls.append("len")
            return len(self.values)

        def __getitem__(self, index):
            self.calls.append(f"get{index}")
            return self.values[index]

    results = []
    for source in ("L", "RGB", "RGBA"):
        for target in ("L", "RGB"):
            for kind in ("sequence", "error", "short", "dict", "bytes", "bytearray", "string", "number"):
                number = Number(kind == "error")
                values = [number, 0, 0, 0]
                matrix = {
                    "sequence": Sequence(values), "error": Sequence(values),
                    "short": Sequence(values[:2]), "dict": dict(enumerate(values)),
                    "bytes": b"1000", "bytearray": bytearray(b"1000"),
                    "string": "1000", "number": 42,
                }[kind]
                try:
                    output = image_type.new(source, (2, 2)).convert(target, matrix)
                    result = ["ok", output.mode, output.tobytes().hex()]
                except (ValueError, TypeError, OSError, OverflowError, RuntimeError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([source, target, kind, getattr(matrix, "calls", []), number.calls, result])
    return results


def convert_matrix_callback_oracle_cases():
    """Collect matrix protocol behavior from the isolated Pillow interpreter."""
    program = (inspect.getsource(convert_matrix_callback_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(convert_matrix_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_matrix_callbacks(image_type, selector, expected):
    """Compare sequence protocol calls, outputs and exceptions."""
    failures = [(a, b) for a, b in zip(convert_matrix_callback_cases(image_type), expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Convert matrix callbacks differ in {len(failures)} cases: {failures[:8]}")


def convert_dither_callback_cases(image_type):
    """Capture dither index faults, including LAB and palette bypasses."""
    class Dither:
        def __init__(self):
            self.called = False

        def __index__(self):
            self.called = True
            raise RuntimeError("dither failed")

    results = []
    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    for source in modes:
        for target in modes:
            dither = Dither()
            try:
                output = image_type.new(source, (3, 2)).convert(target, dither=dither)
                result = ["ok", output.mode]
            except (ValueError, TypeError, OSError, OverflowError, RuntimeError) as error:
                result = [type(error).__name__, str(error)]
            results.append([source, target, dither.called, result])
    return results


def convert_dither_callback_oracle_cases():
    """Collect dither fault ordering from isolated Pillow."""
    program = (inspect.getsource(convert_dither_callback_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(convert_dither_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_dither_callbacks(image_type, selector, expected):
    """Compare dither consumption and resulting faults with Pillow."""
    failures = [(a, b) for a, b in zip(convert_dither_callback_cases(image_type), expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Convert dither callbacks differ in {len(failures)} cases: {failures[:8]}")


def convert_dither_retry_cases(image_type):
    """Capture repeated dither reads, faults and resulting pixel values."""
    import hashlib

    class Dither:
        def __init__(self, fail):
            self.calls = 0
            self.fail = fail

        def __index__(self):
            self.calls += 1
            if self.fail and self.calls == 2:
                raise RuntimeError("second dither failed")
            return int(self.calls > 1)

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for source in modes:
        image = image_type.new(source, (13, 7))
        bands = len(image.getbands())
        for y in range(7):
            for x in range(13):
                value = (x * 17 + y * 31) % 256
                pixel = value if bands == 1 else tuple((value + i * 53) % 256 for i in range(bands))
                image.putpixel((x, y), pixel)
        for target in modes:
            for fail in (False, True):
                dither = Dither(fail)
                try:
                    output = image.convert(target, dither=dither)
                    result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest()]
                except (ValueError, TypeError, OSError, OverflowError, RuntimeError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([source, target, fail, dither.calls, result])
    return results


def convert_dither_retry_oracle_cases():
    """Collect stateful dither behavior from isolated Pillow."""
    program = (inspect.getsource(convert_dither_retry_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(convert_dither_retry_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_dither_retries(image_type, selector, expected):
    """Compare repeated dither consumption with Pillow."""
    failures = [(a, b) for a, b in zip(convert_dither_retry_cases(image_type), expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Convert dither retries differ in {len(failures)} cases: {failures[:8]}")


def convert_mode_callback_cases(image_type):
    """Capture host mode and matrix callback order and public results."""
    class Mode:
        def __init__(self, truth, equality):
            self.truth, self.equality, self.log = truth, equality, []

        def __bool__(self):
            self.log.append("bool")
            if self.truth == "error":
                raise RuntimeError("mode bool failed")
            return self.truth

        def __eq__(self, other):
            self.log.append("eq:" + str(other))
            if self.equality == "error":
                raise RuntimeError("mode equality failed")
            return other in self.equality

    class Matrix:
        def __init__(self, truth):
            self.truth, self.log = truth, []

        def __bool__(self):
            self.log.append("bool")
            if self.truth == "error":
                raise RuntimeError("matrix bool failed")
            return self.truth

    class ModeString(str):
        def __new__(cls, value):
            instance = super().__new__(cls, value)
            instance.log = []
            return instance

        def __bool__(self):
            self.log.append("bool")
            return True

        def __eq__(self, other):
            self.log.append("eq:" + str(other))
            return super().__eq__(other)

        __hash__ = str.__hash__

    class MatrixValues(Matrix):
        def __len__(self):
            return 4

        def __getitem__(self, index):
            return (1.0, 0.0, 0.0, 0.0)[index]

    class StatefulMode(ModeString):
        def __new__(cls, value, answers):
            instance = super().__new__(cls, value)
            instance.answers = iter(answers)
            return instance

        def __eq__(self, other):
            self.log.append("eq:" + str(other))
            answer = next(self.answers, None)
            if answer == "error":
                raise RuntimeError("mode equality failed")
            return str.__eq__(self, other) if answer is None else answer

    results = []
    for source in ("L", "P", "RGB", "RGBA", "LAB"):
        for truth in (False, True, "error"):
            for equality in ((), ("L",), (source,), ("P",), ("PA",), ("LAB",),
                             ("RGB",), ("RGBA",), ("RGBX",), "error"):
                for matrix_truth in (False, True, "error"):
                    mode, matrix = Mode(truth, equality), Matrix(matrix_truth)
                    try:
                        output = image_type.new(source, (2, 2)).convert(mode, matrix=matrix)
                        result = ["ok", output.mode, output.tobytes().hex()]
                    except Exception as error:
                        result = [type(error).__name__, str(error)]
                    results.append([source, truth, equality, matrix_truth, mode.log, matrix.log, result])
        for target in ("1", "L", "P", "PA", "RGB", "RGBA", "RGBX", "LAB", "I;16"):
            for truth in (None, False, True, "error"):
                mode = ModeString(target)
                matrix = None if truth is None else MatrixValues(truth)
                try:
                    output = image_type.new(source, (2, 2)).convert(mode, matrix=matrix)
                    result = ["ok", output.mode, output.tobytes().hex()]
                except Exception as error:
                    result = [type(error).__name__, str(error)]
                results.append([source, "string", target, truth, mode.log,
                                [] if matrix is None else matrix.log, result])
            for answers in ((False,), (True,), (False, True), (False, False, True),
                            ("error",), (False, "error")):
                mode = StatefulMode(target, answers)
                try:
                    output = image_type.new(source, (2, 2)).convert(mode)
                    result = ["ok", output.mode, output.tobytes().hex()]
                except Exception as error:
                    result = [type(error).__name__, str(error)]
                results.append([source, "stateful", target, answers, mode.log, [], result])
    return results


def convert_mode_callback_oracle_cases():
    """Collect custom mode behavior from isolated Pillow."""
    program = (inspect.getsource(convert_mode_callback_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(convert_mode_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_mode_callbacks(image_type, selector, expected):
    """Compare custom mode callback ordering with Pillow."""
    actual = json.loads(json.dumps(convert_mode_callback_cases(image_type)))
    failures = [(a, b) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Convert mode callbacks differ in {len(failures)} cases: {failures[:8]}")


def convert_transparency_cases(image_type, receipts=None):
    """Capture conversion and source mutations with transparency keys."""
    import hashlib
    import warnings

    def snapshot(image):
        palette = image.getpalette("RGBA")
        info = []
        for key, value in sorted(image.info.items()):
            if key == "icc_profile" and isinstance(value, bytes) and len(value) > 36:
                value = value[:24] + bytes(12) + value[36:]
            info.append((key, hashlib.sha256(value).hexdigest() if isinstance(value, bytes) else repr(value)))
        return [image.mode, hashlib.sha256(image.tobytes()).hexdigest(),
                hashlib.sha256(bytes(palette)).hexdigest() if palette else None, info]

    results = []
    for source in ("1", "L", "LA", "P", "PA", "RGB", "RGBA", "I", "I;16", "I;16L", "I;16B", "I;16N"):
        for key in (17, (12, 34, 56), bytes((0, 128, 255))):
            for target in ("L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "LAB"):
                image = image_type.new(source, (4, 2))
                if source in ("P", "PA"):
                    image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
                image.info.update(transparency=key, comment=b"source")
                if receipts is not None:
                    receipts.take_pipeline_telemetry()
                with warnings.catch_warnings(record=True) as caught:
                    warnings.simplefilter("always")
                    try:
                        output = image.convert(target)
                        result = ["ok", snapshot(output)]
                        if output.mode == "LAB":
                            result.append(snapshot(output.convert("RGBA")))
                    except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
                        result = [type(error).__name__, str(error)]
                if receipts is not None:
                    receipts.take_pipeline_telemetry()
                results.append([source, repr(key), target, result, snapshot(image),
                                [(type(w.message).__name__, str(w.message)) for w in caught]])
    return results


def convert_transparency_oracle_cases():
    """Collect public transparency behavior from the pinned Pillow."""
    program = (inspect.getsource(convert_transparency_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(convert_transparency_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_transparency(image_type, receipts, selector, expected):
    """Compare output and source metadata after transparent conversions."""
    actual = json.loads(json.dumps(convert_transparency_cases(image_type, receipts)))
    failures = [(a[:3], [i for i in range(3, 6) if a[i] != b[i]])
                for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Convert transparency differs in {len(failures)} cases: {failures[:12]}")


def convert_copy_override_cases(image_type):
    """Capture public copy dispatch for identity and palette conversions."""
    class CopyImage(image_type.Image):
        def copy(self):
            return "copy override"

    results = []
    for mode in ("L", "RGB", "RGBA", "P", "PA"):
        # Construct through the public factory, then change the class so both
        # implementations retain their own native image state.
        image = image_type.new(mode, (2, 2))
        image.__class__ = CopyImage
        for target in (None, "", False, 0, [], (), mode):
            for matrix in (None, (), [], False, 0):
                try:
                    output = image.convert(target, matrix)
                    result = output if isinstance(output, str) else [output.mode, output.tobytes().hex()]
                except (ValueError, TypeError, OSError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, repr(target), repr(matrix), result])
    return results


def convert_copy_override_oracle_cases():
    """Collect identity conversion dispatch from the isolated Pillow process."""
    program = (inspect.getsource(convert_copy_override_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(convert_copy_override_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_copy_override(image_type, selector, expected):
    """Compare public copy overrides used by identity conversion."""
    if convert_copy_override_cases(image_type) != expected:
        raise RuntimeError(f"{selector} Convert copy override differs from Pillow")


def convert_matrix_cases(image_type):
    """Capture matrix conversion with varied samples and metadata."""
    import hashlib

    matrices = ((1., 0., 0., 0.), (.3, .59, .11, 0.),
                (0., 1., 0., 0., 0., 0., 1., 0., 1., 0., 0., 0.),
                (.1, .2, .3, 4., -.2, .5, .7, 3., 1.2, -.1, 0., -7.),
                (1., 2.), (), [1] * 13)
    modes = ("1", "L", "LA", "P", "PA", "RGB", "RGBA", "RGBX", "CMYK",
             "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    bands = {"LA": 2, "PA": 2, "RGB": 3, "RGBA": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    results = []
    for source in modes:
        data = bytes((i * 37 + 11) % 256 for i in range(15 * bands.get(source, 1)))
        image = image_type.frombytes(source, (5, 3), data)
        if source in ("P", "PA"):
            image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
        image.info["transparency"] = (12, 34, 56)
        for target in ("L", "RGB", "LAB", "RGBA", source):
            for matrix in matrices:
                try:
                    output = image.convert(target, matrix)
                    pixels = output.tobytes()
                    # Pillow leaves the other two RGB rows undefined for a
                    # four-coefficient matrix. Compare the defined channel.
                    if len(matrix) == 4 and target == "RGB" and source != target:
                        pixels = pixels[::3]
                    info = {}
                    for key, value in output.info.items():
                        if key == "icc_profile" and isinstance(value, bytes) and len(value) > 36:
                            value = value[:24] + bytes(12) + value[36:]
                        info[key] = hashlib.sha256(value).hexdigest() if isinstance(value, bytes) else value
                    result = ["ok", output.mode, hashlib.sha256(pixels).hexdigest(), repr(sorted(info.items()))]
                except (ValueError, TypeError, OSError, OverflowError, IndexError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([source, target, list(matrix), result])
    return results


def convert_matrix_oracle_cases():
    """Collect matrix conversion results in the isolated Pillow process."""
    program = (inspect.getsource(convert_matrix_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(convert_matrix_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_convert_matrix(image_type, selector, expected):
    """Compare defined matrix output samples and errors with Pillow."""
    for actual, reference in zip(convert_matrix_cases(image_type), expected, strict=True):
        if actual != reference:
            raise RuntimeError(f"{selector} Convert matrix {actual[:3]} differs from Pillow")
