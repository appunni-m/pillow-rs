# PostgreSQL parity store

This document records pillow-rs's implementation of the cross-project
[parity framework](PARITY_FRAMEWORK.md). PostgreSQL stores immutable inputs
and compact completed-run outcomes. Raw observations, outputs, and reports
remain transient and are never written to parity files. Coverage and benchmark
inputs and artifacts keep their own policies.

The filesystem restriction is parity-specific: no parity case inputs,
generated parity assets, run outcomes, reports, or retry details are persisted
to files. The shared fixture tree still contains 131 pinned asset files
(about 1.1 MB) for file-backed coverage, benchmark, and other non-parity
consumers. Canonical parity generation and execution load pinned asset bytes
from PostgreSQL by digest and pass them in memory; they do not open those
fixture paths. Coverage and benchmark files keep their existing storage
policy.

## Data placement contract

| Location | Parity data stored there |
| --- | --- |
| Version control | Generator code, manifest/specification, and seed asset locator/digest identities. Shared fixture asset files remain for non-parity consumers. |
| PostgreSQL | Immutable generated case inputs and all asset bytes; minimal completed-run identity/counts and failed case IDs linked to deduplicated errors. |
| Process memory | Generated batches, hydrated pages, source/target outputs, observations, diffs, and transient summaries. |
| Coverage/benchmark storage | Their existing file-backed inputs and artifacts; they are outside the parity-only filesystem rule. |

Generated parity cases are created in memory and written directly to
PostgreSQL. Runtime parity reads them from PostgreSQL in bounded pages. Pinned
seed and built-in asset bytes are read from PostgreSQL by content digest; the
checked-in source stores their identities or deterministic generation rules.
Generated built-ins are inserted as a bounded content-addressed blob
batch. The canonical parity path does not read or write case or asset payload
files; the shared fixture files are retained for the separate coverage and
benchmark policies.

When the target database is empty, `make parity-store-seed-assets` reads the
immutable seed objects from commit `3f9dfd403` in memory and verifies their
SHA-256 identities before writing bounded batches to PostgreSQL. Fetch that
commit if the local clone does not contain it. CI fetches it automatically.
An optional `PARITY_STORE_SOURCE_DB` or `PARITY_STORE_SOURCE_DSN` instead copies
the pinned blobs from another PostgreSQL store. Both routes can be resumed
after interruption without creating intermediate files.

## Current design

The versioned Python generator builds the parity contract and cases in memory.
The importer writes at most 100 cases per PostgreSQL call. New imports encode
each case's typed payload as one versioned binary blob and compress it when
that reduces size. Dimensions, requirements, profiles, operation identity,
and asset references remain relational for selection; asset bytes remain
separate content-addressed blobs. Case-page size estimates use the same raw
binary payload encoding plus asset byte lengths, without a JSON serialization
pass. A completed generator snapshot is identified
by its source, schema, and source-asset digests and reused on later runs.
Pinned and built-in asset blobs are hash-checked in PostgreSQL before import
in requests of at most 100 digests. The current 108 unique seed digests take
two reads and 2,975,956 raw bytes; source locators share their cached digest
bytes, so generation does not issue one database query per asset. The importer
clears this seed cache when generation ends.
Generated assets are produced in memory. Large inline parity assets become
content-addressed blobs with their case batch. Small deterministic built-ins
are provisioned once through the bounded blob store; re-imports reuse those
digests. Coverage and benchmark input documents retain their file-backed
policy. The repository retains the manifest, generator, and asset identities
as versioned source material.
Generated parity cases and run outcomes are not written to files; execution
hydrates case and asset bytes from PostgreSQL. The seed command provisions an
empty database from the pinned baseline or an optional source store before
case generation. The
runner reads at most 100 cases per query, invokes
Pillow and pillow-rs through their public adapters, and compares outputs in
memory. For each completed 10,000-case window it stores the snapshot and
target profile, the execution selector needed to distinguish architecture or
adapter, one success count, and failed case IDs linked to deduplicated bounded
errors. Raw observations,
successful outputs, and comparison diffs stay in memory; the run ID and
count summary go to stdout.

Generation memory is not yet bounded to one 10,000-case window.
`build_inputs` materializes the full parity document for each surface before
`_GeneratedCaseBatchSink` can flush its 100-case write buffer. Cross-document
case objects are no longer retained in a corpus-wide map: the final pipeline
benchmark uses a lazy lookup that hydrates PostgreSQL case pages of at most
100. The builder still retains a corpus-wide set of addressable case IDs and
aliases, and each surface's case list remains resident during generation.
Refactor surface producers to yield cases to the sink while keeping only the
current 10,000-case generation window. Document digests are computed
incrementally from one case at a time, avoiding a second full-document
flattened value tree.

The runner emits aggregate counts and completed run IDs to stdout. It does not
print failure details, failed case IDs, or `not_run` case IDs; complete-window
failure details are available through PostgreSQL and can be replayed with
`--retry-failed-run <run-id>`. PostgreSQL retains no successful case IDs,
outputs, observations, diffs, or full result reports.

## Read/write bounds

