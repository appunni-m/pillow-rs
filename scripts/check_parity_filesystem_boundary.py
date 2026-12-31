#!/usr/bin/env python3
"""Enforce PostgreSQL input storage and transient parity outcomes."""

from __future__ import annotations

import ast
from pathlib import Path
import re
import sys


ROOT = Path(__file__).resolve().parents[1]
PARITY_INPUT_ROOTS = (
    ROOT / "pillow-rs" / "tests" / "fixtures" / "inputs" / "parity",
    ROOT / "pillow-rs" / "tests" / "fixtures" / "inputs" / "quarantine",
)
SEED_ASSET_MANIFEST = ROOT / "scripts" / "migration_parity" / "seed_assets.py"
INPUT_GENERATOR_SOURCE = ROOT / "scripts" / "build_migration_parity_inputs.py"
PARITY_RUNNER_SOURCE = ROOT / "scripts" / "run_migration_parity.py"
ATTESTATION_SOURCE = ROOT / "scripts" / "migration_execution_attestation.py"
FORBIDDEN_SEED_PAYLOAD_MARKERS = (
    "_ARCHIVE_BASE85",
    "b85decode",
    "load_seed_asset",
    "ZipFile",
)
FORBIDDEN_RUNNER_PAYLOAD_MARKERS = (
    "ENCODED_INPUTS",
    "FROMBYTES_RGB_THROUGHPUT_DATA",
)
OUTPUT_ENV_PATTERN = re.compile(
    r"\bMIGRATION_[A-Z0-9_]*(?:OUTPUT|REPORT|RECEIPT)\b"
)
COVERAGE_OUTPUT_ENV_VARS = frozenset({"MIGRATION_GPU_WGSL_COVERAGE_OUTPUT"})


def stored_parity_files() -> list[Path]:
    """Find files and symlinks in retired filesystem parity-input locations."""

    found: list[Path] = []
    for root in PARITY_INPUT_ROOTS:
        if root.is_symlink():
            found.append(root)
        elif root.exists() and not root.is_dir():
            found.append(root)
        elif root.is_dir():
            found.extend(
                path
                for path in root.rglob("*")
                if path.is_symlink() or path.is_file()
            )
    return sorted(found)


def embedded_seed_payload_markers() -> list[str]:
    """Reject checked-in parity payload tables; only identities/rules belong in source."""

    findings: list[str] = []
    for path, markers in (
        (SEED_ASSET_MANIFEST, FORBIDDEN_SEED_PAYLOAD_MARKERS),
        (PARITY_RUNNER_SOURCE, FORBIDDEN_RUNNER_PAYLOAD_MARKERS),
    ):
        if not path.is_file():
            continue
        source = path.read_text(encoding="utf-8")
        findings.extend(
            f"{path.relative_to(ROOT)}:{marker}"
            for marker in markers
            if marker in source
        )
    return findings


def parity_input_writer_findings() -> list[str]:
    """Require generated parity assets to stay in the importer's memory."""

    if not INPUT_GENERATOR_SOURCE.is_file():
        return [f"missing {INPUT_GENERATOR_SOURCE.relative_to(ROOT)}"]
    source = INPUT_GENERATOR_SOURCE.read_text(encoding="utf-8")
    tree = ast.parse(source, filename=str(INPUT_GENERATOR_SOURCE))
    functions = {
        node.name: node
        for node in tree.body
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
    }
    writer = functions.get("write_json")
    if writer is None:
        return ["missing parity input writer write_json()"]

    parity_branch = None
    for node in ast.walk(writer):
        if not isinstance(node, ast.If):
            continue
        test = node.test
        if (
            isinstance(test, ast.Call)
            and isinstance(test.func, ast.Attribute)
            and test.func.attr == "startswith"
            and any(
                isinstance(argument, ast.Constant)
                and argument.value == "inputs/parity/"
                for argument in test.args
            )
        ):
            parity_branch = node
            break
    if parity_branch is None:
        return ["write_json() is missing its explicit inputs/parity/ route"]

    findings: list[str] = []
    sink_write_found = False
    forbidden_calls = {
        "open",
        "write",
        "write_bytes",
        "write_text",
        "mkdir",
        "mkstemp",
        "replace",
        "rename",
        "unlink",
        "write_file_backed_input",
        "_write_content_addressed_asset_file",
    }
    for node in ast.walk(parity_branch):
        if not isinstance(node, ast.Call):
            continue
        function_name = (
            node.func.id
            if isinstance(node.func, ast.Name)
            else node.func.attr
            if isinstance(node.func, ast.Attribute)
            else ""
        )
        if function_name in forbidden_calls:
            findings.append(
                f"parity input route calls file-writing function {function_name}()"
            )
        if (
            isinstance(node.func, ast.Attribute)
            and node.func.attr == "write_document"
            and isinstance(node.func.value, ast.Name)
            and node.func.value.id == "_POSTGRES_CASE_SINK"
        ):
            sink_write_found = True
        if function_name == "_externalize_large_inline_assets":
            memory_writer = any(
                keyword.arg == "asset_writer"
                and isinstance(keyword.value, ast.Name)
                and keyword.value.id == "_write_content_addressed_asset"
                for keyword in node.keywords
            )
            if not memory_writer:
                findings.append(
                    "parity asset externalization must use the in-memory PostgreSQL writer"
                )
    if not sink_write_found:
        findings.append("parity input route must write documents to PostgreSQL")

    asset_writer = functions.get("_write_content_addressed_asset")
    if asset_writer is None:
        findings.append("missing in-memory generated-asset writer")
    else:
        file_calls = {
            "open",
            "write",
            "write_bytes",
            "write_text",
            "mkdir",
            "mkstemp",
            "replace",
            "rename",
            "unlink",
        }
        for node in ast.walk(asset_writer):
            if not isinstance(node, ast.Call):
                continue
            name = (
                node.func.id
                if isinstance(node.func, ast.Name)
                else node.func.attr
                if isinstance(node.func, ast.Attribute)
                else ""
            )
            if name in file_calls:
                findings.append(
                    f"in-memory generated-asset writer calls filesystem function {name}()"
                )
                break
    return findings


