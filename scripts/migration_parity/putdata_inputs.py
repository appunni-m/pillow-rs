"""Mode-aligned public PutData cases for the AVX-512F byte-prefix guard."""

from __future__ import annotations

from typing import Any

_PILLOW_MODES: tuple[tuple[str, int, int], ...] = (
    ("1", 1, 1),
    ("L", 1, 1),
    ("LA", 2, 2),
    ("La", 2, 2),
    ("P", 1, 1),
    ("PA", 2, 2),
    ("RGB", 3, 3),
    ("RGBA", 4, 4),
    ("RGBa", 4, 4),
    ("RGBX", 4, 4),
    ("CMYK", 4, 4),
    ("YCbCr", 3, 3),
    ("LAB", 3, 3),
    ("HSV", 3, 3),
    ("I", 1, 4),
    ("F", 1, 4),
)

_MODE_IDS = {"La": "la-premultiplied", "RGBa": "rgba-premultiplied"}


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _mode_id(mode: str) -> str:
    return _MODE_IDS.get(mode, mode.lower())


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def _prefix_lengths(bytes_per_pixel: int) -> tuple[int, int, int, int]:
    below = (64 - 1) // bytes_per_pixel * bytes_per_pixel
    first_eligible = (64 + bytes_per_pixel - 1) // bytes_per_pixel * bytes_per_pixel
    return 0, below, first_eligible, first_eligible + bytes_per_pixel


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _pixel_value(mode: str, channels: int, index: int) -> Any:
    if mode == "1":
        return index & 1
    if mode == "I":
        return index * 7919 - 300_000
    if mode == "F":
        return (index - 19) * 0.375
    if channels == 1:
        return (index * 73 + 29) & 0xFF
    return [
        (index * 31 + channel * 67 + 23) & 0xFF
        for channel in range(channels)
    ]


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def putdata_avx512f_boundary_cases(surface_id: str) -> list[dict[str, Any]]:
    """Exercise empty and 64-byte PutData prefixes for each native mode layout."""

    if surface_id != "PIL.Image.Image":
        return []

    cases: list[dict[str, Any]] = []
    for mode, channels, bytes_per_pixel in _PILLOW_MODES:
        mode_id = _mode_id(mode)
        for prefix_bytes in _prefix_lengths(bytes_per_pixel):
            replaced_pixels = prefix_bytes // bytes_per_pixel
            values = [
                _pixel_value(mode, channels, index)
                for index in range(replaced_pixels)
            ]
            case_id = (
                f"{surface_id}.putdata.avx512f-prefix.{mode_id}."
                f"{prefix_bytes}-bytes"
            )
            cases.append(
                {
                    "case_id": case_id,
                    "surface": surface_id,
                    "operation": "putdata",
                    "covers": [
                        "PIL.Image.Image.putdata.behavior.default",
                        f"PIL.Image.Image.putdata.mode.{mode_id}",
                    ],
                    "assets": [],
                    "steps": [
                        {
                            "step_id": "setup-image",
                            "surface": "PIL.Image",
                            "operation": "new",
                            "receiver": None,
                            "arguments": {
                                "mode": {"kind": "literal", "value": mode},
                                "size": {
                                    "kind": "literal",
                                    "value": [replaced_pixels + 1, 1],
                                },
                                "color": {"kind": "literal", "value": 0},
                            },
                        },
                        {
                            "step_id": "call",
                            "surface": surface_id,
                            "operation": "putdata",
                            "receiver": {"kind": "binding", "step_id": "setup-image"},
                            "arguments": {
                                "data": {
                                    "kind": "literal",
                                    "value": {"protocol": "list", "items": values},
                                }
                            },
                        },
                        {
                            "step_id": "observe-receiver",
                            "surface": "PIL.Image.Image",
                            "operation": "tobytes",
                            "receiver": {"kind": "binding", "step_id": "setup-image"},
                            "arguments": {},
                        },
                    ],
                    "observations": ["call", "observe-receiver"],
                }
            )
    return cases


