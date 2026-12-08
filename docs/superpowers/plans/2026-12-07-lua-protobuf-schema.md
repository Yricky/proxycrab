# Lua Protobuf Schema and Wire Encoding Implementation Plan

> **For agentic workers:** Execute inline, task-by-task, with verification before completion. Do not commit or modify unrelated user changes.

**Goal:** Add memory-only multi-file protobuf schema compilation and typed Lua encoding/decoding, and preserve the wire API with a new encoder.

**Architecture:** Keep the existing wire decoder/get/as API. Add focused `lua/protobuf/wire.rs` and `lua/protobuf/schema.rs` modules. Use protox's custom in-memory resolver and re-exported prost reflection types, never filesystem/network resolvers. Schema outputs are immutable snapshots. Convert directly between reflection values and Lua tables, not JSON. Bound native allocations/work and reuse compilation within a Lua VM.

**Tech Stack:** Rust, mlua Lua 5.4, protox 0.10, existing bytes views and sandbox budgets.

## Confirmed contract

```lua
local inst = protobuf.instance()
inst:install("common.proto", common_source)
inst:install("request.proto", request_source)
local schema = inst:compile({add_default = false, enum_type = "name"})
local value = schema:decode("example.Request", data)
local encoded = schema:encode("example.Request", value)
local fields = protobuf.decode(data)
local raw_encoded = protobuf.encode(fields)
```

- Same-name installs replace source; installation order does not matter; compile all installed files.
- Read each file's syntax; absent syntax means proto3. Only proto2/proto3; no implicit well-known imports.
- Defaults: no added defaults, enum names. Unknown enum numbers remain numeric. Encoding accepts names/numbers regardless of output option.
- Added defaults include scalars and empty repeated/maps, not absent messages or unselected oneofs.
- Use proto field names, Lua integers for 32-bit values, decimal strings for 64-bit values, bytes views for bytes, tables for messages/lists/maps.
- Unknown wire fields are dropped at every schema level. Unknown Lua field names and multiple oneof members are errors.
- Proto2 required fields: enforce for encoding; allow incomplete decoding, governed by add_default.
- Both encoders return bytes views. Wire encoding preserves field order/repeats, not noncanonical varint representations.

## Tasks

### 1. Wire encoder

**Files:** `crates/proxy-crab-mitm/src/lua/protobuf.rs`, new `crates/proxy-crab-mitm/src/lua/protobuf/wire.rs`; minimally expose native allocation charging in `lua/bytes.rs`.

- [x] Add regression tests for `protobuf.encode(protobuf.decode(raw)):to_string()`, all wire types, repeated/group fields, invalid/sparse/cyclic input and output/work budgets.
- [x] Run `cargo test -p proxy-crab-mitm lua::protobuf --lib`; verify new encoder tests fail before implementation.
- [x] Implement full validation before materialization, canonical varints and bounded output. Keep existing decoder/get/as behavior.
- [x] Re-run focused tests; require zero failures.

### 2. Schema compilation and conversion

**Files:** `Cargo.toml`, `crates/proxy-crab-mitm/Cargo.toml`, `Cargo.lock`, `lua/protobuf.rs`, new `lua/protobuf/schema.rs`, `lua/protobuf/schema/scan.rs` and `lua/protobuf/schema/value.rs`.

- [x] Add tests for the confirmed Lua API: multi-file imports, overwritten installs, snapshots, defaults, enums, required fields, unknown fields and typed round trips.
- [x] Run focused tests to establish failures for missing instance/schema methods.
- [x] Add protox and implement memory-only resolution, default syntax, error locations, bounded source/definition depth and VM-local compile reuse.
- [x] Implement reflection/Lua conversion for scalars, nested messages, packed/repeated/maps/oneof, strict ranges, enum names/numbers and bytes; reject invalid/cyclic inputs and unknown keys.
- [x] Add malformed input, allocation/work/depth limits and read-only module/schema regression tests; run focused tests.

### 3. Integration and Skill

**Files:** `lua.rs`, `docs/lua-api.md`, `skills/proxycrab/references/lua-api.md`, `skills/proxycrab/SKILL.md`, `skills/proxycrab/evals/evals.json`, new `skills/proxycrab/evals/fixtures/test-protobuf-schema.lua`.

- [x] Execute the schema fixture through reusable filter/column evaluators and interceptor/redaction environments, verifying repeated row isolation and actual encoded Body bytes.
- [x] Document both APIs, default/presence semantics, imports, type mappings, unknown/required fields and native resource limits. Update the existing no-encoder evaluation statement.
- [x] Run `cargo test -p proxy-crab-mitm --lib`, `cargo test --workspace --offline`, `node --test skills/proxycrab/scripts/*.test.mjs skills/proxycrab/scripts/lib/*.test.mjs`, eval JSON/path checks, Rust formatting and `git diff --check`.
- [x] Review scope and report only verified outcomes; no claims of live traffic or model-based Skill evals.

## Verification

- `cargo test --workspace --offline`: 583 passed, 0 failed, 1 existing >1 GiB download test ignored.
- Focused protobuf suite: 24 passed, including import/snapshot/default/type mapping tests, generated Asset bytes, cache reuse, packed extension preflight and native-memory failure recovery.
- Skill helper/reference tests: 51 passed. Validated 95 evaluation IDs/fixture paths and identical protobuf API sections in both references; model-based evals were not run.
- `cargo fmt -p proxy-crab-mitm --check` and `git diff --check` passed.
- Normal Clippy completed with existing warnings only; strict `-D warnings` is blocked by pre-existing unrelated warnings. No new protobuf warnings remain.
- No live application traffic test, UI changes, HTTP endpoints, version changes, commits or changes to the user's staged files.
