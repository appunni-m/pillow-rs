"""Project-neutral parity input and compact outcome store ports."""

from __future__ import annotations

from collections.abc import Iterable, Mapping, Sequence
from contextlib import AbstractContextManager
from dataclasses import dataclass
from typing import Protocol

from .model import (
    CaseRecord,
    CompactFailure,
    CompactRunSummary,
    DimensionValue,
)

# Upper bound for case rows materialized or flushed by one store request.
MAX_CASE_BATCH_SIZE = 100
# Maximum cases kept in one in-memory execution window.
MAX_CASES_PER_WINDOW = 10_000
SnapshotValidation = tuple[str, bytes, str, str]


@dataclass(frozen=True, slots=True)
class CaseIndexSummary:
    """Small relational summary used without hydrating the case corpus."""

    case_count: int
    verification_counts: Mapping[str, int]
    operation_counts: Mapping[tuple[str, str, str, str], int]
    requirement_counts: Mapping[tuple[str, str, str], int]
    source_document_counts: Mapping[str, int]
    source_document_digests: Mapping[str, bytes]


class InputCorpusStore(Protocol):
    """Typed boundary for importing and selecting immutable parity inputs.

    Concrete stores keep their database connection, SQL dialect, transaction
    implementation, migrations, and physical input-table layout behind this
    port. Compact run-result persistence has a separate port.
    """

    def migrate(self) -> None:
        """Apply the store's ordered, checksummed schema migrations."""

    def transaction(self) -> AbstractContextManager[object]:
        """Return a transaction context for catalog changes only."""

    def register_project(self, project_id: str, display_name: str) -> None:
        """Register a project namespace."""

    def register_specification(
        self,
        project_id: str,
        specification_digest: bytes,
        schema_id: str,
        source_ref: str,
    ) -> None:
        """Bind a project specification digest to its declared schema and source."""

    def register_specification_documents(
        self,
        project_id: str,
        specification_digest: bytes,
        documents: Sequence[tuple[str, str | None, bytes]],
    ) -> None:
        """Register source document names, schema IDs, and content digests."""

    def completed_case_import_count(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
    ) -> int | None:
        """Return the verified full-import count for an exact snapshot and importer."""

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def load_latest_asset_index(
        self,
        project_id: str,
        asset_kinds: Sequence[str],
        locators: Sequence[str],
    ) -> Mapping[str, bytes]:
        """Resolve at most 100 requested asset locators to content digests."""

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def load_blob_contents(
        self, content_sha256: Sequence[bytes]
    ) -> Mapping[bytes, bytes]:
        """Hydrate at most 100 requested blobs in one store request."""

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def store_blob_contents(
        self, contents: Sequence[bytes]
    ) -> Mapping[bytes, bool]:
        """Store and verify at most 100 content-addressed blobs in one batch."""

    def summarize_case_index(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
    ) -> CaseIndexSummary:
        """Summarize case mappings in SQL without hydrating case payloads."""

    def record_completed_case_import(
        self,
        project_id: str,
        specification_digest: bytes,
        importer_identity: str,
        case_count: int,
        documents: Sequence[tuple[str, bytes, int]],
    ) -> None:
        """Record the verified case count and per-document coverage for a full import."""

    def register_operations(
        self,
        project_id: str,
        specification_digest: bytes,
        operations: Iterable[tuple[str, str]],
    ) -> None:
        """Register stable public surface and operation identifiers."""

    def register_requirements(
        self,
        project_id: str,
        specification_digest: bytes,
        requirement_ids: Iterable[str],
    ) -> None:
        """Register project-owned requirement identifiers."""

    def register_operation_requirements(
        self,
        project_id: str,
        specification_digest: bytes,
        links: Iterable[tuple[str, str, str]],
    ) -> None:
        """Link public operations to project-owned requirements."""

    def register_target_profile(
        self,
        project_id: str,
        specification_digest: bytes,
        profile_id: str,
        target_id: str,
        attributes: Mapping[str, DimensionValue],
    ) -> None:
        """Register one target profile and its project-declared attributes."""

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
        """Register declared support for an operation/profile/dimension tuple."""

    def insert_cases(self, cases: Sequence[CaseRecord]) -> int:
        """Insert or verify at most 100 typed cases in one store request."""

    # VERIFY: source=pending; parity=pending; benchmark=pending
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
    ) -> Iterable[tuple[Sequence[CaseRecord], int]]:
        """Yield at most 100 cases per read and their estimated materialization size."""

    def iter_case_pages(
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
    ) -> Iterable[tuple[Sequence[CaseRecord], int, bool]]:
        """Yield bounded pages with a flag indicating whether more cases remain."""


class CompactOutcomeStore(Protocol):
    """Persist completed-window counts, selection identity, and failures."""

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
        """Store one complete run window without retaining successful cases."""

    def get_compact_run(self, run_id: str) -> CompactRunSummary | None:
        """Return the small run identity and count row, if it exists."""

    def iter_compact_failure_pages(
        self,
        run_id: str,
        *,
        maximum_cases: int = MAX_CASE_BATCH_SIZE,
    ) -> Iterable[Sequence[CompactFailure]]:
        """Yield failed case IDs and deduplicated errors in pages of at most 100."""
