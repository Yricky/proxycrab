# Canvas Column Reorder Implementation Plan

> **For agentic workers:** Execute inline, task-by-task, with verification after each task.

**Goal:** Drag ordinary/script column headers to reorder the current Session's columns, preserving ID/add-column placement, menus, resizing and row sorting.

**Architecture:** Keep columns unchanged during the gesture and draw a source highlight, floating header and insertion marker in the existing Canvas. Resolve insertion boundaries from column midpoints, auto-scroll at horizontal edges, and save once on release through the existing Session view API. Use pointer capture and cancel on Escape, pointer cancellation, lost capture, Session changes or external column changes; share backends without `replaceSessionView` remain non-reorderable.

**Tech Stack:** Vue 3, TypeScript, Canvas 2D, Vitest, Playwright.

**Verification:** 267 frontend tests and 22 top-level Skill script tests passed; production build, i18n validation, Skill evaluation JSON validation and staged/unstaged whitespace checks passed. An isolated Chromium page with a mock Backend verified both reorder directions, left/right edge auto-scroll, preview rendering, preserved widths/row sorting, persisted reload, aligned cells, menus/resizing, readonly width overrides, Escape/Session cancellation and unmount cleanup with no page errors. The delayed release click after Escape was reproduced in a failing regression test, fixed and reverified. Existing unrelated working changes were left intact.

---

## Task 1: Geometry and immutable reorder helpers

**Files:** `src/utils/log-canvas.ts`, `src/utils/log-canvas.test.mts`.

- [x] Test midpoint-based insertion slots, left/right movement, no-op slots, duplicate columns and bounds.
- [x] Implement `columnInsertionIndex(widths, x)`, `moveColumn(columns, from, insertion)` and frame-time-based `columnDragScrollDelta(x, viewportWidth, elapsedMs)`.
- [x] Run `pnpm test:unit src/utils/log-canvas.test.mts`; expect all geometry cases to pass.

## Task 2: Canvas gesture and Session persistence

**Files:** `src/components/LogTable.vue`, `src/components/LogTable.test.mts`, `src/i18n/locales/en-US/components.ts`.

- [x] Add a primary-mouse header gesture, an 8px threshold and pointer capture without replacing click/menu or resize hit testing.
- [x] Draw the source highlight, floating header and theme-accent insertion marker; update the insertion slot after edge auto-scroll on animation frames.
- [x] Save using the captured Session and current server columns, retaining widths and checking that column identities have not changed. Skip no-op writes and stale current-Session synchronization.
- [x] Clear capture, animation frames and gesture state on completion/cancellation/unmount; suppress only the click caused by an actual drag.
- [x] Cover API payload ordering/widths, drag threshold, ID/add columns, readonly capability, cancel/lost capture, stale Session/configuration, and failed writes.
- [x] Run `pnpm test:unit src/components/LogTable.test.mts src/utils/log-canvas.test.mts`.

## Task 3: Documentation and final verification

**Files:** `docs/runtime-notes.md`, `skills/proxycrab/references/http-api.md`, `skills/proxycrab/evals/evals.json`.

- [x] Document saved array order and desktop/management drag behavior; share viewers cannot reorder.
- [x] Check the Skill's existing column/session scripts; no new endpoint or script is necessary. Add an evaluation that preserves column objects while changing array order.
- [x] Run `pnpm test:unit`, `pnpm build`, `node scripts/check-i18n.mjs`, and `git diff --check`.
- [x] Use an isolated Playwright page with a mock Backend (no writes to the running app) to test dragging, persisted reload, menus/resizing, edge scrolling, cancellation and readonly behavior.
- [x] Review the final diff, leaving pre-existing unrelated changes intact. Do not commit unless requested.
