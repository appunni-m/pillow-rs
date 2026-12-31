"""Project-neutral, bounded parity execution over immutable inputs."""

from __future__ import annotations

from collections import Counter
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass
from hashlib import sha256
from typing import Callable, Protocol

from .model import (
    CaseRecord,
    CompactFailure,
    ComparisonDecision,
    ExecutionRecord,
    ImplementationIdentity,
)
from .ports import (
    InputCorpusStore,
    CompactOutcomeStore,
    MAX_CASE_BATCH_SIZE,
    MAX_CASES_PER_WINDOW,
)


class BatchExecutor(Protocol):
    """Execute a bounded case batch through one public implementation."""

    identity: ImplementationIdentity

    def execute_batch(
        self, cases: Sequence[CaseRecord]
    ) -> Mapping[str, ExecutionRecord]:
        """Return one in-memory execution record per supplied case ID."""


class Comparator(Protocol):
    """Compare public outcomes using this project's declared contract."""

    identity: ImplementationIdentity

    def compare(
        self,
        case: CaseRecord,
        source: ExecutionRecord | None,
        target: ExecutionRecord,
    ) -> ComparisonDecision:
        """Compare one reference pair or target-only contract case."""


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def validate_window_accounting(
    selected_cases: int,
    outcomes: Mapping[str, int],
    selected_case_ids: Sequence[str],
    failure_case_ids: Sequence[str],
    not_run_case_ids: Sequence[str],
    *,
    infrastructure_errors: int = 0,
) -> None:
    """Verify that transient outcomes account for every selected case."""

    passed = outcomes.get("pass", 0)
    failed = outcomes.get("fail", 0)
    nonterminal = sum(
        count
        for kind, count in outcomes.items()
        if kind not in {"pass", "fail"}
    )
    nonterminal_accounted = outcomes.get("not_run", 0) + outcomes.get(
        "not_applicable", 0
    )
    selected_ids_valid = all(
        isinstance(case_id, str) and bool(case_id) for case_id in selected_case_ids
    )
    failure_ids_valid = all(
        isinstance(case_id, str) and bool(case_id) for case_id in failure_case_ids
    )
    not_run_ids_valid = all(
        isinstance(case_id, str) and bool(case_id) for case_id in not_run_case_ids
    )
    selected_id_set = set(selected_case_ids) if selected_ids_valid else set()
    failure_id_set = set(failure_case_ids) if failure_ids_valid else set()
    not_run_id_set = set(not_run_case_ids) if not_run_ids_valid else set()
    if (
        selected_cases <= 0
        or infrastructure_errors != 0
        or nonterminal != nonterminal_accounted
        or not selected_ids_valid
        or not failure_ids_valid
        or not not_run_ids_valid
        or len(selected_case_ids) != selected_cases
        or len(selected_id_set) != selected_cases
        or passed + failed + nonterminal_accounted != selected_cases
        or len(failure_case_ids) != failed
        or len(failure_id_set) != failed
        or len(not_run_case_ids) != outcomes.get("not_run", 0)
        or len(not_run_id_set) != outcomes.get("not_run", 0)
        or not failure_id_set.issubset(selected_id_set)
        or not not_run_id_set.issubset(selected_id_set)
        or failure_id_set.intersection(not_run_id_set)
    ):
        raise RuntimeError(
            "transient parity outcomes must account for every selected case "
            "exactly once"
        )


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def case_selection_identity(case_ids: Sequence[str]) -> bytes:
    """Fingerprint a sorted window without retaining any selected case IDs."""

    if not 0 < len(case_ids) <= MAX_CASES_PER_WINDOW:
        raise ValueError("case-selection identity requires 1 to 10,000 case IDs")
    if any(
        not isinstance(case_id, str)
        or not case_id
        or len(case_id) > 512
        for case_id in case_ids
    ):
        raise ValueError("case-selection identity requires bounded nonempty string IDs")
    ordered = sorted(case_ids)
    if len(ordered) != len(set(ordered)):
        raise ValueError("case-selection identity requires unique case IDs")
    digest = sha256()
    digest.update(b"pillow-rs-parity-window-v1\0")
    digest.update(len(ordered).to_bytes(8, "big"))
    for case_id in ordered:
        encoded = case_id.encode("utf-8")
        digest.update(len(encoded).to_bytes(8, "big"))
        digest.update(encoded)
    return digest.digest()


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def iter_failed_case_windows(
    failure_pages: Iterable[Sequence[CompactFailure]],
    *,
    maximum_cases: int = MAX_CASES_PER_WINDOW,
    case_limit: int | None = None,
) -> Iterable[tuple[str, ...]]:
    """Yield sorted failed IDs in bounded windows without collecting all IDs."""

    if not 0 < maximum_cases <= MAX_CASES_PER_WINDOW:
        raise ValueError("failed-case windows must contain 1 to 10,000 cases")
    if case_limit is not None and case_limit <= 0:
        raise ValueError("failed-case retry limit must be positive")

    pending: list[str] = []
    previous: str | None = None
    remaining = case_limit
    for page in failure_pages:
        if len(page) > MAX_CASE_BATCH_SIZE:
            raise ValueError("failed-case page exceeded the 100-case limit")
        for failure in page:
            case_id = failure.case_id
            if not case_id or (previous is not None and case_id <= previous):
                raise ValueError("failed-case pages must contain unique sorted IDs")
            previous = case_id
            pending.append(case_id)
            if remaining is not None:
                remaining -= 1
            if len(pending) == maximum_cases or remaining == 0:
                yield tuple(pending)
                pending = []
                if remaining == 0:
                    return
    if pending:
        yield tuple(pending)


