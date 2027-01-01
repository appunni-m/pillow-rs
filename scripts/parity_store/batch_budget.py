"""Bound PostgreSQL import requests by both case count and payload size."""

from collections.abc import Iterator, Sequence

from .model import CaseRecord
from .ports import MAX_CASE_BATCH_SIZE

# Composite parameters use PostgreSQL's text protocol. Leave ample room for
# bytea escaping and composite syntax below the protocol's message limit.
MAX_BATCH_ESTIMATED_BYTES = 32 * 1024 * 1024


def bounded_case_batches(cases: Sequence[CaseRecord]) -> Iterator[Sequence[CaseRecord]]:
    """Keep ordinary pages intact and split large image payloads before sending."""
    start = 0
    size = 0
    for index, case in enumerate(cases):
        if index > start and (index - start == MAX_CASE_BATCH_SIZE
                              or size + case.estimated_bytes > MAX_BATCH_ESTIMATED_BYTES):
            yield cases[start:index]
            start = index
            size = 0
        size += case.estimated_bytes
    if start < len(cases):
        yield cases[start:]
