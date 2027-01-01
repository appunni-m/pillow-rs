"""Pillow fixture adapter for the project-neutral typed parity store."""

from __future__ import annotations

import base64
import binascii
import hashlib
import json
from bisect import bisect_left
from collections.abc import Callable, Iterable, Iterator, Mapping
from dataclasses import dataclass, replace
from pathlib import Path
import sys
from typing import Any

try:
    from scripts.migration_parity.seed_assets import (
        BUILTIN_ASSET_SHA256,
        GENERATED_BUILTIN_ASSET_NAMES,
        builtin_asset_digest,
        generated_builtin_asset,
        seed_asset_digests,
    )
except ModuleNotFoundError:
    from migration_parity.seed_assets import (
        BUILTIN_ASSET_SHA256,
        GENERATED_BUILTIN_ASSET_NAMES,
        builtin_asset_digest,
        generated_builtin_asset,
        seed_asset_digests,
    )

parity = sys.modules.get("__main__")
if parity is None or not hasattr(parity, "BUILTIN_ASSET_SHA256"):
    from scripts import run_migration_parity as parity
from scripts.parity_store import (
    AssetRecord,
    CaseRecord,
    CaseStep,
    ExpectedObservation,
    FaultContract,
    InputCorpusStore,
    MAX_CASE_BATCH_SIZE,
    ObservationSelector,
    canonical_value_digest,
)
from scripts.parity_store.payload_codec import case_payload_raw_length

PROJECT_ID = "pillow-rs"
IMPORTER_SCHEMA = "pillow-rs-parity-import@9"
GENERATOR_SCHEMA = "pillow-rs-parity-generator@5"
TYPED_VALUE_DIGEST_SCHEMA = "parity-case-payload-binary@1"
MANIFEST_SOURCE_REF = "generated:pillow-rs-parity-contract@1"
MAX_IMPORT_CASES = MAX_CASE_BATCH_SIZE


@dataclass(frozen=True, slots=True)
class ResolvedAsset:
    """Content identity with bytes loaded only when generation needs them."""

    content_sha256: bytes
    content: bytes | None = None


class _PinnedSeedAssets(Mapping[str, bytes]):
    """Expose verified pinned assets already loaded in bounded PostgreSQL pages."""

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def __init__(
        self,
        expected_digests: Mapping[str, bytes],
        source_asset_digests: Mapping[str, bytes],
        verified_contents: Mapping[bytes, bytes],
    ) -> None:
        self.expected_digests = dict(expected_digests)
        self.source_asset_digests = source_asset_digests
        required_digests = set(self.expected_digests.values())
        if not required_digests.issubset(verified_contents):
            raise ValueError("PostgreSQL parity seed asset set is incomplete")
        self.cached_contents = {
            digest: verified_contents[digest] for digest in required_digests
        }

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def __getitem__(self, locator: str) -> bytes:
        expected_digest = self.expected_digests.get(locator)
        if expected_digest is None:
            raise KeyError(locator)
        if self.source_asset_digests.get(locator) != expected_digest:
            raise ValueError(f"pinned parity seed asset changed: {locator!r}")
        try:
            return self.cached_contents[expected_digest]
        except KeyError as exc:
            raise ValueError(
                f"verified PostgreSQL parity seed is unavailable: {locator!r}"
            ) from exc

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def __iter__(self) -> Iterator[str]:
        return iter(self.expected_digests)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def __len__(self) -> int:
        return len(self.expected_digests)

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def clear_cache(self) -> None:
        self.cached_contents.clear()


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _asset_locators(cases: Iterable[dict[str, Any]]) -> list[str]:
    """Collect reference and PILfont sidecar paths for one case page."""

    locators: set[str] = set()
    for case in cases:
        for asset in case.get("assets", []):
            if asset.get("kind") not in {"ref", "ref_bytes"}:
                continue
            path = asset.get("path")
            if not isinstance(path, str):
                continue
            locators.add(path)
            if (
                asset.get("kind") == "ref"
                and asset.get("media_type") == "application/x-pilfont"
            ):
                relative = Path(path)
                locators.update(
                    relative.with_suffix(suffix).as_posix()
                    for suffix in (".png", ".gif", ".pbm")
                )
    return sorted(locators)


