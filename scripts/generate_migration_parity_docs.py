#!/usr/bin/env python3
"""Generate the declared contract and separate coverage/benchmark views."""

# Parity specification views may summarize the PostgreSQL input index. Keep
# parity outcomes transient; coverage and benchmark evidence pages retain their
# separate lane policies.

from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path
import sys
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
FIXTURE_ROOT = ROOT / "pillow-rs" / "tests" / "fixtures"
DEFAULT_MANIFEST = FIXTURE_ROOT / "manifest.yaml"
DEFAULT_OUTPUT_DIR = ROOT / "docs" / "generated"
GENERATOR = "scripts/generate_migration_parity_docs.py@1"
DEFAULT_COVERAGE = ROOT / "build" / "migration-parity" / "coverage-result.json"
DEFAULT_BENCHMARK = ROOT / "build" / "migration-parity" / "benchmark-result.json"

sys.path.insert(0, str(Path(__file__).resolve().parent))
from aggregate_migration_parity import (  # noqa: E402
    operation_records,
    prepare_aggregate,
    sha256,
)


def relative(path: Path) -> str:
    try:
        return path.resolve().relative_to(ROOT.resolve()).as_posix()
    except ValueError:
        return path.resolve().as_posix()


def marker(manifest: dict[str, Any], manifest_path: Path) -> str:
    return "\n".join(
        (
            f"generator: {GENERATOR}",
            f"manifest_path: {relative(manifest_path)}",
            f"manifest_schema: {manifest['schema']}",
            f"manifest_sha256: {sha256(manifest_path)}",
        )
    )


def specification(manifest: dict[str, Any], manifest_path: Path, inputs: dict[str, Any]) -> str:
    operations = operation_records(manifest)
    requirements = sum(len(operation.get("requirements", [])) for _, operation in operations)
    target_profiles = ", ".join(
        "`" + item["id"] + "`" for item in manifest["target_profiles"]
    )
    lines = [
        "# Migration parity public contract",
        "",
        "This is the generated specification view. It contains declared public",
        "contract and indexed input mappings only; it contains no measured result.",
        "",
        "```yaml",
        marker(manifest, manifest_path),
        "statement_status: declared",
        "```",
        "",
        "## Scope",
        "",
        f"- Scope: `{manifest['scope']['id']}` (`{manifest['scope']['mode']}`)",
        f"- Oracle: `{manifest['oracles'][0]['name']} {manifest['oracles'][0]['version']}`",
        f"- Target profiles: {target_profiles}",
        "- Parity cases and requirements are shared across target profiles; the runner selects the backend and records it in the result.",
        f"- Public surfaces: {len(manifest['surfaces'])}",
        f"- Operations: {len(operations)}",
        f"- Requirements: {requirements}",
        f"- Parity cases in PostgreSQL: {inputs['parity_case_count']}",
        f"- Indexed coverage plans: {len(inputs['plans'])}",
        f"- Indexed benchmark workloads: {len(inputs['workloads'])}",
        "",
        "## Declared operations",
        "",
        "| Surface | Operation | Kind | Source path | Target path | Requirements |",
        "| --- | --- | --- | --- | --- | ---: |",
    ]
    for surface, operation in operations:
        target = next(
            (item for item in operation.get("targets", []) if item["target_id"] == "pillow-rs-python"),
            {"path": "—"},
        )
        lines.append(
            f"| `{surface['id']}` | `{operation['id']}` | `{operation['kind']}` | "
            f"`{operation['source']['path']}` | `{target['path']}` | "
            f"{len(operation.get('requirements', []))} |"
        )
    lines.extend(
        (
            "",
            "## Lane inputs",
            "",
            "Parity payloads live in PostgreSQL. The parity entries below are",
            "logical generator partitions; coverage and benchmark inputs retain",
            "their separate file-based policy.",
            "",
            "| Lane | Indexed inputs or partitions |",
            "| --- | ---: |",
            f"| parity | {len(manifest['input_index']['parity'])} |",
            f"| coverage | {len(manifest['input_index']['coverage'])} |",
            f"| benchmark | {len(manifest['input_index']['benchmark'])} |",
            "",
        )
    )
    return "\n".join(lines)


