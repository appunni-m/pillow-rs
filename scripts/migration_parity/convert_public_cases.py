"""Compare public mode conversion across Pillow's supported identities."""

import inspect
import json
import subprocess
import sys


def convert_public_cases(image_type, receipts=None):
    """Capture pixels, palettes, metadata and errors for direct conversions."""
    import hashlib
    import struct

    modes = {"1": 1, "L": 1, "LA": 2, "La": 2, "P": 1, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    results = []
    for size in ((7, 3), (19, 11)):
        count = size[0] * size[1]
        for source, channels in modes.items():
            if source == "F":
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