class _PostgresAssetResolver:
    """Resolve case asset references against PostgreSQL or current memory."""

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def __init__(
        self,
        memory_assets: dict[str, bytes],
        *,
        source_asset_digests: Mapping[str, bytes],
    ) -> None:
        self.memory_assets = memory_assets
        self.source_asset_digests = source_asset_digests
        self.prepared: dict[str, ResolvedAsset] = {}
        self.asset_digests: dict[str, bytes] = dict(source_asset_digests)

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def prepare(self, locators: Iterable[str]) -> None:
        self.prepared.clear()
        for locator in sorted(set(locators)):
            source_digest = self.source_asset_digests.get(locator)
            if source_digest is not None:
                self.prepared[locator] = ResolvedAsset(source_digest)
            elif locator in self.memory_assets:
                content = self.memory_assets[locator]
                self.prepared[locator] = ResolvedAsset(
                    hashlib.sha256(content).digest(), content
                )
            elif locator in self.asset_digests:
                self.prepared[locator] = ResolvedAsset(
                    self.asset_digests[locator]
                )
            elif locator.startswith("generated/"):
                raise FileNotFoundError(
                    f"generated parity asset is missing from memory: {locator!r}"
                )
            # Optional font glyph sidecars may be absent. Defer the error
            # until lookup so callers can distinguish optional references.

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def release_inserted_assets(self, cases: Iterable[CaseRecord]) -> None:
        """Cache inserted digests and release the completed batch's bytes."""

        for case in cases:
            for asset in case.assets:
                locator = asset.locator
                if not isinstance(locator, str) or asset.content is None:
                    continue
                digest = asset.content_sha256
                if digest is None:
                    raise ValueError(
                        f"inserted parity asset {locator!r} has no content digest"
                    )
                previous = self.asset_digests.setdefault(locator, digest)
                if previous != digest:
                    raise ValueError(
                        f"parity asset changed content during import: {locator!r}"
                    )
                self.memory_assets.pop(locator, None)
        # A page can span a database flush. Its remaining cases still need
        # the prepared references until the next prepare().

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def __call__(self, locator: str) -> ResolvedAsset:
        try:
            return self.prepared[locator]
        except KeyError as exc:
            raise FileNotFoundError(
                f"reference asset {locator!r} is not present in PostgreSQL"
            ) from exc


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def _source_asset_digests() -> dict[str, bytes]:
    """Return checked-in locator/digest metadata for PostgreSQL seed blobs."""

    return dict(seed_asset_digests())


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def _verified_seed_asset_contents(
    source_asset_digests: Mapping[str, bytes],
    verified_contents: Mapping[bytes, bytes],
) -> _PinnedSeedAssets:
    """Create a checked source-asset view from bounded PostgreSQL reads."""

    expected_digests = seed_asset_digests()
    return _PinnedSeedAssets(
        expected_digests, source_asset_digests, verified_contents
    )


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def _verify_seed_asset_blobs(
    store: InputCorpusStore,
    source_asset_digests: Mapping[str, bytes],
) -> dict[bytes, bytes]:
    """Load and verify all pinned seeds with bounded PostgreSQL reads."""

    digests = tuple(
        dict.fromkeys(
            (
                *source_asset_digests.values(),
                *(bytes.fromhex(value) for value in BUILTIN_ASSET_SHA256.values()),
            )
        )
    )
    verified_contents: dict[bytes, bytes] = {}
    for start in range(0, len(digests), MAX_CASE_BATCH_SIZE):
        page = digests[start : start + MAX_CASE_BATCH_SIZE]
        contents = store.load_blob_contents(page)
        if set(contents) != set(page):
            raise ValueError("PostgreSQL parity seed asset set is incomplete")
        for digest, content in contents.items():
            if hashlib.sha256(content).digest() != digest:
                raise ValueError("PostgreSQL parity seed asset digest is invalid")
        verified_contents.update(contents)
    return verified_contents


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def manifest_document_digest(manifest: dict[str, Any]) -> bytes:
    """Digest the validated, in-memory parity contract document."""

    return canonical_value_digest(manifest)


# VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
def _generated_document_digest(
    relative: str, payload: dict[str, Any]
) -> bytes:
    """Hash a generated document one case at a time, without flattening it whole."""

    schema = payload["schema"]
    cases = payload["cases"]
    if not isinstance(schema, str) or not isinstance(cases, list):
        raise ValueError(f"{relative}: generated parity document has invalid metadata")
    digest = hashlib.sha256()
    digest.update(b"pillow-rs-parity-document@1\0")
    for field in (
        relative.encode("utf-8", "surrogatepass"),
        schema.encode("utf-8", "surrogatepass"),
        len(cases).to_bytes(8, "big"),
    ):
        digest.update(len(field).to_bytes(8, "big"))
        digest.update(field)
    digest.update(
        canonical_value_digest(
            {key: value for key, value in payload.items() if key != "cases"}
        )
    )
    for ordinal, case in enumerate(cases):
        if not isinstance(case, dict):
            raise ValueError(
                f"{relative}: generated case {ordinal} must be a mapping"
            )
        digest.update(ordinal.to_bytes(8, "big"))
        digest.update(canonical_value_digest(case))
    return digest.digest()


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def parity_specification_digest(
    manifest: dict[str, Any],
    *,
    source_asset_digests: Mapping[str, bytes] | None = None,
) -> bytes:
    """Identify one versioned generator, importer, and contract snapshot.

    Generator source and seed-asset hashes identify every import input. Runner,
    comparator, and reporting edits do not invalidate the snapshot.
    """

    try:
        from scripts import build_migration_parity_inputs as generator
    except ModuleNotFoundError:
        import build_migration_parity_inputs as generator

    seed_asset_digests = tuple(
        (name, bytes.fromhex(generator.SEED_ASSET_SHA256[name]))
        for name in generator.SEED_ASSET_PATHS
    )
    root = Path(__file__).resolve().parents[2]
    if source_asset_digests is None:
        source_asset_digests = _source_asset_digests()
    generator_sources = (
        "scripts/build_migration_parity_inputs.py",
        "scripts/build_migration_parity_manifest.py",
        "scripts/migration_parity/channel_inputs.py",
        "scripts/migration_parity/display_inputs.py",
        "scripts/migration_parity/fault_contracts.py",
        "scripts/migration_parity/gpu_batch_inputs.py",
        "scripts/migration_parity/grayscale_inputs.py",
        "scripts/migration_parity/mode_size_matrix.py",
        "scripts/migration_parity/pipeline_contract.py",
        "scripts/migration_parity/projection_inputs.py",
        "scripts/migration_parity/putdata_inputs.py",
        "scripts/migration_parity/point_benchmark.py",
        "scripts/migration_parity/quantize_inputs.py",
        "scripts/migration_parity/target_output_contracts.py",
        "scripts/migration_parity/transform_benchmark.py",
        "scripts/migration_parity/pillow_fixture_adapter.py",
        "scripts/migration_parity/seed_assets.py",
        "scripts/validate_migration_parity_contract.py",
        "scripts/parity_store/model.py",
        "scripts/parity_store/values.py",
        "scripts/parity_store/payload_codec.py",
        "scripts/parity_store/compact_postgres.py",
        "scripts/parity_store/migrations_compact/0001_compact_payloads.sql",
    )
    source_hashes = []
    for relative in generator_sources:
        path = root / relative
        digest = hashlib.sha256()
        with path.open("rb") as source:
            for chunk in iter(lambda: source.read(1024 * 1024), b""):
                digest.update(chunk)
        source_hashes.append((relative, digest.digest()))

    return canonical_value_digest(
        {
            "importer_schema": IMPORTER_SCHEMA,
            "generator_schema": GENERATOR_SCHEMA,
            "typed_value_digest_schema": TYPED_VALUE_DIGEST_SCHEMA,
            "generator_sources": source_hashes,
            "builtin_asset_digests": [
                (name, bytes.fromhex(digest))
                for name, digest in sorted(BUILTIN_ASSET_SHA256.items())
            ],
            "seed_asset_digests": seed_asset_digests,
            "source_asset_digests": sorted(source_asset_digests.items()),
            "manifest_source_ref": MANIFEST_SOURCE_REF,
            "parity_contract": canonical_value_digest(
                _parity_contract_projection(manifest)
            ),
        }
    )


# VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
def _parity_contract_projection(manifest: dict[str, Any]) -> dict[str, Any]:
    """Keep parity identity independent of coverage, benchmark, and shard paths."""

    operations = []
    for surface in manifest["surfaces"]:
        surface_operations = []
        for operation in surface["operations"]:
            requirement_rows = []
            for requirement in operation["requirements"]:
                if "parity" not in requirement["lanes"]:
                    continue
                requirement_rows.append(
                    {
                        key: value
                        for key, value in requirement.items()
                        if key not in {"lanes"}
                    }
                )
            surface_operations.append(
                {
                    key: operation[key]
                    for key in (
                        "id",
                        "kind",
                        "classification",
                        "lifecycle",
                        "source",
                        "targets",
                        "parity",
                    )
                    if key in operation
                }
                | {"requirements": requirement_rows}
            )
        operations.append(
            {"surface_id": surface["id"], "operations": surface_operations}
        )
    return {
        "schema": manifest["schema"],
        "oracles": manifest["oracles"],
        "targets": manifest["targets"],
        "target_profiles": manifest["target_profiles"],
        "parity_interface": manifest["interfaces"]["parity"],
        "surfaces": operations,
    }


class _GeneratedCaseBatchSink:
    """Convert generated documents to normalized 100-case PostgreSQL writes."""

    def __init__(
        self,
        store: InputCorpusStore,
        manifest: dict[str, Any],
        specification_digest: bytes,
        operation_index: dict[tuple[str, str], dict[str, Any]],
        all_profiles: tuple[str, ...],
        asset_content_resolver: Callable[[str], ResolvedAsset],
    ) -> None:
        self.store = store
        self.manifest = manifest
        self.specification_digest = specification_digest
        self.operation_index = operation_index
        self.all_profiles = all_profiles
        self.asset_content_resolver = asset_content_resolver
        self.expected_documents = tuple(manifest["input_index"]["parity"])
        self.documents: dict[str, tuple[bytes, int]] = {}
        self.batch: list[CaseRecord] = []
        self.case_count = 0
        self.inserted_count = 0

    # TODO(pillow-rs#3cyj): Stream cases from each surface producer into this
    # sink. Surface generation still materializes a complete parity document
    # before this 100-case buffer can flush; cross-document consumers now use
    # bounded PostgreSQL case-page lookups instead of retaining case objects.
    # VERIFY: source=reviewed@2026-12-13; parity=pending; benchmark=n/a
    def write_document(self, relative: str, payload: dict[str, Any]) -> None:
        if relative not in self.expected_documents:
            raise ValueError(f"generated parity document is not indexed: {relative}")
        if relative in self.documents:
            raise ValueError(f"parity input document was generated twice: {relative}")
        if payload.get("schema") != "migration-parity/parity-input@3":
            raise ValueError(f"{relative}: unsupported generated parity schema")
        raw_cases = payload.get("cases")
        if not isinstance(raw_cases, list):
            raise ValueError(f"{relative}: generated cases must be a list")
        document_digest = _generated_document_digest(relative, payload)
        for batch_start in range(0, len(raw_cases), MAX_IMPORT_CASES):
            raw_batch = raw_cases[batch_start : batch_start + MAX_IMPORT_CASES]
            if any(not isinstance(raw_case, dict) for raw_case in raw_batch):
                raise ValueError(f"{relative}: generated case must be a mapping")
            prepare = getattr(self.asset_content_resolver, "prepare", None)
            if callable(prepare):
                prepare(_asset_locators(raw_batch))
            for offset, raw_case in enumerate(raw_batch):
                if not isinstance(raw_case, dict):
                    raise ValueError(f"{relative}: generated case must be a mapping")
                self.batch.append(
                    _make_case_record(
                        raw_case,
                        project_id=PROJECT_ID,
                        specification_digest=self.specification_digest,
                        source_document=relative,
                        source_document_digest=document_digest,
                        source_ordinal=batch_start + offset,
                        operation_index=self.operation_index,
                        all_profiles=self.all_profiles,
                        asset_content_resolver=self.asset_content_resolver,
                    )
                )
                self.case_count += 1
                if len(self.batch) == MAX_IMPORT_CASES:
                    self._flush()
        self.documents[relative] = (document_digest, len(raw_cases))

    # VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=n/a
    def finish(self) -> tuple[int, int]:
        missing = set(self.expected_documents) - self.documents.keys()
        if missing:
            raise ValueError(f"generator omitted indexed parity documents: {sorted(missing)}")
        self._flush()
        manifest_digest = manifest_document_digest(self.manifest)
        documents = [
            (MANIFEST_SOURCE_REF, self.manifest["schema"], manifest_digest),
            *(
                (
                    relative,
                    "migration-parity/parity-input@3",
                    self.documents[relative][0],
                )
                for relative in self.expected_documents
            ),
        ]
        with self.store.transaction():
            self.store.register_specification_documents(
                PROJECT_ID, self.specification_digest, documents
            )
            self.store.record_completed_case_import(
                PROJECT_ID,
                self.specification_digest,
                IMPORTER_SCHEMA,
                self.case_count,
                [
                    (relative, self.documents[relative][0], self.documents[relative][1])
                    for relative in self.expected_documents
                ],
            )
        return self.case_count, self.inserted_count

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def case_lookup(
        self,
        case_ids: Iterable[str],
        aliases: Mapping[str, str],
    ) -> Mapping[str, dict[str, Any]]:
        """Build a lazy, 100-case-page lookup for post-generation consumers."""

        return _GeneratedCaseLookup(
            self.store,
            PROJECT_ID,
            self.specification_digest,
            case_ids,
            aliases,
        )

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def _flush(self) -> None:
        if not self.batch:
            return
        batch = self.batch
        # insert_cases is one atomic PostgreSQL function call. Avoid wrapping
        # every flush in an explicit transaction so each 100-case batch maps
        # to one case-data query.
        self.inserted_count += self.store.insert_cases(batch)
        release_assets = getattr(
            self.asset_content_resolver, "release_inserted_assets", None
        )
        if callable(release_assets):
            release_assets(batch)
        self.batch = []


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def import_manifest(
    store: InputCorpusStore,
    manifest: dict[str, Any],
) -> tuple[dict[str, Any], bytes, dict[str, int]]:
    """Generate and import the immutable parity snapshot without case files."""

    assets_root = (parity.FIXTURE_ROOT / "assets").resolve()
    source_asset_digests = _source_asset_digests()
    specification_digest = parity_specification_digest(
        manifest, source_asset_digests=source_asset_digests
    )
    with store.transaction():
        completed = store.completed_case_import_count(
            PROJECT_ID, specification_digest, IMPORTER_SCHEMA
        )
    if completed is not None:
        return manifest, specification_digest, {
            "documents": len(manifest["input_index"]["parity"]),
            "cases_in_manifest": completed,
            "selected_cases": completed,
            "filtered_cases": 0,
            "import_scope": "full",
            "new_cases": 0,
            "already_imported_cases": completed,
        }

    generated_builtin_contents = tuple(
        generated_builtin_asset(name) for name in GENERATED_BUILTIN_ASSET_NAMES
    )
    store.store_blob_contents(generated_builtin_contents)
    verified_seed_contents = _verify_seed_asset_blobs(store, source_asset_digests)
    generated_assets: dict[str, bytes] = {}
    seed_asset_content = _verified_seed_asset_contents(
        source_asset_digests, verified_seed_contents
    )
    del verified_seed_contents

    source_ref = MANIFEST_SOURCE_REF
    with store.transaction():
        store.register_project(PROJECT_ID, "pillow-rs")
        store.register_specification(
            PROJECT_ID, specification_digest, manifest["schema"], source_ref
        )
        _register_catalog(
            store,
            manifest,
            specification_digest,
            {item["id"]: item for item in manifest["target_profiles"]},
            {item["id"]: item for item in manifest["targets"]},
        )

    try:
        from scripts import build_migration_parity_inputs as generator
    except ModuleNotFoundError:
        import build_migration_parity_inputs as generator

    previous_asset_writer = generator.set_target_only_asset_writer(None)

    asset_resolver = _PostgresAssetResolver(
        generated_assets,
        source_asset_digests=source_asset_digests,
    )
    sink = _GeneratedCaseBatchSink(
        store,
        manifest,
        specification_digest,
        parity.build_operation_index(manifest),
        tuple(item["id"] for item in manifest["target_profiles"]),
        asset_resolver,
    )
    previous_context = (
        generator._POSTGRES_CASE_SINK,
        generator._POSTGRES_OUTPUT_ROOT,
        generator._IN_MEMORY_GENERATED_ASSETS,
        generator._IN_MEMORY_SEED_ASSETS,
    )
    generator._POSTGRES_CASE_SINK = sink
    generator._POSTGRES_OUTPUT_ROOT = parity.FIXTURE_ROOT.resolve()
    generator._IN_MEMORY_GENERATED_ASSETS = generated_assets
    generator._IN_MEMORY_SEED_ASSETS = seed_asset_content
    generator._PATTERN_ASSET_CACHE.clear()
    try:
        generator.build_inputs(manifest, parity.FIXTURE_ROOT, assets_root)
        case_count, inserted_count = sink.finish()
    finally:
        generator._POSTGRES_CASE_SINK = previous_context[0]
        generator._POSTGRES_OUTPUT_ROOT = previous_context[1]
        generator._IN_MEMORY_GENERATED_ASSETS = previous_context[2]
        generator._IN_MEMORY_SEED_ASSETS = previous_context[3]
        generator.set_target_only_asset_writer(previous_asset_writer)
        generator._PATTERN_ASSET_CACHE.clear()
        seed_asset_content.clear_cache()

    return manifest, specification_digest, {
        "documents": len(manifest["input_index"]["parity"]),
        "cases_in_manifest": case_count,
        "selected_cases": case_count,
        "filtered_cases": 0,
        "import_scope": "full",
        "new_cases": inserted_count,
        "already_imported_cases": case_count - inserted_count,
    }


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def iter_profile_batches(
    store: InputCorpusStore,
    specification_digest: bytes,
    profile_id: str,
    *,
    maximum_cases: int = MAX_CASE_BATCH_SIZE,
) -> Iterable[tuple[list[dict[str, Any]], int, list[CaseRecord]]]:
    """Yield bounded runner inputs and their typed database records."""

    for records, estimated_bytes in store.iter_case_batches(
        PROJECT_ID,
        specification_digest,
        maximum_cases=maximum_cases,
        profile_id=profile_id,
    ):
        yield (
            records_to_runner_cases(store, records),
            estimated_bytes,
            records,
        )


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def records_to_runner_cases(
    store: InputCorpusStore,
    records: Sequence[CaseRecord],
) -> list[dict[str, Any]]:
    """Hydrate at most 100 cases and their missing built-in assets per page."""

    missing: dict[bytes, None] = {}
    for record in records:
        for asset in record.assets:
            if (
                asset.asset_kind != "builtin"
                or asset.content is not None
                or not isinstance(asset.locator, str)
            ):
                continue
            digest = builtin_asset_digest(asset.locator)
            if digest is not None:
                missing.setdefault(digest, None)
    missing_digests = tuple(missing)
    builtin_contents: dict[bytes, bytes] = {}
    for start in range(0, len(missing_digests), MAX_CASE_BATCH_SIZE):
        page = missing_digests[start : start + MAX_CASE_BATCH_SIZE]
        builtin_contents.update(store.load_blob_contents(page))
    return [record_to_runner_case(record, builtin_contents) for record in records]


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def record_to_runner_case(
    record: CaseRecord,
    builtin_contents: Mapping[bytes, bytes] | None = None,
) -> dict[str, Any]:
    """Restore one project fixture input from the neutral stored value tree."""

    stored = _from_store_tree(record.payload)
    if not isinstance(stored, dict) or not isinstance(stored.get("template"), dict):
        raise TypeError(f"stored case {record.case_id!r} did not restore to an object")
    case = stored["template"]
    step_templates = stored.get("step_templates")
    if not isinstance(step_templates, list) or len(step_templates) != len(record.steps):
        raise ValueError(f"stored case {record.case_id!r} has inconsistent workflow steps")
    case["steps"] = []
    for metadata, step in zip(step_templates, record.steps, strict=True):
        if not isinstance(metadata, dict):
            raise TypeError(f"stored case {record.case_id!r} has invalid step metadata")
        runner_step = dict(metadata)
        runner_step["arguments"] = _from_store_tree(step.arguments)
        case["steps"].append(runner_step)

    asset_templates = stored.get("asset_templates")
    if not isinstance(asset_templates, list):
        raise ValueError(f"stored case {record.case_id!r} has invalid asset metadata")
    stored_assets = {asset.asset_id: asset for asset in record.assets}
    case["assets"] = []
    template_asset_ids = {asset["id"] for asset in asset_templates}
    builtin_contents = builtin_contents or {}
    asset_overrides: dict[str, str] = {}
    for asset_id, asset in stored_assets.items():
        if asset_id not in template_asset_ids:
            continue
        content = asset.content
        if content is None and asset.asset_kind == "builtin":
            digest = builtin_asset_digest(asset.locator or "")
            content = None if digest is None else builtin_contents.get(digest)
        if content is not None and asset.asset_kind in {
            "ref",
            "ref_bytes",
            "builtin",
        }:
            asset_overrides[asset_id] = base64.b64encode(content).decode("ascii")
    auxiliary_asset_overrides = {
        asset_id: base64.b64encode(asset.content).decode("ascii")
        for asset_id, asset in stored_assets.items()
        if asset_id not in template_asset_ids and asset.content is not None
    }
    for metadata in asset_templates:
        if not isinstance(metadata, dict) or not isinstance(metadata.get("id"), str):
            raise TypeError(f"stored case {record.case_id!r} has invalid asset metadata")
        asset = dict(metadata)
        stored_asset = stored_assets.get(asset["id"])
        if stored_asset is None:
            raise ValueError(f"stored case {record.case_id!r} references an unknown asset")
        if asset.get("kind") == "inline":
            if stored_asset.content is None:
                raise ValueError(f"inline asset {asset['id']!r} has no stored content")
            encoding = asset.get("encoding")
            if encoding == "base64":
                asset["data"] = base64.b64encode(stored_asset.content).decode("ascii")
            elif encoding == "utf8":
                asset["data"] = stored_asset.content.decode("utf-8")
            else:
                raise ValueError(f"inline asset {asset['id']!r} has an unknown encoding")
        case["assets"].append(asset)

    if record.expected_observations:
        case["target_expectation"] = {
            "observations": [
                {
                    "step_id": item.step_id,
                    "value": _from_store_tree(item.value),
                }
                for item in record.expected_observations
            ]
        }
    if record.fault_contract is not None:
        case["fault"] = _from_store_tree(record.fault_contract.fault_value)
    # Presence marks PostgreSQL-origin cases even when this workflow has no
    # external asset bytes. The side adapter uses it to keep case stimuli in
    # memory instead of falling back to per-case filesystem workspaces.
    case["_parity_asset_contents"] = asset_overrides
    case["_parity_auxiliary_asset_contents"] = auxiliary_asset_overrides
    return case