`MAX_CASE_BATCH_SIZE` is 100. Each full 100-case producer buffer maps to one
case-data write request; no byte-based sub-batching splits it. Therefore a
10,000-case input window uses exactly 100 write requests and 100 read requests
during replay. A final partial page uses one request. Catalog
and snapshot controls are separate bounded requests; they are not case-data
queries. Asset bytes and references travel with their case batch, so there is
no per-asset lookup query. A write batch sends compressed bytes only for the
first asset reference to each digest; further case rows carry the digest. Failed
case records are written in batches of at most 100, and each completed window
has a separate count-completion request. Thus the 100-call figure applies to
case-data batches; run creation/completion and failure batches are separate
bounded writes. PostgreSQL stores asset bytes once by content digest. One-time
provisioning reads pinned seed blobs from the baseline Git objects in memory
or from an optional source PostgreSQL database. Both paths use idempotent
batches of at most 100. Deterministic built-ins are generated in memory and use
the same bounded blob writer. Provisioning creates no case rows or per-asset
queries.

Each runner holds no more than 10,000 cases in an execution window and reads
them in pages of 100. It releases each page after comparison. Failed cases are
written in groups of at most 100, followed by one success-count completion
request for the window. Inputs are incremental; the runner does not hydrate
the complete PostgreSQL corpus. Retrying a stored run reads failed IDs in pages
of 100 and feeds them directly into 10,000-case windows, without collecting the
entire failed-ID set in memory.

The remaining generation-memory limitation is that generator functions
currently assemble complete per-document case lists before the sink flushes
their compact records in batches of 100. Convert those producers to yield
cases directly and resolve cross-case references through bounded PostgreSQL
pages. This is tracked in `pillow-rs#3cyj`.

## PostgreSQL model

The project, specification, operation, profile, requirement, case, dimension,
and asset catalog remains relational. Legacy inputs in `parity_value` and
`parity_value_child` still use the old per-node graph. New imports use a
separate compact payload relation and do not add rows to that graph. The
compact migration adds its document key and relations beside existing case
rows; it does not rewrite, backfill, or delete legacy inputs. The binary codec
preserves null, bool, arbitrary-size int, exact float bits, text including lone
surrogates, bytes, ordered mappings, list/tuple shape, and asset/step
references. It is versioned independently from PostgreSQL migrations. No JSON
or JSONB input column or query is used.

The compact path has been migrated and exercised in a disposable PostgreSQL
database with a representative 100-case sample; see the measurement below.
The populated local database has not been migrated. Its 55.5 GB legacy value
graph stays untouched. The migration entry point refuses to add compact tables
to a database that already contains legacy cases, so deployment uses a separate
empty database on the same persistent PostgreSQL server.

Compact cases link to one `parity_compact_document_v2` row through
`parity_case.compact_document_id`. The source path, schema, and digest are
stored once per generated document. Compact rows leave the legacy per-case
source path, digest, and ordinal columns null; legacy rows keep their existing
values. The compact case reader restores document identity through the foreign
key, and snapshot validation checks it against the registered document index.

Migration 0018 adds digest interning to the legacy typed-value tree. The
existing corpus requires a restartable backfill and hydration verification
before that migration can be applied; the legacy migration runner intentionally
blocks it for an existing uninterned store. Compact input migration 0001 is an
independent lineage: initialization applies shared catalog migrations only
through 0017, then adds compact payload and outcome relations. It leaves
existing case/value rows and migrations 0018–0020 untouched. The compact source
changes have not been applied to the local database.

The legacy migration 0017 introduced compact counts and failure/error links;
migrations 0019–0020 change those legacy tables. Compact v2 outcomes use
separate `_v2` tables and keep run identity, the success count, failed case
IDs, and deduplicated bounded errors. The selected count is derived from the
success count and number of failed IDs; it is not stored. The Python API keeps
result persistence behind the separate `CompactOutcomeStore` port, implemented
by `CompactPostgresStore`. The shared `PostgresStore` catalog adapter no longer
exposes the older outcome writer. Historical migrations remain unchanged. No
migration was applied during this redesign.

Compact migration 0002 adds the execution selector to new run identities while
leaving old rows with an unknown selector intact. Retrying an old row without a
selector is rejected instead of guessing which architecture or adapter ran.

Compact migration 0003 adds the exact case-window identity to new run rows:
SHA-256 over the sorted case IDs with length-prefixed UTF-8 encoding. This
distinguishes repeated 10,000-case windows without storing any selected IDs.
Rows created before migration 0003 have no window identity and cannot be
retried as proven selections.

The run execution selector records the requested and detected CPU
architectures, the detected architecture for SIMD, or the selected GPU adapter
identity hash and host architecture. JavaScript/WASM records its selected
host. Failed-run retry requires an exact snapshot, profile, and selector match;
historical summaries without a selector are not retried under an assumed
architecture. The selector contains no raw output, per-case success data,
timings, or receipts.

`--retry-failed-run` resolves the input snapshot digest recorded by that run,
even after generator source changes. Before reusing it, the runner verifies
that its manifest digest and schema still match and that every stored input
document remains indexed by the current manifest. New full runs continue to
select the current generator snapshot. This keeps historical failures
replayable without rewriting their immutable inputs or importing a duplicate
corpus solely to retry them. During hydration, expected-output cases select
exactly the observations present in their recorded target contract, so older
payloads with stale observation selectors remain immutable and replay against
their declared expected outputs.

