#!/usr/bin/env python3
"""Format transient JS/WASM parity failures supplied on stdin."""

from __future__ import annotations

import json
import sys
from typing import Any


def summarize_failures(summary: dict[str, Any]) -> dict[str, Any]:
    """Validate and retain only counts and case-selectable error groups."""

    failures = summary.get("failures")
    if not isinstance(failures, list):
        raise ValueError("parity summary must contain grouped failures")
    normalized = []
    case_ids: set[str] = set()
    for group in failures:
        if not isinstance(group, dict):
            raise ValueError("failure group must be an object")
        kind, message, grouped_ids = (
            group.get("kind"), group.get("message"), group.get("case_ids")
        )
        if (
            not isinstance(kind, str)
            or not isinstance(message, str)
            or not isinstance(grouped_ids, list)
            or any(not isinstance(case_id, str) or not case_id for case_id in grouped_ids)
        ):
            raise ValueError("failure group has invalid fields")
        if len(grouped_ids) != len(set(grouped_ids)) or case_ids.intersection(grouped_ids):
            raise ValueError("failure groups contain duplicate case IDs")
        case_ids.update(grouped_ids)
        normalized.append(
            {"kind": kind, "message": message, "case_ids": sorted(grouped_ids)}
        )
    failed = summary.get("failed")
    if type(failed) is not int or failed != len(case_ids):
        raise ValueError("grouped failure IDs do not match the failure count")
    return {
        "target_profile": summary.get("target_profile"),
        "selected": summary.get("selected"),
        "passed": summary.get("passed"),
        "failed": failed,
        "not_run": summary.get("not_run"),
        "infrastructure_errors": summary.get("infrastructure_errors"),
        "failures": normalized,
        "not_run_case_ids": summary.get("not_run_case_ids", []),
    }


def main() -> int:
    value = json.load(sys.stdin)
    if not isinstance(value, dict):
        raise ValueError("stdin must contain a parity summary object")
    print(json.dumps(summarize_failures(value), sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
