"""Run stored font-variant cases through the canonical PostgreSQL runner."""
# TODO(pillow-rs#3cyj): Add filesystem-free cases for source mutation and
# replacement/deletion semantics; this selector covers stored public workflows.

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
PARITY_RUNNER = ROOT / "scripts" / "run_migration_parity.py"
CASE_IDS = (
    "PIL.ImageFont.FreeTypeFont.font_variant.behavior.default",
    "PIL.ImageFont.FreeTypeFont.font_variant.nuanced.encoding-unicode-charmap",
    "PIL.ImageFont.FreeTypeFont.font_variant.nuanced.variable-font-size",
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
