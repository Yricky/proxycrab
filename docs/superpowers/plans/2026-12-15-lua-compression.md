# Lua Compression Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add independent, read-only `compression.compress(data, encoding)` and `compression.decompress(data, encoding)` to every Lua sandbox.

**Architecture:** Stream binary strings and immutable snapshots of edited/file-backed Bytes inputs through the existing codecs. Collect output in Lua-owned binary chunks and construct a new memory-backed Bytes view under the shared 16 MiB memory budget, without a static input size cap or temporary output files. Preserve the existing native work budget and all Body/header behavior.

**Tech Stack:** Rust, mlua, flate2, brotli, zstd; no new dependencies.

---

## Confirmed contract

- Only gzip, deflate (zlib wrapper, no raw fallback), br and zstd. Trim names and match case-insensitively. Reject identity, compress, empty names and encoding chains.
- Two required arguments, no levels/dictionaries/options. Fixed defaults: gzip/deflate 6, br quality 5, zstd 3.
- Accept binary Lua strings or Bytes; return an independent memory-backed Bytes snapshot; never edit the input or submit a Body/header mutation.
- Compress empty input to a valid stream. Reject empty compressed input. Valid compressed empty streams return an empty Bytes.
- Reject malformed/truncated streams and trailing garbage without partial returns. Decode all concatenated gzip members and zstd frames; br/deflate accept a single stream only.
- No static input length cap; streaming input and output still obey sandbox execution/resource budgets. Output chunks, native chunk metadata and bounded transfer buffers share the memory budget.

## Task 1: Regression tests

**Files:** Create `crates/proxy-crab-mitm/src/lua/compression_tests.rs`; register in `crates/proxy-crab-mitm/src/lua.rs`.

- [x] Add Lua tests beginning with the API contract:

```lua
local input = bytes.view(string.char(0,255)..'abc')
for _, encoding in ipairs({'gzip','deflate','br','zstd'}) do
    local encoded = compression.compress(input, encoding)
    assert(type(encoded) == 'userdata')
    assert(compression.decompress(encoded, encoding):to_string() == input:to_string())
end
```

- [x] Test externally generated streams, all truncated prefixes, checksums where applicable, trailing garbage, concatenated members/frames, binary/empty inputs, strict names/types, read-only module, edited/sliced snapshots, large file inputs and shared output/work budgets.
- [x] Run `cargo test -p proxy-crab-mitm --lib lua::compression_tests`; expect missing compression global before implementation.

## Task 2: Implementation

**Files:** Create `crates/proxy-crab-mitm/src/lua/compression.rs`; modify `crates/proxy-crab-mitm/src/lua.rs` and `crates/proxy-crab-mitm/src/lua/bytes.rs`.

- [x] Add a chunk constructor to Bytes using its existing `pieces`/`Backing::String` machinery; no payload copy or file source.
- [x] Implement the read-only module, strict encoding parser, Bytes-backed incremental reader, memory-budgeted Lua chunk writer and four codec paths. Use `MultiGzDecoder`, buffered `ZlibDecoder` plus remaining-input check, Brotli writer plus explicit close, and multi-frame zstd decoder. Never use whole-input `to_string`.
- [x] Install via `compression::install(&lua)?` in `safe_lua` after Bytes registration.
- [x] Re-run focused tests; expect all passed. Do not commit or stage the user's existing changes.

## Task 3: Documentation and verification

**Files:** Modify `docs/lua-api.md`, `skills/proxycrab/references/lua-api.md`, `skills/proxycrab/SKILL.md`, `skills/proxycrab/evals/evals.json`, `README.md`, `README.en.md`; create `skills/proxycrab/evals/fixtures/test-compression.lua`.

- [x] Document the exact API, format semantics, independent binary results, errors, memory/work limits and lack of automatic Body/header submission.
- [x] Add a temporary-column fixture using `body:as_bytes('')` before explicit decompression, and execute it in a Rust evaluator regression test.
- [x] Run `cargo test -p proxy-crab-mitm --lib`, `cargo clippy -p proxy-crab-mitm --lib --tests -- -D warnings`, `node --test skills/proxycrab/scripts/*.test.mjs`, JSON parse validation, changed-file Rust formatting checks and `git diff --check`.
- [x] Review the task diff separately from pre-existing staged changes and report actual verification results and any unrelated failures.

## Verification results

- `cargo test -p proxy-crab-mitm`: 264 unit tests and 73 integration tests passed (337 total); includes nine new compression tests.
- `node --test skills/proxycrab/scripts/*.test.mjs`: 45 passed. Eval JSON parses and has 106 unique IDs.
- Changed-file Rust formatting checks and `git diff --check` passed.
- Plain Clippy completed with existing warnings outside the added compression code. Strict `-D warnings` remains blocked by existing type-complexity/argument-count and other unrelated lints; no unrelated fixes or suppressions were made.
- No dependency changes, Body/header behavior changes, staging or commits were made for this task.
