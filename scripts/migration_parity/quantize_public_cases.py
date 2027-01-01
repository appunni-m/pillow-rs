"""Compare public Quantize palettes and indices across native CPU strategies."""

import inspect
import json
import subprocess
import sys


def quantize_public_cases(image_type):
    """Capture indexed pixels, palette entries, metadata, and rejection contracts."""
    import hashlib

    # Other identities are explicit NO_PILLOW_SUPPORT extensions. Their
    # successful native outputs have a separate target-only contract.
    modes = {"L": 1, "P": 1, "RGB": 3, "RGBA": 4}
    results = []
    for mode, channels in modes.items():
        for size in ((7, 3), (19, 17)):
            image = image_type.frombytes(mode, size, bytes(
                (i * 53 + 91) % 256 for i in range(size[0] * size[1] * channels)))
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 17 + 3) % 256 for i in range(768)))
            image.info["comment"] = b"quantize"
            for method in (None, -1, 0, 1, 2, 3, 4):
                for colors in (0, 2, 16, 256, 257):
                    try:
                        output = image.quantize(colors=colors, method=method)
                        palette = output.getpalette()
                        result = ["ok", output.mode, hashlib.sha256(output.tobytes()).hexdigest(),
                                  hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                                  repr(sorted(output.info.items()))]
                    except (ValueError, TypeError, OSError, OverflowError) as error:
                        result = [type(error).__name__, str(error)]
                    results.append([mode, size, method, colors, result])
    return results


def quantize_public_oracle_cases():
    """Collect the matching cases from the isolated Pillow interpreter."""
    program = (inspect.getsource(quantize_public_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(quantize_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_quantize_public(image_type, selector, expected):
    """Compare exact palette and index results with the native host oracle."""
    actual = json.loads(json.dumps(quantize_public_cases(image_type)))
    failures = [(observed[:4], observed[4][:2], reference[4][:2])
                for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} Quantize differs in {len(failures)} cases: {failures[:8]}")


def rgba_palette_cases(image_type):
    """Observe the RGBA-to-P conversion's exact indices and palette planes."""
    results = []
    for size in ((3, 2), (7, 5), (19, 17)):
        for seed in (0, 11, 91):
            data = bytes((i * 53 + seed) % 256 for i in range(size[0] * size[1] * 4))
            image = image_type.frombytes("RGBA", size, data)
            output = image.convert("P")
            palette = output.getpalette("RGBA")
            results.append([size, seed, output.tobytes().hex(), palette,
                            repr(sorted(output.info.items()))])
    return results


def rgba_palette_oracle_cases():
    """Run the same RGBA palette conversion in the isolated oracle."""
    program = (inspect.getsource(rgba_palette_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(rgba_palette_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_rgba_palette(image_type, selector, expected):
    """Compare RGBA palette conversion using the current host's oracle."""
    actual = json.loads(json.dumps(rgba_palette_cases(image_type)))
    failures = [observed[:2] for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} RGBA palette conversion differs for {failures}")
