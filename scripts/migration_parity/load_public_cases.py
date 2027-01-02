"""Public load, pixel-view, and metadata behavior across image lifecycles."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/raw-luma-load; parity=pass@2027-01-02/merge-loaded-arm64; benchmark=n/a
def load_public_cases(image_type):
    """Capture repeated loads, retained views and metadata on public images."""
    import io

    results = []
    for mode in ("L", "P", "RGB", "RGBA"):
        source = image_type.new(mode, (3, 2))
        if mode == "P":
            source.putpalette(bytes((i * 13) % 256 for i in range(768)))
        source.putpixel((1, 0), 2 if mode in ("L", "P") else (2, 3, 4, 5)[:len(mode)])
        encoded = io.BytesIO()
        source.save(encoded, format="PNG")
        for kind in ("new", "encoded", "derived"):
            if kind == "new":
                image = source.copy()
            elif kind == "encoded":
                image = image_type.open(io.BytesIO(encoded.getvalue()))
            else:
                image = source.resize((6, 4))
            info = image.info
            info["user"] = [1, 2]
            first = image.load()
            second = image.load()
            before = repr(first[1, 0])
            value = 7 if mode in ("L", "P") else (7, 8, 9, 10)[:len(mode)]
            first[1, 0] = value
            results.append([mode, kind, before, repr(second[1, 0]),
                            repr(image.getpixel((1, 0))), image.tobytes().hex(),
                            repr(info.get("user")), info is image.info])
    for size in ((1, 1), (17, 3), (0, 3)):
        raw = bytes((i * 37 + 11) & 255 for i in range(size[0] * size[1]))
        image = image_type.frombytes("L", size, raw)
        info = image.info
        info["user"] = [1, 2]
        image.load()
        results.append(["L", "raw", list(size), image.tobytes().hex(),
                        repr(info), repr(image.info), info is image.info])
    return results


# VERIFY: source=reviewed@2027-01-02/load-lifecycle-oracle; parity=pass@2027-01-02/native-arm64-load-lifecycle; benchmark=n/a
def load_public_oracle_cases():
    """Collect lifecycle results from the isolated Pillow oracle."""
    program = (inspect.getsource(load_public_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(load_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/load-lifecycle-probe; parity=pass@2027-01-02/native-arm64-load-lifecycle; benchmark=n/a
def probe_load_public(image_type, selector, expected):
    """Compare public load behavior for one CPU selector."""
    actual = load_public_cases(image_type)
    failures = [(a, b) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} load lifecycle differs: {failures[:4]}")
