# ProxyCrab Backend API

## Session page packages

The optional Backend page-management methods and `/api/session-pages` resources manage ZIP websites. Session shares can select `session_pages`, serving package paths through the existing Session token. See the [Session page API and runtime contract](session-pages.md).

## Shared management contract

HTTP handlers and ordinary proxy Tauri commands call the same `ProxyCrabManager` trait and use the
same request/response DTOs. Trusted host commands such as workspace selection remain Tauri-local.
Except for raw `GET /api/agents.md`, body reads, and raw Asset downloads,
HTTP successes use:

```json
{ "ok": true, "data": {} }
```

HTTP failures use:

```json
{
  "ok": false,
  "error": {
    "code": "not_found",
    "message": "session 1 not found"
  }
}
```

Tauri commands return the data DTO directly or reject with the same `{code,message}` error.
Direct Tauri calls are trusted desktop operations and do not pass through HTTP authentication.
`ProxyCrabManager` remains unaware of credentials; the HTTP Router accepts a separate mandatory
permission-manager implementation.

The exposed operations are split into four boundaries: trusted host operations (Tauri commands or
explicit local CLI actions), permission-controlled `/api/*` proxy operations, token-scoped read-only
`/share-api/*` operations, and target-private `/ui-api/*` browser operations. Host operations include
workspace switching, full config replacement, CA regeneration, and desktop Skill path management.
Desktop Skill paths are application-data-owned and synchronize the bundled Skill at startup, on
save, and on explicit manual sync; these operations are not part of `ProxyCrabManager`. Workspace
selection has no management HTTP resource; read-only config and CA resources remain on `/api/*`.

The optional frontend `backend.host.switchWorkspace(): Promise<void>` maps to the no-argument
Tauri command `switch_workspace`. The backend opens a native directory picker and validates the
selected directory before saving its path and restarting the entire app. An empty directory
(ignoring dot-prefixed entries) is initialized; a nonempty directory requires valid
`workspace_schema.json` and `app_config.json` files with a supported schema version. An invalid,
unwritable, occupied, or unopenable workspace rejects the call and the UI shows a toast while the
current workspace stays active. Canceling or selecting the current directory, including a symlink
alias, is a no-op. Restart uses the new workspace's configuration and cold-start behavior, without
migrating old workspace data or preserving unsaved UI edits or proxy running state. The UI shows
the switch button only when this method is defined; CLI and share Backends omit it. The former
`set_workspace_for_next_start` command is removed.

## Management HTTP authentication and permissions

The management server binds `0.0.0.0:18089`. A request may omit `Authorization` only when its TCP
peer is loopback, its Host is local, and its Origin is absent or local; it then uses the workspace's
independently configurable `本机无 API Key` (`LocalLoopback`) identity. Missing connection metadata
fails closed.
An API key is accepted only through exactly one `Authorization: Bearer <key>` header. `X-API-Key`,
query-string credentials, duplicate Authorization headers, malformed schemes, and unknown or
deleted keys are rejected. A valid Bearer header always selects the Bearer identity, even on
loopback. API-key management itself is target-private and is not exposed through `/api/*`.

Each identity has one persisted permission for every HTTP method and route template:

- `allow` executes immediately;
- `approval` holds the complete original request for up to 30 seconds while the desktop asks;
- `deny` returns `403 permission_denied`.

Desktop approval supports allow or deny once, or for 5 minutes, 30 minutes, or 1 hour. A timed
decision applies to the same identity plus route action, settles matching pending requests, stays
in memory only, and disappears on restart. No decision within 30 seconds returns
`403 approval_timeout`. Closing the approval window does not cancel pending requests.

API keys and their permission tables follow the active workspace in
`http_api_permissions.json`. Full keys are shown only once; the file stores a salted SHA-256 digest
and is owner-only on Unix. A corrupt or unreadable permissions file prevents the HTTP service from
starting and never falls back to allow-all. Unknown action identifiers are removed during
normalization and reported at error level instead of blocking startup. Existing requests already
waiting for approval are not recomputed when permissions change or a key is deleted.

Public CLI UI and read-only Session assets can load through a non-loopback address, but every remote
`/api/*` request must include `Authorization`. Remote CORS
preflight is accepted only when it requests the `Authorization` header; the authenticated request
is then evaluated by the normal UI-token or API-key permission path. This preserves anonymous local
access without exposing anonymous management access remotely.

### CLI browser authentication and target capabilities

The web backend resolves its address locally as `[window.location.hostname]`, without the page
port. `GET /ui-api/local-ips` is not provided; container network interfaces are not exposed to the
browser. The desktop Tauri `list_local_ips` command still enumerates local IPv4 interfaces.

When the CLI starts its management server, it prints the actual UI access token. By default this is
a generated 256-bit, per-run `pcrab_ui_…` token. `--ui-key KEY` supplies an explicit value, with or
without `run`. It accepts nonempty visible ASCII without whitespace/control characters and does
not require a prefix. No environment variable or persisted configuration is added. Custom UIKeys
have the same authentication behavior and remain subject to a startup `--redaction-script`.
The browser landing page verifies the token through `GET /ui-api/bootstrap`, installs an HTTP
Backend in `window.proxyCrabBackend`, and then mounts the shared application. The cleartext token is
not written to the workspace; the CLI stores only a SHA-256 digest in memory.

The token protects target-private `/ui-api/*` routes for bootstrap, SSE UI changes,
regex helpers, Agent preset management, and API-key/permission management. It is also accepted
as a trusted credential for the shared `/api/*` resources so the UI remains usable even when the
ordinary local identity denies an action. These routes and this token are UI internals, not public
agent API credentials.

The CLI permission editor offers only `allow` and `deny`. Existing persisted `approval` entries are
displayed and evaluated as `deny`, and CLI updates reject `approval`. The Tauri target retains its
approval workflow. The CLI workspace path is read-only in the UI because `--workspace` selects it
at process startup.

The CLI Backend intentionally does not define a Skill path manager, and the CLI HTTP router has no
Skill-management endpoint. CLI Skill installation remains a local, explicit `install-skill`
subcommand; desktop path management remains a trusted Tauri operation. Neither can be initiated by
the browser bundle, which may be hosted remotely.

### Read-only Session sharing

`GET /api/session-shares` (default `allow`) and desktop `list_session_shares` return
`{shares:[{session_id,persistent}]}` for enabled, non-archived Session page shares. Summaries exclude
tokens, redaction bindings, and other unrelated state. The frontend reads this once alongside Session lists,
then refreshes it on share/Session lifecycle changes. A small link icon precedes shared Session
names, with temporary/persistent tooltips. Local share changes update the cache immediately;
delayed reads cannot overwrite newer changes. Failed reads preserve last known summaries.

Both trusted targets can inspect, enable, and disable one share per Session. Tauri uses
`get_session_share`, `enable_session_share`, and `disable_session_share`; HTTP clients use
permission-controlled `GET /api/session-shares/{id}`, `POST /api/session-shares`, and
`DELETE /api/session-shares/{id}`. Enable takes `session_id` and optional `session_share_config`
containing `redaction_script` and `persistent`. The frontend groups these as
`enableSessionShare(sessionId, {redactionScript, persistent})` and omits undefined fields.

