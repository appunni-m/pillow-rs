"""PostgreSQL adapter for versioned compact parity inputs and outcomes."""

from __future__ import annotations

from collections.abc import Iterable, Mapping, Sequence
from contextlib import AbstractContextManager
import hashlib
from pathlib import Path
from typing import Any
import uuid

from .model import (
    AssetRecord,
    CaseRecord,
    CompactFailure,
    CompactRunSummary,
    DimensionValue,
)
from .payload_codec import decode_case_payload, encode_case_payload
from .ports import (
    CaseIndexSummary,
    MAX_CASE_BATCH_SIZE,
    MAX_CASES_PER_WINDOW,
    SnapshotValidation,
)
from .postgres import (
    PostgresStore,
    _compact_failure_fields,
    _dimension_fields,
    _dimension_value,
    _split_sql_statements,
)
from .values import compress_blob, expand_blob

_MIGRATIONS = Path(__file__).parent / "migrations_compact"
_COMPOSITE_TYPES = (
    "parity_compact_case_batch_v2",
    "parity_compact_dimension_batch_v2",
    "parity_compact_requirement_batch_v2",
    "parity_compact_profile_batch_v2",
    "parity_compact_asset_batch_v2",
)


class CompactPostgresStore:
    """Store input payloads as compressed blobs and keep selectors relational."""

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def __init__(self, catalog: PostgresStore):
        self.catalog = catalog
        self.connection = catalog.connection
        self._composite_types: dict[str, type] | None = None

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    @classmethod
    def connect(cls, dsn: str) -> "CompactPostgresStore":
        return cls(PostgresStore.connect(dsn))

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def close(self) -> None:
        self.catalog.close()

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def migrate(self) -> None:
        """Add compact storage beside legacy rows without rewriting their payloads."""

        existing = self.connection.execute(
            "SELECT to_regclass('public.parity_case') IS NOT NULL, "
            "to_regclass('public.parity_compact_store_schema_v2') IS NOT NULL"
        ).fetchone()
        if existing is None:
            raise RuntimeError("PostgreSQL returned no parity migration preflight")
        has_case_table, has_compact_schema = map(bool, existing)
        if has_case_table and not has_compact_schema:
            populated = self.connection.execute(
                "SELECT EXISTS (SELECT 1 FROM public.parity_case LIMIT 1)"
            ).fetchone()
            if populated is None:
                raise RuntimeError("PostgreSQL returned no parity case preflight")
            if populated[0]:
                raise RuntimeError(
                    "refusing to install compact parity tables beside populated "
                    "legacy cases before the 100-case storage and capacity review"
                )

        self.catalog.migrate_catalog_base()
        self._migrate_compact()

    # VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
    def _migrate_compact(self) -> None:
        paths = sorted(_MIGRATIONS.glob("[0-9][0-9][0-9][0-9]_*.sql"))
        versions = [int(path.name.split("_", 1)[0]) for path in paths]
        if not paths or versions != list(range(1, len(versions) + 1)):
            raise RuntimeError("compact parity migrations must be numbered from 0001")
        marker_exists = self.connection.execute(
            "SELECT to_regclass('parity_compact_store_schema_v2') IS NOT NULL"
        ).fetchone()[0]
        applied = (
            {
                int(version): bytes(digest)
                for version, digest in self.connection.execute(
                    "SELECT version, migration_sha256 "
                    "FROM parity_compact_store_schema_v2 ORDER BY version"
                ).fetchall()
            }
            if marker_exists
            else {}
        )
        # The compact migration only adds a nullable document key, an index,
        # compact relations, and functions. Existing parity_case/value rows
        # remain unchanged; new snapshots use the compact payload relation.
        if not marker_exists:
            self.connection.execute(
                "CREATE TABLE parity_compact_store_schema_v2 ("
                "version INTEGER PRIMARY KEY, migration_sha256 BYTEA NOT NULL "
                "CHECK (octet_length(migration_sha256) = 32), "
                "applied_at TIMESTAMPTZ NOT NULL DEFAULT now())"
            )
        unknown = sorted(set(applied) - set(versions))
        if unknown:
            raise RuntimeError(f"database has unknown compact migration versions: {unknown}")
        for version, path in zip(versions, paths, strict=True):
            sql = path.read_text(encoding="utf-8")
            digest = hashlib.sha256(sql.encode("utf-8")).digest()
            if version in applied:
                if applied[version] != digest:
                    raise RuntimeError(
                        f"compact parity migration {version} differs from its applied digest"
                    )
                continue
            if version != max(applied, default=0) + 1:
                raise RuntimeError(f"compact parity migration gap before version {version}")
            with self.connection.transaction():
                for statement in _split_sql_statements(sql):
                    self.connection.execute(statement)
                self.connection.execute(
                    "INSERT INTO parity_compact_store_schema_v2 "
                    "(version, migration_sha256) VALUES (%s, %s)",
                    (version, digest),
                )
            applied[version] = digest

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def transaction(self) -> AbstractContextManager[object]:
        return self.catalog.transaction()

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def register_project(self, project_id: str, display_name: str) -> None:
        self.catalog.register_project(project_id, display_name)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def register_specification(
        self,
        project_id: str,
        specification_digest: bytes,
        schema_id: str,
        source_ref: str,
    ) -> None:
        self.catalog.register_specification(
            project_id, specification_digest, schema_id, source_ref
        )

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def register_specification_documents(
        self,
        project_id: str,
        specification_digest: bytes,
        documents: Sequence[tuple[str, str | None, bytes]],
    ) -> None:
        self.catalog.register_specification_documents(
            project_id, specification_digest, documents
        )

    # VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
    def completed_case_import_count(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
    ) -> int | None:
        legacy_collision = self.connection.execute(
            "SELECT EXISTS (SELECT 1 FROM parity_case "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND compact_document_id IS NULL)",
            (project_id, specification_digest),
        ).fetchone()[0]
        if legacy_collision:
            raise ValueError(
                "the requested snapshot identity is already occupied by legacy "
                "case rows; use a source-derived snapshot identity that includes "
                "the compact generator version"
            )
        summary = self.connection.execute(
            "SELECT case_count, document_count FROM parity_completed_case_import "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND importer_identity = %s",
            (project_id, specification_digest, importer_identity),
        ).fetchone()
        if summary is None:
            return None
        row = self.connection.execute(
            "SELECT case_count FROM parity_compact_import_v2 "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND importer_identity = %s",
            (project_id, specification_digest, importer_identity),
        ).fetchone()
        if row is None or int(row[0]) != int(summary[0]):
            return None
        if int(summary[1]) != self.connection.execute(
            "SELECT COUNT(*) FROM parity_completed_case_import_document "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND importer_identity = %s",
            (project_id, specification_digest, importer_identity),
        ).fetchone()[0]:
            return None
        expected_rows = self.connection.execute(
            "SELECT imported.source_path, imported.document_sha256, "
            "imported.case_count, document.document_sha256 "
            "FROM parity_completed_case_import_document AS imported "
            "LEFT JOIN parity_specification_document AS document "
            "ON document.project_id = imported.project_id "
            "AND document.specification_digest = imported.specification_digest "
            "AND document.source_path = imported.source_path "
            "WHERE imported.project_id = %s AND imported.specification_digest = %s "
            "AND imported.importer_identity = %s ORDER BY imported.source_path",
            (project_id, specification_digest, importer_identity),
        ).fetchall()
        if any(
            specification_digest_value is None
            or bytes(source_digest) != bytes(specification_digest_value)
            for _path, source_digest, _case_count, specification_digest_value in expected_rows
        ):
            return None
        actual_rows = self.connection.execute(
            "SELECT document.source_path, document.document_sha256, COUNT(case_row.case_id) "
            "FROM parity_compact_document_v2 AS document "
            "JOIN parity_case AS case_row "
            "ON case_row.project_id = document.project_id "
            "AND case_row.specification_digest = document.specification_digest "
            "AND case_row.compact_document_id = document.document_id "
            "WHERE document.project_id = %s AND document.specification_digest = %s "
            "GROUP BY document.source_path, document.document_sha256 "
            "ORDER BY document.source_path",
            (project_id, specification_digest),
        ).fetchall()
        expected = {
            str(path): (bytes(digest), int(case_count))
            for path, digest, case_count, _registered_digest in expected_rows
        }
        actual = {
            str(path): (bytes(digest), int(case_count))
            for path, digest, case_count in actual_rows
        }
        if set(actual) - set(expected) or any(
            actual.get(path, (digest, 0)) != (digest, case_count)
            for path, (digest, case_count) in expected.items()
        ):
            return None
        actual_count = sum(count for _digest, count in actual.values())
        return int(summary[0]) if int(summary[0]) == actual_count else None

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def load_latest_asset_index(
        self,
        project_id: str,
        asset_kinds: Sequence[str],
        locators: Sequence[str],
    ) -> Mapping[str, bytes]:
        return self.catalog.load_latest_asset_index(project_id, asset_kinds, locators)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def load_blob_contents(self, content_sha256: Sequence[bytes]) -> Mapping[bytes, bytes]:
        return self.catalog.load_blob_contents(content_sha256)

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def store_blob_contents(self, contents: Sequence[bytes]) -> Mapping[bytes, bool]:
        return self.catalog.store_blob_contents(contents)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def summarize_case_index(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
    ) -> CaseIndexSummary:
        summary = self.catalog.summarize_case_index(
            project_id, specification_digest, importer_identity
        )
        document_rows = self.connection.execute(
            "SELECT source_path, document_sha256, case_count "
            "FROM parity_completed_case_import_document "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND importer_identity = %s ORDER BY source_path",
            (project_id, specification_digest, importer_identity),
        ).fetchall()
        return CaseIndexSummary(
            case_count=summary.case_count,
            verification_counts=summary.verification_counts,
            operation_counts=summary.operation_counts,
            requirement_counts=summary.requirement_counts,
            source_document_counts={
                str(path): int(case_count)
                for path, _digest, case_count in document_rows
            },
            source_document_digests={
                str(path): bytes(digest) for path, digest, _count in document_rows
            },
        )

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def record_completed_case_import(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
        case_count: int,
        documents: Sequence[tuple[str, bytes, int]],
    ) -> None:
        compact_count = int(
            self.connection.execute(
                "SELECT COUNT(*) FROM parity_case_compact_payload_v2 "
                "WHERE project_id = %s AND specification_digest = %s",
                (project_id, specification_digest),
            ).fetchone()[0]
        )
        if compact_count != case_count:
            raise ValueError(
                "compact payload coverage does not match the completed case count"
            )
        if case_count < 0:
            raise ValueError("completed compact case-import count cannot be negative")
        if len(documents) != len({path for path, _digest, _count in documents}):
            raise ValueError("completed compact case-import documents contain duplicates")
        if any(len(digest) != 32 or count < 0 for _path, digest, count in documents):
            raise ValueError("completed compact case-import metadata is invalid")
        if sum(count for _path, _digest, count in documents) != case_count:
            raise ValueError("compact document counts do not sum to the case count")
        registered_rows = self.connection.execute(
            "SELECT source_path, document_sha256 FROM parity_specification_document "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND source_path = ANY(%s)",
            (project_id, specification_digest, [path for path, _digest, _count in documents]),
        ).fetchall()
        registered_documents = {
            str(path): bytes(digest) for path, digest in registered_rows
        }
        if registered_documents != {
            path: digest for path, digest, _count in documents
        }:
            raise ValueError(
                "completed compact documents differ from the registered snapshot"
            )
        stored_rows = self.connection.execute(
            "SELECT document.source_path, document.document_sha256, COUNT(case_row.case_id) "
            "FROM parity_compact_document_v2 AS document "
            "JOIN parity_case AS case_row "
            "ON case_row.project_id = document.project_id "
            "AND case_row.specification_digest = document.specification_digest "
            "AND case_row.compact_document_id = document.document_id "
            "WHERE document.project_id = %s AND document.specification_digest = %s "
            "GROUP BY document.source_path, document.document_sha256 "
            "ORDER BY document.source_path",
            (project_id, specification_digest),
        ).fetchall()
        stored = {
            str(path): (bytes(digest), int(count))
            for path, digest, count in stored_rows
        }
        expected = {
            path: (digest, count) for path, digest, count in documents if count > 0
        }
        if stored != expected:
            raise ValueError(
                "compact document mappings do not match completed case coverage"
            )
        self.connection.execute(
            "INSERT INTO parity_completed_case_import "
            "(project_id, specification_digest, importer_identity, case_count, "
            "document_count, completed_at) VALUES (%s, %s, %s, %s, %s, now()) "
            "ON CONFLICT (project_id, specification_digest, importer_identity) "
            "DO UPDATE SET case_count = EXCLUDED.case_count, "
            "document_count = EXCLUDED.document_count, completed_at = now()",
            (
                project_id,
                specification_digest,
                importer_identity,
                case_count,
                len(documents),
            ),
        )
        self.connection.execute(
            "DELETE FROM parity_completed_case_import_document "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND importer_identity = %s",
            (project_id, specification_digest, importer_identity),
        )
        if documents:
            with self.connection.cursor() as cursor:
                cursor.executemany(
                    "INSERT INTO parity_completed_case_import_document "
                    "(project_id, specification_digest, importer_identity, source_path, "
                    "document_sha256, case_count) VALUES (%s, %s, %s, %s, %s, %s)",
                    [
                        (
                            project_id,
                            specification_digest,
                            importer_identity,
                            path,
                            digest,
                            count,
                        )
                        for path, digest, count in documents
                    ],
                )
        self.connection.execute(
            "INSERT INTO parity_compact_import_v2 "
            "(project_id, specification_digest, importer_identity, case_count) "
            "VALUES (%s, %s, %s, %s) "
            "ON CONFLICT (project_id, specification_digest, importer_identity) "
            "DO UPDATE SET case_count = EXCLUDED.case_count, completed_at = now()",
            (project_id, specification_digest, importer_identity, case_count),
        )

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def register_operations(
        self, project_id: str, specification_digest: bytes, operations: Iterable[tuple[str, str]]
    ) -> None:
        self.catalog.register_operations(project_id, specification_digest, operations)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def register_requirements(
        self, project_id: str, specification_digest: bytes, requirement_ids: Iterable[str]
    ) -> None:
        self.catalog.register_requirements(project_id, specification_digest, requirement_ids)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def register_operation_requirements(
        self,
        project_id: str,
        specification_digest: bytes,
        links: Iterable[tuple[str, str, str]],
    ) -> None:
        self.catalog.register_operation_requirements(project_id, specification_digest, links)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def register_target_profile(
        self,
        project_id: str,
        specification_digest: bytes,
        profile_id: str,
        target_id: str,
        attributes: Mapping[str, DimensionValue],
    ) -> None:
        self.catalog.register_target_profile(
            project_id, specification_digest, profile_id, target_id, attributes
        )

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def register_operation_support(
        self,
        project_id: str,
        specification_digest: bytes,
        surface_id: str,
        operation_id: str,
        profile_id: str,
        support_state: str,
        reason: str | None,
        dimensions: Mapping[str, DimensionValue],
    ) -> None:
        self.catalog.register_operation_support(
            project_id,
            specification_digest,
            surface_id,
            operation_id,
            profile_id,
            support_state,
            reason,
            dimensions,
        )

    # VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=n/a
    def insert_cases(self, cases: Sequence[CaseRecord]) -> int:
        if not cases:
            return 0
        if len(cases) > MAX_CASE_BATCH_SIZE:
            raise ValueError("compact case writes are limited to 100 cases")
        project_id = cases[0].project_id
        specification_digest = cases[0].specification_digest
        if any(
            case.project_id != project_id
            or case.specification_digest != specification_digest
            for case in cases
        ):
            raise ValueError("a compact batch must use one project and snapshot")
        if len({case.case_id for case in cases}) != len(cases):
            raise ValueError("compact case batch contains duplicate IDs")

        payload_rows = []
        for case in cases:
            digest, raw_length, compression, payload = encode_case_payload(case)
            payload_rows.append(
                (
                    case.case_id,
                    case.surface_id,
                    case.operation_id,
                    case.verification_kind,
                    case.source_document,
                    case.source_document_digest,
                    case.case_digest,
                    case.estimated_bytes,
                    digest,
                    raw_length,
                    compression,
                    payload,
                )
            )

        dimension_rows = []
        requirement_rows = []
        profile_rows = []
        asset_rows = []
        batch_asset_digests: set[bytes] = set()
        for case in cases:
            for name, value in case.dimensions.items():
                kind, text_value, integer_value, boolean_value = _dimension_fields(value)
                dimension_rows.append(
                    (case.case_id, name, kind, text_value, integer_value, boolean_value)
                )
            requirement_rows.extend(
                (case.case_id, requirement) for requirement in case.requirements
            )
            profile_rows.extend((case.case_id, profile) for profile in case.profiles)
            if len({asset.asset_id for asset in case.assets}) != len(case.assets):
                raise ValueError(f"case {case.case_id!r} has duplicate asset IDs")
            for asset in case.assets:
                asset_rows.append(
                    _asset_batch_row(case, asset, batch_asset_digests)
                )

        arrays = (
            payload_rows,
            dimension_rows,
            requirement_rows,
            profile_rows,
            asset_rows,
        )
        constructors = self._ensure_composite_types()
        adapted = [
            [constructors[name](*row) for row in rows]
            for name, rows in zip(_COMPOSITE_TYPES, arrays, strict=True)
        ]
        casts = ", ".join(f"%s::{name}[]" for name in _COMPOSITE_TYPES)
        row = self.connection.execute(
            "SELECT parity_insert_compact_case_batch_v2(%s, %s, " + casts + ")",
            (project_id, specification_digest, *adapted),
        ).fetchone()
        if row is None:
            raise RuntimeError("PostgreSQL returned no compact batch result")
        return int(row[0])

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def _ensure_composite_types(self) -> dict[str, type]:
        if self._composite_types is not None:
            return self._composite_types
        from psycopg.rows import dict_row
        from psycopg.types.composite import CompositeInfo, register_composite

        with self.connection.cursor(row_factory=dict_row) as cursor:
            cursor.execute(
                "SELECT type.typname AS name, type.oid, type.typarray AS array_oid, "
                "type.oid::regtype::text AS regtype, "
                "COALESCE(array_agg(attribute.attname ORDER BY attribute.attnum) "
                "FILTER (WHERE attribute.attnum IS NOT NULL), ARRAY[]::name[]) AS field_names, "
                "COALESCE(array_agg(attribute.atttypid ORDER BY attribute.attnum) "
                "FILTER (WHERE attribute.attnum IS NOT NULL), ARRAY[]::oid[]) AS field_types "
                "FROM pg_type AS type JOIN pg_namespace AS namespace "
                "ON namespace.oid = type.typnamespace LEFT JOIN pg_attribute AS attribute "
                "ON attribute.attrelid = type.typrelid AND attribute.attnum > 0 "
                "AND NOT attribute.attisdropped WHERE namespace.nspname = 'public' "
                "AND type.typname = ANY(%s) "
                "GROUP BY type.typname, type.oid, type.typarray ORDER BY type.typname",
                (list(_COMPOSITE_TYPES),),
            )
            infos = {row["name"]: CompositeInfo(**row) for row in cursor.fetchall()}
        missing = set(_COMPOSITE_TYPES) - infos.keys()
        if missing:
            raise RuntimeError(
                "PostgreSQL is missing compact batch types: " + ", ".join(sorted(missing))
            )
        self._composite_types = {}
        for name in _COMPOSITE_TYPES:
            info = infos[name]
            register_composite(info, self.connection)
            if info.python_type is None:
                raise RuntimeError(f"compact batch type {name!r} did not register")
            self._composite_types[name] = info.python_type
        return self._composite_types

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def iter_case_batches(
        self,
        project_id: str,
        specification_digest: bytes,
        *,
        maximum_cases: int = MAX_CASE_BATCH_SIZE,
        profile_id: str | None = None,
        surface_id: str | None = None,
        verification_kind: str | None = None,
        case_ids: Sequence[str] | None = None,
        case_limit: int | None = None,
        snapshot_validation: SnapshotValidation | None = None,
    ):
        for records, estimated_bytes, _has_more in self.iter_case_pages(
            project_id,
            specification_digest,
            maximum_cases=maximum_cases,
            profile_id=profile_id,
            surface_id=surface_id,
            verification_kind=verification_kind,
            case_ids=case_ids,
            case_limit=case_limit,
            snapshot_validation=snapshot_validation,
        ):
            yield records, estimated_bytes

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def iter_case_pages(
        self,
        project_id: str,
        specification_digest: bytes,
        *,
        maximum_cases: int = MAX_CASE_BATCH_SIZE,
        after_case_id: str | None = None,
        profile_id: str | None = None,
        surface_id: str | None = None,
        verification_kind: str | None = None,
        case_ids: Sequence[str] | None = None,
        case_limit: int | None = None,
        snapshot_validation: SnapshotValidation | None = None,
    ):
        if maximum_cases < MAX_CASE_BATCH_SIZE:
            raise ValueError("compact case page size is fixed at 100 cases")
        maximum_cases = min(maximum_cases, MAX_CASE_BATCH_SIZE)
        if case_limit is not None and case_limit <= 0:
            raise ValueError("case selection limit must be positive")
        if case_ids is not None and len(case_ids) != len(set(case_ids)):
            raise ValueError("explicit case selection contains duplicate IDs")
        validation = snapshot_validation

        if case_ids is not None:
            selected = sorted(
                case_id
                for case_id in case_ids
                if after_case_id is None or case_id > after_case_id
            )
            if case_limit is not None:
                selected = selected[:case_limit]
            for start in range(0, len(selected), maximum_cases):
                page_ids = selected[start : start + maximum_cases]
                records, _has_more = self._load_case_page(
                    project_id,
                    specification_digest,
                    maximum_cases=maximum_cases,
                    profile_id=profile_id,
                    surface_id=surface_id,
                    verification_kind=verification_kind,
                    case_ids=page_ids,
                    snapshot_validation=validation,
                )
                validation = None
                if {record.case_id for record in records} != set(page_ids):
                    missing = sorted(set(page_ids) - {record.case_id for record in records})
                    raise ValueError("compact PostgreSQL case selection is missing: " + ", ".join(missing))
                more = start + len(page_ids) < len(selected)
                yield records, sum(item.estimated_bytes for item in records), more
            return

        remaining = case_limit
        cursor = after_case_id
        while True:
            page_size = maximum_cases if remaining is None else min(maximum_cases, remaining)
            records, has_more = self._load_case_page(
                project_id,
                specification_digest,
                maximum_cases=page_size,
                after_case_id=cursor,
                profile_id=profile_id,
                surface_id=surface_id,
                verification_kind=verification_kind,
                snapshot_validation=validation,
            )
            validation = None
            if not records:
                break
            cursor = records[-1].case_id
            estimated_bytes = sum(item.estimated_bytes for item in records)
            yield records, estimated_bytes, has_more
            if remaining is not None:
                remaining -= len(records)
                if remaining <= 0:
                    break
            if not has_more:
                break

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def load_case_batch(
        self,
        project_id: str,
        specification_digest: bytes,
        *,
        maximum_cases: int = MAX_CASE_BATCH_SIZE,
        after_case_id: str | None = None,
        profile_id: str | None = None,
        surface_id: str | None = None,
        verification_kind: str | None = None,
        case_ids: Sequence[str] | None = None,
        snapshot_validation: SnapshotValidation | None = None,
    ) -> list[CaseRecord]:
        if case_ids is not None and len(case_ids) > MAX_CASE_BATCH_SIZE:
            raise ValueError("compact case reads are limited to 100 explicit IDs")
        if case_ids is not None and len(case_ids) != len(set(case_ids)):
            raise ValueError("compact case selection contains duplicate IDs")
        records, _has_more = self._load_case_page(
            project_id,
            specification_digest,
            maximum_cases=maximum_cases,
            after_case_id=after_case_id,
            profile_id=profile_id,
            surface_id=surface_id,
            verification_kind=verification_kind,
            case_ids=case_ids,
            snapshot_validation=snapshot_validation,
        )
        return records

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def _validate_snapshot(
        self,
        project_id: str,
        specification_digest: bytes,
        validation: SnapshotValidation,
    ) -> None:
        source_ref, manifest_digest, schema_id, importer_identity = validation
        row = self.connection.execute(
            "SELECT specification.schema_id, specification.source_ref, "
            "document.schema_id, document.document_sha256, completed.case_count, "
            "compact.case_count, case_stats.case_count, "
            "(SELECT COUNT(*) FROM parity_case_compact_payload_v2 AS payload_row "
            " WHERE payload_row.project_id = specification.project_id "
            " AND payload_row.specification_digest = specification.specification_digest), "
            "case_stats.mismatched_document_count "
            "FROM parity_specification AS specification "
            "LEFT JOIN LATERAL ("
            " SELECT COUNT(*) AS case_count, "
            " COUNT(*) FILTER (WHERE case_document.document_sha256 IS NULL "
            "   OR compact_document.document_sha256 IS DISTINCT FROM "
            "      case_document.document_sha256 "
            "   OR compact_document.document_schema IS DISTINCT FROM "
            "      case_document.schema_id "
            "   OR compact_document.document_schema IS DISTINCT FROM "
            "      'migration-parity/parity-input@3') "
            "   AS mismatched_document_count "
            " FROM parity_case AS case_row "
            " LEFT JOIN parity_compact_document_v2 AS compact_document "
            "   ON compact_document.project_id = case_row.project_id "
            "  AND compact_document.specification_digest = case_row.specification_digest "
            "  AND compact_document.document_id = case_row.compact_document_id "
            " LEFT JOIN parity_specification_document AS case_document "
            "   ON case_document.project_id = case_row.project_id "
            "  AND case_document.specification_digest = case_row.specification_digest "
            "  AND case_document.source_path = compact_document.source_path "
            " WHERE case_row.project_id = specification.project_id "
            "   AND case_row.specification_digest = specification.specification_digest "
            ") AS case_stats ON TRUE "
            "LEFT JOIN parity_specification_document AS document "
            "ON document.project_id = specification.project_id "
            "AND document.specification_digest = specification.specification_digest "
            "AND document.source_path = %s "
            "LEFT JOIN parity_completed_case_import AS completed "
            "ON completed.project_id = specification.project_id "
            "AND completed.specification_digest = specification.specification_digest "
            "AND completed.importer_identity = %s "
            "LEFT JOIN parity_compact_import_v2 AS compact "
            "ON compact.project_id = specification.project_id "
            "AND compact.specification_digest = specification.specification_digest "
            "AND compact.importer_identity = %s "
            "WHERE specification.project_id = %s "
            "AND specification.specification_digest = %s",
            (
                source_ref,
                importer_identity,
                importer_identity,
                project_id,
                specification_digest,
            ),
        ).fetchone()
        if row is None or any(value is None for value in row):
            raise ValueError("compact PostgreSQL input snapshot identity is incomplete or stale")
        if (
            row[0] != schema_id
            or row[1] != source_ref
            or row[2] != schema_id
            or bytes(row[3]) != manifest_digest
            or int(row[4]) != int(row[5])
            or int(row[4]) != int(row[6])
            or int(row[4]) != int(row[7])
            or int(row[8]) != 0
        ):
            raise ValueError("compact PostgreSQL input snapshot identity is incomplete or stale")
        completed_count = self.completed_case_import_count(
            project_id, specification_digest, importer_identity
        )
        if completed_count is None or completed_count != int(row[4]):
            raise ValueError("compact PostgreSQL document coverage is incomplete or stale")

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def _load_case_page(
        self,
        project_id: str,
        specification_digest: bytes,
        *,
        maximum_cases: int,
        after_case_id: str | None = None,
        profile_id: str | None = None,
        surface_id: str | None = None,
        verification_kind: str | None = None,
        case_ids: Sequence[str] | None = None,
        snapshot_validation: SnapshotValidation | None = None,
    ) -> tuple[list[CaseRecord], bool]:
        if not 0 < maximum_cases <= MAX_CASE_BATCH_SIZE:
            raise ValueError("compact case page size must be between 1 and 100")
        if case_ids is not None and not case_ids:
            return [], False
        if snapshot_validation is not None:
            self._validate_snapshot(project_id, specification_digest, snapshot_validation)

        from psycopg.rows import dict_row

        query = _case_page_query()
        with self.connection.cursor(row_factory=dict_row) as cursor:
            cursor.execute(
                query,
                (
                    project_id,
                    specification_digest,
                    profile_id,
                    surface_id,
                    verification_kind,
                    None if case_ids is None else list(case_ids),
                    after_case_id,
                    maximum_cases,
                ),
            )
            rows = cursor.fetchall()
        has_more = bool(rows[0]["has_more"]) if rows else False
        if len(rows) > maximum_cases:
            raise ValueError("compact database page exceeded the 100-case limit")
        records = [_case_record_from_compact_row(project_id, specification_digest, row) for row in rows]
        return records, has_more

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def record_completed_run(
        self,
        project_id: str,
        specification_digest: bytes,
        target_profile: str,
        execution_selector: str,
        selection_sha256: bytes,
        selected_count: int,
        success_count: int,
        failures: Sequence[CompactFailure],
    ) -> str:
        if not 0 < selected_count <= MAX_CASES_PER_WINDOW:
            raise ValueError("compact run windows must contain 1 to 10,000 cases")
        if len(specification_digest) != 32:
            raise ValueError("compact run requires a SHA-256 specification digest")
        if not execution_selector or len(execution_selector) > 128:
            raise ValueError("compact run requires a bounded execution selector")
        if len(selection_sha256) != 32:
            raise ValueError("compact run requires a SHA-256 case-selection digest")
        if not 0 <= success_count <= selected_count:
            raise ValueError("compact run success count is outside its selection")
        fields = [_compact_failure_fields(item) for item in failures]
        failure_ids = [item[0] for item in fields]
        if len(failure_ids) != len(set(failure_ids)) or success_count + len(failure_ids) != selected_count:
            raise ValueError("compact run counts must partition all selected cases")
        run_id = uuid.uuid4().hex
        with self.transaction():
            created = self.connection.execute(
                "SELECT parity_create_compact_run_v2(%s, %s, %s, %s, %s, %s)",
                (
                    run_id,
                    project_id,
                    specification_digest,
                    target_profile,
                    execution_selector,
                    selection_sha256,
                ),
            ).fetchone()[0]
            if not created:
                raise ValueError("PostgreSQL rejected the compact parity run identity")
            for start in range(0, len(fields), MAX_CASE_BATCH_SIZE):
                batch = fields[start : start + MAX_CASE_BATCH_SIZE]
                recorded = self.connection.execute(
                    "SELECT parity_record_compact_failure_batch_v2(%s, %s, %s, %s, %s)",
                    (
                        run_id,
                        [item[0] for item in batch],
                        [item[1] for item in batch],
                        [item[2] for item in batch],
                        [item[3] for item in batch],
                    ),
                ).fetchone()[0]
                if not recorded:
                    raise ValueError("PostgreSQL rejected a compact parity failure batch")
            finished = self.connection.execute(
                "SELECT parity_finish_compact_run_v2(%s, %s, %s)",
                (run_id, selected_count, success_count),
            ).fetchone()[0]
            if not finished:
                raise ValueError("PostgreSQL rejected compact parity run completion")
        return run_id

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def get_compact_run(self, run_id: str) -> CompactRunSummary | None:
        row = self.connection.execute(
            "SELECT project_id, specification_digest, target_profile, "
            "execution_selector, selection_sha256, success_count, "
            "(SELECT COUNT(*) FROM parity_compact_failure_v2 AS failure "
            " WHERE failure.run_id = run.run_id) "
            "FROM parity_compact_run_v2 AS run WHERE run_id = %s",
            (run_id,),
        ).fetchone()
        if row is None or row[5] is None:
            return None
        failed_count = int(row[6])
        success_count = int(row[5])
        if success_count + failed_count > MAX_CASES_PER_WINDOW:
            return None
        return CompactRunSummary(
            run_id=run_id,
            project_id=str(row[0]),
            specification_digest=bytes(row[1]),
            target_profile=str(row[2]),
            execution_selector=(None if row[3] is None else str(row[3])),
            selection_sha256=(None if row[4] is None else bytes(row[4])),
            selected_count=success_count + failed_count,
            success_count=success_count,
            failed_count=failed_count,
        )

    # VERIFY: source=reviewed@2026-12-16; parity=pass@04eea6ab325749cf8011612b09845b6f; benchmark=n/a
    def retry_snapshot_validation(
        self,
        project_id: str,
        specification_digest: bytes,
        manifest_source_ref: str,
        manifest_digest: bytes,
        schema_id: str,
        allowed_source_paths: Sequence[str],
    ) -> SnapshotValidation:
        """Resolve a completed immutable input snapshot for a recorded retry."""

        snapshot = self.connection.execute(
            "SELECT specification.schema_id, specification.source_ref, "
            "document.schema_id, document.document_sha256 "
            "FROM parity_specification AS specification "
            "LEFT JOIN parity_specification_document AS document "
            "ON document.project_id = specification.project_id "
            "AND document.specification_digest = specification.specification_digest "
            "AND document.source_path = %s "
            "WHERE specification.project_id = %s "
            "AND specification.specification_digest = %s",
            (manifest_source_ref, project_id, specification_digest),
        ).fetchone()
        if snapshot is None or any(value is None for value in snapshot):
            raise ValueError("retry run references an incomplete input snapshot")
        if (
            snapshot[0] != schema_id
            or snapshot[1] != manifest_source_ref
            or snapshot[2] != schema_id
            or bytes(snapshot[3]) != manifest_digest
        ):
            raise ValueError(
                "retry snapshot does not match the current public manifest contract"
            )

        incompatible_path = self.connection.execute(
            "SELECT source_path FROM parity_specification_document "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND source_path <> %s AND NOT (source_path = ANY(%s)) "
            "ORDER BY source_path LIMIT 1",
            (
                project_id,
                specification_digest,
                manifest_source_ref,
                list(allowed_source_paths),
            ),
        ).fetchone()
        if incompatible_path is not None:
            raise ValueError(
                "retry snapshot contains an input document outside the current "
                f"manifest: {incompatible_path[0]}"
            )

        importer = self.connection.execute(
            "SELECT completed.importer_identity "
            "FROM parity_completed_case_import AS completed "
            "JOIN parity_compact_import_v2 AS compact "
            "USING (project_id, specification_digest, importer_identity) "
            "WHERE completed.project_id = %s "
            "AND completed.specification_digest = %s "
            "ORDER BY completed.completed_at DESC LIMIT 1",
            (project_id, specification_digest),
        ).fetchone()
        if importer is None:
            raise ValueError("retry run references an unfinished input snapshot")
        return (
            manifest_source_ref,
            manifest_digest,
            schema_id,
            str(importer[0]),
        )

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def iter_compact_failure_pages(
        self,
        run_id: str,
        *,
        maximum_cases: int = MAX_CASE_BATCH_SIZE,
    ):
        if not 0 < maximum_cases <= MAX_CASE_BATCH_SIZE:
            raise ValueError("compact failure pages must contain 1 to 100 cases")
        after_case_id: str | None = None
        while True:
            rows = self.connection.execute(
                "SELECT failure.case_id, error.error_kind, error.error_message "
                "FROM parity_compact_failure_v2 AS failure "
                "JOIN parity_compact_error_v2 AS error USING (error_signature) "
                "WHERE failure.run_id = %s "
                "AND (%s::TEXT IS NULL OR failure.case_id > %s::TEXT) "
                "ORDER BY failure.case_id LIMIT %s",
                (run_id, after_case_id, after_case_id, maximum_cases),
            ).fetchall()
            if not rows:
                break
            yield tuple(
                CompactFailure(str(case_id), str(kind), str(message))
                for case_id, kind, message in rows
            )
            after_case_id = str(rows[-1][0])
            if len(rows) < maximum_cases:
                break


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _asset_batch_row(
    case: CaseRecord,
    asset: AssetRecord,
    batch_asset_digests: set[bytes],
) -> tuple[Any, ...]:
    content_digest = asset.content_sha256
    raw_length: int | None = None
    compression: str | None = None
    payload: bytes | None = None
    if asset.content is not None:
        actual_digest = hashlib.sha256(asset.content).digest()
        if content_digest is not None and content_digest != actual_digest:
            raise ValueError(f"asset {asset.asset_id!r} has an inconsistent content digest")
        content_digest = actual_digest
        if content_digest not in batch_asset_digests:
            compression, payload = compress_blob(asset.content)
            raw_length = len(asset.content)
            batch_asset_digests.add(content_digest)
    if content_digest is not None and len(content_digest) != 32:
        raise ValueError(f"asset {asset.asset_id!r} has an invalid SHA-256 digest")
    if asset.expected_sha256 is not None:
        if content_digest is None or content_digest != asset.expected_sha256:
            raise ValueError(f"asset {asset.asset_id!r} has an unexpected SHA-256 digest")
    return (
        case.case_id,
        asset.asset_id,
        asset.asset_kind,
        asset.locator,
        asset.media_type,
        asset.expected_sha256,
        content_digest,
        raw_length,
        compression,
        payload,
    )


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _case_record_from_compact_row(
    project_id: str, specification_digest: bytes, row: Mapping[str, Any]
) -> CaseRecord:
    content = decode_case_payload(
        bytes(row["payload_sha256"]),
        int(row["payload_raw_length"]),
        str(row["payload_compression"]),
        bytes(row["payload_bytes"]),
    )
    assets = _decode_compact_assets(row)
    dimensions = _decode_dimensions(row)
    requirements = tuple(str(item) for item in (row["requirements"] or []))
    profiles = tuple(str(item) for item in (row["profiles"] or []))
    return CaseRecord(
        project_id=project_id,
        specification_digest=specification_digest,
        case_id=str(row["case_id"]),
        surface_id=str(row["surface_id"]),
        operation_id=str(row["operation_id"]),
        verification_kind=str(row["verification_kind"]),
        source_document=str(row["source_document"]),
        source_document_digest=bytes(row["source_document_digest"]),
        source_ordinal=(
            None
            if row["source_ordinal"] is None
            else int(row["source_ordinal"])
        ),
        case_digest=bytes(row["case_digest"]),
        estimated_bytes=int(row["estimated_bytes"]),
        dimensions=dimensions,
        requirements=requirements,
        profiles=profiles,
        payload=content.payload,
        steps=content.steps,
        observation_selectors=content.observation_selectors,
        expected_observations=content.expected_observations,
        fault_contract=content.fault_contract,
        assets=assets,
    )


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _decode_dimensions(row: Mapping[str, Any]) -> dict[str, DimensionValue]:
    arrays = (
        row["dimension_names"] or [],
        row["dimension_kinds"] or [],
        row["dimension_texts"] or [],
        row["dimension_integers"] or [],
        row["dimension_booleans"] or [],
    )
    if len({len(items) for items in arrays}) != 1:
        raise ValueError("compact case dimension columns are misaligned")
    return {
        str(name): _dimension_value(kind, text, integer, boolean)
        for name, kind, text, integer, boolean in zip(*arrays, strict=True)
    }


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _decode_compact_assets(row: Mapping[str, Any]) -> tuple[AssetRecord, ...]:
    names = (
        "asset_ids",
        "asset_kinds",
        "asset_locators",
        "asset_media_types",
        "asset_expected_digests",
        "asset_content_digests",
        "asset_raw_lengths",
        "asset_compressions",
        "asset_payloads",
    )
    arrays = tuple(row[name] or [] for name in names)
    if len({len(items) for items in arrays}) != 1:
        raise ValueError("compact case asset columns are misaligned")
    assets = []
    for values in zip(*arrays, strict=True):
        (
            asset_id,
            kind,
            locator,
            media_type,
            expected_digest,
            content_digest,
            raw_length,
            compression,
            payload,
        ) = values
        content = None
        if content_digest is not None:
            if raw_length is None or compression is None or payload is None:
                raise ValueError("compact asset references a missing content blob")
            content = expand_blob(
                str(compression),
                bytes(payload),
                int(raw_length),
                bytes(content_digest),
            )
        assets.append(
            AssetRecord(
                asset_id=str(asset_id),
                asset_kind=str(kind),
                locator=None if locator is None else str(locator),
                media_type=None if media_type is None else str(media_type),
                expected_sha256=(None if expected_digest is None else bytes(expected_digest)),
                content=content,
                content_sha256=(None if content_digest is None else bytes(content_digest)),
            )
        )
    return tuple(assets)


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _case_page_query() -> str:
    """Build one bounded select with all case assets and selectors hydrated."""

    return """
        WITH parameters AS (
            SELECT %s::TEXT AS project_id, %s::BYTEA AS specification_digest,
                   %s::TEXT AS profile_id, %s::TEXT AS surface_id,
                   %s::TEXT AS verification_kind, %s::TEXT[] AS case_ids,
                   %s::TEXT AS after_case_id, %s::INTEGER AS page_limit
        ), matched AS MATERIALIZED (
            SELECT case_row.*
            FROM parity_case AS case_row, parameters AS p
            WHERE case_row.project_id = p.project_id
              AND case_row.specification_digest = p.specification_digest
              AND (p.after_case_id IS NULL OR case_row.case_id > p.after_case_id)
              AND (p.surface_id IS NULL OR case_row.surface_id = p.surface_id)
              AND (p.verification_kind IS NULL OR case_row.verification_kind = p.verification_kind)
              AND (p.case_ids IS NULL OR case_row.case_id = ANY(p.case_ids))
              AND (p.profile_id IS NULL OR EXISTS (
                  SELECT 1 FROM parity_case_profile AS profile_case
                  WHERE profile_case.project_id = case_row.project_id
                    AND profile_case.specification_digest = case_row.specification_digest
                    AND profile_case.case_id = case_row.case_id
                    AND profile_case.profile_id = p.profile_id
              ))
            ORDER BY case_row.case_id
            LIMIT (SELECT page_limit + 1 FROM parameters)
        ), page AS (
            SELECT matched.* FROM matched, parameters AS p
            ORDER BY matched.case_id LIMIT (SELECT page_limit FROM parameters)
        )
        SELECT case_row.case_id, case_row.surface_id, case_row.operation_id,
               case_row.verification_kind, document.source_path AS source_document,
               document.document_sha256 AS source_document_digest,
               NULL::INTEGER AS source_ordinal,
               case_row.case_digest, case_row.estimated_bytes,
               payload.sha256 AS payload_sha256,
               payload.raw_length AS payload_raw_length,
               payload.compression AS payload_compression,
               payload.payload AS payload_bytes,
               (SELECT COUNT(*) > p.page_limit FROM matched) AS has_more,
               dimensions.dimension_names, dimensions.dimension_kinds,
               dimensions.dimension_texts, dimensions.dimension_integers,
               dimensions.dimension_booleans, requirements.requirements,
               profiles.profiles, assets.asset_ids, assets.asset_kinds,
               assets.asset_locators, assets.asset_media_types,
               assets.asset_expected_digests, assets.asset_content_digests,
               assets.asset_raw_lengths, assets.asset_compressions,
               assets.asset_payloads
        FROM page AS case_row
        JOIN parity_case_compact_payload_v2 AS case_payload
          ON case_payload.project_id = case_row.project_id
         AND case_payload.specification_digest = case_row.specification_digest
         AND case_payload.case_id = case_row.case_id
        JOIN parity_compact_payload_blob_v2 AS payload
          ON payload.sha256 = case_payload.payload_sha256
        JOIN parity_compact_document_v2 AS document
          ON document.project_id = case_row.project_id
         AND document.specification_digest = case_row.specification_digest
         AND document.document_id = case_row.compact_document_id
        CROSS JOIN parameters AS p
        LEFT JOIN LATERAL (
            SELECT array_agg(d.dimension_name ORDER BY d.dimension_name)
                       AS dimension_names,
                   array_agg(d.value_kind ORDER BY d.dimension_name)
                       AS dimension_kinds,
                   array_agg(d.text_value ORDER BY d.dimension_name)
                       AS dimension_texts,
                   array_agg(d.integer_value ORDER BY d.dimension_name)
                       AS dimension_integers,
                   array_agg(d.boolean_value ORDER BY d.dimension_name)
                       AS dimension_booleans
            FROM parity_case_dimension AS d
            WHERE d.project_id = case_row.project_id
              AND d.specification_digest = case_row.specification_digest
              AND d.case_id = case_row.case_id
        ) AS dimensions ON TRUE
        LEFT JOIN LATERAL (
            SELECT array_agg(r.requirement_id ORDER BY r.requirement_id)
                       AS requirements
            FROM parity_case_requirement AS r
            WHERE r.project_id = case_row.project_id
              AND r.specification_digest = case_row.specification_digest
              AND r.case_id = case_row.case_id
        ) AS requirements ON TRUE
        LEFT JOIN LATERAL (
            SELECT array_agg(pc.profile_id ORDER BY pc.profile_id) AS profiles
            FROM parity_case_profile AS pc
            WHERE pc.project_id = case_row.project_id
              AND pc.specification_digest = case_row.specification_digest
              AND pc.case_id = case_row.case_id
        ) AS profiles ON TRUE
        LEFT JOIN LATERAL (
            SELECT array_agg(a.asset_id ORDER BY a.asset_id) AS asset_ids,
                   array_agg(a.asset_kind ORDER BY a.asset_id) AS asset_kinds,
                   array_agg(a.locator ORDER BY a.asset_id) AS asset_locators,
                   array_agg(a.media_type ORDER BY a.asset_id) AS asset_media_types,
                   array_agg(a.expected_sha256 ORDER BY a.asset_id)
                       AS asset_expected_digests,
                   array_agg(a.content_sha256 ORDER BY a.asset_id)
                       AS asset_content_digests,
                   array_agg(b.raw_length ORDER BY a.asset_id) AS asset_raw_lengths,
                   array_agg(b.compression ORDER BY a.asset_id) AS asset_compressions,
                   array_agg(b.payload ORDER BY a.asset_id) AS asset_payloads
            FROM parity_case_asset AS a
            LEFT JOIN parity_blob AS b ON b.sha256 = a.content_sha256
            WHERE a.project_id = case_row.project_id
              AND a.specification_digest = case_row.specification_digest
              AND a.case_id = case_row.case_id
        ) AS assets ON TRUE
        ORDER BY case_row.case_id
    """


