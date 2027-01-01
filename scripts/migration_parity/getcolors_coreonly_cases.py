"""Native high-depth GetColors contracts without a Pillow mode equivalent."""

import struct

from scripts.migration_parity.target_output_contracts import CORE_ONLY_CHANNELS, CORE_ONLY_RAW_MODES


# VERIFY: source=reviewed@2027-01-02/getcolors-coreonly; parity=pending; benchmark=n/a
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
