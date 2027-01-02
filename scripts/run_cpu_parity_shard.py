#!/usr/bin/env python3
"""Run a bounded CPU parity shard on a native GitHub Actions runner."""

from __future__ import annotations

import argparse
from array import array
import json
import os
import platform
from pathlib import Path
import struct
import subprocess
import sys

from scripts.migration_parity.cpu_strategy_receipts import (
    AuditedCpuReceipts, validate_cpu_strategy_receipts, verify_requested_architecture_contract,
    verify_strategy_receipt_schema,
)
from scripts.migration_parity.histogram_public_cases import (
    histogram_public_oracle_cases, probe_entropy_children, probe_histogram_public,
)
from scripts.migration_parity.getcolors_coreonly_cases import probe_getcolors_coreonly
from scripts.migration_parity.getcolors_public_cases import (
    getcolors_scalar_oracle, probe_getcolors_scalar,
)
from scripts.migration_parity.load_public_cases import (
    load_public_oracle_cases, probe_load_public,
)
from scripts.migration_parity.native_strategy_cases import (
    alpha_composite_oracle_cases, bbox_oracle_cases, crop_oracle_cases,
    point_integer_luma_oracle_cases, probe_point_integer_luma,
    crop_coordinate_oracle_cases, probe_crop_coordinates,
    crop_i16_row_oracle_cases, probe_crop_i16_rows,
    histogram_oracle_cases, imageops_crop_oracle_cases, paste_i16_oracle_cases,
    histogram_i16_row_oracle_cases, probe_histogram_i16_rows,
    histogram_scalar_oracle_cases, probe_histogram_scalar, probe_histogram_coreonly_masks,
    probe_alpha_composite, probe_bbox, probe_crop_modes, probe_histogram,
    probe_imageops_crop, probe_paste_i16, probe_point, probe_point_l_rgb, probe_projection,
    point_oracle_cases, projection_oracle_cases, projection_fusion_oracle, probe_projection_fusion,
    point_fusion_oracle, probe_point_fusion,
    transpose_fusion_oracle, probe_transpose_fusion,
    probe_rotate, probe_transpose, rotate_oracle_cases, transpose_oracle_cases,
    probe_resize_boxes, resize_box_oracle_cases, probe_putalpha, putalpha_oracle_cases,
    probe_putalpha_constant_blocks, putalpha_constant_block_oracle,
)
from scripts.migration_parity.point_host_cases import point_host_oracle_cases, probe_point_host
from scripts.migration_parity.convert_public_cases import (
    convert_public_oracle_cases, convert_transparency_oracle_cases, probe_convert_public,
    probe_convert_transparency, convert_copy_override_oracle_cases, probe_convert_copy_override,
    convert_matrix_oracle_cases, probe_convert_matrix,
    convert_palette_options_oracle_cases, probe_convert_palette_options,
    convert_argument_boundary_oracle_cases, probe_convert_argument_boundaries,
    convert_palette_callback_oracle_cases, probe_convert_palette_callbacks,
    convert_matrix_callback_oracle_cases, probe_convert_matrix_callbacks,
    convert_dither_callback_oracle_cases, probe_convert_dither_callbacks,
    convert_dither_retry_oracle_cases, probe_convert_dither_retries,
    convert_mode_callback_oracle_cases, probe_convert_mode_callbacks,
    convert_scalar_rgbx_oracle_cases, probe_convert_scalar_rgbx,
    convert_captured_route_oracle_cases, probe_convert_captured_routes,
    convert_float_integer_oracle_cases, probe_convert_float_integer, probe_convert_float_integer_defined,
    convert_integer_float_oracle_cases, probe_convert_integer_float,
    convert_integer_luma_oracle_cases, probe_convert_integer_luma,
    convert_float_luma_oracle_cases, probe_convert_float_luma, probe_grayscale_float_luma, probe_float_luma_nonfinite,
    grayscale_rgb_block_oracle, probe_grayscale_rgb_blocks,
    grayscale_premultiplied_alpha_oracle, probe_grayscale_premultiplied_alpha,
    grayscale_la_block_oracle, probe_grayscale_la_blocks,
    probe_grayscale_lab_extension,
    probe_grayscale_float_nonfinite,
    grayscale_palette_oracle, probe_grayscale_palette,
    grayscale_mode_oracle, probe_grayscale_modes, probe_grayscale_native,
)
from scripts.migration_parity.enhancement_public_cases import (
    lab_convert_cases, probe_lab_convert, probe_public_enhancement, public_enhancement_cases,
)
from scripts.migration_parity.imageops_public_cases import (
    imageops_public_oracle_cases, probe_imageops_public,
)
from scripts.migration_parity.paste_public_cases import (
    paste_captured_route_oracle, probe_paste_captured_routes,
    paste_public_oracle_cases, probe_paste_public, paste_follow_on_oracle,
    probe_paste_follow_on,
    paste_alias_oracle, probe_paste_alias,
    paste_full_rgb_oracle, probe_paste_full_rgb,
)
from scripts.migration_parity.pixel_public_cases import mutation_format_oracle, probe_mutation_formats
from scripts.migration_parity.crop_public_cases import crop_physical_oracle, probe_crop_physical
from scripts.migration_parity.point_mode_cases import point_mode_oracle, probe_point_modes
from scripts.migration_parity.composite_public_cases import (
    blend_boundary_oracle_cases, composite_public_oracle_cases, probe_blend_boundaries,
    instance_alpha_composite_oracle, probe_instance_alpha_composite,
    module_callback_oracle, probe_composite_public, probe_direct_composite, probe_module_callbacks,
)
from scripts.migration_parity.generators_public_cases import (
    generator_oracle_cases, probe_generators_public,
)
from scripts.migration_parity.effects_public_cases import probe_effects_public
from scripts.migration_parity.pixel_public_cases import (
    probe_putdata_callbacks, putdata_callback_oracle,
    probe_putdata_mode_callbacks, putdata_mode_callback_oracle,
    probe_putdata_bytes_subclass, putdata_bytes_subclass_oracle,
    probe_putdata_scale, putdata_scale_oracle,
    probe_putdata_sequence_mutations, putdata_sequence_mutation_oracle,
    probe_putdata_packed_rgb, putdata_packed_rgb_oracle,
    probe_putalpha_scalar_callbacks, putalpha_scalar_callback_oracle,
    probe_putpixel_public, putpixel_public_oracle, probe_putpixel_palette, putpixel_palette_oracle,
    probe_putpixel_rgb_ownership, putpixel_rgb_ownership_oracle,
    probe_putalpha_mask_boundaries, putalpha_mask_boundary_oracle,
    probe_putalpha_bilevel, putalpha_bilevel_oracle,
)
from scripts.migration_parity.chops_public_cases import (
    chops_public_oracle_cases, probe_chops_public,
)
from scripts.migration_parity.quantize_public_cases import (
    quantize_public_oracle_cases, probe_quantize_public, probe_rgba_palette,
    rgba_palette_oracle_cases,
)
from scripts.migration_parity.bands_public_cases import (
    bands_public_oracle_cases, getdata_band_oracle_cases, probe_bands_public, probe_getdata_bands,
    probe_getdata_native_bands,
)
from scripts.migration_parity.stat_public_cases import (
    probe_direct_stat, probe_stat_public, stat_public_oracle_cases,
)
from scripts.migration_parity.draw_public_cases import (
    draw_public_oracle_cases, probe_draw_public,
)
from scripts.migration_parity.filter_i16_cases import (
    blur_boundary_oracle_cases, blur_mode_oracle_cases, filter_i16_oracle_cases,
    filter_physical_lane_oracle, probe_filter_physical_lanes,
    la_gaussian_guard_oracle, probe_la_gaussian_guard,
    filter_one_native_oracle, probe_filter_one_native,
    filter_protocol_oracle, probe_filter_protocol,
    kernel_host_oracle, probe_kernel_host,
    mode_filter_palette_oracle, probe_mode_filter_palette,
    mode_filter_matrix_oracle, probe_mode_filter_matrix,
    probe_blur_boundaries, probe_blur_modes, probe_filter_i16, probe_rank_boundaries,
    rank_boundary_oracle_cases, rank_host_oracle_cases, probe_rank_host,
)
from scripts.parity_store.connection import DEFAULT_ENV_FILE, database_dsn, load_env_file
from scripts.migration_parity.reduce_cases import probe_reduce, reduce_oracle_cases
from scripts.migration_parity.transform_cases import (
    probe_transform, probe_transform_coordinates, probe_transform_fill, probe_transform_float,
    probe_transform_mesh_overlap, probe_transform_palette, probe_transform_wide,
    transform_fill_oracle_cases,
    transform_coordinate_oracle_cases, transform_float_oracle_cases,
    transform_mesh_overlap_oracle_cases, transform_oracle_cases,
    transform_palette_oracle_cases,
    transform_wide_oracle_cases,
)
from scripts.parity_store.compact_postgres import CompactPostgresStore

