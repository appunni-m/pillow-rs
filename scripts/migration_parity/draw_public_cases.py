"""Compare public drawing primitives across native image identities."""

import inspect
import json
import subprocess
import sys


def draw_public_cases(image_type, draw_module):
    """Capture independent drawing outcomes, including public exceptions."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    commands = (
        ("point", ((2, 3),), {"fill": 97}),
        ("line", ([(1, 1), (13, 9), (4, 14)],), {"fill": 97, "width": 1}),
        ("line", ([(1, 1), (13, 9), (4, 14)],), {"fill": 97, "width": 6, "joint": "curve"}),
        ("rectangle", ((2, 3, 14, 13),), {"fill": 97, "outline": 211, "width": 2}),
        ("ellipse", ((2, 3, 14, 13),), {"fill": 97, "outline": 211, "width": 2}),
        ("polygon", ([(1, 1), (15, 4), (8, 15)],), {"fill": 97, "outline": 211, "width": 3}),
        ("arc", ((2, 3, 14, 13), 20, 245), {"fill": 97, "width": 2}),
        ("chord", ((2, 3, 14, 13), 20, 245), {"fill": 97, "outline": 211, "width": 2}),
        ("pieslice", ((2, 3, 14, 13), 20, 245), {"fill": 97, "outline": 211, "width": 2}),
        ("rounded_rectangle", ((1, 2, 15, 14),),
         {"radius": 4, "fill": 97, "outline": 211, "width": 2}),
        ("circle", ((8, 8), 5), {"fill": 97, "outline": 211, "width": 2}),
    )
    results = []
    for mode in modes:
        for name, args, kwargs in commands:
            image = image_type.new(mode, (17, 17))
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
            try:
                getattr(draw_module.Draw(image), name)(*args, **kwargs)
                palette = image.getpalette()
                result = ["ok", image.mode, hashlib.sha256(image.tobytes()).hexdigest(),
                          hashlib.sha256(bytes(palette)).hexdigest() if palette else None]
            except (ValueError, TypeError, OSError, OverflowError, IndexError, NotImplementedError) as error:
                result = [type(error).__name__, str(error)]
            results.append([mode, name, result])
    return results


def draw_public_oracle_cases():
    """Collect matching results from the isolated Pillow interpreter."""
    program = (inspect.getsource(draw_public_cases)
               + "\nimport json\nfrom PIL import Image, ImageDraw\n"
               + "print(json.dumps(draw_public_cases(Image, ImageDraw)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_draw_public(image_type, draw_module, selector, expected):
    """Compare drawing outputs and errors with the pinned reference."""
    failures = [(actual[:2], actual[2], reference[2])
                for actual, reference in zip(draw_public_cases(image_type, draw_module),
                                             expected, strict=True)
                if actual != reference]
    if failures:
        raise RuntimeError(f"{selector} ImageDraw differs in {len(failures)} cases: {failures[:8]}")