Shares default to temporary. Persistent entries save their plaintext token and redaction binding in
`<workspace>/session-shares.json` and automatically restore enabled on desktop/CLI restart. Status
includes `persistent`; disabled state returns false. Mode changes keep the same token, disabling
removes the durable entry, and re-enabling generates a new token. Atomic private file replacement
precedes in-memory updates; corrupt files surface startup failures. Permanent Session deletion
cleans up its share record. See the [Skill HTTP reference](../skills/proxycrab/references/http-api.md#post-apisession-shares)
for the complete request/response contract.

Share redaction is resolved by the backend, not copied by the frontend. For a new owner-created
share, omitting `session_share_config.redaction_script` inherits the current local no-API-key binding.
Explicit `null` selects that same inheritance; `""` explicitly disables share-level redaction; a
nonempty name selects a library script. On updates, an omitted redaction field preserves the current
policy; use explicit null to switch back to local inheritance. A supplied config updates persistence
without rotating the token; an omitted config preserves an existing owner share.

API keys have stricter rules. A Key bound to a nonempty script must omit the share redaction field
and the share follows that Key's binding dynamically, including on updates. An unconfigured Key
(null/missing binding) also cannot supply the field; new shares inherit local. Only a Key whose own
binding is explicitly `""` may supply the field, including null, empty, or a script name. Violations
return HTTP 403 `share_redaction_forbidden` before modifying share state. Owner Tauri IPC, local
management requests and the trusted CLI UI may select policies normally. Ordinary route permission
checks still apply. Existing null Key bindings are not treated as explicit opt-out.

Inherited policies resolve their identity on each share request, so changing local or Key bindings
updates share reads without rotating links. A missing/deleted Key or failed identity lookup fails
closed (`redaction_failed`); it never falls back to original data. Status reports the configured
`redaction_script` and optional `redaction_identity` (a stable Key ID, never an API Key credential).
The frontend shows inheritance separately from explicit no redaction and never reads local defaults.
The startup `--redaction-script` policy still overrides all these settings.

Updates use `POST /api/session-shares` exclusively. The old
`PUT /api/session-shares/{id}/redaction` route and desktop `set_session_share_redaction` command
have been removed; persisted permissions drop that obsolete action.

Persistent share files use version 2 and retain policy references. Version 1 files remain readable:
old null share bindings migrate to explicit `""` to preserve their original unredacted behavior;
named script bindings and tokens are preserved. New inherited shares retain null policy references
across restart and resolve the current binding when read.

The browser bundle serves `/session?token=…`, plus an optional `id` query parameter that focuses the
matching record (scrolls the list to that row and opens its inline detail panel). The shared frontend
output uses `index.html` as the
application entry and `session.html` as the dedicated read-only sharing entry; both reuse the same
emitted chunks. Tauri and CLI consume this same output, while the application entry selects its
Landing from the runtime host. In Tauri, the Session entry and assets
come from the same embedded `frontendDist` as the desktop WebView through Tauri's asset resolver;
the desktop binary does not embed a second CLI bundle. Every `/share-api/*` request must carry
exactly one non-empty `token` query parameter; `Authorization` is ignored. Responses set
`Cache-Control: no-store`, and the page uses `Referrer-Policy: no-referrer`. The server derives the
Session scope on every request and overwrites any client Session ID. The surface
contains bootstrap, scoped proxy status and SSE resource changes, Session view, stateless log-ID queries, rendered log rows, detail,
body, metadata-only column/filter lists, the current Session interceptor chain, and regex/DSL validation.
`GET /share-api/session-interceptors` returns `SessionInterceptorsPayload` for the Token's Session,
ignoring any client `session_id`: ordered request/response arrays contain only `name`, optional
`display_name`, `enabled`, and `valid`. It never exposes library source; POST/PUT/DELETE are unavailable.
There is no export, interceptor-write, breakpoint, config, permission, routing, CA, bypass, or system-log route. The frontend expresses
these limits as missing optional `Backend` methods: the share Backend omits `replay`, Session-view
writes, approvals, and local-IP lookup, so the UI hides the send-request entry, replay buttons, and
editable column controls instead of offering actions the surface would reject. Column widths stay
adjustable in each viewer's own page; the overrides live only in memory and are never written back.
`AppReadonly` reuses `InterceptorPipeline`; missing write methods remove add/edit/recreate/remove,
toggle and drag interactions and action hints. Missing breakpoint reads suppress breakpoint UI.
Existing read/save methods retain frontend HAR export. Share subscriptions receive scoped
`session_interceptors` invalidations when the chain or its library scripts change. The component
then refreshes through `getSessionInterceptors`; each viewer releases its subscription when unmounted.
The Backend closes its SSE connection when the last subscriber leaves.
Disabling invalidates the token; restart invalidates only temporary shares. An archived Session
is unavailable, and restoring it preserves its enabled share. Agents may use the token on
`/share-api/*`; it is not accepted as a management credential on `/api/*`.

## HTTP changes and desktop UI synchronization

Successful manager mutations publish resource invalidations shared by HTTP and Tauri commands;
failed mutations publish nothing. Runtime proxy lifecycle and activity transitions use the same
subscription stream. Tauri subscribes independently of the management HTTP service, so desktop
updates remain available when that service cannot start. Browser clients use SSE:
`GET /ui-api/changes` retains the UI Bearer header, and `GET /share-api/changes?token=…` uses the
share token. Both send `text/event-stream` with JSON `data` frames and 15-second keepalive comments.
Each Backend instance shares one transport connection across its subscribers, including reconnect
and abort handling. The first subscriber opens it; the last unsubscribe closes it. Tauri listeners
follow the same ownership model. Components and stores subscribe directly through
`backend.subscribeChanges`; there is no central business-refresh layer or DOM event relay.
Session and proxy stores own their subscriptions, while routing and bypass reads are subscribed
only by their mounted consumers. Shared viewers therefore never refresh unsupported management resources.

Every connection starts with `all`; broadcast lag also produces `all`. Clients re-read current
state instead of replaying history, so there is no event cursor or retained change log. The existing
`subscribeChanges(handler): Promise<Unsubscribe>` interface remains unchanged. Each frontend consumer
coalesces adjacent events and refreshes only resources it owns and can read. `all` invalidates that
consumer's resources; it does not request unsupported Backend methods. Consumers still load initial
state explicitly, since Tauri subscriptions do not send an initial event. Subscriptions are released
on unmount/dispose, including when subscription setup completes after disposal. Resource changes are tagged objects: for example,
`{"resources":[{"kind":"column_scripts","names":["business/status"]},{"kind":"session_view"}]}`.
Other resources use objects such as `{"kind":"proxy"}`; `{"kind":"all"}` requests full invalidation.
The optional top-level `session_id` scopes the whole event. Coalescing unions column-script names
within each scope and preserves separate Session and global events.

Successful column-script CRUD through HTTP or Tauri publishes the same named event; failed writes
publish nothing. A table referencing a changed script invalidates its row/error/LRU caches and
rejects earlier in-flight row responses, then reloads visible rows without conditional timestamps.
Unrelated column-script changes preserve cached rows. A filter depending on a changed column
re-evaluates membership, including when that column is hidden. Column-script saves use this single
notification path rather than a separate frontend save event.

During `stopping`, it retains the final running
activity snapshot until `stopped`, so final filtering and row/detail hydration happen after drain
has persisted terminal capture state. The read-only share page receives `proxy` invalidations
only when its Session-scoped status changes, then reloads that scoped status. Changes belonging
to another Session are filtered out. Share frames also carry `session_config_download` and
`redaction_revision`, so capabilities and cached redacted content update without metadata polling.
The stream revalidates the share on events and at 15-second intervals; revoked tokens and archived
Sessions receive a named SSE `error` event before closure. `redaction_failed` invalidates cached
content while allowing later policy recovery on the same connection. Streams close on server
shutdown. The former `/share-api/proxy/changes` long-poll route has been removed.

| HTTP operation | UI resources affected | Desktop behavior |
| --- | --- | --- |
| Proxy lifecycle or active netlog/bypass transition | Proxy status | Refreshes lifecycle controls and exact activity badges |
| Session create/update/archive/restore | Active and archived Session lists | Archiving the viewed Session selects the first remaining Session |
| Archived Session delete | Archived Session list | Refreshes the archived Session window |
| `PUT /api/active-session` | Active Session and settings | Refreshes the active indicator without changing the viewed Session |
| Session share enable/disable | Target Session share state | Refreshes the matching open “链接分享” window using the Session ID published by the share service |
| Routing-script create/update/delete/selection | Routing library and selection | Refreshes the routing manager |
| Bypass batch delete/clear | Bypass table | Refreshes the bypass window |
| `PUT /api/sessions/{id}/filter` | Target Session filter and visible log set | Reloads the table only when that Session is being viewed; ID queries stay silent |
| `PUT /api/session-view` | Target Session columns | Reloads the table only when that Session is being viewed |
| Column-script create/update/delete | Column/filter choices and rendered custom columns | Refreshes script lists and the current table view |
| Filter-script create/update/delete | Filter choices and filtered results | Refreshes script lists and the current table view |
| Interceptor create/update/delete | Global interceptor library and Session chains | Refreshes the library and current pipeline |
| `PUT /api/session-interceptors` | Target Session pipeline | Refreshes the pipeline only when that Session is being viewed |
| `DELETE /api/system-logs` | System-log viewer | Clears and reloads an open log window |

If HTTP archives the viewed Session, the frontend selects the first remaining Session.

The log table separates ID membership from row rendering. On every Session switch or filter
change, it captures the newest unfiltered ID as a fixed upper bound, pages every matching ID up to
that bound, then resumes incremental unfiltered discovery from its frontend-only `max_id`. A rise
in the viewed Session's `latest_netlog_id` wakes discovery, including when all new requests have
already completed and `active_netlog` is empty. No active-Session selection is required. Polling
continues every second only for active requests, pending filter/finalization work, or failed
discovery; it stops when idle. Unchanged snapshots and changes to other Sessions do not wake it.
After successful discovery, the cursor also advances past discarded IDs to avoid repeated empty
queries. With a filter, newly discovered IDs and `active_netlog ∪ in_progress_ids` candidates are re-evaluated
through the same read-only ID endpoint; leaving `active_netlog` triggers one final filter and row
refresh. The virtual table requests row values only for the visible window plus 500 rows on each
side, in batches of 200, and retains at most 5,000 non-protected rows for the current Session.

Open script and settings windows automatically reload when clean. If they contain unsaved input,
the frontend preserves it, displays an external-change warning, and lets the user explicitly reload
instead of overwriting local edits.

## HTTP resources

The server listens on every IPv4 interface at `0.0.0.0:18089` and applies the authentication
and permission policy above. Local requests accept loopback/`localhost` Host values and local
browser origins, including `tauri://localhost`. A non-local Host or Origin requires Bearer
authorization, preventing anonymous DNS-rebinding and CSRF access while supporting the remote CLI
browser UI.

| Resource | Operations |
| --- | --- |
| `/api/agents.md` | `GET` active workspace Agent instructions as raw `text/plain` |
| `/api/config` | `GET` |
| `/api/info` | `GET` build info (`version`, `os`, `arch`, `family`) |
| `/api/proxy/status` | `GET` |
| `/api/proxy/start`, `/api/proxy/stop` | `POST` |
| `/api/sessions` | `GET` list plus nullable active Session ID, `POST` create |
| `/api/sessions/{id}` | `PUT` |
| `/api/sessions/{id}/filter` | `PUT` validate/apply `{filter,dryrun}`; save only after successful non-dryrun validation |
| `/api/sessions/{id}/archive` | `POST` inactive Session archive |
| `/api/archived-sessions` | `GET` archived metadata |
| `/api/archived-sessions/{id}/restore` | `POST` restore |
| `/api/archived-sessions/{id}` | `DELETE` permanent archived-only deletion |
| `/api/active-session` | `PUT` nullable active Session |
| `/api/session-shares` | `POST` idempotently enable a scoped read-only link (default: `approval`) |
| `/api/session-shares/{id}` | `GET` current state (default: `allow`); `DELETE` disable immediately (default: `approval`) |
| `/api/assets` | `GET` list every Asset's metadata sorted by id |
| `/api/assets/{id}` | `POST` immutable raw upload; `GET` metadata or raw bytes with `format=raw` |
| `/api/replay?session={id}` | `POST` send a fully specified request through one Session's pipeline (source `ProxyCrabRequest`) |
| `/api/logs/ids` | `POST` bounded/filterable log ID query |
| `/api/logs/views` | `POST` batch incremental table-view rendering |
| `/api/logs/{id}` | `GET` complete log detail |
| `/api/logs/{id}/body` | `GET` raw stored or streaming-decoded request/response body |
| `/api/logs/{id}/interceptors/{execution_id}/content`, `/snapshot` | `GET` one execution's executed source or entry snapshot |
| `/api/breakpoints` | `GET` active breakpoints for one Session |
| `/api/breakpoints/{id}` | `GET` live detail at the paused interceptor |
| `/api/breakpoints/{id}/body` | `GET` raw stored or streaming-decoded live body |
| `/api/breakpoints/{id}/extend`, `/release`, `/execute` | `POST` breakpoint controls |
| `/api/session-view` | `GET`, `PUT` whole-session table view |
| `/api/session-interceptors` | `GET`, `PUT` whole-session interceptor chains |
| `/api/column-scripts`, `/api/column-scripts/{name}` | script CRUD |
| `/api/filter-scripts`, `/api/filter-scripts/{name}` | global filter-script CRUD |
| `/api/routing-scripts`, `/api/routing-scripts/{name}` | global routing-script CRUD |
| `/api/routing-script-selection` | `GET`, `PUT` nullable current selection |
| `/api/interceptors`, `/api/interceptors/{kind}/{name}` | global interceptor script CRUD |
| `/api/bypass`, `/api/bypass/delete` | query/batch delete/clear transparent forwarding metadata |
| `/api/clash-subscription` | `GET` current state (default: `allow`); `PUT` enable/update selected IPv4; `DELETE` disable (both default: `approval`) |
| `/api/clash-config` | `GET` full YAML and default; `PUT` validate/write; `DELETE` reset (all default: `allow`) |
| `/api/system-logs` | `GET`, `DELETE` |

System logs accept `after_seq` and are capped at 10,000 entries.

## Clash subscription

The shared manager keeps one subscription in memory, initially disabled, plus a persistent full
Clash YAML file in the workspace. Desktop commands `get_clash_subscription`,
`enable_clash_subscription`, and `disable_clash_subscription` manage the switch; `get_clash_config`,
`save_clash_config`, and `reset_clash_config` manage the file. The CLI UI's normal management
requests operate on the same state. The frontend exposes these as the optional
`Backend.clashSubscription` and `Backend.clashConfig` APIs; the certificate window shows
“2. 代理连接” only when the subscription capability exists, and shows the editor only when the
config capability exists. The default tab “1.证书配置” contains the existing certificate controls.

`GET /api/clash-subscription` returns the usual envelope with `{"enabled":false}` or
`{"enabled":true,"server":"192.168.1.20"}`. `PUT` takes `{"server":"192.168.1.20"}`; non-IPv4,
loopback, zero-network, multicast, broadcast, and malformed addresses are rejected. The UI lists the
backend machine's non-loopback IPv4 addresses, using the selected address for both the subscription
URL and proxy server. No download token is generated, persisted, or returned. `DELETE` clears the
in-memory state. State is never persisted across application restarts. Successful HTTP
`PUT`/`DELETE` emit the `clash_subscription` change resource.

`GET /api/clash-config` returns `{"yaml":"…","default_yaml":"…"}`; it creates
`<workspace>/clash/config.yaml` from the default template when missing. `PUT` takes
`{"yaml":"…"}`, validates it, and writes it atomically. `DELETE` writes the default template back.
All three default to `allow`. The file is a complete Clash YAML and must contain both `{{server}}`
and `{{port}}`; validation checks YAML parsing (after substituting sample values), a top-level
mapping, a non-empty `proxies` list whose entries are mappings with non-empty `name` and `type`, a
non-empty `rules` list of non-empty strings, a final `MATCH,<target>` rule, both placeholders, and a
1 MiB size limit. The raw file is a template, so validation substitutes `192.0.2.1` and `8089` for
the placeholders before parsing. Invalid input returns `400 bad_request` without writing. Successful
`PUT`/`DELETE` emit the `clash_config` change resource. The file persists across restarts independently of the
subscription switch.

`GET /clash.yaml` is a separate public download route, outside management Bearer authentication.
It is available only while the subscription is enabled; otherwise it returns `404 not_found`. The
URL has no token and query parameters are ignored, so legacy `?token=…` links keep working. The
saved YAML is rendered by replacing `{{server}}` with the selected IPv4 and `{{port}}` with the
current configured proxy port; comments, formatting, and all other content are preserved. The file
is not validated at download time, so edits made outside ProxyCrab are served as-is. All download
responses use `Cache-Control: no-store` and `Referrer-Policy: no-referrer`; success uses
`application/yaml; charset=utf-8` and attachment filename `ProxyCrab.yaml`.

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
enabling or downloading the subscription; neither operation changes its lifecycle. The QR code
contains the HTTP download URL. The import button opens
`clash://install-config?url=ENCODED_HTTP_URL`. Users select the imported profile and enable system
proxy in Clash. Changing the chosen IP changes the URL host, so update the subscription URL in
Clash; changing the proxy port only requires refreshing the subscription. Re-enabling with the same
IP keeps the same URL. Revoking downloads does not remove previously imported configurations or stop
existing proxy traffic, and does not modify the persistent YAML file.

## Script display metadata

Script list/detail responses expose optional `display_name`, derived from a leading
`-- #display_name: ...` comment (see [Lua metadata rules](lua-api.md#script-display-names)).
The same field is returned on interceptor library/detail items and resolved Session interceptor
items. Historical interceptor execution and breakpoint responses derive it from the saved execution
source. An absent (or null in share responses) display name means use the original name.
This is response metadata, not an editable identity field: callers continue to send the stable
`name` / `script_name` and update `content` to change a label. Creating two scripts with the same
display name does not merge their references.

`/share-api/column-scripts` and `/share-api/filter-scripts` retain `name` and `display_name` while
returning empty `content`. Column metadata also includes a `revision` containing the SHA-256 of the
source. Shared viewers receive named column-script invalidations over SSE for source edits, label
changes, creation and deletion, even when Session columns are unchanged. The source remains hidden;
filter metadata retains its existing shape.

## Workspace Assets

Assets are immutable files shared by every Session and Lua interceptor in the active workspace.
`POST /api/assets/{id}` streams the request body into a new Asset. Send its media type in
`Content-Type`; omission stores `application/octet-stream`. A successful upload returns HTTP 201
with the normal envelope and metadata:

```json
{
  "ok": true,
  "data": {
    "id": "fixtures/example.json",
    "size": 13,
    "content_type": "application/json",
    "sha256": "...lowercase hex...",
    "created_at": 1785380000000
  }
}
```

`GET /api/assets` lists every Asset's metadata (`id`, `size`, `content_type`, `sha256`,
`created_at`) sorted by id inside the normal envelope; build trees from the `/`-separated ids.

`GET /api/assets/{id}` returns the same metadata. `GET /api/assets/{id}?format=raw` streams the
stored bytes without the JSON envelope and sets `Content-Type`, `Content-Length`,
`Content-Disposition`, and `X-ProxyCrab-Asset-SHA256`. No listing, update, or delete operation is
provided. Reusing an ID returns `409 asset_already_exists`; a file/directory hierarchy collision
returns `409 asset_path_conflict`.

IDs allow only lowercase ASCII letters, digits, `_`, `-`, `.`, and `/`. They cannot start or end with
`/`, contain `//`, or contain `.`, `..`, or `.metadata` as a complete path segment. The total limit
is 255 bytes and each segment is limited to 100 bytes. Invalid IDs return
`400 invalid_asset_id`; unsupported `format` values return `400 invalid_asset_format`; missing
Assets return `404 asset_not_found`; storage failures return `500 asset_store_failed`. Uploads are
stored below `<workspace>/assets`, with sidecar metadata below `assets/.metadata`. SHA-256 is
computed while uploading; manually changing workspace files later is outside the API contract.

## Workspace Agent instructions

The manager initializes workspace-scoped Agent presets when `agents/config.json` is absent:

```text
agents/config.json
agents/presets/full-capability.md
agents/presets/quiet-investigation.md
```

`充分使用能力` is active by default. The desktop AI menu manages, edits, deletes, activates, and
reimports presets through Tauri commands. Reimport overwrites same-name defaults without changing
the active preset. At least one preset must remain; deleting the active preset selects the next
available item.

`GET /api/agents.md` reads the active Markdown file from disk for every request and returns its raw
UTF-8 content with `Content-Type: text/plain; charset=utf-8`. It does not use the JSON success
envelope and does not trigger desktop UI synchronization.

## Network log queries

Log operations accept an optional Session. POST operations accept `session_id` in their JSON body;
detail/body operations accept `session_id` in their query string. Omitting it selects the active
Session. If no Session is active, the operation returns `409 conflict`.

### Query log IDs

`POST /api/logs/ids` accepts:

```json
{
  "session_id": 1,
  "filter": {
    "option": {
      "kind": "column",
      "column": { "kind": "uri" },
      "regex": false
    },
    "input": "example.com"
  },
  "ids": null,
  "min_id": 100,
  "max_id": 10000,
  "limit": 10000
}
```

Every field is optional. The endpoint is always read-only. Omitting `filter`, using `option: null`,
or using an empty `input` for a column filter matches all logs. Lua filter scripts always execute,
including with empty `input`. A supplied filter is evaluated only for this request and never changes
the Session's saved filter.

A column option supports `method`, `uri`, `code`, `source`, `stage`, or `{ "kind": "script", "script_name": "..." }`. With `regex: false`, built-in and custom-column output use case-sensitive contains matching. With `regex: true`, `input` uses Rust `fancy-regex` syntax and substring matching unless the pattern is anchored; inline flags such as `(?i)` control case folding. Lookaround such as `^(?!.*xxx).*$` and backreferences are supported. Invalid patterns return `400 bad_request`; matching runtime errors (including backtracking-limit errors) count as non-matches. A script option has the form `{ "kind": "script", "script_name": "..." }` and passes `input` to that global Lua filter script. Custom-column and filter-script execution errors silently count as non-matches.

`min_id` and `max_id` are exclusive (`id > min_id && id < max_id`). `ids` re-evaluates an explicit
candidate set and cannot be combined with range bounds. The default and maximum range page size,
and the maximum explicit candidate count, are 10,000.

When only `min_id` is supplied, the database scans toward newer IDs. When `max_id` or neither bound is supplied, it scans toward older IDs. Callers page in either direction by passing the relevant edge ID from their current list. Response order is intentionally unspecified:

```json
{
  "matched_ids": [9999, 9998],
  "in_progress_ids": [9999]
}
```

The arrays may overlap: matching controls display membership, while `in_progress_ids` contains only
records that are both persisted as in-progress and present in the current run's authoritative
`active_netlog`, telling clients which candidates may still change. Stale unfinished records from
an earlier proxy run are never returned there. For filtered range
queries, the server scans until it has collected `limit` matches or exhausted the bounded range;
therefore clients can paginate with the smallest returned match as the next exclusive `max_id` and
stop when a page contains fewer than `limit` matches. When an ID leaves `in_progress_ids`, clients
perform one final explicit-ID evaluation and use its final `matched_ids` membership.

### DSL query filters

Both `LogFilterOption` and saved `FilterOption` support `{ "kind": "dsl" }`, with the source in
`input`, for example `@code(ext'504') & @method(ext'POST')`. Empty/whitespace-only DSL
matches all; legacy column/named-Lua filters remain compatible. ID queries stay read-only;
`PUT /api/sessions/{id}/filter` accepts `{filter, dryrun}` and preserves columns.

See [professional-mode UI](filter-dsl.md) and [language reference](../skills/proxycrab/references/filter-dsl.md).
Unknown builtins, invalid syntax/regexes and missing script references fail validation. Failed
column computations match unquoted `error`; ordinary literals return false for those values.
NOT is ordinary Boolean negation. Regex runtime failures only make that regex atom false.
No-response Code remains `...`. Top-level `#business/filter('argument')` calls existing named Lua
filters; `#filter()` passes empty input. Parameters are one quoted string, not content conditions.
Compilation/runtime errors and non-Boolean results are false and may be negated; missing scripts
fail validation. Column/filter references with the same path remain library-scoped in configuration
exports, rename handling and deletion cleanup. DSL evaluation respects read-time redaction, including bodies.

DSL range queries extract bound SQLite predicates for builtin numeric comparisons and
supported text conditions. Code exact literals become canonical integer/NULL comparisons while
Code remains a string in the language. Exact AND subtrees can be omitted from residual evaluation;
mixed OR/NOT retains its original Rust subtree. Fully translated queries fetch only IDs/outcomes.
With redaction, URI predicates stay in Rust while other builtin columns can be pushed down.
Redaction preparation/compilation still precedes scanning when required. SQL-rejected rows do not
execute redaction or trigger its runtime failures; candidate-row failures remain fail-closed.
Explicit-ID queries keep their original path; extraction above 128 AST nodes falls back without
rejecting the query. Bounds, match limits and active nonmatching
`in_progress_ids` stay unchanged. See [SQL semantics](../skills/proxycrab/references/filter-dsl.md#sql-pushdown-and-query-performance)
and [measured query performance](dsl-query-performance.md).

Validation is part of application: Tauri `apply_filter` takes `{sessionId, request}`;
HTTP uses `PUT /api/sessions/{id}/filter`, and sharing uses token-protected
`POST /share-api/apply-filter`. Requests use `{filter:{option,input}, dryrun}`;
dryrun defaults to false. Standalone DSL/regex validation commands/routes have been removed.
All modes return `ApplyFilterResult`:

```json
{"diagnostics":[{"message":"unknown column script: missing","start":0,"end":7}],"references":[{"kind":"column","id":"missing","start":0,"end":7}],"view":null}
```

Valid input has an empty `diagnostics` array. Ranges use zero-based UTF-16 offsets with an exclusive
end; references cover custom column/filter IDs (excluding the `#` prefix). Syntax/regex errors and
missing script identities are checked without executing Lua. References parsed before the first
syntax error remain available for incomplete drafts. Transport/storage failures still use the error
envelope. `dryrun:true` never executes Lua, scans logs, persists or notifies. Non-dryrun validates
identically, then saves the Session through management/desktop entry points only if diagnostics
are empty, returning its view; otherwise `view` is null. The sharing entry point never persists
and always uses the token's Session, so application
updates only frontend state/results after successful validation/query. Failed validation/query
keeps the previous local filter and list. Column regex validation uses the same diagnostics shape.
The frontend debounces DSL dryrun by 500 ms, rejects stale replies, maps diagnostics to Monaco
markers, and completes names from existing script-list metadata. Enter cancels a pending timer
and immediately submits non-dryrun; it never waits for an earlier dryrun. `ext`/`reg`/`error`
completion is frontend-only; quoted strings and Lua parameters have no completion.
`Backend.applyFilter` presence gates the UI.

Top-level DSL comparisons support only `@id`, `@created_at`, `@updated_at` with `> >= < <= == !=`.
Values are exact non-negative u64 decimal integers; time integers are Unix milliseconds. The two
time fields also accept `timestamp'YYYY-MM-DD HH:mm:ss GMT±HH:mm'` (or double quotes), converted
to a UTC instant at `.000` milliseconds. This does not include the rest of that second; use a raw
millisecond value for finer precision. Invalid dates/offsets, negative/overflowing values and
ID-vs-timestamp comparisons fail validation. There are no string/custom-column numeric conversions,
no new FilterOption DTOs and no changes to ID-query bounds, sharing scope or Session persistence.

### Inline Lua query filters

`POST /api/logs/ids` uses query-only `LogFilter` / `LogFilterOption` types. Column and named-script
options retain their existing JSON shapes. The additional `script_content` option runs standard
filter Lua directly without saving it:

```json
{
  "session_id": 1,
  "filter": {
    "option": { "kind": "script_content", "content": "local input = ...\nreturn entry.req.uri.host == input" },
    "input": "example.com"
  },
  "min_id": 100,
  "max_id": 200
}
```

All existing `/api/logs/ids` request/response and paging behavior applies, including optional
`session_id`, explicit `ids` or exclusive range bounds, default/max `limit` 10,000, and read
redaction. Lua always executes even with empty input. `script_content` compilation/runtime errors,
instruction exhaustion, and non-boolean results fail the query with `400 bad_request`; per-record
errors include the log ID. Named `script` errors still count as non-matches.

`script_content` is also supported by `POST /share-api/logs/ids`, restricted to the authorized
Session and its effective redaction policy. It is not part of the shared `FilterOption` or
`SessionFilter` types and cannot be saved as a Session filter. Queries never
save scripts or change Session state. No separate Lua query endpoint exists.

The former named filter debug route and Tauri `debug_filter_script` command have been removed.
The script manager keeps its save-and-run UI, queries existing `getLogIds` with
`min_id=id-1` / `max_id=id+1` and a `script_content` filter, and displays membership in
`matched_ids` (`false` for a missing ID).

### Batch-render log views

`POST /api/logs/views` accepts at most 200 log items:

```json
{
  "session_id": 1,
  "logs": [
    { "id": 123, "updated_at": 1720000000000 },
    { "id": 124 }
  ],
  "view": {
    "columns": [
      { "kind": "method", "width": 50.0 },
      { "kind": "script", "width": 120.0, "script_name": "host" },
      { "kind": "script_content", "width": 160.0, "name": "path", "content": "return entry.req.uri.path" }
    ]
  }
}
```

`view` is optional and defaults to the selected Session's view. Duplicate IDs are deduplicated using the last supplied timestamp. A row is returned only when no timestamp was supplied or the stored `updated_at` is strictly greater than the supplied timestamp. IDs and response rows are unordered.

Request and response columns use query-only `LogViewColumn` entries through `LogViewInput`. Existing
column shapes are unchanged; `script_content` adds required `name`, `content`, and positive finite
`width`. It runs standard custom-column Lua without looking up or saving a library script. `name`
is a local column/error identifier; same-name columns (including saved scripts) execute their own
source independently. The response echoes the requested columns in order. Session `Column` and
saved-view types remain unchanged, and Session view writes reject inline columns.

Both `/api/logs/views` and `/share-api/logs/views` are read-only; shared queries retain the authorized
Session and effective redaction policy, including for Lua body access and errors. Inline compile or
execution errors leave only that cell empty and emit `column_script_error` with the column name,
log ID, and column index; other cells still render. Incremental timestamp behavior is unchanged.

The response columns and cells do not contain the ID column; `row.id` is separate. For saved script
columns the frontend resolves labels through the script list's `display_name` (falling back to
`name`):

```json
{
  "columns": [
    { "kind": "method", "width": 50.0 },
    { "kind": "created_at", "width": 200.0 },
    { "kind": "updated_at", "width": 200.0 }
  ],
  "rows": [
    {
      "id": 124,
      "created_at": 1720000000000,
      "updated_at": 1720000000100,
      "outcome": "success",
      "cells": ["GET", "1720000000000", "1720000000100"]
    }
  ],
  "exceptions": [
    {
      "id": 123,
      "column_index": 1,
      "code": "column_script_error",
      "message": "script execution failed"
    },
    {
      "id": 125,
      "code": "log_not_found",
      "message": "log 125 not found"
    }
  ]
}
```

`column_index` is zero-based and aligns with `columns` and `cells`. Every returned row includes its immutable capture creation time and persisted `outcome` (`in_progress`, `success`, `failed`, or `tunneled`). A custom-column error leaves that cell empty while preserving the rest of the row. A missing log has no row and no `column_index`. Unchanged logs appear in neither `rows` nor `exceptions`.

Built-in table column kinds are `method`, `uri`, `code`, `source`, `stage`, `created_at`, and
`updated_at`. The two time-column cells are decimal Unix-millisecond strings so the existing
string-cell protocol remains unchanged; the numeric `row.created_at` and `row.updated_at` fields
remain the canonical frontend values. The desktop formats them in the computer's current timezone
as `YYYY-MM-DD HH:mm:ss GMT±HH:mm`. Time columns are not legacy column-filter options; DSL supports
them through the numeric comparison syntax above.

`updated_at` is a monotonic Unix-millisecond version for the complete log. Metadata transitions and request/response body writes advance it, even when multiple updates happen in the same wall-clock millisecond.

### Frontend HAR export

The export button beside the sweep action opens a floating window. Its Export HAR button freezes
all matching list IDs and their displayed order, then reads details and bodies through existing
Backend methods (`getLog`, `fetchBody`). No HAR export or sharing HTTP endpoint exists. The shared
Session page uses the existing scoped read APIs and exports their policy-filtered data.

Entries are generated one at a time. Failed and unfinished ordinary HTTP records are retained;
missing responses have status 0 and `_proxyCrab` carries outcome/error metadata. WebSocket connection
rows and synthetic TLS CONNECT records are skipped; HTTP upgrade handshakes remain. Body read
failures (including decode and size errors) become text explaining the failure and `bodyErrors`
metadata, with warnings in the export window. Unavailable details produce a failed placeholder
entry. Empty selections produce valid HAR. Body bytes are read separately rather than reusing JSON
previews, preserving formatting. Request bodies follow Chromium's inline `FormDataToString`
conversion: try UTF-8, then map the entire body as Latin-1 if UTF-8 decoding fails, regardless of
Content-Type. The resulting string is written directly to `postData.text`, including binary and
multipart bodies; no request `_encoding` extension is emitted. Binary responses use the standard
`content.encoding: "base64"` field. As in Chromium, request text is a display representation rather
than a self-describing binary archive; use Body downloads for original bytes. Detailed timings/header
sizes are unknown (-1).

References: Chromium [request conversion](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/core/inspector/inspector_network_agent.cc)
and DevTools [HAR export](https://github.com/ChromeDevTools/devtools-frontend/blob/main/front_end/models/har/Log.ts)
and [HAR import](https://github.com/ChromeDevTools/devtools-frontend/blob/main/front_end/models/har/Importer.ts).

`saveFile({filename})` returns `FileWriter | null`; null means the desktop picker was cancelled.
The Writer offers async `append(bytes)`, `markAsFinish()`, and `markAsError()`. Desktop chunks use
binary IPC (at most 256 KiB each) and a same-directory temporary file; finish publishes the file,
error discards it. Failed writes cannot be committed. Browser writers buffer Blob parts and start
a download only on finish; this acknowledges download initiation, not completion on disk. Abort
never starts a download. No new management or share HTTP route is needed for writing.

Progress includes processed/exported/skipped records and warning counts. The window retains the
latest 1000 log lines; cancel/close abandons an unfinished export. Each Body still uses the existing
read interface (explicit 1 GiB stored-size ceiling); a single entry is buffered, and the browser
fallback buffers the final file. Export does not provide an atomic snapshot of changing captures
or pin one redaction revision across separate reads. Original content is never used as a fallback
for policy-denied reads. Exported files may contain sensitive data from the authorized read view.

### Read one complete log

`GET /api/logs/{id}?session_id=1` returns request/response metadata and bodies, error/outcome state,
plus `created_at`, `updated_at`, request `tags`, and ordered `request_interceptors` /
`response_interceptors` execution arrays. Every execution contains a unique `execution_id`,
`origin` (`saved` or `temporary`), `completed`, the historical script name, phase, zero-based
position, SHA-256 hash, `has_snapshot`, its own non-snapshot modifications, and an optional runtime
error. The exact source and the entry snapshot are not embedded: `GET
/api/logs/{id}/interceptors/{execution_id}/content` returns the UTF-8 source as `text/plain` with an
`X-ProxyCrab-Script-SHA256` header, and `GET /api/logs/{id}/interceptors/{execution_id}/snapshot`
returns the captured request/response state (`404 snapshot_not_found` when `has_snapshot` is false).
Request-line changes use `method_set` with `method` and `uri_set` with `uri`, status changes use
`status_set` with `status`, and tag changes use `tag_set` with `key` and `value`. Scripts that
executed without changes are still present.
Disabled and missing scripts are not recorded.

The persisted tag map may include `_crab_skip`, `_crab_req_speed`, `_crab_resp_speed`,
`_crab_req_timeout`, `_crab_resp_bodyframe_timeout`, `_crab_tls_insecure`, and
`_crab_upstream_http_version`. These are proxy-local controls rather than HTTP headers. For ordinary
captured HTTP/HTTPS traffic, positive ASCII decimal speed values pace final outbound body bytes per second,
and `_crab_req_timeout` overrides the 60,000 ms upstream timeout. Invalid final values are ignored
with a runtime warning. `_crab_resp_bodyframe_timeout` is a positive millisecond idle timeout from
response headers to the first upstream body frame and between later frames. The exact final value
`_crab_tls_insecure=true` disables upstream HTTPS
certificate-chain and hostname verification for that request, including Upgrade/WebSocket; other
values and HTTP requests retain normal verification behavior. Verified and insecure HTTPS
connections use separate pools. `_crab_upstream_http_version` accepts only exact `HTTP/1.1` and
`HTTP/2` values and changes only the ProxyCrab-to-upstream hop; forced HTTP/2 does not fall back to
HTTP/1.1. Invalid values warn and keep the captured request's default upstream selection. Bypass,
raw CONNECT, Upgrade/WebSocket, the local CA endpoint, and proxy-generated errors retain their
existing unpaced behavior; the upstream-version override does apply to Upgrade/WebSocket.

Log detail embeds decoded text/JSON only through 64 KiB. `captures.req_modifications` and
`resp_modifications` each store a `final_body` source: `original`, `string` with complete `content`,
or `asset` with `asset_id`. This is the complete Body constructed after interceptors and attempted
for outbound delivery, not the number of bytes delivered before a network interruption. The
`blob/` directory stores only original network request and response bodies; ProxyCrab never creates
`.modified` files.

`GET /api/logs/{id}/body?session_id=1&side=request&max_size=16777216` resolves that final source and
negotiates its response from `Accept-Encoding`. `max_size` applies to the selected stored file or
replacement size before decoding or recompressing. If the client accepts every captured content
encoding, the original bytes and encoding stack are preserved. Otherwise ProxyCrab streams one
decode pass and falls back in fixed `gzip`, `deflate`, then identity order; nonzero q weights do not
reorder that preference, while `q=0` forbids an encoding. An unlisted `identity` follows `*`, so
`*;q=0` forbids identity exactly like `identity;q=0` (RFC 9110 §12.5.3). Responses include
`Vary: Accept-Encoding`. An empty original request or response has no blob file and the endpoint
returns a successful zero-byte stream.

The default stored-file limit is 16 MiB and there is no server maximum. Transcoded and identity
responses omit decoded `Content-Length`; original responses retain the stored length. Adding
`execution_id` reads the selected `original`, `string`, or `asset` interceptor-entry snapshot Body
for that log, including Asset-backed snapshots. Active breakpoints expose the same final-body contract at
`GET /api/breakpoints/{id}/body` and include current replacements for the paused phase.

The read-only `GET /share-api/logs/{id}/body` also honors `execution_id`; all sources are resolved
within the token's Session, regardless of a supplied `session_id`. Missing snapshots return the
normal snapshot error, never the final Body. Authentication, encoding negotiation, size checks,
and raw response formats are unchanged.

The shared Body toolbar exposes download only when the Backend provides `downloadBody`. It saves
the complete HTTP-decoded bytes for the displayed log, breakpoint, or interceptor-entry snapshot,
independent of formatting, protocol parsing, preview support, or the 16 MiB/1 GiB preview limits.
Empty bodies have no download button. Known in-progress snapshots remain unavailable until captured.
Downloads disable repeat clicks and report failures; there is no progress, cancel, or batch UI.
Names prefer the captured `Content-Disposition` filename (`filename*` UTF-8 before `filename`),
sanitized to a local basename, then fall back to log/breakpoint ID, optional execution ID, side,
and a MIME-derived extension (`.bin` for unknown types).

Desktop previews use the trusted Tauri `fetch_body` command with `{target, side, maxSize}`,
without fetching configuration or calling local HTTP. The command returns decoded bytes and content
type, defaults to a 16 MiB stored-size limit, and accepts limits up to 1 GiB. Structured size errors
retain `actual_size` and `max_size`. Browser previews continue to use HTTP.

Desktop uses the trusted Tauri `download_body` command with `{target, side, filename}`. Targets
are `{kind:"log", id, sessionId}`, `{kind:"interceptor", id, sessionId, executionId}`, or
`{kind:"breakpoint", id}`. It opens the native save dialog (cancel returns `false`), streams HTTP
content decoding into a temporary file beside the destination, and replaces the destination only
after a successful write. Browser Backends retain their existing Bearer/share-token authentication,
request the existing Body endpoint with an explicit `Number.MAX_SAFE_INTEGER` stored-size ceiling,
and use `Response.blob()` plus browser download, without creating a full JavaScript ArrayBuffer.
Browser transfer must finish before the download is handed to the browser; Blob resource limits
remain browser-dependent. Preview fetches remain unchanged; small generated exports use the Writer-based `saveFile` contract described above.

### Replay a request

`POST /api/replay?session=1` sends a fully specified request through the target Session's
interceptor pipeline and outbound chain, recording it as a normal capture whose source is
`ProxyCrabRequest`. The proxy must be running (`proxy_not_running` otherwise). The response
`{ "log_id": 12 }` returns as soon as the capture is created, without waiting for the upstream
exchange. Request body: `method`, absolute `url`, ordered `headers` pairs (sent as-is, including
`content-length`), and an optional `body` of `{ "type": "text", "text", "charset": "utf8" }`,
`{ "type": "body_ref", "session_id", "log_id", "side": "request" | "response" }` (reuse a
stored capture blob body), or `{ "type": "asset", "asset_id" }` (reuse a workspace Asset).
The read-only share surface has no replay route, and the UI only offers replay entries when the
Backend implements `replay`.

## Session table views

`GET /api/session-view?session_id=1` returns:

```json
{
  "session_id": 1,
  "columns": [
    { "kind": "method", "width": 50.0 },
    { "kind": "uri", "width": 300.0 }
  ],
  "filter": {
    "option": null,
    "input": ""
  }
}
```

Session view reads return configuration only: they do not resolve or execute redaction scripts,
and contain no `redaction_revision`. This also applies to `/share-api/session-view`; normal
authentication and Session scope checks remain enforced. A missing script does not block these
configuration reads, while supported capture reads still fail closed.

`PUT /api/session-view?session_id=1` atomically replaces the complete view:

```json
{
  "columns": [
    { "kind": "method", "width": 50.0 },
    { "kind": "script", "width": 120.0, "script_name": "host" }
  ]
}
```

The ID column is not part of the view model. `PUT` changes only `columns` and preserves the Session
filter. Built-in column kinds are `method`, `uri`, `code`, `source`, `stage`, `created_at`, and
`updated_at`. Column widths must be positive. A new/updated view cannot reference a missing global
column script. Deleting a referenced script removes matching table columns and resets filters that
reference it. Script names cannot be changed.

`PUT /api/sessions/1/filter` independently saves only the Session filter and preserves columns:

```json
{ "filter": { "option": { "kind": "column", "column": { "kind": "uri" }, "regex": false }, "input": "/api" }, "dryrun": false }
```

New Sessions default to the fixed built-in method, URI, status-code, and source columns plus an
empty filter. `POST /api/sessions` also accepts optional `view` (same shape as the Session view:
`columns` plus `filter`) and `interceptors` (Session interceptor chains preset by name, without
validating that the referenced interceptors exist). Creation never changes the active Session.
Make it active with `PUT /api/active-session`, or return its ID from the routing script to capture
into it without changing the active Session.

Inactive Sessions can be archived while the proxy runs with
`POST /api/sessions/{id}/archive`. The whole directory moves to `sessions_archived/<id>`; archived
Sessions disappear from all existing Session, log, view, interceptor, and export APIs. Archiving
blocks new capture admission for the target Session, disconnects its HTTP/CONNECT/HTTPS/Upgrade/
WebSocket connections and replay tasks, releases its breakpoints, and waits for task finalization
and existing storage reads before moving the directory. Unfinished records are finalized through
the existing `proxy_shutdown` path. Other independent connections and the active Session selection
are preserved; a shared downstream socket that has carried multiple Sessions closes as one socket.
Only the active Session still returns `409 session_in_use`; in-progress requests no longer reject
archive. `GET /api/archived-sessions`
lists metadata only, `POST /api/archived-sessions/{id}/restore` moves it back without activating
it, and `DELETE /api/archived-sessions/{id}` permanently removes it. Permanent deletion therefore
requires archiving the Session first.

The UI Sweep action is available for active and inactive Sessions when the required backend
methods exist. It copies name, description, columns, filter, and interceptor chains to a new
Session, archives the original, and displays the new Session. Only sweeping the active Session
changes the active selection to the copy; sweeping an inactive Session leaves the copy inactive
and preserves another active Session or the absence of one. Confirmation text reflects this.

## Global filter scripts

Filter scripts are stored globally under `scripts/filter`. CRUD follows the same `ScriptRequest` and `UpdateScriptRequest` shapes as custom-column scripts:

```text
GET    /api/filter-scripts
POST   /api/filter-scripts
GET    /api/filter-scripts/{name}
PUT    /api/filter-scripts/{name}
DELETE /api/filter-scripts/{name}
```

Updates replace only script content. Deleting a referenced filter script, or deleting a
custom-column script used as a filter target, resets those Session filters to no selection.

## Routing scripts and active Session

`AppConfig.routing_script_name` stores an optional selected routing script. CRUD lives under
`/api/routing-scripts`; `PUT /api/routing-script-selection` accepts `{"name":"route"}` or
`{"name":null}`. There is no rename or debug endpoint.

For direct HTTP, routing runs per request. For HTTPS, it runs once on CONNECT and pins the selected
Session for the whole tunnel. Lua returns `true` to capture into the current active Session and
`false` or `nil` to bypass. If `true` is returned while no Session is active, the request bypasses.
A positive Lua integer Session ID instead captures directly into that non-archived Session, using
its interceptors without changing the active Session, even when none is active. Routing scripts
can call `get_sessions()` for a per-execution snapshot of the current workspace's non-archived
Sessions, with `id`, `name`, nullable `description` (Lua nil), and boolean `active` fields.
Nonexistent or archived IDs, non-positive integers, floats, strings, other invalid returns, and
runtime errors emit a system warning and bypass. With no selected script, the active Session
captures all traffic; with no active Session, traffic bypasses.

`GET /api/sessions` returns `{"sessions":[...],"active_session_id":1}`, with non-archived
`SessionMetadata` entries under `sessions`. When no Session is active, `active_session_id` is `null`;
an empty workspace returns `{"sessions":[],"active_session_id":null}`. This object replaces the
former array response, and `GET /api/active-session` has been removed. The Tauri `list_sessions`
command uses the same payload; there is no separate `get_active_session` command. The Skill's
`session-list.mjs` keeps this structure and adds configured `columns` to each Session.

`PUT /api/active-session` accepts and returns `{"session_id":1}` or `{"session_id":null}`,
validates non-null IDs, and is allowed while the proxy runs. `AppConfig.active_session_id`
is also read through `GET /api/config`. An actual
active-Session change closes every
established HTTP connection, CONNECT/MITM tunnel, Upgrade/WebSocket, transparent tunnel, and
upstream pool before the call returns while leaving the listener running. Changing routing
selection, changing selected routing content, or deleting the selected rule uses the same reset;
identical values and unselected routing-script edits do not.

## Session interceptors

Interceptor Lua files are global and separated into request and response libraries.
`GET /api/interceptors?kind=request` (or `response`) returns the scripts and the number of Sessions
referencing each script. CRUD under `/api/interceptors/{kind}/{name}` changes this global library.
Updates replace only content. Application-driven deletion removes every Session reference; a file
removed directly from disk leaves its references in a missing state.

`GET /api/session-interceptors?session_id=1` returns:

```json
{
  "session_id": 1,
  "request": [
    { "name": "set-env", "enabled": true, "valid": true }
  ],
  "response": [
    { "name": "missing-script", "enabled": true, "valid": false }
  ]
}
```

`PUT /api/session-interceptors?session_id=1` atomically replaces both chains:

```json
{
  "request": [
    { "name": "set-env", "enabled": true }
  ],
  "response": []
}
```

Each side may contain at most 12 unique names. The API rejects duplicates and oversized chains with `bad_request`. Missing names are accepted so references remain editable if files are changed outside the application.

New Sessions start with empty chains. At the beginning of every routed request, the proxy pins the
selected Session and snapshots the name and exact UTF-8 content of every enabled, present script.
The response stage uses the same snapshot even if the Session, chain, or source files change in the
meantime. Missing and disabled nodes are skipped.

Executed content is stored in the Session capture database by lowercase SHA-256.
`interceptor_script_contents` stores one copy of each unique source, while
`capture_interceptor_runs` links captures to ordered executions and per-script modifications. An
execution that changes Method, URI, Status, Headers, or Body starts its modifications with a full
entry snapshot. Request snapshots contain Method, URI, Version, Headers, and Body; response
snapshots contain Status, Version, Headers, and Body. Tags and the response script's read-only
request are excluded. Snapshot Body sources are `original`, complete `string`, or `asset_id`.
Executions with no modifications or only Tag changes do not store a snapshot. Log detail omits that
snapshot entry and the HTTP API exposes it only through the dedicated snapshot endpoint.

## Active interceptor breakpoints

`GET /api/breakpoints?session_id=1&phase=request&interceptor_name=set-env` lists only active,
in-memory breakpoints for the selected Session; `phase` and `interceptor_name` are optional.
`GET /api/breakpoints/{id}` returns `{ "breakpoint": ..., "log": ... }`, where `log` is overlaid
with the current live headers, body replacement, and tags at the paused point.

Controls are:

- `POST /api/breakpoints/{id}/extend` with `{ "timeout_ms": 60000 }`; cumulative requested wait is
  silently clipped to 1,800,000 ms.
- `POST /api/breakpoints/{id}/execute` with `{ "content": "..." }`; applies mutations, stores one
  independent temporary execution, and keeps the breakpoint paused even when Lua reports an error.
- `POST /api/breakpoints/{id}/release`; resumes saved-script execution after `breakpoint()`.

Breakpoints automatically release when their deadline expires. They are process-local and are not
restored after restart.

## Capture lifecycle

While the listener is running, `GET /api/proxy/status` includes the runtime-authoritative activity
snapshot:

```json
{
  "status": "running",
  "host": "0.0.0.0",
  "port": 8089,
  "started_at": 1785380000000,
  "active_netlog": { "1786333525006": [1, 2, 3, 4, 5] },
  "latest_netlog_id": { "1786333525006": 8 },
  "active_bypass_count": 2
}
```

`active_netlog` keys are Session IDs and its values are exact active capture IDs. This map is the
only source for deciding whether a persisted netlog row is currently active; `outcome` remains the
persisted result and `stage` remains its execution/failure phase. A share-token status response
retains only the authorized Session key in both maps and omits `active_bypass_count`. Its proxy
revision includes `latest_netlog_id`, so completed short requests still produce share SSE invalidations.

`latest_netlog_id` maps Session IDs to the maximum successfully registered capture ID observed by
this application process. It reuses the persisted, per-Session SQLite AUTOINCREMENT ID; there is
no separate version counter. The map updates after capture insertion succeeds and before its
activity notification. Concurrent registration uses the maximum, so delayed lower IDs cannot
roll it back. Completion, failure, body updates, discard, and proxy stop/start do not reset it.
The map is in memory, does not query storage on status reads, and starts empty in a new process.
Missing Session keys mean no capture has been registered for that Session in this process;
clients load existing history on Session entry. This field signals new records, never activity.

A routed HTTP request is inserted into its selected Session database before it is forwarded. The
Session is pinned for the entire request/response lifecycle even if the active Session changes.

Capture outcomes are:

- `in_progress`
- `success`
- `failed`
- `tunneled`

Errors contain a stable `kind`, an execution `stage`, and the underlying message. A provisional `CONNECT` row is inserted before the proxy acknowledges the tunnel, so even an idle connection is represented. TLS failures update that row. After a successful TLS handshake, the row is retained and finalized as `success` at stage `tls_mitm` with an HTTP 200 response; decrypted requests are stored as additional captures.

If the initial database insert fails, traffic is not forwarded. Starting or stopping the proxy does not rewrite persisted outcomes. When the proxy stops it stops accepting immediately and waits up to five seconds; a connection generation that must be drained or aborted still marks only its own unfinished rows with `proxy_shutdown`.

Request and response interceptors run once at their respective header boundary. Body getters may
wait for the original body to finish downloading and being captured, after which the unmodified
body is replayed from disk. Without a getter, original request and response bodies continue
streaming directly to append-only capture files without an application-level size limit.
Replacement strings are sent from memory and immutable Assets are streamed from disk while any
unused raw body drains independently. Lua `as_bytes()` exposes editable views over immutable
files/memory, including files above 16 MiB. View edits stay local until explicitly submitted.
`replace_with_bytes` streams the snapshot into a generated `lua-bytes/<sha256>.bin` Asset and
uses the existing Asset Body source and `body_replace_asset` history. Binary read-time redaction
uses temporary files rather than persistent workspace resources. Capture-storage failures are recorded without interrupting
the business transfer when possible. The proxy accepts at most 256 client connections.

`_crab_resp_bodyframe_timeout` optionally bounds idle time before each upstream response-body frame.
For an unmodified response, expiry terminates the downstream stream and fails the capture. If a
replacement response is already being returned, raw-body timeout/read/storage failures only leave
diagnostic error metadata; the replacement response and successful capture outcome are retained.

Capture/bypass storage queries and management-side Lua evaluations run outside Tokio worker
threads and share an eight-task concurrency limit. Additional heavy management operations wait for
a permit. Each opened capture or bypass store reuses one configured SQLite connection across its
clones and serializes access to it. Session capture databases retain SQLite WAL as their persisted
journal format.

Within one log-ID or log-view query, each referenced filter or custom-column script is compiled
once and reuses one Lua VM. Every capture evaluation still receives a fresh sandbox environment,
instruction budget, and JSON warning count, so globals and standard-library table changes do not
carry between rows or scripts.
Filter and custom-column scripts can lazily read the effective persisted request/response body via
the read-only `entry.req.body` and `entry.resp.body` getters. Decoded bytes are cached per capture
within the query, while bodies on `in_progress` captures remain unavailable to prevent matches on
partial files. See `lua-api.md` for text, encoding, and size-limit semantics.

Bypassed metadata is persisted in `<workspace>/bypass.db` without headers or bodies. Each row stores
timestamps, source, method, URI, version, routing reason, outcome, optional HTTP status/error, and
nullable upload/download byte counts. `GET /api/bypass` pages newest first;
`POST /api/bypass/delete` deletes the supplied `ids` (including a one-element array), and
`DELETE /api/bypass` clears deletable records. A current-run `in_progress` entry cannot be deleted. An
`in_progress` entry is stale and deletable when the proxy is not running or its `created_at` is
earlier than the current `ProxyStatus.running.started_at`. Opening the database and starting or
stopping the proxy do not rewrite its outcome; generation-scoped forced draining can still mark
that generation's unfinished rows with `proxy_shutdown`.

## Workspace and CA

The workspace is locked exclusively for the process lifetime. Routing selection, active Session,
and proxy/API addresses are stored in workspace configuration. Each Session stores metadata,
its table view and filter in `sessions/<id>/view.json`, and interceptor chains in
`sessions/<id>/interceptors.json`. Archived Session directories live under
`sessions_archived/<id>` and are not opened by normal Session APIs.
The root `workspace_schema.json` is the version label for the whole workspace. Workspace open runs
the centralized, ordered migration chain before any stores are used and atomically advances the
label after each successful version. Every migration function documents that version's storage
model changes; newer unsupported labels are rejected instead of being opened.
Schema v2 changes Session capture databases from rollback journals to WAL without changing their
logical tables or blob layout. Schema v3 removes legacy header-only execution snapshots and
`body_replace_file`, records final Body sources in the capture rows, and imports every legacy
`.modified` file into `assets/mig/<session-id>/`. The original filename is preferred as the Asset
ID; collisions append `-1`, `-2`, and so on until creation succeeds. The database reference is
written before the old file is deleted, and a failed Session migration does not advance the
workspace version.
An active ID that references a missing Session is cleared and persisted when the workspace opens.

Each workspace has an independent generated CA. Missing or corrupt CA files are regenerated with a warning, the per-host certificate cache is bounded, and the CA private key is restricted to owner-only permissions on macOS/Unix. Regeneration is serialized with proxy start/stop and rejected while the proxy is running.
`GET /ca.crt` on the management HTTP service returns the current public CA certificate as raw PEM,
with `Content-Type: application/x-x509-ca-cert`, download filename `proxycrab-ca.crt`, and
`Cache-Control: no-store`. It requires no Bearer key, token, running proxy, or active Session, and
never returns the private key. Regenerating the CA changes the downloaded certificate at the same
URL.
The certificate window shares one non-loopback IPv4 selector across its certificate and Clash
tabs; the Clash tab's lower half edits the complete YAML. Both URLs and QR codes use that address
and the management service port. An unavailable service or
IP suppresses the download links. The old virtual-host download implementation has been removed
from the proxy, including plain HTTP, MITM HTTP/1 and HTTP/2, and interceptor-rewritten requests.
Requests to the old URL now follow ordinary routing and capture rules.

## System logs

The unified in-memory ring stores only:

- `seq`
- `timestamp`
- `level`
- `message`

Entries are not persisted and are consumed through incremental polling.

## Redaction library and bindings

The desktop and CLI owner UI expose a global redaction script library and one script selector for
each local identity/API key, Session share. Normal capture and forwarding are unaffected.
In Settings > 管理接口, a redaction icon to the left of an endpoint’s permission controls marks
support for identity-bound redaction. It is always shown for supported endpoints, even when no
script is bound; it does not indicate that redaction is currently active.
The UI’s impact groups are explicitly configured display metadata, independent of HTTP method
and default permission. Actions without display metadata appear in 其他; grouping never changes
authorization.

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
redaction-supported reads marked in the permissions UI and to Session share reads; it does not
expand the redaction data contract below or change capture/forwarding.

In this mode, all five library operations above reject authorized calls with HTTP 403,
`redaction_management_disabled`, and message `脱敏接口管理功能已禁用`. Normal authentication and
permission checks still apply. The frontend is unchanged and displays the backend error. Binding
or clearing an identity/share cannot disable or replace the startup policy; selecting a named
library script also fails its library validation while management is disabled. Do not retry with
another identity or treat this error as an upsert conflict. Without the flag, existing behavior is
unchanged.

`POST /api/session-shares` accepts redaction and persistence together in `session_share_config`,
including updates to enabled shares without rotating tokens. Share-state responses include
nullable `redaction_script`.
Owner-only CLI `PUT /ui-api/permissions/identities/{id}/redaction` accepts the same binding object;
the desktop command is `set_http_identity_redaction`. Identity permission reads include the binding,
and permission-table updates preserve it. Without a startup redaction script, the CLI UI access
token and ordinary Tauri IPC reads are unbound. Desktop Body previews (`fetch_body`) and native
downloads (`download_body`) use trusted Tauri IPC and do not use the local HTTP identity binding.

Redaction applies to log details, body reads, snapshot details/bodies, URL/custom-column view cells,
URI/custom filters, filter debugging, breakpoint details/bodies/summary URLs, bypass URLs. Frontend HAR uses those same authorized reads.
It does not sanitize interceptor modification history, script source, tags, system logs or Asset
raw downloads. Column output is not post-processed; column scripts receive sanitized inputs.

Every supported data read resolves a script version. Missing/failed bound scripts return HTTP 500
`redaction_failed` with a fixed message; script-controlled errors are not included. Body execution
is lazy and failures are propagated even if a downstream column/filter catches the body error.
HTTP read-time redaction skips request and response bodies while capture outcome is `in_progress`,
including snapshot and breakpoint reads. Both Lua body states remain `unloaded` and body objects
are nil; URI/header redaction still executes. Details return `BodyPayload::Empty`, and standalone
Body reads use the existing body-unavailable error. Reads after completion resume normal decoding
and redaction, including failures for corrupt final bodies or broken scripts. Unbound reads and
complete WebSocket message redaction are unchanged. No Lua outcome field or per-side completion
state is added.
Bound log-view requests re-render requested rows even when `updated_at` is unchanged. Share
bootstrap returns top-level `redaction_revision` (the resolved script content hash, or null when
unbound); SSE carries the same metadata independently of Session configuration. Share clients
invalidate membership, rows and open detail/body views when it changes. Frontend HAR reads resolve
policies independently per request and replace failed reads with diagnostics; they never retry
with original data.

See the Lua reference's **Read-time redaction scripts** section for the three-state context contract.

### Browser secure-context limits

The CLI web UI can open independent request windows on remote HTTP origins; their IDs are
page-local counters. JWT decoding works on HTTP, but JWT signature verification uses
`crypto.subtle` and requires a secure context (HTTPS or trusted localhost). Copy buttons have a
legacy `execCommand` fallback. Monaco also has UUID/copy fallbacks; its context-menu paste remains
browser-dependent, and its optional WebGPU renderer is disabled by default. Body/file downloads
use Blob/object URLs rather than secure-context file pickers. These browser restrictions do not
change management API permissions or the server-side replay endpoint.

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
  cannot escape the share. Desktop methods call the same manager implementation.

The request body file stores C2S and response body file S2C. These are internal containers,
not HTTP response bodies: generic body reads are rejected, detail payloads are empty, and
WebSocket connection rows are excluded from HAR. Handshake HAR entries remain eligible.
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

Internal format v1: eight-byte magic `PCWS\x01\0\0\0`, followed by little-endian u32 message ID,
u32 record length, u32 metadata length, UTF-8 JSON metadata, and payload bytes.
`record_length = 4 + metadata_length + payload_length`; total record bytes are `8 + record_length`.
Readers only publish complete records; incomplete tails do not become empty messages. No length backfill.

The dedicated WebSocket UI uses a compact 84px Canvas waterfall (85px including border) with two directional lanes,
viewport-sized high-DPI rendering, Command/Ctrl + wheel pointer-anchored horizontal zoom,
scroll, and message selection. The time row uses adaptive, evenly spaced 1/2/5 time ticks with short vertical marks on its bottom divider;
compact icon toolbars replace text buttons, without a zoom slider, scale ruler, or reserved scrollbar space. Handshake/connection
IDs remain available in the API. WS details show source and direct-trigger links (including across
lanes), generating/dropping callback invocation IDs, send ordinal, delivery failures and callback
errors. Connection source buttons and callback links open the historical handshake script snapshot
through the existing content API; these controls require the corresponding backend capability.
Canvas fill/border is green for original messages and blue for generated messages. Dropped messages
have gray fill and unsent/failed messages red fill; borders always retain origin color, including
when selected. Selection increases border thickness.

Binary message bodies and HTTP Body types without a specialized preview use the shared Canvas
HexViewer. It renders all loaded bytes, with width-adaptive four-byte groups, optional ASCII,
synchronized byte selection, and Canvas menus/scrollbars. The selection menu copies grouped,
byte-separated, compact Hex, or the displayed ASCII string (nonprintable bytes become dots).
WebSocket text messages use read-only Monaco, with JSON highlighting for valid JSON and the
existing formatting toggle; other content uses plain-text mode. The 64 KiB text-preview cap
remains. Toolbar copy/download preserve the complete original message; API read limits are unchanged.

Connection metadata and icon actions share one toolbar. Per-direction message counts appear
as a second, smaller line in the left C→S/S→C legends; direction labels align with Canvas bars.

WebSocket messages refresh automatically while the connection is active; there are no manual
follow/refresh buttons. At full extent (no horizontal overflow), incoming data keeps the timeline
fitted. Zoomed views keep their scale and scroll position; each lane shows a right-edge pill for
unseen new messages. Clicking it reveals that direction’s newest message and clears its unread
count without changing zoom. Returning to full extent resumes continuous fitting.

Zoom is absolute: 1× means 100 CSS pixels per second, capped at 64× (6.4 px/ms,
100px = 15.625ms), independent of the captured time range. Full-extent fitting also respects
this cap; a short capture may leave unused space to the right.


## Session configuration ZIPs and intent imports

Share configuration accepts `session_share_config.session_config_share: {assets: ["mock/"]}` to enable live ZIP downloads, `null` to disable, and omission to preserve settings. Selectors are exact asset IDs or prefixes ending in `/`; missing matches fail. Persistent links retain this setting. Share bootstrap/capabilities expose `session_config_download`; token-authorized `GET /share-api/session-config` returns the ZIP only when enabled. It includes saved session configuration, directly referenced scripts, selected assets and their metadata, and descriptive `intents.json` entries `{id,type:"session",path,assets}`. No captures, activation or Lua dependency detection.

`POST /api/imports` takes multipart `file` plus required `accepted_intent_ids` (a nonempty JSON string array). Only user-accepted intents and their dependencies are imported. It executes when conflict-free, otherwise returns `{import_id, files, sessions:[]}`; files include `path`, `status` (`new`/`same`/`conflict`), `fingerprint`, `can_rename`. `POST /api/imports/{id}/resolve` takes an array of `{path,action,fingerprint,name?}`. Actions: `keep`, `overwrite`, or scripts-only `rename` with a new script name excluding `.lua`. Resources retain original asset IDs. Recheck changed conflicts; never guess decisions. Batch failure rolls back files and new sessions. Temporary packages expire after 30 minutes; import returns new local session IDs without activating them. Both management endpoints require their own write permission (default approval).

Use `scripts/bundle-import.mjs --file bundle.zip --accepted-intent-ids '["session-123"]'`; resolve with `--import-id ID --resolutions-file choices.json`. Only submit IDs and conflict choices explicitly accepted by the user. Limits: 128 MiB compressed/uncompressed, 4096 entries; current workspace schema required.
