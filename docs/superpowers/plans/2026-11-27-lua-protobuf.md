# Minimal Lua Protobuf Implementation Plan

> **For agentic workers:** Execute inline, task-by-task, with verification before completion.

**Release status:** Deferred beyond 1.4 because development is unfinished. The implementation and decoder tests are retained, but the Lua module is not registered and its public/Skill documentation and evaluation fixture are withdrawn for 1.4. The completed tasks below record the original development work.

**Goal:** Add read-only `protobuf.decode/get/as` without a schema or automatic type inference.

**Architecture:** Parse wire fields directly into ordered Lua tables. Reuse immutable bytes snapshots and bounded windows; retain wire-2 payloads as byte views. Explicit conversion initially supports only `uint64`, `string`, `bytes`, and `message`.

**Tech Stack:** Rust, mlua/Lua 5.4, existing bytes views; no new dependencies.

## Scope

- Preserve field order, repeats and raw wire values (64-bit values as decimal strings).
- Parse wire types 0/1/2/3/5; validate matching end-group markers.
- No automatic recursion into wire-2 payloads, packed interpretation, encoding, Body methods, HTTP endpoints or UI changes.
- Enforce 16 MiB input, bounded field count/group nesting and native scan work. Lua allocations and bytes metadata retain the shared sandbox budget.
- Preserve unrelated edits in `docs/runtime-notes.md` and `vite.config.ts`.

## Tasks

### 1. Tests first

**Files:** Create `crates/proxy-crab-mitm/src/lua/protobuf.rs`; modify `crates/proxy-crab-mitm/src/lua.rs` to declare the module.

- [x] Add tests exercising the approved API, including this basic contract:
  ```lua
  local m = protobuf.decode(string.char(8, 150, 1, 18, 5) .. 'hello')
  assert(protobuf.as(protobuf.get(m, 1), 'uint64') == '150')
  assert(protobuf.as(protobuf.get(m, 2), 'string') == 'hello')
  ```
- [x] Test fixed values, repeats, nested bytes, UTF-8, groups, truncation/overflow, invalid arguments, independent snapshots and limits.
- [x] Run `cargo test -p proxy-crab-mitm lua::protobuf --lib`; expect failures because the global is not installed yet.

### 2. Implementation and sandbox integration

**Files:** `crates/proxy-crab-mitm/src/lua/protobuf.rs`, `crates/proxy-crab-mitm/src/lua/bytes.rs`, `crates/proxy-crab-mitm/src/lua.rs`.

- [x] Implement a bounded cursor and direct Lua-table output; reuse bytes subranges without loading whole file-backed payloads.
- [x] Install with `protobuf::install(&lua)?` after bytes/codecs; include `protobuf` in the reusable environment's read-only-module preservation list.
- [x] Test filters, columns, routing, request/response interceptors and redaction, including repeated reusable evaluations.
- [x] Run `cargo test -p proxy-crab-mitm protobuf --lib`; expect all new API/integration tests to pass.

### 3. Documentation and verification

**Files:** `docs/lua-api.md`, `skills/proxycrab/references/lua-api.md`, `skills/proxycrab/SKILL.md`, `skills/proxycrab/evals/evals.json`; create `skills/proxycrab/evals/fixtures/test-protobuf.lua`.

- [x] Document the exact field structure, conversions, nil/error behavior, raw protobuf framing and memory/scan limits.
- [x] Add a custom-column fixture that reads a raw protobuf response and an evaluation expecting explicit nested parsing, precision preservation and no writes.
- [x] Execute the fixture with the real Lua sandbox against known bytes and check its expected scalar output.
- [x] Run formatting checks, `cargo test -p proxy-crab-mitm --lib`, Skill helper tests, eval JSON/file consistency checks and `git diff --check`.
- [x] Review final diff for scope, error paths, resource accounting and unchanged unrelated edits. Do not claim live-app or model-based Skill evals were run unless actually performed.
