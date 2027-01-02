"""Compare public gradient and Mandelbrot generators with isolated Pillow."""

import inspect
import json
import subprocess
import sys


# VERIFY: source=reviewed@2027-01-02/generator-grid; parity=pending; benchmark=n/a
def generator_cases(image_type, core=None, selector="oracle"):
    """Capture output, errors, and the selected CPU strategy for each generator."""
    import hashlib

    results = []

    def observe(name, mode, arguments, action, expect_selection=True):
        if core is not None:
            core.take_pipeline_telemetry()
        try:
            output = action()
            result = ["ok", output.mode, list(output.size),
                      hashlib.sha256(output.tobytes()).hexdigest()]
        except (ValueError, TypeError, OverflowError, OSError) as error:
            result = [type(error).__name__, str(error)]
        if core is not None:
            receipt = core.take_pipeline_telemetry() or {}
            if result[0] == "ok" and expect_selection:
                selections = [selection for operation in receipt.get("operation_telemetry", ())
                              if operation.get("operation") == name
                              for selection in operation.get("strategy_selections", ())]
                if len(selections) != 1 or selections[0].get("mode") != mode:
                    raise RuntimeError(f"{selector} {name}/{mode}/{arguments} omitted selection")
        results.append([name, mode, arguments, result])

    for name, function in (("LinearGradient", image_type.linear_gradient),
                           ("RadialGradient", image_type.radial_gradient)):
        for mode in ("1", "L", "P", "I", "F", "LA", "RGB", "I;16", "XYZ", ""):
            observe(name, mode, [], lambda: function(mode))

    extents = ((-2.0, -1.0, 1.0, 1.0), (-1.5, -0.8, 0.5, 0.8),
               (-0.75, -0.1, -0.65, 0.1), (0.0, 0.0, 1.0, 1.0),
               (-0.7437, 0.131, -0.7435, 0.132), (1.0, 1.0, -2.0, -1.0))
    for size in ((0, 2), (2, 0), (1, 1), (1, 17), (17, 1), (2, 2),
                 (9, 7), (17, 11), (32, 7), (45, 27)):
        for extent in extents:
            for quality in (1, 2, 7, 32, 100):
                observe("EffectMandelbrot", "L", [size, extent, quality],
                        lambda: image_type.effect_mandelbrot(size, extent, quality),
                        expect_selection=bool(size[0] and size[1]))
    return results


# VERIFY: source=reviewed@2027-01-02/generator-oracle; parity=pending; benchmark=n/a
def generator_oracle_cases():
    """Run the same public inputs in the isolated Pillow interpreter."""
    program = (inspect.getsource(generator_cases)
               + "\nimport json\nfrom PIL import Image\nprint(json.dumps(generator_cases(Image)))")
    result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True,
                            text=True, check=True)
    return json.loads(result.stdout)


# VERIFY: source=reviewed@2027-01-02/generator-probe; parity=pending; benchmark=n/a
def probe_generators_public(image_type, core, selector, expected):
    """Compare generator results and validate the recorded strategy selections."""
    actual = json.loads(json.dumps(generator_cases(image_type, core, selector)))
    failures = [(a[:3], a[3][:2], b[3][:2]) for a, b in zip(actual, expected, strict=True)
                if a != b]
    if failures:
        raise RuntimeError(f"{selector} generators differ in {len(failures)} cases: {failures[:8]}")
