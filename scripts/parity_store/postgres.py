"""Shared PostgreSQL catalog adapter for parity snapshots."""

from __future__ import annotations

from collections import defaultdict
from collections.abc import Iterable, Mapping, Sequence
from contextlib import AbstractContextManager
from datetime import datetime, timezone
import hashlib
from pathlib import Path
from typing import Any

from .model import (
    AssetRecord,
    CaseRecord,
    CaseStep,
    CompactFailure,
    DimensionValue,
    ExpectedObservation,
    FaultContract,
    ObservationSelector,
)
from .ports import (
    CaseIndexSummary,
    MAX_CASE_BATCH_SIZE,
    SnapshotValidation,
)
from .values import (
    canonical_value_digest,
    compress_blob,
    expand_blob,
    flatten_value,
    rebuild_value_tree,
)

_MIGRATIONS = Path(__file__).parent / "migrations"
# Existing stores with typed values stay blocked until the restartable
# interning backfill and hydration verification are complete. Empty stores can
# apply migration 0018, which initializes interning as ready.
_BLOCKED_MIGRATIONS = {
    18: "typed-value interning backfill and hydration verification are incomplete",
}
_CASE_BATCH_TYPES = (
    "parity_input_batch_case",
    "parity_input_batch_dimension",
    "parity_input_batch_requirement",
    "parity_input_batch_profile",
    "parity_input_batch_step",
    "parity_input_batch_selector",
    "parity_input_batch_asset",
    "parity_input_batch_blob",
    "parity_input_batch_value",
    "parity_input_batch_value_child",
)


# VERIFY: source=pending; parity=pending; benchmark=n/a
def _split_sql_statements(sql: str) -> list[str]:
    """Split migration SQL without breaking quoted or dollar-quoted bodies."""

    statements: list[str] = []
    start = 0
    index = 0
    quote: str | None = None
    dollar_tag: str | None = None
    line_comment = False
    block_depth = 0
    while index < len(sql):
        char = sql[index]
        next_char = sql[index + 1] if index + 1 < len(sql) else ""
        if line_comment:
            if char == "\n":
                line_comment = False
        elif block_depth:
            if char == "/" and next_char == "*":
                block_depth += 1
                index += 1
            elif char == "*" and next_char == "/":
                block_depth -= 1
                index += 1
        elif dollar_tag is not None:
            if sql.startswith(dollar_tag, index):
                index += len(dollar_tag) - 1
                dollar_tag = None
        elif quote is not None:
            if char == quote:
                if next_char == quote:
                    index += 1
                else:
                    quote = None
            elif char == "\\" and quote == "'":
                index += 1
        elif char == "-" and next_char == "-":
            line_comment = True
            index += 1
        elif char == "/" and next_char == "*":
            block_depth = 1
            index += 1
        elif char in {"'", '"'}:
            quote = char
        elif char == "$":
            end = sql.find("$", index + 1)
            if end >= 0:
                candidate = sql[index : end + 1]
                if candidate[1:-1].replace("_", "a").isalnum() or candidate == "$$":
                    dollar_tag = candidate
                    index = end
        elif char == ";":
            statement = sql[start:index].strip()
            if statement:
                statements.append(statement)
            start = index + 1
        index += 1
    tail = sql[start:].strip()
    if tail:
        statements.append(tail)
    return statements