class _GeneratedCaseLookup(Mapping[str, dict[str, Any]]):
    """Hydrate requested generated cases from PostgreSQL in pages of 100."""

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def __init__(
        self,
        store: InputCorpusStore,
        project_id: str,
        specification_digest: bytes,
        case_ids: Iterable[str],
        aliases: Mapping[str, str],
    ) -> None:
        self.store = store
        self.project_id = project_id
        self.specification_digest = specification_digest
        case_id_set = case_ids if isinstance(case_ids, set) else set(case_ids)
        self.case_ids = tuple(sorted(case_id_set))
        self.case_id_set = case_id_set
        self.aliases = {
            alias: canonical
            for alias, canonical in aliases.items()
            if canonical in self.case_id_set
        }
        self._case_cache: dict[str, dict[str, Any]] = {}

    # VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
    def __getitem__(self, case_id: str) -> dict[str, Any]:
        canonical = self.aliases.get(case_id, case_id)
        if canonical not in self.case_id_set:
            raise KeyError(case_id)
        cached = self._case_cache.get(canonical)
        if cached is not None:
            return cached

        position = bisect_left(self.case_ids, canonical)
        batch_start = position // MAX_CASE_BATCH_SIZE * MAX_CASE_BATCH_SIZE
        batch_ids = self.case_ids[batch_start : batch_start + MAX_CASE_BATCH_SIZE]
        records = self.store.load_case_batch(
            self.project_id,
            self.specification_digest,
            maximum_cases=MAX_CASE_BATCH_SIZE,
            case_ids=batch_ids,
        )
        cases = {
            case["case_id"]: case
            for case in records_to_runner_cases(self.store, records)
        }
        if len(cases) != len(batch_ids) or set(cases) != set(batch_ids):
            missing = sorted(set(batch_ids) - cases.keys())
            raise ValueError(
                f"generated PostgreSQL case page is incomplete: {missing[:5]}"
            )
        self._case_cache = cases
        return cases[canonical]

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def __contains__(self, case_id: object) -> bool:
        if not isinstance(case_id, str):
            return False
        return self.aliases.get(case_id, case_id) in self.case_id_set

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def __iter__(self) -> Iterator[str]:
        yield from self.case_ids
        yield from (alias for alias in self.aliases if alias not in self.case_id_set)

    # VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=n/a
    def __len__(self) -> int:
        return len(self.case_id_set) + sum(
            alias not in self.case_id_set for alias in self.aliases
        )


