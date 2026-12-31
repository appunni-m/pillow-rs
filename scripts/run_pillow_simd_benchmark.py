#!/usr/bin/env python3
"""Collect parity-gated x86 timings for Pillow-SIMD's material workloads.

Pillow-SIMD and Pillow share the ``PIL`` import namespace, so this driver runs
them in isolated virtual environments.  It keeps the paired Pillow and
pillow-rs measurements in one benchmark cohort and exports the second source
timing as a separate Pillow-SIMD subject.
"""
from __future__ import annotations

import argparse
from functools import lru_cache
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
from typing import Any

# The maintained runners use script-style imports for direct command execution.
# Add that directory when this module is imported by its unit tests.
_script_dir = str(Path(__file__).resolve().parent)
if _script_dir not in sys.path:
    sys.path.insert(0, _script_dir)

try:
    from docs_evidence import project_pillow, validate
    from run_migration_benchmark import (
        DEFAULT_MANIFEST,
        load_benchmarks,
        load_manifest,
        load_parity_cases,
    )
    from run_migration_parity import build_operation_index, compare_case
except ModuleNotFoundError:  # imported as ``scripts.run_pillow_simd_benchmark`` in tests
    from scripts.docs_evidence import project_pillow, validate
    from scripts.run_migration_benchmark import (
        DEFAULT_MANIFEST,
        load_benchmarks,
        load_manifest,
        load_parity_cases,
    )
    from scripts.run_migration_parity import build_operation_index, compare_case


ROOT = Path(__file__).resolve().parents[1]
WORKLOAD_IDS = (
    "pipeline-op.boxblur.material-l-noise-1024x768-radius-1",
    "pipeline-op.boxblur.material-rgb-noise-1024x768-radius-1",
    "pipeline-op.gaussianblur.material-l-noise-1024x768",
    "pipeline-op.gaussianblur.material-la-noise-1024x768",
    "pipeline-op.unsharpmask.material-rgb-noise-1024x768-radius-2",
    "pipeline-op.convert-mode-cmyk-to-rgb-1024x768",
    "pipeline-op.thumbnail.material-rgb-1024x768",
    "pipeline-op.merge.material-rgb-l-1024x768",
    "pipeline-op.posterize.material-l-noise-1024x768",
    "pipeline-op.posterize.material-rgb-noise-1024x768",
    "pipeline-op.medianfilter.material-l-noise-1024x768",
    "pipeline-op.medianfilter.material-la-noise-1024x768",
    "pipeline-op.medianfilter.material-rgb-noise-1024x768",
    "pipeline-op.maxfilter.material-rgb-noise-1024x768",
    "pipeline-op.minfilter.material-rgb-noise-1024x768",
    "pipeline-op.maxfilter.material-l-noise-1024x768",
    "pipeline-op.maxfilter.material-la-noise-1024x768",
    "pipeline-op.minfilter.material-l-noise-1024x768",
    "pipeline-op.minfilter.material-la-noise-1024x768",
    "pipeline-op.grayscale.material-rgb-noise-1024x768",
    "pipeline-op.grayscale.material-ycbcr-noise-1024x768",
    "pipeline-op.thumbnail.native-f32-1024x768",
    "pipeline-op.thumbnail.native-i32-1024x768",
    "pipeline-op.filter.material-l-noise-5x5-1024x768",
    "pipeline-op.filter.material-l-noise-flat-5x5-1024x768",
    "pipeline-op.filter.material-la-noise-5x5-1024x768",
    "pipeline-op.filter.material-la-nonmatching-5x5-1024x768",
    "pipeline-op.filter.material-la-noise-3x3-1024x768",
    "pipeline-op.filter.material-i-noise-5x5-1024x768",
    "pipeline-op.filter.material-i-bounded-noise-5x5-1024x768",
    "pipeline-op.rotate.material-rgb-nearest-noise-recovered-20261016-1024x768",
    "pipeline-op.rotate.material-rgba-nearest-37deg-noise-fill-1024x768",
    "pil-imagefilter.gaussianblur.standard",
    "pil-image-image.getchannel.materialized.l-1024x768",
    "pil-image-image.getchannel.materialized.rgb-1024x768",
    "pil-image-image.getchannel.materialized.la-1024x768",
    "pil-image-image.getchannel.materialized.rgba-1024x768",
)
PILLOW_VERSION = "12.1.1"
PILLOW_SIMD_VERSION = "12.1.1.post0"