Snapshot import metadata is retained only to verify that an immutable input
snapshot is complete: generator identity, document digests, and imported case
count. That is input-catalog state, not parity run state.

### Compact input and outcome relations

Compact migration 0001 adds these relations alongside the shared catalog:

| Relation | Stored fields |
| --- | --- |
| `parity_compact_payload_blob_v2` | One versioned, compressed payload blob per raw payload digest. |
| `parity_case_compact_payload_v2` | Case-to-payload reference; case identity and selectors remain relational. |
| `parity_compact_document_v2` | One source path, schema, and digest per generated parity document; each compact case references its document by integer ID. |
| `parity_blob` and `parity_case_asset` | Content-addressed compressed asset bytes plus per-case asset metadata. |
| `parity_compact_import_v2` | Completed compact import marker and case count for exact importer identity. |
| `parity_compact_run_v2` | Completed window identity/profile, execution selector, selection digest, and success count. |
| `parity_compact_failure_v2` and `parity_compact_error_v2` | Failed case IDs and one bounded row per distinct error signature. |

The compact case blob contains execution values that are not needed to select
a case: template arguments, ordered workflow steps, expected values, fault
values, and typed call metadata. Its digest covers the versioned uncompressed
bytes; compression is an independent field. Dimensions, requirements,
profiles, and asset metadata are selected relationally. Asset bytes use the
existing content-addressed blob relation and are hydrated by the same page
query as each group of at most 100 cases.

One 100-case insert function accepts case metadata, payload blobs, selectors,
and asset references together. It inserts shared blobs once and records case
references atomically. One page read selects at most 100 cases and hydrates
their payload and asset blobs in that same request. No per-case, per-value, or
per-asset SQL calls are allowed. Run failures use 100-case inserts, followed by
one completion update containing the success count. Incomplete windows are
rolled back with their transaction.

The v2 migration stream is independent of blocked v1 migration 0018 so the
populated schema-17 store remains readable and its legacy rows stay untouched.
The disposable sample passed typed round-trip and storage/hydration checks.
Keep v1 intact while the separate v2 database is populated and verified; do not
backfill or copy the legacy value graph.

## Filesystem boundary

Parity inputs, generated parity assets, cached cases, raw outputs, observations,
diffs, summaries, and retry details must not be written to the filesystem.
Canonical Python and JS/WASM runners use PostgreSQL pages, in-memory streams,
and process pipes. Each Python parity adapter request is limited to 100 cases
at both the parent and worker boundaries; its result envelope returns through
stdout and is compared before the next page is retained. Their path-shaped test
inputs use logical in-memory names. Test execution resolves stored blobs from
PostgreSQL. The importer generates assets in memory and loads pinned source
assets from PostgreSQL. It writes no generated parity cases, assets, or
outcomes to parity files. The output guard rejects parity sidecar environment
variables.

The current checkout has no `inputs/parity` case files. The generator rejects
direct file output unless the PostgreSQL case sink is installed, and its
standalone entry point is disabled. The parity runner has no report or
attestation output path; it prints aggregate counts to stdout and rejects
parity sidecar environment variables. Coverage and benchmark input documents
remain file-backed under their separate policies.

The inactive crash case formerly stored under `inputs/quarantine` has been
retired from the filesystem and from generated parity inputs. Its reproduction
contract is documented: `PIL.ImageFont.FreeTypeFont.get_variation_names` on
`font/fonts/variable-name-missing-subfamily.ttf`, loaded at size 20, caused the
Pillow 12.2.0 source process to exit with SIGSEGV (-11). It remains excluded
from active parity and coverage. The font asset remains because other active
font cases reference it.

Coverage and benchmark artifacts remain outside this rule. For example,
`MIGRATION_GPU_WGSL_COVERAGE_OUTPUT` is a coverage artifact and follows the
coverage policy. Benchmark timing reports retain their existing benchmark
policy. Do not put either kind of artifact in the parity input store.
Coverage reduction reads case IDs, operation selectors, and requirement links
from PostgreSQL in pages of at most 100 without hydrating parity payloads or
assets. The coverage tool may still write its separate coverage evidence under
the coverage policy.

The filesystem restriction is parity-specific. It covers all parity inputs
and run outcomes, including temporary adapter outputs. It does not move
coverage or benchmark inputs and reports into PostgreSQL. The checked-in
manifest, generator, and asset digest index are source material; all pinned and
generated asset bytes are read from or written to PostgreSQL.

`make migration-parity-inputs-cache-check` enforces that the active parity and
quarantine input directories contain no files or symlinks. The live runner
rejects configured parity result, execution-receipt, and attestation output
paths, including legacy `MIGRATION_PARITY_OUTPUT` settings; ordinary parity
comparisons remain in memory and only compact counts and failed-case errors
enter PostgreSQL. Coverage and benchmark artifacts keep their existing file
policy, including artifacts under `build/migration-parity`.

Filesystem audit on 2026-12-13: `build/migration-parity` was absent and there
were no active `inputs/parity` case files or quarantine case files. At that
time, bootstrap still read a source-embedded asset bundle. The 2026-12-14
asset migration below removes that byte payload from the source tree. Coverage
and benchmark files are outside this audit.

