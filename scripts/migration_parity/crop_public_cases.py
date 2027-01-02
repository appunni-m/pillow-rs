"""Public Crop checks that observe physical lanes through compatible Paste."""

import inspect
import json
import subprocess
import sys


def crop_physical_cases(image_type, receipts=None):
    """Exercise retained lanes in clipped, padded, empty and full crops."""
    import hashlib

    class Unconverted(image_type.Image):
        def convert(self, *args, **kwargs):
            return self

    def raw_view(image):
        wrapper = Unconverted()
        wrapper.__dict__.update(image.__dict__)
        return wrapper

    results = []
    boxes = ((0, 0, 33, 4), (1, 1, 32, 3), (-2, -1, 19, 3),
             (30, 2, 36, 6), (40, 5, 44, 8), (2, 1, 2, 3))
    for mode in ("RGB", "LA", "La", "PA", "YCbCr", "LAB", "HSV"):
        size = (33, 4)
        image = image_type.new(mode, size)
        if mode == "PA":
            image.putpalette(bytes(range(256)) * 3)
        physical = image_type.frombytes("RGBA", size, bytes(
            (i * 37 + 11) & 255 for i in range(size[0] * size[1] * 4)))
        image.paste(raw_view(physical))
        for box in boxes:
            if receipts is not None:
                receipts.take_pipeline_telemetry()
            try:
                cropped = image.crop(box)
                if receipts is not None:
                    receipt = receipts.take_pipeline_telemetry() or {}
                    if box in boxes[1:4]:
                        selections = [selection
                                      for op in receipt.get("operation_telemetry", ())
                                      if op.get("operation") == "Crop"
                                      for selection in op.get("strategy_selections", ())]
                        if len(selections) != 1 or selections[0]["mode"] != mode:
                            raise RuntimeError(f"Crop {mode}/{box} omitted its strategy")
                observed = image_type.new("CMYK", cropped.size)
                observed.paste(raw_view(cropped))
                result = ["ok", cropped.mode, list(cropped.size),
                          hashlib.sha256(observed.tobytes()).hexdigest()]
            except (ValueError, TypeError, OSError, OverflowError) as error:
                result = [type(error).__name__, str(error)]
            if receipts is not None:
                receipts.take_pipeline_telemetry()
            results.append([mode, list(box), result])
    return results


def crop_physical_oracle():
    """Collect matching public results from the isolated Pillow oracle."""
    program = (inspect.getsource(crop_physical_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(crop_physical_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


def probe_crop_physical(image_type, receipts, selector, expected):
    """Compare physical Crop output using the audited CPU receipt reader."""
    actual = crop_physical_cases(image_type, receipts)
    failures = [(a[:2], a[2], b[2]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} physical Crop differs in {len(failures)} cases: {failures[:6]}")
