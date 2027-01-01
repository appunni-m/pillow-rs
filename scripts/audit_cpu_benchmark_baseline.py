#!/usr/bin/env python3
"""Compare committed CPU workload definitions with the restart baseline.

This source inventory does not establish input-content or timing equivalence.
"""

from __future__ import annotations

import argparse
from collections import Counter
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
from typing import Any

import yaml

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = "pillow-rs/tests/fixtures"
BASELINE = "3f9dfd4036caa061eabcf2255c9f34a745df9c7e"
FROZEN_CPU_IDS_SHA256 = "1102aa04760c816409ddad2d0061798e2583d8fb53b8296b15b28a3aa4d60991"


def git_object(revision: str, path: str, *, optional: bool = False) -> bytes | None:
    """Read a committed object without changing the checkout."""
    result = subprocess.run(
        ["git", "show", f"{revision}:{path}"], cwd=ROOT, capture_output=True,
    )
    if result.returncode:
        if optional:
            return None
        raise RuntimeError(f"cannot read {path} at {revision}")
    return result.stdout


def cpu_workloads(revision: str) -> dict[str, dict[str, Any]]:
    """Read only indexed CPU workload definitions from one committed revision."""
    manifest_bytes = git_object(revision, f"{FIXTURES}/manifest.yaml")
    manifest = yaml.safe_load(manifest_bytes)
    workloads: dict[str, dict[str, Any]] = {}
    for relative in manifest["input_index"]["benchmark"]:
        path = f"{FIXTURES}/{relative}"
        compressed = git_object(revision, path + ".gz", optional=True)
        payload = gzip.decompress(compressed) if compressed is not None else git_object(revision, path)
        document = json.loads(payload)
        for workload in document["workloads"]:
            if not any(subject["id"] == "python-cpu" for subject in workload["subjects"]):
                continue
            workload_id = workload["workload_id"]
            if workload_id in workloads:
                raise ValueError(f"duplicate CPU workload: {workload_id}")
            workloads[workload_id] = workload
    return workloads


def workload_ids_digest(workloads: dict[str, dict[str, Any]]) -> str:
    """Hash the sorted workload IDs using the CPU comparison gate's convention."""
    return hashlib.sha256("\n".join(sorted(workloads)).encode()).hexdigest()


def summarize(baseline: dict[str, dict[str, Any]], candidate: dict[str, dict[str, Any]]) -> dict[str, Any]:
    """Count definition changes without claiming that any workload was measured."""
    common = baseline.keys() & candidate.keys()
    changed = Counter()
    for workload_id in common:
        old, new = baseline[workload_id], candidate[workload_id]
        changed.update(key for key in old.keys() | new.keys() if old.get(key) != new.get(key))
    return {
        "baseline_cpu_workloads": len(baseline),
        "candidate_cpu_workloads": len(candidate),
        "common_ids": len(common),
        "matching_input_definitions": sum(
            baseline[key].get("input") == candidate[key].get("input") for key in common
        ),
        "matching_measurement_policies": sum(
            baseline[key].get("measurement") == candidate[key].get("measurement") for key in common
        ),
        "new_ids": len(candidate.keys() - baseline.keys()),
        "removed_ids": sorted(baseline.keys() - candidate.keys()),
        "changed_fields_on_common_ids": dict(sorted(changed.items())),
        "candidate_ids_sha256": workload_ids_digest(candidate),
        "timings_proven": False,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", default="HEAD", help="committed candidate revision")
    parser.add_argument("--check-frozen", action="store_true", help="require the frozen CPU ID digest")
    args = parser.parse_args()
    # Resolve user input to a commit before constructing Git object names.
    revision = subprocess.check_output(
        ["git", "rev-parse", "--verify", "--end-of-options", f"{args.candidate}^{{commit}}"],
        cwd=ROOT, text=True,
    ).strip()
    result = summarize(cpu_workloads(BASELINE), cpu_workloads(revision))
    result.update(baseline_revision=BASELINE, candidate_revision=revision)
    print(json.dumps(result, indent=2, sort_keys=True))
    if args.check_frozen and result["candidate_ids_sha256"] != FROZEN_CPU_IDS_SHA256:
        raise SystemExit("candidate CPU workload IDs differ from the frozen set")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
