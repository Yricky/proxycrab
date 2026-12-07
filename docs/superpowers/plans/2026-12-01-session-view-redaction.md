# Session View Redaction Simplification Implementation Plan

> **For agentic workers:** Use executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Read Session configuration independently of redaction scripts while preserving share cache invalidation.

**Architecture:** SessionViewPayload contains only session_id, columns and filter. Readers expose their resolved policy revision as metadata; share bootstrap puts it at the top level and SSE reads it directly rather than fetching Session configuration. Normal authentication, share scope resolution, startup policy precedence and captured-data redaction remain unchanged.

**Tech Stack:** Rust/axum, ts-rs, TypeScript/Vitest, Node.js Skill tooling.

---

### Task 1: Regression coverage

**Files:** `crates/proxy-crab-mgr/src/http.rs`, `crates/proxy-crab-mgr/src/session_share.rs`, `src/api/share-backend.test.mts`, `src/utils/permission-meta.test.mts`.

- [x] Add a management HTTP test with BoundReads (bound to `local-mask`/`token-mask`), no matching script, and a Session: `GET /api/session-view` returns 200, preserves the saved filter/columns and omits `redaction_revision`. Other bound capture reads continue to fail closed.
- [x] Extend the existing share SSE redaction recovery test: bootstrap returns top-level `script_content_hash("return {}")`, its view has no revision, and after deleting the script only the share configuration read succeeds; bootstrap and capture reads fail closed, SSE emits redaction_failed then all on repair.
- [x] Move the frontend fixture's `redaction_revision: "v1"` to bootstrap root; existing invalidation tests must see no event for the initial v1 SSE frame.
- [x] Assert `ACTION_META["GET /api/session-view"].redaction` is undefined while log views remain marked supported.
- [x] Run `cargo test -p proxy-crab-mgr --lib session_view` and `pnpm exec vitest run src/api/share-backend.test.mts src/utils/permission-meta.test.mts`; confirm regressions fail before implementation.

### Task 2: Minimal implementation

**Files:** `crates/proxy-crab-mgr/src/{dto.rs,http.rs,manager.rs,session_share.rs}`, `src/api/{share-backend.ts,generated/SessionViewPayload.ts}`, `src/utils/permission-meta.ts`.

- [x] Remove SessionViewPayload's optional revision field and its three constructors' hash blocks. Change management GET extractor to `State(manager): State<ManagerState>`.
- [x] Add `fn redaction_revision(&self) -> Option<String>` to ProxyCrabManager; MitmManager returns `self.read_policy.as_ref().map(|p| script_content_hash(&p.script.content))`.
- [x] Add `pub redaction_revision: Option<String>` to SessionShareBootstrap and populate it with `manager.redaction_revision()` on the existing resolved reader. SSE calls that getter without session_view; share session-view uses `state.manager.session_view(Some(scope.session_id))` directly.
- [x] Add optional nullable revision to ShareBootstrap and initialize invalidation from `bootstrap.redaction_revision ?? null`. Remove the permission metadata's redaction flag for Session view GET.
- [x] Regenerate Rust DTO exports with cargo tests and run `node scripts/export-session-page-types.mjs`.

### Task 3: Contracts and verification

**Files:** `docs/backend-api.md`, `skills/proxycrab/{SKILL.md,references/http-api.md,references/session-page-backend.d.ts,evals/evals.json}`.

- [x] Document configuration-only Session view reads, top-level bootstrap revision and unchanged fail-closed capture reads. Update the share SSE eval with the same revision boundary. Existing session-list scripts consume columns only; no script changes are required.
- [x] Run `cargo test -p proxy-crab-mgr`, `pnpm exec vitest run src/api/share-backend.test.mts src/stores/share-sync.test.mts src/utils/permission-meta.test.mts`, `pnpm exec vue-tsc --noEmit`, `node --test skills/proxycrab/scripts/session-list.test.mjs`, `node scripts/export-session-page-types.mjs --check`.
- [x] Review `git diff` and `git diff --check` against the pre-existing staged changes; do not stage or commit unrelated work.
