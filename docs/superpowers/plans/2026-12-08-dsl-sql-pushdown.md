# DSL SQL Pushdown Implementation Plan

**Goal:** Reduce capture decoding and Rust evaluation by extracting conservative SQLite predicates, without changing DSL results or API contracts.

**Architecture:** Bound the AST extraction work; use bound SQLite values, preserve unsigned comparisons and Code's canonical decimal/NULL semantics. Split exact AND subtrees from the residual; conservatively project mixed OR/NOT while retaining their original residual. Disable only URI pushdown under read-time redaction, and all pushdown for explicit-ID reads. Required policy compilation precedes SQL; SQL-rejected rows skip runtime redaction, while candidate failures remain fail-closed. Preserve active in-progress tracking over the original scanned range. No new indexes or public HTTP fields.

**Tech Stack:** Rust, rusqlite/SQLite, existing DSL AST and manager tests.

## Tasks

- [x] Record the pre-change release-mode manager benchmark using a marked, disposable snapshot of an active Session (roughly 140k captures). Never open the original workspace with ProxyCrab or a writable SQLite connection.
- [x] Add `crates/proxy-crab-mitm/src/dsl/sql.rs` and differential tests for projection/residuals, Code NULL/negation/canonical integers, unsigned bounds, text case/escaping/NUL, mixed Boolean expressions and extraction-budget fallback.
- [x] Pass predicates through `storage.rs` and `runtime.rs`; integrate range-query pushdown in `crates/proxy-crab-mgr/src/manager.rs`. Keep explicit-ID reads unchanged; exclude URI from redacted pushdown and test candidate-only redaction failures. Preserve bounds, limit/order and active in-progress IDs.
- [x] Test manager differential results against explicit-ID evaluation, pagination and active/redacted reads.
- [x] Update `skills/proxycrab/references/filter-dsl.md`, related HTTP/project docs and Skill eval expectations. The Skill scripts and API shapes remain unchanged.
- [x] Run Rust tests, formatting, Skill tests; benchmark identical queries on the same snapshot with the pre-change and post-change binaries and compare every returned ID. Record medians and limitations in `docs/dsl-query-performance.md`.

## Verification

```sh
cargo test -p proxy-crab-mitm -p proxy-crab-mgr
cargo fmt --all -- --check
node --test skills/proxycrab/scripts/*.test.mjs
cargo test --release -p proxy-crab-mgr --test dsl_benchmark -- --ignored --nocapture
```

The manual benchmark requires `PROXYCRAB_DSL_BENCH_WORKSPACE` (marked snapshot) and `PROXYCRAB_DSL_BENCH_OUTPUT` (local result file). It measures the real manager query path, with one warm-up and seven measured iterations; it does not include HTTP/UI transport or body-dependent Lua processing.
