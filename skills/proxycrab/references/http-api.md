# ProxyCrab management HTTP API

This is the authoritative reference for HTTP request/response shapes and bundled helpers' output.
Lua globals and methods are defined separately in [Lua API](lua-api.md); Session-page method
signatures are defined in [Backend](session-page-backend.d.ts).

## Contents

1. [Script relative paths](#script-relative-paths)
2. [Script display metadata](#script-display-metadata)
3. [Connection, authentication, and envelopes](#connection-authentication-and-envelopes)
4. [Agent instructions](#agent-instructions)
5. [Shared data types](#shared-data-types)
6. [Configuration](#configuration)
7. [Build info](#build-info)
8. [Proxy lifecycle](#proxy-lifecycle)
9. [Sessions](#sessions)
10. [Session page packages](#session-page-packages)
11. [Capture logs](#capture-logs)
12. [Session views](#session-views)
13. [Column, filter, and routing scripts](#column-filter-and-routing-scripts)
14. [Workspace Assets](#workspace-assets)
15. [Interceptors](#interceptors)
16. [Active breakpoints](#active-breakpoints)
17. [Bypass traffic](#bypass-traffic)
18. [Certificate authority](#certificate-authority)
19. [Clash subscription](#clash-subscription)
20. [System logs](#system-logs)
21. [Errors and lifecycle notes](#errors-and-lifecycle-notes)
22. [Redaction library and bindings](#redaction-library-and-bindings)
23. [WebSocket message capture](#websocket-message-capture)
24. [Session configuration ZIPs and intent imports](#session-configuration-zips-and-intent-imports)

## Script relative paths

For all six libraries (column, filter, routing, request, response, redaction), `name` is a
relative path without the automatically appended `.lua` extension. For example,
`business/errors` resolves to `scripts/filter/business/errors.lua` in the filter library.
Lists include nested scripts and preserve the full relative path. Creation makes missing
parent directories. Existing root-level names remain valid. Bindings use the full path.

Names are limited to 128 UTF-8 bytes. Each `/`-separated segment may contain letters, numbers,
`.`, `_`, and `-`; empty segments, `.` and `..`, absolute paths and backslashes are rejected.
Script operations do not follow symlinks within the library. Encode the **whole** name as one
URL parameter: `/api/filter-scripts/business%2Ferrors`. To test a filter, send its source as a `script_content` filter to `/api/logs/ids`.
JSON bodies and helper `--name` arguments use the unencoded value `business/errors`.

There are no script rename, move, or empty-directory management endpoints.

## Script display metadata

Script list/detail and interceptor library/Session-chain responses may contain `display_name`.
Use it only as a label; continue addressing scripts by `name` / `script_name`. Set the label by
updating the leading `-- #display_name: ...` comment in `content`. Empty or missing metadata falls
back to the original name. Historical execution labels use their recorded source. Share responses
retain the label but omit script source content. See [Lua metadata rules](lua-api.md#script-display-names).

## Connection, authentication, and envelopes

Default base URL:

```text
http://127.0.0.1:18089
```

The desktop app or CLI binds the management service to every IPv4 interface. Agents running on the
same machine should still use the loopback base URL above. Requests with no `Authorization` use
the independently configurable `本机无 API Key` identity only when the TCP peer, Host, and optional
Origin are all local. API-key requests must send
exactly one `Authorization: Bearer <key>` header; query credentials and `X-API-Key` are unsupported.
Bearer authentication always wins on loopback, and missing peer metadata fails closed.
Bundled scripts read the key from `PROXYCRAB_API_KEY`, never a command argument.

Every method and route template has a permission for each identity. The desktop target supports
`allow`, `approval`, and `deny`; approval holds the original request for up to 30 seconds while the
desktop window asks the user. A decision can apply once or for 5, 30, or 60 minutes to the same
identity and route action. Temporary decisions are in-memory and disappear on restart. The CLI
target supports only `allow` and `deny`, treats a persisted `approval` as deny, and never creates an
approval request. API-key creation, deletion, and permission editing are unavailable through
the Agent HTTP API.

Browser UIKeys use the `pcrab_ui_…` prefix by default; custom values may lack that prefix.
Both forms are browser credentials, are not Agent API keys, and must never be copied into
`PROXYCRAB_API_KEY`. A custom UIKey cannot bypass a startup `--redaction-script` policy.

Session sharing uses separate `pcrab_share_…` tokens and `/share-api/*` routes for browsers and
agents. Those tokens are scoped to one read-only Session. Temporary shares last for the current
process; optional persistent shares restore the same token after restart while sharing remains enabled. Agents may use a supplied link directly with the share read API
below, without a management key. Share tokens are not accepted by `/api/*` and are not
`PROXYCRAB_API_KEY` values or Bearer credentials.

A remote Host or Origin on `/api/*` requires Bearer authorization. Remote CORS preflight is
accepted only when it requests `Authorization`; the subsequent request still passes normal token
authentication and route permissions. Bundled Agent scripts accept a remote `--base-url` or
`PROXYCRAB_API_URL` only when `PROXYCRAB_API_KEY` is set. Prefer authenticated TLS or an SSH local
port forward because plain HTTP exposes the Bearer key and captured data.

Except for endpoints explicitly documented as raw text, bytes, ZIP, or SSE, success responses use:

```json
{
  "ok": true,
  "data": {}
}
```

JSON error responses use:

```json
{
  "ok": false,
  "error": {
    "code": "not_found",
    "message": "session 1 not found"
  }
}
```

JSON helpers and `apiRequest` in `scripts/lib/common.mjs` consume the HTTP envelope and return
task data without that outer wrapper; helpers may aggregate or transform it. A direct HTTP client
receives the envelope shown above. Raw text and byte helpers retain their documented formats;
`overview.mjs` combines instruction text and JSON as described under [Agent instructions](#agent-instructions).

JSON requests and responses use `application/json`. URL path segments and query values must be
percent-encoded normally.

### Mutation side effects

Management mutations also update the open application. Archiving the viewed Session changes its
selection to the first remaining Session. Preserve unsaved work when an external-edit conflict is reported.

## Agent instructions

### `GET /api/agents.md`

Read this endpoint immediately after reading the ProxyCrab Skill and before calling any other
ProxyCrab API. It returns the current workspace's active AGENTS.md preset as an unwrapped UTF-8 body
with `Content-Type: text/plain; charset=utf-8`.

The user's current explicit request takes precedence over the returned document. If the endpoint is
unavailable, use the Skill's conservative built-in behavior. This read is stateless.

`scripts/overview.mjs` completes this read before requesting proxy status and Sessions, then reads
the view with the returned active Session ID. It prints AGENTS.md as plain text, then
`<!-- proxy-crab-overview-json -->`, then JSON `{proxy_status, sessions, session_view}`.
No active Session produces `session_view: null`; a failed Session-list read produces
`{unavailable: "sessions_unavailable"}` without querying a view. Other failed fields retain their
API reason. Failed instructions print `# agents.md unavailable: <reason>` instead of a policy.
The helper prints readable AGENTS.md even when all other reads fail (empty text is also success),
and exits non-zero only when every attempted read fails.

Preset management is unavailable through the Agent HTTP API.

## Shared data types

### AppConfig

```json
{
  "proxy_host": "0.0.0.0",
  "proxy_port": 8089,
  "api_port": 18089,
  "routing_script_name": "route-by-host",
  "active_session_id": 3
}
```

`routing_script_name` and `active_session_id` can be `null`. A non-null active Session ID must
exist. The management API listener is fixed to `0.0.0.0`; only `api_port` is configurable.

### SessionMetadata

```json
{
  "id": 3,
  "name": "checkout-debug",
  "created_at": 1785380000000,
  "description": "Capture checkout failures"
}
```

`description` can be `null`. Timestamps are Unix milliseconds.

### ProxyStatus

Exactly one of:

```json
{ "status": "stopped" }
{ "status": "starting" }
{
  "status": "running",
  "host": "0.0.0.0",
  "port": 8089,
  "started_at": 1785380000000,
  "active_netlog": { "1786333525006": [1, 2, 3, 4, 5] },
  "latest_netlog_id": { "1786333525006": 8 },
  "active_bypass_count": 2
}
{ "status": "stopping" }
{ "status": "failed", "message": "bind failed" }
```

`status` selects the variant; running fields belong directly to the status object, not a nested
`running` object. `started_at` is a Unix-millisecond timestamp and is exposed only while the
listener is running.
`active_netlog` maps Session IDs to exact active capture IDs and is the sole activity source for
netlogs. `active_bypass_count` is the total number of active transparent-forwarding records.
Persisted `outcome` and `stage` continue to represent result and execution phase; they do not imply
current activity.

`latest_netlog_id` maps Session IDs to the greatest successfully registered capture ID observed
by the current application process. IDs reuse the per-Session SQLite AUTOINCREMENT sequence.
The map is updated after insertion and before notification, retained after request completion,
discard, and proxy stop/start, and starts empty on application restart. Missing keys mean no new
capture has been registered for that Session in this process, not that its stored history is
empty. Status reads use memory without querying databases. This is a discovery marker, not an
activity indicator.

The UI queries new IDs when the viewed Session's marker increases, even when `active_netlog` is
empty and the Session is inactive. It polls rows every second only while requests are active or
filter/finalization/discovery retries remain, and stops when idle. Share responses scope both
maps to the authorized Session; SSE proxy invalidations compare scoped status including the latest
ID, retaining short request changes through notification coalescing.

### Script

```json
{
  "name": "server-error",
  "content": "return entry.resp ~= nil and entry.resp.status >= 500"
}
```

Script names map to `.lua` files and must satisfy ProxyCrab's filename validation. Source is
syntax-checked before save.

### SessionFilter

No filter:

```json
{ "option": null, "input": "" }
```

Built-in or custom-column contains filter:

```json
{
  "option": {
    "kind": "column",
    "column": { "kind": "uri" },
    "regex": false
  },
  "input": "example.com"
}
```

`column.kind` is `method`, `uri`, `code`, `source`, `stage`, or `script`. A script column adds
`"script_name": "name"`.

Lua filter:

```json
{
  "option": {
    "kind": "script",
    "script_name": "server-error"
  },
  "input": "example.com"
}
```

### Column

Built-in:

```json
{ "kind": "method", "width": 50.0 }
```

Kinds are `method`, `uri`, `code`, `source`, `stage`, `created_at`, and `updated_at`. The time
columns are table-only and are not valid filter columns. A custom column is:

```json
{ "kind": "script", "width": 120.0, "script_name": "correlation-id" }
```

Widths must be finite and positive.

### BodyPayload

Exactly one of:

```json
{ "type": "empty" }
{ "type": "text", "content": "plain text", "size": 10 }
{ "type": "json", "content": { "key": "value" }, "size": 15 }
{ "type": "binary", "size": 2048 }
{ "type": "large", "size": 73400320 }
```

Text/JSON content is embedded only when its decoded representation is at most 64 KiB. `size`
describes the selected final source: original stored bytes may still be content-encoded, string
replacements expose their replacement content, and Asset replacements are read from the workspace
Asset store. Body detail never exposes a local capture path; retrieve complete body bytes through
the raw endpoints below. An empty original request or response is represented as `empty` without
creating a blob file. An empty string replacement is also `empty` and is stored in capture metadata;
ProxyCrab does not create `.modified` capture blobs. The raw body endpoint still returns a
successful zero-byte stream.

### HTTP headers

Header names are case-insensitive and each name can have multiple values. Their JSON representation
belongs to the endpoint's data type:

| Surface | Representation |
| --- | --- |
| Capture detail: `request.headers`, `response.headers` | Array of `{name: string, value: string}` entries; repeated names are separate values |
| Interceptor entry snapshot: each side's `headers` | Object mapping each name to a string array |
| Replay request: `headers` | Array of `[name, value]` string pairs; repeated names are separate pairs |

These HTTP values are serialized data, not the [Lua Header API](lua-api.md#header-api).

### ApplyFilterResult

Filter validation/application returns:

```json
{"diagnostics":[],"references":[{"kind":"filter","id":"business/check","start":1,"end":15}],"view":null}
```

Diagnostics contain `message`, `start`, `end`; references contain `kind` (`column` or `filter`),
`id`, `start`, `end`. Ranges are zero-based UTF-16 offsets with an exclusive end, not byte offsets;
filter ID ranges exclude `#`. References parsed before a syntax failure are retained.
Valid input has no diagnostics. Invalid input returns diagnostics and `view:null`; valid dryrun
also returns `view:null`, while an authorized management save returns the saved Session view.
The share entry point never persists and returns `view:null`. Operational failures use the error
envelope. See [Session filter application](#put-apisessions3filter) for requests and side effects.

### CaptureError

```json
{
  "stage": "upstream",
  "kind": "connection_refused",
  "message": "connection refused"
}
```

`stage` is `connect`, `tls_handshake`, `request_body`, `interceptor`, `upstream`, or
`response_body`. `kind` is stable enough for programmatic classification; `message` is diagnostic
text.

## Configuration

### `GET /api/config`

Returns `AppConfig`.

## Build info

### `GET /api/info`

Returns `SystemInfo`: `version` (crate version baked in at compile time), `os` and `arch`
(`std::env::consts`), and `family`. No runtime system probing, so the values describe the target
the binary was compiled for.

## Proxy lifecycle

### `GET /api/proxy/status`

Returns `ProxyStatus`.

Share-token responses use the same status contract but retain only their
authorized Session in `active_netlog` and `latest_netlog_id`, and omit `active_bypass_count`;
`/share-api/changes` provides authenticated SSE invalidations when that scoped status changes.

### `POST /api/proxy/start`

Starts the MITM listener and returns `ProxyStatus`.

### `POST /api/proxy/stop`

Stops accepting immediately, waits up to five seconds for active exchanges, and returns
`ProxyStatus`. Starting and stopping do not rewrite persisted outcomes. A connection generation
that must be drained or aborted can still mark only its own unfinished captures with
`proxy_shutdown`.

Agents using this skill should leave lifecycle control to the user unless explicitly asked.

## Sessions

### `GET /api/sessions`

Returns a `SessionsPayload`:

```json
{
  "sessions": [
    { "id": 3, "name": "checkout-debug", "created_at": 1234567890, "description": null }
  ],
  "active_session_id": 3
}
```

`sessions` contains non-archived `SessionMetadata` entries. `active_session_id` is `null` when no
Session is active, including an empty workspace (`{ "sessions": [], "active_session_id": null }`).
`scripts/session-list.mjs` emits the same object with `columns` added to each Session.

### `POST /api/sessions`

```json
{
  "name": "checkout-debug",
  "description": "Capture checkout failures",
  "view": {
    "columns": [{ "kind": "stage", "width": 91.0 }],
    "filter": { "option": null, "input": "example" }
  },
  "interceptors": {
    "request": [{ "name": "rewrite", "enabled": true }],
    "response": []
  }
}
```

All fields are optional or `null`. ProxyCrab generates a name when omitted. Returns the created
`SessionMetadata`. `view` uses the same shape as the Session view (`columns` plus `filter`); when
omitted, the Session uses the default table columns and an empty filter. `interceptors` presets the
Session interceptor chains by name without validating that the referenced interceptors exist; when
omitted, both chains are empty. Creation never changes the active Session, and an inactive Session
captures nothing: call `PUT /api/active-session` afterwards to make the new Session active.

### `GET /api/session-shares`

Returns enabled Session page-share summaries in one read. Its default permission is `allow` and it
uses ordinary management authentication. It returns only currently non-archived Sessions:

```json
{ "ok": true, "data": { "shares": [{ "session_id": 3, "persistent": true }] } }
```

Presence means sharing is enabled; disabled, archived, and deleted Sessions are omitted. No token,
redaction binding, or unrelated state is returned. Restored Sessions reappear if sharing remains
enabled. Ordering is unspecified.
A denied/failed read does not mean all shares are disabled: preserve last known state,
or treat it as unknown if none was loaded.

### `POST /api/session-shares`

Enables sharing or updates an enabled share's config for one non-archived Session. This is an ordinary
permission-controlled Agent action (`approval` on desktop, therefore `deny` on CLI unless changed).
The existing POST handles both creation and configuration; there is no separate persistence route.

```json
{
  "session_id": 3,
  "session_share_config": {
    "redaction_script": "mask",
    "persistent": true
  }
}
```

For a new share created through the local no-API-key identity, omitting
`session_share_config.redaction_script` inherits that identity's current binding.
Explicit `null` selects that same inheritance; `""` explicitly disables share-level redaction; a
nonempty name selects a library script. On updates, an omitted redaction field preserves the current
policy; use explicit null to switch back to local inheritance. A supplied config updates persistence
without rotating the token; an omitted config preserves an existing owner share.

API keys have stricter rules. A Key bound to a nonempty script must omit the share redaction field
and the share follows that Key's binding dynamically, including on updates. An unconfigured Key
(null/missing binding) also cannot supply the field; new shares inherit local. Only a Key whose own
binding is explicitly `""` may supply the field, including null, empty, or a script name. Violations
return HTTP 403 `share_redaction_forbidden` before modifying share state. Local no-API-key
management requests may select policies normally. Ordinary route permission
checks still apply. Existing null Key bindings are not treated as explicit opt-out.

Inherited policies resolve their identity on each share request, so changing local or Key bindings
updates share reads without rotating links. A missing/deleted Key or failed identity lookup fails
closed (`redaction_failed`); it never falls back to original data. Status reports the configured
`redaction_script` and optional `redaction_identity` (a stable Key ID, never an API Key credential).
The startup `--redaction-script` policy still overrides all these settings.

Updates use `POST /api/session-shares` exclusively. The old
`PUT /api/session-shares/{id}/redaction` route is unavailable.

Persistent share files use version 2 and retain policy references. Version 1 files remain readable:
old null share bindings migrate to explicit `""` to preserve their original unredacted behavior;
named script bindings and tokens are preserved. New inherited shares retain null policy references
across restart and resolve the current binding when read.

The response contains `session_id`, `enabled: true`, `persistent`, `redaction_script`, and the
cleartext `pcrab_share_…` token. Only persistent entries are written to
`<workspace>/session-shares.json` (version 2; version 1 migration is described above), including the token and redaction script binding.
They are restored enabled on desktop/CLI startup. Temporary entries stay in memory. Switching to
temporary removes the durable entry while leaving the current link valid until exit. Save errors
are reported without committing the proposed in-memory state; malformed/unsupported files fail
startup instead of silently overwriting credentials. On Unix, new credential files use mode 0600.
Browsers and agents send the token as exactly one `token` query parameter to `/share-api/*`, not as
a Bearer credential. Address or port changes still require updating the URL.

### `GET /api/session-shares/{id}`

Returns the current share state for one non-archived Session. Its default permission
is `allow`. A disabled response contains `session_id`, `enabled: false`, and `persistent: false`; an enabled response also
contains the current share token, usable by browsers and agents through the share read API below.

### `DELETE /api/session-shares/{id}`

Disables sharing idempotently and immediately invalidates the Session's previous browser token. Its
default permission is `approval` on desktop and therefore `deny` on CLI unless changed. The response
contains `session_id`, `enabled: false`, and `persistent: false`. Disabling also removes the durable
entry before returning success, so restart cannot re-enable it. Re-enabling generates a new token.
Process exit invalidates temporary shares; persistent shares resume on restart. Archived Sessions
are unavailable, but restoring them preserves their still-enabled shares. Permanent Session deletion
also removes its share entry.

The share bootstrap and proxy-status route are projected through that token's Session scope, so
other Session activity and the global bypass activity count are never returned. Its
`POST /share-api/logs/ids` route uses the same read-only request and
`matched_ids`/`in_progress_ids` response as the management route, while forcibly scoping the
Session and exposing no filter-persistence route.

### Session share read API

Given `/session?token=…`, preserve the origin and send the decoded token as exactly one URL-encoded
`token` query parameter on each route below. These routes need no management API key or
`Authorization` header (that header is ignored). POST bodies use `Content-Type: application/json`.
The server fixes the Session from the token; omit `session_id` because any supplied value is ignored.
The page URL may also have `id`, which selects a capture, not a Session. Start with bootstrap and
then query IDs and details. A runnable Node.js example follows the table below.

All paths below are relative to the link's origin and require `?token=…` (or `&token=…` when other
query parameters are present). JSON success responses use `{"ok":true,"data":…}`; errors use
`{"ok":false,"error":{"code":"…","message":"…"}}`. Body and interceptor source successes are raw.

| Method and path | Input and result |
| --- | --- |
| `GET /share-api/bootstrap` | Returns `{session, view, proxy_status, api_port, session_config_download, redaction_revision}` for the shared Session. The top-level `redaction_revision` is the resolved script content hash or null when unbound. |
| `GET /share-api/session-view` | Returns configuration only: `{session_id,columns,filter}`, without resolving redaction scripts or returning a revision. |
| `GET /share-api/session-interceptors` | Returns `{session_id,request,response}` for the Token's Session, ignoring a supplied `session_id`. Ordered items contain only `{name,display_name?,enabled,valid}`; no library source. GET only; no write methods. |
| `GET /share-api/proxy/status` | Returns scoped [ProxyStatus](#proxystatus). Other Sessions and global bypass counts are excluded. |
| `GET /share-api/changes` | SSE (`text/event-stream`). JSON data frames contain `{resources,session_id,session_config_download,redaction_revision}`. Each connection and broadcast overflow emits `all`; reconnect and re-read state without a cursor. Proxy changes are scoped to this Session. Named `error` frames carry `{code,message}`; revoked/unavailable shares close the stream. |
| `POST /share-api/logs/ids` | Same body/result as `POST /api/logs/ids` below: optional `filter`, `ids`, exclusive `min_id`/`max_id`, `limit` (default/max 10000). Returns `{matched_ids, in_progress_ids}`. `{}` matches all, without changing the saved filter. |
| `POST /share-api/logs/views` | `{"logs":[{"id":42,"updated_at":123}],"view":{"columns":[{"kind":"method","width":50}]}}`. At most 200 rows; timestamps and `view` are optional. Same table payload and conditional row semantics as `/api/logs/views`. |
| `GET /share-api/logs/{id}` | Same `LogDetail` as `/api/logs/{id}`; ID must belong to the shared Session. |
| `GET /share-api/logs/{id}/body` | Required `side=request|response`; optional positive `max_size` (default 16777216), `execution_id` for an interceptor-entry body. Raw bytes with normal Body encoding negotiation; use `Accept-Encoding: identity` for decoded bytes and save to a file. A missing snapshot never falls back to the final Body. |
| `GET /share-api/logs/{id}/websocket/messages` | Required `side=request|response`; optional `after_id`, `limit` (default 500). Same message metadata/pagination as the management equivalent; continue with `next_after_id`. |
| `GET /share-api/logs/{id}/websocket/messages/{message_id}/body` | Required `side`; optional `max_size` (default 16777216). Raw message bytes; respect hidden/unavailable content errors. Message IDs are per direction. |
| `GET /share-api/logs/{id}/interceptors/{execution_id}/content` | Raw executed Lua source, `text/plain`, with `x-proxycrab-script-sha256` header. |
| `GET /share-api/logs/{id}/interceptors/{execution_id}/snapshot` | Same interceptor-entry snapshot JSON as the management equivalent. Use an execution ID from log detail. |
| `GET /share-api/column-scripts` | Script metadata array `{name, display_name, content:"", revision}`; `revision` is the source SHA-256 and changes on source-only edits. Library source is not exposed. |
| `GET /share-api/filter-scripts` | Filter metadata array `{name, display_name, content:""}`; library source is not exposed. |
| `POST /share-api/apply-filter` | `{filter:{option,input},dryrun}`; dryrun defaults false. Returns `{diagnostics:[{message,start,end}],references:[{kind,id,start,end}],view:null}` for DSL or column regex validation. Ranges are zero-based UTF-16 offsets with exclusive ends; partial references survive syntax errors. No Lua execution or log scanning. The server entry point never persists and always uses the token's Session; neither mode persists. Non-dryrun callers update their local filter/results only on success. |

The SSE stream sends keepalive comments every 15 seconds and revalidates share access on events
and at that interval. Stop reconnecting on `invalid_share_token` or `share_session_unavailable`;
`redaction_failed` invalidates cached content, and the stream can report recovery after policy repair.
Resource events contain invalidations rather than captured records; fetch IDs, rows and details
through the read endpoints. Unsubscribe or abort the connection when the consumer is disposed.

Only the routes above exist on the share surface; there are no Session writes, filter persistence,
replay, export, breakpoint control, or `/agents.md` routes. Share reads honor effective redaction.
`invalid_share_token` (401) means missing, duplicate, invalid, or revoked token;
`share_session_unavailable` means the Session is unavailable (for example archived). Disabling sharing invalidates the token. Process exit invalidates temporary shares; persistent shares
restore the same token on restart. Report these errors rather than falling back to management
credentials; report `redaction_failed` without changing the policy.

Runnable example. `PROXYCRAB_SHARE_URL` holds the supplied link; it finds captures whose URI
contains `/checkout`:

```bash
node --input-type=module <<'JS'
const link = new URL(process.env.PROXYCRAB_SHARE_URL);
const tokens = link.searchParams.getAll("token");
if (tokens.length !== 1 || !tokens[0]) throw new Error("Expected one share token");
async function read(path, body) {
  const url = new URL(path, link.origin);
  url.searchParams.set("token", tokens[0]);
  const response = await fetch(url, {
    ...(body === undefined ? {} : {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    }),
    signal: AbortSignal.timeout(40000),
  });
  const result = await response.json();
  if (!response.ok || !result.ok) throw new Error(result.error?.code ?? `HTTP ${response.status}`);
  return result.data;
}
const bootstrap = await read("/share-api/bootstrap");
const matches = await read("/share-api/logs/ids", {
  filter: { option: { kind: "column", column: { kind: "uri" }, regex: false }, input: "/checkout" },
  limit: 50,
});
console.log(JSON.stringify({ session_id: bootstrap.session.id, ...matches }));
JS
```

For a full ID page, continue with the smallest matched ID as exclusive `max_id` and stop on a short
page; batch table rows through `/share-api/logs/views` with at most 200 `{"id":N}` entries per call.
`view` and `/share-api/session-view` return configuration only; supported capture reads still fail
closed under a failed redaction policy.

### HAR API boundary

No HAR generation, download, or sharing HTTP endpoint exists. Use the documented capture and Body
read endpoints for evidence; their effective redaction policies still apply. Do not invent HAR
routes or use a different credential to bypass a failed read.

### `PUT /api/sessions/{id}`

```json
{
  "name": "new-name",
  "description": null
}
```

All fields are optional. Omitting `description` preserves it; explicit `null` clears it. Returns the
updated `SessionMetadata`.

### `POST /api/sessions/{id}/archive`

Moves an inactive Session and all of its data to `sessions_archived/<id>` and returns its
`SessionMetadata`. The active Session cannot be archived and returns `409 session_in_use`.
In-progress requests no longer reject archive: the backend blocks new target captures, releases
its breakpoints, disconnects its HTTP/CONNECT/HTTPS/Upgrade/WebSocket connections and replay
tasks, and finalizes unfinished records with the existing `proxy_shutdown` behavior before moving
the files. It waits for existing storage readers to finish. Other independent connections and
the active selection remain intact; a downstream socket reused across Sessions closes as one
socket. Archive remains allowed while the proxy runs. Archived
Sessions are excluded from every existing Session, log, view, interceptor, and export endpoint.

### `GET /api/archived-sessions`

Returns archived `SessionMetadata[]`, ordered by creation time.

### `POST /api/archived-sessions/{id}/restore`

Moves the archived directory back to `sessions/<id>` and returns its unchanged `SessionMetadata`.
Restore does not make the Session active.

### `DELETE /api/archived-sessions/{id}`

Permanently deletes an archived Session and returns `{}`.

### `PUT /api/active-session`

Accepts and returns `{ "session_id": 3 }` or `{ "session_id": null }`. Read the current active ID
through `GET /api/sessions`. A non-null Session ID must exist. Changing or clearing the
active Session is allowed while the proxy runs. An actual change closes every established proxy
connection, CONNECT tunnel, Upgrade/WebSocket, and upstream pooled connection before returning;
the listener remains running. Setting the current value again is a no-op for connections.

## Session page packages

See [Session pages](session-pages.md) for the package format and `./init.js` Backend import.
`GET /api/session-pages` lists manifests and sizes; `GET /api/session-pages/{id}` exports the
original ZIP to its owner; `DELETE /api/session-pages/{id}` deletes it. Upload is a raw
`application/zip` body to `POST /api/session-pages?replace=false`. Import/delete default to approval.
These packages are separate from Session configuration bundles.

Set `session_share_config.session_pages` to selected IDs through `POST /api/session-shares`.
Omission preserves them and `[]` clears them without rotating the token; preserve other settings
as requested. Missing packages are cleaned automatically. Selected pages use
`/session-pages/<id>/?token=...` with the same Session token. Files map to ZIP paths, while resources
use package-scoped HTTP-only cookies and recheck the original authorization. Revoking a page or
share rejects later resource requests. Visitors cannot download the original ZIP.

## Capture logs

Log endpoints accept an optional Session. POST requests use `session_id` in JSON; detail/body
requests use the query string. Omitting it selects the active Session. If no Session is active, the
response is `409 conflict`.

### Session-view table helper

`scripts/log-get.mjs` reads table rows, not a full capture detail. It resolves the Session and reads
its configuration once through [Session view](#get-apisession-viewsession_id3), then explicitly uses
that Session ID, filter, and columns for all ID queries and batch rendering. Nothing is saved.

```bash
node <skill-dir>/scripts/log-get.mjs
node <skill-dir>/scripts/log-get.mjs --session-id 3 --column method --column script:business/trace --dsl "@code(ext'504')" --count 20
node <skill-dir>/scripts/log-get.mjs --reverse --count 0
```

| Option | Meaning |
| --- | --- |
| `--session-id ID` | Optional; defaults to the active Session. No active Session is an error, not an empty result. |
| `--column KEY` | Repeatable; replaces the entire column list in argument order. Omission preserves the Session columns. Builtins: `method`, `uri`, `code`, `source`, `stage`, `created_at`, `updated_at`; saved columns: `script:NAME`. Existing columns retain their configuration; additional columns use width 100 for rendering only. |
| `--dsl EXPRESSION` | Overrides the saved filter, without combining or persisting it. `--dsl ""` matches all. Omission passes the complete saved filter as-is, including column or named-Lua filters. |
| `--count N` | Non-negative integer, default 50. Zero checks for a match without rendering rows. |
| `--reverse` | Selects by ascending ID (oldest first), instead of descending ID. Sorting precedes selecting the requested count. |

Output is unwrapped task JSON with `session_id`, the actual `filter`, and
[`columns`, `rows`, `exceptions`](#post-apilogsviews), plus boolean `hasmore`. Cells and exceptions
come from the backend unchanged; row order follows the requested direction. It is not the
`request`/`response` capture-detail shape.

The helper queries at most `count + 1` matching IDs to detect whether another match exists, using
exclusive directional bounds when more than 10,000 IDs are needed. It renders only the selected
IDs, in batches of at most 200, without conditional `updated_at` timestamps. `hasmore` describes
matching IDs, not successfully rendered row count: a capture removed during rendering remains an
exception rather than being replaced by the lookahead row. With `count=0`, `hasmore` means at least
one match exists and `rows`/`exceptions` are empty. No `total` is computed. A selective filter can
still scan the entire range when fewer matches exist; lookahead does not bound filter execution work.

The saved view is not the UI's unsaved editor, local sorting, viewport, or cached results. Log content
and script sources may change during reading, and identities may have different redaction policies;
this is not an atomic snapshot or a guarantee of identical UI data. Permission, redaction, and other
API failures stop the helper with no partial stdout or credential fallback. For full capture detail
and bodies, use the endpoints below.

### `POST /api/logs/ids`

Request:

```json
{
  "session_id": 3,
  "filter": {
    "option": {
      "kind": "column",
      "column": { "kind": "uri" },
      "regex": false
    },
    "input": "/api/orders"
  },
  "ids": null,
  "min_id": 100,
  "max_id": 10000,
  "limit": 100
}
```

Every field is optional.

- The endpoint is always read-only. Omitting `filter` matches all captures and never reads or
  changes the Session's saved filter.
- `option: null` matches all captures. Empty `input` matches all for column filters; Lua filter
  scripts always execute with the exact input, including an empty string.
- With `regex: false`, built-in and custom-column filters use case-sensitive contains matching.
- With `regex: true`, input uses Rust `fancy-regex` syntax and substring matching unless anchored.
  Inline flags such as `(?i)` control case folding; lookaround such as `^(?!.*xxx).*$` and
  backreferences are supported. Invalid patterns return `bad_request`; matching runtime errors,
  including backtracking-limit errors, count as non-matches.
- Lua filter input is passed exactly, including whitespace.
- Named filter-script and custom-column errors count as non-matches. Inline `script_content` errors
  fail the request, as described below.
- `min_id` and `max_id` are exclusive.
- `ids` re-evaluates an explicit candidate set and cannot be combined with range bounds.
- Default and maximum `limit` are 10,000. `0` returns no IDs.
- Only `min_id` scans newer IDs. `max_id` or no bounds scans older IDs.
- For filtered range queries, the server scans until it has collected `limit` matches or exhausted
  the bounded range. Therefore a page shorter than `limit` means that range is exhausted; paginate
  a full result by passing the smallest returned match as the next exclusive `max_id`.
- Response ID order is intentionally unspecified.

Response:

```json
{
  "matched_ids": [1042, 1041],
  "in_progress_ids": [1042]
}
```

The arrays may overlap. Use `matched_ids` for result membership. `in_progress_ids` contains only
persisted in-progress records that are also active in the current run's authoritative status; stale
unfinished records from earlier runs are excluded. Keep re-evaluating those IDs until they complete.
When an ID leaves `in_progress_ids`, re-evaluate it once more and use that final `matched_ids`
membership; current activity still comes only from [ProxyStatus](#proxystatus).

### DSL with `POST /api/logs/ids`

`LogFilterOption` and saved `FilterOption` accept `{ "kind": "dsl" }`; the expression is in
`input`, for example `@code(ext'504') & @method(ext'POST')`. Empty/whitespace-only DSL
matches all. Existing options remain compatible. The same filter works on share reads and
`PUT /api/sessions/{id}/filter`, but ID queries never save it.

See [DSL reference](filter-dsl.md) for two-layer Boolean grammar, literal escaping, full custom
script paths, `error` and regex failure semantics. Top-level `#filter-script('argument')` calls
named Lua filters and combines with column predicates; `#filter()` passes empty input. Arguments
are one quoted string using DSL escaping. Compile/runtime errors or non-Boolean results are false;
missing references fail validation. DSL uses the caller's redacted column values and Lua bodies.

Top-level numeric comparisons are limited to `@id`, `@created_at`, `@updated_at`, with
`> >= < <= == !=` and non-negative u64 decimal integers. Time integers are Unix milliseconds;
time fields also accept `timestamp'YYYY-MM-DD HH:mm:ss GMT±HH:mm'`, parsed to a UTC instant at `.000`
milliseconds. Code/string/custom columns do not support numeric comparisons. API shapes, bounds,
share scope and persistence rules are unchanged; see the DSL reference for precision and validation.

DSL range queries can apply a bound SQLite prefilter and evaluate only the residual in Rust.
With redaction, URI stays in Rust but other builtin columns can be pushed down. Redaction is
prepared before SQL scanning when required; SQL-rejected rows do not execute it or trigger its
runtime failures. Candidate rows still fail closed on redaction errors. Fully translated expressions
fetch IDs/outcomes directly. Explicit-ID queries keep their original path; active nonmatching
`in_progress_ids` are preserved. Request fields and matching semantics stay unchanged. See [SQL pushdown](filter-dsl.md#sql-pushdown-and-query-performance)
for supported conditions, conservative OR/NOT handling and the bounded extraction fallback.

### Inline Lua with `POST /api/logs/ids`

The query uses independent `LogFilter` / `LogFilterOption` types. In addition to existing column
and named-script options, `filter.option` accepts `{"kind":"script_content","content":"..."}`:

```json
{
  "session_id": 3,
  "filter": {
    "option": { "kind": "script_content", "content": "return entry.req.uri.host == (...)" },
    "input": "example.com"
  },
  "min_id": 1041,
  "max_id": 1043
}
```

Everything else follows the existing endpoint: optional Session, explicit `ids` or exclusive
ranges, default/max limit 10,000, and `{matched_ids, in_progress_ids}`. Standard filter Lua sees
redacted `entry` and bodies and the exact `input` string through `...`, even when empty.
`script_content` compilation/runtime errors, budget exhaustion, and non-boolean results fail the
whole query with `bad_request`; per-record failures identify the log ID. Named `script` options
retain their non-match-on-error behavior.

The same option works on `POST /share-api/logs/ids` within the shared Session and redaction policy.
It is query-only: `script_content` is not part of the saved `FilterOption` and Session
filter writes reject it. Nothing is saved and the Session's saved filter is not combined.
Use `scripts/log-filter.mjs --session-id 3 --file /tmp/filter.lua` for an unsaved query.
The named debug route is removed; `filter-debug.mjs` reads source then uses a single-ID range
on `/api/logs/ids` and checks `matched_ids` membership. No separate Lua query route exists.

### `POST /api/logs/views`

Batch-renders at most 200 table rows.

```json
{
  "session_id": 3,
  "logs": [
    { "id": 1042, "updated_at": 1785380000000 },
    { "id": 1043 }
  ],
  "view": {
    "columns": [
      { "kind": "method", "width": 50.0 },
      { "kind": "script", "width": 120.0, "script_name": "correlation-id" },
      { "kind": "script_content", "width": 160.0, "name": "host", "content": "return entry.req.uri.host" }
    ]
  }
}
```

`view` is optional and defaults to the Session view. Duplicate IDs are deduplicated using the last
timestamp. A row is returned only when no timestamp was supplied or stored `updated_at` is strictly
newer.

Request and response use query-only `LogViewColumn` / `LogViewInput`, retaining existing column
shapes and adding `script_content` with required `name`, `content`, and positive finite `width`.
It runs standard custom-column Lua against the redacted entry and bodies without reading or
saving a same-name library script. Names are local labels/error identifiers; duplicate names
with different source, including names shared with saved scripts, execute independently.
Returned `columns` echo the query order and inline source. The common Session `Column` type stays
unchanged and Session view writes reject inline columns.

Inline compilation/runtime errors follow normal column behavior: the cell is empty and
`exceptions` contains `column_script_error`, the log ID, column index, and a message including
the column name; the rest of the row still renders. The endpoint never changes scripts or Session
configuration. `/share-api/logs/views` supports the same columns within the shared Session and
its effective redaction policy.

```json
{
  "columns": [
    { "kind": "method", "width": 50.0 },
    { "kind": "created_at", "width": 200.0 },
    { "kind": "updated_at", "width": 200.0 }
  ],
  "rows": [
    {
      "id": 1043,
      "created_at": 1785380000000,
      "updated_at": 1785380000100,
      "outcome": "success",
      "cells": ["GET", "1785380000000", "1785380000100"]
    }
  ],
  "exceptions": [
    {
      "id": 1042,
      "column_index": 1,
      "code": "column_script_error",
      "message": "script execution failed"
    },
    {
      "id": 9999,
      "code": "log_not_found",
      "message": "log 9999 not found"
    }
  ]
}
```

The ID, numeric `created_at`/`updated_at`, and persisted capture `outcome` (`in_progress`, `success`,
`failed`, or `tunneled`) are separate from cells. When `created_at` or `updated_at` is selected as a
table column, its aligned cell is the same Unix-millisecond value encoded as a decimal string, so
the string-cell protocol remains unchanged. `column_index` is zero-based. A column error leaves that
cell empty; a missing log has no row or `column_index`. IDs and rows are unordered. Unchanged logs
appear in neither `rows` nor `exceptions`.

### `GET /api/logs/{id}?session_id=3`

The capture payload contains HTTP sides named `request` and `response`. These are serialized
metadata and bodies, not the Lua sandbox's request/response objects. Headers follow the
[capture representation](#http-headers); Body detail follows [BodyPayload](#bodypayload).

Returns:

```json
{
  "id": 1042,
  "session_id": 3,
  "created_at": 1785380000000,
  "updated_at": 1785380000100,
  "source_type": "ip",
  "source_addr": "127.0.0.1:54000",
  "stage": "complete",
  "outcome": "success",
  "error": null,
  "request": {
    "method": "POST",
    "uri": "https://example.com/api/orders",
    "version": "HTTP/1.1",
    "headers": [
      { "name": "content-type", "value": "application/json" },
      { "name": "cookie", "value": "session=demo" },
      { "name": "cookie", "value": "sl_session=demo-ticket" }
    ],
    "tags": { "environment": "staging" },
    "body": { "type": "json", "content": { "sku": "A-1" } }
  },
  "response": {
    "status": 500,
    "status_text": "Internal Server Error",
    "version": "HTTP/1.1",
    "headers": [{ "name": "content-type", "value": "application/json" }],
    "body": { "type": "json", "content": { "error": "failed" } }
  },
  "request_interceptors": [],
  "response_interceptors": []
}
```

`outcome` is `in_progress`, `success`, `failed`, or `tunneled`. `response` and `source_addr` can be
`null`.

Each interceptor execution is:

```json
{
  "execution_id": 17,
  "origin": "saved",
  "completed": true,
  "phase": "request",
  "position": 0,
  "name": "add-debug-header",
  "script_hash": "lowercase-sha256",
  "has_snapshot": true,
  "modifications": [
    { "kind": "header_set", "name": "x-debug", "value": "1" }
  ],
  "error": null
}
```

The exact executed Lua source is not embedded. Read it from
`GET /api/logs/{id}/interceptors/{execution_id}/content`. The entry snapshot is also not embedded:
`has_snapshot` is `true` only when that execution changed Method, URI, Status, Headers, or Body,
and the complete entry state is available at
`GET /api/logs/{id}/interceptors/{execution_id}/snapshot`. Modification variants are `method_set`
with `method`, `uri_set` with `uri`, `status_set` with `status`, `header_append`, `header_set`,
`header_remove` with `values`, `body_replace_string` with `content`, `body_replace_asset` with
`asset_id`, and `tag_set` with `key` and `value`. Multiple temporary executions may share the same
phase and position; use `execution_id` and array order rather than treating position as unique.

### `GET /api/logs/{id}/interceptors/{execution_id}/content?session_id=3`

Returns the exact UTF-8 source executed by that interceptor execution as an unwrapped
`text/plain; charset=utf-8` stream. The `X-ProxyCrab-Script-SHA256` response header carries the
lowercase SHA-256 that also appears as the execution's `script_hash`. A missing execution returns
404 `execution_not_found`.

### `GET /api/logs/{id}/interceptors/{execution_id}/snapshot?session_id=3`

Returns the entry snapshot captured for that execution:

```json
{
  "ok": true,
  "data": {
    "request": {
      "method": "GET",
      "uri": "https://example.com/",
      "version": "HTTP/1.1",
      "headers": { "host": ["example.com"] },
      "body": { "type": "original" }
    },
    "response": null
  }
}
```

The absent side is `null`. Snapshot bodies are `original`, `string` with complete `content`, or
`asset` with `asset_id`; tags and the response interceptor's read-only request are not included.
When `has_snapshot` is false or the execution does not exist the endpoint returns 404
`snapshot_not_found`.

### `GET /api/logs/{id}/body?session_id=3&side=request&max_size=16777216`

Returns the final Body constructed after interceptors as an unwrapped raw byte stream. The final
source is the original network body, a complete replacement string, or an Asset.

Add `execution_id=17` to read the selected interceptor-entry snapshot body. The endpoint can
resolve `original`, `string`, and `asset` sources. `side` is required and must be
`request` or `response`.
`max_size` defaults to 16 MiB, has no server maximum, and checks the selected final Body source
before any decoding or recompression. Oversized bodies return 413 with the stored sizes:

```json
{
  "ok": false,
  "error": {
    "code": "body_too_large",
    "message": "body size 20971520 exceeds the requested 16777216 byte limit",
    "actual_size": 20971520,
    "max_size": 16777216
  }
}
```

ProxyCrab negotiates the response from `Accept-Encoding`. If every captured content encoding is
accepted, including through `*`, it streams the original bytes and preserves the complete captured
`Content-Encoding` stack and stored `Content-Length`. A specific `q=0` prohibition overrides `*`.
Otherwise ProxyCrab decodes gzip, br, deflate, zstd, or stacked encodings and chooses the first
allowed output from the fixed `gzip`, `deflate`, identity fallback chain. Unlisted `identity`
follows `*`: `*;q=0` forbids identity exactly like `identity;q=0` (RFC 9110 §12.5.3). Nonzero q
weights do not change that order; malformed entries are ignored. Missing or empty `Accept-Encoding` selects
identity. If no output is allowed, the endpoint returns `406 not_acceptable_encoding`.

Transcoded and identity responses omit `Content-Length`; gzip and deflate responses set their
selected `Content-Encoding`. Every response includes `Vary: Accept-Encoding`, and
`X-ProxyCrab-Body-Size` always reports the original stored byte count. A malformed encoded stream
can terminate after HTTP 200 has begun. Empty body files return 200 with zero bytes.
Missing/not-yet-produced bodies return `body_not_found`; unreadable files return
`body_read_failed`; an original encoding that cannot be decoded for fallback returns
`body_decode_failed`.

The Session share equivalent, `GET /share-api/logs/{id}/body?token=…&side=request&execution_id=17`,
uses the same snapshot selection, encoding negotiation, and size rules. The share token fixes the
Session; a supplied `session_id` cannot select another Session. A missing snapshot returns a
snapshot error rather than falling back to the final Body. Share tokens remain share-only credentials.

`body-get.mjs` requires an output path and uses its explicit stored-size maximum or the 16 MiB
default. Applicable read-time redaction policies still apply.

### Replaying a request: `POST /api/replay?session=3`

Sends a fully specified request through the target Session's interceptor pipeline and outbound
chain, recording it as a normal capture whose source is `ProxyCrabRequest`. The proxy must be
running. The response returns as soon as the capture is created — it does not wait for the
upstream exchange to finish.

```json
{
  "method": "POST",
  "url": "https://example.com/api?x=1",
  "headers": [["content-type", "application/json"]],
  "body": { "type": "text", "text": "{\"a\":1}", "charset": "utf8" }
}
```

- `headers` is an ordered array of `[name, value]` pairs; duplicates are preserved and sent
  as-is (including `content-length` — the caller is responsible for consistency).
- `body` is optional (omit for no body) and is one of:
  - `{ "type": "text", "text": "...", "charset": "utf8" }` — only `utf8` is supported.
  - `{ "type": "body_ref", "session_id": 1, "log_id": 2, "side": "request" | "response" }` —
    reuse the stored blob body of an existing capture.
  - `{ "type": "asset", "asset_id": "dir/file.bin" }` — reuse a workspace asset.
- Success: `{ "ok": true, "data": { "log_id": 12 } }`. Errors: `not_found` (session/body/asset),
  `proxy_not_running`, `bad_request` (validation), `replay_failed`.

## Session views

### Client-local HTTP detail layout

Ordinary HTTP detail tabs can be configured inline through the main page's tab-bar layout button
in the desktop and management browser. Independent detail windows and the Session share viewer
render the saved layout but have no layout editing entry. There is no separate layout window or
restore-defaults action. Editing replaces real content with each column's configuration; hovering
a gently wiggling tab opens its name/delete controls above it. Tabs can be reordered, renamed
(including duplicate names), added, or deleted while retaining at least one. Column insertion
buttons appear before, between and after the column headers. Column titles contain separate
drag and delete buttons; the compact 32px content-type row below has square joins to the panel,
without changing script/language controls. Each column may be configured,
reordered, resized or deleted; empty tabs are allowed. The checkmark saves and exits, while the
cross or leaving/closing the detail discards the draft without confirmation. Editing does not
mount body/custom result viewers or read computed script values. The configuration is frontend-only localStorage
(`proxycrab.detailLayout`), shared by all Sessions in the same client/origin; desktop WebViews and
different browsers/origins do not synchronize it. There is no management API for this layout, and
saving or resizing it does not replace the Session table view or modify Session filters, sharing
configuration or script source. It is not exported in Session configuration bundles.

Tabs have names and ordered columns with positive weights. Adjacent divider drags preserve the
pair's total weight and leave other columns unchanged. Builtin request metadata, request/response
bodies, response headers and interceptor history may be mixed or repeated. Custom content references
existing named column scripts only: one read-only Monaco view with its configured Monaco language,
or multiple titled name/value table groups in a column. Valid JSON output is formatted without
overriding the configured language; table groups display original string results.

Only the selected tab reads custom values through the existing `logs/views` endpoint (scoped to the
log's Session, or the share token), without saving scripts or adding columns to the Session table.
Missing/failing scripts and absent response/interceptor data remain column-local states; script
references are not automatically removed from this local layout. Layout storage contains no
computed values, captured bodies, script source or share tokens. Breakpoint and WebSocket detail
views retain their separate/default behavior and do not use this configuration.

### `GET /api/session-view?session_id=3`

Returns configuration only, without resolving or executing redaction scripts. Missing scripts do
not block this read; authentication, permissions and Session scope checks remain enforced. The
same boundary applies to `/share-api/session-view`. Neither response contains a policy revision.

```json
{
  "session_id": 3,
  "columns": [
    { "kind": "method", "width": 50.0 },
    { "kind": "uri", "width": 300.0 }
  ],
  "filter": { "option": null, "input": "" }
}
```

### `PUT /api/session-view?session_id=3`

Atomically replaces all columns and preserves the current filter. The `columns` array order is the
persisted left-to-right table order (ID and the add-column action are not array entries). To reorder,
read the current view and move complete column objects within the array, preserving widths and
script names; do not recreate scripts or change the Session filter.

The main management UI saves header drag ordering through this same operation. Shared viewers
observe the owner's saved order but cannot save or locally drag-reorder columns: their Backend has
no `replaceSessionView` method. Reordering columns does not change capture row sorting.

The frontend caches row metadata and keyed cell values/errors independently of layout. Duplicate
builtin or saved-script columns share a cached result and are deduplicated in UI read requests.
Reorder/resize does not reread logs; new content requests only missing keys, without `updated_at`
(the conditional shortcut could otherwise omit an unchanged row). Removing the last reference
reclaims that content immediately. Request snapshots map response indices to stable keys even if
headers move while a read is in flight. The HTTP payload remains positional, and direct requests
with repeated or inline columns still execute each requested column separately.

Example replacement:

```json
{
  "columns": [
    { "kind": "method", "width": 50.0 },
    { "kind": "script", "width": 120.0, "script_name": "correlation-id" }
  ]
}
```

A new view cannot reference a missing custom-column script. Deleting a referenced custom-column
script removes matching table columns and resets filters that reference it.

### `PUT /api/sessions/3/filter`

Saves only the Session filter and preserves its columns:

```json
{ "filter": { "option": { "kind": "column", "column": { "kind": "uri" }, "regex": false }, "input": "/api" }, "dryrun": false }
```

`dryrun` defaults to false. Both dryrun and application return
[ApplyFilterResult](#applyfilterresult), including diagnostics and reference ranges.
An invalid filter never persists. Dryrun performs validation only, without Lua execution, log
scanning or change events. Non-dryrun validates first and then saves only if valid,
returning the updated Session view; otherwise `view` is null. The sharing application entry point
never saves, and request bodies have no local/persistence field. Operational failures retain the
normal error envelope. Standalone DSL/regex validation endpoints are removed.

## Column, filter, and routing scripts

### Column endpoints

```text
GET    /api/column-scripts
POST   /api/column-scripts
GET    /api/column-scripts/{name}
PUT    /api/column-scripts/{name}
DELETE /api/column-scripts/{name}
```

List returns `Script[]`; detail returns `Script`.

Create:

```json
{ "name": "correlation-id", "content": "return entry.req.headers:get(\"x-request-id\")" }
```

`content` defaults to an empty string when omitted. Update requires `{ "content": "..." }`.
Script names cannot be changed. Successful create/update/delete returns `{}`.

Successful HTTP and desktop column-script writes notify open views through the same change event:
`{resources:[{kind:"column_scripts",names:["correlation-id"]},{kind:"session_view"}]}`.
Views referencing those names invalidate only the matching keyed cells and recalculate visible
values even when capture timestamps are unchanged. Unrelated cells, row metadata and LRU entries
are retained; per-column generations reject obsolete in-flight results, including after removal and
readdition of the same column. The main table caches cells by column content identity: duplicate
builtin or saved-script columns share values and errors while keeping independent widths, reorder or
resize does not rerun scripts, and removing the last reference of a script reclaims its cells.
Filters depending
on a changed column are re-evaluated. Shared viewers receive named invalidations over SSE,
including source-only edits without exposing the source. No page reload or proxy restart is required.
To verify a value through the API, render the same capture with `logs:[{id:42}]` and omit its
`updated_at`; capture timestamps do not track script revisions.

### Filter endpoints

CRUD shapes and responses match column scripts:

```text
GET    /api/filter-scripts
POST   /api/filter-scripts
GET    /api/filter-scripts/{name}
PUT    /api/filter-scripts/{name}
DELETE /api/filter-scripts/{name}
```

Deleting a referenced filter or custom-column filter resets those Session filters to no selection.

### Routing endpoints

```text
GET    /api/routing-scripts
POST   /api/routing-scripts
GET    /api/routing-scripts/{name}
PUT    /api/routing-scripts/{name}
DELETE /api/routing-scripts/{name}
GET    /api/routing-script-selection
PUT    /api/routing-script-selection
```

Routing script CRUD uses the same create and content-only update shapes. Selection is nullable:

```json
{ "name": "route-by-host" }
```

Use `{ "name": null }` to clear it. Deleting the selected routing script also clears the
selection. Changing the selection, editing the selected script to different content, or deleting
the selected script resets all established downstream and upstream connections before returning.
Updating an unselected script or saving identical selected content does not. There is no rename or
routing-debug endpoint.

## Workspace Assets

Assets are immutable files shared across the active workspace. They have no update or delete
endpoint. `GET /api/assets` lists every asset's metadata (`id`, `size`, `content_type`,
`sha256`, `created_at`) sorted by id inside the normal envelope. Use complete IDs, including
directory segments and extensions. Upload with a raw request body:

```text
POST /api/assets/fixtures/example.json
Content-Type: application/json

{"fixture":true}
```

The success status is 201 and the normal envelope contains:

```json
{
  "id": "fixtures/example.json",
  "size": 16,
  "content_type": "application/json",
  "sha256": "lowercase SHA-256 hex",
  "created_at": 1785380000000
}
```

`GET /api/assets/{id}` returns that metadata. `GET /api/assets/{id}?format=raw` streams raw bytes
without an envelope and returns `Content-Type`, `Content-Length`, `Content-Disposition`, and
`X-ProxyCrab-Asset-SHA256`. If upload `Content-Type` is absent it defaults to
`application/octet-stream`.

IDs allow `[a-z0-9_./-]`, up to 255 bytes total and 100 bytes per segment. They cannot start/end with
`/`, contain `//`, or use `.`, `..`, or `.metadata` as a complete segment. Errors are
`invalid_asset_id` (400), `invalid_asset_format` (400), `asset_not_found` (404),
`asset_already_exists` (409), `asset_path_conflict` (409), and `asset_store_failed` (500). Uploads
never overwrite existing Assets. SHA-256 is calculated during upload; later manual workspace file
changes are outside the API contract.

## Interceptors

### `GET /api/interceptors?kind=request`

`kind` is `request` or `response`. Returns:

```json
{
  "kind": "request",
  "items": [
    { "name": "add-debug-header", "usage_count": 2 }
  ]
}
```

### `POST /api/interceptors`

```json
{
  "kind": "request",
  "name": "add-debug-header",
  "content": "req.headers:set(\"x-debug\", \"1\")"
}
```

`content` defaults to an empty string. Returns `{}`.

### Interceptor detail, update, delete

```text
GET    /api/interceptors/{kind}/{name}
PUT    /api/interceptors/{kind}/{name}
DELETE /api/interceptors/{kind}/{name}
```

Detail returns:

```json
{
  "kind": "request",
  "name": "add-debug-header",
  "content": "req.headers:set(\"x-debug\", \"1\")"
}
```

Update requires `{ "content": "..." }`. Script names cannot be changed. Successful update/delete
returns `{}`. App-driven deletion removes all Session references; deleting a file directly can
leave an invalid reference.

### `GET /api/session-interceptors?session_id=3`

```json
{
  "session_id": 3,
  "request": [
    { "name": "add-debug-header", "enabled": true, "valid": true }
  ],
  "response": [
    { "name": "missing-script", "enabled": true, "valid": false }
  ]
}
```

### `PUT /api/session-interceptors?session_id=3`

Atomically replaces both chains:

```json
{
  "request": [
    { "name": "add-debug-header", "enabled": true }
  ],
  "response": []
}
```

Each chain allows at most 12 unique names. Missing names are accepted so externally changed files
remain editable. Returns the resolved payload including `valid`.

At request start, ProxyCrab pins the Session and snapshots the exact UTF-8 content of all enabled,
present scripts in both chains. The response phase uses that snapshot even if scripts or chains
change mid-flight. Missing and disabled nodes are skipped.

## Active breakpoints

### `GET /api/breakpoints`

Lists active breakpoints in the selected/active Session. Optional query parameters are
`session_id`, `phase=request|response`, and `interceptor_name`. A summary contains `id`, Session and
capture IDs, phase/position/name, method/URI, timestamps, and `remaining_ms`.

### `GET /api/breakpoints/{id}`

Returns `{ "breakpoint": <summary>, "log": <live LogDetail> }`. The log reflects mutations up to
the current paused point.

### `GET /api/breakpoints/{id}/body?side=request&max_size=16777216`

Uses the same raw response and query rules as the log body endpoint. It reads the persisted original
body unless the paused phase has a live replacement. String replacements come from breakpoint
memory; Asset replacements are read from their immutable workspace file. The result is a
point-in-time snapshot.

### Breakpoint controls

```text
POST /api/breakpoints/{id}/extend   body: {"timeout_ms":60000}
POST /api/breakpoints/{id}/execute  body: {"content":"req:set_tag('debug','1')"}
POST /api/breakpoints/{id}/release  no body
```

Extension is cumulative and silently clips total requested wait to 1,800,000 ms. Execute keeps the
request paused and returns the independent temporary execution plus refreshed breakpoint summary;
Lua errors are returned in `execution.error` after partial mutations/history are persisted.
Breakpoints auto-release at timeout and are not persisted across process restarts.

## Bypass traffic

Bypass metadata is persisted in `<workspace>/bypass.db`. Headers and bodies are never stored.

### `GET /api/bypass?before_id=100&limit=200`

Returns newest-first pagination:

```json
{
  "rows": [
    {
      "id": 99,
      "created_at": 1785380000000,
      "updated_at": 1785380000100,
      "source": "127.0.0.1:54000",
      "method": "CONNECT",
      "uri": "example.com:443",
      "version": "HTTP/1.1",
      "reason": "script_bypass",
      "outcome": "success",
      "response_status": null,
      "error": null,
      "upload_bytes": 1200,
      "download_bytes": 4300
    }
  ],
  "has_more": false
}
```

Default limit is 200; valid range is 1–1000. Outcomes are `in_progress`, `success`, and `failed`.
`reason` is `no_active_session` (no routing script and no active Session), `script_bypass`
(routing script returned bypass), `routing_script_error` (script failed to load or run, or its target
Session does not exist or is archived), or `session_pin_failed`.

```text
POST   /api/bypass/delete      body: {"ids":[1,2,3]}
DELETE /api/bypass             clears all terminal and stale entries
```

Batch and clear return `{ "deleted": N }`. Use the batch endpoint with a one-element `ids` array
to delete a single entry. A current-run in-progress entry cannot be deleted and clearing skips it. An in-progress entry is stale and deletable when the
proxy is not running or its `created_at` is earlier than the running status's `started_at`. Database
open and proxy start/stop preserve its outcome; generation-scoped forced draining may still mark
that generation's unfinished rows failed with `error: "proxy_shutdown"`.

## Certificate authority

### `GET /ca.crt`

Public raw-file download on the management HTTP port. No proxy setup, running proxy, Bearer key,
subscription token, or active Session is required. It returns only the current public certificate
as PEM (`application/x-x509-ca-cert`, attachment `proxycrab-ca.crt`, `Cache-Control: no-store`).
This is the sole HTTP certificate-read endpoint; it has no management permission entry.
Regenerating the CA updates the file at the same URL. Use a non-loopback IPv4 reachable from
the device downloading the certificate.

```bash
curl --fail --silent --show-error http://127.0.0.1:18089/ca.crt --output /tmp/proxycrab-ca.crt
```

Use the service's reachable origin for a remote download; no management credential is needed.

## Clash subscription

`GET /api/clash-subscription` reads the current state (default permission: `allow`).
`PUT /api/clash-subscription` takes `{"server":"192.168.1.20"}` to enable or update the selected
non-loopback IPv4; `DELETE` disables it (both default to `approval`, which CLI treats as deny for
Agent identities until allowed). Disabled state is `{"enabled":false}`; enabled state is
`{"enabled":true,"server":"192.168.1.20"}`. No download token is generated, returned, or validated.
State is in memory and resets on restart.

`GET /api/clash-config` returns `{"yaml":"…","default_yaml":"…"}` (default permission:
`allow`). `PUT /api/clash-config` takes `{"yaml":"…"}` and validates before writing; `DELETE`
restores the built-in default (both default permission: `allow`). The file is
`<workspace>/clash/config.yaml` and persists across restarts, independently of the subscription
switch. It is a complete Clash YAML (including `mode`, `proxies`, optional groups, and `rules`) and
must contain both `{{server}}` and `{{port}}`. Saving validates that the YAML parses, the top level
is a mapping, `proxies` is a non-empty list of mappings with non-empty `name` and `type`, `rules` is
a non-empty list of non-empty strings, the final rule is `MATCH,<target>`, both placeholders are
present, and the file is at most 1 MiB. The raw file is a template, so validation substitutes
`192.0.2.1` and `8089` for the placeholders before parsing. Invalid input returns `400 bad_request`
and does not write the file.

`GET /clash.yaml` is a separate public download route, outside management Bearer auth and the
management permission catalog. It is available only while the subscription is enabled; otherwise it
returns `404 not_found`. The URL requires no token. The downloaded YAML replaces `{{server}}` with
the selected IPv4 and `{{port}}` replaced by the current configured proxy port; all other text,
comments, and formatting are preserved. The file is not validated at download time, so external
edits are served as-is. Responses use `Cache-Control: no-store`, `Referrer-Policy: no-referrer`,
`application/yaml; charset=utf-8`, and attachment filename `ProxyCrab.yaml`.

The default file is:

```yaml
# ProxyCrab Clash subscription
# The server and port placeholders are replaced when Clash downloads this file.
mode: rule
proxies:
  - name: ProxyCrab
    type: http
    server: "{{server}}"
    port: {{port}}
rules:
  - MATCH,ProxyCrab
```

The proxy port is read from current configuration on each download. The proxy may be stopped when
enabling or downloading the subscription; neither operation changes its lifecycle.
Changing the chosen IP changes the URL host; changing the proxy port changes subsequent
subscription downloads. Re-enabling with the same IP keeps the same URL.
Disabling the subscription does not remove previously imported configurations
or stop existing proxy traffic.

```bash
node <skill-dir>/scripts/clash-subscription.mjs --action status
node <skill-dir>/scripts/clash-subscription.mjs --action enable --server 192.168.1.20
node <skill-dir>/scripts/clash-subscription.mjs --action disable
node <skill-dir>/scripts/clash-subscription.mjs --action config
node <skill-dir>/scripts/clash-subscription.mjs --action save-config --file /tmp/clash-config.yaml
node <skill-dir>/scripts/clash-subscription.mjs --action reset-config
```

The script prints only subscription state for status/enable/disable and prints `yaml` and
`default_yaml` for config operations. Use an address reachable from the device running Clash;
`127.0.0.0/8`, `0.0.0.0/8`, multicast/broadcast, IPv6, and non-IP values are rejected.

## System logs

### `GET /api/system-logs?after_seq=100&limit=1000`

Both query parameters are optional. Default limit is 1,000 and maximum is 10,000. Returns:

```json
[
  {
    "seq": 101,
    "timestamp": 1785380000000,
    "level": "ERROR",
    "message": "interceptor failed"
  }
]
```

The in-memory ring retains at most the newest 10,000 entries. Entries are not persisted.

### `DELETE /api/system-logs`

Clears the in-memory ring and returns `{}`.

## Errors and lifecycle notes

HTTP status mapping:

| Error code | HTTP status | Meaning |
| --- | ---: | --- |
| `bad_request` | 400 | Invalid JSON, arguments, script, filter, or operation |
| `invalid_api_key` | 401 | Invalid Bearer syntax, or an unknown/deleted API key |
| `remote_auth_required` | 401 | A non-local Host or Origin omitted Bearer authorization |
| `permission_denied` | 403 | The identity or an approval decision denied this route action |
| `approval_timeout` | 403 | No desktop decision arrived within 30 seconds |
| `not_found` | 404 | Missing endpoint, Session, log, or script |
| `log_not_found` | 404 | Missing capture for a body request |
| `body_not_found` | 404 | Requested side has not produced a body file |
| `execution_not_found` | 404 | Missing interceptor execution for a content request |
| `snapshot_not_found` | 404 | Missing interceptor execution or snapshot |
| `snapshot_body_not_found` | 404 | Missing snapshot body for an interceptor execution |
| `not_acceptable_encoding` | 406 | `Accept-Encoding` prohibits the original and every fallback encoding |
| `conflict` | 409 | State conflict, including no active Session or other state conflicts |
| `session_in_use` | 409 | Archiving the active Session |
| `proxy_running` | 409 | Proxy start requested while it is already running or changing state |
| `proxy_not_running` | 409 | Replay or another proxy-dependent operation while the proxy is stopped |
| `body_too_large` | 413 | Stored body exceeds `max_size`; includes both sizes |
| `body_decode_failed` | 422 | Original encoding cannot be decoded for a negotiated fallback |
| `internal_error` | 500 | Storage, runtime, I/O, or other internal failure |
| `permission_check_failed` | 500 | Permission storage or approval infrastructure failed closed |
| `body_read_failed` | 500 | Body file cannot be opened or read |

Routing and capture lifecycle details:

- With no selected routing script, the active Session captures; if none is active, traffic bypasses.
- Routing runs once per direct HTTP request and once per CONNECT tunnel.
- A routing script returns `true` to capture into the active Session and `false` or `nil` to bypass.
  Returning `true` while no Session is active also bypasses.
- A positive Lua integer Session ID captures into that non-archived Session, using its interceptors
  without changing the active Session. It also works when no Session is active.
- Routing-only `get_sessions()` returns a per-execution snapshot of non-archived Sessions, each
  with `id`, `name`, optional `description` (Lua nil), and boolean `active`. See `lua-api.md`.
- Nonexistent or archived IDs, non-positive integers, floats, strings, other invalid returns, and
  runtime errors emit a system warning and bypass.
- A routed normal request is inserted before forwarding. If insertion fails, traffic is not
  forwarded.
- A bypassed CONNECT is transparently tunneled without TLS decryption.
- Request/response bodies stream to capture files without an application-level size limit.
- Interceptors execute once at the request/response header boundary. Body getters may wait for the
  complete original body and then switch the normal forwarding path to disk replay. `as_bytes()`
  returns an editable view over immutable files/memory, including files above 16 MiB. Edits remain
  local until submitted. HTTP `replace_with_bytes` streams into a generated persistent Asset and
  records the existing `body_replace_asset`; binary read-time redaction output stays temporary.
- `_crab_resp_bodyframe_timeout` optionally bounds idle milliseconds before each upstream response
  body frame; normal responses fail on expiry, while replacement responses retain success and record
  the raw-drain timeout as diagnostic metadata.
- ProxyCrab allows at most 256 client connections.
- Capture/bypass queries and management Lua evaluations allow at most eight concurrent tasks;
  additional tasks wait for capacity.
- Filter/custom-column `entry.req.body` and `entry.resp.body` getters lazily read and cache effective
  persisted bodies. In-progress bodies return `nil`; see `lua-api.md` for decoding and size limits.
- CONNECT creates a provisional capture before the tunnel is acknowledged.
- A TLS failure updates that CONNECT capture.
- Successful TLS MITM retains the CONNECT row as a successful `tls_mitm` capture and stores decrypted
  HTTP requests as additional captures.
- A captured request whose final request-interceptor tag is exactly `_crab_tls_insecure=true` skips
  upstream HTTPS certificate-chain and hostname verification. The tag is persisted but never sent as
  a header; verified and insecure requests use isolated connection pools. Restrict it to controlled
  test hosts.
- A captured request whose final request-interceptor tag `_crab_upstream_http_version` is exactly
  `HTTP/1.1` or `HTTP/2` forces that protocol only on the ProxyCrab-to-upstream hop. Forced HTTP/2
  is strict and does not fall back to HTTP/1.1. Invalid values warn and preserve default behavior;
  the tag is persisted but never sent as a header or substituted for the captured client version.
- `updated_at` is a monotonic Unix-millisecond version of the complete capture. Metadata and body
  writes advance it even within the same wall-clock millisecond.
- Interceptor changes made before a runtime error remain applied and are recorded.

## Redaction library and bindings

Redaction scripts are workspace-wide; bindings apply to local/API-key identities and Session
shares. Normal capture and forwarding are unaffected.

| Endpoint | Contract |
| --- | --- |
| `GET /api/redaction-scripts` | List scripts (default permission: allow) |
| `POST /api/redaction-scripts` | Create `{ "name": "mask", "content": "..." }` (allow) |
| `GET /api/redaction-scripts/{name}` | Read script (deny) |
| `PUT /api/redaction-scripts/{name}` | Replace `{ "content": "..." }` (approval) |
| `DELETE /api/redaction-scripts/{name}` | Delete script; existing bindings remain and fail closed (approval) |

The headless CLI accepts `--redaction-script /path/to/mask.lua` (with or without `run`).
It reads and compiles the file before starting the HTTP API or proxy; a missing/unreadable file or
invalid Lua aborts startup. The source is pinned in memory for the process lifetime, is not added to
the workspace library, and changes require a restart. This policy overrides identity and share
bindings, including missing bindings and the UI access token (`UIKey`). It applies to the existing
redaction-supported reads listed below and to Session share reads; it does not
expand the redaction data contract below or change capture/forwarding.

In this mode, all five library operations above reject authorized calls with HTTP 403,
`redaction_management_disabled`, and message `脱敏接口管理功能已禁用`. Normal authentication and
permission checks still apply. Binding or clearing an identity/share cannot disable or replace the startup policy; selecting a named
library script also fails its library validation while management is disabled. Do not retry with
another identity or treat this error as an upsert conflict.

`POST /api/session-shares` accepts redaction and persistence together in `session_share_config`,
including updates to enabled shares without rotating tokens. Share-state responses include
nullable `redaction_script`.
Identity-binding management is unavailable through the Agent HTTP API.

Redaction applies to log details, body reads, snapshot details/bodies, URL/custom-column view cells,
URI/custom filters, filter debugging, breakpoint details/bodies/summary URLs, bypass URLs.
It does not sanitize interceptor modification history, script source, tags, system logs or Asset
raw downloads. Column output is not post-processed; column scripts receive sanitized inputs.

Every supported data read resolves a script version. Missing/failed bound scripts return HTTP 500
`redaction_failed` with a fixed message; script-controlled errors are not included. Body execution
is lazy and failures are propagated even if a downstream column/filter catches the body error.
For HTTP captures with `outcome: "in_progress"`, redaction skips both bodies entirely (including
snapshot/breakpoint reads), while URI and header policies still execute. Detail bodies are `empty`;
standalone Body reads retain their existing body-unavailable error. Later reads after completion
load and redact bodies normally; final decoding errors and Lua failures still refuse the read.
This does not change unbound reads or complete WebSocket message policies.
Bound log-view requests re-render requested rows even when `updated_at` is unchanged. Share
bootstrap returns top-level `redaction_revision`; SSE carries the same metadata independently of
Session configuration. Invalidate cached membership, rows and details when it changes. Separate
requests may resolve different policy versions; never retry failed reads with original data.

See the Lua reference's **Read-time redaction scripts** section for the three-state context contract.

## WebSocket message capture

HTTP/1.1 WebSocket 13 upgrades create a separate linked `ws://`/`wss://` capture with
`request.version = "WebSocket/13"`. The handshake remains an HTTP log. `GET /api/logs/{id}`
includes optional `websocket` metadata on both records: `handshake_log_id`,
`websocket_log_id`, `subprotocol`, `extensions`, `opened_at`, `closed_at`, `close_code`,
`close_reason`, and optional `interceptors: [{execution_id, name}]` in callback order.
These source execution IDs refer to the handshake log’s existing interceptor content endpoint;
source code is stored once per execution, not repeated per message. Use runtime active-netlog membership for live state, not missing close time.
Close reason is omitted under a read policy because it is peer-controlled text. Delivery and callback
error text is replaced with generic errors under read policies to avoid exposing payloads through errors.

- `GET /api/logs/{id}/websocket/messages?session_id=S&side=request|response&after_id=0&limit=500`
  returns `{messages, next_after_id, has_more}` inside the standard API envelope.
  Limit is 1–2000. Passive-capture IDs start at 1 independently per direction. Intercepted connections use a global processing sequence as the ID, so each direction may have gaps. `next_after_id` is the last
  returned ID or the input cursor, including when `has_more=false`; poll with that cursor.
  Entries contain `id`, `type` (`text`/`binary`), `started_at`, `completed_at` (Unix ms),
  `size` (decoded byte count), `content_available`, `omitted_reason`.
  Intercepted messages additionally expose optional `sequence` (connection-wide finalized order),
  `status` (`sent`, `dropped`, `unsent`, `failed`), `root` and `parent` references (`{side,id}`),
  `producer` (`{execution_id,name,invocation_id,send_index}`), `dropped_by`
  (`{execution_id,name,invocation_id}`), `error` (delivery failure), and `errors` (callback failures,
  each `{execution_id,name,invocation_id,error}`). `root` is the originating network message;
  `parent` is the directly triggering message, which can itself be generated. Message IDs remain
  per direction; never resolve a reference using ID alone. Legacy passive records have no delivery
  status and do not prove successful delivery. Dropped and failed messages retain readable payloads
  subject to the normal content limits and read policies.
- `GET /api/logs/{id}/websocket/messages/{message_id}/body?session_id=S&side=request|response&max_size=16777216`
  returns policy-filtered bytes (`text/plain; charset=utf-8` or `application/octet-stream`),
  with `Cache-Control: no-store`. Limits apply before and after redaction. Empty messages are valid.
  Omitted capture content produces `message_content_unavailable` (422), policy-hidden content
  `message_content_hidden` (403), failed/legacy policies `redaction_failed` (500).
- Equivalent `/share-api/...` paths use the share-scoped Session and policy; supplied Session IDs
  cannot escape the share.

The request body file stores C2S and response body file S2C. These are internal containers,
not HTTP response bodies: generic body reads are rejected and detail payloads are empty.
No historical message backfill or connection-wide export is provided.

Messages are unmasked, reassembled and permessage-deflate decoded before storage. Complete messages
up to 16 MiB are buffered then appended. In passive capture, larger messages retain metadata with
`omitted_reason=size_limit_exceeded`; traffic and later message capture continue. Active interception
rejects oversized or invalid messages and closes the connection, since incomplete payloads cannot
be safely processed by callbacks. Ping/Pong
are not records; Close updates connection metadata. Connections without WS callbacks retain passive forwarding. Connections with callbacks use
message-level interception before forwarding; they support permessage-deflate input, including
context takeover even when a message is dropped. Outgoing frames are uncompressed with RSV1 clear,
which is valid under permessage-deflate negotiation and avoids corrupting peer compression state. Dropped messages never reach the destination;
unsent/failed messages are recorded with reasons. Callback errors cancel only that invocation's
pending sends/drop and pass the original message to the next callback. HTTP/2/3 extended CONNECT is out of scope.

## Session configuration ZIPs and intent imports

Share configuration accepts `session_share_config.session_config_share: {assets: ["mock/"]}` to enable live ZIP downloads, `null` to disable, and omission to preserve settings. Selectors are exact asset IDs or prefixes ending in `/`; missing matches fail. Persistent links retain this setting. Share bootstrap/capabilities expose `session_config_download`; token-authorized `GET /share-api/session-config` returns the ZIP only when enabled. It includes saved session configuration, directly referenced scripts, selected assets and their metadata, and descriptive `intents.json` entries `{id,type:"session",path,assets}`. No captures, activation or Lua dependency detection.

`POST /api/imports` takes multipart `file` plus required `accepted_intent_ids` (a nonempty JSON string array). Only user-accepted intents and their dependencies are imported. It executes when conflict-free, otherwise returns `{import_id, files, sessions:[]}`; files include `path`, `status` (`new`/`same`/`conflict`), `fingerprint`, `can_rename`. `POST /api/imports/{id}/resolve` takes an array of `{path,action,fingerprint,name?}`. Actions: `keep`, `overwrite`, or scripts-only `rename` with a new script name excluding `.lua`. Resources retain original asset IDs. Recheck changed conflicts; never guess decisions. Batch failure rolls back files and new sessions. Temporary packages expire after 30 minutes; import returns new local session IDs without activating them. Both management endpoints require their own write permission (default approval).

Use `scripts/bundle-import.mjs --file bundle.zip --accepted-intent-ids '["session-123"]'`; resolve with `--import-id ID --resolutions-file choices.json`. Only submit IDs and conflict choices explicitly accepted by the user. Limits: 128 MiB compressed/uncompressed, 4096 entries; current workspace schema required.
