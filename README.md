<div align="center">

# <img src="src-tauri/icons/128x128.png" alt="" width="40" align="center"> ProxyCrab

**面向开发者与 AI Agent 的开源网络流量调试工作台**

[![Release](https://img.shields.io/github/v/release/Yricky/proxycrab)](https://github.com/Yricky/proxycrab/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Yricky/proxycrab/total)](https://github.com/Yricky/proxycrab/releases)
[![License](https://img.shields.io/github/license/Yricky/proxycrab)](LICENSE)

[下载](https://github.com/Yricky/proxycrab/releases/latest) · [快速开始](#快速开始) · [Agent](#配置-agent) · [Lua&nbsp;API](docs/lua-api.md) · [HTTP&nbsp;API](docs/backend-api.md)

[English](README.en.md) · 简体中文

</div>

ProxyCrab 是一款用 Rust 构建的免费 HTTP/HTTPS 抓包工具。你可以使用桌面应用，也可以部署 CLI，通过浏览器管理。抓包和分享都能在内网完成。

- **自定义业务视图**，按订单号、错误码或请求标识筛选流量。
- **与 Agent 协作**，让它分析请求、配置 Mock，在界面里核对结果。
- **追溯流量修改**，查看当时执行的 Lua 源码、修改记录和入口快照。
- **分享调试现场**，让同事通过只读链接跟进新请求，复用脚本和配置。

[![商城结算会话中，订单 PC-1042 的 HTTP 状态为 200，业务码为 STOCK_INSUFFICIENT。下方并排显示订单字段和响应正文。](docs/images/overview.png)](docs/images/overview.png)

## 下载与安装

[从 GitHub Releases 下载桌面应用或 CLI](https://github.com/Yricky/proxycrab/releases/latest)，按系统和处理器选择附件。

| 系统 | 架构 | 桌面应用 | CLI |
| --- | --- | --- | --- |
| macOS | Apple Silicon（ARM64）、Intel（x64） | DMG | `.tar.gz` |
| Windows | x64、ARM64 | EXE，x64 另有 MSI | `.zip` |
| Linux | x64、ARM64 | AppImage | `.tar.gz` |

> 本页截图来自开发分支的 CLI 浏览器界面，使用本地模拟流量。右键添加自定义列、自定义详情布局和部分 Lua 扩展在 v1.4.0 中尚不可用。各版本的功能请参考[发布说明](https://github.com/Yricky/proxycrab/releases)。

## 从 HTTP 200 中找出失败的订单

上图中，10 次结算请求都返回了 HTTP 200。选中的第 8 条记录显示，订单 `PC-1042` 需要 3 件商品，可用库存只有 1 件。把响应里的 `code` 提取出来，就能从整批请求里找到同类问题。

1. 打开请求详情，在响应 JSON 中右键 `code`，选择 **添加为自定义列**。请求 JSON、Query 参数、请求头和响应头也支持这个操作。
2. 在新列中右键库存不足的单元格，选择 **作为过滤条件 → 精确匹配**。也可以排除该值，或用 AND / OR 与已有条件组合。ID 和时间列支持范围筛选。
3. 在详情区点击 **配置详情布局**，把订单字段和响应正文放在同一个标签页里，像图中一样并排核对。

![在订单详情的响应 JSON 中右键业务码，选择添加为自定义列](docs/images/custom-columns.png)

每个 Session（会话）保存自己的列和过滤条件。详情布局保存在当前客户端。右键加列会自动生成 Lua 脚本，同一来源可复用已有脚本。若脚本内容不同，可先查看差异再决定是否覆盖。

<details>
<summary>用 Lua 定义业务列，再用 DSL 组合筛选</summary>

在 **资产 → 自定义列** 中创建名为 `shop/code` 的列脚本，直接返回业务码字符串。这里的脚本名由你指定，右键生成的脚本会有自己的名称。

```lua
local data = entry.resp and entry.resp.body:as_json()
return data and data.code or nil
```

切换到 **专业模式**，输入下面的表达式并按回车。内置列 `@code` 匹配 HTTP 状态码，`shop/code` 匹配响应正文中的业务码。示例中命中第 8 和第 2 条记录。

```text
@code(ext'200') & shop/code(ext'STOCK_INSUFFICIENT')
```

[过滤 DSL](docs/filter-dsl.md) · [自定义列 API](docs/lua-api.md#custom-columns)

</details>

## 与 AI Agent 一起调试

[配置 Skill](#配置-agent) 后，外部 Agent 可以通过管理 HTTP API 读取抓包数据、设置调试规则，并将列和过滤条件同步到界面。普通抓包无需安装 Skill。

> 在「商城结算」会话里，把订单号、业务码和业务结果加到列表。先找出 HTTP 200 但业务码不是 OK 的请求，再筛选库存不足的订单，列出对应的请求 ID。

![通过管理 API 添加业务列，筛出四条业务失败记录，再缩小到两条库存不足的记录](docs/images/agent.gif)

还可以让 Agent 继续核实原因或验证修复。

- **核对来源**。检查第 8 条记录实际执行的脚本，判断库存不足的响应是上游返回的，还是本地 Mock 生成的。
- **等待新请求**。等我再次结算后，检查下一条 `POST /checkout` 的业务码和可用库存，保留当前筛选条件。
- **接手同事的问题**。读取我提供的 Session 分享链接，找出同一订单的重试记录并比较结果。

[Agent 排查实践](skills/proxycrab/references/best-practices.md) · [按已保存的会话视图读取数据](skills/proxycrab/references/http-api.md#session-view-table-helper)

## 用 Lua 控制流量，追溯每一步修改

打开第 8 条记录的 **拦截器** 标签页，就能看出这次结算走了本地 Mock。请求拦截器设置了 `_crab_skip`，跳过上游请求。响应拦截器随后写入了包含 `STOCK_INSUFFICIENT` 的 JSON。

![第 8 条请求的拦截记录，显示跳过上游、设置响应头和替换 JSON 的执行顺序](docs/images/history.png)

每个 Session 有独立的请求和响应拦截器链。可以调整顺序、逐个启停，或在 Lua 中调用 `breakpoint(30000)` 暂停最多 30 秒。暂停期间可以执行临时脚本、延长等待时间或放行。

即使脚本后来改过，仍能查看当时执行的源码和修改记录。方法、URL、状态码、Header 或 Body 被修改时，还能查看进入该拦截器前的快照。从快照重放请求时，会经过目标 Session **当前**的拦截器链。

<details>
<summary>查看断点示例和 Lua 能力</summary>

在另一次模拟结算中，用临时脚本把可用库存改为 3，业务码改为 `OK`。放行前就能检查修改后的响应。

![在响应断点中执行临时 Lua，并查看修改后的库存和业务码](docs/images/lua-debugging.jpg)

| 用途 | 支持内容 |
| --- | --- |
| 改写与 Mock | 请求方法、URL、状态码、Header、Body，返回文本或工作区资源 |
| 网络控制 | 请求和响应 Body 限速，上游请求超时、响应流空闲超时 |
| 数据处理 | JSON、Base64、Hex、Bytes、Protobuf 无 Schema 解析及带 Schema 编解码 |
| 加解密与摘要 | AES、SM4、SHA-256、SHA-512、SM3、HMAC |
| 压缩与解压 | gzip、deflate、Brotli、Zstandard |

HTTP Body 默认流式转发。Lua 读取原始 Body 时需要等待内容接收完毕，SSE 等长连接可能一直没有结束。

[Lua API 与示例](docs/lua-api.md) · [拦截器执行记录](docs/backend-api.md#session-interceptors)

</details>

## 分享调试现场与配置

右键 Session，选择 **链接分享**。同事可以在浏览器里实时跟进新请求，独立筛选、查看快照和 WebSocket 消息、下载 Body 或导出 HAR，无需安装 ProxyCrab。

![深色模式的只读分享页显示两条库存不足的订单，下方并排对照购买数量和可用库存](docs/images/share.png)

- **定位到某条请求**。分享开启后，可以从列表复制聚焦到某一行的链接。接收者仍可查看整个 Session。分享期间服务需要在线，接收者需要能访问分享地址。链接可设为重启后保留，关闭分享后失效。
- **控制读取内容**。可配置[读取时脱敏](docs/backend-api.md#redaction-library-and-bindings)，在支持的范围内隐藏或替换字段，保留原始抓包数据。脚本源码、修改历史、标签和原始资源下载不在脱敏范围内。
- **复用调试配置**。开启 **允许下载 Session 配置**，选择随附资源。同事拖入 ZIP 即可导入拦截器、列、过滤器和资源。配置包不含抓包历史。[配置包说明](docs/session-config-bundles.md)
- **制作业务分析页**。在 **资产 → 会话页面** 中导入 HTML、CSS 和 JavaScript 页面包，再在分享设置中勾选。页面通过只读接口访问会话数据，可用于展示订单链路或错误码分布。[请求摘要示例](examples/session-pages/request-summary/) · [页面开发指南](docs/session-pages.md)

## 调试 WebSocket 双向消息

在时间轴中查看文本和二进制消息，追踪消息来源、触发关系以及发送或丢弃结果。下图中，拦截器丢弃了客户端发来的 `ping`（#5），并直接向客户端回复 `pong`（#6）。

![WebSocket 时间轴选中第 6 条消息，显示触发它的第 5 条消息和发送脚本 orders/heartbeat](docs/images/websocket.png)

<details>
<summary>查看处理 ping 和 pong 的请求拦截器</summary>

```lua
req:on_ws_message(function(ws)
    local msg = ws.message
    if msg.direction == "request" and msg.type == "text" and msg.body == "ping" then
        ws:drop()
        ws:send("response", "pong", "text")
    end
end)
```

这里的 `ping` 和 `pong` 是应用发送的文本消息。当前支持通过 HTTP/1.1 Upgrade 建立的 WebSocket 连接。脚本还可以读取历史消息，或组合丢弃和发送来替换消息。

[WebSocket 回调 API](docs/lua-api.md#websocket-interception-callbacks)

</details>

## 更多功能

| 功能 | 用途 |
| --- | --- |
| 请求编辑与重放 | 从抓包或历史快照创建请求，修改后发送，或复制为 cURL |
| Session 分流与归档 | 用 Lua 将流量分配到指定会话或直接转发，按问题归档和恢复记录 |
| Body 查看与下载 | 查看 JSON、图片、十六进制、SSE 和 Protobuf/gRPC 数据，下载完整解码内容 |
| HAR 导出 | 导出筛选后的 HTTP 记录，不包含 WebSocket 消息历史 |
| 工作区资源 | 管理可复用的 Mock 文件、替换内容和请求重放资源 |
| 调试工具 | Base64 编解码、JWT 解码与验签、二维码、文本比对 |

## 快速开始

### 桌面应用

1. 新建一个 Session。界面会自动激活首个会话。已有多个会话时，右键目标会话选择 **设为活跃**。
2. 点击工具栏的启动按钮。桌面端默认不启动代理，默认代理端口为 `8089`。
3. 将设备或应用的 HTTP/HTTPS 代理指向运行 ProxyCrab 的机器和代理端口。使用 Clash 时，可在 **连接 → 代理连接** 选择本机 IP，开启并导入订阅。
4. 抓取 HTTPS 时，从 **连接 → 证书配置** 下载 CA，在被调试设备上安装并信任。使用证书固定的客户端可能无法直接捕获。
5. 发起请求，在活跃会话中查看记录。默认情况下，没有活跃会话时流量会直接转发。[Lua 分流规则](docs/lua-api.md#routing-scripts)可以改变这一行为。

### CLI 与浏览器管理

在本机或远程调试机上运行以下命令。CLI 会启动代理和内嵌的 Web 管理界面。

```bash
proxycrab-cli run --workspace /path/to/workspace
```

打开终端输出的管理地址，输入本次运行的 Access Token。首次使用时，在浏览器中创建并激活 Session，再按桌面端的步骤配置设备。

默认代理端口为 `8089`，管理界面与 HTTP API 共用 `18089`。可用 `--proxy-port` 和 `--api-port` 修改。默认 HTTP 连接不加密，远程访问建议通过 SSH 端口转发或配置了认证和 TLS 的反向代理。

### 配置 Agent

在桌面应用中打开 **AI → 管理 Skill**，选择 Agent 使用的 Skill 父目录并同步。使用 CLI 时，在 Agent 所在机器上运行以下命令。

```bash
proxycrab-cli install-skill --parent ~/.agents/skills
```

配套脚本需要 Node.js 18 或更高版本。向 Agent 指定要排查的 Session 名称或 ID，尤其是在查看的会话和活跃会话不同时。只读排查也可以直接提供 Session 分享链接。

在 **AI → AGENTS.md 预设** 中设置 Agent 的行为指引，在 **系统 → 设置 → 管理接口** 中配置实际操作权限。桌面端支持允许、拒绝和人工审批，CLI 支持允许和拒绝。远程管理使用 API Key，浏览器 Access Token 仅用于登录管理界面。

[ProxyCrab Skill](skills/proxycrab/SKILL.md) · [连接与认证](skills/proxycrab/references/http-api.md#connection-authentication-and-envelopes)

## 文档与开发

[管理 API 与权限](docs/backend-api.md) · [Lua API](docs/lua-api.md) · [过滤 DSL](docs/filter-dsl.md) · [会话页面](docs/session-pages.md) · [运行与开发细节](docs/runtime-notes.md)

项目使用 Rust、Tauri 和 Vue。桌面端和 CLI 共用代理核心、管理接口与前端。

| 目录 | 内容 |
| --- | --- |
| `crates/proxy-crab-mitm` | 代理、TLS、抓包存储与 Lua 执行 |
| `crates/proxy-crab-mgr` | 管理接口、权限契约与分享服务 |
| `src-tauri` | 桌面应用集成 |
| `cli-app` | CLI 与内嵌浏览器管理服务 |
| `src` | Vue 管理界面与 Session 分享页面 |
| `src/api/generated` | ts-rs 从 Rust 类型生成的 TypeScript 绑定，提交入库并由 CI 校验 |
| `skills/proxycrab` | Agent Skill、脚本与参考文档 |

安装依赖后启动桌面开发环境。

```bash
pnpm install
pnpm tauri dev
```

构建 CLI 时，先生成需要嵌入的前端资源。

```bash
pnpm build
cargo build --release --locked -p proxycrab-cli
```

<details>
<summary>检查、测试和发布流程</summary>

```bash
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm test:unit
pnpm build
```

`cargo test --workspace` 会重新生成 TypeScript 绑定。Linux AppImage 所用 WebKit 的开发方式见[运行说明](docs/runtime-notes.md#linux-development-against-the-packaged-webkit)。

推送 `build/*` 分支或手动运行 [Build Artifacts](.github/workflows/build.yml) 会构建桌面与 CLI 产物。推送 `build/v` 开头的分支时，桌面与 CLI 构建成功后会发布正式 Release。例如 `build/v1.2.0` 对应 `v1.2.0`。再次推送同一分支会更新附件并将标签移到本次提交。手动运行工作流仅生成构建产物。

</details>

## 支持作者

如果 ProxyCrab 对你有帮助，欢迎通过[这些渠道](docs/support.md)支持作者。

## 友情链接

[Linux.do](https://www.linux.do)
