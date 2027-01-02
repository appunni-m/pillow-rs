"""Compare public Split and Merge mode, pixel, and fault contracts."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/getdata-band-contract; parity=pending; benchmark=n/a
def getdata_band_cases(image_type, core=None, selector="oracle"):
    """Capture explicit band reads on materialized and transformed images."""
    modes = {"1": 1, "L": 1, "P": 1, "LA": 2, "La": 2, "PA": 2,
             "RGB": 3, "RGBA": 4, "RGBa": 4, "RGBX": 4, "CMYK": 4,
             "YCbCr": 3, "LAB": 3, "HSV": 3, "I": 4, "F": 4,
             "I;16": 2, "I;16L": 2, "I;16B": 2, "I;16N": 2}
    results = []
    for mode, channels in modes.items():
        for width in (1, 17, 33):
            length = ((width + 7) // 8 if mode == "1" else width * channels) * 3
            raw = bytes((i * 37 + 11) & 255 for i in range(length))
            if mode == "F":
                import struct
                raw = struct.pack(f"={width * 3}f", *(i / 7 for i in range(width * 3)))
            image = image_type.frombytes(mode, (width, 3), raw)
            for transformed in (False, True):
                source = image.crop((0, 0, width, 2)) if transformed else image
                for band in (-1, 0, 1, 2, 3, 4):
                    if core is not None:
                        core.take_pipeline_telemetry()
                    try:
                        result = ["ok", list(source.getdata(band))]
                    except (ValueError, TypeError, OverflowError) as error:
                        result = [type(error).__name__, str(error)]
                    if core is not None:
                        receipt = core.take_pipeline_telemetry() or {}
                        if result[0] == "ok":
                            selections = [s for op in receipt.get("operation_telemetry", ())
                                          if op.get("operation") in ("GetData", "ExtractBand")
                                          for s in op.get("strategy_selections", ())]
                            if not selections or any(s["mode"] != mode for s in selections):
                                raise RuntimeError(f"{selector} {mode} band {band} omitted selection")
                    results.append([mode, width, transformed, band, result])
    return results


# VERIFY: source=reviewed@2027-01-02/getdata-band-contract; parity=pending; benchmark=n/a
def getdata_band_oracle_cases():
    """Collect explicit band reads in the isolated Pillow process."""
    program = (inspect.getsource(getdata_band_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(getdata_band_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/getdata-band-contract; parity=pending; benchmark=n/a
def probe_getdata_bands(image_type, core, selector, expected):
    """Compare explicit band data and errors with the pinned Pillow oracle."""
    actual = getdata_band_cases(image_type, core, selector)
    failures = [(a[:4], a[4][:1], b[4][:1]) for a, b in zip(actual, expected, strict=True)
                if a != b]
    if failures:
        raise RuntimeError(f"{selector} GetData bands differ in {len(failures)} cases: {failures[:8]}")


# VERIFY: source=reviewed@2027-01-02/getdata-native-bands; parity=pending; benchmark=n/a
def probe_getdata_native_bands(image_type, core, selector):
    """Check high-depth band projections using native samples and declared receipts."""
    import struct
    from scripts.migration_parity.target_output_contracts import (
        CORE_ONLY_CHANNELS, CORE_ONLY_RAW_MODES, _core_only_getdata_bytes,
    )

    for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES:
        channels = CORE_ONLY_CHANNELS[mode]
        floating = mode in ("ImageRgb32F", "ImageRgba32F")
        values = (-1.0, 0.0, 0.25, 0.5, 0.75, 1.0, 2.0) if floating else (
            0, 1, 128, 129, 255, 256, 257, 32768, 65535)
        for width in (1, 15, 16, 17, 33):
            count = width * 3
            raw = struct.pack(f"={count * channels}{'f' if floating else 'H'}", *(
                values[(i * 3 + i // channels) % len(values)] for i in range(count * channels)))
            image = image_type.frombytes(mode, (width, 3), raw)
            projected = _core_only_getdata_bytes(mode, raw)
            for band in range(channels):
                core.take_pipeline_telemetry()
                actual = bytes(image.getdata(band))
                receipt = core.take_pipeline_telemetry() or {}
                selections = [s for op in receipt.get("operation_telemetry", ())
                              if op.get("operation") in ("GetData", "ExtractBand")
                              for s in op.get("strategy_selections", ())]
                if (actual != projected[band::channels] or not selections
                        or any(s["mode"] != mode for s in selections)):
                    raise RuntimeError(f"{selector} {mode} GetData band {band} width {width} differs")
            for band in (-1, channels):
                try:
                    image.getdata(band)
                except ValueError as error:
                    if str(error) != "band index out of range":
                        raise
                else:
                    raise RuntimeError(f"{selector} {mode} accepted invalid band {band}")


# VERIFY: source=reviewed@2027-01-02/generated-icc-time; parity=pending; benchmark=n/a
def bands_public_cases(image_type, core=None, selector="oracle"):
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

    def observe(image, generated_profile=False):
        palette = image.getpalette()
        info = dict(image.info)
        if generated_profile and isinstance(info.get("icc_profile"), bytes):
            # LittleCMS writes the creation time into bytes 24..35. Oracle
            # and target run separately, so compare the remaining profile.
            profile = info["icc_profile"]
            if len(profile) > 36:
                info["icc_profile"] = profile[:24] + bytes(12) + profile[36:]
        return [image.mode, list(image.size), hashlib.sha256(image.tobytes()).hexdigest(),
                hashlib.sha256(bytes(palette)).hexdigest() if palette else None,
                repr(sorted(info.items()))]

    results = []
    # Exercise loaded constructor paths, including retained and edited info.
    for target, count in (("LA", 2), ("RGB", 3), ("RGBA", 4), ("CMYK", 4)):
        for kind in ("new", "raw", "mixed", "shared"):
            bands = []
            for channel in range(count):
                value = (channel * 71 + 11) & 255
                if kind == "raw" or (kind == "mixed" and channel % 2):
                    band = image_type.frombytes("L", (17, 3), bytes([value]) * 51)
                else:
                    band = image_type.new("L", (17, 3), value)
                bands.append(band)
            if kind == "shared":
                bands = [bands[0]] * count
            bands[0].info["comment"] = ["retained"]
            output = image_type.merge(target, bands)
            results.append(["loaded-merge", target, kind, observe(output),
                            repr(bands[0].info), repr(output.info)])
    for mode in modes:
        for size in ((7, 3), (15, 2), (16, 2), (17, 2), (33, 2), (0, 3)):
            image = source(mode, size) if size[0] else image_type.new(mode, size)
            try:
                bands = image.split()
                result = ["ok", [observe(band) for band in bands]]
            except (ValueError, TypeError, OSError, OverflowError) as error:
                bands = ()
                result = [type(error).__name__, str(error)]
            results.append(["split", mode, size, result])
            for target in modes:
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    result = ["ok", observe(image_type.merge(target, bands))]
                except (ValueError, TypeError, OSError, OverflowError) as error:
                    result = [type(error).__name__, str(error)]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    if result[0] == "ok":
                        selections = [s for op in receipt.get("operation_telemetry", ())
                                      if op.get("operation") == "Merge"
                                      for s in op.get("strategy_selections", ())]
                        if len(selections) != 1 or selections[0].get("mode") != target:
                            raise RuntimeError(f"{selector} Merge {mode}/{target}/{size} omitted its strategy")
                results.append(["merge", mode, size, target, result])
    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    # Supply independent L bands as well as split outputs. This exercises
    # LAB's public byte values without relying on the inverse Split path.
    for width in (1, 15, 16, 17, 31, 32, 33, 256):
        for pattern in ("ramp", "edges", "independent"):
            bands = []
            for channel in range(3):
                if pattern == "ramp":
                    raw = bytes((i + channel * 85) & 255 for i in range(width * 2))
                elif pattern == "edges":
                    values = (0, 1, 127, 128, 254, 255)
                    raw = bytes(values[(i * 3 + channel) % len(values)]
                                for i in range(width * 2))
                else:
                    raw = bytes((i * (37 + channel * 18) + i // 3 + channel * 71) & 255
                                for i in range(width * 2))
                bands.append(image_type.frombytes("L", (width, 2), raw))
            if core is not None:
                core.take_pipeline_telemetry()
            output = image_type.merge("LAB", bands)
            if core is not None:
                receipt = core.take_pipeline_telemetry() or {}
                selections = [s for op in receipt.get("operation_telemetry", ())
                              if op.get("operation") == "Merge"
                              for s in op.get("strategy_selections", ())]
                if len(selections) != 1 or selections[0].get("mode") != "LAB":
                    raise RuntimeError(f"{selector} direct LAB Merge omitted its strategy")
            raw_view = Unconverted()
            raw_view.__dict__.update(output.__dict__)
            physical = image_type.new("CMYK", output.size)
            physical.paste(raw_view)
            result = [observe(output), observe(output.convert("RGB"), generated_profile=True),
                      observe(physical)]
            results.append(["direct-merge", "LAB", width, pattern, result])
    return results


def bands_public_oracle_cases():
    """Collect the same public workflows from the pinned Pillow oracle."""
    program = (inspect.getsource(bands_public_cases)
               + "\nimport json\nfrom PIL import Image\n"
               + "print(json.dumps(bands_public_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/merge-loaded-inputs; parity=pass@2027-01-02/merge-loaded-arm64; benchmark=n/a
def probe_bands_public(image_type, selector, expected, core=None):
    """Compare Split and Merge outputs and public exceptions."""
    actual = json.loads(json.dumps(bands_public_cases(image_type, core, selector)))
    failures = [(observed[:-1], observed[-1][:1], reference[-1][:1])
                for observed, reference in zip(actual, expected, strict=True)
                if observed != reference]
    if failures:
        raise RuntimeError(f"{selector} band operations differ in {len(failures)} cases: {failures[:8]}")