class PostgresStore:
    """Shared PostgreSQL catalog adapter for immutable parity inputs."""

    # VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
    def __init__(self, connection: Any):
        self.connection = connection
        self._case_batch_composite_types: dict[str, type] | None = None
        self._submitted_blob_lengths: dict[bytes, int] = {}
        if hasattr(connection, "autocommit") and not connection.autocommit:
            try:
                connection.autocommit = True
            except Exception as exc:
                raise ValueError(
                    "PostgresStore requires an idle connection so it can manage transactions"
                ) from exc

    @classmethod
    def connect(cls, dsn: str) -> "PostgresStore":
        try:
            import psycopg
        except ModuleNotFoundError as exc:
            raise RuntimeError(
                "PostgreSQL parity storage requires requirements-parity-store.txt"
            ) from exc
        # Standalone batch functions commit as one server request. Callers use
        # transaction() explicitly only for multi-request catalog updates.
        return cls(psycopg.connect(dsn, autocommit=True))

    def close(self) -> None:
        self.connection.close()

    def transaction(self) -> AbstractContextManager[object]:
        """Expose transaction scope without leaking the connection to callers."""

        return self.connection.transaction()

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def migrate(self) -> None:
        """Apply ordered migrations, committing each ready version separately."""

        self._migrate()

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def migrate_catalog_base(self) -> None:
        """Apply only the shared catalog and v1 base through migration 0017."""

        self._migrate(max_version=17)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def _migrate(self, *, max_version: int | None = None) -> None:
        migration_files = sorted(_MIGRATIONS.glob("[0-9][0-9][0-9][0-9]_*.sql"))
        versions = [int(path.name.split("_", 1)[0]) for path in migration_files]
        if not versions or versions != list(range(1, len(versions) + 1)):
            raise RuntimeError("parity-store migrations must be numbered contiguously from 0001")
        exists = self.connection.execute(
            "SELECT to_regclass('public.parity_store_schema')"
        ).fetchone()[0]
        applied = {} if exists is None else {
            int(version): bytes(digest)
            for version, digest in self.connection.execute(
                "SELECT version, migration_sha256 FROM parity_store_schema ORDER BY version"
            ).fetchall()
        }
        unknown = sorted(set(applied) - set(versions))
        if unknown:
            raise RuntimeError(f"database has unknown parity-store migration versions: {unknown}")

        for version, path in zip(versions, migration_files, strict=True):
            if max_version is not None and version > max_version:
                break
            if version in applied:
                sql = path.read_text(encoding="utf-8")
                digest = hashlib.sha256(sql.encode("utf-8")).digest()
                if applied[version] != digest:
                    raise RuntimeError(
                        f"parity-store migration {version} does not match its applied digest"
                    )
                continue

            reason = _BLOCKED_MIGRATIONS.get(version)
            if reason is not None:
                migration_is_ready = (
                    version == 18 and not self._has_existing_typed_values()
                )
                if not migration_is_ready:
                    raise RuntimeError(
                        f"parity-store migration {version:04d} is not ready: {reason}; "
                        "earlier ready migrations were committed"
                    )

            if version != max(applied, default=0) + 1:
                raise RuntimeError(f"parity-store migration gap before version {version}")
            sql = path.read_text(encoding="utf-8")
            digest = hashlib.sha256(sql.encode("utf-8")).digest()
            with self.connection.transaction():
                for statement in _split_sql_statements(sql):
                    self.connection.execute(statement)
                self.connection.execute(
                    "INSERT INTO parity_store_schema (version, migration_sha256) VALUES (%s, %s)",
                    (version, digest),
                )
            applied[version] = digest

    # VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=n/a
    def _has_existing_typed_values(self) -> bool:
        """Keep legacy value graphs blocked; let empty stores initialize."""

        table = self.connection.execute(
            "SELECT to_regclass('public.parity_value')"
        ).fetchone()[0]
        if table is None:
            return False
        return bool(
            self.connection.execute(
                "SELECT EXISTS (SELECT 1 FROM public.parity_value LIMIT 1)"
            ).fetchone()[0]
        )

    def register_project(self, project_id: str, display_name: str) -> None:
        self.connection.execute(
            "INSERT INTO parity_project (project_id, display_name) VALUES (%s, %s) "
            "ON CONFLICT (project_id) DO UPDATE SET display_name = EXCLUDED.display_name",
            (project_id, display_name),
        )

    def register_specification(
        self,
        project_id: str,
        specification_digest: bytes,
        schema_id: str,
        source_ref: str,
    ) -> None:
        self.connection.execute(
            "INSERT INTO parity_specification "
            "(project_id, specification_digest, schema_id, source_ref) "
            "VALUES (%s, %s, %s, %s) ON CONFLICT DO NOTHING",
            (project_id, specification_digest, schema_id, source_ref),
        )
        row = self.connection.execute(
            "SELECT schema_id, source_ref FROM parity_specification "
            "WHERE project_id = %s AND specification_digest = %s",
            (project_id, specification_digest),
        ).fetchone()
        if row != (schema_id, source_ref):
            raise ValueError("specification digest is already registered with different metadata")

    def register_specification_documents(
        self,
        project_id: str,
        specification_digest: bytes,
        documents: Sequence[tuple[str, str | None, bytes]],
    ) -> None:
        rows = [
            (project_id, specification_digest, ordinal, source_path, schema_id, digest)
            for ordinal, (source_path, schema_id, digest) in enumerate(documents)
        ]
        if any(len(digest) != 32 for _project, _spec, _ordinal, _path, _schema, digest in rows):
            raise ValueError("specification source documents require SHA-256 digests")
        existing = self.connection.execute(
            "SELECT document_ordinal, source_path, schema_id, document_sha256 "
            "FROM parity_specification_document WHERE project_id = %s "
            "AND specification_digest = %s ORDER BY document_ordinal",
            (project_id, specification_digest),
        ).fetchall()
        expected = [
            (ordinal, source_path, schema_id, digest)
            for _project, _spec, ordinal, source_path, schema_id, digest in rows
        ]
        actual = [
            (int(ordinal), source_path, schema_id, bytes(digest))
            for ordinal, source_path, schema_id, digest in existing
        ]
        if actual:
            if actual != expected:
                raise ValueError("specification digest is bound to different source documents")
            return
        if rows:
            self._executemany(
                "INSERT INTO parity_specification_document "
                "(project_id, specification_digest, document_ordinal, source_path, schema_id, document_sha256) "
                "VALUES (%s, %s, %s, %s, %s, %s)",
                rows,
            )

    def completed_case_import_count(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
    ) -> int | None:
        row = self.connection.execute(
            "SELECT case_count, document_count FROM parity_completed_case_import "
            "WHERE project_id = %s AND specification_digest = %s "
            "AND importer_identity = %s",
            (project_id, specification_digest, importer_identity),
        ).fetchone()
        if row is None:
            return None
        recorded_count = int(row[0])
        recorded_document_count = int(row[1])
        expected_rows = self.connection.execute(
            "SELECT d.source_path, d.document_sha256, d.case_count, s.document_sha256 "
            "FROM parity_completed_case_import_document AS d "
            "LEFT JOIN parity_specification_document AS s "
            "ON s.project_id = d.project_id "
            "AND s.specification_digest = d.specification_digest "
            "AND s.source_path = d.source_path "
            "WHERE d.project_id = %s AND d.specification_digest = %s "
            "AND d.importer_identity = %s ORDER BY d.source_path",
            (project_id, specification_digest, importer_identity),
        ).fetchall()
        if len(expected_rows) != recorded_document_count:
            return None
        if any(
            spec_digest is None or bytes(document_digest) != bytes(spec_digest)
            for _path, document_digest, _count, spec_digest in expected_rows
        ):
            return None
        actual_rows = self.connection.execute(
            "SELECT source_document, source_document_digest, COUNT(*) "
            "FROM parity_case WHERE project_id = %s AND specification_digest = %s "
            "GROUP BY source_document, source_document_digest ORDER BY source_document",
            (project_id, specification_digest),
        ).fetchall()
        if len(actual_rows) != len({str(row[0]) for row in actual_rows}):
            return None
        expected = {
            str(path): (bytes(digest), int(count))
            for path, digest, count, _spec_digest in expected_rows
        }
        actual = {
            str(path): (bytes(digest), int(count))
            for path, digest, count in actual_rows
        }
        if set(actual) - set(expected):
            return None
        for path, (digest, count) in expected.items():
            if actual.get(path, (digest, 0)) != (digest, count):
                return None
        actual_count = sum(count for _digest, count in actual.values())
        return recorded_count if recorded_count == actual_count else None

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def load_latest_asset_index(
        self,
        project_id: str,
        asset_kinds: Sequence[str],
        locators: Sequence[str],
    ) -> dict[str, bytes]:
        """Resolve one bounded page of locators in the latest completed snapshot."""

        if not asset_kinds or not locators:
            return {}
        if len(locators) > MAX_CASE_BATCH_SIZE:
            raise ValueError("asset locator lookups are limited to 100 entries")
        if len(locators) != len(set(locators)):
            raise ValueError("asset locator lookup contains duplicates")
        rows = self.connection.execute(
            "WITH latest_snapshot AS MATERIALIZED ("
            " SELECT specification_digest FROM parity_completed_case_import "
            " WHERE project_id = %s "
            " ORDER BY completed_at DESC, specification_digest DESC LIMIT 1"
            "), assets AS MATERIALIZED ("
            " SELECT DISTINCT asset.locator, asset.content_sha256 "
            " FROM parity_case_asset AS asset "
            " JOIN latest_snapshot AS latest "
            " ON latest.specification_digest = asset.specification_digest "
            " WHERE asset.project_id = %s AND asset.asset_kind = ANY(%s) "
            " AND asset.locator = ANY(%s) AND asset.content_sha256 IS NOT NULL"
            ") "
            "SELECT assets.locator, assets.content_sha256 FROM assets "
            "ORDER BY assets.locator, assets.content_sha256",
            (project_id, project_id, list(asset_kinds), list(locators)),
        ).fetchall()
        catalog: dict[str, bytes] = {}
        digests: dict[str, bytes] = {}
        for locator_value, digest_value in rows:
            locator = str(locator_value)
            digest = bytes(digest_value)
            prior_digest = digests.setdefault(locator, digest)
            if prior_digest != digest:
                raise ValueError(
                    f"latest input snapshot has conflicting assets for {locator!r}"
                )
            catalog[locator] = digest
        return catalog

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def load_blob_contents(
        self, content_sha256: Sequence[bytes]
    ) -> dict[bytes, bytes]:
        """Hydrate at most 100 requested content-addressed blobs in one query."""

        if not content_sha256:
            return {}
        if len(content_sha256) > MAX_CASE_BATCH_SIZE:
            raise ValueError("blob content lookups are limited to 100 entries")
        if len(content_sha256) != len(set(content_sha256)):
            raise ValueError("blob content lookup contains duplicate digests")
        rows = self.connection.execute(
            "SELECT sha256, raw_length, compression, payload FROM parity_blob "
            "WHERE sha256 = ANY(%s) ORDER BY sha256",
            (list(content_sha256),),
        ).fetchall()
        contents = {
            bytes(digest): expand_blob(
                str(compression), bytes(payload), int(raw_length), bytes(digest)
            )
            for digest, raw_length, compression, payload in rows
        }
        missing = set(content_sha256) - contents.keys()
        if missing:
            raise KeyError(", ".join(digest.hex() for digest in sorted(missing)))
        return contents

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def store_blob_contents(
        self, contents: Sequence[bytes]
    ) -> dict[bytes, bool]:
        """Store and verify up to 100 unique blobs without adding case rows."""

        if len(contents) > MAX_CASE_BATCH_SIZE:
            raise ValueError("blob writes are limited to 100 entries")
        unique: dict[bytes, bytes] = {}
        for raw in contents:
            digest = hashlib.sha256(raw).digest()
            previous = unique.setdefault(digest, raw)
            if previous != raw:
                raise ValueError("SHA-256 collision with different blob contents")
        if not unique:
            return {}

        digests = tuple(unique)
        encoded = [compress_blob(unique[digest]) for digest in digests]
        with self.connection.transaction():
            rows = self.connection.execute(
                "INSERT INTO parity_blob (sha256, raw_length, compression, payload) "
                "SELECT * FROM unnest(%s::bytea[], %s::bigint[], %s::text[], %s::bytea[]) "
                "AS incoming(sha256, raw_length, compression, payload) "
                "ON CONFLICT (sha256) DO NOTHING RETURNING sha256",
                (
                    list(digests),
                    [len(unique[digest]) for digest in digests],
                    [codec for codec, _payload in encoded],
                    [payload for _codec, payload in encoded],
                ),
            ).fetchall()
            inserted = {bytes(row[0]) for row in rows}
            stored = self.load_blob_contents(digests)
            for digest, raw in unique.items():
                if stored[digest] != raw:
                    raise ValueError("stored content-addressed blob differs from its input")
        return {digest: digest in inserted for digest in digests}

    def summarize_case_index(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
    ) -> CaseIndexSummary:
        """Return indexed counts without loading any case payloads."""

        parameters = (project_id, specification_digest)
        verification_counts = {
            str(kind): int(count)
            for kind, count in self.connection.execute(
                "SELECT verification_kind, COUNT(*) FROM parity_case "
                "WHERE project_id = %s AND specification_digest = %s "
                "GROUP BY verification_kind",
                parameters,
            ).fetchall()
        }
        operation_counts = {
            (str(profile), str(surface), str(operation), str(kind)): int(count)
            for profile, surface, operation, kind, count in self.connection.execute(
                "SELECT case_profile.profile_id, case_row.surface_id, "
                "case_row.operation_id, case_row.verification_kind, COUNT(*) "
                "FROM parity_case AS case_row "
                "JOIN parity_case_profile AS case_profile "
                "USING (project_id, specification_digest, case_id) "
                "WHERE case_row.project_id = %s "
                "AND case_row.specification_digest = %s "
                "GROUP BY case_profile.profile_id, case_row.surface_id, "
                "case_row.operation_id, case_row.verification_kind",
                parameters,
            ).fetchall()
        }
        requirement_counts = {
            (str(profile), str(kind), str(requirement)): int(count)
            for profile, kind, requirement, count in self.connection.execute(
                "SELECT case_profile.profile_id, case_row.verification_kind, "
                "case_requirement.requirement_id, COUNT(*) "
                "FROM parity_case AS case_row "
                "JOIN parity_case_profile AS case_profile "
                "USING (project_id, specification_digest, case_id) "
                "JOIN parity_case_requirement AS case_requirement "
                "USING (project_id, specification_digest, case_id) "
                "WHERE case_row.project_id = %s "
                "AND case_row.specification_digest = %s "
                "GROUP BY case_profile.profile_id, case_row.verification_kind, "
                "case_requirement.requirement_id",
                parameters,
            ).fetchall()
        }
        source_document_counts = {
            str(document): int(count)
            for document, count in self.connection.execute(
                "SELECT source_document, COUNT(*) FROM parity_case "
                "WHERE project_id = %s AND specification_digest = %s "
                "GROUP BY source_document",
                parameters,
            ).fetchall()
        }
        source_document_digests = {
            str(document): bytes(digest)
            for document, digest in self.connection.execute(
                "SELECT source_path, document_sha256 "
                "FROM parity_completed_case_import_document "
                "WHERE project_id = %s AND specification_digest = %s "
                "AND importer_identity = %s",
                (project_id, specification_digest, importer_identity),
            ).fetchall()
        }
        return CaseIndexSummary(
            case_count=sum(verification_counts.values()),
            verification_counts=verification_counts,
            operation_counts=operation_counts,
            requirement_counts=requirement_counts,
            source_document_counts=source_document_counts,
            source_document_digests=source_document_digests,
        )

    def record_completed_case_import(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
        case_count: int,
        documents: Sequence[tuple[str, bytes, int]],
    ) -> None:
        if case_count < 0:
            raise ValueError("completed case-import count cannot be negative")
        if len(documents) != len({path for path, _digest, _count in documents}):
            raise ValueError("completed case-import documents contain duplicate paths")
        if any(len(digest) != 32 or count < 0 for _path, digest, count in documents):
            raise ValueError("completed case-import document metadata is invalid")
        if sum(count for _path, _digest, count in documents) != case_count:
            raise ValueError("completed case-import document counts do not sum to total")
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
                "completed case-import documents differ from the registered snapshot"
            )
        stored_rows = self.connection.execute(
            "SELECT source_document, source_document_digest, COUNT(*) "
            "FROM parity_case WHERE project_id = %s AND specification_digest = %s "
            "GROUP BY source_document, source_document_digest ORDER BY source_document",
            (project_id, specification_digest),
        ).fetchall()
        if len(stored_rows) != len({str(row[0]) for row in stored_rows}):
            raise ValueError("stored case rows mix source digests for one document")
        stored = {
            str(path): (bytes(digest), int(count))
            for path, digest, count in stored_rows
        }
        expected = {
            path: (digest, count) for path, digest, count in documents if count > 0
        }
        if stored != expected:
            raise ValueError(
                "completed case-import documents do not match stored source coverage"
            )
        self.connection.execute(
            "INSERT INTO parity_completed_case_import "
            "(project_id, specification_digest, importer_identity, case_count, "
            "document_count, completed_at) VALUES (%s, %s, %s, %s, %s, %s) "
            "ON CONFLICT (project_id, specification_digest, importer_identity) "
            "DO UPDATE SET case_count = EXCLUDED.case_count, "
            "document_count = EXCLUDED.document_count, "
            "completed_at = EXCLUDED.completed_at",
            (
                project_id,
                specification_digest,
                importer_identity,
                case_count,
                len(documents),
                datetime.now(timezone.utc),
            ),
        )
        self.connection.execute(
            "DELETE FROM parity_completed_case_import_document WHERE project_id = %s "
            "AND specification_digest = %s AND importer_identity = %s",
            (project_id, specification_digest, importer_identity),
        )
        if documents:
            self._executemany(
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

    def register_operations(
        self,
        project_id: str,
        specification_digest: bytes,
        operations: Iterable[tuple[str, str]],
    ) -> None:
        rows = [
            (project_id, specification_digest, surface_id, operation_id)
            for surface_id, operation_id in operations
        ]
        if rows:
            self._executemany(
                "INSERT INTO parity_operation "
                "(project_id, specification_digest, surface_id, operation_id) "
                "VALUES (%s, %s, %s, %s) ON CONFLICT DO NOTHING",
                rows,
            )

    def register_requirements(
        self, project_id: str, specification_digest: bytes, requirement_ids: Iterable[str]
    ) -> None:
        rows = [(project_id, specification_digest, item) for item in requirement_ids]
        if rows:
            self._executemany(
                "INSERT INTO parity_requirement "
                "(project_id, specification_digest, requirement_id) "
                "VALUES (%s, %s, %s) ON CONFLICT DO NOTHING",
                rows,
            )

    def register_operation_requirements(
        self,
        project_id: str,
        specification_digest: bytes,
        links: Iterable[tuple[str, str, str]],
    ) -> None:
        rows = [
            (project_id, specification_digest, surface, operation, requirement)
            for surface, operation, requirement in links
        ]
        if rows:
            self._executemany(
                "INSERT INTO parity_operation_requirement "
                "(project_id, specification_digest, surface_id, operation_id, requirement_id) "
                "VALUES (%s, %s, %s, %s, %s) ON CONFLICT DO NOTHING",
                rows,
            )

    def register_target_profile(
        self,
        project_id: str,
        specification_digest: bytes,
        profile_id: str,
        target_id: str,
        attributes: Mapping[str, DimensionValue],
    ) -> None:
        self.connection.execute(
            "INSERT INTO parity_target (project_id, specification_digest, target_id, display_name, runtime) "
            "VALUES (%s, %s, %s, %s, %s) ON CONFLICT DO NOTHING",
            (project_id, specification_digest, target_id, target_id, "project-declared"),
        )
        self.connection.execute(
            "INSERT INTO parity_target_profile "
            "(project_id, specification_digest, profile_id, target_id) VALUES (%s, %s, %s, %s) "
            "ON CONFLICT DO NOTHING",
            (project_id, specification_digest, profile_id, target_id),
        )
        rows = [
            _dimension_row(project_id, specification_digest, profile_id, key, value)
            for key, value in attributes.items()
        ]
        if rows:
            self._executemany(
                "INSERT INTO parity_profile_attribute "
                "(project_id, specification_digest, profile_id, attribute_name, value_kind, "
                "text_value, integer_value, boolean_value) "
                "VALUES (%s, %s, %s, %s, %s, %s, %s, %s) ON CONFLICT DO NOTHING",
                rows,
            )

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
        support_digest = _stable_digest(
            {"dimensions": dict(dimensions), "state": support_state, "reason": reason}
        )
        self.connection.execute(
            "INSERT INTO parity_operation_support "
            "(support_digest, project_id, specification_digest, surface_id, operation_id, profile_id, support_state, reason) "
            "VALUES (%s, %s, %s, %s, %s, %s, %s, %s) ON CONFLICT DO NOTHING",
            (
                support_digest,
                project_id,
                specification_digest,
                surface_id,
                operation_id,
                profile_id,
                support_state,
                reason,
            ),
        )
        support_id = self.connection.execute(
            "SELECT support_id FROM parity_operation_support WHERE project_id = %s "
            "AND specification_digest = %s AND surface_id = %s AND operation_id = %s "
            "AND profile_id = %s AND support_digest = %s",
            (project_id, specification_digest, surface_id, operation_id, profile_id, support_digest),
        ).fetchone()[0]
        rows = [
            _support_dimension_row(support_id, name, value)
            for name, value in dimensions.items()
        ]
        if rows:
            self._executemany(
                "INSERT INTO parity_support_dimension "
                "(support_id, dimension_name, value_kind, text_value, integer_value, boolean_value) "
                "VALUES (%s, %s, %s, %s, %s, %s) ON CONFLICT DO NOTHING",
                rows,
            )

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def insert_cases(self, cases: Sequence[CaseRecord]) -> int:
        if not cases:
            return 0
        if len(cases) > MAX_CASE_BATCH_SIZE:
            raise ValueError(
                f"case write batch exceeds the {MAX_CASE_BATCH_SIZE}-case limit"
            )
        project_id = cases[0].project_id
        specification_digest = cases[0].specification_digest
        if any(
            case.project_id != project_id or case.specification_digest != specification_digest
            for case in cases
        ):
            raise ValueError("a case import batch must use one project and specification")
        if len({case.case_id for case in cases}) != len(cases):
            raise ValueError("case write batch contains duplicate IDs")
        if any(case.source_ordinal is None for case in cases):
            raise ValueError("legacy case writes require a source ordinal")

        case_rows = [
            (
                case.case_id,
                case.surface_id,
                case.operation_id,
                case.verification_kind,
                case.source_document,
                case.source_document_digest,
                case.source_ordinal,
                case.case_digest,
                case.estimated_bytes,
            )
            for case in cases
        ]
        dimension_rows = [
            _case_dimension_row(case, name, value)[2:]
            for case in cases
            for name, value in case.dimensions.items()
        ]
        requirement_rows = [
            (case.case_id, requirement)
            for case in cases
            for requirement in case.requirements
        ]
        profile_rows = [
            (case.case_id, profile)
            for case in cases
            for profile in case.profiles
        ]
        step_rows = [
            (
                case.case_id,
                ordinal,
                step.step_id,
                step.surface_id,
                step.operation_id,
                step.receiver_step_id,
            )
            for case in cases
            for ordinal, step in enumerate(case.steps)
        ]
        selector_rows = [
            (case.case_id, ordinal, selector.step_id, selector.field_path)
            for case in cases
            for ordinal, selector in enumerate(case.observation_selectors)
        ]

        value_rows: list[tuple[Any, ...]] = []
        child_rows: list[tuple[Any, ...]] = []
        blob_rows: dict[bytes, tuple[int, str, bytes]] = {}
        asset_rows: list[tuple[Any, ...]] = []
        next_local_id = 0

        def add_blob(raw: bytes) -> bytes:
            digest = hashlib.sha256(raw).digest()
            codec, payload = compress_blob(raw)
            previous = blob_rows.get(digest)
            current = (len(raw), codec, payload)
            if previous is not None and previous[0] != current[0]:
                raise ValueError("SHA-256 collision with different binary lengths")
            blob_rows[digest] = current
            return digest

        def add_value_tree(
            case: CaseRecord,
            value: Any,
            *,
            slot_kind: str,
            slot_index: int | None = None,
            slot_name: str | None = None,
            slot_step_id: str | None = None,
            fault_contract_id: str | None = None,
            fault_injection_point: str | None = None,
        ) -> None:
            nonlocal next_local_id
            tree = flatten_value(value)
            base = next_local_id
            next_local_id += len(tree.nodes)
            for node in tree.nodes:
                node_blob = node.blob_sha256
                if node.blob_raw is not None:
                    node_blob = add_blob(node.blob_raw)
                is_root = node.local_id == tree.root_local_id
                value_rows.append(
                    (
                        base + node.local_id,
                        case.case_id,
                        slot_kind if is_root else None,
                        slot_index if is_root else None,
                        slot_name if is_root else None,
                        slot_step_id if is_root else None,
                        fault_contract_id if is_root else None,
                        fault_injection_point if is_root else None,
                        node.kind,
                        None
                        if node.text_value is None
                        else node.text_value.encode("utf-8", "surrogatepass"),
                        node.integer_value,
                        node.boolean_value,
                        node.float64_bits,
                        node_blob,
                        node.reference_id,
                        node.numeric_array_dtype,
                        None
                        if node.numeric_array_shape is None
                        else list(node.numeric_array_shape),
                        node.value_digest,
                    )
                )
            for child in tree.children:
                child_rows.append(
                    (
                        base + child.parent_local_id,
                        child.child_ordinal,
                        None
                        if child.object_key is None
                        else child.object_key.encode("utf-8", "surrogatepass"),
                        base + child.child_local_id,
                    )
                )

        for case in cases:
            add_value_tree(case, case.payload, slot_kind="payload")
            for step_ordinal, step in enumerate(case.steps):
                for argument_name, value in step.arguments.items():
                    add_value_tree(
                        case,
                        value,
                        slot_kind="argument",
                        slot_index=step_ordinal,
                        slot_name=argument_name,
                    )
            for observation_ordinal, observation in enumerate(
                case.expected_observations
            ):
                add_value_tree(
                    case,
                    observation.value,
                    slot_kind="expected",
                    slot_index=observation_ordinal,
                    slot_step_id=observation.step_id,
                )
            if case.fault_contract is not None:
                add_value_tree(
                    case,
                    case.fault_contract.fault_value,
                    slot_kind="fault",
                    fault_contract_id=case.fault_contract.contract_id,
                    fault_injection_point=case.fault_contract.injection_point,
                )
            if len({asset.asset_id for asset in case.assets}) != len(case.assets):
                raise ValueError(f"case {case.case_id} has duplicate asset IDs")
            for asset in case.assets:
                content_digest = asset.content_sha256
                if asset.content is not None:
                    actual_digest = add_blob(asset.content)
                    if (
                        content_digest is not None
                        and content_digest != actual_digest
                    ):
                        raise ValueError(
                            f"asset {asset.asset_id} has inconsistent content digest"
                        )
                    content_digest = actual_digest
                if content_digest is not None and len(content_digest) != 32:
                    raise ValueError(
                        f"asset {asset.asset_id} has an invalid SHA-256 digest"
                    )
                if asset.expected_sha256 is not None:
                    if content_digest is None:
                        raise ValueError(
                            f"asset {asset.asset_id} declares a SHA-256 digest "
                            "without a resolved content digest"
                        )
                    if content_digest != asset.expected_sha256:
                        raise ValueError(
                            f"asset {asset.asset_id} has an unexpected SHA-256 digest"
                        )
                asset_rows.append(
                    (
                        case.case_id,
                        asset.asset_id,
                        asset.asset_kind,
                        asset.locator,
                        asset.media_type,
                        asset.expected_sha256,
                        content_digest,
                    )
                )

        for digest, (raw_length, _codec, _payload) in blob_rows.items():
            prior_length = self._submitted_blob_lengths.get(digest)
            if prior_length is not None and prior_length != raw_length:
                raise ValueError("SHA-256 collision with different binary lengths")
        new_blob_rows = {
            digest: values
            for digest, values in blob_rows.items()
            if digest not in self._submitted_blob_lengths
        }

        composite_rows = (
            case_rows,
            dimension_rows,
            requirement_rows,
            profile_rows,
            step_rows,
            selector_rows,
            asset_rows,
            [(digest, *row) for digest, row in sorted(new_blob_rows.items())],
            value_rows,
            child_rows,
        )
        type_names = _CASE_BATCH_TYPES
        constructors = self._ensure_case_batch_composite_types()
        adapted_rows = [
            [constructors[type_name](*row) for row in rows]
            for type_name, rows in zip(type_names, composite_rows, strict=True)
        ]
        array_casts = ", ".join(f"%s::{name}[]" for name in type_names)
        result = self.connection.execute(
            "SELECT parity_insert_case_batch_interned(%s, %s, "
            + array_casts
            + ")",
            (project_id, specification_digest, *adapted_rows),
        ).fetchone()
        if result is None:
            raise RuntimeError("PostgreSQL returned no result for a case batch write")
        self._submitted_blob_lengths.update(
            (digest, values[0]) for digest, values in blob_rows.items()
        )
        return int(result[0])

    # VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
    def _ensure_case_batch_composite_types(self) -> dict[str, type]:
        if self._case_batch_composite_types is None:
            from psycopg.rows import dict_row
            from psycopg.types.composite import CompositeInfo, register_composite

            with self.connection.cursor(row_factory=dict_row) as cursor:
                cursor.execute(
                    "SELECT type.typname AS name, type.oid, type.typarray AS array_oid, "
                    "type.oid::regtype::text AS regtype, "
                    "COALESCE(array_agg(attribute.attname ORDER BY attribute.attnum) "
                    "FILTER (WHERE attribute.attnum IS NOT NULL), ARRAY[]::name[]) "
                    "AS field_names, "
                    "COALESCE(array_agg(attribute.atttypid ORDER BY attribute.attnum) "
                    "FILTER (WHERE attribute.attnum IS NOT NULL), ARRAY[]::oid[]) "
                    "AS field_types "
                    "FROM pg_type AS type "
                    "JOIN pg_namespace AS namespace ON namespace.oid = type.typnamespace "
                    "LEFT JOIN pg_attribute AS attribute "
                    "ON attribute.attrelid = type.typrelid "
                    "AND attribute.attnum > 0 AND NOT attribute.attisdropped "
                    "WHERE namespace.nspname = current_schema() "
                    "AND type.typname = ANY(%s) "
                    "GROUP BY type.typname, type.oid, type.typarray "
                    "ORDER BY type.typname",
                    (list(_CASE_BATCH_TYPES),),
                )
                info_rows = cursor.fetchall()
            infos = {
                row["name"]: CompositeInfo(**row)
                for row in info_rows
            }
            missing = set(_CASE_BATCH_TYPES) - infos.keys()
            if missing:
                raise RuntimeError(
                    "PostgreSQL is missing parity batch types: "
                    + ", ".join(sorted(missing))
                )
            self._case_batch_composite_types = {}
            for name in _CASE_BATCH_TYPES:
                info = infos[name]
                register_composite(info, self.connection)
                if info.python_type is None:
                    raise RuntimeError(
                        f"PostgreSQL batch type {name!r} did not register"
                    )
                self._case_batch_composite_types[name] = info.python_type
        return self._case_batch_composite_types

    # VERIFY: source=pending; parity=pending; benchmark=pending
    def iter_case_batches(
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
        for records, estimated_bytes, _has_more in self.iter_case_pages(
            project_id,
            specification_digest,
            maximum_cases=maximum_cases,
            after_case_id=after_case_id,
            profile_id=profile_id,
            surface_id=surface_id,
            verification_kind=verification_kind,
            case_ids=case_ids,
            case_limit=case_limit,
            snapshot_validation=snapshot_validation,
        ):
            yield records, estimated_bytes

    # VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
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
        """Yield one typed page and whether more selected cases remain."""

        if maximum_cases < MAX_CASE_BATCH_SIZE:
            raise ValueError(
                f"case page size is fixed at {MAX_CASE_BATCH_SIZE} cases"
            )
        maximum_cases = min(maximum_cases, MAX_CASE_BATCH_SIZE)
        if case_limit is not None and case_limit <= 0:
            raise ValueError("case selection limit must be positive")
        if case_ids is not None and len(case_ids) != len(set(case_ids)):
            raise ValueError("explicit case selection contains duplicate IDs")
        if case_ids is not None:
            selected_ids = sorted(
                case_id
                for case_id in case_ids
                if after_case_id is None or case_id > after_case_id
            )
            if case_limit is not None:
                selected_ids = selected_ids[:case_limit]
            validate_next_batch = snapshot_validation
            for start in range(0, len(selected_ids), maximum_cases):
                page_ids = selected_ids[start : start + maximum_cases]
                records = self.load_case_batch(
                    project_id,
                    specification_digest,
                    maximum_cases=maximum_cases,
                    profile_id=profile_id,
                    surface_id=surface_id,
                    verification_kind=verification_kind,
                    case_ids=page_ids,
                    snapshot_validation=validate_next_batch,
                )
                validate_next_batch = None
                has_more = start + len(page_ids) < len(selected_ids)
                yield records, sum(record.estimated_bytes for record in records), has_more
                del records
            return
        last_fetched = "" if after_case_id is None else after_case_id
        validate_next_batch = snapshot_validation
        remaining = case_limit
        while True:
            records, has_more = self._load_case_batch_page(
                project_id,
                specification_digest,
                maximum_cases=(
                    maximum_cases
                    if remaining is None
                    else min(maximum_cases, remaining)
                ),
                after_case_id=last_fetched,
                profile_id=profile_id,
                surface_id=surface_id,
                verification_kind=verification_kind,
                snapshot_validation=validate_next_batch,
            )
            validate_next_batch = None
            if not records:
                break
            last_fetched = records[-1].case_id
            estimated_bytes = sum(record.estimated_bytes for record in records)
            page_count = len(records)
            yield records, estimated_bytes, has_more
            del records
            if remaining is not None:
                remaining -= page_count
                if remaining == 0:
                    break
            if not has_more:
                break

    # VERIFY: source=pending; parity=pending; benchmark=n/a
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
        records, _has_more = self._load_case_batch_page(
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

    # VERIFY: source=pending; parity=pending; benchmark=pending
    def _load_case_batch_page(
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
    ) -> tuple[list[CaseRecord], bool]:
        if maximum_cases <= 0:
            raise ValueError("case batch limit must be positive")
        maximum_cases = min(maximum_cases, MAX_CASE_BATCH_SIZE)
        if case_ids is not None:
            if len(case_ids) != len(set(case_ids)):
                raise ValueError("database batch request contains duplicate case IDs")
            if not case_ids:
                return [], False
        rows = self.connection.execute(
            "SELECT * FROM parity_load_surface_case_batch_kind(%s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s, %s)",
            (
                project_id,
                specification_digest,
                after_case_id,
                profile_id,
                surface_id,
                verification_kind,
                None if case_ids is None else list(case_ids),
                maximum_cases,
                snapshot_validation is not None,
                None if snapshot_validation is None else snapshot_validation[0],
                None if snapshot_validation is None else snapshot_validation[1],
                None if snapshot_validation is None else snapshot_validation[2],
                None if snapshot_validation is None else snapshot_validation[3],
            ),
        ).fetchall()
        page_rows = [row for row in rows if row[0] == "page"]
        if len(page_rows) != 1:
            raise ValueError("database case batch omitted its page boundary")
        has_more = bool(page_rows[0][19])
        case_rows = [row for row in rows if row[0] != "page"]
        records = _case_records_from_batch_rows(
            project_id, specification_digest, case_rows
        )
        if len(records) > maximum_cases:
            raise ValueError("database case batch exceeded its requested case limit")
        if (
            case_ids is not None
            and len(case_ids) <= maximum_cases
            and {record.case_id for record in records} != set(case_ids)
        ):
            raise ValueError("database batch contains unknown case IDs")
        return records, has_more

    # VERIFY: source=pending; parity=pending; benchmark=pending
    def _executemany(self, query: str, rows: Sequence[tuple[Any, ...]]) -> None:
        if not rows:
            return
        with self.connection.cursor() as cursor:
            cursor.executemany(query, rows)


def _dimension_fields(
    value: DimensionValue,
) -> tuple[str, bytes | None, int | None, bool | None]:
    if isinstance(value, bool):
        return "boolean", None, None, value
    if isinstance(value, int):
        return "integer", None, value, None
    if isinstance(value, str):
        return "text", value.encode("utf-8", "surrogatepass"), None, None
    raise TypeError(f"unsupported dimension value: {type(value).__name__}")


def _dimension_row(
    project_id: str,
    specification_digest: bytes,
    profile_id: str,
    name: str,
    value: DimensionValue,
) -> tuple[Any, ...]:
    kind, text_value, integer_value, boolean_value = _dimension_fields(value)
    return (
        project_id,
        specification_digest,
        profile_id,
        name,
        kind,
        text_value,
        integer_value,
        boolean_value,
    )


def _case_dimension_row(
    case: CaseRecord, name: str, value: DimensionValue
) -> tuple[Any, ...]:
    kind, text_value, integer_value, boolean_value = _dimension_fields(value)
    return (
        case.project_id,
        case.specification_digest,
        case.case_id,
        name,
        kind,
        text_value,
        integer_value,
        boolean_value,
    )


def _support_dimension_row(
    support_id: int, name: str, value: DimensionValue
) -> tuple[Any, ...]:
    kind, text_value, integer_value, boolean_value = _dimension_fields(value)
    return (support_id, name, kind, text_value, integer_value, boolean_value)


def _dimension_value(
    kind: str,
    text_value: bytes | memoryview | str | None,
    integer_value: Any,
    boolean_value: bool | None,
) -> DimensionValue:
    if kind == "text" and text_value is not None:
        if isinstance(text_value, str):
            return text_value
        return bytes(text_value).decode("utf-8", "surrogatepass")
    if kind == "integer" and integer_value is not None:
        return int(integer_value)
    if kind == "boolean" and boolean_value is not None:
        return bool(boolean_value)
    raise ValueError(f"invalid stored dimension shape for kind {kind!r}")


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def _case_records_from_batch_rows(
    project_id: str, specification_digest: bytes, rows: Sequence[Sequence[Any]]
) -> list[CaseRecord]:
    cases: dict[str, dict[str, Any]] = {}
    data: dict[str, Any] = {
        "dimensions": defaultdict(dict),
        "requirements": defaultdict(list),
        "profiles": defaultdict(list),
        "steps": defaultdict(list),
        "selectors": defaultdict(list),
        "faults": {},
        "assets": defaultdict(list),
        "roots": {},
        "values": {},
        "children": defaultdict(dict),
        "blobs": {},
    }
    for row in rows:
        kind, case_id, slot_kind, slot_index, slot_name = row[:5]
        text0, text1, text2, text3 = row[5:9]
        integer0, integer1, integer2, integer3 = row[9:13]
        boolean0, numeric0 = row[13:15]
        bytes0, bytes1, bytes2 = row[15:18]
        integer_array = row[18]
        if kind == "snapshot-error":
            raise ValueError(str(text0))
        if kind == "case":
            cases[case_id] = {
                "surface_id": text0,
                "operation_id": text1,
                "verification_kind": text2,
                "source_document": text3,
                "source_ordinal": int(integer0),
                "estimated_bytes": int(integer1),
                "source_document_digest": bytes(bytes0),
                "case_digest": bytes(bytes1),
                "registered_document_digest": (
                    None if bytes2 is None else bytes(bytes2)
                ),
            }
        elif case_id is None and kind != "blob":
            raise ValueError(f"case batch row {kind!r} has no case identity")
        elif kind == "dimension":
            data["dimensions"][case_id][text0] = _dimension_value(
                text1, bytes0, numeric0, boolean0
            )
        elif kind == "requirement":
            data["requirements"][case_id].append(text0)
        elif kind == "profile":
            data["profiles"][case_id].append(text0)
        elif kind == "step":
            data["steps"][case_id].append(
                (
                    int(slot_index),
                    text0,
                    text1,
                    text2,
                    text3,
                )
            )
        elif kind == "selector":
            data["selectors"][case_id].append(
                (int(slot_index), ObservationSelector(text0, text1))
            )
        elif kind == "fault":
            data["faults"][case_id] = (text0, text1, int(integer0))
        elif kind == "asset":
            data["assets"][case_id].append(
                (text0, text1, text2, text3, bytes0, bytes1)
            )
        elif kind == "value-root":
            key = (case_id, slot_kind, slot_index, slot_name)
            root_id = int(integer0)
            prior = data["roots"].get(key)
            if prior is not None and prior != root_id:
                raise ValueError("PostgreSQL returned conflicting typed value roots")
            data["roots"][key] = root_id
        elif kind == "value-node":
            value_id = int(integer1)
            node = {
                "value_id": value_id,
                "value_kind": "numeric-array" if text2 is not None else text0,
                "text_value": bytes0,
                "integer_value": numeric0,
                "boolean_value": boolean0,
                "float64_bits": bytes1,
                "blob_sha256": bytes2,
                "reference_id": text1,
                "numeric_array_dtype": text2,
                "numeric_array_shape": integer_array,
                "value_digest": None if text3 is None else bytes.fromhex(text3),
            }
            prior = data["values"].get(value_id)
            if prior is not None and prior != node:
                raise ValueError("PostgreSQL returned conflicting copies of a value node")
            data["values"][value_id] = node
        elif kind == "value-child":
            key = None if bytes0 is None else bytes(bytes0).decode(
                "utf-8", "surrogatepass"
            )
            parent_id = int(integer1)
            edge = (int(integer2), key, int(integer3))
            prior = data["children"][parent_id].get(edge[0])
            if prior is not None and prior != edge:
                raise ValueError("PostgreSQL returned conflicting typed value edges")
            data["children"][parent_id][edge[0]] = edge
        elif kind == "blob":
            digest = bytes(bytes0)
            data["blobs"][digest] = expand_blob(
                text0, bytes(bytes1), int(integer0), digest
            )
        else:
            raise ValueError(f"unknown PostgreSQL case batch row kind: {kind!r}")
    return _assemble_case_batch(project_id, specification_digest, cases, data)


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def _assemble_case_batch(
    project_id: str,
    specification_digest: bytes,
    cases: Mapping[str, Mapping[str, Any]],
    data: Mapping[str, Any],
) -> list[CaseRecord]:
    roots = data["roots"]
    root_ids = set(roots.values())
    node_ids = set(data["values"])
    if not root_ids.issubset(node_ids):
        raise ValueError("PostgreSQL case batch is missing a typed value root")
    value_rows = tuple(data["values"].values())
    child_rows = {
        parent_id: tuple(edges.values())
        for parent_id, edges in data["children"].items()
    }
    values = {
        root_key: rebuild_value_tree(
            root_id,
            value_rows,
            child_rows,
            data["blobs"],
        )
        for root_key, root_id in roots.items()
    }
    arguments: dict[tuple[str, int], dict[str, Any]] = defaultdict(dict)
    expected: dict[str, list[tuple[int, ExpectedObservation]]] = defaultdict(list)
    payloads: dict[str, Any] = {}
    for root_key, value in values.items():
        case_id, kind, index, name = root_key
        if kind == "payload":
            payloads[case_id] = value
        elif kind == "argument":
            arguments[(case_id, int(index))][name] = value
        elif kind == "expected":
            expected[case_id].append(
                (int(index), ExpectedObservation(name, value))
            )
    return _build_case_records(
        project_id,
        specification_digest,
        cases,
        data,
        payloads,
        arguments,
        expected,
        values,
    )


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def _build_case_records(
    project_id: str,
    specification_digest: bytes,
    cases: Mapping[str, Mapping[str, Any]],
    data: Mapping[str, Any],
    payloads: Mapping[str, Any],
    arguments: Mapping[tuple[str, int], Mapping[str, Any]],
    expected: Mapping[str, Sequence[tuple[int, ExpectedObservation]]],
    values: Mapping[tuple[str, str, int | None, str | None], Any],
) -> list[CaseRecord]:
    records = []
    for case_id in sorted(cases):
        case = cases[case_id]
        if case["registered_document_digest"] != case["source_document_digest"]:
            raise ValueError(
                f"case {case_id!r} has a mismatched source-document digest"
            )
        if case_id not in payloads:
            raise ValueError(f"case {case_id!r} has no typed payload root")
        steps = [
            CaseStep(
                step_id=step_id,
                surface_id=surface_id,
                operation_id=operation_id,
                arguments=arguments[(case_id, ordinal)],
                receiver_step_id=receiver_step_id,
            )
            for ordinal, step_id, surface_id, operation_id, receiver_step_id
            in sorted(data["steps"][case_id])
        ]
        fault = data["faults"].get(case_id)
        fault_contract = (
            None
            if fault is None
            else FaultContract(
                fault[0],
                fault[1],
                values[(case_id, "fault", None, fault[0])],
            )
        )
        assets = _case_batch_assets(case_id, data)
        records.append(
            CaseRecord(
                project_id=project_id,
                specification_digest=specification_digest,
                case_id=case_id,
                surface_id=case["surface_id"],
                operation_id=case["operation_id"],
                verification_kind=case["verification_kind"],
                source_document=case["source_document"],
                source_document_digest=case["source_document_digest"],
                source_ordinal=case["source_ordinal"],
                case_digest=case["case_digest"],
                estimated_bytes=case["estimated_bytes"],
                dimensions=data["dimensions"][case_id],
                requirements=tuple(sorted(data["requirements"][case_id])),
                profiles=tuple(sorted(data["profiles"][case_id])),
                payload=payloads[case_id],
                steps=tuple(steps),
                observation_selectors=tuple(
                    item for _ordinal, item in sorted(data["selectors"][case_id])
                ),
                expected_observations=tuple(
                    item for _ordinal, item in sorted(expected[case_id])
                ),
                fault_contract=fault_contract,
                assets=tuple(assets),
            )
        )
    return records


# VERIFY: source=pending; parity=pending; benchmark=pending
def _case_batch_assets(case_id: str, data: Mapping[str, Any]) -> list[AssetRecord]:
    assets = []
    for asset_id, asset_kind, locator, media_type, expected_digest, content_digest in sorted(
        data["assets"][case_id], key=lambda asset: asset[0]
    ):
        content = None
        if content_digest is not None:
            content = data["blobs"].get(bytes(content_digest))
            if content is None:
                raise ValueError(f"asset {asset_id!r} references a missing blob")
        assets.append(
            AssetRecord(
                asset_id=asset_id,
                asset_kind=asset_kind,
                locator=locator,
                media_type=media_type,
                expected_sha256=(
                    None if expected_digest is None else bytes(expected_digest)
                ),
                content=content,
                content_sha256=(
                    None if content_digest is None else bytes(content_digest)
                ),
            )
        )
    return assets


def _identity_attribute_row(
    identity_digest: bytes, name: str, value: DimensionValue
) -> tuple[Any, ...]:
    kind, text_value, integer_value, boolean_value = _dimension_fields(value)
    return (
        identity_digest,
        name,
        kind,
        text_value,
        integer_value,
        boolean_value,
    )


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _compact_failure_fields(
    failure: CompactFailure,
) -> tuple[str, bytes, str, str]:
    case_id = failure.case_id
    error_kind = (failure.error_kind or "parity_failure").replace("\x00", "\\x00")
    error_message = (failure.error_message or "no error detail").replace(
        "\x00", "\\x00"
    )
    error_kind = error_kind.encode("utf-8", "backslashreplace").decode("utf-8")[:128]
    error_message = error_message.encode("utf-8", "backslashreplace").decode("utf-8")[:512]
    if not case_id:
        raise ValueError("compact parity failures require a case ID")
    kind_bytes = error_kind.encode("utf-8")
    message_bytes = error_message.encode("utf-8")
    signature = hashlib.sha256(
        b"parity-error-v1\0"
        + len(kind_bytes).to_bytes(4, "big")
        + kind_bytes
        + len(message_bytes).to_bytes(4, "big")
        + message_bytes
    ).digest()
    return case_id, signature, error_kind, error_message


def _stable_digest(value: Any) -> bytes:
    return canonical_value_digest(value)