### Parity source audit (2026-12-14)

The read-only scripts/check_parity_filesystem_boundary.py audit passed: the
retired parity input roots contain no files or symlinks, and checked-in seed
sources contain identities rather than payload tables. The canonical
orchestrator rejects parity sidecar-output environment variables and rejects
non-PostgreSQL input selection. The worker requires PostgreSQL-origin asset
markers; normal parity uses logical in-memory paths. Temporary workspaces and
file result writers are gated to the separate benchmark or coverage lanes.
Ordinary comparisons return through process pipes and remain transient.

The shared `pillow-rs/tests/fixtures/assets` tree contains 131 pinned files
(about 1.1 MB). It is outside the retired parity input roots and remains
available to file-backed coverage, benchmark, and other non-parity tools. The
canonical parity importer verifies and reads pinned seed bytes from PostgreSQL;
the Python and JS/WASM parity workers require database-origin asset markers.
Do not remove the shared files as part of the parity-only storage change.

The source-level query audit confirms that compact case inserts and page reads
each carry at most 100 cases. A case-page query hydrates its compressed payload,
selectors, and referenced asset blobs together. A 10,000-case import therefore
uses 100 case-data write requests; replay uses 100 case-data read requests.
Snapshot/catalog controls and completed-run, failure, and completion writes
are separate bounded requests. Failure rows are written in groups of at most
100. The disposable sample exercised one 100-case write call and one
100-case hydration call.

The ordinary parity call path has no file-backed input or result writer: the
orchestrator and worker require PostgreSQL inputs and reject parity sidecar
paths; case workspaces are logical memory names, and adapter JSON travels only
through process pipes. The PostgreSQL payload codec uses typed binary values,
not JSON/JSONB. Coverage and benchmark files remain outside this parity-only
rule. The source checker was extended to inspect known parity output variables,
require the guard at both canonical runner entrypoints, and preserve an
explicit allowlist for the separate GPU coverage artifact. The benchmark
execution-receipt writer also rejects ordinary parity calls. These new source
checks have not yet been executed, so the prior audit result does not verify
this change. The guard covers declared output paths; code review must still
reject new direct filesystem writes in parity execution.

Two input-pipeline gaps remain: generation still materializes a full surface
document and corpus-wide ID/alias indexes before flushing 100-case writes, and
`scripts/test_gpu_batch.py` still creates and compares its cases outside the
PostgreSQL snapshot and shared runner. The GPU batch migration must retain its
multi-job queue/eager semantics while storing only inputs in PostgreSQL and
keeping observations transient. Neither gap currently writes parity payloads
or results to files, but both bypass bounded incremental generation or the
canonical input path.

Before operation-level parity status can be reconstructed, each completed run
must carry a compact selection identity. Migration 0003 now records a digest of
the exact sorted window; it stores no selected IDs, pixel outputs, or
observations. This separates repeated windows but does not by itself provide
operation/mode success counts.
Aggregate reporting remains `not_proven` until the run plan supplies a
reconstructible operation/mode scope or scoped counts. Explicit ad hoc ID
selections remain identifiable by digest but are not matrix-attributable.

## Known gaps

| Area | State |
| --- | --- |
| Input reads/writes | Compact case pages and writes are capped at 100. A 10,000-case read or write uses 100 case-data queries. The complete corpus is not loaded for replay. |
| Generation memory | The generator materializes each surface's full parity document before compact 100-case writes and retains corpus-wide case IDs/aliases. Final pipeline benchmark references use a lazy PostgreSQL lookup in pages of at most 100. Stream the per-surface producer into bounded 10,000-case generation windows and keep cross-document case objects out of memory. |
| Seed asset source | Source keeps 131 locator/digest identities; 99 unique pinned blobs and nine generated built-ins are hash-checked in two PostgreSQL reads capped at 100 digests, then reused from memory during generation. |
| Bootstrap assets | The current database contains 108 unique pinned and built-in seed blobs totaling 2,975,956 raw bytes; seven encoded samples already existed and two generated `frombytes` inputs were stored through the bounded content-addressed writer. New case imports reference these blobs by digest. |
| Input provenance | The compact migration stores document provenance once and links compact cases by integer ID. Legacy source-provenance columns remain for old rows and are nullable for new compact rows. The local `parity_compact` database contains imported immutable snapshots; the regenerated current snapshot has not been imported. |
| Database size | The current local compact database is 20,384,298,687 bytes with 1,868,540 case rows across 18 specifications. The Docker PostgreSQL filesystem reports 17,108,369,408 bytes free (15.93 GiB). Three stored 188,053-case snapshots share all case IDs, at least 188,021 case payload digests, and every asset set for the 175,265 cases with assets. Existing relation sizes project about 1.41 GB of added rows for another full snapshot. This fits with the three-times reserve plus 10 GiB headroom by about 2.00 GiB if payload and asset reuse holds. The current generator digest is not imported, so verify its exact reuse before import. |
| Parity outputs | Raw results are transient. The local compact database stores completed-window identity and success counts plus failed IDs linked to deduplicated errors. The runner prints transient aggregate counts and run IDs. |
| Run scope identity | Source migration 0003 and both canonical runners now identify each window by a digest of the sorted case IDs; selected IDs remain transient except failed case IDs. This distinguishes windows but does not attribute a mixed window's success count by operation/mode. Migration application, focused outcome-contract verification, and a scoped aggregation design remain open; aggregate parity stays `not_proven`. |
| Run aggregation | `aggregate_migration_parity.py` does not yet consume compact run summaries, so its operation-level parity outcomes remain `not_proven`. It must join counts only to their recorded selection scope and must not infer a latest run or assume every corpus case was selected. |
| Remaining parity callers | `scripts/test_gpu_batch.py` still generates and executes its own cases instead of selecting them from PostgreSQL. Move its public workflows into the shared input contract and runner. |
| Input generation | Case writes are batched at 100, but `build_inputs` still materializes a full per-surface case list and retains corpus-wide IDs/aliases. Stream producers into bounded 10,000-case windows and resolve cross-document IDs through PostgreSQL before claiming bounded generation memory. |
| Parity path identifiers | The manifest retains `inputs/parity/*.json` names as logical source-document IDs. Runtime selection and hydration must use PostgreSQL; those names must never be opened as parity case files. The validator checks their shape and the snapshot checker verifies database coverage. |