def _register_catalog(
    store: InputCorpusStore,
    manifest: dict[str, Any],
    specification_digest: bytes,
    profiles: dict[str, dict[str, Any]],
    targets: dict[str, dict[str, Any]],
) -> None:
    operation_rows = []
    requirement_ids: set[str] = set()
    operation_requirements = []
    for surface in manifest["surfaces"]:
        for operation in surface["operations"]:
            operation_rows.append((surface["id"], operation["id"]))
            for requirement in operation["requirements"]:
                requirement_ids.add(requirement["id"])
                operation_requirements.append(
                    (surface["id"], operation["id"], requirement["id"])
                )

    store.register_operations(PROJECT_ID, specification_digest, operation_rows)
    store.register_requirements(PROJECT_ID, specification_digest, sorted(requirement_ids))
    store.register_operation_requirements(
        PROJECT_ID, specification_digest, operation_requirements
    )

    for profile_id, profile in profiles.items():
        target = targets[profile["target_id"]]
        attributes = {
            key: value
            for key, value in profile.items()
            if isinstance(value, (str, int, bool)) and key not in {"id", "target_id"}
        }
        attributes["features"] = ";".join(profile.get("features", []))
        attributes["target_name"] = target["name"]
        store.register_target_profile(
            PROJECT_ID,
            specification_digest,
            profile_id,
            profile["target_id"],
            attributes,
        )

    for surface in manifest["surfaces"]:
        for operation in surface["operations"]:
            target_support = {
                item["target_id"]: item["support"] for item in operation["targets"]
            }
            for profile_id, profile in profiles.items():
                support = target_support[profile["target_id"]]
                store.register_operation_support(
                    PROJECT_ID,
                    specification_digest,
                    surface["id"],
                    operation["id"],
                    profile_id,
                    support["status"],
                    support.get("reason"),
                    {"backend": profile["backend"]},
                )