def parity_output_guard_findings() -> list[str]:
    """Check that known parity output paths are rejected at both entrypoints."""

    if not PARITY_RUNNER_SOURCE.is_file():
        return [f"missing {PARITY_RUNNER_SOURCE.relative_to(ROOT)}"]
    runner_source = PARITY_RUNNER_SOURCE.read_text(encoding="utf-8")
    tree = ast.parse(runner_source, filename=str(PARITY_RUNNER_SOURCE))
    findings: list[str] = []
    guarded_names: set[str] = set()
    for node in ast.walk(tree):
        if not isinstance(node, (ast.Assign, ast.AnnAssign)):
            continue
        targets = node.targets if isinstance(node, ast.Assign) else [node.target]
        if not any(
            isinstance(target, ast.Name)
            and target.id == "_PARITY_FILE_OUTPUT_ENV_VARS"
            for target in targets
        ):
            continue
        try:
            value = ast.literal_eval(node.value)
        except (ValueError, TypeError):
            findings.append("_PARITY_FILE_OUTPUT_ENV_VARS is not a literal tuple")
            break
        if not isinstance(value, tuple) or any(
            not isinstance(item, str) for item in value
        ):
            findings.append("_PARITY_FILE_OUTPUT_ENV_VARS must be a string tuple")
            break
        guarded_names = set(value)
        break
    else:
        findings.append("missing _PARITY_FILE_OUTPUT_ENV_VARS")

    output_names = set(OUTPUT_ENV_PATTERN.findall(runner_source))
    if ATTESTATION_SOURCE.is_file():
        attestation_source = ATTESTATION_SOURCE.read_text(encoding="utf-8")
        output_names.update(OUTPUT_ENV_PATTERN.findall(attestation_source))
        prefix_match = re.search(
            r'^PREFIX\s*=\s*[\"\'](MIGRATION_[A-Z0-9_]+)[\"\']',
            attestation_source,
            re.MULTILINE,
        )
        builds_output_name = re.search(
            r'PREFIX\s*\+\s*[\"\']OUTPUT[\"\']', attestation_source
        )
        if prefix_match and builds_output_name:
            output_names.add(prefix_match.group(1) + "OUTPUT")
    parity_output_names = {
        name
        for name in output_names
        if "PARITY" in name or "ATTESTATION" in name
    }
    missing_guards = sorted(parity_output_names - guarded_names)
    findings.extend(
        f"unclassified parity output environment variable {name}"
        for name in missing_guards
    )

    functions = {
        node.name: node
        for node in tree.body
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))
    }
    for function_name in ("run_orchestrator", "run_side"):
        function = functions.get(function_name)
        if function is None:
            findings.append(f"missing parity entrypoint {function_name}()")
            continue
        statements = list(function.body)
        if (
            statements
            and isinstance(statements[0], ast.Expr)
            and isinstance(statements[0].value, ast.Constant)
            and isinstance(statements[0].value.value, str)
        ):
            statements.pop(0)
        first = statements[0] if statements else None
        guarded = (
            isinstance(first, ast.Expr)
            and isinstance(first.value, ast.Call)
            and isinstance(first.value.func, ast.Name)
            and first.value.func.id == "reject_parity_file_outputs"
        )
        if not guarded:
            findings.append(
                f"{function_name}() must begin with the parity output guard"
            )

    if not COVERAGE_OUTPUT_ENV_VARS.issubset(output_names):
        findings.append(
            "the separately file-backed GPU coverage output lost its explicit allowlist"
        )
    return findings


def main() -> int:
    stored = stored_parity_files()
    embedded = embedded_seed_payload_markers()
    input_writer_findings = parity_input_writer_findings()
    output_findings = parity_output_guard_findings()
    if stored or embedded or input_writer_findings or output_findings:
        print(
            "parity payloads must be stored in PostgreSQL; filesystem data found:",
            file=sys.stderr,
        )
        for path in stored:
            print(f"  {path.relative_to(ROOT)}", file=sys.stderr)
        if embedded:
            print(
                "  source payload markers: " + ", ".join(embedded),
                file=sys.stderr,
            )
        for finding in input_writer_findings:
            print(f"  input writer: {finding}", file=sys.stderr)
        for finding in output_findings:
            print(f"  output boundary: {finding}", file=sys.stderr)
        return 1
    print(
        "parity payload files: none; PostgreSQL is the only durable input store; "
        "known parity output paths are guarded"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
