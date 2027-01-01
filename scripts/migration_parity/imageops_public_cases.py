"""Focused public ImageOps comparisons with the pinned Pillow oracle."""

import inspect
import json
import subprocess
import sys


def imageops_public_cases(image_type, imageops):
    """Observe pixels, palette, metadata and faults across native modes."""
    import hashlib

    results = []
    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    operations = (("invert", ()), ("grayscale", ()), ("posterize", (0,)),
                  ("posterize", (4,)), ("posterize", (8,)), ("solarize", (-1,)),
                  ("solarize", (128,)), ("solarize", (256,)), ("equalize", ()),
                  ("autocontrast", ((5, 10),)), ("colorize", ("black", "white", "red")),
                  ("expand", ((1, 2, 3, 4),)), ("crop", (2,)), ("flip", ()), ("mirror", ()))
    for mode, channels in modes.items():
        image = image_type.frombytes(mode, (19, 13), bytes(
            (index * 37 + 11) % 256 for index in range(19 * 13 * channels)))
        if mode in ("P", "PA"):
            image.putpalette(bytes((index * 13 + 7) % 256 for index in range(768)))
        for operation, arguments in operations:
            try:
                output = getattr(imageops, operation)(image, *arguments)
                result = ["ok", output.mode, list(output.size),
                          hashlib.sha256(output.tobytes()).hexdigest(),
                          output.getpalette(), repr(sorted(output.info.items()))]
            except (ValueError, TypeError, OSError, OverflowError, NotImplementedError) as error:
                result = [type(error).__name__, str(error)]
            results.append([mode, operation, list(arguments), result])
    return results


def imageops_public_oracle_cases():
    """Run the same public workflows in an isolated Pillow interpreter."""
    program = (inspect.getsource(imageops_public_cases)
               + "\nimport json\nfrom PIL import Image, ImageOps\n"
               + "print(json.dumps(imageops_public_cases(Image, ImageOps)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_imageops_public(image_type, imageops, selector, expected):
    """Compare public ImageOps results and exceptions with Pillow."""
    actual = json.loads(json.dumps(imageops_public_cases(image_type, imageops)))
    failures = [(observed[:3], observed[3][:2], reference[3][:2])
                for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} ImageOps differs in {len(failures)} cases: {failures[:8]}")