# VERIFY: source=reviewed@2026-12-16; parity=pending; benchmark=n/a
def _make_case_record(
    raw_case: dict[str, Any],
    *,
    project_id: str,
    specification_digest: bytes,
    source_document: str,
    source_document_digest: bytes,
    source_ordinal: int,
    operation_index: dict[tuple[str, str], dict[str, Any]],
    all_profiles: tuple[str, ...],
    asset_content_resolver: Callable[[str], ResolvedAsset] | None = None,
) -> CaseRecord:
    assets = _case_asset_records(
        raw_case["assets"], content_resolver=asset_content_resolver
    )
    case_digest = canonical_value_digest(
        {
            "case": {
                key: value for key, value in raw_case.items() if key != "assets"
            },
            "assets": [
                {
                    "asset_id": asset.asset_id,
                    "kind": asset.asset_kind,
                    "media_type": asset.media_type,
                    "expected_sha256": asset.expected_sha256,
                    "content_sha256": asset.content_sha256,
                }
                for asset in sorted(assets, key=lambda item: item.asset_id)
            ],
        }
    )
    payload = {
        "template": _to_store_tree(
            {
                key: value
                for key, value in raw_case.items()
                if key not in {"steps", "assets", "target_expectation", "fault"}
            }
        ),
        "step_templates": _to_store_tree(
            [
                {key: value for key, value in step.items() if key != "arguments"}
                for step in raw_case["steps"]
            ]
        ),
        "asset_templates": [
                {key: value for key, value in asset.items() if key != "data"}
                for asset in raw_case["assets"]
        ],
    }
    verification = raw_case.get("verification", "parity")
    profiles = all_profiles
    fault_contract = None
    if verification == "fault-contract":
        operation = operation_index[(raw_case["surface"], raw_case["operation"])]
        profiles = tuple(operation["fault_contract"]["target_profiles"])
        fault = raw_case["fault"]
        fault_contract = FaultContract(
            contract_id=fault["contract"],
            injection_point=fault["point"],
            fault_value=_to_store_tree(fault),
        )

    steps = tuple(
        CaseStep(
            step_id=step["step_id"],
            surface_id=step["surface"],
            operation_id=step["operation"],
            arguments=_to_store_tree(step["arguments"]),
            receiver_step_id=(
                step["receiver"].get("step_id")
                if isinstance(step.get("receiver"), dict)
                and step["receiver"].get("kind") == "binding"
                else None
            ),
        )
        for step in raw_case["steps"]
    )
    selectors = tuple(
        ObservationSelector(
            step_id=(item if isinstance(item, str) else item["step_id"]),
            field_path=(None if isinstance(item, str) else item.get("field_path")),
        )
        for item in raw_case["observations"]
    )
    expected_observations = tuple(
        ExpectedObservation(
            step_id=item["step_id"], value=_to_store_tree(item["value"])
        )
        for item in raw_case.get("target_expectation", {}).get("observations", [])
    )
    if verification == "expected-output":
        selected_step_ids = tuple(item.step_id for item in selectors)
        expected_step_ids = tuple(item.step_id for item in expected_observations)
        if not expected_step_ids or selected_step_ids != expected_step_ids:
            raise ValueError(
                f"{raw_case['case_id']}: selected observations must exactly match "
                "the recorded output contract"
            )
    record = CaseRecord(
        project_id=project_id,
        specification_digest=specification_digest,
        case_id=raw_case["case_id"],
        surface_id=raw_case["surface"],
        operation_id=raw_case["operation"],
        verification_kind=verification.replace("-", "_"),
        source_document=source_document,
        source_document_digest=source_document_digest,
        source_ordinal=source_ordinal,
        case_digest=case_digest,
        estimated_bytes=0,
        dimensions=_case_dimensions(raw_case),
        requirements=tuple(raw_case.get("covers", [])),
        profiles=profiles,
        payload=payload,
        steps=steps,
        observation_selectors=selectors,
        expected_observations=expected_observations,
        fault_contract=fault_contract,
        assets=tuple(assets),
    )
    estimated_bytes = case_payload_raw_length(record) + sum(
        len(asset.content or b"") for asset in assets
    )
    return replace(record, estimated_bytes=estimated_bytes)


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def _make_asset_record(
    asset: dict[str, Any],
    *,
    content_resolver: Callable[[str], ResolvedAsset] | None = None,
) -> AssetRecord:
    asset_id = asset["id"]
    kind = asset["kind"]
    content: bytes | None = None
    content_digest: bytes | None = None
    locator = asset.get("path") or asset.get("name")
    if kind == "inline":
        if asset["encoding"] == "base64":
            try:
                content = base64.b64decode(asset["data"], validate=True)
            except (ValueError, binascii.Error) as exc:
                raise ValueError(f"inline asset {asset_id!r} has invalid base64") from exc
        elif asset["encoding"] == "utf8":
            content = asset["data"].encode("utf-8")
        else:
            raise ValueError(f"inline asset {asset_id!r} has an unsupported encoding")
        content_digest = hashlib.sha256(content).digest()
    elif kind in {"ref", "ref_bytes"}:
        if content_resolver is None:
            raise ValueError("filesystem-backed parity assets are disabled")
        resolved = content_resolver(asset["path"])
        content = resolved.content
        content_digest = resolved.content_sha256
    elif kind == "builtin":
        name = asset.get("name")
        content_digest = builtin_asset_digest(name) if isinstance(name, str) else None

    expected_sha = asset.get("sha256")
    expected_digest = None if expected_sha is None else bytes.fromhex(expected_sha)
    if content is not None:
        actual_digest = hashlib.sha256(content).digest()
        if content_digest is not None and actual_digest != content_digest:
            raise ValueError(f"fixture asset {asset_id!r} has inconsistent content")
        content_digest = actual_digest
    if expected_digest is not None and content_digest is not None:
        if content_digest != expected_digest:
            raise ValueError(f"fixture asset {asset_id!r} failed its SHA-256 check")
    return AssetRecord(
        asset_id=asset_id,
        asset_kind=kind,
        locator=locator,
        media_type=asset.get("media_type"),
        expected_sha256=expected_digest,
        content=content,
        content_sha256=content_digest,
    )