def evidence_page(
    title: str,
    lane: str,
    manifest: dict[str, Any],
    manifest_path: Path,
    status: dict[str, Any],
) -> str:
    completeness = [item for item in status["completeness"] if item["dimension"].startswith(lane)]
    if lane == "coverage":
        completeness = [item for item in status["completeness"] if item["dimension"].endswith("_coverage") or item["dimension"] == "coverage_input_mapping"]
    elif lane == "benchmark":
        completeness = [item for item in status["completeness"] if item["dimension"] in {"benchmark_input_mapping", "benchmark_budget_outcome"}]
    else:
        raise ValueError("only coverage and benchmark evidence pages are persisted")
    operations = [item for item in status["operations"] if item[lane]["applicability"] != "not_applicable"]
    outcomes = Counter(item[lane]["outcome"] for item in operations)
    evidence_ids = sorted(
        {
            item[lane]["evidence_id"]
            for item in operations
            if item[lane]["evidence_id"] is not None
        }
    )
    lines = [
        f"# {title}",
        "",
        "This is a generated evidence view. It never changes the manifest or",
        "lane inputs, and it does not turn missing evidence into a pass.",
        "",
        "```yaml",
        marker(manifest, manifest_path),
        f"lane: {lane}",
        "```",
        "",
        "## Evidence state",
        "",
        f"- Compatible evidence IDs: {', '.join(f'`{item}`' for item in evidence_ids) if evidence_ids else 'none'}",
        f"- Operation outcomes: {', '.join(f'{key}={outcomes[key]}' for key in sorted(outcomes)) if outcomes else 'none'}",
        f"- Stale/incompatible artifacts: {len(status['stale_or_incompatible_evidence'])}",
        "",
        "| Dimension | Target profile | Covered | Total | Evidence ID |",
        "| --- | --- | ---: | ---: | --- |",
    ]
    for item in completeness:
        lines.append(
            f"| `{item['dimension']}` | `{item['target_profile'] or 'all'}` | "
            f"{item['numerator']} | {item['denominator']} | "
            f"`{item['evidence_id'] or 'not_proven'}` |"
        )
    lines.extend(
        (
            "",
            "## Interpretation",
            "",
            "- `pass` and measured counts are evidence from a compatible run.",
            "- `not_proven` means the specification exists but the required fresh",
            "  evidence is absent, stale, dirty, or not ingested.",
            "- Static operation support is not a substitute for live parity.",
            "",
        )
    )
    return "\n".join(lines)


def run(args: argparse.Namespace) -> int:
    manifest_path = args.manifest.resolve()
    manifest, inputs, status = prepare_aggregate(args)
    if status["manifest"]["sha256"] != sha256(manifest_path):
        raise ValueError("status report does not match the active manifest")
    output_dir = args.output_dir.resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    files = {
        output_dir / "migration-parity-public-contract.md": specification(manifest, manifest_path, inputs),
        output_dir / "migration-coverage-status.md": evidence_page("Migration coverage status", "coverage", manifest, manifest_path, status),
        output_dir / "migration-benchmark-status.md": evidence_page("Migration benchmark status", "benchmark", manifest, manifest_path, status),
    }
    for path, content in files.items():
        path.write_text(content.rstrip() + "\n", encoding="utf-8")
    print(json.dumps({"generated": [relative(path) for path in files]}, sort_keys=True))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    parser.add_argument("--coverage", type=Path, default=DEFAULT_COVERAGE)
    parser.add_argument("--benchmark", type=Path, default=DEFAULT_BENCHMARK)
    parser.add_argument("--output-dir", type=Path, default=DEFAULT_OUTPUT_DIR)
    return run(parser.parse_args())


if __name__ == "__main__":
    raise SystemExit(main())
