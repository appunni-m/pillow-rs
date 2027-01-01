#!/usr/bin/env python3
"""Check verification markers on changed first-party Rust functions.

Existing functions are checked when their implementation or attributes change.
Macro expansions are outside this source-level check.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from difflib import SequenceMatcher
from pathlib import Path
import re
import subprocess
import sys

from scripts.source_crosswalk.rust_calls import function_body_at
from scripts.source_crosswalk.rust_source import code_only


ROOT = Path(__file__).resolve().parents[1]
FUNCTION = re.compile(
    r"\b(?:(?:pub)(?:\([^)]*\))?\s+)?(?:(?:async|unsafe|const)\s+)*"
    r"fn\s+([A-Za-z_]\w*)\s*(?:<[^()\n]*>)?\s*\("
)
MARKER = re.compile(r"^\s*//\s*VERIFY:\s*(.*)$")
FIELDS = {
    "source": re.compile(r"(?:pending|reviewed@\d{4}-\d{2}-\d{2}(?:/[A-Za-z0-9._-]+)?)"),
    "parity": re.compile(r"(?:pending|n/a|(?:pass|fail)@[^;\s]+)"),
    "benchmark": re.compile(r"(?:pending|n/a|(?:pass|fail)@[^;\s]+)"),
}


@dataclass(frozen=True)
class Function:
    name: str
    line: int
    implementation: str
    marker: str | None


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", *args], cwd=ROOT)


def attached_marker(lines: list[str], masked_lines: list[str], line: int) -> tuple[str | None, str]:
    """Find a marker above docs and outer attributes, retaining the attributes."""
    attributes: list[str] = []
    depth = 0
    index = line - 1
    while index >= 0:
        code = masked_lines[index].strip()
        marker = MARKER.match(lines[index])
        if marker and depth == 0:
            return marker.group(1), "\n".join(reversed(attributes))
        if not code and depth == 0:
            index -= 1
            continue
        if depth or code.startswith("#[") or code.startswith("#![") or code.endswith("]"):
            attributes.append(lines[index])
            depth += code.count("]") - code.count("[")
            if depth < 0 or (depth == 0 and not code.startswith("#")):
                break
            index -= 1
            continue
        break
    return None, "\n".join(reversed(attributes))


def functions(source: str) -> list[Function]:
    """Locate functions with bodies and their attached verification comments."""
    masked = code_only(source)
    lines, masked_lines = source.splitlines(), masked.splitlines()
    result: list[Function] = []
    for match in FUNCTION.finditer(masked):
        fn_start = masked.index("fn", match.start(), match.end())
        body = function_body_at(source, fn_start, masked)
        if body is None:
            continue
        body_text, body_start = body
        line = source.count("\n", 0, match.start())
        marker, attributes = attached_marker(lines, masked_lines, line)
        body = source[match.start():body_start + len(body_text) + 1]
        # A nested function's evidence comment does not change its parent.
        body = "\n".join(line for line in body.splitlines() if not MARKER.match(line))
        implementation = attributes + "\n" + body
        result.append(Function(match.group(1), line + 1, implementation, marker))
    return result


def marker_errors(previous: Function | None, current: Function) -> list[str]:
    if (previous is not None and previous.implementation == current.implementation
            and previous.marker == current.marker):
        return []
    new = marker_fields(current.marker)
    if new is None:
        return ["missing or invalid VERIFY marker"]
    if previous is None or previous.implementation == current.implementation:
        return []
    old = marker_fields(previous.marker) or {}
    return [
        f"changed function retains {key} evidence; reset to pending or record fresh evidence"
        for key, value in old.items() if key in FIELDS
        if value != "pending" and new.get(key) == value
    ]


def marker_fields(marker: str | None) -> dict[str, str] | None:
    """Validate required fields while permitting existing allocation annotations."""
    if marker is None:
        return None
    fields: dict[str, str] = {}
    for part in marker.split(";"):
        key, separator, value = part.strip().partition("=")
        if not separator or not key or not value or key in fields:
            return None
        fields[key] = value
    if any(key not in fields or not pattern.fullmatch(fields[key])
           for key, pattern in FIELDS.items()):
        return None
    return fields


def file_errors(path: str, before: str, after: str) -> list[str]:
    old, new = functions(before), functions(after)
    matcher = SequenceMatcher(None, [f.name for f in old], [f.name for f in new], autojunk=False)
    matches: dict[int, Function] = {}
    for block in matcher.get_matching_blocks():
        for offset in range(block.size):
            matches[block.b + offset] = old[block.a + offset]
    return [
        f"{path}:{function.line} {function.name}: {error}"
        for index, function in enumerate(new)
        for error in marker_errors(matches.get(index), function)
    ]


def cpu_marker_errors() -> list[str]:
    """Check every maintained CPU function, including unchanged functions."""
    errors: list[str] = []
    root = ROOT / "pillow-rs/src/compute/pool_cpu"
    for path in sorted(root.rglob("*.rs")):
        relative = path.relative_to(ROOT)
        if {"legacy", "legacy_2"} & set(relative.parts):
            continue
        for function in functions(path.read_text(encoding="utf-8")):
            if marker_fields(function.marker) is None:
                errors.append(f"{relative}:{function.line} {function.name}: missing or invalid VERIFY marker")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default="HEAD", help="Git revision to compare with the working tree")
    parser.add_argument("--require-cpu", action="store_true", help="also require markers on all maintained CPU functions")
    args = parser.parse_args()
    paths = git("diff", "--name-only", "--diff-filter=AMR", "-z", args.base, "--", "*.rs").split(b"\0")
    errors: list[str] = cpu_marker_errors() if args.require_cpu else []
    for raw in filter(None, paths):
        path = raw.decode("utf-8")
        parts = Path(path).parts
        if (not parts or parts[0] not in {"pillow-rs", "pillow-rs-py", "pillow-rs-js"}
                or "legacy" in parts or "legacy_2" in parts or not (ROOT / path).is_file()):
            continue
        prior = subprocess.run(["git", "show", f"{args.base}:{path}"], cwd=ROOT, capture_output=True)
        before = prior.stdout.decode("utf-8") if prior.returncode == 0 else ""
        errors.extend(file_errors(path, before, (ROOT / path).read_text(encoding="utf-8")))
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("Changed Rust function verification markers checked")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
