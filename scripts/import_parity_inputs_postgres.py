"""Import immutable parity inputs into PostgreSQL without running test cases."""

from __future__ import annotations

import argparse
from collections.abc import Sequence
from pathlib import Path
import sys

from scripts import run_migration_parity as parity
from scripts.migration_parity.pillow_fixture_adapter import import_manifest
from scripts.parity_store.connection import DEFAULT_ENV_FILE, database_dsn, load_env_file
from scripts.parity_store.compact_postgres import CompactPostgresStore
from scripts.parity_store.batch_budget import bounded_case_batches
from scripts.parity_store.model import CaseRecord


class ImportPostgresStore(CompactPostgresStore):
    """Keep large input pages within PostgreSQL's wire-message limits."""

    def insert_cases(self, cases: Sequence[CaseRecord]) -> int:
        return sum(super(ImportPostgresStore, self).insert_cases(batch)
                   for batch in bounded_case_batches(cases))


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--env-file", type=Path, default=DEFAULT_ENV_FILE)
    args = parser.parse_args(argv)
    load_env_file(args.env_file)

    store = ImportPostgresStore.connect(database_dsn())
    try:
        store.migrate()
        manifest = parity.load_manifest(input_store="postgres")
        _manifest, specification_digest, summary = import_manifest(
            store, manifest
        )
    finally:
        store.close()

    print(
        f"snapshot={specification_digest.hex()} "
        f"scope={summary['import_scope']} "
        f"cases={summary['selected_cases']} "
        f"inserted={summary['new_cases']} "
        f"already-present={summary['already_imported_cases']} "
        f"documents={summary['documents']}"
    )
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, ValueError) as exc:
        print(str(exc), file=sys.stderr)
        raise SystemExit(2) from exc
