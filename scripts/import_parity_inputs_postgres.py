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
from scripts.parity_store.payload_codec import encode_case_payload


class ImportPostgresStore(CompactPostgresStore):
    """Keep large input pages within PostgreSQL's wire-message limits."""

    # VERIFY: source=reviewed@2027-01-01; parity=n/a; benchmark=n/a
    def insert_cases(self, cases: Sequence[CaseRecord]) -> int:
        if not cases:
            return 0
        first = cases[0]
        if len(cases) > 100 or any(
            case.project_id != first.project_id
            or case.specification_digest != first.specification_digest
            for case in cases
        ):
            raise ValueError("import pages must contain at most 100 cases from one snapshot")
        rows = self.connection.execute(
            "SELECT c.case_id, c.surface_id, c.operation_id, c.verification_kind, "
            "d.source_path, d.document_sha256, c.case_digest, c.estimated_bytes, p.payload_sha256 "
            "FROM parity_case c JOIN parity_compact_document_v2 d "
            "ON d.project_id = c.project_id AND d.specification_digest = c.specification_digest "
            "AND d.document_id = c.compact_document_id "
            "JOIN parity_case_compact_payload_v2 p ON p.project_id = c.project_id "
            "AND p.specification_digest = c.specification_digest AND p.case_id = c.case_id "
            "WHERE c.project_id = %s AND c.specification_digest = %s AND c.case_id = ANY(%s)",
            (first.project_id, first.specification_digest, [case.case_id for case in cases]),
        ).fetchall()
        stored = {row[0]: row[1:] for row in rows}
        pending = []
        for case in cases:
            expected = (case.surface_id, case.operation_id, case.verification_kind,
                        case.source_document, case.source_document_digest,
                        case.case_digest, case.estimated_bytes)
            if case.case_id not in stored:
                pending.append(case)
            elif (stored[case.case_id][:-1] != expected
                  or stored[case.case_id][-1] != encode_case_payload(case)[0]):
                raise ValueError(f"case {case.case_id!r} changed under an unchanged snapshot")
        return sum(super(ImportPostgresStore, self).insert_cases(batch)
                   for batch in bounded_case_batches(pending))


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
