"""Native high-depth GetColors contracts without a Pillow mode equivalent."""

import struct

from scripts.migration_parity.target_output_contracts import CORE_ONLY_CHANNELS, CORE_ONLY_RAW_MODES


# VERIFY: source=reviewed@2027-01-02/getcolors-float-bits; parity=pending; benchmark=pending
def probe_getcolors_coreonly(image_type, core, selector):
    """Check typed colors, insertion order, limits and actual CPU selection."""
    for mode, _mode_id, _raw in CORE_ONLY_RAW_MODES:
        channels = CORE_ONLY_CHANNELS[mode]
        floating = mode in ("ImageRgb32F", "ImageRgba32F")
        pixel_format = f"={channels}{'f' if floating else 'H'}"
        samples = (-2.5, 0.0, 0.125, 1.5, 32.0) if floating else (0, 1, 255, 256, 65535)
        for width, height in ((0, 0), (1, 1), (7, 3), (17, 5), (33, 2)):
            pixels = [
                tuple(samples[(index * 3 + lane * 2) % len(samples)]
                      for lane in range(channels))
                for index in range(width * height)
            ]
            raw = b"".join(struct.pack(pixel_format, *pixel) for pixel in pixels)
            image = image_type.frombytes(mode, (width, height), raw)
            counts = {}
            for pixel in pixels:
                counts[pixel] = counts.get(pixel, 0) + 1
            for limit in (-1, 0, 1, 4, 5, 256, 2**30, 2**31 - 1):
                expected = (None if limit < 0 or len(counts) > limit
                            else [(count, pixel) for pixel, count in counts.items()])
                core.take_pipeline_telemetry()
                actual = image.getcolors(limit)
                receipt = core.take_pipeline_telemetry() or {}
                if actual != expected:
                    raise RuntimeError(f"{selector} {mode} GetColors {(width, height)} "
                                       f"limit {limit} differs: {actual!r} != {expected!r}")
                if limit >= 0:
                    selections = [
                        selection
                        for operation in receipt.get("operation_telemetry", ())
                        if operation.get("operation") == "GetColors"
                        for selection in operation.get("strategy_selections", ())
                    ]
                    if len(selections) != 1 or selections[0].get("mode") != mode:
                        raise RuntimeError(f"{selector} {mode} GetColors omitted its strategy")
        if floating:
            probe_getcolors_float_bits(image_type, core, selector, mode, channels)


# VERIFY: source=reviewed@2027-01-02/getcolors-float-bits; parity=pending; benchmark=n/a
def probe_getcolors_float_bits(image_type, core, selector, mode, channels):
    """Compare native float keys by bits, including signed zero and quiet NaNs."""
    words = (0, 0x80000000, 0x7FC00001, 0x7FC00002, 0xFFC00001,
             0x7F800000, 0xFF800000, 0x3F800000)
    pixels = [tuple(words[(index + lane * 3) % len(words)] for lane in range(channels))
              for index in (*range(len(words)), *reversed(range(len(words))))]
    raw = b"".join(struct.pack(f"={channels}I", *pixel) for pixel in pixels)
    image = image_type.frombytes(mode, (len(pixels), 1), raw)
    counts = {}
    for pixel in pixels:
        counts[pixel] = counts.get(pixel, 0) + 1
    for limit in (0, 1, len(words) - 1, len(words), 2**31 - 1):
        core.take_pipeline_telemetry()
        colors = image.getcolors(limit)
        receipt = core.take_pipeline_telemetry() or {}
        actual = None if colors is None else [
            (count, struct.unpack(f"={channels}I", struct.pack(f"={channels}f", *pixel)))
            for count, pixel in colors
        ]
        expected = None if limit < len(counts) else [(count, pixel) for pixel, count in counts.items()]
        if actual != expected:
            raise RuntimeError(f"{selector} {mode} GetColors float bits differ at limit {limit}")
        selections = [selection for operation in receipt.get("operation_telemetry", ())
                      if operation.get("operation") == "GetColors"
                      for selection in operation.get("strategy_selections", ())]
        if len(selections) != 1 or selections[0].get("mode") != mode:
            raise RuntimeError(f"{selector} {mode} GetColors omitted its strategy")
