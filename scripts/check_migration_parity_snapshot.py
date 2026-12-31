#!/usr/bin/env python3
"""Identify and verify the source-built parity snapshot in PostgreSQL."""

from __future__ import annotations

import argparse

try:
    from run_migration_parity import load_manifest, open_postgres_snapshot
    from migration_parity.pillow_fixture_adapter import (
        IMPORTER_SCHEMA,
        PROJECT_ID,
        parity_specification_digest,
    )
except ModuleNotFoundError:
    from scripts.run_migration_parity import load_manifest, open_postgres_snapshot
    from scripts.migration_parity.pillow_fixture_adapter import (
        IMPORTER_SCHEMA,
        PROJECT_ID,
        parity_specification_digest,
    )


def source_snapshot() -> tuple[dict, bytes]:
    manifest = load_manifest(input_store="postgres")
    return manifest, parity_specification_digest(manifest)


def verify_postgres_snapshot() -> tuple[str, int]:
    manifest, _digest = source_snapshot()
    store, specification_digest, _snapshot_validation = open_postgres_snapshot(manifest)
    try:
        count = store.completed_case_import_count(
            PROJECT_ID, specification_digest, IMPORTER_SCHEMA
        )
    finally:
        store.close()
    if count is None:
        raise RuntimeError(
            "PostgreSQL has no complete parity snapshot for the current generator"
        )
    return specification_digest.hex(), count


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--recipe-only",
        action="store_true",
        help="print the current source-derived snapshot identity without reading cases",
    )
    parser.add_argument(
        "--verify-postgres",
        action="store_true",
        help="require the matching immutable input snapshot in PostgreSQL",
    )
    args = parser.parse_args()
    if args.recipe_only and args.verify_postgres:
        parser.error("--recipe-only and --verify-postgres are mutually exclusive")
    if args.recipe_only:
        _manifest, digest = source_snapshot()
        print(f"source parity recipe: {digest.hex()}")
        return
    digest, count = verify_postgres_snapshot()
    print(f"PostgreSQL parity snapshot verified: {digest} ({count} cases)")


if __name__ == "__main__":
    main()
