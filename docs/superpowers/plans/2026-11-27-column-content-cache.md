# Column Content Cache Implementation Plan

> **For agentic workers:** Execute inline, task-by-task, with verification after each task.

**Goal:** Decouple the frontend row LRU from column layout, share duplicate column results, immediately reclaim removed column data, and verify the existing Lua random API.

**Architecture:** Keep a Session-local 5000-row LRU whose values contain row metadata and a Map of column-content keys to value/error records. Deduplicate request columns, fetch missing cells by matching missing-column sets, and merge by a captured request key/version snapshot rather than current layout positions. Preserve full-row generation checks for Session/redaction invalidation and use per-column versions for script invalidation and removal/readdition. Backend DTOs and endpoints remain unchanged.

**Tech Stack:** Vue 3, TypeScript, Vitest, Rust/mlua Lua 5.4, Playwright.

**Verification:** 285 frontend tests, 25 Lua sandbox tests (including the seeded random Skill fixture), and 28 Skill script tests passed. Production build, i18n validation, evaluation JSON validation, matching random-API documentation sections, Rust formatting and whitespace checks passed. Isolated Chromium tests verified duplicate value/error sharing, zero log rereads on mouse reorder/independent resize, targeted missing-column reads, immediate last-reference reclamation, script-specific invalidation, in-flight key/version safety and readonly owner/local-width behavior. The prior reorder regression suite also passed, including both horizontal edges, menus, cancellation, persistence and unmount cleanup. No backend endpoint or DTO changes were needed.

---

## Task 1: Regression tests and cache identity

**Files:** `src/stores/logs.test.mts`, `src/utils/column-key.ts`.

- [x] Add failing tests for request deduplication, layout-only changes, missing-column hydration, immediate reclamation, empty/error cells, timestamp coherence and stale request handling.
- [x] Introduce a stable content key shared by the store and Canvas, excluding column width/position/display label.

## Task 2: Store and Canvas migration

**Files:** `src/stores/logs.ts`, `src/components/LogTable.vue`, `src/components/LogTable.test.mts`.

- [x] Replace positional cached cells and the separate indexed error map with keyed value/error records; retain row-level LRU protection and capacity.
- [x] Request unique columns; group incomplete rows by missing keys and omit conditional timestamps when filling missing cells.
- [x] Merge with request snapshots, reject obsolete column/full-cache generations, reclaim removed keys immediately, and discard older row versions. Queue remaining visible missing cells after a row-version change.
- [x] Invalidate only changed script keys, before awaiting view synchronization. Layout-only changes retain cached values and in-flight results.
- [x] Update Canvas reads/watch dependencies to content keys, without constructing projected positional arrays on each draw.
- [x] Run `pnpm test:unit src/stores/logs.test.mts src/components/LogTable.test.mts`.

## Task 3: Lua verification and documentation

**Files:** `crates/proxy-crab-mitm/src/lua.rs`, `docs/lua-api.md`, `docs/runtime-notes.md`, `skills/proxycrab/SKILL.md`, `skills/proxycrab/references/lua-api.md`, `skills/proxycrab/references/http-api.md`, `skills/proxycrab/evals/evals.json`.

- [x] Verify `math.random`/`math.randomseed` in the actual sandbox, including seeded repeatability and range checks, without adding a new random API.
- [x] Document the frontend cache, duplicate-script behavior, immediate removed-column reclamation, conditional-read requirements and script-specific invalidation; preserve distinct direct API inline-column execution.
- [x] Update Skill evaluations and check existing scripts for stale cache claims.
- [x] Run full frontend tests, production build, i18n checks, the Lua random sandbox test, Skill script tests and whitespace checks.
- [x] Verify with an isolated browser mock Backend: reorder/repeat columns issue no log-read requests, new columns fetch only missing keys, removed data is reclaimed, named-script changes preserve unrelated cells, and values/errors remain aligned during drag/save/readonly synchronization.
