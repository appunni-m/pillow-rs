"""Frozen CPU Point benchmark backed by a PostgreSQL parity case."""

POINT_L_TO_RGB_CASE_ID = (
    "PIL.Image.Image.point.nuanced.avx512f-point-l-to-rgb-material-1024x768"
)


# VERIFY: source=reviewed@2027-01-01/point-benchmark; parity=pending; benchmark=pending
def point_l_to_rgb_workload() -> dict:
    """Measure public L-to-RGB Point and materialization against Pillow."""
    return {
        "workload_id": "pipeline-op.point.avx512f-l-to-rgb.1024x768",
        "covers": [
            "PIL.Image.Image.point.performance.standard",
            "PIL.Image.Image.point.parameter.mode",
            "PIL.Image.Image.point.mode.l",
        ],
        "subjects": [
            {"kind": "oracle", "id": "pillow"},
            {"kind": "target_profile", "id": "python-cpu"},
        ],
        "input": {"kind": "parity_case", "case_id": POINT_L_TO_RGB_CASE_ID},
        "measurement": {
            "boundary": "observed_steps",
            "step_ids": ["call", "observe-result"],
            "metrics": ["latency", "throughput"],
            "warmup_iterations": 5,
            "measurement_iterations": 20,
            "samples": 5,
            "concurrency": 1,
            "cache_state": "warm",
            "correctness_gate": "parity_pass",
        },
        "context": {
            "size": [1024, 768],
            "mode": "L",
            "chain_length": 1,
            "operation_class": "point",
            "cache_state": "warm",
            "build_profile": "release",
        },
    }
