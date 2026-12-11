# Configurable HTTP Detail Tabs Implementation Plan

> **For agentic workers:** Execute this plan task-by-task with review checkpoints. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make ordinary HTTP detail tabs configurable locally, with weighted columns, named-script Monaco views with explicit languages, and multiple table groups per column.

**Architecture:** A frontend-only versioned layout store feeds the existing HTTP detail renderer. A draft-based inline editor in the main page detail saves atomically; named custom columns use existing read-only `getLogViews`, and their script metadata/results refresh through existing backend change notifications. Breakpoint detail retains its default layout and WebSocket detail remains separate. No management routes, Session configuration, inline Lua or cross-client synchronization are added.

**Tech Stack:** Vue 3, TypeScript, Monaco, localStorage, Vitest; existing HTTP/Tauri/share Backend contracts.

---

## Confirmed behavior

- Tabs, columns, groups and group script references can be added, removed and ordered. Tabs and groups have editable names.
- Five builtin column kinds: request metadata (query + headers), request body, response headers, response body, interceptors. Builtins may be mixed and repeated.
- Script column: an existing script name and a configured Monaco language. Valid JSON output is formatted without overriding that language; other output remains text.
- Group column: vertically stacked titled groups, each with a name/value table of existing script results.
- Positive finite weights determine column widths. Dragging an adjacent divider conserves the pair's total weight and leaves other columns unchanged; release saves.
- Configuration enters inline editing from the main page detail tab bar, uses a draft and saves explicitly with a checkmark; discard/leave exits without confirmation. No independent editor window or restore-defaults action remains.
- No response/no interceptors/missing or failing scripts are column-local states, not reasons to disable a mixed tab.
- All Sessions share the same local-client layout. Browser origins and the desktop WebView have independent local storage. No share token, body, computed result or script source is persisted in the layout.
- Custom views mount only for the selected tab. Changing width/language/group labels/order must not recalculate unchanged script content; changes to capture timestamps, named scripts and redaction invalidate results. Obsolete in-flight responses cannot replace newer state.

## Task 1: Layout contract and persistence

**Files:** `src/utils/detail-layout.ts`, `src/utils/detail-layout.test.mts`, `src/stores/detail-layout.ts`, `src/stores/detail-layout.test.mts`.

- [x] Add pure layout helpers and tests for defaults, validation, JSON formatting and conserving adjacent weights.
- [x] Use this discriminated union (all column variants also have `id` and `weight`):

```ts
type DetailContent =
  | { kind: BuiltinDetailKind }
  | { kind: "script"; scriptName: string; language: string }
  | { kind: "groups"; groups: { id: string; name: string; scripts: string[] }[] };
```

- [x] Persist `{version: 1, tabs}` under `proxycrab.detailLayout`. Accept only validated data, fall back to fresh defaults for unavailable/corrupt storage, and surface explicit save failures. Do not watch every pointer move for storage writes.
- [x] Verify with `pnpm test:unit src/utils/detail-layout.test.mts src/stores/detail-layout.test.mts` (all pass).

## Task 2: Original configuration window and script rendering (superseded by inline editing)

**Files:** `src/windows/DetailLayoutWindow.vue`, `src/windows/DetailLayoutWindow.test.mts`, `src/components/CustomDetailColumn.vue`, `src/components/CustomDetailColumn.test.mts`, `src/windows/launcher.ts`.

- [x] Implement compact tab sidebar and editable column/group rows using existing controls and up/down ordering buttons. Monaco languages are limited to currently registered plaintext/JSON/Lua/JS/TS/Python/HTML/XML/CSS/YAML/Markdown/shell/JWT/proxycrab-dsl.
- [x] Clone the saved layout for the draft. Require nonempty names/script references/groups and positive finite weights; preserve deleted script references visibly rather than silently replacing/removing them. Guard unsaved window close.
- [x] Resolve script labels from `listColumnScripts`; query unique names with `getLogViews({session_id, logs:[{id}], view:{columns:names.map(script_name => ({kind:"script",script_name,width:100}))}})`.
- [x] Keep values/errors keyed by script name, preserve duplicate display references, format Monaco values and render table groups without injecting HTML. Report request-level and cell-level errors inline.
- [x] Refresh on relevant backend changes/redaction/capture versions and reject old requests with a generation counter. No script source read/write is required.
- [x] Verify targeted window/component tests, including configured language forwarding and lack of script writes.

## Task 3: Detail integration

**Files:** `src/windows/LogDetailWindow.vue`, `src/windows/LogDetailWindow.test.mts`, `src/stores/app.ts`.

- [x] Replace static HTTP tab pages with a keyed column loop, retaining builtin markup/history handlers and existing staged interceptor grouping changes.
- [x] Keep breakpoint tabs/default availability and automatic phase selection intact; use local breakpoint weights without modifying shared layout.
- [x] Make active tab IDs arbitrary strings, fall back when a configured tab is removed, and allow an empty layout to retain its configuration entry.
- [x] Render flex-weighted columns with adjacent pointer dividers, minimum pair width, pointer cancellation/unmount cleanup and release-only persistence. Horizontal overflow handles narrow windows/many columns.
- [x] Verify mixed/repeated builtins, empty states, fallback, selected-only mounting, breakpoint isolation and divider persistence.

## Task 4: Documentation and verification

**Files:** `src/i18n/locales/en-US/windows.ts`, `docs/runtime-notes.md`, `skills/proxycrab/references/http-api.md`, `skills/proxycrab/evals/evals.json`, `skills/proxycrab/scripts/references.test.mjs`.