### Producer streaming design

The importer must preserve the existing document-content digest and case-ID
contracts while dropping full document lists. Implement a deterministic
producer for each indexed parity document and expose it as a factory that can
be iterated more than once.

1. In the first pass, hash the document header and each canonical case in
   ordinal order. Retain only the running digest, case count, and one case at a
   time. Generated asset writing uses a hash-only callback so this pass does
   not retain or store generated bytes.
2. In the write pass, call the same producer again. Recompute the digest while
   sending each case to `_GeneratedCaseBatchSink`. Keep no more than the
   current 10,000-case generation window, flush case rows and associated asset
   bytes in batches of at most 100, and release generated asset bytes after
   each successful write. Reject the document if its second-pass count or
   digest differs from the first pass.
3. Keep document paths and content digests in PostgreSQL as they are now. The
   first pass supplies the digest before the write pass starts, so existing
   case rows can reference the exact document identity without a staging
   schema or filesystem spool.
4. Remove corpus-wide `all_case_ids`, `all_case_lookup_ids`, and alias maps.
   Let the PostgreSQL case key reject duplicate IDs. Store workflow aliases as
   compact relational rows in bounded batches, then resolve requested aliases
   and pipeline benchmark inputs through indexed case pages capped at 100.
5. Convert `expand_mode_size_parity_cases` and the specialized mode/size
   producers to iterators. Keep only the base cases needed for coverage and
   benchmark construction. Route matrix cases to their existing logical
   document shards as they are yielded, and keep target-output cases grouped
   by their existing size/mode/operation selectors.

The first and second producer passes must be pure with respect to ordering and
case content. Asset generation may repeat CPU work, but must produce the same
content digest. This is a one-time import cost that keeps the existing
snapshot-integrity checks and avoids writing intermediate data. The parity
filesystem boundary remains unchanged. Coverage and benchmark documents
continue through their existing file-backed writers.

### Source and database audit (2026-12-13)

The canonical Python and JS/WASM runners read at most 100 cases per
PostgreSQL page, execute and compare each page in memory, and print aggregate
counts to stdout. They persist no successful case IDs or raw outputs. A
completed window stores its identity and success count plus failed case IDs
linked to bounded, deduplicated errors; failure writes are capped at 100 per
request, and completion is recorded in the same transaction. Windows with
infrastructure or not-run cases are not recorded as completed runs. The parity
output guards reject file sidecars, and parity path operations use logical
in-memory names.

The importer also respects the 100-case PostgreSQL write limit, but it is not
yet bounded to a 10,000-case generation window: `build_inputs` constructs
complete per-surface case lists before the sink can flush them. Corpus-wide
case objects have been removed; only case IDs and aliases remain for index and
reference validation. The final pipeline benchmark hydrates referenced cases
from PostgreSQL in pages of at most 100. Seed blobs are verified in bounded
100-digest reads and reused from memory; generated asset bytes are released
after their database batch is accepted. Document digests are computed from
per-case digests rather than flattening a whole document into a second
temporary tree. Per-surface document lists still require conversion to
case-yielding producers.
`scripts/test_gpu_batch.py` also still creates and compares its own cases
outside the canonical PostgreSQL runner. This review did not apply schema
migrations, import parity cases, run tests, or execute a parity campaign. The
database inventory at that point used read-only queries.

Read-only local audit on 2026-12-13: schema 17; 1,392,156 case rows across 13
snapshots; 55,531,083,455 database bytes (55.53 GB / 51.72 GiB). The largest
relations are `parity_value_child` (21.19 GB), `parity_value` (13.04 GB),
`parity_blob` (3.74 GB), `parity_step_argument` (3.37 GB), and
`parity_case_dimension` (3.35 GB). These are legacy input/value relations; the
compact v2 schema is not installed. This database growth is not parity run
output. The legacy compact run, failure, and error relations each have zero
rows.

