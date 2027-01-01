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