SELECTORS = (
    "default", "aarch64", "x86_64", "x86", "neon", "sse2", "sse3",
    "ssse3", "avx", "avx2", "avx_fma", "avx2_fma", "avx512f",
)
SHARD_SIZE = 10_000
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
                               ("color", ("0.0", "0.1", "0.3", "1.2", "-0.1"))):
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


# VERIFY: source=reviewed@2027-01-02/blend-byte-pairs; parity=pending; benchmark=n/a
def probe_blend_byte_pairs(image_type: object, core: object, selector: str) -> None:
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
    from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageOps, ImageStat
    from pillow_rs import _core

    # Inspect the unfiltered declarations before receipt validation filters them.
    if not _core._migration_audit_cpu_strategy_declarations():
        raise RuntimeError("CPU strategy declaration inventory is empty")

    stat_expected = stat_public_oracle_cases()
    getcolors_expected = getcolors_scalar_oracle()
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
    public_enhancement_expected = public_enhancement_cases()
    lab_convert_expected = lab_convert_cases()
    convert_public_expected = convert_public_oracle_cases()
    convert_scalar_rgbx_expected = convert_scalar_rgbx_oracle_cases()
    convert_captured_route_expected = convert_captured_route_oracle_cases()
    convert_float_integer_expected = convert_float_integer_oracle_cases()
    convert_integer_float_expected = convert_integer_float_oracle_cases()
    convert_integer_luma_expected = convert_integer_luma_oracle_cases()
    convert_float_luma_expected = convert_float_luma_oracle_cases()
    grayscale_rgb_expected = grayscale_rgb_block_oracle()
    grayscale_premultiplied_expected = grayscale_premultiplied_alpha_oracle()
    grayscale_la_expected = grayscale_la_block_oracle()
    grayscale_palette_expected = grayscale_palette_oracle()
    grayscale_mode_expected = grayscale_mode_oracle()
    convert_transparency_expected = convert_transparency_oracle_cases()
    convert_copy_expected = convert_copy_override_oracle_cases()
    convert_matrix_expected = convert_matrix_oracle_cases()
    convert_palette_options_expected = convert_palette_options_oracle_cases()
    convert_argument_boundary_expected = convert_argument_boundary_oracle_cases()
    convert_palette_callback_expected = convert_palette_callback_oracle_cases()
    convert_matrix_callback_expected = convert_matrix_callback_oracle_cases()
    convert_dither_callback_expected = convert_dither_callback_oracle_cases()
    convert_dither_retry_expected = convert_dither_retry_oracle_cases()
    convert_mode_callback_expected = convert_mode_callback_oracle_cases()
    imageops_public_expected = imageops_public_oracle_cases()
    paste_public_expected = paste_public_oracle_cases()
    paste_follow_on_expected = paste_follow_on_oracle()
    paste_alias_expected = paste_alias_oracle()
    paste_full_rgb_expected = paste_full_rgb_oracle()
    mutation_format_expected = mutation_format_oracle()
    paste_captured_expected = paste_captured_route_oracle()
    composite_public_expected = composite_public_oracle_cases()
    instance_alpha_expected = instance_alpha_composite_oracle()
    module_callbacks_expected = module_callback_oracle()
    putdata_callbacks_expected = putdata_callback_oracle()
    putdata_mode_callbacks_expected = putdata_mode_callback_oracle()
    putdata_bytes_subclass_expected = putdata_bytes_subclass_oracle()
    putdata_scale_expected = putdata_scale_oracle()
    putdata_sequence_mutation_expected = putdata_sequence_mutation_oracle()
    putdata_packed_rgb_expected = putdata_packed_rgb_oracle()
    putalpha_scalar_callback_expected = putalpha_scalar_callback_oracle()
    putpixel_public_expected = putpixel_public_oracle()
    putpixel_rgb_ownership_expected = putpixel_rgb_ownership_oracle()
    putpixel_palette_expected = putpixel_palette_oracle()
    putalpha_mask_expected = putalpha_mask_boundary_oracle()
    putalpha_constant_blocks_expected = putalpha_constant_block_oracle()
    putalpha_bilevel_expected = putalpha_bilevel_oracle()
    blend_boundary_expected = blend_boundary_oracle_cases()
    generator_expected = generator_oracle_cases()
    chops_public_expected = chops_public_oracle_cases()
    quantize_public_expected = quantize_public_oracle_cases()
    rgba_palette_expected = rgba_palette_oracle_cases()
    bands_public_expected = bands_public_oracle_cases()
    getdata_band_expected = getdata_band_oracle_cases()
    stat_public_expected = stat_public_oracle_cases()
    getcolors_scalar_expected = getcolors_scalar_oracle()
    draw_public_expected = draw_public_oracle_cases()
    color3dlut_cases = color3dlut_oracle_cases()
    crop_expected = crop_oracle_cases()
    crop_physical_expected = crop_physical_oracle()
    crop_i16_rows_expected = crop_i16_row_oracle_cases()
    crop_coordinates_expected = crop_coordinate_oracle_cases()
    paste_i16_expected = paste_i16_oracle_cases()
    imageops_crop_expected = imageops_crop_oracle_cases()
    bbox_expected = bbox_oracle_cases()
    projection_expected = projection_oracle_cases()
    projection_fusion_expected = projection_fusion_oracle()
    point_fusion_expected = point_fusion_oracle()
    transpose_fusion_expected = transpose_fusion_oracle()
    histogram_expected = histogram_oracle_cases()
    histogram_i16_expected = histogram_i16_row_oracle_cases()
    histogram_scalar_expected = histogram_scalar_oracle_cases()
    histogram_public_expected = histogram_public_oracle_cases()
    load_public_expected = load_public_oracle_cases()
    alpha_composite_expected = alpha_composite_oracle_cases()
    rotate_expected = rotate_oracle_cases()
    transpose_expected = transpose_oracle_cases()
    resize_expected = resize_box_oracle_cases()
    putalpha_expected = putalpha_oracle_cases()
    point_expected = point_oracle_cases()
    point_integer_luma_expected = point_integer_luma_oracle_cases()
    point_modes_expected = point_mode_oracle()
    point_host_expected = point_host_oracle_cases()
    filter_i16_expected = filter_i16_oracle_cases()
    filter_physical_expected = filter_physical_lane_oracle()
    la_gaussian_expected = la_gaussian_guard_oracle()
    filter_one_expected = filter_one_native_oracle()
    filter_protocol_expected = filter_protocol_oracle()
    kernel_host_expected = kernel_host_oracle()
    mode_filter_palette_expected = mode_filter_palette_oracle()
    mode_filter_matrix_expected = mode_filter_matrix_oracle()
    blur_mode_expected = blur_mode_oracle_cases()
    blur_boundary_expected = blur_boundary_oracle_cases()
    rank_boundary_expected = rank_boundary_oracle_cases()
    rank_host_expected = rank_host_oracle_cases()
    transform_expected = transform_oracle_cases()
    transform_coordinate_expected = transform_coordinate_oracle_cases()
    transform_mesh_overlap_expected = transform_mesh_overlap_oracle_cases()
    transform_fill_expected = transform_fill_oracle_cases()
    transform_float_expected = transform_float_oracle_cases()
    transform_palette_expected = transform_palette_oracle_cases()
    transform_wide_expected = transform_wide_oracle_cases()
    reduce_expected = reduce_oracle_cases()
    audited = AuditedCpuReceipts(_core, "")
    previous = _core.set_pipeline_telemetry(True)
    try:
        for selector in selectors:
            _core._set_migration_target_architecture(selector)
            audited.requested = selector
            _core.take_pipeline_telemetry()
            probe_stat_public(Image, ImageStat, selector, stat_expected)
            probe_direct_stat(Image, ImageStat, audited, selector)
            probe_entropy_children(Image, audited, selector)
            probe_getcolors_coreonly(Image, audited, selector)
            probe_getcolors_scalar(Image, audited, selector, getcolors_expected)
            image = Image.frombytes("F", (128, 96), source)
            output = image.resize((64, 48), Image.Resampling.BILINEAR).tobytes()
            if output != oracle:
                raise RuntimeError(f"{selector} F32 resize differs from the Pillow oracle")
            receipt = _core.take_pipeline_telemetry() or {}
            validate_cpu_strategy_receipts([receipt], _core, selector)
            verify_requested_architecture_contract(receipt, _core, selector)
            verify_strategy_receipt_schema(receipt)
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
            validate_cpu_strategy_receipts([receipt], _core, selector)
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
            probe_lab_contrast_selections(Image, audited, selector)
            probe_enhancement_modes(Image, audited, selector, enhancement_cases)
            probe_public_enhancement(Image, selector, public_enhancement_expected)
            probe_lab_convert(Image, selector, lab_convert_expected)
            probe_convert_public(Image, audited, selector, convert_public_expected)
            probe_convert_scalar_rgbx(Image, audited, selector, convert_scalar_rgbx_expected)
            probe_convert_captured_routes(Image, audited, selector, convert_captured_route_expected)
            probe_convert_float_integer(Image, audited, selector, convert_float_integer_expected)
            probe_convert_float_integer_defined(Image, audited, selector)
            probe_convert_integer_float(Image, audited, selector, convert_integer_float_expected)
            probe_convert_integer_luma(Image, audited, selector, convert_integer_luma_expected)
            probe_convert_float_luma(Image, audited, selector, convert_float_luma_expected)
            probe_grayscale_float_luma(Image, audited, selector, convert_float_luma_expected)
            probe_grayscale_float_nonfinite(Image, audited, selector)
            probe_grayscale_rgb_blocks(Image, audited, selector, grayscale_rgb_expected)
            probe_grayscale_premultiplied_alpha(Image, audited, selector, grayscale_premultiplied_expected)
            probe_grayscale_la_blocks(Image, audited, selector, grayscale_la_expected)
            probe_grayscale_lab_extension(Image, audited, selector)
            probe_grayscale_palette(Image, audited, selector, grayscale_palette_expected)
            probe_grayscale_modes(Image, audited, selector, grayscale_mode_expected)
            probe_grayscale_native(audited, selector)
            probe_float_luma_nonfinite(Image, audited, selector)
            probe_convert_transparency(Image, audited, selector, convert_transparency_expected)
            probe_convert_copy_override(Image, selector, convert_copy_expected)
            probe_convert_matrix(Image, selector, convert_matrix_expected)
            probe_convert_palette_options(Image, audited, selector, convert_palette_options_expected)
            probe_convert_argument_boundaries(Image, selector, convert_argument_boundary_expected)
            probe_convert_palette_callbacks(Image, selector, convert_palette_callback_expected)
            probe_convert_matrix_callbacks(Image, selector, convert_matrix_callback_expected)
            probe_convert_dither_callbacks(Image, selector, convert_dither_callback_expected)
            probe_convert_dither_retries(Image, selector, convert_dither_retry_expected)
            probe_convert_mode_callbacks(Image, selector, convert_mode_callback_expected)
            probe_imageops_public(Image, ImageOps, selector, imageops_public_expected)
            probe_paste_public(Image, selector, paste_public_expected)
            probe_paste_follow_on(Image, selector, paste_follow_on_expected)
            probe_paste_alias(Image, audited, selector, paste_alias_expected)
            probe_paste_full_rgb(Image, _core, selector, paste_full_rgb_expected)
            probe_mutation_formats(Image, selector, mutation_format_expected)
            probe_paste_captured_routes(Image, audited, selector, paste_captured_expected)
            probe_composite_public(Image, audited, selector, composite_public_expected)
            probe_module_callbacks(Image, selector, module_callbacks_expected)
            probe_instance_alpha_composite(Image, selector, instance_alpha_expected)
            probe_putdata_callbacks(Image, selector, putdata_callbacks_expected)
            probe_putdata_mode_callbacks(Image, selector, putdata_mode_callbacks_expected)
            probe_putdata_bytes_subclass(Image, selector, putdata_bytes_subclass_expected)
            probe_putdata_scale(Image, audited, selector, putdata_scale_expected)
            probe_putdata_sequence_mutations(Image, selector, putdata_sequence_mutation_expected)
            probe_putdata_packed_rgb(Image, _core, selector, putdata_packed_rgb_expected)
            probe_putalpha_scalar_callbacks(Image, selector, putalpha_scalar_callback_expected)
            probe_putpixel_public(Image, selector, putpixel_public_expected)
            probe_putpixel_rgb_ownership(Image, audited, selector, putpixel_rgb_ownership_expected)
            probe_putpixel_palette(Image, selector, putpixel_palette_expected)
            probe_putalpha_mask_boundaries(Image, audited, selector, putalpha_mask_expected)
            probe_putalpha_constant_blocks(Image, audited, selector, putalpha_constant_blocks_expected)
            probe_putalpha_bilevel(Image, audited, selector, putalpha_bilevel_expected)
            probe_blend_boundaries(Image, audited, selector, blend_boundary_expected)
            probe_direct_composite(Image, audited, selector)
            probe_generators_public(Image, audited, selector, generator_expected)
            probe_effects_public(selector)
            probe_chops_public(Image, ImageChops, selector, chops_public_expected)
            probe_quantize_public(Image, selector, quantize_public_expected)
            probe_rgba_palette(Image, selector, rgba_palette_expected)
            probe_bands_public(Image, selector, bands_public_expected, audited)
            probe_getdata_bands(Image, audited, selector, getdata_band_expected)
            probe_getdata_native_bands(Image, audited, selector)
            probe_stat_public(Image, ImageStat, selector, stat_public_expected)
            probe_draw_public(Image, ImageDraw, selector, draw_public_expected)
            probe_color3dlut_modes(Image, ImageFilter, audited, selector, color3dlut_cases)
            probe_color3dlut_channels(Image, ImageFilter, selector)
            probe_crop_modes(Image, audited, selector, crop_expected)
            probe_crop_physical(Image, audited, selector, crop_physical_expected)
            probe_crop_i16_rows(Image, audited, selector, crop_i16_rows_expected)
            probe_crop_coordinates(Image, selector, crop_coordinates_expected)
            probe_paste_i16(Image, audited, selector, paste_i16_expected)
            probe_imageops_crop(Image, ImageOps, audited, selector, imageops_crop_expected)
            probe_bbox(Image, audited, selector, bbox_expected)
            probe_projection(Image, audited, selector, projection_expected)
            probe_projection_fusion(Image, audited, selector, projection_fusion_expected)
            probe_point_fusion(Image, audited, selector, point_fusion_expected)
            probe_transpose_fusion(Image, audited, selector, transpose_fusion_expected)
            probe_histogram(Image, audited, selector, histogram_expected)
            probe_histogram_i16_rows(Image, audited, selector, histogram_i16_expected)
            probe_histogram_scalar(Image, audited, selector, histogram_scalar_expected)
            probe_histogram_coreonly_masks(Image, audited, selector)
            probe_getcolors_coreonly(Image, audited, selector)
            probe_getcolors_scalar(Image, audited, selector, getcolors_scalar_expected)
            probe_histogram_public(Image, audited, selector, histogram_public_expected)
            probe_load_public(Image, selector, load_public_expected)
            probe_alpha_composite(Image, audited, selector, alpha_composite_expected)
            geometry_failures = []
            for probe, expected in ((probe_rotate, rotate_expected),
                                    (probe_resize_boxes, resize_expected)):
                try:
                    probe(Image, audited, selector, expected)
                except RuntimeError as error:
                    geometry_failures.append(str(error))
            if geometry_failures:
                raise RuntimeError("; ".join(geometry_failures))
            probe_transpose(Image, audited, selector, transpose_expected)
            probe_putalpha(Image, audited, selector, putalpha_expected)
            probe_point(Image, audited, selector, point_expected)
            probe_point_modes(Image, audited, selector, point_modes_expected)
            probe_point_integer_luma(Image, audited, selector, point_integer_luma_expected)
            probe_point_host(Image, selector, point_host_expected)
            probe_filter_i16(Image, ImageFilter, audited, selector, filter_i16_expected)
            probe_filter_physical_lanes(Image, ImageFilter, audited, selector, filter_physical_expected)
            probe_la_gaussian_guard(Image, ImageFilter, audited, selector, la_gaussian_expected)
            probe_filter_one_native(Image, ImageFilter, audited, selector, filter_one_expected)
            probe_filter_protocol(Image, ImageFilter, selector, filter_protocol_expected)
            probe_kernel_host(Image, ImageFilter, selector, kernel_host_expected)
            probe_mode_filter_palette(Image, ImageFilter, audited, selector, mode_filter_palette_expected)
            probe_mode_filter_matrix(Image, ImageFilter, audited, selector, mode_filter_matrix_expected)
            probe_blur_modes(Image, ImageFilter, audited, selector, blur_mode_expected)
            probe_blur_boundaries(Image, ImageFilter, selector, blur_boundary_expected)
            probe_rank_boundaries(Image, ImageFilter, selector, rank_boundary_expected)
            probe_rank_host(Image, ImageFilter, selector, rank_host_expected)
            probe_point_l_rgb(Image, audited, selector)
            probe_transform(Image, audited, selector, transform_expected)
            probe_transform_coordinates(Image, audited, selector, transform_coordinate_expected)
            probe_transform_mesh_overlap(Image, audited, selector, transform_mesh_overlap_expected)
            probe_transform_fill(Image, audited, selector, transform_fill_expected)
            probe_transform_float(Image, audited, selector, transform_float_expected)
            probe_transform_palette(Image, audited, selector, transform_palette_expected)
            probe_transform_wide(Image, audited, selector, transform_wide_expected)
            probe_reduce(Image, audited, selector, reduce_expected)
            probe_blend_byte_pairs(Image, audited, selector)
            probe_resize_exponent_span(Image, audited, selector)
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


