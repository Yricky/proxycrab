# Configurable HTTP Detail Tabs Implementation Plan

> **For agentic workers:** Execute this plan task-by-task with review checkpoints. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make ordinary HTTP detail tabs configurable locally, with weighted columns, named-script Monaco views with explicit languages, and multiple table groups per column.

**Architecture:** A frontend-only versioned layout store feeds the existing HTTP detail renderer. A draft-based configuration window saves atomically; named custom columns use existing read-only `getLogViews`, and their script metadata/results refresh through existing backend change notifications. Breakpoint detail retains its default layout and WebSocket detail remains separate. No management routes, Session configuration, inline Lua or cross-client synchronization are added.

**Tech Stack:** Vue 3, TypeScript, Monaco, localStorage, Vitest; existing HTTP/Tauri/share Backend contracts.

---

## Confirmed behavior

- Tabs, columns, groups and group script references can be added, removed and ordered. Tabs and groups have editable names.
- Five builtin column kinds: request metadata (query + headers), request body, response headers, response body, interceptors. Builtins may be mixed and repeated.
- Script column: an existing script name and a configured Monaco language. Valid JSON output is formatted without overriding that language; other output remains text.
- Group column: vertically stacked titled groups, each with a name/value table of existing script results.
- Positive finite weights determine column widths. Dragging an adjacent divider conserves the pair's total weight and leaves other columns unchanged; release saves.
- Configuration opens from the tab bar, uses a draft, saves explicitly and can restore the three default tabs.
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

## Task 2: Configuration window and script rendering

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

## Verification results

- `pnpm test:unit`: 55 files, 422 tests passed.
- `pnpm build`: passed (existing large-chunk warning remains).
- `node --test skills/proxycrab/scripts/*.test.mjs`: 44 tests passed; the new evaluation scenario is added but not agent-benchmarked.
- `git diff --check`: passed. Existing staged changes were preserved; new work remains unstaged.
- Headless Chromium, isolated mock Backend: layout editing, explicit XML language, two table groups, adjacent-weight conservation, no reads while resizing, and reload persistence passed, with no page errors. Screenshots are `/tmp/proxycrab-detail-config.png` and `/tmp/proxycrab-detail-view.png`. The temporary frontend fixture was removed. No live ProxyCrab service or desktop WebView was modified/tested.
- Self-review added regression coverage for unsaved reload/discard and retaining the selected tab after saving. No independent review tool was available.
