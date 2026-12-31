#!/usr/bin/env python3
"""Run the complete safe test campaign across every supported target lane.

The Python parity adapter selects one target backend per process, so a single
parity process cannot honestly exercise CPU, SIMD, and GPU at once.  This
orchestrator keeps the campaign as one maintained command while running the
active corpus once per backend.  It also sends the same public corpus through
Node WASM and a real browser WASM page. The aggregate report is emitted on
stdout; parity cases and run outputs are not written to local files.

GPU is gated by one fixed, strict public parity case, then the full GPU corpus
is requested by default with a separate hard deadline. Adapter absence is
recorded as explicitly skipped/not proven. A timeout, crash, parity mismatch,
or other real GPU failure remains fatal. Full SIMD/GPU parity lanes run the
same cases as CPU and allow declared CPU fallback. Dedicated strict targets
audit native backend coverage; this compact campaign does not store execution
receipts and reports backend use as unproven.
Every child lane starts in its own process group so a native driver wedge
cannot outlive the lane deadline.
"""

from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_MANIFEST = ROOT / "pillow-rs" / "tests" / "fixtures" / "manifest.yaml"
DEFAULT_TIMEOUT_SECONDS = 7200
GPU_SMOKE_TIMEOUT_SECONDS = 180
GPU_FULL_TIMEOUT_SECONDS = 300
PROCESS_REAP_TIMEOUT_SECONDS = 10
GIT_COMMAND_TIMEOUT_SECONDS = 10
GPU_SMOKE_CASE = "PIL.ImageFilter.GaussianBlur.nuanced.backend-noise-l-65x47-radius-2"
GPU_FULL_DISABLED_REASON = (
    "full GPU parity was disabled explicitly; the bounded smoke gate passed, "
    "but the full GPU corpus remains not proven"
)
BACKENDS = ("cpu", "simd")
TARGET_PARITY_LANES = (
    ("parity-cpu", "cpu"),
    ("parity-simd", "simd"),
    ("parity-gpu", "gpu"),
)
def now() -> str:
    return _dt.datetime.now(_dt.timezone.utc).isoformat().replace("+00:00", "Z")


def git_revision() -> str:
    returncode, stdout, _stderr, timed_out = run_command(
        ["git", "rev-parse", "HEAD"],
        timeout_seconds=GIT_COMMAND_TIMEOUT_SECONDS,
    )
    if returncode == 0 and not timed_out:
        return stdout.strip()
    return "unknown"


def process_group_options() -> dict[str, Any]:
    """Return platform options that isolate one complete child lane."""

    if os.name == "nt":
        return {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP}
    return {"start_new_session": True}


def kill_process_group(process: subprocess.Popen[str]) -> None:
    """Hard-stop the child and all descendants in its isolated group."""

    if os.name == "nt":
        try:
            killer = subprocess.Popen(
                ["taskkill", "/PID", str(process.pid), "/T", "/F"],
                cwd=ROOT,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                **process_group_options(),
            )
        except OSError:
            process.kill()
            return
        try:
            killer.communicate(timeout=PROCESS_REAP_TIMEOUT_SECONDS)
        except subprocess.TimeoutExpired:
            killer.kill()
            killer.communicate(timeout=PROCESS_REAP_TIMEOUT_SECONDS)
        return
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass


def reap_timed_out_process(
    process: subprocess.Popen[str],
) -> tuple[str, str]:
    """Kill the isolated group and reap its direct child without waiting forever."""

    kill_process_group(process)
    try:
        return process.communicate(timeout=PROCESS_REAP_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired:
        process.kill()
        try:
            return process.communicate(timeout=PROCESS_REAP_TIMEOUT_SECONDS)
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError(
                "timed-out process group did not exit after hard termination"
            ) from exc


def run_command(
    command: list[str],
    *,
    env: dict[str, str] | None = None,
    timeout_seconds: int,
) -> tuple[int, str, str, bool]:
    """Run one maintained make/npm lane with a bounded process lifetime."""

    merged_env = os.environ.copy()
    if env:
        merged_env.update(env)
    if timeout_seconds <= 0:
        raise ValueError("command timeout must be positive")
    process = subprocess.Popen(
        command,
        cwd=ROOT,
        env=merged_env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        **process_group_options(),
    )
    try:
        stdout, stderr = process.communicate(timeout=timeout_seconds)
    except subprocess.TimeoutExpired:
        stdout, stderr = reap_timed_out_process(process)
        return 124, stdout, stderr, True
    return process.returncode, stdout, stderr, False


def parity_lane_timeout(
    backend: str, *, requested_seconds: int, smoke: bool
) -> int:
    """Return the outer deadline for one parity lane."""

    if requested_seconds <= 0:
        raise ValueError("parity lane timeout must be positive")
    if backend != "gpu":
        return requested_seconds
    hard_limit = GPU_SMOKE_TIMEOUT_SECONDS if smoke else GPU_FULL_TIMEOUT_SECONDS
    return min(requested_seconds, hard_limit)










def public_case_scope(requested: list[str] | None) -> dict[str, Any]:
    """Describe the selected scope without reading parity files."""

    requested_ids = sorted(set(requested or []))
    return {
        "kind": "public-parity-corpus",
        "selection": "explicit-case-filter" if requested_ids else "all-public-cases",
        "selected": len(requested_ids) if requested_ids else None,
        "case_ids_sha256": (
            hashlib.sha256(("\n".join(requested_ids) + "\n").encode()).hexdigest()
            if requested_ids
            else None
        ),
        "filter": requested_ids or None,
    }


def scope_with_execution(scope: dict[str, Any], *, executed: int, pending: int = 0) -> dict[str, Any]:
    result = dict(scope)
    result["executed"] = executed
    result["pending"] = pending
    return result










PIPELINE_SUMMARY_FIELDS = {
    "pipeline_applicable_cases",
    "pipeline_complete_cases",
    "pipeline_missing_receipt_cases",
    "pipeline_partial_receipt_cases",
    "pipeline_not_applicable_cases",
    "pipeline_indeterminate_cases",
}










def lane_record(
    *,
    lane_id: str,
    kind: str,
    backend: str | None,
    command: list[str],
    status: str,
    returncode: int | None,
    summary: dict[str, Any] | None = None,
    scope: dict[str, Any] | None = None,
    shader_coverage: dict[str, Any] | None = None,
    capabilities: dict[str, Any] | None = None,
    timed_out: bool = False,
    reason: str | None = None,
) -> dict[str, Any]:
    record: dict[str, Any] = {
        "lane_id": lane_id,
        "kind": kind,
        "backend": backend,
        "command": command,
        "status": status,
        "returncode": returncode,
        "timed_out": timed_out,
    }
    if summary is not None:
        record["summary"] = summary
    if scope is not None:
        record["scope"] = scope
    if shader_coverage is not None:
        record["shader_coverage"] = shader_coverage
    if capabilities is not None:
        record["capabilities"] = capabilities
    if reason is not None:
        record["reason"] = reason
    return record


def backend_coverage_report(lanes: list[dict[str, Any]]) -> dict[str, Any]:
    """Classify target backend proof independently from public parity status.

    A public parity pass only proves that serialized Pillow observations agree;
    it does not prove that a requested target backend produced those values.
    Keep this verdict explicit so a normal fallback lane cannot be presented as
    complete backend coverage.  The report requires the current terminal-bit
    summary shape; legacy summaries remain readable in diagnostic validators but
    cannot establish a current backend-coverage claim.
    """

    by_lane = {
        lane.get("lane_id"): lane
        for lane in lanes
        if isinstance(lane, dict) and isinstance(lane.get("lane_id"), str)
    }
    target_lanes: list[dict[str, Any]] = []
    for lane_id, expected_backend in TARGET_PARITY_LANES:
        lane = by_lane.get(lane_id)
        scope = lane.get("scope", {}) if isinstance(lane, dict) else {}
        selected = scope.get("selected", 0) if isinstance(scope, dict) else 0
        if type(selected) is not int or selected < 0:
            selected = 0
        evidence = lane.get("execution_evidence") if isinstance(lane, dict) else None
        summary = evidence.get("summary") if isinstance(evidence, dict) else None
        reasons: list[str] = []
        terminal_complete_receipts = 0
        terminal_incomplete_cases = 0
        not_recorded_cases = 0
        pipeline_applicable_cases = 0
        pipeline_complete_cases = 0
        pipeline_missing_receipt_cases = 0
        pipeline_partial_receipt_cases = 0
        pipeline_not_applicable_cases = 0
        pipeline_indeterminate_cases = 0
        actual_backend_counts: dict[str, int] = {}
        fallback_reason_counts: dict[str, int] = {}

        if not isinstance(lane, dict) or lane.get("status") != "passed":
            reasons.append("public parity lane did not pass")
        if (
            not isinstance(evidence, dict)
            or evidence.get("status") != "measured"
            or not isinstance(summary, dict)
        ):
            reasons.append("terminal execution evidence is missing")
            # Without a valid sidecar, the selected cases cannot be assigned
            # to either the pipeline-applicable or not-applicable cohort.
            # Preserve them as indeterminate so the emitted partition remains
            # complete while the lane stays explicitly not proven.
            pipeline_indeterminate_cases = selected
        else:
            required_summary = {
                "selected",
                "receipt_cases",
                "not_recorded_cases",
                "completed_receipts",
                "terminal_complete_receipts",
                "terminal_incomplete_cases",
                "actual_backend_counts",
                "fallback_reason_counts",
            }
            if not required_summary.issubset(summary):
                reasons.append("terminal-complete summary is missing")
            else:
                terminal_complete_receipts = summary["terminal_complete_receipts"]
                terminal_incomplete_cases = summary["terminal_incomplete_cases"]
                not_recorded_cases = summary["not_recorded_cases"]
                if PIPELINE_SUMMARY_FIELDS.issubset(summary):
                    pipeline_applicable_cases = summary[
                        "pipeline_applicable_cases"
                    ]
                    pipeline_complete_cases = summary["pipeline_complete_cases"]
                    pipeline_missing_receipt_cases = summary[
                        "pipeline_missing_receipt_cases"
                    ]
                    pipeline_partial_receipt_cases = summary[
                        "pipeline_partial_receipt_cases"
                    ]
                    pipeline_not_applicable_cases = summary[
                        "pipeline_not_applicable_cases"
                    ]
                    pipeline_indeterminate_cases = summary[
                        "pipeline_indeterminate_cases"
                    ]
                else:
                    # Keep old normalized artifacts readable for diagnostics.
                    # Their single no-receipt bucket cannot establish that a
                    # case was outside the pipeline, so retain the old strict
                    # proof interpretation until a schema-2 sidecar is run.
                    pipeline_applicable_cases = selected
                    pipeline_complete_cases = terminal_complete_receipts
                    pipeline_missing_receipt_cases = not_recorded_cases
                    pipeline_partial_receipt_cases = terminal_incomplete_cases
                actual_backend_counts = dict(summary["actual_backend_counts"])
                fallback_reason_counts = dict(summary["fallback_reason_counts"])
                if terminal_complete_receipts == 0 and pipeline_applicable_cases:
                    reasons.append("no terminal-complete receipt")
                if terminal_incomplete_cases:
                    reasons.append(
                        f"{terminal_incomplete_cases} cases lack terminal-complete receipts"
                    )
                if pipeline_missing_receipt_cases:
                    reasons.append(
                        f"{pipeline_missing_receipt_cases} pipeline-applicable cases have no receipt"
                    )
                if pipeline_partial_receipt_cases:
                    reasons.append(
                        f"{pipeline_partial_receipt_cases} pipeline-applicable cases have partial receipts"
                    )
                if pipeline_indeterminate_cases:
                    reasons.append(
                        f"{pipeline_indeterminate_cases} cases have indeterminate pipeline applicability"
                    )
                if pipeline_applicable_cases == 0 and selected:
                    reasons.append("no pipeline-applicable cases were selected")
                if actual_backend_counts != {
                    expected_backend: terminal_complete_receipts
                }:
                    reasons.append(
                        "actual backend counts do not equal the requested backend "
                        "for every terminal-complete receipt"
                    )
                if fallback_reason_counts:
                    reasons.append("fallback reasons are present")

        target_lanes.append(
            {
                "lane_id": lane_id,
                "requested_backend": expected_backend,
                "status": "proven" if not reasons else "not_proven",
                "selected": selected,
                "terminal_complete_receipts": terminal_complete_receipts,
                "terminal_incomplete_cases": terminal_incomplete_cases,
                "not_recorded_cases": not_recorded_cases,
                "pipeline_applicable_cases": pipeline_applicable_cases,
                "pipeline_complete_cases": pipeline_complete_cases,
                "pipeline_missing_receipt_cases": pipeline_missing_receipt_cases,
                "pipeline_partial_receipt_cases": pipeline_partial_receipt_cases,
                "pipeline_not_applicable_cases": pipeline_not_applicable_cases,
                "pipeline_indeterminate_cases": pipeline_indeterminate_cases,
                "actual_backend_counts": dict(sorted(actual_backend_counts.items())),
                "fallback_reason_counts": dict(sorted(fallback_reason_counts.items())),
                "reasons": reasons,
            }
        )
    return {
        "status": (
            "proven"
            if all(item["status"] == "proven" for item in target_lanes)
            else "not_proven"
        ),
        "target_lanes": target_lanes,
    }


def _compact_summaries(output: str) -> list[dict[str, Any]]:
    """Read transient JSON summaries emitted on stdout by parity lanes."""

    summaries: list[dict[str, Any]] = []
    required = {"selected", "executed", "passed", "failed", "not_run"}
    for line in output.splitlines():
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if (
            isinstance(value, dict)
            and required <= value.keys()
            and all(type(value.get(key)) is int for key in required)
        ):
            summaries.append(value)
    return summaries


def run_parity_lane(
    backend: str,
    *,
    timeout_seconds: int,
    case_ids: list[str],
    scope: dict[str, Any],
    smoke_case: str | None = None,
    smoke: bool = False,
) -> dict[str, Any]:
    """Run one Python parity lane without result or receipt files."""

    command = (
        ["make", "migration-parity-case", f"MIGRATION_PARITY_CASE={smoke_case or GPU_SMOKE_CASE}"]
        if smoke
        else ["make", "migration-parity-test"]
    )
    lane_timeout = parity_lane_timeout(
        backend, requested_seconds=timeout_seconds, smoke=smoke
    )
    env = {
        "MIGRATION_TARGET_BACKEND": backend,
        "MIGRATION_TARGET_PROFILE": "",
        "MIGRATION_PARITY_BENCHMARK_ADAPTER": "0",
        "MIGRATION_PARITY_CASE_IDS": "" if smoke else ",".join(case_ids),
        "MIGRATION_STRICT_TARGET_BACKEND": (
            "1" if backend == "gpu" and smoke else "0"
        ),
    }
    if backend == "gpu":
        env["MIGRATION_GPU_TIMEOUT_SECONDS"] = str(lane_timeout)
    returncode, stdout, stderr, timed_out = run_command(
        command, env=env, timeout_seconds=lane_timeout
    )
    summaries = _compact_summaries(stdout)
    summary = summaries[-1] if summaries else None
    adapter_unavailable = (
        smoke
        and "GPU adapter not available" in (stdout + stderr)
        and not timed_out
    )
    if timed_out:
        status, reason = "failed", f"bounded parity timeout after {lane_timeout}s"
    elif adapter_unavailable:
        status, reason = "skipped", "GPU adapter unavailable; full GPU lane was not executed"
    elif (
        returncode == 0
        and summary is not None
        and summary["failed"] == 0
        and summary["not_run"] == 0
        and summary.get("infrastructure_errors", 0) == 0
    ):
        status, reason = "passed", None
    else:
        status = "failed"
        reason = (stderr or stdout).strip().replace("\n", " ")[-1000:]
        if not reason:
            reason = "no passing transient summary was emitted"

    selected_scope = (
        public_case_scope([smoke_case or GPU_SMOKE_CASE]) if smoke else scope
    )
    record = lane_record(
        lane_id=f"parity-{backend}{'-smoke' if smoke else ''}",
        kind="python-py3-parity",
        backend=backend,
        command=command,
        status=status,
        returncode=returncode,
        summary=summary,
        scope=scope_with_execution(
            selected_scope,
            executed=0 if summary is None else summary["executed"],
        ),
        shader_coverage=(
            {"status": "not_measured", "reason": "Parity sidecars are not persisted."}
            if backend == "gpu"
            else None
        ),
        timed_out=timed_out,
        reason=reason,
    )
    if status == "failed":
        record["output_tail"] = (stderr or stdout).strip().replace("\n", " ")[-1000:]
    return record


def run_js_lane(
    *, timeout_seconds: int, case_ids: list[str], scope: dict[str, Any]
) -> list[dict[str, Any]]:
    """Run Node and browser WASM lanes with only transient stdout summaries."""

    command = ["make", "test-wasm"]
    returncode, stdout, stderr, timed_out = run_command(
        command,
        env={
            "MIGRATION_WASM_NO_OPT": "1",
            "MIGRATION_JS_PARITY_CASE_IDS": ",".join(case_ids),
            "NPM_CONFIG_CACHE": "/tmp/pillow-rs-npm-cache",
        },
        timeout_seconds=timeout_seconds,
    )
    summaries = _compact_summaries(stdout)
    by_profile = {
        item.get("target_profile"): item
        for item in summaries
        if item.get("target_profile")
        in {"javascript-wasm-core", "browser-wasm-core"}
    }
    records = []
    for profile, lane_id, kind in (
        ("javascript-wasm-core", "js-wasm-parity", "javascript-wasm-parity"),
        ("browser-wasm-core", "browser-wasm-parity", "browser-wasm-parity"),
    ):
        summary = by_profile.get(profile)
        passed = (
            summary is not None
            and summary["failed"] == 0
            and summary["not_run"] == 0
            and summary.get("infrastructure_errors", 0) == 0
        )
        status = "passed" if passed and not timed_out else "failed"
        reason = None
        if timed_out:
            reason = "bounded WASM parity timeout"
        elif not passed:
            reason = (stderr or stdout).strip().replace("\n", " ")[-1000:]
            if not reason:
                reason = f"{profile} emitted no passing transient summary"
        records.append(
            lane_record(
                lane_id=lane_id,
                kind=kind,
                backend=None,
                command=command,
                status=status,
                returncode=0 if passed else (returncode or 1),
                summary=summary,
                scope=scope_with_execution(
                    scope, executed=0 if summary is None else summary["executed"]
                ),
                shader_coverage={"status": "not_measured"},
                capabilities={"status": "not_recorded"},
                timed_out=timed_out,
                reason=reason,
            )
        )
    return records


def run_campaign(args: argparse.Namespace) -> int:
    requested_case_ids = sorted(set(args.case_id or []))
    scope = public_case_scope(requested_case_ids)
    # Keep the adapter gate independent from a caller's filtered parity scope.
    # The selected case may be CPU-only or may otherwise fall back on GPU.
    smoke_case = GPU_SMOKE_CASE

    lanes: list[dict[str, Any]] = []
    started_at = now()
    for backend in BACKENDS:
        lanes.append(
            run_parity_lane(
                backend,
                timeout_seconds=args.timeout,
                case_ids=requested_case_ids,
                scope=scope,
            )
        )

    smoke = run_parity_lane(
        "gpu",
        timeout_seconds=args.timeout,
        case_ids=requested_case_ids,
        scope=scope,
        smoke_case=smoke_case,
        smoke=True,
    )
    lanes.append(smoke)
    if smoke["status"] == "passed" and args.gpu_full:
        lanes.append(
            run_parity_lane(
                "gpu",
                timeout_seconds=args.timeout,
                case_ids=requested_case_ids,
                scope=scope,
            )
        )
    else:
        lanes.append(
            lane_record(
                lane_id="parity-gpu",
                kind="python-py3-parity",
                backend="gpu",
                command=["make", "migration-parity-test", "MIGRATION_TARGET_BACKEND=gpu"],
                status="skipped",
                returncode=None,
                scope=scope_with_execution(
                    scope, executed=0, pending=scope.get("selected") or 0
                ),
                reason=(
                    "GPU smoke gate did not pass; full GPU lane was not executed"
                    if smoke["status"] != "passed"
                    else GPU_FULL_DISABLED_REASON
                ),
            )
        )

    lanes.extend(
        run_js_lane(
            timeout_seconds=args.timeout,
            case_ids=requested_case_ids,
            scope=scope,
        )
    )

    required_failures = [lane for lane in lanes if lane["status"] == "failed"]
    backend_coverage = backend_coverage_report(lanes)
    status = "passed" if not required_failures else "failed"
    if status == "passed" and (smoke["status"] != "passed" or not args.gpu_full):
        status = "passed_with_gpu_skipped"
    elif status == "passed" and backend_coverage["status"] != "proven":
        # Public observations can agree even when a target silently routes to
        # CPU or never reaches a terminal receipt.  Keep that parity result
        # usable, but make the missing backend proof impossible to mistake for
        # a complete all-backends claim.
        status = "passed_with_backend_gaps"
    result = {
        "schema": "migration-parity/all-backends-test-result@3",
        "status": status,
        "started_at": started_at,
        "finished_at": now(),
        "revision": git_revision(),
        "input_scope": scope,
        "gpu_gate": {
            "case_id": smoke_case,
            "status": smoke["status"],
            "timeout_seconds": GPU_SMOKE_TIMEOUT_SECONDS,
        },
        "gpu_full_requested": args.gpu_full,
        "backend_coverage": backend_coverage,
        "lanes": lanes,
    }
    print(json.dumps(result, indent=2, sort_keys=True))
    # This command gates the shared parity corpus. Native backend coverage is
    # reported separately and remains visible as passed_with_backend_gaps;
    # missing full GPU execution still fails the all-backends gate.
    return 0 if status in {"passed", "passed_with_backend_gaps"} else 1


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--timeout", type=int, default=DEFAULT_TIMEOUT_SECONDS)
    parser.add_argument(
        "--case-id",
        action="append",
        help=(
            "run the same explicit public parity case filter in every full lane; "
            "backend fallback remains visible in execution evidence"
        ),
    )
    gpu_group = parser.add_mutually_exclusive_group()
    gpu_group.add_argument(
        "--gpu-full",
        dest="gpu_full",
        action="store_true",
        help="run bounded full GPU parity after the smoke gate (default)",
    )
    gpu_group.add_argument(
        "--no-gpu-full",
        dest="gpu_full",
        action="store_false",
        help="run only the GPU smoke gate and mark full GPU parity not proven",
    )
    parser.set_defaults(gpu_full=True)
    return parser.parse_args(argv)


if __name__ == "__main__":
    raise SystemExit(run_campaign(parse_args()))