@dataclass(frozen=True, slots=True)
class CampaignSummary:
    """Aggregated counts and PostgreSQL IDs for completed run windows."""

    profile_id: str
    selected_cases: int
    completed_hydration_batches: int
    outcomes: Mapping[str, int]
    run_ids: tuple[str, ...]


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def run_target_profile(
    store: InputCorpusStore,
    *,
    project_id: str,
    specification_digest: bytes,
    profile_id: str,
    execution_selector: str,
    target: BatchExecutor,
    comparator: Comparator,
    source: BatchExecutor | None = None,
    case_ids: Sequence[str] | None = None,
    maximum_cases: int = MAX_CASE_BATCH_SIZE,
    outcome_store: CompactOutcomeStore | None = None,
) -> CampaignSummary:
    """Compare bounded windows and persist only complete counts and failures."""

    _validate_identities(project_id, profile_id, source, target, comparator)
    if maximum_cases < MAX_CASE_BATCH_SIZE:
        raise ValueError(
            f"campaign case pages use fixed {MAX_CASE_BATCH_SIZE}-case batches"
        )
    maximum_cases = min(maximum_cases, MAX_CASE_BATCH_SIZE)
    if case_ids is not None and len(case_ids) != len(set(case_ids)):
        raise ValueError("explicit case selection contains duplicate IDs")

    outcomes: Counter[str] = Counter()
    run_ids: list[str] = []
    selected_cases = 0
    completed_batches = 0

    if case_ids is not None:
        ordered_ids = sorted(case_ids)
        for start in range(0, len(ordered_ids), MAX_CASES_PER_WINDOW):
            window_ids = ordered_ids[start : start + MAX_CASES_PER_WINDOW]
            pages = iter(
                store.iter_case_pages(
                    project_id,
                    specification_digest,
                    maximum_cases=maximum_cases,
                    profile_id=profile_id,
                    case_ids=window_ids,
                )
            )
            first_page = next(pages, None)
            if first_page is None:
                raise ValueError(f"profile {profile_id!r} selects no imported cases")
            window = _complete_window(
                execute=lambda: _run_window(
                    pages,
                    first_page,
                    project_id=project_id,
                    specification_digest=specification_digest,
                    profile_id=profile_id,
                    maximum_cases=maximum_cases,
                    source=source,
                    target=target,
                    comparator=comparator,
                ),
            )
            run_id = _persist_completed_window(
                outcome_store,
                window,
                project_id=project_id,
                specification_digest=specification_digest,
                profile_id=profile_id,
                execution_selector=execution_selector,
            )
            if run_id is not None:
                run_ids.append(run_id)
            outcomes.update(window.outcomes)
            selected_cases += window.selected_cases
            completed_batches += window.completed_batches
        if selected_cases == 0:
            raise ValueError(f"profile {profile_id!r} selects no imported cases")
    else:
        after_case_id: str | None = None
        while True:
            pages = iter(
                store.iter_case_pages(
                    project_id,
                    specification_digest,
                    maximum_cases=maximum_cases,
                    after_case_id=after_case_id,
                    profile_id=profile_id,
                    case_limit=MAX_CASES_PER_WINDOW,
                )
            )
            first_page = next(pages, None)
            if first_page is None:
                if selected_cases == 0:
                    raise ValueError(f"profile {profile_id!r} selects no imported cases")
                break
            window = _complete_window(
                execute=lambda: _run_window(
                    pages,
                    first_page,
                    project_id=project_id,
                    specification_digest=specification_digest,
                    profile_id=profile_id,
                    maximum_cases=maximum_cases,
                    source=source,
                    target=target,
                    comparator=comparator,
                ),
            )
            run_id = _persist_completed_window(
                outcome_store,
                window,
                project_id=project_id,
                specification_digest=specification_digest,
                profile_id=profile_id,
                execution_selector=execution_selector,
            )
            if run_id is not None:
                run_ids.append(run_id)
            outcomes.update(window.outcomes)
            selected_cases += window.selected_cases
            completed_batches += window.completed_batches
            after_case_id = window.last_case_id
            if not window.has_more:
                break

    return CampaignSummary(
        profile_id=profile_id,
        selected_cases=selected_cases,
        completed_hydration_batches=completed_batches,
        outcomes=dict(sorted(outcomes.items())),
        run_ids=tuple(run_ids),
    )


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def _persist_completed_window(
    outcome_store: CompactOutcomeStore | None,
    window: "_WindowSummary",
    *,
    project_id: str,
    specification_digest: bytes,
    profile_id: str,
    execution_selector: str,
) -> str | None:
    if outcome_store is None or any(
        window.outcomes.get(kind, 0) for kind in ("not_run", "not_applicable")
    ):
        return None
    failures = [CompactFailure(*item) for item in window.failures]
    success_count = window.outcomes.get("pass", 0)
    if success_count + len(failures) != window.selected_cases:
        raise RuntimeError("completed parity window does not partition its cases")
    selection_digest = case_selection_identity(window.selected_case_ids)
    return outcome_store.record_completed_run(
        project_id,
        specification_digest,
        profile_id,
        execution_selector,
        selection_digest,
        window.selected_cases,
        success_count,
        failures,
    )