Additional read-only storage check on 2026-12-14: the Docker named volume uses
56.44 GB, the database was 55,531,083,455 bytes, and the host had 88 GiB free.
The compact v2 schema and payload table were absent; the importer's preflight
refused to install them beside the populated legacy cases. A later asset-only
migration added the missing pinned seed blobs without changing case rows. At
the time, the 100-case compact sample and capacity review were still pending;
the sample was completed later as recorded below.

The local database remains at schema 17 with the existing typed-value rows.
Compact migration 0001 is source-only for that database and has not been
applied there. It was applied only to the disposable sample database. Its
initializer adds compact relations without rewriting legacy rows. A 100-case
codec, storage, and hydration measurement has been completed; full import still
requires a separate-database capacity preflight and restartable cutover run.
The 64 missing pinned seed blobs were added as content-addressed rows; no case
rows, legacy migrations, or run outcomes were changed. Do not copy the corpus
or apply legacy migrations 0018–0020.

Read-only inventory on 2026-12-14 confirmed 1,392,156 legacy case rows and
1,697,609 case-to-asset references. Before seed migration, the database held
32,565 content-addressed asset blobs. The asset blobs are shared by digest and
reusable within the same database. After adding the missing pinned seeds, the
database holds 32,629 blobs and is 55,531,263,679 bytes; the largest relations are the
legacy `parity_value_child` (21.19 GB), `parity_value` (13.04 GB), and
`parity_blob` (3.74 GB) tables. Compact v2 payload/run relations are absent,
and the legacy run, failure, and error tables each contain zero rows. The
existing 55.5 GB is therefore stored input/catalog data, not parity outputs.
The seed migration added 64 missing unique blobs (615,637 raw bytes) and reused
35 unique blobs; the write path verified the stored bytes by digest. Case data
and prior input rows were left unchanged. The 100-case compact sample is
complete; its planning estimate and safe separate-database cutover are
documented below. No compact cases have been imported into the populated
database.

### PostgreSQL asset migration (2026-12-14)

Pinned asset payloads no longer live in source; `seed_assets.py` contains only
locator/digest identities and deterministic generation rules. The one-time
asset migration verified all 99 unique pinned payloads and nine built-in
binary inputs, totaling 2,975,956 raw bytes, against their digests in batches
of at most 100. The importer retains those verified bytes by digest for the
generation pass, avoiding a second database request per asset. The seven
encoded-format samples already existed in PostgreSQL;
the two generated `frombytes` inputs were sent through the content-addressed
blob writer (one inserted, one reused). New parity pages hydrate built-ins and
pinned references from PostgreSQL, including old rows whose built-in asset
reference predates its digest link. No parity payloads remain embedded in
`run_migration_parity.py`. This added no case rows, schema migrations, or run
outcomes and wrote no files. The local database now contains 32,630 blobs,
1,392,156 legacy cases, and 55,531,263,679 bytes. Coverage and benchmark file
behavior is unchanged. Bounded per-surface generation and the standalone GPU
batch parity caller remain open.

### Full storage review (2026-12-14)

The required storage boundary is parity-only. Parity case inputs and asset
bytes are durable in PostgreSQL; raw outcomes, outputs, comparisons, diffs,
receipts, timings, and reports are transient. Coverage and benchmark inputs
and artifacts remain file-backed under their separate policies.

The compact design is relational where it helps selection and reuse: snapshot,
surface, operation, case, dimensions, requirements, profiles, and asset
references have typed columns and indexes. Non-selector case values use a
versioned typed binary codec, compressed when smaller and deduplicated by
digest. Assets use a separate content-addressed blob table. The payload is not
JSON/JSONB, and the schema does not expand every nested scalar into a separate
row. This avoids repeating the legacy value-tree representation that dominates
the existing database.

The case-data API issues one PostgreSQL request for each 100-case batch on
both import and hydration; the compact writer does not split a batch by encoded
byte size. Therefore a full 10,000-case window requires 100 case write
requests or 100 case read requests. Run identity/completion and bounded
failure batches are separate control writes. Completed windows store the
success count, selection digest, and failed case IDs linked to
deduplicated errors; raw per-case outputs remain transient.

2026-12-15 source review found that large inline parity assets still reached
the old file-backed externalizer before the PostgreSQL case sink. The parity
route now supplies the content-addressed in-memory writer, and the filesystem
boundary checker inspects that route for file-writing calls. The focused audit
passed: there are no parity payload files, the PostgreSQL importer route writes
generated parity documents through its case sink, and parity output sidecars
are guarded. Coverage and benchmark file-backed paths remain allowed.

On 2026-12-14, a read-only check of the local Docker database found schema 17,
1,392,156 legacy case rows, 32,630 reusable asset blobs, and
55,531,263,679 database bytes. Compact v2 tables and compact run/failure/error
tables are absent. The Docker filesystem backing PostgreSQL has
37,560,262,656 bytes free (37.56 GB / 34.98 GiB); this is the relevant local
headroom, not the host's larger free-space figure. The stored size is existing
input data, not run output. It remains untouched. Compact migration preflight
rejects a populated legacy database; compact v2 will use a separate empty
database.

