"""Frozen CPU Transform benchmark contract backed by a PostgreSQL parity case."""

TRANSFORM_F_BICUBIC_CASE_ID = (
    "PIL.Image.Image.transform.nuanced.performance-f-bicubic-affine-512x384"
)


# VERIFY: source=reviewed@2027-01-01/transform-benchmark; parity=pending; benchmark=pending
def transform_f_bicubic_workload() -> dict:
    """Measure the public call and materialization on varied finite F samples."""
    return {
        "workload_id": "pipeline-op.transform.f-bicubic-affine-512x384",
        "covers": ["PIL.Image.Image.transform.performance.standard"],
        "subjects": [
            {"kind": "oracle", "id": "pillow"},
            {"kind": "target_profile", "id": "python-cpu"},
        ],
        "input": {"kind": "parity_case", "case_id": TRANSFORM_F_BICUBIC_CASE_ID},
        "measurement": {
            "boundary": "observed_steps",
            "step_ids": ["call", "load-result"],
            "metrics": ["latency", "throughput"],
            "warmup_iterations": 5,
            "measurement_iterations": 20,
            "samples": 5,
            "concurrency": 1,
            "cache_state": "warm",
            "correctness_gate": "parity_pass",
        },
        "context": {
            "size": [512, 384],
            "mode": "F",
            "chain_length": 1,
            "operation_class": "geometry",
            "cache_state": "warm",
            "build_profile": "release",
        },
    }