- [x] Add translation keys and document client-local layout, named-script-only data and API boundaries. Add an evaluation that must not invent a layout API or mutate Session columns.
- [x] Run `pnpm test:unit` (all pass), `pnpm build` (exit 0), and `node --test skills/proxycrab/scripts/references.test.mjs` (all pass).
- [x] Review the diff for scope, stale async writes, unmount cleanup, read-only share behavior and preservation of existing user changes. Browser-test layout editing, persistence, groups, languages and resizing if a usable local browser is available; report any unverified browser behavior explicitly.

No git staging, commit, proxy lifecycle changes or management-state mutation is part of this implementation.

## Inline editing revision

- [x] Limit editing to `src/AppMain.vue` through an explicit `editable` prop in `src/components/LogDetailPanel.vue`; independent detail windows, Session share, breakpoint and WebSocket views do not expose editing.
- [x] Keep the draft/save/discard and Tab hover controls in `src/windows/LogDetailWindow.vue`; retain one Tab, allow duplicate names, recover legacy empty layouts on entering edit mode, and discard on request/Session changes or unmount.
- [x] Replace the original window with `src/components/DetailLayoutEditor.vue`, rendering each column header/configuration in place without bodies/custom values. Add insertion buttons at all boundaries, preserve script/language/groups, and keep resize changes local until save.
- [x] Share scoped pointer sorting/cleanup through `src/utils/detail-drag.ts`; remove the layout launcher and restore-defaults action.
- [x] Verify component, sorting, persistence and backend-isolation tests; browser-test hover/focus, insertion, ordering, scrolling, resizing and save/discard; run build, Skill checks and diff checks.

The inline revision was exercised in headless Chromium against an isolated mock Backend: hover/input retention, column and Tab pointer sorting, all insertion boundaries, draft resizing, script/XML selection, two table groups, narrow-panel scrolling, a long Tab strip, new-Tab autofocus, save/reload, last-Tab protection and discard/switch/close all passed with no page errors. Auto-scroll events are processed before opening a new Tab popover. Temporary frontend fixtures were removed; screenshots are `/tmp/proxycrab-inline-edit.png`, `/tmp/proxycrab-inline-view.png` and `/tmp/proxycrab-inline-groups.png`. No live proxy service or native desktop WebView was exercised. The updated Skill evaluation is documented, not agent-benchmarked.

## Drag feedback and selection revision

- [x] Replace the HTTP detail Tab underline with the existing selected background, retaining accent text in all main/independent/share detail renderers.
- [x] Change `src/utils/detail-drag.ts` to preserve order during movement, render inert floating previews and insertion markers, and commit the insertion slot only on a valid release. Reuse the main list's edge-scroll timing; filter nested scopes and clip to scrollable ancestors.
- [x] Bind source highlights for Tabs, columns, groups and group scripts; cancel on Escape, pointer cancellation, blur, out-of-scope release, Tab/list/source changes and unmount. Keep width resizing live and keep draft save semantics unchanged.
- [x] Verify preview/commit/cancel/auto-scroll/cleanup unit tests, four-scope browser interactions and selected backgrounds; run full unit/build/Skill checks and remove temporary fixtures.

Verification: `pnpm test:unit` passed 440 tests in 56 files; `pnpm build` passed with the existing large-chunk warning; `node --test skills/proxycrab/scripts/*.test.mjs` passed 45 tests. Chromium verified all four sorting scopes with stationary items and source/preview/marker feedback, release-only changes, Escape/outside/Tab-change cancellation, horizontal tab/column and vertical panel auto-scroll, saved group/script order and non-editable detail appearance, with no page errors. Temporary frontend fixtures were removed; screenshots are `/tmp/proxycrab-tab-drag.png`, `/tmp/proxycrab-column-drag.png` and `/tmp/proxycrab-group-drag.png`. Existing staged work was preserved. No live proxy service or native WebView was tested.

## Compact column header revision

- [x] Move column deletion into the title as a separate button, preserving the title drag target without nested buttons. Compact only the content-type row to 32px, remove its internal top corners and retain outer/input corners and script/language control sizing.
- [x] Chromium verified row/control dimensions, flat internal joins, type selection, title dragging and independent deletion with no page errors. The isolated fixture was removed; screenshot: `/tmp/proxycrab-detail-compact.png`.
- [x] Run unit/build/Skill checks and verify the diff without changing existing staged work: 441 unit tests and 45 Skill checks passed; build passed with the existing large-chunk warning; formatting and diff checks passed.

## Original verification results

- `pnpm test:unit`: 55 files, 422 tests passed.
- `pnpm build`: passed (existing large-chunk warning remains).
- `node --test skills/proxycrab/scripts/*.test.mjs`: 44 tests passed; the new evaluation scenario is added but not agent-benchmarked.
- `git diff --check`: passed. Existing staged changes were preserved; new work remains unstaged.
- Headless Chromium, isolated mock Backend: layout editing, explicit XML language, two table groups, adjacent-weight conservation, no reads while resizing, and reload persistence passed, with no page errors. Screenshots are `/tmp/proxycrab-detail-config.png` and `/tmp/proxycrab-detail-view.png`. The temporary frontend fixture was removed. No live ProxyCrab service or desktop WebView was modified/tested.
- Self-review added regression coverage for unsaved reload/discard and retaining the selected tab after saving. No independent review tool was available.