# VERIFY: source=reviewed@2027-01-02/putdata-callback-order; parity=pending; benchmark=n/a
def putdata_callback_cases(image_type):
    """Capture public PutData callback ordering and the pixels left after faults."""
    results = []
    for mode in ("1", "L", "P", "LA", "RGB", "RGBA", "I", "F", "I;16", "I;16B"):
        for protocol in ("list", "tuple", "sequence", "iterator", "short", "long"):
            for fault in ("", "length", "iterate", "coerce"):
                image = image_type.new(mode, (3, 1))
                events = []
                values = []

                class Number:
                    def __float__(self):
                        events.append(["float", repr(image.getpixel((0, 0)))])
                        if fault == "coerce":
                            raise ValueError("coerce")
                        return 7.0

                    def __index__(self):
                        events.append(["index", repr(image.getpixel((0, 0)))])
                        if fault == "coerce":
                            raise ValueError("coerce")
                        return 7

                class Sequence:
                    def __len__(self):
                        events.append(["len"])
                        if fault == "length":
                            raise ValueError("length")
                        return 3

                    def __getitem__(self, index):
                        events.append(["item", index])
                        if fault == "iterate" and index == 1:
                            raise ValueError("iterate")
                        return values[index]

                class IteratorSequence(Sequence):
                    def __iter__(self):
                        events.append(["iter"])
                        for index, value in enumerate(values):
                            if fault == "iterate" and index == 1:
                                raise ValueError("iterate")
                            yield value

                def pixel(value):
                    if mode in ("LA", "RGB", "RGBA"):
                        count = {"LA": 2, "RGB": 3, "RGBA": 4}[mode]
                        return (value,) * count
                    return value

                values[:] = [pixel(3), pixel(Number()), pixel(9)]
                if protocol == "short":
                    values.pop()
                elif protocol == "long":
                    values.append(pixel(11))
                if protocol == "list":
                    data = values
                elif protocol == "tuple":
                    data = tuple(values)
                elif protocol == "iterator":
                    data = IteratorSequence()
                else:
                    data = Sequence()
                try:
                    image.putdata(data)
                    result = ["ok"]
                except (ValueError, TypeError, RuntimeError, OSError, OverflowError, SystemError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, protocol, fault, events, result, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-callback-oracle; parity=pending; benchmark=n/a
def putdata_callback_oracle():
    """Run the callback cases in the isolated Pillow interpreter."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_callback_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-callback-probe; parity=pending; benchmark=n/a
def probe_putdata_callbacks(image_type, selector, expected):
    """Compare callback order, error outcomes and partial writes."""
    import json

    actual = json.loads(json.dumps(putdata_callback_cases(image_type)))
    failures = [(a[:3], a[3:], b[3:]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutData callbacks differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-mode-callbacks; parity=pending; benchmark=n/a
def putdata_mode_callback_cases(image_type):
    """Observe mode changes made during public PutData protocol callbacks."""
    results = []
    for mode in ("L", "P", "RGB", "RGBA"):
        for phase in ("length", "iteration", "coercion"):
            for change in ("alpha", "palette"):
                image = image_type.new(mode, (3, 1))
                events = []

                def mutate():
                    events.append(["change", image.mode])
                    if change == "alpha":
                        image.putalpha(137)
                    else:
                        image.putpalette(bytes((i * 13 + 7) & 255 for i in range(768)))
                    events.append(["changed", image.mode])

                class Number:
                    def __float__(self):
                        events.append(["float", image.mode])
                        if phase == "coercion":
                            mutate()
                        return 7.0

                    def __index__(self):
                        events.append(["index", image.mode])
                        if phase == "coercion":
                            mutate()
                        return 7

                class Data:
                    def __len__(self):
                        events.append(["length", image.mode])
                        if phase == "length":
                            mutate()
                        return 3

                    def __getitem__(self, index):
                        if index >= 3:
                            raise IndexError
                        return value(index)

                    def __iter__(self):
                        events.append(["iteration", image.mode])
                        if phase == "iteration":
                            mutate()
                        for index in range(3):
                            yield value(index)

                def value(index):
                    item = Number() if index == 1 else index + 3
                    if mode == "RGB":
                        return (item, item, item)
                    if mode == "RGBA":
                        return (item, item, item, item)
                    return item

                try:
                    image.putdata(Data())
                    result = ["ok"]
                except (ValueError, TypeError, RuntimeError, OSError, OverflowError, SystemError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, phase, change, events, result, image.mode, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-mode-callbacks; parity=pending; benchmark=n/a
def putdata_mode_callback_oracle():
    """Run the mode-mutating callbacks against the isolated Pillow oracle."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_mode_callback_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_mode_callback_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-mode-callbacks; parity=pending; benchmark=n/a
def probe_putdata_mode_callbacks(image_type, selector, expected):
    """Compare mode mutations, error ordering and remaining pixels."""
    import json

    actual = json.loads(json.dumps(putdata_mode_callback_cases(image_type)))
    failures = [(a[:3], a[3:], b[3:]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutData mode callbacks differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-bytes-subclass; parity=pending; benchmark=n/a
def putdata_bytes_subclass_cases(image_type):
    """Capture bytes-subclass sizing and iteration across pixel layouts."""
    results = []
    for mode in ("1", "L", "P", "LA", "RGB", "RGBA", "I", "F", "I;16", "I;16B"):
        for behavior in ("normal", "short", "long", "length-error", "iter-error"):
            image = image_type.new(mode, (3, 1))
            events = []

            class Data(bytes):
                def __len__(self):
                    events.append(["len"])
                    if behavior == "length-error":
                        raise ValueError("length")
                    return {"short": 1, "long": 5}.get(behavior, super().__len__())

                def __iter__(self):
                    events.append(["iter"])
                    if behavior == "iter-error":
                        raise ValueError("iteration")
                    return iter((3, 7, 11))

            try:
                image.putdata(Data(b"abc"))
                result = ["ok"]
            except (ValueError, TypeError, RuntimeError, OSError, OverflowError, SystemError) as error:
                result = [type(error).__name__, str(error)]
            results.append([mode, behavior, events, result, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-bytes-subclass-oracle; parity=pending; benchmark=n/a
def putdata_bytes_subclass_oracle():
    """Collect bytes-subclass behavior in the isolated Pillow process."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_bytes_subclass_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_bytes_subclass_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-bytes-subclass-probe; parity=pending; benchmark=n/a
def probe_putdata_bytes_subclass(image_type, selector, expected):
    """Compare bytes-subclass callback and output contracts."""
    actual = putdata_bytes_subclass_cases(image_type)
    failures = [(a[:2], a[2:], b[2:]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutData bytes subclasses differ in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-scale-boundaries; parity=pending; benchmark=n/a
def putdata_scale_cases(image_type, core=None, selector="oracle"):
    """Capture finite scaled writes at clipping and native sample boundaries."""
    results = []
    numbers = (-65537, -257, -256, -1, 0, 1, 127, 128, 255, 256, 257, 65535)
    for mode in ("1", "L", "P", "LA", "RGB", "RGBA", "I", "F", "I;16", "I;16B"):
        for width in (3, 16, 33):
            for scale, offset in ((1.0, 0.0), (0.5, 0.0), (-1.0, 255.0), (1.25, -0.5)):
                image = image_type.new(mode, (width, 2))
                values = [numbers[i % len(numbers)] for i in range(width * 2)]
                channels = {"LA": 2, "RGB": 3, "RGBA": 4}.get(mode)
                if channels:
                    values = [tuple((value + band * 53) & 255 for band in range(channels))
                              for value in values]
                if core is not None:
                    core.take_pipeline_telemetry()
                try:
                    image.putdata(values, scale, offset)
                    result = ["ok", image.tobytes().hex()]
                except (ValueError, TypeError, OSError, OverflowError, SystemError) as error:
                    result = [type(error).__name__, str(error), image.tobytes().hex()]
                if core is not None:
                    receipt = core.take_pipeline_telemetry() or {}
                    if result[0] == "ok":
                        selections = [s for op in receipt.get("operation_telemetry", ())
                                      for s in op.get("strategy_selections", ())]
                        if not selections or any(s["mode"] != mode for s in selections):
                            raise RuntimeError(f"{selector} PutData {mode}/{width} omitted selection")
                results.append([mode, width, scale, offset, result])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-scale-oracle; parity=pending; benchmark=n/a
def putdata_scale_oracle():
    """Collect finite scaled writes in the isolated Pillow process."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_scale_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_scale_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-scale-probe; parity=pending; benchmark=n/a
def probe_putdata_scale(image_type, core, selector, expected):
    """Compare scaled write outputs and verify selected strategies."""
    import json

    actual = json.loads(json.dumps(putdata_scale_cases(image_type, core, selector)))
    failures = [(a[:4], a[4][:2], b[4][:2]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} scaled PutData differs in {len(failures)} cases: {failures[:5]}")


# VERIFY: source=reviewed@2027-01-02/putdata-sequence-mutation; parity=pending; benchmark=n/a
def putdata_sequence_mutation_cases(image_type):
    """Observe exact sequence mutation during per-pixel host coercion."""
    results = []
    for mode in ("L", "P", "I", "F", "LA", "RGB", "RGBA"):
        # Pillow's native list path can read beyond the list after shrinking
        # during coercion. Only exercise mutations that retain all entries.
        for mutation in ("replace", "append"):
            for container in ("list", "tuple"):
                image = image_type.new(mode, (3, 1))
                events = []
                values = []

                class Number:
                    def change(self):
                        events.append(["change", image.tobytes().hex()])
                        if mutation == "replace":
                            values[2] = pixel(99)
                        elif mutation == "append":
                            values.append(pixel(99))

                    def __float__(self):
                        self.change()
                        return 7.0

                    def __index__(self):
                        self.change()
                        return 7

                def pixel(value):
                    channels = {"LA": 2, "RGB": 3, "RGBA": 4}.get(mode)
                    return (value,) * channels if channels else value

                values[:] = [pixel(3), pixel(Number()), pixel(9)]
                data = values if container == "list" else tuple(values)
                try:
                    image.putdata(data)
                    result = ["ok"]
                except (ValueError, TypeError, RuntimeError, OSError, OverflowError,
                        SystemError, IndexError) as error:
                    result = [type(error).__name__, str(error)]
                results.append([mode, mutation, container, events, result, image.tobytes().hex()])
    return results


# VERIFY: source=reviewed@2027-01-02/putdata-sequence-mutation-oracle; parity=pending; benchmark=n/a
def putdata_sequence_mutation_oracle():
    """Run sequence mutation inputs in the isolated Pillow process."""
    import inspect
    import json
    import subprocess
    import sys

    program = (inspect.getsource(putdata_sequence_mutation_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(putdata_sequence_mutation_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/putdata-sequence-mutation-probe; parity=pending; benchmark=n/a
def probe_putdata_sequence_mutations(image_type, selector, expected):
    """Compare sequence mutation and partial-write results."""
    import json

    actual = json.loads(json.dumps(putdata_sequence_mutation_cases(image_type)))
    failures = [(a[:3], a[3:], b[3:]) for a, b in zip(actual, expected, strict=True) if a != b]
    if failures:
        raise RuntimeError(f"{selector} PutData sequence mutations differ in {len(failures)} cases: {failures[:5]}")
