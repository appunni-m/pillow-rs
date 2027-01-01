"""Public ImageEnhance and LAB conversion contracts against live Pillow."""

import json
import subprocess
import sys


def public_enhancement_cases() -> list:
    """Collect public results and exceptions from the isolated Pillow oracle."""
    program = '''
import json, sys
from PIL import Image, ImageEnhance
results = []
for mode in ('1', 'L', 'LA', 'P', 'PA', 'RGB', 'RGBA', 'RGBX', 'CMYK',
             'YCbCr', 'LAB', 'HSV', 'I', 'F', 'I;16', 'I;16L', 'I;16B', 'I;16N'):
    for size in ((1, 1), (3, 3), (17, 11)):
        image = Image.new(mode, size, 1)
        for operation in ('Brightness', 'Color', 'Contrast', 'Sharpness'):
            for factor in (0.0, 0.3, 1.0, 1.2):
                try:
                    output = getattr(ImageEnhance, operation)(image).enhance(factor)
                    result = ['ok', output.mode, output.tobytes().hex()]
                except (ValueError, TypeError, OSError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, size, operation, factor, result])
json.dump(results, sys.stdout)
'''
    oracle = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            check=True)
    return json.loads(oracle.stdout)


def probe_public_enhancement(image_type: object, selector: str, cases: list) -> None:
    """Check the public wrapper under the selected CPU architecture."""
    from PIL import ImageEnhance

    for mode, size, operation, factor, expected in cases:
        image = image_type.new(mode, tuple(size), 1)
        try:
            output = getattr(ImageEnhance, operation)(image).enhance(factor)
            result = ["ok", output.mode, output.tobytes().hex()]
        except (ValueError, TypeError, OSError) as error:
            result = [type(error).__name__, str(error)]
        if result != expected:
            raise RuntimeError(f"{selector} {mode} {size} {operation} {factor} differs from Pillow")


def lab_convert_cases() -> list:
    """Collect public conversion results, including matrix admission errors."""
    program = '''
import json
from PIL import Image
results = []
for source in ('LAB', 'L', 'RGB', 'RGBA', 'YCbCr', 'HSV'):
    for target in ('L', 'RGB', 'RGBA', 'RGBX', 'LAB', 'P', 'XYZ'):
        for matrix in (None, (1., 0., 0., 0.), (1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.)):
            try:
                image = Image.new(source, (2, 2), 1)
                output = image.convert(target, matrix)
                pixels = output.tobytes()
                # NOTE: Pillow's four-coefficient RGB matrix leaves rows 2
                # and 3 uninitialized. Only the first output channel is defined.
                if matrix is not None and len(matrix) == 4 and target == 'RGB':
                    pixels = pixels[::3]
                result = ['ok', output.mode, pixels.hex()]
            except (ValueError, TypeError, OSError) as error:
                result = [type(error).__name__, str(error)]
            results.append([source, target, matrix, result])
print(json.dumps(results))
'''
    oracle = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            check=True)
    return json.loads(oracle.stdout)


def probe_lab_convert(image_type: object, selector: str, cases: list) -> None:
    """Check LAB conversions and the public matrix source contract."""
    for source, target, matrix, expected in cases:
        try:
            image = image_type.new(source, (2, 2), 1)
            output = image.convert(target, tuple(matrix) if matrix is not None else None)
            pixels = output.tobytes()
            # NOTE: The remaining RGB rows are undefined for four coefficients.
            if matrix is not None and len(matrix) == 4 and target == "RGB":
                pixels = pixels[::3]
            result = ["ok", output.mode, pixels.hex()]
        except (ValueError, TypeError, OSError) as error:
            result = [type(error).__name__, str(error)]
        if result != expected:
            raise RuntimeError(f"{selector} {source} -> {target}, matrix={matrix} differs from Pillow")
