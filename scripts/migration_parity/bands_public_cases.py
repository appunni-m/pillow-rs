"""Compare public Split and Merge mode, pixel, and fault contracts."""

import inspect
import json
import subprocess
import sys


def bands_public_cases(image_type):
    """Capture split bands and their reconstruction across native modes."""
    import hashlib

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}

    def source(mode, size):
        image = image_type.frombytes(mode, size, bytes(
            (i * 37 + 11) % 256 for i in range(size[0] * size[1] * modes[mode])))
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
        image.info["comment"] = b"bands"
        return image

    def observe(image):
        palette = image.getpalette()
        return [image.mode, list(image.size), hashlib.sha256(image.tobytes()).hexdigest(),
                hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                repr(sorted(image.info.items()))]

    results = []
    for mode in modes:
        for size in ((7, 3), (0, 3)):
            image = source(mode, size) if size[0] else image_type.new(mode, size)
            try:
                bands = image.split()
                result = ["ok", [observe(band) for band in bands]]
            except (ValueError, TypeError, OSError, OverflowError) as error:
                bands = ()
                result = [type(error).__name__, str(error)]
            results.append(["split", mode, size, result])
            for target in modes:
                try:
                    result = ["ok", observe(image_type.merge(target, bands))]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                results.append(["merge", mode, size, target, result])
    return results


def bands_public_oracle_cases():
    """Collect the same public workflows from the pinned Pillow oracle."""
    program = (inspect.getsource(bands_public_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(bands_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_bands_public(image_type, selector, expected):
    """Compare Split and Merge outputs and public exceptions."""
    actual = json.loads(json.dumps(bands_public_cases(image_type)))
    failures = [(observed[:-1], observed[-1][:1], reference[-1][:1])
                for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} band operations differ in {len(failures)} cases: {failures[:8]}")