@dataclass(frozen=True, slots=True)
class _WindowSummary:
    last_case_id: str
    selected_case_ids: tuple[str, ...]
    has_more: bool
    selected_cases: int
    completed_batches: int
    outcomes: Mapping[str, int]
    failures: tuple[tuple[str, str, str], ...]
    not_run_case_ids: tuple[str, ...]


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=n/a
def _complete_window(
    execute: Callable[[], _WindowSummary],
) -> _WindowSummary:
    """Validate a bounded window without persisting any outcome data."""

    window = execute()
    validate_window_accounting(
        window.selected_cases,
        window.outcomes,
        window.selected_case_ids,
        [case_id for case_id, _kind, _message in window.failures],
        window.not_run_case_ids,
    )
    return window


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=n/a
def _run_window(
    pages: Iterable[tuple[Sequence[CaseRecord], int, bool]],
    first_page: tuple[Sequence[CaseRecord], int, bool],
    *,
    project_id: str,
    specification_digest: bytes,
    profile_id: str,
    maximum_cases: int,
    source: BatchExecutor | None,
    target: BatchExecutor,
    comparator: Comparator,
) -> _WindowSummary:
    outcomes: Counter[str] = Counter()
    failures: list[tuple[str, str, str]] = []
    not_run_case_ids: list[str] = []
    selected_cases = 0
    completed_batches = 0
    selected_case_ids: list[str] = []
    last_case_id = ""
    has_more = False
    current_page = first_page
    while current_page is not None:
        cases, _estimated_bytes, has_more = current_page
        if not 0 < len(cases) <= maximum_cases:
            raise ValueError("store returned a case page outside its limit")
        _validate_case_batch(
            cases,
            project_id=project_id,
            specification_digest=specification_digest,
            profile_id=profile_id,
        )
        batch_outcomes, batch_failures, batch_not_run_case_ids = _execute_and_compare(
            cases,
            source=source,
            target=target,
            comparator=comparator,
        )

        failures.extend(batch_failures)
        not_run_case_ids.extend(batch_not_run_case_ids)
        outcomes.update(batch_outcomes)
        selected_cases += len(cases)
        completed_batches += 1
        selected_case_ids.extend(case.case_id for case in cases)
        last_case_id = cases[-1].case_id
        if selected_cases >= MAX_CASES_PER_WINDOW or not has_more:
            break
        current_page = next(pages, None)

    if selected_cases == 0:
        raise ValueError("run window selected no imported cases")
    return _WindowSummary(
        last_case_id=last_case_id,
        selected_case_ids=tuple(selected_case_ids),
        has_more=has_more,
        selected_cases=selected_cases,
        completed_batches=completed_batches,
        outcomes=dict(outcomes),
        failures=tuple(failures),
        not_run_case_ids=tuple(not_run_case_ids),
    )


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _execute_and_compare(
    cases: Sequence[CaseRecord],
    *,
    source: BatchExecutor | None,
    target: BatchExecutor,
    comparator: Comparator,
) -> tuple[Counter[str], list[tuple[str, str, str]], list[str]]:
    source_cases = [case for case in cases if case.verification_kind == "parity"]
    if source_cases and source is None:
        raise ValueError("reference parity cases require a source executor")

    source_records = (
        _execute(source, source_cases) if source is not None and source_cases else {}
    )
    target_records = _execute(target, cases)
    outcomes: Counter[str] = Counter()
    failures: list[tuple[str, str, str]] = []
    not_run_case_ids: list[str] = []

    for case in cases:
        decision = comparator.compare(
            case,
            source_records.get(case.case_id),
            target_records[case.case_id],
        )
        if decision.outcome not in {
            "pass",
            "fail",
            "not_run",
            "not_applicable",
            "infrastructure_error",
        }:
            raise ValueError(f"comparator returned unknown outcome {decision.outcome!r}")
        if decision.outcome == "infrastructure_error":
            raise RuntimeError(
                f"comparator reported infrastructure failure for {case.case_id!r}"
            )
        outcomes[decision.outcome] += 1
        if decision.outcome == "fail":
            failures.append(_failure_record(case.case_id, decision))
        elif decision.outcome == "not_run":
            not_run_case_ids.append(case.case_id)

    return outcomes, failures, not_run_case_ids


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _execute(
    executor: BatchExecutor, cases: Sequence[CaseRecord]
) -> dict[str, ExecutionRecord]:
    received = dict(executor.execute_batch(cases))
    expected_ids = {case.case_id for case in cases}
    if set(received) != expected_ids:
        missing = sorted(expected_ids - set(received))
        extra = sorted(set(received) - expected_ids)
        raise ValueError(f"executor case set mismatch; missing={missing}, extra={extra}")

    for case in cases:
        execution = received[case.case_id]
        _validate_execution(executor.identity, case, execution)
        if execution.state == "infrastructure_error":
            raise RuntimeError(
                f"executor failed for {case.case_id!r}: "
                f"{execution.reason or 'no reason supplied'}"
            )
    return received


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _failure_record(
    case_id: str, decision: ComparisonDecision
) -> tuple[str, str, str]:
    details = sorted(
        {
            (
                difference.kind,
                f"{difference.step_id} {difference.value_path}: "
                f"{difference.message}",
            )
            for difference in decision.differences
        }
    )
    if not details:
        return case_id, "comparison_mismatch", "public outputs differ"
    if len(details) == 1:
        return case_id, details[0][0], details[0][1]
    message = "\n".join(f"{kind}: {detail}" for kind, detail in details)
    return case_id, "multiple_comparison_mismatches", message


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _validate_execution(
    identity: ImplementationIdentity,
    case: CaseRecord,
    execution: ExecutionRecord,
) -> None:
    expected = (
        identity.identity_digest,
        case.project_id,
        case.specification_digest,
        case.case_id,
        case.case_digest,
    )
    actual = (
        execution.identity_digest,
        execution.project_id,
        execution.specification_digest,
        execution.case_id,
        execution.case_digest,
    )
    if actual != expected:
        raise ValueError(f"execution identity does not match case {case.case_id!r}")


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _validate_case_batch(
    cases: Sequence[CaseRecord],
    *,
    project_id: str,
    specification_digest: bytes,
    profile_id: str,
) -> None:
    for case in cases:
        if (
            case.project_id != project_id
            or case.specification_digest != specification_digest
        ):
            raise ValueError(f"case {case.case_id!r} is outside the selected snapshot")
        if profile_id not in case.profiles:
            raise ValueError(f"case {case.case_id!r} is not declared for the profile")
        if case.verification_kind not in {"parity", "expected_output", "fault_contract"}:
            raise ValueError(
                f"case {case.case_id!r} has unsupported verification kind "
                f"{case.verification_kind!r}"
            )


# VERIFY: source=reviewed@2026-12-09; parity=pending; benchmark=n/a
def _validate_identities(
    project_id: str,
    profile_id: str,
    source: BatchExecutor | None,
    target: BatchExecutor,
    comparator: Comparator,
) -> None:
    if (
        target.identity.project_id != project_id
        or target.identity.implementation_kind != "target"
    ):
        raise ValueError("target executor identity does not match the project or role")
    if target.identity.profile_id != profile_id:
        raise ValueError("target executor identity does not match the selected profile")
    if source is not None and (
        source.identity.project_id != project_id
        or source.identity.implementation_kind != "oracle"
    ):
        raise ValueError("source executor identity does not match the project or role")
    if (
        comparator.identity.project_id != project_id
        or comparator.identity.implementation_kind != "comparator"
    ):
        raise ValueError("comparator identity does not match the project or role")

    identities = [target.identity, comparator.identity]
    if source is not None:
        identities.append(source.identity)
    for identity in identities:
        if (
            len(identity.identity_digest) != 32
            or len(identity.configuration_digest) != 32
        ):
            raise ValueError("implementation identities must use SHA-256 digests")