def select_workload_ids(requested: list[str] | None) -> list[str]:
    """Return the full catalog or a validated subset in canonical order."""

    if not requested:
        return list(WORKLOAD_IDS)
    if len(set(requested)) != len(requested):
        raise ValueError("Pillow-SIMD workload IDs must not be repeated")
    unknown = sorted(set(requested) - set(WORKLOAD_IDS))
    if unknown:
        raise ValueError(f"unknown Pillow-SIMD workload IDs: {unknown}")
    selected = set(requested)
    return [workload_id for workload_id in WORKLOAD_IDS if workload_id in selected]


def output_paths(
    requested_output: Path | None,
    requested_workloads: list[str] | None,
) -> tuple[Path, Path]:
    """Keep partial cohorts and their intermediate reports separate from full runs."""

    default_root = ROOT / "build" / "migration-parity"
    if not requested_workloads:
        return (
            requested_output or default_root / "pillow-simd-public-snapshot.json",
            default_root,
        )
    workload_ids = select_workload_ids(requested_workloads)
    if requested_output is None:
        selection_hash = hashlib.sha256("\n".join(workload_ids).encode()).hexdigest()[:12]
        requested_output = default_root / f"pillow-simd-selected-{selection_hash}.json"
    artifact_root = requested_output.with_suffix("").with_name(
        f"{requested_output.stem}.artifacts"
    )
    return requested_output, artifact_root


