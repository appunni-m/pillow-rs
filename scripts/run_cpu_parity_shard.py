#!/usr/bin/env python3
"""Run a bounded CPU parity shard on a native GitHub Actions runner."""

from __future__ import annotations

import argparse
from array import array
import inspect
import json
import os
import platform
from pathlib import Path
import struct
import subprocess
import sys

from scripts.parity_store.connection import DEFAULT_ENV_FILE, database_dsn, load_env_file
from scripts.parity_store.compact_postgres import CompactPostgresStore

SELECTORS = (
    "default", "aarch64", "x86_64", "x86", "neon", "sse2", "sse3",
    "ssse3", "avx", "avx2", "avx_fma", "avx2_fma", "avx512f",
)
SHARD_SIZE = 10_000
PAGE_SIZE = 100
SELECTOR_GROUPS = {
    "all": SELECTORS,
    "baseline": ("default", "aarch64", "x86_64", "x86", "neon"),
    "x86-low": ("sse2", "sse3", "ssse3", "avx"),
    "x86-high": ("avx2", "avx_fma", "avx2_fma", "avx512f"),
    "build-sse3": ("sse3",),
    "build-ssse3": ("ssse3",),
    "build-avx": ("avx",),
    "build-avx2": ("avx2",),
    "build-avx-fma": ("avx_fma",),
    "build-avx2-fma": ("avx2_fma",),
    "native-avx512f": ("avx512f",),
}
X86_BUILD_FEATURES = {
    "build-sse3": ("sse3",),
    "build-ssse3": ("ssse3",),
    "build-avx": ("avx",),
    "build-avx2": ("avx2",),
    "build-avx-fma": ("avx", "fma"),
    "build-avx2-fma": ("avx2", "fma"),
}


def linux_cpu_flags() -> set[str]:
    """Read the native Linux CPU capabilities without probing an ISA binary."""
    if platform.system() != "Linux":
        return set()
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("flags"):
            return set(line.split(":", 1)[1].split())
    return set()


def require_x86_build_features(group: str) -> None:
    """Reject an unsafe globally enabled x86 build on an incompatible host."""
    required = X86_BUILD_FEATURES.get(group, ())
    if not required:
        return
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise RuntimeError("x86 build profiles require a native Linux x86-64 runner")
    flags = linux_cpu_flags()
    missing = {feature for feature in required if
               ("pni" if feature == "sse3" else feature) not in flags}
    if missing:
        raise RuntimeError(f"runner lacks required CPU features: {sorted(missing)}")


# VERIFY: source=reviewed@2027-01-01; parity=n/a; benchmark=n/a
def require_native_avx512f() -> None:
    """Require a native Linux x86-64 runner with AVX-512F enabled by the OS."""
    if (platform.system() != "Linux" or platform.machine() != "x86_64"
            or "avx512f" not in linux_cpu_flags()):
        raise RuntimeError("native AVX-512F verification requires Linux x86-64 with avx512f")


# VERIFY: source=reviewed@2027-01-01/color3dlut-oracle; parity=pending; benchmark=n/a
def color3dlut_oracle_cases() -> list[tuple[str, str, int, tuple[int, int], str, str]]:
    """Capture public Pillow results and errors for the source/target LUT matrix."""
    program = """
import json
from PIL import Image, ImageFilter
colors = ("RGB", "RGBA", "RGBa", "RGBX", "CMYK", "YCbCr", "LAB", "HSV")
modes = ("1", "L", "LA", "La", "P", "PA", *colors, "I", "F",
         "I;16", "I;16L", "I;16B", "I;16N")
four = {"RGBA", "RGBa", "RGBX", "CMYK"}
results = []
for size in ((2, 2), (4, 3)):
    for source in modes:
        if source in colors:
            bands = 4 if source in four else 3
            data = bytes((i * 37 + 11) % 256 for i in range(size[0] * size[1] * bands))
            image = Image.frombytes(source, size, data)
        else:
            image = Image.new(source, size)
        for target in modes:
            if size != (2, 2) and (source not in colors or target not in colors):
                continue
            for channels in (3, 4):
                table = [((i * 17 + 3) % 101) / 100 for i in range(8 * channels)]
                try:
                    output = image.filter(ImageFilter.Color3DLUT(
                        2, table, channels=channels, target_mode=target))
                    result = ["ok:" + output.mode, output.tobytes().hex()]
                except (ValueError, TypeError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([source, target, channels, size, *result])
print(json.dumps(results))
"""
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return [tuple([source, target, channels, tuple(size), kind, value])
            for source, target, channels, size, kind, value in json.loads(result.stdout)]


