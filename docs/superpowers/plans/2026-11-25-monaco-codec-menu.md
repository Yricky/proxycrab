# Monaco Codec Menu and Tool Windows Implementation Plan

> **For agentic workers:** Execute the confirmed requirements in this session, task by task.

**Goal:** Add the Monaco 编解码 submenu, open independent prefilled Base64 windows, support binary decoding with HexViewer, and allow all debugging tools to open multiple windows.

**Architecture:** Register the submenu once in the lazy Monaco bootstrap, using public global editor actions and a small isolated adapter for Monaco's internal menu registry. Keep selection collection with the menu, byte encoding/automatic decoding in `src/utils/base64.ts`, and per-window display state in `Base64Window.vue`. Use incrementing tool window IDs like request replay.

**Tech Stack:** Vue 3, TypeScript, Monaco 0.57, existing HexViewer, Vitest, Playwright.

### Task 1: Base64 bytes and window state

- [x] Add `src/utils/base64.ts` and unit coverage for UTF-8, Standard/URL-safe, whitespace, omitted padding, malformed input and binary round trips.
- [x] Update `src/windows/Base64Window.vue` to accept `{ text, action }` prefill; encode immediately or decode once automatically. Preserve source input and previous output on errors. Show non-UTF-8 bytes with the existing HexViewer and its selection/copy menu. Clear-binary returns to an empty text field while retaining encoded input; clear-all empties everything. Encoding binary uses original bytes and the selected mode.

### Task 2: Independent tool windows

- [x] Update `src/windows/launcher.ts` so Base64, JWT, QR code and text diff use fresh IDs on every open. Pass Base64 prefill as props. Retain sizes/titles and replay capability checks.
- [x] Extend `src/windows/launcher.test.mts` to verify independent tool state/IDs and prefill.

### Task 3: Monaco submenu

- [x] Add `src/monaco-codec-menu.ts` and register it from `src/monaco.ts`. Add 编解码 → 编码base64 / 尝试base64解码 using native nested menus, with disabled items when selection is empty. Collect nonempty selections in document order joined by newline, without changing source text. Register global actions for normal and diff editors; dynamically load the launcher on invocation.
- [x] Add English translations for menu labels and the clear-binary pill.

### Task 4: Documentation and verification

- [x] Document user-visible tool behavior in `docs/runtime-notes.md`. Check `skills/proxycrab/` for affected contracts; no management API, Session, Lua script or interceptor behavior is changed.
- [x] Run targeted Vitest checks and `pnpm build`; run the unit suite for regression coverage.
- [x] Use Playwright to verify real native submenu rendering/disabled state, readonly and diff actions, ordered multiselection, text/binary/error transitions, byte re-encoding, and independent tool windows.
- [x] Review the diff, preserve the existing unrelated change in `src/components/FilterBar.vue`, and record verification results here.

### Task 5: Header value codec menu

- [x] Add submenu support to the shared application ContextMenu while preserving existing leaf menus and styling. Submenus open on hover or click and stay within the viewport.
- [x] Add the same codec actions to selected request/response header values in `LogDetailWindow.vue`, capturing only ranges within the clicked value before opening the menu.
- [x] Verify both header sides, empty/unrelated selection, partial selection, binary decoding, independent windows, submenu placement and existing flat menu behavior in the browser. Run unit tests, type checking and production build; update runtime documentation.

### Verification results for Task 5

- `pnpm build`: type checking and production build passed; the existing large-chunk warning remains.
- Full Vitest suite: 42 files, 248 tests passed.
- Headless Chromium with real detail, context-menu and Base64 components: request/response text encoding and decoding, partial selection, binary Standard/URL-safe decoding, empty/unrelated/cross-cell selection disablement, original value preservation, menu hover/click, leftward placement near viewport edges, existing leaf/disabled/divider/danger behavior, Escape and outside dismissal passed. Screenshot: `/tmp/proxycrab-header-codec-menu.png`.
- Re-ran the Task 1–4 browser checks after changing the shared menu; Monaco actions, binary HexViewer copy menus and independent tool state passed.
- No management API, Session, Lua script or interceptor contracts changed; Skill references/evals do not need changes.

### Verification results for Tasks 1–4

- Targeted Vitest: 31 tests passed, including codec inputs/bytes, fresh window IDs, prefill and translation coverage. The new tests failed against the original implementation before changes.
- Full Vitest suite: 42 files, 248 tests passed.
- `pnpm build`: Vue/TypeScript checks and production build passed; the existing large-chunk warning remains.
- Headless Chromium with the real Vue components and Monaco: passed text prefill, one-layer automatic decoding, binary HexViewer display, original-byte re-encoding, clear/error transitions, empty-selection disabled state, ordered multiselection, readonly/diff menus, unchanged source content, shared HexViewer copy menu and independent input state in all four updated tools. The harness used an isolated Vite server and an empty mock backend; no live workspace API writes occurred.
- Browser screenshots: `/tmp/proxycrab-base64-binary.png` and `/tmp/proxycrab-monaco-codec-menu.png`.
- Reviewed `skills/proxycrab/` references and evals: no management API or Agent workflow contract changes require updates.
