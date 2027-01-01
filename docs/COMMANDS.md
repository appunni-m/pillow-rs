# Command reference

Run commands from the repository root with GNU Make 3.81 or newer. On Windows,
use a shell with GNU Make and the required toolchains, as CI does. Start with
`make help`; `make help-all` lists the specialized parity and coverage lanes.
Push and pull-request CI runs parity without collecting coverage. To collect
Python migration-parity coverage, manually dispatch CI with `run_coverage`
enabled.

| Task | Command | Effect |
| --- | --- | --- |
| Python development environment | `make setup-venv PYTHON=python3.12` | Creates this checkout's virtual environment and installs pinned tools |
| Explicit GPU stream parity | `make gpu-batch-parity` after `make build-parity` | Requires a usable GPU; compares live Pillow pixels for queued and eager execution |
| Explicit GPU batch timing | `make gpu-batch-benchmark` | Prints completed-work queued/eager GPU throughput versus sequential Pillow without JSON artifacts |
| Build for comparison | `make build-parity` | Builds the replacement without installing over the Pillow oracle |
| Build for application use | `make build` | Installs the replacement into the selected environment |
| Build npm package | `make build-wasm-release` | Compiles the shared Node/browser WASM artifact |
| One parity case | `make migration-parity-case CASE_ID=<id>` | Runs the selected input against source and target |
| Reusable parity framework | [Project-neutral model and adapter guide](PARITY_FRAMEWORK.md) | Defines the shared immutable-input contract, project-owned adapter boundary, storage conformance profile, and cross-project adoption steps |
| PostgreSQL parity input store | `make migration-parity-inputs-postgres` | Creates or initializes the compact target database, copies missing pinned seed blobs directly from a source PostgreSQL store in batches of at most 100, then imports immutable typed cases in 100-case calls. Local development uses Docker PostgreSQL with a persistent named volume; a configured `PARITY_STORE_DSN` selects a shared server. PostgreSQL also retains completed-run counts and failed case IDs linked to deduplicated errors; raw outputs stay transient. See [store operations and Pillow adapter](PARITY_STORE.md). |
| Run selected parity cases from PostgreSQL | `make migration-parity-test MIGRATION_PARITY_CASE_IDS='<id>,<id>'` | Reads and executes up to 100 cases per PostgreSQL page. Completed counts and failed IDs/errors are retained in PostgreSQL; raw outputs and comparisons stay transient. One explicit run accepts at most 10,000 IDs. |
| Same cases on CPU, SIMD, and GPU | Set `MIGRATION_TARGET_BACKEND=cpu`, `simd`, or `gpu` and run `make migration-parity-test` with the same `MIGRATION_PARITY_CASE_IDS` | The runner selects the backend; parity inputs and requirements are backend-neutral |
| CPU architecture parity matrix | `make migration-parity-test-cpu-architectures` | Replays the same selected parity inputs under each configured CPU architecture selector |
| GPU adapter parity matrix | `make migration-parity-test-gpu-adapters` | Enumerates native WGPU adapters and replays the same parity inputs on each physical adapter; set `MIGRATION_GPU_ADAPTER_INDICES='0 2'` to select a subset |
| GPU batch admission fault contract | `make migration-parity-test-gpu-fault-contract` | Runs the generated target-only contract on GPU with the test-api build feature |
| Review repetitive cases | `make migration-parity-reduction ...` | Legacy file-backed reducer is not compatible with the PostgreSQL-only parity contract; migrate or retire it before use |
| Complete runtime campaign | `make test` | Runs backend, Node/browser, and reverse Pillow coverage lanes |
| Format check / fix | `make fmt` / `make fmt-fix` | Checks / changes Rust formatting |
| Consolidated quality gate | `make quality` | Runs the large-file diff guard, rustfmt, Clippy, Rust file/function size ratchets, API-boundary and architecture checks, repository-map and documentation checks, and source/binding/spec policies |
| Local large-file commit guard | `make install-hooks` | Installs a pre-commit hook that rejects newly staged files at or above 1 MiB unless their exact path has a reviewed size ceiling and reason in `scripts/check_large_files.py` |
| Large-file diff guard | `make large-files-check` | Checks the latest commit diff for files at or above 1 MiB that lack an exact-path approval |
| Compatibility lint command | `make lint` | Alias for `make quality` |
| Rust checkstyle | `make checkstyle` | Reviews files from 800 lines; enforces 1,000-line file and 100-line function limits plus legacy-baseline growth |
| Checkstyle baseline maintenance | `make checkstyle-update-baseline` | Records reviewed file/function reductions and lowers the per-file wildcard-use baseline; inspect all baseline diffs |
| Rust size policy and legacy inventory | [Rust size policy](RUST_SIZE_POLICY.md) | Defines counting rules, exclusions, baseline behavior, owners, and reducer issues |
| Rust lint | `make clippy` | Runs workspace Clippy and reports function-size violations only above the 100-line hard limit |
| Source map | `make repo-map-update` / `make repo-map-check` | Regenerates / validates the tracked source inventory |
| Operation source crosswalk | `make operation-source-crosswalk` | Generates the ignored manifest→Python→PyO3→backend crosswalk and Rust module inventory; input declarations never count as execution |
| Operation crosswalk check | `make operation-source-crosswalk-check` | Checks the PostgreSQL-backed crosswalk and prints aggregate counts without saving case IDs |
| Documentation checks | `make docs-static-check` / `make docs-check` | The full check also reads the PostgreSQL snapshot for the crosswalk |
| Implementation structure | `make implementation-structure-inventory` / `make implementation-structure-audit` | Inventories maintained paths and audits additions and moves against the shared guide |
| Full operation and pipeline benchmark | `MIGRATION_BENCHMARK_PROFILE=standard make migration-parity-benchmark` | Benchmarks every declared operation and pipeline workload against Pillow, CPU, SIMD, and GPU; see the protocol |
| CPU architecture benchmark matrix | `MIGRATION_BENCHMARK_PROFILE=standard make migration-parity-benchmark-cpu-architectures` | Reuses the correctness-gated inputs for each CPU architecture selector and writes a separate result and parity artifact per selector; use `MIGRATION_BENCHMARK_ARGS='--workload-id <id>'` and `MIGRATION_CPU_BENCHMARK_ARCHITECTURES` to narrow a large sweep |
| GPU adapter benchmark matrix | `MIGRATION_BENCHMARK_PROFILE=standard make migration-parity-benchmark-gpu-adapters` | Reuses the correctness-gated inputs for each enumerated physical WGPU adapter, recording adapter identity in each separate result; `MIGRATION_GPU_ADAPTER_INDICES` selects a subset |
| Selected Pillow-SIMD workloads | `PILLOW_ORACLE_PYTHON=<pillow-python> PILLOW_SIMD_PYTHON=<pillow-simd-python> .venv/bin/python scripts/run_pillow_simd_benchmark.py --workload-id <id>` | Runs only the named full-size parity-backed x86 workload, with separate result and parity artifacts; repeat `--workload-id` for additional cases |
| Parallel CPU comparison | `MIGRATION_BENCHMARK_PROFILE=standard make migration-parity-benchmark-parallel-cpu` | Builds the opt-in Rayon feature and compares Parallel CPU with ordinary Pillow across the same full workload set |
| Benchmark smoke test | `make bench MIGRATION_BENCHMARK_PROFILE=quick` | Runs the maintained smoke cohort; see the protocol |
| Documentation setup | `make docs-setup` | Installs the hash-locked documentation tools into `.venv-docs` |
| Documentation checks | `make docs-lint` | Checks public document links, commands, attribution, and package identity |
| Site build / preview | `make docs-build` / `make docs-serve` | Builds static HTML / serves it at localhost:8000 |
| Version synchronization | `make release-lock-update` / `make release-version-check` | Refreshes Cargo/npm workspace versions / checks declarations with Python 3.12 |
| Release preparation | `make release-check` | Builds and inspects registry artifacts; requires a clean checkout |
| Cache cleanup | `make clean` | Removes Python bytecode and the temporary report |
| Build cleanup | `make clean-all` | Also removes Cargo build outputs |