# VERIFY: source=reviewed@2027-01-01/color3dlut-probe; parity=pending; benchmark=n/a
def probe_color3dlut_modes(image_type: object, filters: object, core: object, selector: str,
                           cases: list[tuple[str, str, int, tuple[int, int], str, str]]) -> None:
    """Compare public LUT output and rejection across native mode strategies."""
    four = {"RGBA", "RGBa", "RGBX", "CMYK"}
    colors = {"RGB", "RGBA", "RGBa", "RGBX", "CMYK", "YCbCr", "LAB", "HSV"}
    for source, target, channels, size, kind, value in cases:
        if source in colors:
            bands = 4 if source in four else 3
            data = bytes((i * 37 + 11) % 256 for i in range(size[0] * size[1] * bands))
            image = image_type.frombytes(source, size, data)
        else:
            image = image_type.new(source, size)
        table = [((i * 17 + 3) % 101) / 100 for i in range(8 * channels)]
        core.take_pipeline_telemetry()
        try:
            output = image.filter(filters.Color3DLUT(2, table, channels=channels, target_mode=target))
            actual = ("ok:" + output.mode, output.tobytes().hex())
        except (ValueError, TypeError) as error:
            actual = (type(error).__name__, str(error))
        if actual != (kind, value):
            raise RuntimeError(f"{selector} Color3DLUT {source}->{target}/{channels} "
                               f"{size}: {actual[0]} differs from {kind} or its pixels")
        receipt = core.take_pipeline_telemetry() or {}
        if kind == "ok:" + target:
            operations = [item for item in receipt.get("operation_telemetry", [])
                          if item.get("operation") == "Color3DLut"]
            if len(operations) != 1:
                raise RuntimeError(f"{selector} Color3DLUT omitted its execution receipt")
            operation = operations[0]
            selections = operation.get("strategy_selections", [])
            if not selections or selections[0].get("mode") != source:
                raise RuntimeError(f"{selector} Color3DLUT omitted its source strategy")
            if operation.get("path") == "vector" and operation.get("vector_block_count", 0) < 1:
                raise RuntimeError(f"{selector} Color3DLUT omitted its vector blocks")


# VERIFY: source=reviewed@2027-01-01/color3dlut-faults; parity=pending; benchmark=n/a
def probe_color3dlut_channels(image_type: object, filters: object, selector: str) -> None:
    """Check public filter behavior after changing the channel count."""
    program = """
import json
from PIL import Image, ImageFilter
results = []
for channels in (-2, 0, 1, 2, 3, 4, 5, 6):
    try:
        f = ImageFilter.Color3DLUT(2, [0.25] * 24)
        f.channels = channels
        f.table = [0.25] * (8 * max(channels, 0))
        out = Image.new("RGB", (3, 3)).filter(f)
        results.append(["ok:" + out.mode, out.tobytes().hex()])
    except (ValueError, TypeError) as error:
        results.append([type(error).__name__, str(error)])
print(json.dumps(results))
"""
    oracle = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    for channels, expected in zip((-2, 0, 1, 2, 3, 4, 5, 6), json.loads(oracle.stdout), strict=True):
        try:
            f = filters.Color3DLUT(2, [0.25] * 24)
            f.channels = channels
            f.table = [0.25] * (8 * max(channels, 0))
            out = image_type.new("RGB", (3, 3)).filter(f)
            actual = ["ok:" + out.mode, out.tobytes().hex()]
        except (ValueError, TypeError) as error:
            actual = [type(error).__name__, str(error)]
        if actual != expected:
            raise RuntimeError(f"{selector} Color3DLUT channels={channels}: {actual[0]} differs from oracle")


