<div align="center">

# <img src="src-tauri/icons/128x128.png" alt="" width="40" align="center"> ProxyCrab

**An open-source network debugging workspace for developers and AI agents**

[![Release](https://img.shields.io/github/v/release/Yricky/proxycrab)](https://github.com/Yricky/proxycrab/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Yricky/proxycrab/total)](https://github.com/Yricky/proxycrab/releases)
[![License](https://img.shields.io/github/license/Yricky/proxycrab)](LICENSE)

[Download](https://github.com/Yricky/proxycrab/releases/latest) · [Setup](#quick-start) · [Agents](#connect-an-agent) · [Lua&nbsp;API](docs/lua-api.md) · [HTTP&nbsp;API](docs/backend-api.md)

English · [简体中文](README.md)

</div>

ProxyCrab is a free HTTP/HTTPS debugging proxy built in Rust. Use the desktop app or manage the CLI from a browser. You can capture and share traffic entirely within your own network.

- **Customize your view** with columns and filters for order IDs, error codes or trace IDs.
- **Work with an agent** to inspect requests and set up mocks, then check the results in the app.
- **Trace each change** through the Lua code that ran, its edits and pre-interceptor snapshots.
- **Share a live session** through a read-only link and let teammates reuse scripts and settings.

[![ProxyCrab overview showing custom columns, filtered requests, and side-by-side detail panels](docs/images/overview-en.png)](docs/images/overview-en.png)

## Quick start

### Download and install

[Get the desktop app or CLI from GitHub Releases](https://github.com/Yricky/proxycrab/releases/latest). Choose the file for your OS and processor.

| OS | Architecture | Desktop app | CLI |
| --- | --- | --- | --- |
| macOS | Apple Silicon (ARM64), Intel (x64) | DMG | `.tar.gz` |
| Windows | x64, ARM64 | EXE, also MSI on x64 | `.zip` |
| Linux | x64, ARM64 | AppImage | `.tar.gz` |

### Desktop app

1. Create a session. The UI activates the first session automatically; if you have several, right-click the one you want and choose **Set active**.
2. Start the proxy from the toolbar. The desktop app leaves it off at launch. The default proxy port is `8089`.
3. Point your device or app’s HTTP/HTTPS proxy at the machine running ProxyCrab and its proxy port. With Clash, choose a local IP under **Connect → Proxy connection**, enable the subscription and import it.
4. To capture HTTPS, download the CA under **Connect → Certificate setup**, then install and trust it on the device. Clients that pin certificates may block capture.
5. Send a request and check the active session. With no active session, traffic is forwarded directly by default. [Lua routing rules](docs/lua-api.md#routing-scripts) can change this behavior.

### CLI and browser UI

Run this command locally or on a remote machine to start the proxy and its embedded management UI:

```bash
proxycrab-cli run --workspace /path/to/workspace
```

Open the management URL printed in the terminal and enter the access token for this run. On first use, create and activate a session in the browser, then follow the desktop steps to connect your device.

The proxy defaults to port `8089`. The UI and HTTP API share port `18089`. Override them with `--proxy-port` and `--api-port`. The default HTTP connection is unencrypted. For remote access, use SSH port forwarding or a reverse proxy with authentication and TLS.

### Connect an agent

On the desktop app, open **AI → Manage skills**, select the parent directory your agent uses for skills and sync. If you use the CLI, run this command on the machine hosting your agent:

```bash
proxycrab-cli install-skill --parent ~/.agents/skills
```

The bundled scripts require Node.js 18 or later. Give the agent the session name or ID, especially if the session you’re viewing differs from the active one. For a read-only investigation, you can also provide a session share link directly.

Use **AI → AGENTS.md presets** to guide agent behavior and **System → Settings → Management API** to configure permissions. Desktop supports allow, deny and manual approval. The CLI supports allow and deny. Use an API key for remote management and the browser access token to sign in to the UI.

[ProxyCrab Skill](skills/proxycrab/SKILL.md) · [Connection and authentication](skills/proxycrab/references/http-api.md#connection-authentication-and-envelopes)

## Features

### Custom views and filtering

When HTTP 200 wraps application-level errors or you need to track traffic by domain fields, promote those fields directly into table columns and filters:

- **One-click custom columns**: Right-click any field in request/response JSON, query parameters, or headers and choose **Add as custom column**. ProxyCrab generates and reuses a Lua column script automatically (and shows a diff before overwriting if the script has changed).
- **Composable filters**: Right-click a cell to match, exclude, or combine with the current filter using AND/OR. ID and timestamp columns support range filters, and **Professional mode** accepts filter DSL expressions.
- **Custom detail layouts**: Configure detail tabs to place extracted fields and raw bodies side by side.

Each session saves its own columns and filter. The detail layout stays on the current client.

![Add as custom column in the context menu for a JSON response field](docs/images/custom-columns-en.png)

<details>
<summary>Define a column in Lua and combine filters with the DSL</summary>

Under **Assets → Custom columns**, create a column script (for example `shop/code`) that returns an application code from the response body:

```lua
local data = entry.resp and entry.resp.body:as_json()
return data and data.code or nil
```

Switch to **Professional mode**, enter the expression below and press Enter. The built-in `@code` column matches the HTTP status and `shop/code` matches the extracted application code:

```text
@code(ext'200') & shop/code(ext'STOCK_INSUFFICIENT')
```

[Filter DSL](skills/proxycrab/references/filter-dsl.md) · [Custom column API](docs/lua-api.md#custom-columns)

</details>

### Debug with an AI agent

Once you [connect the Skill](#connect-an-agent), an external agent can read captures, configure rules and sync columns and filters to the UI through the management HTTP API. The Skill is optional for everyday capture.

> Example prompt: In the Checkout session, add columns for the order ID, result code and message. Find HTTP 200 responses where the result isn’t OK, then narrow the list to orders with insufficient stock and report the request IDs.

![The management API adds columns and progressively narrows the filtered table](docs/images/agent-en.gif)

Typical agent workflows:

- **Trace the source of a response**: Inspect the interceptors and edits applied to a request to tell upstream responses apart from local mocks.
- **Watch for new traffic**: Keep the current view and filters intact, wait for the next request, and verify key fields or status codes.
- **Pick up a shared investigation**: Pass a read-only session share link directly so the agent can summarize failures or compare retries.

[Agent debugging practices](skills/proxycrab/references/best-practices.md) · [Read the saved session view](skills/proxycrab/references/http-api.md#session-view-table-helper)

### Lua interception, breakpoints and change history

Each session has separate request and response interceptor chains. Reorder scripts, toggle them individually, or call `breakpoint(30000)` in Lua to pause traffic for up to 30 seconds. While paused, you can run an ad hoc script to modify the request or response, extend the timeout, or release it.

Every modification is auditable and replayable:

- **Executed source and diff history**: Inspect the exact Lua code that ran and every change it made, even after the script is edited later.
- **Pre-interceptor snapshots and replay**: Changes to the method, URL, status, headers or body automatically save a snapshot taken before the interceptor ran. Replaying from a snapshot sends the request through the target session’s **current** interceptor chain.

![Interceptor execution history showing an upstream skip, response header updates and JSON body replacement](docs/images/history-en.png)

<details>
<summary>See a breakpoint in action and explore the Lua API</summary>

Run an ad hoc Lua script while a response is paused at a breakpoint, inspect the updated body, and release it:

![A Lua script modifies response fields while paused at a breakpoint](docs/images/lua-debugging-en.jpg)

| Task | Capabilities |
| --- | --- |
| Rewrite and mock | Change the method, URL, status, headers and body. Respond with text or a workspace asset. |
| Network controls | Limit request and response body speeds, set upstream request and response stream idle timeouts. |
| Data formats | JSON, Base64, Hex, Bytes, raw Protobuf inspection and schema-based encoding and decoding |
| Encryption and hashing | AES, SM4, SHA-256, SHA-512, SM3, HMAC |
| Compression and decompression | gzip, deflate, Brotli, Zstandard |

HTTP bodies stream by default. Reading an original body from Lua waits for the full content, which may never arrive for an open-ended stream such as SSE.

[Lua API and examples](docs/lua-api.md) · [Interceptor execution history](docs/backend-api.md#session-interceptors)

</details>

### Share live traffic and reusable settings

Right-click a session and choose **Share link**. Teammates can follow new requests, filter independently, inspect snapshots and WebSocket messages, download bodies and export HAR files in a browser—no ProxyCrab install required.

![A read-only session in dark mode with independent filtering and side-by-side detail panels](docs/images/share-en.png)

- **Point to a specific request**: Copy a link focused on a single row (recipients can still view the entire session). The service must remain running and reachable; links can persist across restarts and expire when sharing is turned off.
- **Read-time redaction**: Configure [redaction rules](docs/backend-api.md#redaction-library-and-bindings) to hide or replace sensitive fields on supported reads while preserving the original capture. Script source, modification history, tags and raw asset downloads are outside its scope.
- **Reuse a setup**: Enable **Allow downloading session config** and select included assets. Teammates can drop the ZIP into ProxyCrab to import interceptors, columns, filters and assets without capture history. [Configuration bundles](docs/session-config-bundles.md)
- **Custom session pages**: Import an HTML, CSS and JavaScript package under **Assets → Session pages** and enable it in sharing settings to build read-only dashboards such as request traces or error-code summaries. [Request summary example](examples/session-pages/request-summary/) · [Page development guide](docs/session-pages.md)

### Inspect WebSocket messages in both directions

Follow text and binary messages on the timeline and see which messages were sent, dropped or generated by a script. Here the interceptor drops the client’s `ping` at #5 and sends `pong` back to the client at #6.

![WebSocket message #6 links to the triggering message #5 and the interceptor script](docs/images/websocket-en.png)

<details>
<summary>View the request interceptor that handles ping and pong</summary>

```lua
req:on_ws_message(function(ws)
    local msg = ws.message
    if msg.direction == "request" and msg.type == "text" and msg.body == "ping" then
        ws:drop()
        ws:send("response", "pong", "text")
    end
end)
```

This example handles application text messages named `ping` and `pong`. ProxyCrab supports WebSocket connections established via HTTP/1.1 Upgrade. Scripts can also inspect message history or replace a message by dropping it and sending another.

[WebSocket callback API](docs/lua-api.md#websocket-interception-callbacks)

</details>

### More features

| Feature | What you can do |
| --- | --- |
| Edit and replay | Start from a capture or a historical snapshot, edit and send the request, or copy it as cURL. |
| Routing and archiving | Use Lua to route traffic to a session or forward it directly. Archive and restore captures by issue. |
| Body inspection | View JSON, images, hex, SSE and Protobuf/gRPC data. Download the full decoded body. |
| HAR export | Export filtered HTTP records. WebSocket message history is excluded. |
| Workspace assets | Reuse files for mocks, body replacements and replay. |
| Utilities | Convert Base64, decode and verify JWTs, generate QR codes and compare text. |

## Documentation and development

[Management API and permissions](docs/backend-api.md) · [Lua API](docs/lua-api.md) · [Filter DSL](skills/proxycrab/references/filter-dsl.md) · [Session pages](docs/session-pages.md) · [Runtime and development notes](docs/runtime-notes.md)

ProxyCrab uses Rust, Tauri and Vue. The desktop app and CLI share the proxy core, management API and frontend.

| Directory | Contents |
| --- | --- |
| `crates/proxy-crab-mitm` | Proxy, TLS, capture storage and Lua execution |
| `crates/proxy-crab-mgr` | Management API, permission contracts and sharing service |
| `src-tauri` | Desktop app integration |
| `cli-app` | CLI and embedded browser UI |
| `src` | Vue management UI and session share pages |
| `src/api/generated` | TypeScript bindings generated from Rust types by ts-rs, checked into the repository and verified in CI |
| `skills/proxycrab` | Agent Skill, scripts and reference docs |

Install dependencies and start the desktop development environment:

```bash
pnpm install
pnpm tauri dev
```

To build the CLI, first build the frontend assets it embeds:

```bash
pnpm build
cargo build --release --locked -p proxycrab-cli
```

<details>
<summary>Checks, tests and releases</summary>

```bash
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm test:unit
pnpm build
```

`cargo test --workspace` regenerates the TypeScript bindings. See the [runtime notes](docs/runtime-notes.md#linux-development-against-the-packaged-webkit) for development with the WebKit runtime packaged in the Linux AppImage.

Push a `build/*` branch or run [Build Artifacts](.github/workflows/build.yml) manually to build desktop and CLI artifacts. Pushing a branch starting with `build/v` publishes a release after the desktop and CLI builds succeed. For example, `build/v1.2.0` publishes `v1.2.0`. Pushing the same branch again updates the assets and moves the tag to the new commit. Manual runs only produce build artifacts.

</details>

## Support the author

If ProxyCrab helps you, consider [supporting the author](docs/support.md).

## Links

[Linux.do](https://www.linux.do)