The compact path was measured on a disposable PostgreSQL database using 100
cases stratified across the estimated-size deciles of the latest 181,447-case
legacy snapshot. The existing database was read-only; the sample database was
dropped after measurement. One compact case write request and one page read
request handled the 100 cases. All executable `CaseRecord` fields and typed
payload digests round-tripped exactly. Per-case `source_ordinal` is intentionally
not stored: document identity and digest are stored once, and runtime selection
uses stable case IDs rather than source order. The sample's 100 cases referenced
117 unique asset blobs: 23,854,046 raw asset bytes compressed to 481,031 bytes;
159,294 raw case-payload bytes compressed to 66,905 bytes. Database growth was
1,646,592 bytes. The measured write path, including encoding and compression,
took 0.1592 seconds; page hydration and decoding took 0.0411 seconds. These are
single-run local measurements, not performance claims. The sample database
exposed a composite-field mismatch: compact dimensions must bind `text_value`
as `BYTEA`, matching the shared catalog's lossless storage for surrogate-
containing text. The migration type was corrected and the isolated round trip
then passed.

### Compact snapshot reuse audit (2026-12-16)

A read-only review of the local compact database measured 19 GB across 17
immutable snapshots. It contains 1,868,540 snapshot-scoped case rows but only
188,053 distinct case IDs and 188,201 compact payload blobs. Asset reuse is
already effective, with 2,311,746 case references pointing to 23,645
content-addressed blobs. The repeated storage is mainly relational case
metadata and its indexes. Profile rows occupy about 3.6 GB, dimension rows and
indexes about 4.3 GB, requirement rows about 1.1 GB, and asset references and
indexes about 1.3 GB.

The next compact schema should separate reusable case content from snapshot
membership. A canonical case digest should identify one content row owning its
typed payload, selectors, and asset references. Each immutable snapshot should
map its case ID and document identity to that content row. This preserves old
snapshots while allowing later snapshots to reuse unchanged cases. Migration
must be additive, bounded, and digest-verified. Keep the current tables and all
stored data until the new reader proves exact snapshot membership, selectors,
assets, and payloads. This storage reduction is tracked in
`pillow-rs#zkdc`. No database migration or data rewrite was performed during
this audit.

### Capacity estimate and cutover plan (historical estimate from 2026-12-14)

The measured 1,646,592-byte database growth for 100 cases projects linearly to
2,987,691,786 bytes (2.99 GB / 2.78 GiB) for the latest 181,447-case snapshot.
Reserve three times that amount, 8,963,075,359 bytes (8.96 GB / 8.35 GiB), for
sample variance, indexes, and PostgreSQL overhead. This is a conservative
planning allowance, not a statistical upper bound or a substitute for checking
the actual server volume immediately before import.

The read-only local Docker check at that time found 37,560,262,656 bytes free
(37.56 GB / 34.98 GiB) on the filesystem backing PostgreSQL. That historical
measurement suggested the same-volume capacity was adequate. It has since been
superseded by the current preflight below.

Keep the existing schema-17 database and its 55.5 GB legacy graph intact. Create
a separate empty database on the same persistent PostgreSQL server for compact
v2, apply only its catalog and compact migration lineages there, then import
the versioned snapshot. Do not backfill the legacy graph or place compact v2
tables beside legacy cases. Import cases through 10,000-case generation
windows, with no more than 100 cases per PostgreSQL case-data call. A failed
import can restart from the beginning: batch inserts are idempotent and check
case, document, and payload digests; the completed-snapshot marker is written
only after all documents and case counts validate. The importer still needs
bounded 10,000-case generation windows before this cutover is executable.

The canonical importer writes cases directly to PostgreSQL in batches of 100,
but the generator still holds a complete surface document in memory before the
sink flushes those batches. `scripts/test_gpu_batch.py` also creates its own
live parity cases outside the reusable PostgreSQL input catalog. These are the
remaining input-pipeline gaps; neither writes parity inputs or outputs to the
filesystem. No writes or migrations were made in the existing database, and no
builds, tests, or parity runs were performed during this review. The disposable
sample database was migrated, populated with 100 cases, measured, and dropped.

### Current capacity preflight (2026-12-16)

The read-only check of the persistent Docker volume found 105,088,212,992 bytes
total, 82,594,410,496 bytes used, and 17,108,369,408 bytes free (15.93 GiB).
The connected `parity_compact` database is 20,384,298,687 bytes and contains
1,868,540 case rows across 18 specifications. A read-only comparison of its
three full 188,053-case snapshots found identical case-ID sets. Each pair
shares 188,021 to 188,039 case payload digests. All asset signatures match for
the 175,265 cases with assets. Across the entire database there are 188,201
unique compact payload blobs (5,247,105,839 stored bytes) and 23,645 unique
asset blobs (901,285,349 stored bytes). The current source digest
`84f826ed5ba527e6421f1e396575ca30da58cef024090dd8def0c6d1379be76d` has no
completed import, so its exact payload and asset reuse is still unverified.

Scaling each existing case-related relation's measured size by the row count
of one complete snapshot estimates about 1,406,032,844 bytes of additional
relation and index storage. Three times this estimate plus 10 GiB operational
headroom is 14,955,516,772 bytes. Against 17,108,369,408 free bytes, that
leaves about 2,152,852,636 bytes (2.00 GiB). This is conditional planning
evidence because it assumes the current generated payloads and assets reuse
the stored digests and the existing per-row storage rates remain representative.

