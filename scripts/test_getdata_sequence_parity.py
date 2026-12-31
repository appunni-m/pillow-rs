"""Run stored GetData workflows through the canonical PostgreSQL runner."""
# TODO(pillow-rs#3cyj): Add public workflow cases for returned-sequence
# indexing, negative indexes, slices, and exact error contracts.

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
PARITY_RUNNER = ROOT / "scripts" / "run_migration_parity.py"
CASE_IDS = (
    "PIL.Image.Image.getdata.nuanced.retained-view-mutation-and-thumbnail",
    "PIL.Image.Image.getdata.nuanced.banded-snapshot-after-source-mutation",
)


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def main() -> int:
    env = os.environ.copy()
    env.update(
        MIGRATION_TARGET_BACKEND="cpu",
        MIGRATION_STRICT_TARGET_BACKEND="1",
    )
    completed = subprocess.run(
        [sys.executable, str(PARITY_RUNNER), "--case-ids-stdin"],
        input=json.dumps(CASE_IDS, separators=(",", ":")),
        text=True,
        env=env,
        cwd=ROOT,
        check=False,
    )
    return completed.returncode


if __name__ == "__main__":
    raise SystemExit(main())
