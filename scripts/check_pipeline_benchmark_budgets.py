#!/usr/bin/env python3
"""Compare compatible pipeline benchmark lineages against a guarded budget.

Only completed subjects with matching actual backends and latency statistics
are compared. Missing GPU adapters, unsupported operations, and backend
identity changes remain explicit ``not_comparable`` records instead of being
treated as passes or failures.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path
import re
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_CURRENT = ROOT / "build" / "migration-parity" / "benchmark-result.json"
DEFAULT_BASELINE = ROOT / "build" / "migration-parity" / "benchmark-result-baseline.json"
DEFAULT_OUTPUT = ROOT / "build" / "migration-parity" / "pipeline-budget-check.json"
SUBJECTS = ("pillow", "python-cpu", "python-simd", "python-gpu")
CPU_REFACTOR_BASELINE = "3f9dfd4036caa061eabcf2255c9f34a745df9c7e"


def relative(path: Path) -> str:
    try:
        return str(path.resolve().relative_to(ROOT.resolve()))
    except ValueError:
        return str(path.resolve())


def latency(subject: dict[str, Any]) -> dict[str, float] | None:
    if subject.get("status") != "completed":
        return None
    for measurement in subject.get("measurements", []):
        if measurement.get("metric") != "latency":
            continue
        statistics = measurement.get("statistics")
        if not isinstance(statistics, dict):
            return None
        values = ("median", "p95", "standard_deviation")
        if any(not isinstance(statistics.get(key), (int, float)) for key in values):
            return None
        sample_count = measurement.get("sample_count")
        if not isinstance(sample_count, int) or sample_count <= 0:
            return None
        return {
            "median": float(statistics["median"]),
            "p95": float(statistics["p95"]),
            "standard_deviation": float(statistics["standard_deviation"]),
            "sample_count": float(sample_count),
        }
    return None


def execution_comparability(
    subject: dict[str, Any], subject_id: str, stats: dict[str, float], *,
    representative_proof: bool = False,
) -> tuple[bool, str]:
    """Require a terminal, backend-identifying receipt before comparing time.

    A benchmark subject can have a latency measurement even when its pipeline
    execution was never observed (for example a drained prefix, a resident
    cache hit, or a missing adapter receipt).  Treating that timing as a
    backend cohort would make ``actual_backend: null`` look comparable.  The
    source oracle has no pipeline telemetry by design, so its explicit
    Pillow receipt is the only special case.
    """

    execution = subject.get("execution")
    if not isinstance(execution, dict):
        return False, "missing_execution_receipt"
    if execution.get("errors"):
        return False, "execution_errors"
    fallback_counts = execution.get("fallback_reason_counts")
    if fallback_counts != {}:
        return False, "execution_fallback"

    expected_backend = (
        "pillow" if subject_id == "pillow" else subject_id.removeprefix("python-")
    )
    if subject_id == "pillow":
        if execution.get("status") != "not_applicable":
            return False, "oracle_execution_not_applicable_missing"
        if (
            execution.get("requested_backend") != "pillow"
            or execution.get("actual_backend") != "pillow"
        ):
            return False, "oracle_backend_identity_invalid"
        return True, ""

    if execution.get("status") != "completed":
        return False, "execution_not_completed"
    # New receipts must explicitly prove that the final public observation
    # completed.  Missing is deliberately not treated as legacy success: an
    # old artifact cannot prove that a drained prefix was terminal.
    if execution.get("terminal_complete") is not True:
        return False, "terminal_receipt_incomplete"
    if execution.get("requested_backend") != expected_backend:
        return False, "requested_backend_changed"
    if execution.get("actual_backend") != expected_backend:
        return False, "actual_backend_not_proven"
    actual_counts = execution.get("actual_backend_counts")
    if not isinstance(actual_counts, dict) or set(actual_counts) != {expected_backend}:
        return False, "actual_backend_counts_invalid"
    count = actual_counts.get(expected_backend)
    if not isinstance(count, int) or count <= 0:
        return False, "actual_backend_counts_invalid"
    sample_count = execution.get("sample_count")
    if not isinstance(sample_count, int) or sample_count <= 0:
        return False, "execution_samples_missing"
    # The CPU refactor lane collects one representative untimed proof.
    if not representative_proof and int(sample_count) != int(stats["sample_count"]):
        return False, "execution_sample_count_mismatch"
    return True, ""


def subject_map(workload: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {str(subject.get("id")): subject for subject in workload.get("subjects", [])}


def cpu_run_identity(result: dict[str, Any]) -> tuple[Any, ...] | None:
    """Return the identities required for a same-host serial CPU comparison."""
    identity = result.get("identity", {})
    environment = result.get("environment", {})
    if result.get("status") != "completed" or result.get("infrastructure_errors") != []:
        return None
    host_fields = ("machine_id", "os", "architecture", "cpu", "toolchain",
                   "memory_bytes", "power_mode", "rustc_version", "rustflags")
    if any(field not in environment for field in host_fields):
        return None
    if any(str(environment[field]).lower() in {"", "unknown", "none"}
           for field in (*host_fields[:5], "rustc_version")):
        return None
    if (type(environment["memory_bytes"]) is not int or environment["memory_bytes"] <= 0
            or str(environment["power_mode"]).lower() in {"", "unknown", "none", "unavailable"}):
        return None
    targets = [item for item in identity.get("targets", [])
               if item.get("target_profile") == "python-cpu"]
    if len(targets) != 1:
        return None
    target = targets[0]
    if (target.get("backend") != "cpu" or not target.get("architecture")
            or not target.get("features") or target.get("dirty") is not False
            or not re.fullmatch(r"[0-9a-f]{40}", str(target.get("revision", "")))):
        return None
    oracles = identity.get("oracles")
    if (not isinstance(oracles, list) or len(oracles) != 1
            or oracles[0].get("name") != "Pillow"
            or oracles[0].get("version") != "13.0.0"):
        return None
    return (tuple(environment[field] for field in host_fields),
            environment.get("runner_id"), target.get("target_id"),
            target["architecture"], target.get("runtime"),
            tuple(target["features"]), oracles)


def cpu_workload_ids(result: dict[str, Any]) -> set[str]:
    ids = [item["workload_id"] for item in result.get("workloads", [])
           if "python-cpu" in subject_map(item)]
    if len(ids) != len(set(ids)):
        raise ValueError("duplicate CPU benchmark workload IDs")
    return set(ids)


def cpu_workload_set_digest(ids: set[str]) -> str:
    return hashlib.sha256("\n".join(sorted(ids)).encode()).hexdigest()


def cpu_workload_reason(
    current: dict[str, Any], baseline: dict[str, Any],
    current_digest: str | None, baseline_digest: str | None,
) -> str | None:
    if not current_digest or not baseline_digest or current_digest != baseline_digest:
        return "workload_input_changed_or_unproven"
    for field in ("context", "measurement_policy", "requirements"):
        if field not in current or current[field] != baseline.get(field):
            return f"workload_{field}_changed"
    for workload in (current, baseline):
        if workload.get("correctness", {}).get("outcome") != "pass":
            return "correctness_not_proven"
        policy = workload["measurement_policy"]
        if policy.get("build_profile", workload["context"].get("build_profile")) != "release":
            return "release_build_not_proven"
    return None


def cpu_execution_comparability(
    subject: dict[str, Any], stats: dict[str, float], policy: dict[str, Any],
) -> tuple[bool, str]:
    """Keep explicitly declared host-boundary timings separate from compute."""
    if policy.get("execution_scope") == "host_boundary":
        receipt = subject.get("execution", {})
        valid = (
            receipt.get("status") == "not_applicable"
            and receipt.get("requested_backend") == "cpu"
            and receipt.get("actual_backend") is None
            and receipt.get("actual_backend_counts") == {}
            and receipt.get("fallback_reason_counts") == {}
            and receipt.get("sample_count") == 0
            and not receipt.get("errors")
        )
        return valid, "" if valid else "host_boundary_receipt_invalid"
    return execution_comparability(subject, "python-cpu", stats, representative_proof=True)


def compare(current_path: Path, baseline_path: Path, budget: float, *,
            cpu_refactor: bool = False, expected_ids_sha256: str | None = None) -> dict[str, Any]:
    current = json.loads(current_path.read_text(encoding="utf-8"))
    baseline = json.loads(baseline_path.read_text(encoding="utf-8"))
    if current.get("schema") != "migration-parity/benchmark-result@1":
        raise ValueError("current result has an incompatible schema")
    if baseline.get("schema") != "migration-parity/benchmark-result@1":
        raise ValueError("baseline result has an incompatible schema")

    if cpu_refactor:
        return compare_cpu_refactor(current, baseline, current_path, baseline_path,
                                    budget, expected_ids_sha256)

    current_by_id = {item["workload_id"]: item for item in current.get("workloads", [])}
    baseline_by_id = {item["workload_id"]: item for item in baseline.get("workloads", [])}
    comparisons: list[dict[str, Any]] = []
    violations: list[dict[str, Any]] = []
    for workload_id in sorted(current_by_id):
        current_workload = current_by_id[workload_id]
        baseline_workload = baseline_by_id.get(workload_id)
        for subject_id in SUBJECTS:
            key = {"workload_id": workload_id, "subject_id": subject_id}
            if baseline_workload is None:
                comparisons.append({**key, "status": "not_comparable", "reason": "missing_baseline_workload"})
                continue
            current_subject = subject_map(current_workload).get(subject_id)
            baseline_subject = subject_map(baseline_workload).get(subject_id)
            if current_subject is None or baseline_subject is None:
                comparisons.append({**key, "status": "not_comparable", "reason": "missing_subject"})
                continue
            current_stats = latency(current_subject)
            baseline_stats = latency(baseline_subject)
            if current_stats is None or baseline_stats is None:
                comparisons.append({**key, "status": "not_comparable", "reason": "subject_not_completed"})
                continue
            current_comparable, current_reason = execution_comparability(
                current_subject, subject_id, current_stats
            )
            baseline_comparable, baseline_reason = execution_comparability(
                baseline_subject, subject_id, baseline_stats
            )
            if not current_comparable or not baseline_comparable:
                comparisons.append(
                    {
                        **key,
                        "status": "not_comparable",
                        "reason": (
                            f"current_{current_reason}"
                            if not current_comparable
                            else f"baseline_{baseline_reason}"
                        ),
                        "current_reason": current_reason,
                        "baseline_reason": baseline_reason,
                    }
                )
                continue
            current_backend = current_subject["execution"]["actual_backend"]
            baseline_backend = baseline_subject["execution"]["actual_backend"]
            if current_backend != baseline_backend:
                comparisons.append(
                    {
                        **key,
                        "status": "not_comparable",
                        "reason": "actual_backend_changed",
                        "baseline_actual_backend": baseline_backend,
                        "current_actual_backend": current_backend,
                    }
                )
                continue

            delta = current_stats["median"] / baseline_stats["median"] - 1.0
            p95_delta = current_stats["p95"] / baseline_stats["p95"] - 1.0
            baseline_se = baseline_stats["standard_deviation"] / math.sqrt(
                baseline_stats["sample_count"]
            )
            current_se = current_stats["standard_deviation"] / math.sqrt(
                current_stats["sample_count"]
            )
            standard_error = math.hypot(baseline_se, current_se)
            difference = current_stats["median"] - baseline_stats["median"]
            significant = difference > 2.0 * standard_error
            comparison = {
                **key,
                "status": "regression" if delta > budget and significant else "pass",
                "actual_backend": current_backend,
                "baseline_median_ms": baseline_stats["median"],
                "current_median_ms": current_stats["median"],
                "delta_fraction": delta,
                "baseline_p95_ms": baseline_stats["p95"],
                "current_p95_ms": current_stats["p95"],
                "p95_delta_fraction": p95_delta,
                "pooled_standard_error_ms": standard_error,
                "statistically_credible": significant,
                "budget_fraction": budget,
            }
            comparisons.append(comparison)
            if comparison["status"] == "regression":
                violations.append(comparison)

    return {
        "schema": "pillow-rs/pipeline-performance-budget@1",
        "current_result": relative(current_path),
        "baseline_result": relative(baseline_path),
        "budget_fraction": budget,
        "comparison_count": len(comparisons),
        "comparable_count": sum(item["status"] in {"pass", "regression"} for item in comparisons),
        "not_comparable_count": sum(item["status"] == "not_comparable" for item in comparisons),
        "violation_count": len(violations),
        "violations": violations,
        "comparisons": comparisons,
    }


def compare_cpu_refactor(
    current: dict[str, Any], baseline: dict[str, Any],
    current_path: Path, baseline_path: Path, budget: float,
    expected_ids_sha256: str | None,
) -> dict[str, Any]:
    """Require complete, comparable CPU evidence for the frozen workload set."""
    if not expected_ids_sha256 or not re.fullmatch(r"[0-9a-f]{64}", expected_ids_sha256):
        raise ValueError("CPU refactor comparison requires the frozen workload IDs SHA-256")
    for label, result in (("current", current), ("baseline", baseline)):
        targets = [item for item in result.get("identity", {}).get("targets", [])
                   if item.get("target_profile") == "python-cpu"]
        if len(targets) != 1:
            raise ValueError(f"{label} must identify exactly one CPU target")
        revision = targets[0].get("revision")
        if label == "baseline" and revision != CPU_REFACTOR_BASELINE:
            raise ValueError("CPU refactor baseline must be the preserved 3f9dfd403 revision")
        if label == "current" and revision == CPU_REFACTOR_BASELINE:
            raise ValueError("CPU refactor current revision must differ from the baseline")
    current_ids, baseline_ids = cpu_workload_ids(current), cpu_workload_ids(baseline)
    identities_match = (cpu_run_identity(current) is not None
                        and cpu_run_identity(current) == cpu_run_identity(baseline))
    current_by_id = {item["workload_id"]: item for item in current.get("workloads", [])}
    baseline_by_id = {item["workload_id"]: item for item in baseline.get("workloads", [])}
    current_digests = current.get("identity", {}).get("workload_input_digests", {})
    baseline_digests = baseline.get("identity", {}).get("workload_input_digests", {})
    comparisons, violations = [], []
    for workload_id in sorted(current_ids | baseline_ids):
        entry = {"workload_id": workload_id, "subject_id": "python-cpu"}
        reason = None
        if workload_id not in current_ids or workload_id not in baseline_ids:
            reason = "missing_workload"
        elif not identities_match:
            reason = "host_or_build_contract_changed_or_unproven"
        else:
            reason = cpu_workload_reason(
                current_by_id[workload_id], baseline_by_id[workload_id],
                current_digests.get(workload_id), baseline_digests.get(workload_id),
            )
        if reason:
            comparisons.append({**entry, "status": "not_comparable", "reason": reason})
            continue
        subjects = [subject_map(rows[workload_id])["python-cpu"]
                    for rows in (current_by_id, baseline_by_id)]
        stats = [latency(subject) for subject in subjects]
        policy = current_by_id[workload_id]["measurement_policy"]
        expected_samples = policy["measurement_iterations"] * policy["samples"]
        if any(stat is None or stat["sample_count"] != expected_samples
               or not all(math.isfinite(value) for value in stat.values())
               or stat["median"] <= 0 for stat in stats):
            comparisons.append({**entry, "status": "not_comparable",
                                "reason": "latency_samples_missing_or_invalid"})
            continue
        receipts = [cpu_execution_comparability(subject, stat, policy)
                    for subject, stat in zip(subjects, stats)]
        if not all(ok for ok, _ in receipts):
            comparisons.append({**entry, "status": "not_comparable",
                                "reason": next(reason for ok, reason in receipts if not ok)})
            continue
        new, old = stats
        delta = new["median"] / old["median"] - 1.0
        comparison = {**entry, "status": "regression" if delta > budget else "pass",
                      "execution_scope": policy.get("execution_scope", "compute_backend"),
                      "baseline_median_ms": old["median"], "current_median_ms": new["median"],
                      "delta_fraction": delta, "budget_fraction": budget}
        comparisons.append(comparison)
        if comparison["status"] == "regression":
            violations.append(comparison)
    complete = bool(current_ids) and current_ids == baseline_ids and (
        cpu_workload_set_digest(current_ids) == expected_ids_sha256
    )
    return {
        "schema": "pillow-rs/cpu-refactor-performance-budget@1",
        "current_result": relative(current_path), "baseline_result": relative(baseline_path),
        "budget_fraction": budget, "frozen_workload_set_matches": complete,
        "comparison_count": len(comparisons),
        "comparable_count": sum(item["status"] != "not_comparable" for item in comparisons),
        "not_comparable_count": sum(item["status"] == "not_comparable" for item in comparisons),
        "violation_count": len(violations), "violations": violations,
        "comparisons": comparisons,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--current", type=Path, default=DEFAULT_CURRENT)
    parser.add_argument("--baseline", type=Path, default=DEFAULT_BASELINE)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--budget-percent", type=float, default=5.0)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--cpu-refactor", action="store_true",
                        help="require complete same-host CPU evidence for a frozen workload set")
    parser.add_argument("--expected-ids-sha256",
                        help="SHA-256 of sorted CPU workload IDs joined with newlines")
    args = parser.parse_args()

    current_path = args.current.resolve()
    baseline_path = args.baseline.resolve()
    output_path = args.output.resolve()
    if not current_path.is_file():
        raise SystemExit(f"current result does not exist: {current_path}")
    if not baseline_path.is_file():
        raise SystemExit(f"baseline result does not exist: {baseline_path}")
    if args.expected_ids_sha256 and not args.cpu_refactor:
        parser.error("--expected-ids-sha256 requires --cpu-refactor")
    if not math.isfinite(args.budget_percent) or args.budget_percent < 0:
        parser.error("budget percent must be finite and nonnegative")
    if args.cpu_refactor and args.budget_percent > 5:
        parser.error("CPU refactor budget cannot exceed five percent")
    document = compare(current_path, baseline_path, args.budget_percent / 100.0,
                       cpu_refactor=args.cpu_refactor,
                       expected_ids_sha256=args.expected_ids_sha256)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(json.dumps(document, indent=2, sort_keys=True) + "\n")
    print(
        json.dumps(
            {
                "comparable": document["comparable_count"],
                "not_comparable": document["not_comparable_count"],
                "violations": document["violation_count"],
                "output": relative(output_path),
            },
            sort_keys=True,
        )
    )
    incomplete = args.cpu_refactor and (
        not document["frozen_workload_set_matches"] or document["not_comparable_count"] > 0
    )
    return 1 if args.check and (document["violation_count"] or incomplete) else 0


if __name__ == "__main__":
    raise SystemExit(main())