def shard_cursor(store: CompactPostgresStore, digest: bytes, shard: int) -> str | None:
    """Locate the exclusive cursor before a frozen CPU shard."""
    if shard < 0:
        raise ValueError("shard must be nonnegative")
    if shard == 0:
        return None
    row = store.connection.execute(
        "SELECT case_id FROM parity_case_profile WHERE project_id = 'pillow-rs' "
        "AND specification_digest = %s AND profile_id = 'python-cpu' "
        "ORDER BY case_id OFFSET %s LIMIT 1",
        (digest, shard * SHARD_SIZE - 1),
    ).fetchone()
    if row is None:
        raise ValueError("shard begins beyond the CPU corpus")
    return row[0]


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
        cursor = shard_cursor(store, digest, args.shard)
    finally:
        store.close()
    expected = min(SHARD_SIZE, count - args.shard * SHARD_SIZE)
    if expected <= 0:
        raise ValueError("CPU shard size does not match the frozen plan")
    # Hosted native-strategy jobs run these probes once per build profile.
    # The opt-in self-hosted AVX-512F profile has no separate hosted job.
    if args.group == "native-avx512f" and args.shard == 0:
        probe_native_strategy(host, SELECTOR_GROUPS[args.group])
    failed = False
    for selector in SELECTOR_GROUPS[args.group]:
        env = dict(os.environ, MIGRATION_TARGET_BACKEND="cpu",
                   MIGRATION_TARGET_ARCHITECTURE=selector,
                   MIGRATION_CPU_STRATEGY_AUDIT="1",
                   MIGRATION_PARITY_DIAGNOSTICS="1",
                   MIGRATION_PARITY_INPUT_STORE="postgres",
                   MIGRATION_PARITY_INPUT_SPECIFICATION_DIGEST=args.digest)
        command = [sys.executable, "-u", "scripts/run_migration_parity.py",
                   "--limit", str(expected)]
        if cursor is not None:
            command.extend(["--after-case-id", cursor])
        result = subprocess.run(command, text=True, capture_output=True, env=env, check=False)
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