No full import or volume change was started. Before cutover, compare the
current generated case and asset digests against PostgreSQL in bounded pages,
then repeat the capacity check. Proceed only when measured additional growth
plus the three-times reserve and 10 GiB operational headroom fits. Keep the
existing volume and its databases intact while resolving capacity.

## Design decisions and migration order

1. Keep source code and the fixed manifest in the repository; generate parity
   cases and generated assets in memory and store them only in PostgreSQL.
   Coverage and benchmark artifacts keep their separate policies.
2. Keep normalized SQL rows for selection and identity. Store each typed
   execution payload in the versioned binary codec, compressed and
   content-addressed; keep assets separately compressed and content-addressed.
   Never use JSON/JSONB for stored payloads.
3. Stream producers directly into a 100-case buffer. Replace corpus-wide case
   object maps with indexed database lookups; compute snapshot and document
   digests incrementally. One case-data request per batch must write or hydrate
   all payloads and referenced assets: 100 writes or reads per 10,000 cases.
   Snapshot and run-outcome controls remain separate and bounded.
4. Keep completed run data to its identity/profile, success count, and failed
   case IDs linked to deduplicated bounded errors. Derive selected count from
   those stored outcomes. Do not persist passing IDs, images, outputs,
   observations, diffs, or timings.
5. Keep compact input tables in their independent migration lineage. Do not
   rewrite applied migrations or force the blocked v1 backfill. Preserve the
   old value graph until compact parity and hydration are verified.
6. The representative sample, capacity estimate, and separate-database
   cutover plan are complete. Before import, add the bounded 10,000-case
   producer path and run a fresh space preflight against the actual PostgreSQL
   volume. Keep the 55.5 GB legacy database intact; do not copy or backfill its
   value graph.

## Local and CI use

Use `make parity-db-init` for a local Docker PostgreSQL instance with its
persistent volume. A newly created local environment targets `parity_compact`
and uses `parity` as the seed source. Existing ignored local configuration is
preserved; set `PARITY_STORE_DB=parity_compact` and
`PARITY_STORE_SOURCE_DB=parity` there before switching an existing volume. On
that volume, `make parity-db-init` creates the target database without
dropping or replacing the volume. `make migration-parity-inputs-postgres` then
applies the compact schema, copies missing seed blobs directly from the source
database, and imports the immutable case snapshot. For another source server, set
`PARITY_STORE_SOURCE_DSN` in the environment or ignored local configuration.
GitHub Actions requires `PARITY_STORE_DSN` to connect to the shared persistent
store, so its parity database job reuses versioned snapshots instead of
creating an ephemeral database. Keep DSNs in environment variables or ignored
local configuration. A completed snapshot with the same generator identity is
reused and must not be regenerated on each CI run.

### Native CPU verification in GitHub Actions

The CI workflow runs the frozen CPU profile on native ARM64 and x86-64
hosts. It splits the ordered corpus into 10,000-case shards and groups the
architecture selectors into separate jobs. Each job reads case IDs and
hydrates inputs in pages of at most 100, then validates parity and the
reported CPU strategy and fallback reasons. A host must match the requested
architecture before it runs. Unsupported instruction sets may select a
documented fallback, so a passing fallback does not establish native kernel
coverage for that instruction set.

Independent native strategy probes run on both hosts and across the x86 build
profiles even when the shared database is unavailable. They compare F32 Resize
pixels with the isolated Pillow oracle and verify the selected strategy and
its fallback reasons. These probes do not replace the database-backed corpus.

Additional x86-64 jobs compile the SSE3, SSSE3, AVX, AVX2 and FMA build
profiles used by compile-time strategy gates. These jobs check the runner's
CPU flags before executing the resulting binaries. AVX-512F uses runtime
dispatch in the ordinary build. Native AVX-512F coverage requires a runner
that actually advertises that feature.

To run the full AVX-512F lane, register a trusted Linux x64 self-hosted
runner with the custom `avx512f` label and dispatch CI with `run_avx512f`
enabled. The job checks the OS-exposed CPU flag and requires the F32 Resize
probe to select AVX-512F. Each shard then checks the full CPU corpus with
the same strategy audit. The runner needs Python, Rust installation access,
and network access to `PARITY_STORE_DSN`. Keep this runner restricted to
trusted code. Standard hosted x64 jobs may use a fallback when AVX-512F is
unavailable and cannot certify that kernel.

Configure the repository Actions secret `PARITY_STORE_DSN` for the shared
PostgreSQL instance, with network access from both runner operating systems.
The snapshot must include its pinned seed blobs or have a configured source
database for the initial copy. Set the optional `PARITY_STORE_SOURCE_DSN`
Actions secret to that source database when copying seeds is necessary. The
workflow reuses the snapshot by digest.
Run output stays in memory. PostgreSQL retains counts and distinct failures.
Fork pull requests do not receive the secret, so these database-backed jobs
are skipped for forks.

The compact database still requires a passing capacity preflight before its
next full import. The current Docker volume has less free space than the
conservative estimate requires. Exact content reuse remains unmeasured and is
tracked in `pillow-rs#3cyj`.
