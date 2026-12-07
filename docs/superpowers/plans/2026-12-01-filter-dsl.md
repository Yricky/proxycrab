# Filter DSL Implementation Plan

> **For agentic workers:** Execute this plan task-by-task, checking test results at each boundary.

**Goal:** Add compatible `option: {kind: "dsl"}` queries and a highlighted professional filter mode.

**Architecture:** Share one Rust parser between Session validation and management queries. Evaluate column predicates against existing column values with per-record caching and the caller's redaction policy. Keep existing column/named-Lua filters and their drafts; the UI serializes simple columns only when entering professional mode.

**Tech Stack:** Rust, fancy-regex, Vue, Monaco, Vitest, Node test runner.

## Confirmed contract

- DSL source is `SessionFilter.input` / `LogFilter.input`; existing options remain supported.
- Top-level atoms are column calls; inner atoms are contains, `ext`, `reg`, and unquoted `error`.
- Both layers support parentheses, `!`, `&`/`&&`, `|`/`||`, with NOT > AND > OR.
- Builtins: `@method`, `@uri`, `@code`, `@source`, `@stage`. Custom IDs are existing script paths.
- All string matches are case sensitive; preserve regex backslashes except escaped delimiters and `\\`.
- Missing response Code stays `...`. Failed column computations have `error=true` and ordinary atoms=false; NOT is ordinary Boolean negation.
- Compile every regex before querying. Runtime regex errors are false for that atom, not column errors.
- Empty DSL matches all. Lua remains independent. No time/numeric operators.
- Professional-mode switching only changes drafts. Keep separate simple/DSL drafts; opening saved DSL enters professional mode. Lua-input drafts behave just like column-input drafts.
- Default one-line viewport, memory-only preference; source always retains newlines. Enter applies in single-line view, Ctrl/Cmd+Enter applies in multiline view.

## Accepted extension: named Lua conditions

Top-level `#filter-script('argument')` calls now combine with column predicates; `#filter()` passes
empty input. Arguments use DSL string escaping, not column conditions. Lua compilation/runtime
errors and non-Boolean results are false; missing references fail validation. Simple Lua drafts
now migrate into a `#` call rather than empty DSL. Keep references, validation, deletion and bundle
renames scoped to the column/filter library; filter-script edits refresh live results.

## Accepted extension: structured editor feedback

Debounce DSL validation by 500 ms. Return diagnostics and partial script references using
zero-based, end-exclusive UTF-16 offsets. Check script existence without executing Lua; map
errors to local Monaco markers. Reuse script-list metadata for model-scoped name completion and
provide ext/reg/error completion in the frontend, never inside string/parameter contents.

## Accepted extension: builtin numeric comparisons

Only @id/@created_at/@updated_at support > >= < <= == !=, with non-negative u64 integers.
Time values are Unix milliseconds or explicit-GMT timestamp literals, parsed once into UTC
millisecond instants; second-resolution timestamps mean .000. ID does not accept timestamps.
Keep legacy column options/API shapes unchanged and provide local timestamp RHS completion.

## Accepted frontend extension: cell filter submenu

Replace the cell filter action with six exact match/exclusion and AND/OR variants. Numeric
ID/created_at/updated_at use >= and <=, with raw millisecond metadata for times. Combine against
the applied filter after converting old column/Lua options, preserving grouping. Add parentheses
only when appending AND to an existing top-level OR; skip quoted strings and nested conditions.
Empty current filters collapse to the new predicate. Share filtering stays local and entries require DSL support.

## Accepted extension: apply and dryrun

Delete standalone DSL/regex validation transports. The application endpoint takes
`{filter,dryrun}` and always returns `{diagnostics,references,view}`. Both modes share syntax,
regex and script-identity checks without Lua execution or log scanning. Only successful non-dryrun
requests on management/desktop entry points persist and notify. Shares never persist and use token
Session scope. Persistence is server-owned; there is no local field in the request. Editors
send dryrun after 500ms idle and submit non-dryrun immediately on Enter, cancelling the timer and
rejecting stale replies. Validation/query failures retain previous results and effective filters.

## Tasks

- [x] Add `crates/proxy-crab-mitm/src/dsl.rs`: bounded recursive-descent parser, compiled conditions, cached evaluation, source-span script references. Cover precedence, quoting, paths, errors, invalid inputs, regex flags/lookaround, multiline and empty input with unit tests. Run `cargo test -p proxy-crab-mitm dsl`.
- [x] Add both DSL DTO variants, runtime validation/deletion cleanup, management execution/redaction, configuration-bundle dependency extraction and reference renaming. Cover query immutability, persistence, failed columns, redaction and bundle references. Run `cargo test -p proxy-crab-mitm -p proxy-crab-mgr`.
- [x] Add DSL validation transports alongside existing regex validation for desktop, browser and shares. Regenerate TypeScript bindings with Rust tests; update the Session-page declaration.
- [x] Add professional mode to `src/components/FilterBar.vue`, a small highlighted input using existing Monaco, and simple-column-to-DSL encoding. Add Vitest coverage for draft switching, Lua parity, validation, failure rollback, capability gating and source preservation. Run `pnpm test:unit` and `pnpm build`.
- [x] Add `--dsl` to the Skill query helper, tests and evaluation prompts. Update `skills/proxycrab/`, `docs/backend-api.md` and a concise DSL reference. Run `node --test skills/proxycrab/scripts/*.test.mjs`.
- [x] Review the diff against the confirmed contract. Run `cargo fmt --all --check`, workspace tests, frontend tests/build and script tests. Report exact results and any environment limitations; do not commit automatically.

## Verification

- `cargo test --workspace`: passed; one pre-existing ignored test.
- `pnpm test:unit`: 340 passed across 48 files.
- `pnpm build`: passed (existing Monaco chunk-size warning).
- Skill Node tests: 30 passed; Session-page declaration check passed.
- `cargo fmt --all --check` and `git diff --check`: passed.
- Playwright with an isolated mock Backend: syntax colors, one/multiline viewport, unchanged multiline source, Enter application, simple/Lua draft restoration, and no page errors verified. Screenshots: `/tmp/proxycrab-dsl-single.png`, `/tmp/proxycrab-dsl-multi.png`.
- Reviewed parser, query redaction, persistence, dependency renames and mode lifecycle; no external reviewer tool was available.
