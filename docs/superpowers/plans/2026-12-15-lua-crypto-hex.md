# Lua Crypto and Hex Implementation Plan

> **For agentic workers:** Execute inline, task-by-task, with verification before completion. Preserve unrelated user changes; do not commit automatically.

**Goal:** Provide read-only `crypto` and `hex` globals in every Lua sandbox for raw-byte AES/SM4 CBC/ECB encryption/decryption and strict Hex conversion.

**Architecture:** Add a focused `lua/crypto.rs` using RustCrypto block ciphers, modes and PKCS7, existing bytes views, native memory charges and the shared instruction counter. Install it in `safe_lua`; use userdata modules to prevent assignment and `rawset` shadowing in reusable row environments. No streaming, random generation, password derivation, proprietary envelopes or Lua editor completion subsystem.

**Tech Stack:** Rust, mlua Lua 5.4, aes 0.8, sm4 0.5, cbc/ecb 0.1, hex 0.4.

---

## Confirmed contract

- `crypto.encrypt/decrypt(algorithm, {key, iv?, data, padding})` returns an independent bytes view.
- Exact algorithm names: `aes-{128,192,256}-{cbc,ecb}`, `sm4-{cbc,ecb}`. Keys must be 16/24/32 bytes for AES and 16 for SM4.
- CBC requires a 16-byte IV; ECB rejects any non-nil IV. Padding is required and must be the string `pkcs7`.
- Key/IV/data accept binary strings or bytes views. No automatic decoding, key adjustment, IV prefixing or derivation.
- Hex encode accepts strings/views, emits lowercase text; decode accepts a string with either case, rejects odd length, whitespace, prefixes and invalid characters, returns a bytes view. Empty input is valid.
- Errors raise without returning partial output. Native buffers, outputs and work obey existing sandbox limits; error messages contain no key/payload bytes.

## Tasks

- [x] Add `lua/crypto_tests.rs`, registered in `lua.rs`. Run `cargo test -p proxy-crab-mitm lua::crypto_tests` and verify failure because globals are absent. Tests cover public API, fixed AES and SM4 vectors, all variants, empty and block-aligned padding, invalid parameters/ciphertext/Hex, snapshot semantics, reusable environments and budgets.
- [x] Add workspace/crate dependencies and `lua/crypto.rs`; register installation in `safe_lua`. Use in-place RustCrypto padded encryption/decryption and explicitly charge native buffers before allocation. Run targeted tests until passing.
- [x] Synchronize `docs/lua-api.md`, `skills/proxycrab/references/lua-api.md`, `skills/proxycrab/SKILL.md`, README feature summaries and `skills/proxycrab/evals/evals.json`. Add a temporary-column crypto fixture and execute it in a Rust test with captured body data.
- [x] Run formatting, `cargo test -p proxy-crab-mitm`, manager Lua/redaction tests if practical, JSON fixture consistency checks and diff review. Record actual evidence and any limitations.

## Digest/HMAC extension

Confirmed follow-up: `crypto.digest(algorithm, data)` and `crypto.hmac(algorithm, {key, data})`, exact names `sha256` / `sm3`, independent 32-byte bytes views, binary strings/views, standard empty data and arbitrary-length HMAC keys (including empty keys). Compute only: no verification, truncation, automatic encoding/JSON serialization or streaming API. All sandboxes and existing limits/errors apply.

- [x] Add public API tests in `lua/crypto_tests.rs`; confirm missing-function failures using `cargo test -p proxy-crab-mitm crypto_digest`.
- [x] Reuse sha2, add hmac 0.12 and sm3 0.4; register digest/HMAC functions in `lua/crypto.rs`. Validate inputs before materialization, charge native work including HMAC keys, and reuse existing bytes allocation accounting. Run standard SHA-256/SM3, RFC 4231 HMAC-SHA256 and OpenSSL HMAC-SM3 vectors.
- [x] Extend all-sandbox availability tests and add a digest temporary-column fixture. Synchronize both Lua references, Skill links/evals and README summaries.
- [x] Run full MITM and manager filter/redaction tests, formatting and diff checks; validate eval references and document actual results.

### Digest/HMAC verification

- Initial `cargo test -p proxy-crab-mitm crypto_digest`: three failures because digest/HMAC functions are absent. After implementation, all five new digest/HMAC tests pass; 16 total crypto tests pass.
- Final `cargo test -p proxy-crab-mitm`: 246 unit tests and 73 integration tests pass (319 total).
- Manager filter/redaction regression tests: all 22 pass. Standard SHA-256/SM3, RFC 4231 and OpenSSL vectors include binary/empty inputs and empty/short/long HMAC keys.
- `cargo clippy -p proxy-crab-mitm --all-targets`: completes with only existing warnings, none in added digest/HMAC code or tests.
- Formatting and diff checks pass; all 101 eval IDs are unique, fixture references resolve and digest documentation sections match. The digest Lua fixture is executed by Rust tests; agent-level eval prompts are structurally validated, not externally executed.
- Existing staged changes and the unrelated UI file are preserved; no commit or live desktop mutation was made.

## SHA-512 extension

Confirmed: support both `crypto.digest("sha512", data)` and `crypto.hmac("sha512", {key, data})` with 64-byte results; keep existing contracts. Reuse sha2 without adding dependencies. HMAC-SHA512 uses a 128-byte block size.

- [x] Add a failing SHA-512 test, then extend the existing digest/HMAC dispatch; verify empty/binary data, RFC 4231 short/long keys, 65-byte un-hashed keys and 129-byte hashed keys. Extend invalid-name, resource and all-sandbox tests.
- [x] Synchronize both references, README summaries and agent evals, including the variable output sizes and algorithm-specific HMAC block sizes.
- [x] Run full MITM tests, manager regressions, Clippy, formatting, diff and eval/document consistency checks.

SHA-512 verification: initial targeted test rejects unsupported `sha512`, then passes after dispatch extension. Final MITM tests: 247 unit + 73 integration = 320 passing. Manager filter/redaction: 22 passing. Clippy completes with existing warnings only; formatting/diff checks pass. All 102 eval IDs are unique, fixture references resolve, and both digest sections agree on 64-byte SHA-512 output and 128-byte HMAC block size. No dependencies, commits or live application mutations were added for this extension.

## Verification evidence

- Initial public API tests: six fail because `crypto`/`hex` globals are absent, confirming the red phase. Test vectors were checked against OpenSSL; complete ciphertext expectations include PKCS7 final blocks.
- Final `cargo test -p proxy-crab-mitm`: 241 unit tests and 73 integration tests pass (314 total), including 11 new tests for this feature and actual temporary-column fixture execution.
- `cargo test -p proxy-crab-mgr --test redaction --test filter_dsl`: 22 tests pass. Existing ts-rs serde-attribute warnings remain.
- `cargo fmt --all -- --check`, `git diff --check`: pass. All 99 eval IDs are unique, fixture references resolve, and both Lua crypto documentation sections match.
- `cargo clippy -p proxy-crab-mitm --all-targets`: completes with warnings only in existing, unchanged code. The strict `-D warnings` variant fails on those existing warnings; no unrelated lint fixes were made.
- Agent-level eval prompts were added and structurally validated, not run through an external agent evaluator. No running desktop state was modified, no frontend completion subsystem was added, and no commit was created.
