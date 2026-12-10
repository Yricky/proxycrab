# DSL SQL 下推与性能实测

## 实现边界

- 无需新增 HTTP 字段或 UI 开关，自动优化 DSL 范围查询；有读时脱敏时仅禁止 URI 下推。
- 从 AST 提取必要 SQL 条件，绑定所有用户值；精确 AND 子树从 Rust 剩余表达式移除。混合 OR/NOT 保留原子树，不做 DNF 展开或逻辑求解。
- ID/时间的六种比较保持完整 u64 语义；内置文本列支持精确/包含匹配。Code 仅精确匹配转为整数/NULL，仍保持字符串语义和 NULL 的普通布尔否定。
- 正则、Lua、混合不支持内容原子的列调用留在 Rust。脱敏后的 URI/自定义列/Lua 留在 Rust；其他内置列仍可下推。指定 ID 集合、超过 128 个 AST 节点的查询保留原路径。
- 完整可下推时只读取 `id/outcome`，不解码 Header/Tag 或执行 DSL；否则只对 SQL 候选记录判断剩余表达式。
- 需要时仍先准备/编译脱敏脚本。SQL 已剔除的记录不执行脱敏，也不触发其运行错误；SQL 候选记录的脱敏错误仍拒绝读取。
- 不新增索引，不改变范围、匹配数量限制、扫描方向、持久化或 `in_progress_ids`。活动但未匹配的请求仍按原扫描范围跟踪。

具体语义见 [DSL 参考](../skills/proxycrab/references/filter-dsl.md#sql-pushdown-and-query-performance)。提取成本为 AST/字面量长度的线性复杂度，且节点预算限制了查询准备开销。

## 样本与测量方法

日期：2026-12-08。

- 原工作区：`<workspace>`（本机 macOS 应用数据目录下的 ProxyCrab 工作区）。
- 从该工作区的 `app_config.json` 确认当时有一个活跃 Session。
- 样本：该 Session 的本地抓包数据库，约 14 万条记录、200 MiB 量级；Method 以 CONNECT 为主，另有 POST/GET；多数请求无响应，其余以 Code 200 为主，少量 400/504。
- 原数据库当时没有 WAL 文件。复制主数据库前后核对源文件大小/mtime，并确认没有新 WAL；快照执行 `PRAGMA integrity_check` 得到 `ok`。所有 ProxyCrab 初始化、查询及 SQLite 写入仅发生在带标记的临时快照中，未修改原工作区。测试结束后，原数据库与测试快照的 SHA256 仍完全一致，原数据库没有新增 sidecar 文件。
- 基线代码：`8fb28da6ec835868bf764c95886ad4ebe85f8fda`；保留改造前编译的测试二进制，和改造后的二进制查询同一快照。
- 环境：macOS 27.2.1、arm64、Rust 1.99.1，项目默认 release 配置（opt-level 3、LTO、codegen-units 1）。
- 调用真实 `MitmManager::log_ids`，包含 DSL 准备、SQLite 查询、必要的 Rust 判断及管理任务调度，不包含 HTTP/UI 传输。
- 在无并行编译/测试负载时，串行运行“旧→新”和“新→旧”两轮；每组每轮预热一次、测量七次。以下为合并 14 次测量的中位数。
- 每次检查完整 `matched_ids` 和 `in_progress_ids`；所有查询在四个执行批次之间逐项一致。快照中没有当前进程的活动代理请求，活动请求跟踪另有回归测试。

## 结果

除首屏查询外，`limit=10000`；匹配不足时会穷尽范围，不是只扫描 10000 条。

| 查询 | 匹配数 | 改造前 ms | 改造后 ms | 加速比 |
|---|---:|---:|---:|---:|
| `@code(ext'504')` | 2 | 304.367 | 23.744 | 12.82× |
| `@code(ext'400') & @method(ext'POST')` | 1,192 | 302.845 | 24.071 | 12.58× |
| 最近一小时 + GET | 1 | 297.488 | 26.342 | 11.29× |
| `@code(ext'400') & @uri(reg'/api/')` | 0 | 302.084 | 29.155 | 10.36× |
| Code 与正则/Method 的混合 OR | 11 | 302.900 | 25.952 | 11.67× |
| `@code(ext'200')` | 10,000 | 150.514 | 15.828 | 9.51× |
| `@method(ext'POST')`，limit 50 | 50 | 1.089 | 0.030 | 35.76× |
| `@uri(reg'passport')`，纯正则对照 | 140 | 305.987 | 304.378 | 1.01× |

“最近一小时 + GET”的完整表达式：

```text
@created_at >= 1796733614518 & @method(ext'GET')
```

“混合 OR”的完整表达式：

```text
(@code(ext'504') & @uri(reg'/')) | (@code(ext'502') & @method(ext'POST'))
```

主要收益来自减少返回/解码的完整 Capture 和 Rust 逐条判断，不代表 SQLite 一定避免了表扫描。未新增 Code/Method 索引。纯正则没有有效 SQL 条件，差异仅为测量波动；首屏相对加速很大，但绝对节省约 1 ms。

本表测量的是无脱敏查询。这些是该 Session 上的暖缓存管理层结果，不承诺其他数据分布、冷缓存、读时脱敏或 Body/Lua 重查询有相同加速比；本次没有测量 Body 依赖 Lua 的耗时。

## 复测

可复用测试：`crates/proxy-crab-mgr/tests/dsl_benchmark.rs`。

先制作一致、可丢弃的工作区快照，包含 `app_config.json`、`workspace_schema.json`、活跃 Session 的 `metadata.json` 和 `captures.db`。源数据库有 WAL 或正在写入时，应使用 SQLite 一致备份，不可只复制主文件。仅在快照根目录创建 `.proxycrab-dsl-benchmark` 标记；禁止给原工作区加标记或将其作为测试目录。

```sh
PROXYCRAB_DSL_BENCH_WORKSPACE=/path/to/disposable-snapshot \
PROXYCRAB_DSL_BENCH_OUTPUT=/tmp/proxycrab-dsl-results.json \
cargo test --release -p proxy-crab-mgr --test dsl_benchmark -- --ignored --nocapture
```

测试二进制和原始结果保留在本机 `/tmp/proxycrab-dsl-before*`、`/tmp/proxycrab-dsl-after*`；汇总在 `/tmp/proxycrab-dsl-summary.json`。原始结果含匹配 ID，不应直接作为公开附件。

## 验证

- `cargo test -p proxy-crab-mitm -p proxy-crab-mgr`：512 项通过，手动性能测试默认忽略。
- `node --test skills/proxycrab/scripts/*.test.mjs skills/proxycrab/scripts/lib/*.test.mjs`：53 项通过，含 Skill 引用/评测文档一致性检查；没有运行模型驱动的 Skill 评测。
- `cargo fmt --all -- --check`、`git diff --check`：通过。
- `cargo clippy -p proxy-crab-mitm -p proxy-crab-mgr --all-targets`：通过，仍有原有代码警告。
