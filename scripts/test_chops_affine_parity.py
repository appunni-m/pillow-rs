#!/usr/bin/env python3
"""Run generated ImageChops offset cases through shared backend parity runners.

The PostgreSQL snapshot owns the inputs and public observations. This focused
wrapper selects matching case IDs from bounded database pages and sends them
through the standard Python, Node, and browser WASM parity runners. Results
remain transient; strict SIMD and GPU runs validate receipts in memory.
"""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
CASE_PREFIX = "PIL.ImageChops."
CASE_MARKER = ".nuanced.offset-coercion-"


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def selected_case_ids() -> list[str]:
    """Select shared ImageChops IDs from PostgreSQL in bounded pages."""

    if str(ROOT) not in sys.path:
        sys.path.insert(0, str(ROOT))
    from scripts import run_migration_parity as parity
    from scripts.migration_parity.pillow_fixture_adapter import PROJECT_ID
    from scripts.parity_store import MAX_CASE_BATCH_SIZE

    manifest = parity.load_manifest(input_store="postgres")
    store, specification_digest, snapshot_validation = parity.open_postgres_snapshot(
        manifest
    )
    selected: list[str] = []
    try:
        for records, _estimated_bytes, _has_more in store.iter_case_pages(
            PROJECT_ID,
            specification_digest,
            maximum_cases=MAX_CASE_BATCH_SIZE,
            surface_id="PIL.ImageChops",
            snapshot_validation=snapshot_validation,
        ):
            selected.extend(
                record.case_id
                for record in records
                if record.case_id.startswith(CASE_PREFIX)
                and CASE_MARKER in record.case_id
            )
    finally:
        store.close()
    return sorted(selected)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    for command in (
        ["make", "migration-parity-inputs-postgres"],
        ["make", "build-parity"],
        ["make", "build-wasm-core"],
    ):
        result = subprocess.run(command, cwd=ROOT, check=False)
        if result.returncode:
            return result.returncode

    case_ids = selected_case_ids()
    if not case_ids:
        parser.error("the PostgreSQL snapshot has no ImageChops offset cases")

    case_list = ",".join(case_ids)
    for backend in ("cpu", "simd", "gpu"):
        environment = os.environ.copy()
        environment.pop("MIGRATION_TARGET_PROFILE", None)
        environment.update(
            {
                "MIGRATION_TARGET_BACKEND": backend,
                "MIGRATION_STRICT_TARGET_BACKEND": (
                    "1" if backend in {"simd", "gpu"} else "0"
                ),
            }
        )
        command = [
            "make",
            "migration-parity-test",
            f"MIGRATION_PARITY_CASE_IDS={case_list}",
        ]
        result = subprocess.run(command, cwd=ROOT, env=environment, check=False)
        if result.returncode:
            return result.returncode

    for host in ("node", "browser"):
        command = [
            sys.executable,
            "scripts/run_migration_js_parity.py",
            "--host",
            host,
            *[argument for case_id in case_ids for argument in ("--case-id", case_id)],
        ]
        environment = os.environ.copy()
        oracle_python = ROOT / ".venv/bin/python"
        if oracle_python.is_file():
            environment.setdefault("MIGRATION_ORACLE_PYTHON", str(oracle_python))
        result = subprocess.run(
            command,
            cwd=ROOT,
            env=environment,
            check=False,
        )
        if result.returncode:
            return result.returncode
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
