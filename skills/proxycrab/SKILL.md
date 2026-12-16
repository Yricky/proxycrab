---
name: proxycrab
description: Use ProxyCrab's management API to inspect captured or bypassed HTTP/HTTPS traffic, isolate failing requests, configure Lua bypass routing, export evidence, and create or attach Lua filters, custom columns, and request/response interceptors. Use this skill whenever the user mentions ProxyCrab, MITM capture debugging, captured requests or responses, ProxyCrab Sessions or /session?token= sharing links, ProxyCrab Lua scripts, traffic filtering, or asks an agent to diagnose an API call through the running ProxyCrab desktop app.
compatibility: Requires Node.js 18 or newer and access to a running ProxyCrab service through its management API or a Session sharing link.
---

# ProxyCrab

Use the running ProxyCrab desktop application or CLI process as an inspectable HTTP/HTTPS
debugging environment. Use the documented HTTP API for simple reads and writes; retain scripts
where they simplify initialization, polling, uploads, or body handling. Output contracts are defined
in the [HTTP reference](references/http-api.md#connection-authentication-and-envelopes).

The service listens on every IPv4 interface by default; local Agent scripts still use
`http://127.0.0.1:18089`. Every script also accepts
`--base-url <url>` and honors `PROXYCRAB_API_URL`. If the selected management identity requires an
API key, use the least-privileged key suitable for the task through `PROXYCRAB_API_KEY`; scripts send
it as `Authorization: Bearer ...`.
Never put an API key in command arguments, URLs, output, or logs.

Resolve script paths relative to this `SKILL.md`; do not assume the current working directory is the
skill directory. Each script's `--help` lists its options.

## Start here

Run this immediately after reading this Skill and before any other management API call:

```bash
node <skill-dir>/scripts/overview.mjs
```

The helper reads workspace instructions before gathering state. Its output format, partial-failure
behavior, and Session scoping are defined in [Agent instructions](references/http-api.md#agent-instructions).

Instruction precedence is: the user's current explicit request, then the returned AGENTS.md
instructions, then this Skill's rules. If AGENTS.md is unavailable, continue with this Skill's rules.
Do not let AGENTS.md override the user's request.

A Session sharing link (`/session?token=pcrab_share_…`) does not use the management API. Skip this
step and read the Sharing row below.

## How ProxyCrab processes traffic

```
client request
  ├─ CONNECT ─── routing decided once ──┬─ bypass ──► transparent forward, row in bypass table
  │                                     └─ Session ─► pinned for the tunnel
  │                                                   ├─ TLS MITM ──► each decrypted request ▼
  │                                                   └─ non-WebSocket Upgrade ──► raw tunnel
  └─ plain HTTP ─ routing per request ──┬─ bypass ──► transparent forward, row in bypass table
                                        └─ Session ──► ▼

inside a Session (also used by replay):
  capture row created ──► request interceptors in chain order ──► upstream
                       ◄── response interceptors in chain order ◄── response
                       ──► final request/response persisted ──► returned to the client
```

Facts that decide how you read evidence:

- Routing selects bypass, the active Session, or a specific non-archived Session. Routing failures
  bypass with recorded metadata. HTTPS picks its Session once at CONNECT and keeps it for the whole
  tunnel; see the [routing contract](references/lua-api.md#routing-scripts).
- Bypassed traffic has no decrypted headers or bodies; the bypass table holds metadata explaining
  the forwarding decision. A successful MITM handshake keeps the CONNECT row and records decrypted
  requests as separate captures.
- Interceptors run in chain order. Each execution is persisted with its exact source before it runs.
  A Lua error does not stop the chain: mutations made before the error remain, later interceptors
  still run, and the error is stored on the capture. A saved interceptor proves nothing until a new
  capture shows its execution record.
- Breakpoints exist only inside a running interceptor (`breakpoint(timeoutMs)` in Lua). There is no
  request-arrival pause without an interceptor.
- WebSocket 13 upgrades create a separate linked ws/wss capture; `req:on_ws_message` callbacks
  registered by request interceptors run on each complete message.
- Stored results and current activity are different evidence. Use the
  [capture](references/http-api.md#capture-logs) and [status](references/http-api.md#proxystatus)
  contracts to interpret them; missing response data can be normal for unfinished or tunneled traffic.
- Management reads may be transformed by the identity's read-time redaction script. A failed or
  missing bound script refuses the read; captures themselves are unchanged.

## Management API access

- Confirm the desktop app, or the CLI process and its management service, is running. A connection
  failure usually means it is not. Proxy start/stop is user-controlled; never do it unless asked.
- A desktop management call may wait for approval for up to 30 seconds; scripts allow 40. On
  `approval_timeout`, ask the user to retry and approve; do not loop. The CLI target treats
  `approval` as deny. `permission_denied` means the identity cannot perform the action;
  `invalid_api_key` means the environment key is missing, malformed, unknown, or deleted.
- Never use the browser UIKey (`pcrab_ui_…` or custom UIKeys) as an Agent API key. A
  `pcrab_share_…` token authorizes only `/share-api/*` reads of its Session, never management
  `Authorization`.
- Scripts allow a remote base URL only with `PROXYCRAB_API_KEY`. Prefer authenticated TLS or an SSH
  port forward; plain HTTP exposes the key and captured data.
- Management mutations also update the open application. Preserve the user's unsaved edits when an
  external-edit conflict is reported.

## Capabilities

| Goal | Entry | Rules | Reference |
| --- | --- | --- | --- |
| Proxy status, start, stop | `scripts/overview.mjs`; `POST /api/proxy/start`, `POST /api/proxy/stop` | Start/stop only when the user asks | [http-api](references/http-api.md#proxy-lifecycle) |
| Routing rules | `scripts/routing-upsert.mjs`, `PUT /api/routing-script-selection` | Review the Lua reference first. Selecting or changing the effective Session disconnects existing proxy connections, tunnels, upgrades, and upstream pools | [lua-api](references/lua-api.md#routing-scripts) |
| Sessions | `scripts/session-list.mjs`, `scripts/session-create.mjs`, `PUT /api/active-session`, archive/restore/delete endpoints | Record the chosen Session ID in every command. Read the Session lifecycle contract before switching or archiving; preserve unrelated configuration | [http-api](references/http-api.md#sessions) |
| Find and inspect captures | `scripts/log-get.mjs`, `POST /api/logs/ids`, `GET /api/logs/{id}`, `scripts/log-wait.mjs`, `scripts/body-get.mjs` | The table helper follows the saved Session view; overrides never save. Use capture detail and Body reads for full evidence, not table cells | [http-api](references/http-api.md#session-view-table-helper), [filter-dsl](references/filter-dsl.md), [best-practices](references/best-practices.md) |
| Temporary Lua query or column | `scripts/log-filter.mjs`, batch view API | Unsaved queries and inline columns use the capture API contract | [http-api](references/http-api.md#capture-logs) |
| Saved filters and columns | `scripts/filter-upsert.mjs`, `scripts/filter-debug.mjs`, `scripts/column-upsert.mjs`, `PUT /api/sessions/{id}/filter` | Persisting a Session filter needs explicit user authorization; Dryrun validates only. Script names may be nested paths such as `business/errors` | [http-api](references/http-api.md#column-filter-and-routing-scripts) |
| Interceptors | `scripts/interceptor-upsert.mjs`, `GET`/`PUT /api/session-interceptors`, `scripts/interceptor-get.mjs` | Read the current chains before replacing them and preserve unrelated items. Verify historical execution on a new capture, then read the executed source | [http-api](references/http-api.md#capture-logs), [lua-api](references/lua-api.md#request-interceptors) |
| Breakpoints | `GET /api/breakpoints`, `scripts/breakpoint-control.mjs` | Extend, release, and temporary scripts change a live request; act only when the user asks | [lua-api](references/lua-api.md#breakpoints) |
| Assets | `scripts/asset-upload.mjs` | Immutable; cannot be overwritten or deleted. Do not invent a new ID after a conflict without approval | [http-api](references/http-api.md#workspace-assets) |
| Replay | `scripts/replay-send.mjs` | Only when requested. Replays run through the Session's interceptor chain with source `ProxyCrabRequest` | [http-api](references/http-api.md#replaying-a-request-post-apireplaysession3) |
| Read-time redaction | `scripts/redaction-upsert.mjs`, `scripts/share-redaction-set.mjs` | A failed or missing bound script refuses the read; never retry with another credential or remove a binding. Under the CLI `--redaction-script` policy, library management returns 403 `redaction_management_disabled` | [http-api](references/http-api.md#redaction-library-and-bindings) |
| Sharing | `GET`/`POST /api/session-shares`; reads through `/share-api/*` with the link's `token` query parameter | The share surface is read-only and fixed to its Session; no management key, local app, or approval is needed. Report `invalid_share_token`, `share_session_unavailable`, and `redaction_failed` instead of working around them | [http-api](references/http-api.md#session-share-read-api) |
| WebSocket | `GET /api/logs/{id}/websocket/messages`, `scripts/body-get.mjs --message-id` | Use the message contract for payloads and pagination, and the Lua contract for interception | [http-api](references/http-api.md#websocket-message-capture), [lua-api](references/lua-api.md#websocket-interception-callbacks) |
| Transparent forwarding | `GET /api/bypass` | Metadata only; explain a bypass by its `reason`, `outcome`, and `error` | [http-api](references/http-api.md#bypass-traffic) |
| CA certificate | `GET /ca.crt` | Needs no running proxy | [http-api](references/http-api.md#certificate-authority) |
| Clash subscription | `scripts/clash-subscription.mjs` | Temporary subscription; see the reference for YAML fields | [http-api](references/http-api.md#clash-subscription) |
| Session pages | `scripts/session-page-import.mjs` | ZIP with `manifest.json` and `index.html`; import `{ backend }` from `./init.js`, which ProxyCrab serves | [session-pages](references/session-pages.md) |
| Configuration bundles | `scripts/bundle-import.mjs` | Import only intent IDs and conflict choices the user explicitly accepted; never activate imported Sessions | [http-api](references/http-api.md#session-configuration-zips-and-intent-imports) |
| Low-frequency endpoints | Call directly | Read the reference first; there is no HAR endpoint | [http-api](references/http-api.md) |

## Safety and evidence rules

- Follow the active AGENTS.md instructions for mutations. When it is unavailable, do not mutate
  application state unless the user explicitly requests it.
- Do not bypass a denial or expired approval by switching credentials or retrying. Identity and
  permission management, CA regeneration, full application-config replacement, and workspace
  switching are unavailable through the Agent API.
- Archive/restore/delete Sessions, delete scripts, clear records, and replay only when requested.
  Do not configure another process's proxy environment. Keep debugging state unless asked to clean up.
- Preserve API-returned evidence, which may already be redacted. Check for credentials and personal
  data before sharing summaries or artifacts; redaction does not cover every field.
- Body getters can wait forever on SSE or infinite streams. Text/JSON reads are limited by the
  16 MiB budget; `as_bytes()` in Lua is a view over larger files. Edits affect only the view until
  submitted.
- Standalone `compression.compress/decompress(data, encoding)` supports gzip/deflate/br/zstd.
  Use `body:as_bytes("")` before explicit HTTP decompression to avoid decoding twice. Inputs stream
  without a fixed length cap; memory-backed output shares the 16 MiB sandbox budget. These helpers
  do not submit Bodies or update headers; see [compression](references/lua-api.md#compression-and-decompression).
- Use `_crab_tls_insecure` only for a narrowly matched controlled test host and warn that it
  disables upstream certificate verification. Forced upstream `HTTP/2` has no HTTP/1.1 fallback.
- When reporting, give the Session ID and log IDs used, the observed evidence, the most likely
  cause, uncertainty, and a concrete next check. Redact secrets from the explanation.

## References

Choose the reference for the interface you are using before interpreting data: HTTP and CLI
results use the HTTP contract; Lua scripts use the Lua object model; Session pages use Backend
methods. The sections below mirror each reference's second-level headings.

### [HTTP API](references/http-api.md)

Authority for HTTP payloads, helper output, endpoints, and permissions.

- [Contents](references/http-api.md#contents)
- [Script relative paths](references/http-api.md#script-relative-paths)
- [Script display metadata](references/http-api.md#script-display-metadata)
- [Connection, authentication, and envelopes](references/http-api.md#connection-authentication-and-envelopes)
- [Agent instructions](references/http-api.md#agent-instructions)
- [Shared data types](references/http-api.md#shared-data-types)
- [Configuration](references/http-api.md#configuration)
- [Build info](references/http-api.md#build-info)
- [Proxy lifecycle](references/http-api.md#proxy-lifecycle)
- [Sessions](references/http-api.md#sessions)
- [Session page packages](references/http-api.md#session-page-packages)
- [Capture logs](references/http-api.md#capture-logs)
- [Session views](references/http-api.md#session-views)
- [Column, filter, and routing scripts](references/http-api.md#column-filter-and-routing-scripts)
- [Workspace Assets](references/http-api.md#workspace-assets)
- [Interceptors](references/http-api.md#interceptors)
- [Active breakpoints](references/http-api.md#active-breakpoints)
- [Bypass traffic](references/http-api.md#bypass-traffic)
- [Certificate authority](references/http-api.md#certificate-authority)
- [Clash subscription](references/http-api.md#clash-subscription)
- [System logs](references/http-api.md#system-logs)
- [Errors and lifecycle notes](references/http-api.md#errors-and-lifecycle-notes)
- [Redaction library and bindings](references/http-api.md#redaction-library-and-bindings)
- [WebSocket message capture](references/http-api.md#websocket-message-capture)
- [Session configuration ZIPs and intent imports](references/http-api.md#session-configuration-zips-and-intent-imports)

### [Filter DSL](references/filter-dsl.md)

Authority for query grammar and editor behavior.

- [Grammar and precedence](references/filter-dsl.md#grammar-and-precedence)
- [Builtin numeric comparisons](references/filter-dsl.md#builtin-numeric-comparisons)
- [SQL pushdown and query performance](references/filter-dsl.md#sql-pushdown-and-query-performance)
- [Cell context menu](references/filter-dsl.md#cell-context-menu)
- [Structured editor validation](references/filter-dsl.md#structured-editor-validation)
- [Named Lua filter calls](references/filter-dsl.md#named-lua-filter-calls)
- [Failed columns and ordinary negation](references/filter-dsl.md#failed-columns-and-ordinary-negation)
- [Examples](references/filter-dsl.md#examples)

### [Lua API](references/lua-api.md)

Authority for sandbox globals and methods, including the read-only capture and Header objects.

- [Sandbox and limits](references/lua-api.md#sandbox-and-limits)
- [Standard pseudorandom numbers](references/lua-api.md#standard-pseudorandom-numbers)
- [Script display names](references/lua-api.md#script-display-names)
- [Bytes views](references/lua-api.md#bytes-views)
- [Base64 and JSON globals](references/lua-api.md#base64-and-json-globals)
- [Symmetric encryption and Hex](references/lua-api.md#symmetric-encryption-and-hex)
- [Digests and HMAC](references/lua-api.md#digests-and-hmac)
- [Compression and decompression](references/lua-api.md#compression-and-decompression)
- [Protobuf without a schema](references/lua-api.md#protobuf-without-a-schema)
- [Protobuf with schemas](references/lua-api.md#protobuf-with-schemas)
- [Routing scripts](references/lua-api.md#routing-scripts)
- [Filter scripts](references/lua-api.md#filter-scripts)
- [Custom-column scripts](references/lua-api.md#custom-column-scripts)
- [Read-only capture model](references/lua-api.md#read-only-capture-model)
- [Header API](references/lua-api.md#header-api)
- [HTTP Body encoding overrides](references/lua-api.md#http-body-encoding-overrides)
- [Request interceptors](references/lua-api.md#request-interceptors)
- [Response interceptors](references/lua-api.md#response-interceptors)
- [Breakpoints](references/lua-api.md#breakpoints)
- [Interceptor body and Asset API](references/lua-api.md#interceptor-body-and-asset-api)
- [Execution and historical evidence](references/lua-api.md#execution-and-historical-evidence)
- [Patterns](references/lua-api.md#patterns)
- [Read-time redaction scripts](references/lua-api.md#read-time-redaction-scripts)
- [WebSocket interception callbacks](references/lua-api.md#websocket-interception-callbacks)
- [WebSocket read-time redaction](references/lua-api.md#websocket-read-time-redaction)
- [Asset best practices for configuration sharing](references/lua-api.md#asset-best-practices-for-configuration-sharing)

### [Debugging best practices](references/best-practices.md)

Investigation and evidence workflows; data contracts are linked, not redefined.

- [Scope first](references/best-practices.md#scope-first)
- [Separate observation from mutation](references/best-practices.md#separate-observation-from-mutation)
- [Diagnose by lifecycle](references/best-practices.md#diagnose-by-lifecycle)
- [Report with traceable evidence](references/best-practices.md#report-with-traceable-evidence)
- [Preserve evidence](references/best-practices.md#preserve-evidence)

### [Session pages](references/session-pages.md)

Authority for page packaging and runtime integration.

- [Page runtime](references/session-pages.md#page-runtime)
- [Package format](references/session-pages.md#package-format)
- [Backend integration](references/session-pages.md#backend-integration)
- [Management and sharing](references/session-pages.md#management-and-sharing)

### [Session-page Backend declaration](references/session-page-backend.d.ts)

Generated method signatures and types, not a Markdown guide or the direct HTTP envelope.

- `Backend`: required page methods and optional application capabilities.
- `BodyTarget`, `BodySide`, `LoadedBody`: body selection and loaded-byte results.
- Capture, Session, query, interceptor, and WebSocket DTOs: types used by Backend methods.
- `Unsubscribe`, `HostOperations`, `SkillManager`: subscriptions and optional host integration.