# VERIFY: source=reviewed@2027-01-01/crop-contract; parity=pending; benchmark=n/a
def crop_cases(image_type, core=None, selector="oracle"):
    """Capture public crop results, metadata and exact-mode execution receipts."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    boxes = ((1, 1, 66, 4), (2, 0, 10, 2), (1, 0, 8, 2), (1, 0, 9, 2),
             (1, 0, 10, 2), (0, 0, 1, 1), (-2, -1, 12, 3), (70, 3, 76, 7),
             (80, 8, 83, 11), (2, 1, 2, 3), (3, 2, 1, 3))
    results = []
    for mode in modes:
        if mode.startswith("I;16"):
            data = bytes((i * 37 + 11) % 256 for i in range(72 * 5 * 2))
            image = image_type.frombytes(mode, (72, 5), data)
        else:
            image = image_type.new(mode, (72, 5))
            if mode in ("P", "PA"):
                image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
            for y in range(5):
                for x in range(72):
                    value = (x * 17 + y * 31 + 19) % 256
                    if mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (value, (value + 23) % 256, (value + 47) % 256)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (value, (value + 23) % 256, (value + 47) % 256, 255)
                    elif mode in ("LA", "La", "PA"):
                        value = (value, 255)
                    image.putpixel((x, y), value)
        image.info["crop_guard"] = "preserved"
        for box in boxes:
            if core is not None:
                core.take_pipeline_telemetry()
            try:
                output = image.crop(box)
                pixels = hashlib.sha256(output.tobytes()).hexdigest()
                palette = output.getpalette()
                palette = hashlib.sha256(bytes(palette)).hexdigest() if palette else None
                result = ["ok", output.mode, list(output.size), pixels, palette,
                          output.info.get("crop_guard")]
            except (ValueError, TypeError) as error:
                result = [type(error).__name__, str(error)]
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                if result[0] == "ok" and box in boxes[:6]:
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "Crop"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} Crop {mode} {box} omitted its strategy")
                    if (mode.startswith("I;16") and selections[0].get("architecture")
                            in ("sse2", "neon", "wasm_simd128")
                            and operations[0].get("vector_block_count", 0) < 1):
                        raise RuntimeError(f"{selector} Crop {mode} {box} omitted vector blocks")
            results.append([mode, list(box), result])
    return results


# VERIFY: source=reviewed@2027-01-01/crop-probe; parity=pending; benchmark=n/a
def probe_crop_modes(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare crop boundaries, native samples, palettes and metadata."""
    actual = crop_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} Crop {observed[0]} {observed[1]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/crop-oracle; parity=pending; benchmark=n/a
def crop_oracle_cases() -> list:
    """Run the same input construction in the isolated Pillow environment."""
    program = (inspect.getsource(crop_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(crop_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/paste-i16-contract; parity=pending; benchmark=n/a
def paste_i16_cases(image_type, core=None, selector="oracle"):
    """Capture native I;16 paste across byte orders, masks and clipping."""
    import hashlib

    modes = ("I;16", "I;16L", "I;16B", "I;16N")
    regions = (((19, 5), (1, 1)), ((19, 5), (-3, -1)), ((19, 5), (16, 3)),
               ((2, 2), (0, 0)), ((7, 2), (2, 0)), ((8, 2), (2, 0)),
               ((9, 2), (2, 0)), ((1, 1), (30, 9)))
    results = []

    def source_image(mode, size, seed):
        data = bytes((i * 37 + seed) % 256 for i in range(size[0] * size[1] * 2))
        return image_type.frombytes(mode, size, data)

    def mask_image(mode, size):
        if mode is None:
            return None
        if mode == "1":
            return image_type.new(mode, size, 1)
        bands = {"L": 1, "LA": 2, "RGBA": 4}[mode]
        data = bytes((i * 47 + 13) % 256 for i in range(size[0] * size[1] * bands))
        return image_type.frombytes(mode, size, data)

    for destination in modes:
        for source in modes:
            for size, box in regions:
                for mask_mode in (None, "1", "L", "LA", "RGBA"):
                    target = source_image(destination, (23, 7), 5)
                    image = source_image(source, size, 11)
                    mask = mask_image(mask_mode, size)
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        target.paste(image, box, mask)
                        result = ["ok", target.mode, hashlib.sha256(target.tobytes()).hexdigest()]
                    except (ValueError, TypeError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        if result[0] == "ok" and box[0] < 23 and box[1] < 7:
                            operations = [item for item in receipt.get("operation_telemetry", [])
                                          if item.get("operation") == "Paste"]
                            selections = operations[0].get("strategy_selections", []) if operations else []
                            if len(selections) != 1 or selections[0].get("mode") != destination:
                                raise RuntimeError(f"{selector} I;16 Paste {destination}<-{source} "
                                                   f"{size} {box} {mask_mode} omitted its strategy")
                    results.append([destination, source, list(size), list(box), mask_mode, result])
    return results


# VERIFY: source=reviewed@2027-01-01/paste-i16-probe; parity=pending; benchmark=n/a
def probe_paste_i16(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare public I;16 paste output and errors with the pinned oracle."""
    actual = paste_i16_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if observed != reference:
            raise RuntimeError(f"{selector} I;16 Paste {observed[:-1]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/paste-i16-oracle; parity=pending; benchmark=n/a
def paste_i16_oracle_cases() -> list:
    """Generate the same I;16 paste inputs in an isolated Pillow process."""
    program = (inspect.getsource(paste_i16_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(paste_i16_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/imageops-crop; parity=pending; benchmark=n/a
def imageops_crop_cases(image_type, imageops, core=None, selector="oracle"):
    """Capture public ImageOps crop geometry, faults and metadata."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    borders = (0, 1, 2, 3, 4, 5, -1, (1, 2), (1, 2, 3, 4), (1,), (), (1, 2, 3))
    results = []
    for mode in modes:
        image = image_type.new(mode, (8, 6))
        image.info["crop_guard"] = "preserved"
        if mode in ("P", "PA"):
            image.putpalette(bytes((i * 13 + 7) % 256 for i in range(768)))
        for border in borders:
            if core is not None:
                core.take_pipeline_telemetry()
            try:
                output = imageops.crop(image, border)
                palette = output.getpalette()
                result = ["ok", output.mode, list(output.size),
                          hashlib.sha256(output.tobytes()).hexdigest(),
                          hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                          output.info.get("crop_guard")]
            except (ValueError, TypeError) as error:
                result = [type(error).__name__, str(error)]
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                if result[0] == "ok" and border == 1:
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "Crop"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} ImageOps Crop {mode} omitted its strategy")
            results.append([mode, border, result])
    return results


# VERIFY: source=reviewed@2027-01-01/imageops-crop-probe; parity=pending; benchmark=n/a
def probe_imageops_crop(image_type: object, imageops: object, core: object,
                        selector: str, expected: list) -> None:
    """Compare ImageOps crop public results and error order with Pillow."""
    actual = imageops_crop_cases(image_type, imageops, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        # JSON converts tuple borders into lists.
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} ImageOps Crop {observed[:2]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/imageops-crop-oracle; parity=pending; benchmark=n/a
def imageops_crop_oracle_cases() -> list:
    """Capture ImageOps crop results from the isolated Pillow oracle."""
    program = (inspect.getsource(imageops_crop_cases)
               + "\nimport json\nfrom PIL import Image, ImageOps"
               + "\nprint(json.dumps(imageops_crop_cases(Image, ImageOps)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/bbox-contract; parity=pending; benchmark=n/a
def bbox_cases(image_type, core=None, selector="oracle"):
    """Capture public bounding boxes for sparse pixels and alpha boundaries."""
    import struct

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for mode in modes:
        for position in ((0, 0), (64, 3), (7, 2), None):
            if mode.startswith("I;16"):
                data = bytearray(65 * 4 * 2)
                if position:
                    data[(position[1] * 65 + position[0]) * 2] = 23
                image = image_type.frombytes(mode, (65, 4), bytes(data))
            else:
                image = image_type.new(mode, (65, 4))
                if position:
                    value = 17
                    if mode in ("LA", "La", "PA"):
                        value = (17, 0)
                    elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (17, 0, 0)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (17, 0, 0, 0)
                    image.putpixel(position, value)
            for alpha in (True, False):
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    result = ["ok", image.getbbox(alpha_only=alpha)]
                except (ValueError, TypeError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "GetBBox"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} GetBBox {mode} omitted its strategy")
                results.append([mode, position, alpha, result])
    for bits in (0x80000000, 0x7FC00001, 0x7F800000, 0xFF800000, 1):
        image = image_type.frombytes("F", (3, 2), struct.pack("<6I", 0, 0, 0, 0, bits, 0))
        for alpha in (True, False):
            try:
                result = ["ok", image.getbbox(alpha_only=alpha)]
            except (ValueError, TypeError) as error:
                result = [type(error).__name__, str(error)]
            results.append(["Fbits", bits, alpha, result])
    return results


# VERIFY: source=reviewed@2027-01-01/bbox-probe; parity=pending; benchmark=n/a
def probe_bbox(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native GetBBox strategies with the pinned Pillow oracle."""
    actual = bbox_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} GetBBox {observed[:3]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/bbox-oracle; parity=pending; benchmark=n/a
def bbox_oracle_cases() -> list:
    """Capture public GetBBox results from the isolated Pillow process."""
    program = (inspect.getsource(bbox_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(bbox_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/projection-contract; parity=pending; benchmark=n/a
def projection_cases(image_type, core=None, selector="oracle"):
    """Capture public projection axes across layouts and vector boundaries."""
    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for mode in modes:
        for size in ((65, 4), (1, 1), (0, 3), (7, 2)):
            if mode.startswith("I;16"):
                data = bytes((i * 37 + 11) % 256 for i in range(size[0] * size[1] * 2))
                image = image_type.frombytes(mode, size, data) if size[0] else image_type.new(mode, size)
            else:
                image = image_type.new(mode, size)
                for y in range(size[1]):
                    for x in range(size[0]):
                        value = (x * 17 + y * 31) % 256 if (x + y) % 3 == 0 else 0
                        if mode in ("LA", "La", "PA"):
                            value = (value, 0)
                        elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                            value = (value, 0, 0)
                        elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                            value = (value, 0, 0, 0)
                        image.putpixel((x, y), value)
            if core is not None:
                core.take_pipeline_telemetry()
            try:
                result = ["ok", image.getprojection()]
            except (ValueError, TypeError) as error:
                result = [type(error).__name__, str(error)]
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                operations = [item for item in receipt.get("operation_telemetry", [])
                              if item.get("operation") == "GetProjection"]
                selections = operations[0].get("strategy_selections", []) if operations else []
                if len(selections) != 1 or selections[0].get("mode") != mode:
                    raise RuntimeError(f"{selector} GetProjection {mode} omitted its strategy")
                if (selections[0].get("architecture") != "default"
                        and operations[0].get("vector_block_count", 0) < 1):
                    raise RuntimeError(f"{selector} GetProjection {mode} omitted vector blocks")
            results.append([mode, size, result])
    return results


# VERIFY: source=reviewed@2027-01-01/projection-probe; parity=pending; benchmark=n/a
def probe_projection(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native GetProjection strategies with the pinned Pillow oracle."""
    actual = projection_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} GetProjection {observed[:2]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/projection-oracle; parity=pending; benchmark=n/a
def projection_oracle_cases() -> list:
    """Capture public GetProjection results from the isolated Pillow process."""
    program = (inspect.getsource(projection_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(projection_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/histogram-contract; parity=pending; benchmark=n/a
def histogram_cases(image_type, core=None, selector="oracle"):
    """Capture public histogram bins, mask validation and extrema handling."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")
    results = []
    for mode in modes:
        if mode.startswith("I;16"):
            data = bytes((i * 37 + 11) % 256 for i in range(17 * 5 * 2))
            image = image_type.frombytes(mode, (17, 5), data)
        else:
            image = image_type.new(mode, (17, 5))
            for y in range(5):
                for x in range(17):
                    value = (x * 17 + y * 31) % 256
                    if mode in ("LA", "La", "PA"):
                        value = (value, 255 - value)
                    elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                        value = (value, (value + 31) % 256, (value + 63) % 256)
                    elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                        value = (value, (value + 31) % 256, (value + 63) % 256, 255 - value)
                    image.putpixel((x, y), value)
        for mask_kind in (None, "1", "L", "LA", "RGBA", "badsize"):
            mask = None
            if mask_kind == "badsize":
                mask = image_type.new("L", (16, 5))
            elif mask_kind is not None:
                mask = image_type.new(mask_kind, (17, 5))
                for y in range(5):
                    for x in range(17):
                        value = (x * 29 + y * 13) % 256
                        if mask_kind == "LA":
                            value = (value, 255 - value)
                        elif mask_kind == "RGBA":
                            value = (value, value, value, 255 - value)
                        mask.putpixel((x, y), value)
            for extrema in (None, (0, 255), (-10, 300)):
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    bins = image.histogram(mask=mask, extrema=extrema)
                    result = ["ok", len(bins), hashlib.sha256(repr(bins).encode()).hexdigest()]
                except (ValueError, TypeError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "Histogram"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if result[0] == "ok" and (len(selections) != 1 or selections[0].get("mode") != mode):
                        raise RuntimeError(f"{selector} Histogram {mode} omitted its strategy")
                results.append([mode, mask_kind, extrema, result])
    return results


# VERIFY: source=reviewed@2027-01-01/histogram-probe; parity=pending; benchmark=n/a
def probe_histogram(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native Histogram strategies with the pinned Pillow oracle."""
    actual = histogram_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} Histogram {observed[:3]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/histogram-oracle; parity=pending; benchmark=n/a
def histogram_oracle_cases() -> list:
    """Capture public Histogram results from the isolated Pillow process."""
    program = (inspect.getsource(histogram_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(histogram_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01/alpha-composite-contract; parity=pending; benchmark=n/a
def alpha_composite_cases(image_type, core=None, selector="oracle"):
    """Capture public alpha compositing outputs and unsupported-mode errors."""
    import hashlib

    modes = ("1", "L", "LA", "La", "P", "PA", "RGB", "RGBA", "RGBa", "RGBX",
             "CMYK", "YCbCr", "LAB", "HSV", "I", "F", "I;16", "I;16L", "I;16B", "I;16N")

    def source(mode, size, seed):
        if mode.startswith("I;16"):
            data = bytes((i * 37 + seed) % 256 for i in range(size[0] * size[1] * 2))
            return image_type.frombytes(mode, size, data) if data else image_type.new(mode, size)
        image = image_type.new(mode, size)
        for y in range(size[1]):
            for x in range(size[0]):
                value = (x * 17 + y * 31 + seed) % 256
                if mode in ("LA", "La", "PA"):
                    value = (value, 255 - value)
                elif mode in ("RGB", "YCbCr", "LAB", "HSV"):
                    value = (value, (value + 23) % 256, (value + 47) % 256)
                elif mode in ("RGBA", "RGBa", "RGBX", "CMYK"):
                    value = (value, (value + 23) % 256, (value + 47) % 256, 255 - value)
                image.putpixel((x, y), value)
        return image

    results = []
    for first in modes:
        for second in (first, "LA", "RGBA"):
            for size in ((19, 3), (1, 1), (0, 3)):
                a, b = source(first, size, 11), source(second, size, 37)
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    output = image_type.alpha_composite(a, b)
                    result = ["ok", output.mode, list(output.size),
                              hashlib.sha256(output.tobytes()).hexdigest()]
                except (ValueError, TypeError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    operations = [item for item in receipt.get("operation_telemetry", [])
                                  if item.get("operation") == "AlphaComposite"]
                    selections = operations[0].get("strategy_selections", []) if operations else []
                    if result[0] == "ok" and (len(selections) != 1 or selections[0].get("mode") != first):
                        raise RuntimeError(f"{selector} AlphaComposite {first} omitted its strategy")
                results.append([first, second, size, result])
    return results


# VERIFY: source=reviewed@2027-01-01/alpha-composite-probe; parity=pending; benchmark=n/a
def probe_alpha_composite(image_type: object, core: object, selector: str, expected: list) -> None:
    """Compare native AlphaComposite results and failures with Pillow."""
    actual = alpha_composite_cases(image_type, core, selector)
    for observed, reference in zip(actual, expected, strict=True):
        if json.dumps(observed) != json.dumps(reference):
            raise RuntimeError(f"{selector} AlphaComposite {observed[:3]} differs from Pillow")


# VERIFY: source=reviewed@2027-01-01/alpha-composite-oracle; parity=pending; benchmark=n/a
def alpha_composite_oracle_cases() -> list:
    """Capture AlphaComposite results from the isolated Pillow process."""
    program = (inspect.getsource(alpha_composite_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(alpha_composite_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program],
                            capture_output=True, text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-01; parity=n/a; benchmark=n/a
def probe_lab_contrast_selections(image_type: object, core: object, selector: str) -> None:
    """Check the Rust-only LAB Contrast composition and its executed children."""
    image = image_type.frombytes("LAB", (4, 2), bytes(range(24)))
    core.take_pipeline_telemetry()
    output = image._new(image._rust_image._migration_direct_enhance("contrast", 0.5))
    pixels = output.tobytes()
    receipt = core.take_pipeline_telemetry() or {}
    operations = [
        item for item in receipt.get("operation_telemetry", [])
        if item.get("operation") == "Contrast"
    ]
    # NO_PILLOW_SUPPORT: direct LAB Contrast is a Rust-only contract.
    expected_pixels = bytes.fromhex("0500010602020803040905050b06070c08080e090a0f0b0b")
    if pixels != expected_pixels or len(operations) != 1:
        raise RuntimeError(f"{selector} LAB contrast omitted output or receipt")
    selections = operations[0].get("strategy_selections", [])
    expected = [("Convert", "LAB"), ("Convert", "L"), ("ConvertLab", "RGB"),
                ("Contrast", "LAB"), ("BlendModule", "LAB")]
    if [(item["operation"], item["mode"]) for item in selections] != expected:
        raise RuntimeError(f"{selector} LAB contrast omitted typed child selections")


# VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
def enhancement_oracle_cases() -> list[tuple[str, int, str, str, bytes]]:
    """Read live Pillow outputs for focused native enhancement guards."""
    modes = [("L", 1), ("LA", 2), ("RGB", 3), ("RGBA", 4), ("RGBX", 4),
             ("CMYK", 4), ("YCbCr", 3), ("HSV", 3)]
    program = """
import json, sys
from PIL import Image, ImageEnhance
results = []
for mode, channels in json.load(sys.stdin):
    data = bytes((i * 37 + 11) % 256 for i in range(187 * channels))
    image = Image.frombytes(mode, (17, 11), data)
    for operation, factors in (("contrast", ("0.3", "1.2", "-0.1", "nan", "inf", "-inf")),
                               ("sharpness", ("1.2", "nan", "inf", "-inf")),
                               ("color", ("1.2",))):
        for factor in factors:
            result = getattr(ImageEnhance, operation.title())(image).enhance(float(factor))
            results.append([mode, channels, operation, factor, result.tobytes().hex()])
json.dump(results, sys.stdout)
"""
    result = subprocess.run(
        [sys.executable, "-I", "-c", program], input=json.dumps(modes).encode(),
        capture_output=True, check=True,
    )
    return [(mode, channels, operation, factor, bytes.fromhex(pixels))
            for mode, channels, operation, factor, pixels in json.loads(result.stdout)]


# VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
def probe_enhancement_modes(image_type: object, core: object, selector: str,
                            cases: list[tuple[str, int, str, str, bytes]]) -> None:
    """Compare direct native enhancements and their selected strategies to Pillow."""
    for mode, channels, operation, factor, expected in cases:
        source = bytes((i * 37 + 11) % 256 for i in range(187 * channels))
        image = image_type.frombytes(mode, (17, 11), source)
        core.take_pipeline_telemetry()
        output = image._new(image._rust_image._migration_direct_enhance(operation, float(factor)))
        if output.tobytes() != expected:
            raise RuntimeError(f"{selector} {mode} {operation} {factor} differs from Pillow")
        receipt = core.take_pipeline_telemetry() or {}
        operation_id = (
            "BlendModule" if operation == "color" and mode in {"YCbCr", "HSV"}
            else "ColorSaturation" if operation == "color" else operation.title()
        )
        operations = [item for item in receipt.get("operation_telemetry", [])
                      if item.get("operation") == operation_id]
        if len(operations) != 1 or not any(
            item.get("operation") == operation_id and item.get("mode") == mode
            for item in operations[0].get("strategy_selections", [])
        ):
            raise RuntimeError(f"{selector} {mode} {operation} omitted its typed selection")


# VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
def probe_blend_boundaries(image_type: object, core: object, selector: str) -> None:
    """Check byte Blend rounding over complete sample pairs and native routes."""
    program = """
import sys
from PIL import Image
left = bytes(i // 256 for i in range(65536))
right = bytes(i % 256 for i in range(65536))
images = [Image.frombytes("L", (256, 256), data) for data in (left, right)]
sys.stdout.buffer.write(Image.blend(*images, 1.2).tobytes())
"""
    expected = subprocess.run(
        [sys.executable, "-I", "-c", program], capture_output=True, check=True,
    ).stdout
    left = image_type.frombytes("L", (256, 256), bytes(i // 256 for i in range(65536)))
    right = image_type.frombytes("L", (256, 256), bytes(i % 256 for i in range(65536)))
    core.take_pipeline_telemetry()
    if image_type.blend(left, right, 1.2).tobytes() != expected:
        raise RuntimeError(f"{selector} byte Blend rounding differs from Pillow")
    receipt = core.take_pipeline_telemetry() or {}
    if not any(item.get("operation") == "BlendModule" and item.get("strategy_selections")
               for item in receipt.get("operation_telemetry", [])):
        raise RuntimeError(f"{selector} byte Blend omitted its typed selection")


# VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
def probe_resize_exponent_span(image_type: object, core: object, selector: str) -> None:
    """Check the corpus's finite F32 exponent-span resize cases on this host."""
    words = (0x00000000, 0x80000000, 0x00000001, 0x3F800001,
             0xBF000001, 0x7F7FFFFF, 0xFF7FFFFF, 0x00800000)
    cases = []
    for size, output in (((67, 3), (9, 2)), ((3, 67), (2, 9)),
                         ((3, 3), (19, 17)), ((257, 2), (3, 3))):
        source = b"".join(struct.pack("<I", words[i % len(words)])
                          for i in range(size[0] * size[1]))
        for resample in (1, 2, 3, 4, 5):
            cases.append((size, output, resample, source.hex()))
    program = """
import json, sys
from PIL import Image
results = []
for size, output, resample, data in json.load(sys.stdin):
    image = Image.frombytes("F", tuple(size), bytes.fromhex(data))
    results.append(image.resize(tuple(output), resample).tobytes().hex())
json.dump(results, sys.stdout)
"""
    oracle = subprocess.run([sys.executable, "-I", "-c", program],
                            input=json.dumps(cases).encode(), capture_output=True, check=True)
    for (size, output, resample, data), expected in zip(cases, json.loads(oracle.stdout), strict=True):
        core.take_pipeline_telemetry()
        image = image_type.frombytes("F", size, bytes.fromhex(data))
        if image.resize(output, resample).tobytes() != bytes.fromhex(expected):
            raise RuntimeError(f"{selector} F32 resize {size} -> {output}, filter {resample} differs")
        receipt = core.take_pipeline_telemetry() or {}
        if not any(item.get("operation") == "Resize" and item.get("strategy_selections")
                   for item in receipt.get("operation_telemetry", [])):
            raise RuntimeError(f"{selector} F32 resize omitted its typed selection")


# VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
def probe_native_strategy(host: str, selectors: tuple[str, ...]) -> None:
    """Check a materialized F32 resize and report its actual selected strategy."""
    facade = Path(__file__).resolve().parents[1] / "pillow-rs-py" / "python"
    sys.path.insert(0, str(facade))
    from PIL import Image, ImageFilter, ImageOps
    from pillow_rs import _core

    # Run the pinned Pillow oracle in an isolated interpreter before using the
    # target facade. Compare native F32 bytes on nonconstant input.
    samples = array("f", (((index * 37) % 251 - 125) / 7 for index in range(128 * 96)))
    source = samples.tobytes()
    oracle = subprocess.run(
        [sys.executable, "-I", "-c", (
            "import sys; from PIL import Image; "
            "im = Image.frombytes('F', (128, 96), sys.stdin.buffer.read()); "
            "sys.stdout.buffer.write(im.resize((64, 48), Image.Resampling.BILINEAR).tobytes())"
        )], input=source, capture_output=True, check=True,
    ).stdout
    thumbnail_oracle = subprocess.run(
        [sys.executable, "-I", "-c", (
            "import sys; from PIL import Image; "
            "im = Image.frombytes('F', (128, 96), sys.stdin.buffer.read()); "
            "im.thumbnail((16, 12), Image.Resampling.BILINEAR); "
            "sys.stdout.buffer.write(im.tobytes())"
        )], input=source, capture_output=True, check=True,
    ).stdout
    baseline = "aarch64" if host == "arm64" else "x86_64"
    flags = linux_cpu_flags() if host == "x86_64" else set()
    native = {"neon"} if host == "arm64" else set()
    if {"avx", "fma"}.issubset(flags):
        native.add("avx_fma")
    if "avx512f" in flags:
        native.add("avx512f")
    enhancement_cases = enhancement_oracle_cases()
    color3dlut_cases = color3dlut_oracle_cases()
    crop_expected = crop_oracle_cases()
    paste_i16_expected = paste_i16_oracle_cases()
    imageops_crop_expected = imageops_crop_oracle_cases()
    bbox_expected = bbox_oracle_cases()
    projection_expected = projection_oracle_cases()
    histogram_expected = histogram_oracle_cases()
    alpha_composite_expected = alpha_composite_oracle_cases()
    previous = _core.set_pipeline_telemetry(True)
    try:
        for selector in selectors:
            _core._set_migration_target_architecture(selector)
            _core.take_pipeline_telemetry()
            image = Image.frombytes("F", (128, 96), source)
            output = image.resize((64, 48), Image.Resampling.BILINEAR).tobytes()
            if output != oracle:
                raise RuntimeError(f"{selector} F32 resize differs from the Pillow oracle")
            receipt = _core.take_pipeline_telemetry() or {}
            operations = [
                item for item in receipt.get("operation_telemetry", [])
                if item.get("operation") == "Resize"
            ]
            if len(operations) != 1 or not operations[0].get("selected_architecture"):
                raise RuntimeError("F32 resize did not report its CPU strategy")
            operation = operations[0]
            selected = operation["selected_architecture"]
            reasons = operation.get("strategy_fallbacks") or []
            if selector in {"default", baseline} and selected != baseline:
                raise RuntimeError(f"{selector} did not select native {baseline}")
            if selector in native and selected != selector:
                raise RuntimeError(f"{selector} did not select its available native strategy")
            if selected == selector and reasons:
                raise RuntimeError(f"{selector} selected its strategy but reported a fallback")
            if selected == "avx512f" and operation.get("vector_block_count", 0) <= 0:
                raise RuntimeError("AVX-512F F32 resize did not execute vector blocks")
            if selector not in {"default", selected} and not reasons:
                raise RuntimeError(f"{selector} omitted its fallback reason")
            _core.take_pipeline_telemetry()
            image = Image.frombytes("F", (128, 96), source)
            image.thumbnail((16, 12), Image.Resampling.BILINEAR)
            if image.tobytes() != thumbnail_oracle:
                raise RuntimeError(f"{selector} F32 thumbnail differs from the Pillow oracle")
            receipt = _core.take_pipeline_telemetry() or {}
            thumbnails = [
                item for item in receipt.get("operation_telemetry", [])
                if item.get("operation") == "Thumbnail"
            ]
            if len(thumbnails) != 1:
                raise RuntimeError(f"{selector} thumbnail omitted its operation receipt")
            children = thumbnails[0].get("strategy_selections", [])
            if ([child["operation"] for child in children]
                    != ["Thumbnail", "Reduce", "ResizeBoxed"]
                    or any(child["mode"] != "F" for child in children)):
                raise RuntimeError(f"{selector} thumbnail omitted its typed child selections")
            probe_lab_contrast_selections(Image, _core, selector)
            probe_enhancement_modes(Image, _core, selector, enhancement_cases)
            probe_color3dlut_modes(Image, ImageFilter, _core, selector, color3dlut_cases)
            probe_color3dlut_channels(Image, ImageFilter, selector)
            probe_crop_modes(Image, _core, selector, crop_expected)
            probe_paste_i16(Image, _core, selector, paste_i16_expected)
            probe_imageops_crop(Image, ImageOps, _core, selector, imageops_crop_expected)
            probe_bbox(Image, _core, selector, bbox_expected)
            probe_projection(Image, _core, selector, projection_expected)
            probe_histogram(Image, _core, selector, histogram_expected)
            probe_alpha_composite(Image, _core, selector, alpha_composite_expected)
            probe_blend_boundaries(Image, _core, selector)
            probe_resize_exponent_span(Image, _core, selector)
            print(f"host={host} selector={selector} resize_f32={selected} "
                  f"fallback={','.join(reasons) or 'none'}", flush=True)
    finally:
        _core.set_pipeline_telemetry(previous)


def cpu_count(store: CompactPostgresStore, digest: bytes) -> int:
    """Count the immutable CPU profile after checking the completed import."""
    from scripts.migration_parity.pillow_fixture_adapter import IMPORTER_SCHEMA

    if store.completed_case_import_count("pillow-rs", digest, IMPORTER_SCHEMA) is None:
        raise ValueError("the requested parity snapshot is incomplete")
    return int(store.connection.execute(
        "SELECT count(*) FROM parity_case_profile WHERE project_id = 'pillow-rs' "
        "AND specification_digest = %s AND profile_id = 'python-cpu'",
        (digest,),
    ).fetchone()[0])


def shard_ids(store: CompactPostgresStore, digest: bytes, shard: int) -> list[str]:
    """Read a single ordered shard with at most 100 IDs per query."""
    if shard < 0:
        raise ValueError("shard must be nonnegative")
    offset = shard * SHARD_SIZE
    cursor = ""
    if offset:
        row = store.connection.execute(
            "SELECT case_id FROM parity_case_profile WHERE project_id = 'pillow-rs' "
            "AND specification_digest = %s AND profile_id = 'python-cpu' "
            "ORDER BY case_id OFFSET %s LIMIT 1",
            (digest, offset - 1),
        ).fetchone()
        if row is None:
            raise ValueError("shard begins beyond the CPU corpus")
        cursor = row[0]
    ids: list[str] = []
    while len(ids) < SHARD_SIZE:
        rows = store.connection.execute(
            "SELECT case_id FROM parity_case_profile WHERE project_id = 'pillow-rs' "
            "AND specification_digest = %s AND profile_id = 'python-cpu' "
            "AND case_id > %s ORDER BY case_id LIMIT %s",
            (digest, cursor, min(PAGE_SIZE, SHARD_SIZE - len(ids))),
        ).fetchall()
        if not rows:
            break
        ids.extend(row[0] for row in rows)
        cursor = rows[-1][0]
    return ids


# VERIFY: source=reviewed@2027-01-01; parity=pending; benchmark=n/a
def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--digest", required=True)
    parser.add_argument("--plan", action="store_true")
    parser.add_argument("--shard", type=int)
    parser.add_argument("--expected-count", type=int)
    parser.add_argument("--host", choices=("arm64", "x86_64"))
    parser.add_argument("--group", choices=tuple(SELECTOR_GROUPS))
    args = parser.parse_args()
    require_x86_build_features(args.group or "")
    if args.group == "native-avx512f":
        require_native_avx512f()
    digest = bytes.fromhex(args.digest)
    if len(digest) != 32:
        parser.error("digest must be a SHA-256 hex string")
    load_env_file(DEFAULT_ENV_FILE)
    store = CompactPostgresStore.connect(database_dsn())
    try:
        count = cpu_count(store, digest)
        if args.plan:
            print(json.dumps({"count": count, "shards": list(range(
                (count + SHARD_SIZE - 1) // SHARD_SIZE
            ))}, separators=(",", ":")))
            return 0
        if args.shard is None or args.expected_count != count or not args.host or not args.group:
            parser.error("a shard, matching expected count, host, and group are required")
        host = {"aarch64": "arm64", "AMD64": "x86_64"}.get(
            platform.machine(), platform.machine()
        )
        if host != args.host:
            raise ValueError(f"expected native {args.host} runner, received {host}")
        ids = shard_ids(store, digest, args.shard)
    finally:
        store.close()
    expected = min(SHARD_SIZE, count - args.shard * SHARD_SIZE)
    if expected <= 0 or len(ids) != expected:
        raise ValueError("CPU shard size does not match the frozen plan")
    probe_native_strategy(host, SELECTOR_GROUPS[args.group])
    failed = False
    for selector in SELECTOR_GROUPS[args.group]:
        env = dict(os.environ, MIGRATION_TARGET_BACKEND="cpu",
                   MIGRATION_TARGET_ARCHITECTURE=selector,
                   MIGRATION_CPU_STRATEGY_AUDIT="1",
                   MIGRATION_PARITY_DIAGNOSTICS="1",
                   MIGRATION_PARITY_INPUT_STORE="postgres",
                   MIGRATION_PARITY_INPUT_SPECIFICATION_DIGEST=args.digest)
        result = subprocess.run(
            [sys.executable, "-u", "scripts/run_migration_parity.py", "--case-ids-stdin"],
            input=json.dumps(ids), text=True, capture_output=True, env=env, check=False,
        )
        try:
            summary = json.loads(result.stdout.splitlines()[-1])
            valid = (result.returncode == 0 and summary["selected"] == expected
                     and summary["passed"] == expected and summary["failed"] == 0
                     and summary["not_run"] == 0 and summary["infrastructure_errors"] == 0)
        except (IndexError, KeyError, ValueError, TypeError):
            summary = {}
            valid = False
        print(f"host={host} shard={args.shard} selector={selector} "
              f"cases={expected} status={'pass' if valid else 'fail'}", flush=True)
        if not valid:
            failed = True
            # Do not write case inputs or outputs to Actions logs.
            counts = {
                key: summary.get(key)
                for key in ("selected", "passed", "failed", "not_run", "infrastructure_errors")
            } if isinstance(summary, dict) else {}
            run_ids = summary.get("run_ids", []) if isinstance(summary, dict) else []
            print(f"Parity runner exit={result.returncode} counts={counts} "
                  f"run_ids={run_ids}", file=sys.stderr)
            for line in result.stderr.splitlines():
                if line.startswith("Parity infrastructure failure case="):
                    print(line, file=sys.stderr)
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