ImageBatch prototype-specific targets and scripts have been removed. Use the
separate [explicit GPU executor](IMAGE_BATCHING.md); its focused
[validation lanes](GPU_BATCH_VALIDATION.md) print evidence without JSON files.

Setup installs dependencies; ordinary help and documentation builds do not.
Documentation builds require `make docs-setup` once. They do not execute
benchmarks. `make docs-serve DOCS_PORT=8001` changes the preview port; stop with
Ctrl-C. CPU/GPU parity and coverage require the dependencies described in
[Contributing](../CONTRIBUTING.md).

The CPU architecture sweep accepts `MIGRATION_BENCHMARK_PROFILE`,
`MIGRATION_BENCHMARK_ARGS`, and `MIGRATION_CPU_BENCHMARK_ARCHITECTURES`. Its
default architecture list is the same one used by CPU architecture parity.
The GPU adapter sweep uses the same selected case/workload inputs on every
native WGPU adapter; `MIGRATION_GPU_ADAPTER_INDICES` can restrict the inventory.
Select a focused profile or exact IDs before starting a large sweep. The
benchmark artifacts record physical adapter identity and remain separate per
adapter.

Parity runners print a transient count summary and run IDs. PostgreSQL retains
immutable parity inputs plus completed-run counts and deduplicated failure
details; raw outputs remain transient. Coverage and benchmark tools retain
their separate input and output policies.

Parity case documents do not declare backend applicability. Run the same case
IDs with `MIGRATION_TARGET_BACKEND=cpu`, `simd`, or another supported backend;
the selected profile is part of the transient run selection. For strict GPU or
SIMD parity, use the corresponding `migration-parity-test-*-strict` target with
the same `MIGRATION_PARITY_CASE_IDS`; deferred workflows fail if the requested
backend cannot be proven or a fallback is recorded. File-based execution
sidecars are disabled. The GPU batch fault contract is a separate GPU-only API
workflow and does not replace normal parity on GPU or SIMD.

The root fontdone targets own a pinned checkout under `build/`. To contribute
to fontdone itself, clone that repository separately and use its own Makefile.

`make migration-parity-font-native-coverage` builds the Rust font coverage
driver and records native font coverage observations
in `build/migration-parity/font-native-observations.json`. Returned values and
API exceptions are reported separately; this command does not assert parity.
