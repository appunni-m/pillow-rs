"""Run the stored exhaustive RGB-to-L cases through PostgreSQL parity."""
# TODO(pillow-rs#bhwe): Import generator@5 and run all three profile selections
# before treating the moved RGB-domain cases as verified evidence.

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
PARITY_RUNNER = ROOT / "scripts" / "run_migration_parity.py"
CASE_IDS = tuple(
    f"PIL.ImageOps.grayscale.nuanced.rgb-domain-red-{red:03d}"
    for red in range(256)
)
BACKENDS = ("cpu", "simd", "gpu")


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--backend",
        choices=BACKENDS,
        action="append",
        dest="backends",
        help="target backend to compare; repeat to select several (default: all)",
    )
    args = parser.parse_args()
    case_ids = json.dumps(CASE_IDS, separators=(",", ":"))
    failed = False

    for backend in args.backends or BACKENDS:
        env = os.environ.copy()
        env.update(
            MIGRATION_TARGET_BACKEND=backend,
            MIGRATION_STRICT_TARGET_BACKEND="1",
        )
        completed = subprocess.run(
            [sys.executable, str(PARITY_RUNNER), "--case-ids-stdin"],
            input=case_ids,
            text=True,
            env=env,
            cwd=ROOT,
            check=False,
        )
        failed |= completed.returncode != 0

    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
