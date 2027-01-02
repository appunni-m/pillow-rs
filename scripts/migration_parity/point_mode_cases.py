"""Public Point mode-output checks with defined Pillow pixel samples."""

import inspect
import json
import subprocess
import sys


def point_mode_cases(image_type, receipts=None):
    """Exercise single-band source modes, target layouts and LUT boundaries."""
    import hashlib

    results = []
    for source in ("1", "L", "P"):
        data = bytes(range(32 if source == "1" else 256))
        image = image_type.frombytes(source, (256, 1), data)
        if source == "P":
            image.putpalette(bytes((i * 17 + 7) & 255 for i in range(768)))
        for target in ("1", "L", "P", "LA", "La", "PA", "RGB", "RGBA", "RGBa",
                       "RGBX", "CMYK", "YCbCr", "LAB", "HSV", "I", "F"):
            bands = {"LA": 2, "La": 2, "PA": 2, "RGB": 3, "YCbCr": 3,
                     "LAB": 3, "HSV": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4,
                     "CMYK": 4}.get(target, 1)
            for shape in ("identity", "nonlinear", "clipped", "short"):
                length = 256 * bands
                if shape == "identity":
                    lut = [i & 255 for i in range(length)]
                elif shape == "nonlinear":
                    lut = [(i * 73 + (i >> 4) * 19 + 7) & 255 for i in range(length)]
                elif shape == "clipped":
                    lut = [(i * 37) % 700 - 200 for i in range(length)]
                else:
                    lut = [1, 2, 3]
                if receipts is not None:
                    receipts.take_pipeline_telemetry()
                try:
                    output = image.point(lut, target)
                    pixels = output.tobytes()
                    # Pillow's cross-band Point leaves physical padding and
                    # some alpha lanes uninitialized. Compare only defined
                    # public samples, not raw padding from those allocations.
                    if target in ("LA", "La", "PA"):
                        pixels = pixels[::2]
                    result = ["ok", output.mode, hashlib.sha256(pixels).hexdigest()]
                except (ValueError, TypeError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                if receipts is not None:
                    receipt = receipts.take_pipeline_telemetry() or {}
                    if result[0] == "ok" and target != source:
                        operations = receipt.get("operation_telemetry", ())
                        if not any(op.get("strategy_selections") for op in operations):
                            raise RuntimeError(f"Point {source}->{target}/{shape} omitted its strategy")
                results.append([source, target, shape, result])
    return results


def point_mode_oracle():
    """Collect defined public outputs in the isolated Pillow process."""
    program = (inspect.getsource(point_mode_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(point_mode_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_point_modes(image_type, receipts, selector, expected):
    """Compare mode outputs and validate selected CPU strategies."""
    actual = point_mode_cases(image_type, receipts)
    failures = [(a[:3], a[3], b[3]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} Point mode outputs differ in {len(failures)} cases: {failures[:6]}")