@lru_cache(maxsize=1)
def workload_contracts() -> dict[str, dict[str, Any]]:
    manifest = load_manifest(DEFAULT_MANIFEST)
    workloads, _, _ = load_benchmarks(manifest)
    by_id = workloads
    missing = [workload_id for workload_id in WORKLOAD_IDS if workload_id not in by_id]
    if missing:
        raise ValueError(f"Pillow-SIMD benchmark workloads are missing: {missing}")
    selected = {workload_id: by_id[workload_id] for workload_id in WORKLOAD_IDS}
    invalid = [
        workload_id
        for workload_id, item in selected.items()
        if item["input"]["kind"] != "parity_case"
        or item["measurement"]["correctness_gate"] != "parity_pass"
        or item["context"].get("size") != [1024, 768]
    ]
    if invalid:
        raise ValueError(
            "Pillow-SIMD comparisons require full-size parity-backed workloads: "
            f"{invalid}"
        )
    return selected


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
def run_source_cohort(
    *,
    source_python: str,
    source_name: str,
    source_version: str,
    oracle_python: str,
    output: Path,
    workload_ids: list[str],
    attestation_output: Path | None = None,
) -> dict[str, Any]:
    env = os.environ.copy()
    env.update(
        {
            "MIGRATION_BENCHMARK_COHORT": "pillow-simd",
            "MIGRATION_BENCHMARK_BACKENDS": "cpu,simd",
            "MIGRATION_ORACLE_PYTHON": oracle_python,
            "MIGRATION_ORACLE_NAME": "Pillow",
            "MIGRATION_ORACLE_VERSION": PILLOW_VERSION,
            "MIGRATION_BENCHMARK_SOURCE_PYTHON": source_python,
            "MIGRATION_BENCHMARK_SOURCE_NAME": source_name,
            "MIGRATION_BENCHMARK_SOURCE_VERSION": source_version,
        }
    )
    command = [
        sys.executable,
        str(ROOT / "scripts" / "run_migration_benchmark.py"),
        "--manifest",
        str(DEFAULT_MANIFEST),
        "--output",
        str(output),
    ]
    for workload_id in workload_ids:
        command.extend(("--workload-id", workload_id))
    if attestation_output is not None:
        command.extend(("--attestation-output", str(attestation_output)))
    completed = subprocess.run(
        command,
        cwd=ROOT,
        env=env,
        check=False,
        text=True,
        capture_output=True,
    )
    if completed.returncode:
        detail = (completed.stderr or completed.stdout)[-4000:]
        raise RuntimeError(f"{source_name} benchmark run failed: {detail}")
    result = json.loads(output.read_text(encoding="utf-8"))
    validate_run(result, source_name, source_version, workload_ids)
    return result


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
def validate_run(
    result: dict[str, Any],
    source_name: str,
    source_version: str,
    workload_ids: list[str],
) -> None:
    if not isinstance(result, dict):
        raise ValueError(f"{source_name} result is not an object")
    identity = result.get("identity", {})
    if not isinstance(identity, dict):
        raise ValueError(f"{source_name} result omitted its benchmark identity")
    oracles = identity.get("oracles", [])
    if not isinstance(oracles, list):
        raise ValueError(f"{source_name} result omitted its benchmark identity")
    if result.get("schema") != "migration-parity/benchmark-result@1":
        raise ValueError(f"{source_name} result has an unknown benchmark schema")
    if result.get("status") != "completed" or not oracles or not isinstance(oracles[0], dict) or (
        oracles[0].get("name"), oracles[0].get("version")
    ) != ("Pillow", PILLOW_VERSION):
        raise ValueError(
            f"{source_name} result identity/status is invalid: expected parity oracle "
            f"Pillow {PILLOW_VERSION}"
        )
    workloads = result.get("workloads")
    if not isinstance(workloads, list) or [
        item.get("workload_id") if isinstance(item, dict) else None
        for item in workloads
    ] != workload_ids:
        raise ValueError(f"{source_name} result changed the selected workload set")
    timed_source_id = "pillow-simd" if source_name == "Pillow-SIMD" else "pillow"
    active_target_profiles = {
        item.get("target_profile")
        for item in identity.get("targets", [])
        if isinstance(item, dict) and isinstance(item.get("target_profile"), str)
    }
    required_cohort_profiles = {"python-cpu", "python-simd"}
    if active_target_profiles != required_cohort_profiles:
        raise ValueError(
            f"{source_name} result has an unexpected target profile set: "
            f"expected {sorted(required_cohort_profiles)}, "
            f"observed {sorted(active_target_profiles)}"
        )
    contracts = workload_contracts()
    for workload in workloads:
        correctness = workload.get("correctness", {})
        if correctness.get("outcome") != "pass":
            raise ValueError(
                f"{source_name} parity gate failed for {workload['workload_id']}"
            )
        workload_id = workload["workload_id"]
        contract = contracts.get(workload_id)
        if contract is None:
            raise ValueError(
                f"{source_name} result includes an undeclared workload: {workload_id}"
            )
        declared_target_profiles = {
            subject["id"]
            for subject in contract["subjects"]
            if subject["kind"] == "target_profile"
        }
        expected_target_profiles = active_target_profiles & declared_target_profiles
        expected_subject_kinds = {
            timed_source_id: "oracle",
            **{profile: "target_profile" for profile in expected_target_profiles},
        }
        raw_subjects = workload["subjects"]
        subjects = {item["id"]: item for item in raw_subjects}
        expected_subject_ids = set(expected_subject_kinds)
        if len(subjects) != len(raw_subjects) or set(subjects) != expected_subject_ids:
            raise ValueError(
                f"{source_name} result has an unexpected subject set for {workload_id}: "
                f"expected {sorted(expected_subject_ids)}, observed {sorted(subjects)}"
            )
        unexpected_kinds = {
            subject_id: subjects[subject_id].get("kind")
            for subject_id, expected_kind in expected_subject_kinds.items()
            if subjects[subject_id].get("kind") != expected_kind
        }
        if unexpected_kinds:
            raise ValueError(
                f"{source_name} result has unexpected subject kinds for {workload_id}: "
                f"{unexpected_kinds}"
            )
        if any(subjects[name]["status"] != "completed" for name in subjects):
            raise ValueError(
                f"{source_name} has an incomplete subject for {workload_id}"
            )


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
def compact_differences(differences: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Keep benchmark compatibility notes bounded while comparing full values."""

    return [
        {
            key: difference[key]
            for key in ("path", "kind", "message")
            if key in difference
        }
        for difference in differences[:3]
    ]


def compare_source_compatibility(
    case: dict[str, Any],
    pillow_source: dict[str, Any],
    pillow_simd_source: dict[str, Any],
    operation_index: dict[tuple[str, str], dict[str, Any]],
) -> tuple[str, list[dict[str, Any]]]:
    """Apply the declared observation comparator to the two source outputs."""

    return compare_case(case, pillow_source, pillow_simd_source, operation_index)


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
def run_source_adapter(
    python_path: str,
    source_name: str,
    source_version: str,
    cases: list[dict[str, Any]],
) -> dict[str, dict[str, Any]]:
    """Run a source adapter with PostgreSQL cases and transient result transport."""

    env = os.environ.copy()
    env.update(
        {
            "MIGRATION_ORACLE_NAME": source_name,
            "MIGRATION_ORACLE_VERSION": source_version,
            "MIGRATION_PARITY_BENCHMARK_ADAPTER": "0",
            "MIGRATION_PARITY_INPUT_STORE": "postgres",
            "PYTHONDONTWRITEBYTECODE": "1",
        }
    )
    env.pop("MIGRATION_PARITY_TIMED_SOURCE", None)
    for name in (
        "MIGRATION_PARITY_EXECUTION_OUTPUT",
        "MIGRATION_GPU_WGSL_COVERAGE_OUTPUT",
        "MIGRATION_EXECUTION_ATTESTATION_OUTPUT",
        "MIGRATION_PRODUCER_ATTESTATION_OUTPUT",
    ):
        env.pop(name, None)
    env.pop("PYTHONPATH", None)
    completed = subprocess.run(
        [python_path, str(ROOT / "scripts" / "run_migration_parity.py"), "--side", "source"],
        cwd=ROOT,
        env=env,
        check=False,
        text=True,
        input=json.dumps(cases, separators=(",", ":")),
        capture_output=True,
        timeout=7200,
    )
    if completed.returncode:
        detail = completed.stderr.strip().replace("\n", " ")[-3000:]
        raise RuntimeError(f"{source_name} source adapter failed: {detail}")
    try:
        envelope = json.loads(completed.stdout)
    except json.JSONDecodeError as exc:
        raise RuntimeError(f"{source_name} source adapter returned invalid JSON") from exc
    if not isinstance(envelope, dict) or set(envelope) != {"identity", "results"}:
        raise RuntimeError(f"{source_name} source adapter returned an invalid envelope")
    identity = envelope["identity"]
    if (
        not isinstance(identity, dict)
        or identity.get("side") != "source"
        or identity.get("implementation") != source_name
        or identity.get("version") != source_version
    ):
        raise RuntimeError(f"{source_name} source adapter identity did not match")
    expected_ids = [case["case_id"] for case in cases]
    results = envelope["results"]
    if not isinstance(results, list) or any(
        not isinstance(item, dict) for item in results
    ) or [item.get("case_id") for item in results] != expected_ids:
        raise RuntimeError(f"{source_name} source adapter returned the wrong case set")
    if any(item.get("status") != "completed" for item in results):
        raise RuntimeError(f"{source_name} source adapter left selected cases not run")
    return {item["case_id"]: item for item in results}


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
def run_source_compatibility(
    *,
    pillow_python: str,
    pillow_simd_python: str,
    workload_ids: list[str],
) -> tuple[dict[str, dict[str, Any]], str]:
    """Compare Pillow-SIMD with Pillow in memory before using its timings."""

    manifest_data = load_manifest(DEFAULT_MANIFEST)
    workloads = workload_contracts()
    selected_case_ids: list[str] = []
    for workload_id in workload_ids:
        workload = workloads.get(workload_id)
        if workload is None:
            raise ValueError(
                f"Pillow-SIMD compatibility has an unknown workload: {workload_id}"
            )
        if not any(
            subject["kind"] == "target_profile"
            and subject["id"] in {"python-cpu", "python-simd"}
            for subject in workload["subjects"]
        ):
            raise ValueError(
                f"Pillow-SIMD compatibility workload has no CPU/SIMD profile: {workload_id}"
            )
        case_id = workload["input"]["case_id"]
        if case_id not in selected_case_ids:
            selected_case_ids.append(case_id)
    cases_by_id, _case_digests, _snapshot_digest = load_parity_cases(
        manifest_data, selected_case_ids
    )
    cases = [cases_by_id[case_id] for case_id in selected_case_ids]
    pillow_results = run_source_adapter(
        pillow_python, "Pillow", PILLOW_VERSION, cases
    )
    simd_results = run_source_adapter(
        pillow_simd_python, "Pillow-SIMD", PILLOW_SIMD_VERSION, cases
    )
    operation_index = build_operation_index(manifest_data)
    compatibility_by_case: dict[str, dict[str, Any]] = {}
    for case in cases:
        case_id = case["case_id"]
        outcome, differences = compare_source_compatibility(
            case,
            pillow_results[case_id],
            simd_results[case_id],
            operation_index,
        )
        if outcome == "not_run":
            outcome = "not_proven"
        if outcome not in {"pass", "fail", "not_proven"}:
            raise RuntimeError(
                f"source comparison returned an invalid outcome for {case_id}: {outcome}"
            )
        compatibility_by_case[case_id] = {
            "outcome": outcome,
            "differences": compact_differences(differences),
        }
    compatibility = {
        workload_id: compatibility_by_case[workloads[workload_id]["input"]["case_id"]]
        for workload_id in workload_ids
    }
    source_identity = {
        "reference": {"name": "Pillow", "version": PILLOW_VERSION},
        "subject": {"name": "Pillow-SIMD", "version": PILLOW_SIMD_VERSION},
        "case_ids": selected_case_ids,
    }
    compatibility_digest = hashlib.sha256(
        json.dumps(
            {"identity": source_identity, "results": compatibility},
            sort_keys=True,
            separators=(",", ":"),
        ).encode("utf-8")
    ).hexdigest()
    return compatibility, compatibility_digest


def gate_pillow_simd_suite_comparisons(
    result: dict[str, Any],
    source_compatibility: dict[str, dict[str, Any]],
) -> None:
    """Withhold suite ratios that include Pillow-SIMD-incompatible timings."""

    for suite in result.get("suites", []):
        members = suite.get("members", [])
        for comparison in suite.get("comparisons", []):
            if comparison.get("baseline_subject") != "pillow-simd":
                continue

            excluded_ids = {
                item.get("workload_id")
                for item in comparison.get("excluded_members", [])
            }
            timing_common_ids = [
                member["workload_id"]
                for member in members
                if member.get("workload_id") not in excluded_ids
            ]
            compatibility_excluded = []
            for workload_id in timing_common_ids:
                evidence = source_compatibility.get(workload_id)
                outcome = evidence.get("outcome") if isinstance(evidence, dict) else None
                if outcome != "pass":
                    compatibility_excluded.append(
                        {
                            "workload_id": workload_id,
                            "outcome": outcome if isinstance(outcome, str) else "missing",
                        }
                    )

            if compatibility_excluded:
                comparison["ratio"] = None
                comparison["status"] = "not_comparable"


def append_github_failure_summary(source_name: str, detail: object) -> None:
    """Expose concise benchmark failure context on public Actions run summaries."""
    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not summary_path:
        return
    text = str(detail).strip()[-5000:].replace("```", "` ` `")
    with Path(summary_path).open("a", encoding="utf-8") as summary:
        summary.write(f"### {source_name} benchmark failed\n\n```text\n{text}\n```\n")


def append_github_source_compatibility_summary(
    source_compatibility: dict[str, dict[str, Any]],
) -> None:
    """Show baseline output incompatibilities without turning them into target failures."""

    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not summary_path:
        return
    incompatible = [
        (workload, result.get("outcome", "not_proven"))
        for workload, result in sorted(source_compatibility.items())
        if result.get("outcome") != "pass"
    ]
    with Path(summary_path).open("a", encoding="utf-8") as summary:
        summary.write(
            "### Pillow-SIMD source compatibility\n\n"
            "pillow-rs correctness remains gated against regular Pillow. "
            "Pillow-SIMD speed ratios require exact source-output compatibility.\n\n"
        )
        if incompatible:
            summary.write("| Workload | Pillow-SIMD compatibility |\n| --- | --- |\n")
            for workload, outcome in incompatible:
                summary.write(f"| {workload} | {outcome} |\n")
        else:
            summary.write("All selected Pillow-SIMD outputs matched regular Pillow.\n")


def combine_results(
    pillow: dict[str, Any],
    pillow_simd: dict[str, Any],
    source_digest: str,
    *,
    source_compatibility: dict[str, dict[str, Any]] | None = None,
    workload_ids: list[str] | None = None,
) -> dict[str, Any]:
    """Build one x86 comparison snapshot with a version-matched Pillow baseline."""
    first_identity = pillow["identity"]
    simd_identity = pillow_simd["identity"]
    selected_workloads = select_workload_ids(workload_ids)
    if source_compatibility is None:
        raise ValueError("Pillow-SIMD source compatibility evidence is required")
    if set(source_compatibility) != set(selected_workloads):
        raise ValueError("Pillow-SIMD compatibility evidence does not match the selected workload set")
    if first_identity["targets"] != simd_identity["targets"]:
        raise ValueError("Pillow and Pillow-SIMD target identities differ")
    for key in ("manifest", "inputs", "assets"):
        if first_identity.get(key) != simd_identity.get(key):
            raise ValueError(f"Pillow and Pillow-SIMD {key} differ")
    if pillow["environment"] != pillow_simd["environment"]:
        raise ValueError("Pillow and Pillow-SIMD measurements use different hosts")
    pillow_workloads = [w["workload_id"] for w in pillow["workloads"]]
    pillow_simd_workloads = [w["workload_id"] for w in pillow_simd["workloads"]]
    if pillow_workloads != selected_workloads or pillow_simd_workloads != selected_workloads:
        raise ValueError("source reports do not exactly match the selected workload set")
    if pillow_workloads != pillow_simd_workloads:
        raise ValueError("Pillow and Pillow-SIMD measurements use different workloads")

    snapshot = project_pillow(pillow)
    simd_snapshot = project_pillow(pillow_simd)
    normal_rows = {(row["workload"], row["subject"]): row for row in snapshot["rows"]}
    simd_rows = {(row["workload"], row["subject"]): row for row in simd_snapshot["rows"]}
    for workload in selected_workloads:
        normal_workload = next(w for w in pillow["workloads"] if w["workload_id"] == workload)
        simd_workload = next(w for w in pillow_simd["workloads"] if w["workload_id"] == workload)
        if normal_workload["context"] != simd_workload["context"] or normal_workload["measurement_policy"] != simd_workload["measurement_policy"]:
            raise ValueError(f"comparison conditions differ for {workload}")
        row = simd_rows.get((workload, "pillow-simd")) or simd_rows.get(
            (workload, "pillow")
        )
        if row is None:
            raise ValueError(f"Pillow-SIMD timing is missing for {workload}")
        normal_baseline = normal_rows.get((workload, "pillow"))
        if normal_baseline is None:
            raise ValueError(f"Pillow timing is missing for {workload}")
        for field in ("policy", "context", "sample_unit", "sample_count"):
            if normal_baseline[field] != row[field]:
                raise ValueError(f"Pillow and Pillow-SIMD {field} differ for {workload}")
        compatibility = source_compatibility.get(workload)
        if compatibility is None:
            raise ValueError(f"Pillow-SIMD compatibility is missing for {workload}")
        outcome = compatibility.get("outcome", "not_proven")
        if outcome not in {"pass", "fail", "not_proven"}:
            raise ValueError(
                f"invalid Pillow-SIMD compatibility outcome for {workload}: {outcome}"
            )
        row = dict(
            row,
            subject="pillow-simd",
            comparison_group="default",
            correctness=f"Pillow-SIMD compatibility: {outcome}",
        )
        snapshot["rows"].append(row)

    snapshot["measured_at"] = max(snapshot["measured_at"], simd_snapshot["measured_at"])
    snapshot["run_id"] = f"{first_identity['run_id']}+{simd_identity['run_id']}"
    snapshot["source_sha256"] = source_digest
    incompatible = sorted(
        workload
        for workload, compatibility in source_compatibility.items()
        if compatibility.get("outcome") == "fail"
    )
    not_proven = sorted(
        workload
        for workload, compatibility in source_compatibility.items()
        if compatibility.get("outcome") == "not_proven"
    )
    snapshot["policy_status"] = (
        "Paired x86 cohort; pillow-rs CPU/SIMD correctness is gated against regular "
        "Pillow 12.1.1. Pillow-SIMD timings are compared only where its outputs also "
        "match regular Pillow."
    )
    snapshot["notes"] = [
        "This x86-only cohort compares pillow-rs CPU/SIMD, ordinary Pillow 12.1.1, and Pillow-SIMD 12.1.1.post0 on identical workloads and measurement policies.",
        "Pillow-SIMD and Pillow were run in separate virtual environments because both install the PIL namespace. pillow-rs CPU/SIMD parity uses regular Pillow; Pillow-SIMD compatibility is checked separately and incompatible baseline cells remain visible with their speed ratios withheld.",
        (
            f"The matched cohort covers {len(selected_workloads)} full-size, parity-backed workflow IDs: "
            f"{sum(workload.startswith('pipeline-op.') for workload in selected_workloads)} pipeline-op workloads, "
            "the established RGB GaussianBlur case, and getchannel in L, LA, RGB, and RGBA. "
            "Each measured source uses the same input and measurement policy per workflow; target profiles appear only when declared by that workload."
            if len(selected_workloads) == len(WORKLOAD_IDS)
            else (
                f"This focused cohort contains only these {len(selected_workloads)} selected workload(s): "
                f"{', '.join(selected_workloads)}. Omitted workloads were not measured and receive no performance conclusion."
            )
        ),
        "This cohort uses the Pillow-SIMD default SSE4 build. It is not comparable with the Apple ARM measurements on the main benchmark page.",
        *(
            [
                f"Pillow-SIMD output differed from regular Pillow on {len(incompatible)} workload(s); those baseline cells are retained and no Pillow-SIMD speed ratio is accepted: {', '.join(incompatible)}."
            ]
            if incompatible
            else ["Pillow-SIMD outputs matched regular Pillow on every selected workload."]
        ),
        *(
            [
                f"Pillow-SIMD compatibility was not proven on {len(not_proven)} workload(s); those baseline cells remain visible and no speed ratio is accepted: {', '.join(not_proven)}."
            ]
            if not_proven
            else []
        ),
    ]
    snapshot["cohorts"] = [
        {
            "id": "pillow",
            "run_id": first_identity["run_id"],
            "version": PILLOW_VERSION,
        },
        {
            "id": "pillow-simd",
            "run_id": simd_identity["run_id"],
            "version": PILLOW_SIMD_VERSION,
            "compatibility_outcome": (
                "not_proven" if not_proven else "fail" if incompatible else "pass"
            ),
        },
    ]
    snapshot.update(
        schema="public-docs/benchmark-snapshot@1",
        repository="appunni-m/pillow-rs",
        source_sha256=source_digest,
        selection={
            "workload_ids": selected_workloads,
            "complete_catalog": set(selected_workloads) == set(WORKLOAD_IDS),
        },
    )
    return snapshot


# VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pillow-python", default=os.environ.get("PILLOW_ORACLE_PYTHON"))
    parser.add_argument("--pillow-simd-python", default=os.environ.get("PILLOW_SIMD_PYTHON"))
    parser.add_argument(
        "--workload-id",
        action="append",
        dest="workload_ids",
        help="Measure only this declared workload ID; repeat to select more than one. Defaults to the full cohort.",
    )
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if not args.pillow_python or not args.pillow_simd_python:
        parser.error("set PILLOW_ORACLE_PYTHON and PILLOW_SIMD_PYTHON to isolated interpreter paths")
    if platform.machine().lower() not in {"x86_64", "amd64"}:
        raise SystemExit("Pillow-SIMD comparison benchmarks require an x86_64 host")
    try:
        ids = select_workload_ids(args.workload_ids)
    except ValueError as error:
        parser.error(str(error))
    workloads = workload_contracts()
    output, root = output_paths(args.output, args.workload_ids)
    output.parent.mkdir(parents=True, exist_ok=True)
    root.mkdir(parents=True, exist_ok=True)
    pillow_result_path = root / "benchmark-result-pillow.json"
    try:
        pillow_result = run_source_cohort(
            source_python=args.pillow_python,
            source_name="Pillow",
            source_version=PILLOW_VERSION,
            oracle_python=args.pillow_python,
            output=pillow_result_path,
            workload_ids=ids,
            attestation_output=root / "benchmark-attestation-pillow.json",
        )
    except Exception as error:
        append_github_failure_summary("Pillow", error)
        raise
    pillow_simd_result_path = root / "benchmark-result-pillow-simd.json"
    try:
        pillow_simd_result = run_source_cohort(
            source_python=args.pillow_simd_python,
            source_name="Pillow-SIMD",
            source_version=PILLOW_SIMD_VERSION,
            oracle_python=args.pillow_python,
            output=pillow_simd_result_path,
            workload_ids=ids,
            attestation_output=root / "benchmark-attestation-pillow-simd.json",
        )
    except Exception as error:
        append_github_failure_summary("Pillow-SIMD", error)
        raise
    source_compatibility, compatibility_digest = run_source_compatibility(
        pillow_python=args.pillow_python,
        pillow_simd_python=args.pillow_simd_python,
        workload_ids=ids,
    )
    gate_pillow_simd_suite_comparisons(pillow_simd_result, source_compatibility)
    pillow_simd_result_path.write_text(
        json.dumps(pillow_simd_result, indent=2) + "\n", encoding="utf-8"
    )
    append_github_source_compatibility_summary(source_compatibility)
    source_files = [
        pillow_result_path,
        pillow_simd_result_path,
    ]
    digest = hashlib.sha256(
        b"".join(path.name.encode() + path.read_bytes() for path in source_files)
        + compatibility_digest.encode("ascii")
    ).hexdigest()
    snapshot = combine_results(
        pillow_result,
        pillow_simd_result,
        digest,
        source_compatibility=source_compatibility,
        workload_ids=ids,
    )
    validate(snapshot, "appunni-m/pillow-rs")
    output.write_text(json.dumps(snapshot, indent=2) + "\n", encoding="utf-8")
    print(
        json.dumps(
            {
                "status": "completed",
                "workloads": len(ids),
                "workload_ids": ids,
                "target_profiles": sorted(
                    {
                        subject["id"]
                        for workload_id in ids
                        for subject in workloads[workload_id]["subjects"]
                        if subject["kind"] == "target_profile"
                    }
                ),
                "output": str(output),
                "pillow_simd_compatible": sum(
                    result["outcome"] == "pass"
                    for result in source_compatibility.values()
                ),
                "pillow_simd_incompatible": sum(
                    result["outcome"] == "fail"
                    for result in source_compatibility.values()
                ),
            }
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
