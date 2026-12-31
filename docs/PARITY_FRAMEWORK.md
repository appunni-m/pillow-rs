# Cross-project parity store

This framework defines how projects create and reuse deterministic inputs for
parity runs. PostgreSQL stores immutable input snapshots and a compact summary
for each completed run window. Raw outputs remain transient. Coverage and
benchmark inputs and artifacts follow their own policies.

## Contract

- Versioned source code defines the public operation inputs, deterministic
  generators, schemas, and seeds. A digest of only the relevant source,
  parameters, schemas, and binary inputs identifies an immutable snapshot.
- Keep only seed identities and deterministic generation rules in source.
  Provision irreducible binary seeds into PostgreSQL from memory, or stream them
  directly from the canonical PostgreSQL store. Do not embed parity payload
  bytes in source or stage them in files.
- Generate case batches in memory and insert them directly into PostgreSQL.
  Never write parity inputs, generated assets, caches, raw outputs, reports,
  observations, or diffs to the filesystem.
- Keep selection metadata in normalized typed relations. Do not use JSON/JSONB
  columns or SQL JSON operators. Store execution payloads as versioned,
  type-tagged binary blobs rather than expanding each nested node and edge into
  rows. Store binary assets separately by digest, with length and compression
  metadata.
- Reuse a complete snapshot when its generator identity is unchanged. A changed
  generator creates a new immutable snapshot; it does not overwrite existing
  input content.
- Read only the next case page. Adapters execute the public reference and
  candidate APIs and compare results in memory. Release each page before
  loading the next.
- For each completed run window, persist its success count and failed case IDs
  linked to deduplicated, bounded error records. Retain only the minimal run
  identity needed to replay failures against the same snapshot, target profile,
  exact selected window, and selected architecture or device. Identify a window
  with a digest of its sorted case IDs; do not retain selected IDs beyond the
  failure rows. Keep outputs, observations, diffs, timings, and
  reports transient. Print the run ID and counts to stdout; retrieve failed
  case details by run ID from PostgreSQL.
- Keep path behavior in memory adapters. A path-shaped argument is a logical
  name; it must not create or read a case file.

## Batch contract

The maximum case read or write batch is 100. A 10,000-case import makes 100
case-data write requests; replay makes 100 case-data read requests. Catalog
registration, snapshot checks, and run-outcome writes are separate bounded
control requests. Each case-data request carries the complete payload and its
asset references; page reads hydrate referenced assets in the same request.
Never issue a query per case, nested value, or asset.

Each producer emits cases into a 100-case buffer and releases flushed payloads;
it must not retain earlier case payloads. Each runner retains at most 10,000
cases in one execution window and hydrates them as 100-case pages. Larger runs
continue in consecutive windows. Failure rows are written in groups of at most
100; successful cases are represented only by a count for the completed
window.

## Data model

Keep project, snapshot, operation, profile, requirement, and case-selection
metadata in normalized relations so SQL can select a bounded page without
loading the corpus. Store each case's execution payload in a versioned,
type-tagged binary format, compressed and deduplicated by its canonical digest;
do not expand arbitrary nested payloads into a row per scalar and child edge.
The codec must preserve exact integer and floating-point values, mapping order,
sequence order, and references supported by the shared typed-value model. A
project that needs typed-array dtype or shape must add those as an explicit
typed-value variant and binary codec tag before storing such inputs. Large
binary assets remain separate content-addressed blobs. Record codec and
compression versions, uncompressed length, and the digest of canonical bytes.
Neither payloads nor assets use JSON or JSONB in PostgreSQL.

Allow identical case content to be shared across immutable snapshots. Store
reusable case content once under its canonical case digest, then map each
snapshot's stable case ID and document identity to that content. Keep selectors
and asset references with reusable case content when their meaning is part of
the case. A changed snapshot can reuse unchanged cases and add only new or
changed content. Preserve every prior snapshot and its membership rows. Page
reads must still select by snapshot and return complete cases, selectors, and
assets in one bounded request.

Keep compact run counts and failed-case/error links in separate relations.
Projects may add selection dimensions without database enums. Binary asset and
payload blobs are verified against their digests when read.

Database migrations that rewrite existing inputs must be restartable in
100-case pages. Verify that hydrated cases retain their canonical digest
before retiring the previous representation. Measure temporary disk needs
before large backfills or table rewrites.

## Ownership

| Layer | Owns |
| --- | --- |
| Input producer | Deterministic generators and typed in-memory batches |
| Project adapter | Public call conversion, invocation, and output normalization |
| Input store | Immutable snapshots, normalized records, blobs, and bounded reads/writes |
| Campaign runner | Selection, orchestration, comparison, and transient raw results |
| Outcome store | Completed-window success counts and failed-case error links |

The PostgreSQL adapter is the reference implementation. Another database may
implement the same contract after meeting the same storage and batch rules.

## Local and CI use

Local development may use Docker PostgreSQL with a persistent named volume.
CI may use a central PostgreSQL service holding the immutable input snapshots.
Credentials belong in environment variables or an ignored local configuration
file. Initialize and upgrade the schema through versioned migrations. Provision
immutable snapshots and seed blobs in PostgreSQL, then reuse them rather than
regenerating inputs on every CI run. When moving data between PostgreSQL
instances, stream bounded rows directly between connections without a
filesystem dump or intermediate file.
