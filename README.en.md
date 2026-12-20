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

[![The Checkout session shows HTTP 200 and STOCK_INSUFFICIENT for order PC-1042. Order details and the response body appear side by side.](docs/images/overview-en.png)](docs/images/overview-en.png)

## Download and install

[Get the desktop app or CLI from GitHub Releases](https://github.com/Yricky/proxycrab/releases/latest). Choose the file for your OS and processor.

| OS | Architecture | Desktop app | CLI |
| --- | --- | --- | --- |
| macOS | Apple Silicon (ARM64), Intel (x64) | DMG | `.tar.gz` |
| Windows | x64, ARM64 | EXE, also MSI on x64 | `.zip` |
| Linux | x64, ARM64 | AppImage | `.tar.gz` |

> Screenshots show the development branch running the CLI browser UI with local mock traffic. Adding columns from the context menu, custom detail layouts and some Lua extensions are unavailable in v1.4.0. Check the [release notes](https://github.com/Yricky/proxycrab/releases) for your version.

## Find failed orders among HTTP 200 responses

All ten checkout requests above returned HTTP 200. In the selected request, #8, order `PC-1042` needs three items and only one is available. Add the response’s `code` field to the table to find other orders with the same problem.

1. Open a request, right-click `code` in the response JSON and choose **Add as custom column**. This also works with request JSON, query parameters and request or response headers.
2. Right-click the stock error in the new column and choose **Use as filter → Exact match**. You can also exclude the value or combine it with the current filter using AND or OR. ID and timestamp columns support range filters.
3. Click **Configure detail layout** in the detail panel to put order fields and the response body side by side in one tab.

![Add as custom column in the context menu for a JSON response field](docs/images/custom-columns-en.png)

Each session saves its own columns and filter. The detail layout stays on the current client. Adding a column generates a Lua script and reuses it for the same source. If the script has changed, review the diff before deciding whether to overwrite it.

<details>
<summary>Define a column in Lua and combine filters with the DSL</summary>

Under **Assets → Custom columns**, create a column script named `shop/code` that returns the application code as a string. This example uses a name you specify. Automatically generated scripts have their own names.

```lua
local data = entry.resp and entry.resp.body:as_json()
return data and data.code or nil
```

Switch to **Professional mode**, enter the expression below and press Enter. The built-in `@code` column matches the HTTP status and `shop/code` matches the code in the response body. Requests #8 and #2 match in this example.

```text
@code(ext'200') & shop/code(ext'STOCK_INSUFFICIENT')
```

[Filter DSL](skills/proxycrab/references/filter-dsl.md) · [Custom column API](docs/lua-api.md#custom-columns)

</details>

## Debug with an AI agent

Once you [connect the Skill](#connect-an-agent), an external agent can read captures, configure rules and update columns and filters in the UI through the management HTTP API. The Skill is optional for everyday capture.

> In the Checkout session, add columns for the order ID, result code and message. Find HTTP 200 responses where the result isn’t OK, then narrow the list to orders with insufficient stock and report the request IDs.

![The management API adds columns, filters the table down to four failed orders and then narrows it to the two stock errors](docs/images/agent-en.gif)

You can ask the agent to investigate further or verify a fix.

- **Check the source.** Inspect the scripts that ran on request #8. Did the stock error come from the upstream server or a local mock?
- **Wait for a new request.** When I try again, check the result code and available stock on the next `POST /checkout`. Keep my current filter.
- **Pick up a teammate’s investigation.** Open the session link I provided, find retries for the same order and compare the results.

[Agent debugging practices](skills/proxycrab/references/best-practices.md) · [Read the saved session view](skills/proxycrab/references/http-api.md#session-view-table-helper)

## Change traffic with Lua and trace each edit

Open **Interceptors** on request #8 to see where the stock error came from. The request interceptor set `_crab_skip` to skip the upstream call. The response interceptor then wrote the JSON containing `STOCK_INSUFFICIENT`.

![The execution history for request #8 shows the upstream skip, response header changes and JSON replacement](docs/images/history-en.png)

Each session has separate request and response interceptor chains. Reorder scripts, toggle them individually or call `breakpoint(30000)` in Lua to pause for up to 30 seconds. While paused, you can run an ad hoc script, extend the timeout or release the request.

You can inspect the source that ran and the changes it made even after someone edits the script. Changes to the method, URL, status, headers or body also preserve a snapshot from the start of that interceptor. Replaying a request from a snapshot runs it through the target session’s **current** interceptor chain.

<details>
<summary>See a breakpoint in action and explore the Lua API</summary>

In another mock checkout, an ad hoc script changes the available stock to 3 and the result code to `OK`. Check the updated response before releasing it.

![A Lua script changes the available stock and result code while the response is paused](docs/images/lua-debugging-en.jpg)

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

## Share live traffic and reusable settings

Right-click a session and choose **Share link**. Teammates can follow new requests, filter independently, inspect snapshots and WebSocket messages, download bodies and export HAR files in a browser. They don’t need to install ProxyCrab.

![A read-only session in dark mode shows both stock errors and compares quantity requested with stock available](docs/images/share-en.png)

- **Point to a request.** Once sharing is on, copy a link focused on a row. Recipients can still view the entire session. The service must be running and reachable. Links can persist across restarts and expire when you turn off sharing.
- **Control what readers see.** Configure [read-time redaction](docs/backend-api.md#redaction-library-and-bindings) to hide or replace fields on supported reads while preserving the original capture. Script source, modification history, tags and raw asset downloads are outside its scope.
- **Reuse a setup.** Enable **Allow downloading session config** and choose which assets to include. Teammates can drop the ZIP into ProxyCrab to import interceptors, columns, filters and assets. The bundle excludes capture history. [Configuration bundles](docs/session-config-bundles.md)
- **Build a custom view.** Import an HTML, CSS and JavaScript package under **Assets → Session pages**, then select it in sharing settings. Pages read session data through a read-only interface. Use one to follow an order across requests or summarize error codes. [Request summary example](examples/session-pages/request-summary/) · [Page development guide](docs/session-pages.md)

## Inspect WebSocket messages in both directions

Follow text and binary messages on the timeline and see which messages were sent, dropped or generated by a script. Here the interceptor drops the client’s `ping` at #5 and sends `pong` back to the client at #6.

![WebSocket message #6 links to the triggering message #5 and the orders/heartbeat script](docs/images/websocket-en.png)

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

## More features

| Feature | What you can do |
| --- | --- |
| Edit and replay | Start from a capture or a historical snapshot, edit and send the request, or copy it as cURL. |
| Routing and archiving | Use Lua to route traffic to a session or forward it directly. Archive and restore captures by issue. |
| Body inspection | View JSON, images, hex, SSE and Protobuf/gRPC data. Download the full decoded body. |
| HAR export | Export filtered HTTP records. WebSocket message history is excluded. |
| Workspace assets | Reuse files for mocks, body replacements and replay. |
| Utilities | Convert Base64, decode and verify JWTs, generate QR codes and compare text. |

## Quick start

### Desktop app

1. Create a session. The UI activates the first session automatically. If you have several, right-click the one you want and choose **Set active**.
2. Start the proxy from the toolbar. The desktop app leaves it off at launch. The default proxy port is `8089`.
3. Point your device or app’s HTTP/HTTPS proxy at the machine running ProxyCrab and its proxy port. With Clash, choose a local IP under **Connect → Proxy connection**, enable the subscription and import it.
4. To capture HTTPS, download the CA under **Connect → Certificate setup**, then install and trust it on the device. Clients that pin certificates may block capture.
5. Send a request and check the active session. With no active session, traffic is forwarded directly by default. [Lua routing rules](docs/lua-api.md#routing-scripts) can change this behavior.

### CLI and browser UI

Run this command locally or on a remote machine to start the proxy and its embedded management UI.

```bash
proxycrab-cli run --workspace /path/to/workspace
```

Open the management URL printed in the terminal and enter the access token for this run. On first use, create and activate a session in the browser, then follow the desktop steps to connect your device.

The proxy defaults to port `8089`. The UI and HTTP API share port `18089`. Override them with `--proxy-port` and `--api-port`. The default HTTP connection is unencrypted. For remote access, use SSH port forwarding or a reverse proxy with authentication and TLS.

### Connect an agent

On the desktop app, open **AI → Manage skills**, select the parent directory your agent uses for skills and sync. If you use the CLI, run this command on the machine hosting your agent.

```bash
proxycrab-cli install-skill --parent ~/.agents/skills
```

The bundled scripts require Node.js 18 or later. Give the agent the session name or ID, especially if the session you’re viewing differs from the active one. For a read-only investigation, you can also provide a session share link directly.

Use **AI → AGENTS.md presets** to guide agent behavior and **System → Settings → Management API** to configure permissions. Desktop supports allow, deny and manual approval. The CLI supports allow and deny. Use an API key for remote management and the browser access token to sign in to the UI.

[ProxyCrab Skill](skills/proxycrab/SKILL.md) · [Connection and authentication](skills/proxycrab/references/http-api.md#connection-authentication-and-envelopes)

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

Install dependencies and start the desktop development environment.

```bash
pnpm install
pnpm tauri dev
```

To build the CLI, first build the frontend assets it embeds.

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