# VERIFY: source=pending; parity=pending; benchmark=n/a
def _case_asset_records(
    asset_templates: list[dict[str, Any]],
    *,
    content_resolver: Callable[[str], ResolvedAsset] | None,
) -> list[AssetRecord]:
    """Store declared assets and required PILfont glyph sidecars."""

    assets = [
        _make_asset_record(asset, content_resolver=content_resolver)
        for asset in asset_templates
    ]
    for asset in asset_templates:
        if (
            asset.get("kind") != "ref"
            or asset.get("media_type") != "application/x-pilfont"
        ):
            continue
        relative = Path(asset["path"])
        for suffix in (".png", ".gif", ".pbm"):
            glyph_path = relative.with_suffix(suffix).as_posix()
            support_asset = {
                "id": f"__pillow_rs_support__/{asset['id']}/glyph",
                "kind": "ref_bytes",
                "path": glyph_path,
                "media_type": f"image/{suffix.removeprefix('.')}",
            }
            try:
                glyph = _make_asset_record(
                    support_asset, content_resolver=content_resolver
                )
            except FileNotFoundError:
                continue
            assets.append(
                AssetRecord(
                    asset_id=glyph.asset_id,
                    asset_kind="support",
                    locator=glyph.locator,
                    media_type=glyph.media_type,
                    content=glyph.content,
                    content_sha256=glyph.content_sha256,
                )
            )
            break
        else:
            raise FileNotFoundError(
                f"PILfont glyph input is missing beside {asset['path']!r}"
            )
    return assets


