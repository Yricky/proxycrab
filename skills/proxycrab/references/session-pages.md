# Session pages

This reference defines page packaging and runtime integration. [Backend](session-page-backend.d.ts)
defines method signatures; [HTTP API](http-api.md#session-page-packages) defines management and
sharing requests.

## Page runtime

Build a normal webpage. At runtime, use this native module import:

```html
<!doctype html>
<html>
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"></head>
<body>
  <h1>Session</h1><pre id="results"></pre>
  <script type="module">
    import { backend } from "./init.js";
    const { sessions: [session] } = await backend.listSessions();
    document.querySelector("h1").textContent = session.name;
    const { matched_ids } = await backend.getLogIds({ session_id: session.id, limit: 50 });
    const logs = await Promise.all(matched_ids.map(id => backend.getLog(session.id, id)));
    document.querySelector("#results").textContent = JSON.stringify(logs, null, 2);
  </script>
</body>
</html>
```

`init.js` belongs to ProxyCrab: do not include it in the ZIP. Its export is ready after normal ES module initialization. No API URLs, token handling, npm SDK, global lookup, callback, or initialization function is needed. For an external module under `assets/`, import `../init.js`. Preserve that runtime import when using a bundler; the simplest package is plain HTML and native modules. Use relative asset URLs and hash routing. Content is rendered through DOM text APIs; treat captured traffic as untrusted data.

## Package format

The package root must also contain `manifest.json`:

```json
{"version":1,"id":"request-summary","name":"Request summary","description":"Recent requests","backend_version":1}
```

ID: 1–100 lowercase ASCII letters, digits, `-`, or `_`. Name: nonblank, up to 256 UTF-8 bytes. Description is optional. ZIP the **contents**, not their parent directory. Limits: 128 MiB compressed and expanded, 4096 entries. Unsafe paths, symlinks, duplicates, unsupported versions, non-UTF-8 index HTML, and a packaged root `init.js` are rejected. Same-ID replacement must be explicitly accepted.

## Backend integration

The exported [Backend declaration](session-page-backend.d.ts) is generated from application types. It uses the application's method names and signatures. Shared read methods are present; other capabilities are optional and generally absent. Test method presence before displaying an optional feature. `listSessions()` contains only the selected Session. `getLogIds` / `getLogViews` are stateless; pass the selected Session ID for consistency. The server enforces scope regardless of supplied IDs. Script lists contain names/display labels with empty source. Reads apply the effective redaction policy.

Common methods:

- `getLogIds`, `getLogViews`, `getLog`: capture reads. Payloads and pagination follow the [capture contract](http-api.md#capture-logs).
- `fetchBody`: uses the declaration's `BodyTarget`, `BodySide`, and `LoadedBody`; underlying selection and limits follow the [Body contract](http-api.md#get-apilogsidbodysession_id3siderequestmax_size16777216).
- `getWebSocketMessages`, `fetchWebSocketMessageBody`: optional captured-message reads; see the [message contract](http-api.md#websocket-message-capture).
- `getSessionView`, `getSessionInterceptors`: current read-only configuration.
- `subscribeChanges`: each Backend instance shares one underlying connection across subscribers; the first subscriber opens it and the last unsubscribe closes it. Components and stores subscribe directly and release their subscription on disposal; if setup resolves after disposal, unsubscribe immediately. Read initial state explicitly (Tauri does not emit an initial event). Change payloads are typed by the Backend declaration and scoped as described in the [share contract](http-api.md#session-share-read-api). Named column changes invalidate only affected cells and filters; full refreshes reload only supported APIs. Reconnection or broadcast overflow requires full resynchronization. Share streams update capabilities and redaction state without polling script metadata. This is **not** a captured-log stream: poll captures separately when needed, avoid overlapping polls, and clear timers on disposal.
- `saveFile({filename})`: append bytes to the returned writer, then `markAsFinish()`; use `markAsError()` on failure. Downloads remain browser managed.

## Management and sharing

```bash
node <skill-dir>/scripts/session-page-import.mjs --file page.zip
# Only after acceptance of replacing the same package ID:
node <skill-dir>/scripts/session-page-import.mjs --file page.zip --replace true
```

Follow the normal management instruction workflow before import. For owner operations and page
selection in a share, use the [HTTP page-package contract](http-api.md#session-page-packages).
The page uses the sharing entry point; resources remain package-scoped and authorization is
rechecked after revocation.

The desktop and CLI owner UI expose Assets → Session pages for package details and import/export/delete. To run a page, include it in a Session share and open its sharing link. Never infer the Session from resource cookies: Backend stays bound to the entry's own sharing token.
