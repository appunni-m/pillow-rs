"""Read compact case selectors without hydrating parity inputs."""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import dataclass
from typing import TYPE_CHECKING

from .ports import MAX_CASE_BATCH_SIZE, SnapshotValidation

if TYPE_CHECKING:
    from .compact_postgres import CompactPostgresStore


@dataclass(frozen=True, slots=True)
class CaseSelectorMetadata:
    """Small relational case metadata needed to scope coverage plans."""

    case_id: str
    surface_id: str
    operation_id: str
    requirements: tuple[str, ...]


# TODO(pillow-rs#3cyj): Verify a selector page against a PostgreSQL sample.
# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def iter_case_selector_metadata_batches(
    store: CompactPostgresStore,
    project_id: str,
    specification_digest: bytes,
    *,
    maximum_cases: int = MAX_CASE_BATCH_SIZE,
    snapshot_validation: SnapshotValidation | None = None,
) -> Iterator[list[CaseSelectorMetadata]]:
    """Yield keyset pages capped at 100 cases, with no payload or asset reads."""

    if not 0 < maximum_cases <= MAX_CASE_BATCH_SIZE:
        raise ValueError("case metadata pages must contain 1 to 100 cases")
    cursor: str | None = None
    validation = snapshot_validation
    while True:
        if validation is not None:
            store._validate_snapshot(project_id, specification_digest, validation)
            validation = None
        rows = store.connection.execute(
            _case_metadata_page_query(),
            (
                project_id,
                specification_digest,
                cursor,
                cursor,
                maximum_cases,
                project_id,
                specification_digest,
                project_id,
                specification_digest,
            ),
        ).fetchall()
        if not rows:
            return
        batch = [
            CaseSelectorMetadata(
                case_id=str(case_id),
                surface_id=str(surface_id),
                operation_id=str(operation_id),
                requirements=tuple(requirements or ()),
            )
            for case_id, surface_id, operation_id, requirements, _has_more in rows
        ]
        yield batch
        if not bool(rows[0][4]):
            return
        cursor = batch[-1].case_id


# VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
def _case_metadata_page_query() -> str:
    """Select one bounded case page and its normalized requirement links."""

    return """
        WITH page AS MATERIALIZED (
            SELECT case_row.case_id, case_row.surface_id, case_row.operation_id
            FROM parity_case AS case_row
            WHERE case_row.project_id = %s
              AND case_row.specification_digest = %s
              AND (%s::TEXT IS NULL OR case_row.case_id > %s::TEXT)
            ORDER BY case_row.case_id
            LIMIT %s::INTEGER
        )
        SELECT page.case_id, page.surface_id, page.operation_id,
               COALESCE(
                   array_agg(requirement.requirement_id
                             ORDER BY requirement.requirement_id)
                       FILTER (WHERE requirement.requirement_id IS NOT NULL),
                   ARRAY[]::TEXT[]
               ) AS requirements,
               EXISTS (
                   SELECT 1
                   FROM parity_case AS next_case
                   WHERE next_case.project_id = %s
                     AND next_case.specification_digest = %s
                     AND next_case.case_id > (SELECT MAX(case_id) FROM page)
               ) AS has_more
        FROM page
        LEFT JOIN parity_case_requirement AS requirement
          ON requirement.project_id = %s
         AND requirement.specification_digest = %s
         AND requirement.case_id = page.case_id
        GROUP BY page.case_id, page.surface_id, page.operation_id
        ORDER BY page.case_id
    """