def _to_store_tree(value: Any) -> Any:
    if isinstance(value, list):
        return [_to_store_tree(item) for item in value]
    if not isinstance(value, dict):
        return value
    result = {key: _to_store_tree(item) for key, item in value.items()}
    encoding = value.get("encoding")
    kind = value.get("kind")
    data_key = None
    if kind == "inline" and encoding == "base64":
        data_key = "data"
        result["encoding"] = "raw-bytes"
    elif kind == "image" and isinstance(value.get("bytes"), str):
        data_key = "bytes"
    elif kind == "packed_pixels" and isinstance(value.get("data"), str):
        data_key = "data"
    elif kind == "bytes" and encoding == "base64" and isinstance(value.get("data"), str):
        data_key = "data"
        result["encoding"] = "raw-bytes"
    if data_key is not None:
        try:
            result[data_key] = base64.b64decode(value[data_key], validate=True)
        except (ValueError, binascii.Error) as exc:
            raise ValueError(f"invalid base64 parity value at {data_key!r}") from exc
    return result


def _from_store_tree(value: Any) -> Any:
    if isinstance(value, list):
        return [_from_store_tree(item) for item in value]
    if not isinstance(value, dict):
        return value
    result = {key: _from_store_tree(item) for key, item in value.items()}
    kind = value.get("kind")
    encoding = value.get("encoding")
    data_key = None
    if kind == "inline" and encoding == "raw-bytes":
        data_key = "data"
        result["encoding"] = "base64"
    elif kind == "image" and isinstance(value.get("bytes"), bytes):
        data_key = "bytes"
    elif kind == "packed_pixels" and isinstance(value.get("data"), bytes):
        data_key = "data"
    elif kind == "bytes" and encoding == "raw-bytes" and isinstance(value.get("data"), bytes):
        data_key = "data"
        result["encoding"] = "base64"
    if data_key is not None:
        result[data_key] = base64.b64encode(value[data_key]).decode("ascii")
    return result


def _case_dimensions(case: dict[str, Any]) -> dict[str, str | int | bool]:
    dimensions: dict[str, str | int | bool] = {
        "verification": case.get("verification", "parity"),
    }
    modes: set[str] = set()
    sizes: set[tuple[int, int]] = set()
    for step in case.get("steps", []):
        arguments = step.get("arguments", {})
        mode = arguments.get("mode")
        if isinstance(mode, dict) and mode.get("kind") == "literal":
            if isinstance(mode.get("value"), str):
                modes.add(mode["value"])
        size = arguments.get("size")
        if isinstance(size, dict) and size.get("kind") == "literal":
            value = size.get("value")
            if (
                isinstance(value, list)
                and len(value) == 2
                and all(isinstance(item, int) and not isinstance(item, bool) for item in value)
            ):
                sizes.add((value[0], value[1]))
    if len(modes) == 1:
        dimensions["mode"] = next(iter(modes))
    elif modes:
        dimensions["modes"] = ",".join(sorted(modes))
    if len(sizes) == 1:
        width, height = next(iter(sizes))
        dimensions["width"] = width
        dimensions["height"] = height
    elif sizes:
        dimensions["sizes"] = ";".join(
            f"{width}x{height}" for width, height in sorted(sizes)
        )
    return dimensions
