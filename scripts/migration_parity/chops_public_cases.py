"""Compare public ImageChops operations across native raster identities."""

import inspect
import json
import subprocess
import sys


def chops_public_cases(image_type, chops):
    """Capture public pixels, metadata, and errors for paired mode inputs."""
    import hashlib

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    operations = ("add", "subtract", "multiply", "screen", "darker", "lighter",
                  "difference", "overlay", "hard_light", "soft_light", "add_modulo",
                  "subtract_modulo", "logical_and", "logical_or", "logical_xor")

    def source(mode, size, seed):
        image = image_type.frombytes(mode, size, bytes(
            (i * 37 + seed) % 256 for i in range(size[0] * size[1] * modes[mode])))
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
        except (ValueError, TypeError, OSError, OverflowError, ZeroDivisionError) as error:
            return [type(error).__name__, str(error)]

    results = []
    for first in modes:
        a = source(first, (9, 3), 11)
        for second in modes:
            for size in ((9, 3), (3, 2)):
                b = source(second, size, 37)
                for operation in operations:
                    results.append([operation, first, second, size,
                                    observe(lambda: getattr(chops, operation)(a, b))])
        for operation in ("add", "subtract"):
            b = source(first, (9, 3), 37)
            for scale, offset in ((0, 0), (0.5, -3), (2.0, 17), (-1, 0)):
                results.append([operation, first, first, (scale, offset),
                                observe(lambda: getattr(chops, operation)(a, b, scale, offset))])
    # Include scalar tails and full vector blocks around float-to-int boundaries.
    for width in (1, 7, 8, 9, 16, 17, 33):
        a = source("RGB", (width, 2), 11)
        b = source("RGB", (width, 2), 37)
        for operation in ("add", "subtract"):
            for scale in ("0.0", "-0.0", "nan", "inf", "1e-40", "-1e-40"):
                results.append([operation, "RGB", "RGB", (width, scale),
                                observe(lambda: getattr(chops, operation)(a, b, float(scale), 0))])
    return results


def chops_public_oracle_cases():
    """Collect the same workflows in the isolated Pillow environment."""
    program = (inspect.getsource(chops_public_cases)
               + "\nimport json\nfrom PIL import Image, ImageChops\n"
               + "print(json.dumps(chops_public_cases(Image, ImageChops)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_chops_public(image_type, chops, selector, expected):
    """Compare all paired public outcomes with the pinned oracle."""
    actual = json.loads(json.dumps(chops_public_cases(image_type, chops)))
    failures = [(observed[:4], observed[4][:2], reference[4][:2])
                for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} ImageChops differs in {len(failures)} cases: {failures[:8]}")
