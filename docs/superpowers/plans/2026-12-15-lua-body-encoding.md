# Lua Body Encoding Override Plan

**Goal:** Add optional encoding strings to all HTTP Lua Body getters without changing forwarding, headers or persisted bytes.

**Contract:** `as_bytes/as_string/as_json(encoding?)`; nil/omission uses headers, exact empty string bypasses decoding, supported case-insensitive/trimmed gzip/br/deflate/zstd/identity chains decode in reverse order. Unknown names, whitespace-only strings, empty chain items and non-string values raise errors. Preserve each getter's existing content-type, UTF-8, JSON, resource and decompression-failure rules. Applies to original/string/Asset effective HTTP Bodies and read-only/redaction contexts, not Assets or WebSocket getters.

**Approach:** Centralize argument/chain parsing in `lua/body_encoding.rs`. Keep default historical caches intact and process explicit overrides separately so they cannot replace default cache entries. Continue caching interceptor bytes by source and normalized encoding; handle string replacements without stale cache reuse. Preserve redaction fail-closed behavior and bounded original snapshots; override reads must not normalize output headers implicitly.

- [x] Add `lua/body_encoding_tests.rs` and run tests to demonstrate existing getters ignore the requested parameter.
- [x] Implement strict parsing, cache-safe read-only/interceptor/redaction getter wiring, and source handling. Test all supported codecs, encoding chains, invalid input, replacements and snapshot/failure behavior.
- [x] Synchronize both Lua references and Skill evals/fixtures; clarify raw-byte hashing examples and unchanged text constraints.
- [x] Run complete MITM tests, manager redaction/filter regressions, Clippy, formatting and diff/eval checks. Preserve existing staged changes and unrelated UI edits; do not commit or mutate live application state.

## Verification

- Initial public getter tests fail because old getters ignore encoding arguments. Eight final feature tests cover all codecs, chains, malformed/invalid inputs, native argument memory/work budgets, raw hashing fixtures, replacements, cache isolation and fail-closed/frozen HTTP redaction.
- Final `cargo test -p proxy-crab-mitm`: 255 unit + 73 integration tests pass (328 total).
- Manager filter/redaction regressions: all 22 pass. Clippy completes with only existing warnings; no unrelated lint changes were made.
- Both Body encoding reference sections match; all 104 eval IDs are unique and fixture references resolve. Lua fixtures are exercised by Rust tests; agent-level eval prompts are structurally validated, not externally run.
- No commit, header/traffic mutation or unrelated UI edit was made. Encoding argument parsing is charged against existing native memory and shared work budgets.
