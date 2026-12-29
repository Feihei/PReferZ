# MCP 服务端协议契约（2026-07-28 双栈）

> 状态：现行契约（2026-12-29 复审立稿，随 M1–M4 修复同步生效）
> 依据：MCP 官方规范 `2026-07-28`（schema / basic/index / basic/versioning /
> basic/transports/stdio / server/discover / server/tools / server/utilities/caching）
> 代码锚点：`crates/preferz-core/src/rpc/mcp.rs`（协议核心，宿主无关）、
> `crates/preferz-core/src/rpc/tools.rs`（18 工具 schema）、
> `crates/preferz/src/cli/mcp.rs`（headless stdio / 代理桥分帧）、
> `crates/preferz/src/preferz_app/mcp_serve.rs`（GUI 侧连接与截图拦截）
> 未完成批次见 [`../plan.md`](../plan.md) §MCP 协议合规修复（M 批次）。

## 1. 传输与分帧

- **只做行式传输**：stdio 与 GUI 代理桥的本地 TCP 都用「一行一条 JSON-RPC 消息」；
  消息 MUST NOT 含内嵌换行（`serde_json::to_string` 天然转义换行）。
- stdout **只写协议帧**；日志、降级提示一律走 stderr。stdin EOF 即退出（码 0）。
- 不做 Streamable HTTP / SSE（本地优先设计，D 决策）；HTTP 专属的请求头
  （`MCP-Protocol-Version` / `Mcp-Method` / `Mcp-Name` / `-32020 HeaderMismatch`）不适用。

## 2. 双栈判定（无共享会话状态，按请求特征分流）

判定顺序（版本值校验先于字段完整性校验）：

| 请求特征 | 栈别 | 处理 |
|---|---|---|
| `params._meta["io.modelcontextprotocol/protocolVersion"] == "2026-07-28"` | 现代 | 再要求 `io.modelcontextprotocol/clientCapabilities` 存在且为对象；缺失/类型错 → `-32602` |
| 该字段存在但 ≠ `2026-07-28` | 现代 | `-32022 UnsupportedProtocolVersionError`，**必须**带 `error.data = {supported: ["2026-07-28"], requested: "<客户端版本>"}` |
| 该字段缺失，但 `_meta` 含其他 `io.modelcontextprotocol/*` 键 | 畸形现代 | `-32602`（缺必填协议版本） |
| `_meta` 缺失，或仅含 `progressToken` 等非协议键 | 旧栈（≤2025-11-25 兼容） | 不校验 `_meta`，按旧语义服务 |
| 通知（`notifications/*` 前缀或无 `id` 字段） | 任意 | 静默丢弃，不回包（版本不匹配的通知同样丢弃） |

- `id` 为 `null` 的请求不再宽容（M1 起按 `-32600 Invalid Request` 拒绝），
  规范要求请求 ID MUST NOT 为 `null`。
- 不做 JSON-RPC 批处理（2026-07-28 已移除）：数组帧一律 `-32600`。

## 3. 方法表

| 方法 | 适用栈 | 行为 |
|---|---|---|
| `server/discover` | 现代专属 | 必须实现。缺现代 `_meta` → `-32602`。结果字段：`resultType:"complete"`、`supportedVersions:["2026-07-28"]`、`capabilities:{tools:{}}`、`instructions`、`ttlMs`、`cacheScope`；`serverInfo` 位置见 §4（M2 迁移到 `result._meta`） |
| `tools/list` | 两栈 | 18 工具按**字典序**确定性排列；结果带 `resultType`、`ttlMs`、`cacheScope` |
| `tools/call` | 两栈 | 未知工具 → JSON-RPC `-32602`（协议错误示例：`Unknown tool: <name>`）；缺 `name`/`arguments` 非对象 → `-32602`；参数错误与领域失败 → `isError:true` 的 result（会话不死）；成功 result 带 `content`（序列化 JSON 的 text block）+ `resultType:"complete"`，**不带** `ttlMs`/`cacheScope` |
| `initialize` | 仅旧栈 | 现代 `_meta` 调用 → `-32601`（现代栈无握手）。旧栈版本协商集合：`2024-11-05` / `2025-03-26` / `2025-06-18` / `2025-11-25`；客户端报其他版本（**含 `2026-07-28`**）一律协商到 `2025-11-25`。回 `protocolVersion` / `capabilities` / `serverInfo` / `instructions` |
| `ping` | 仅旧栈 | 现代 → `-32601`（已移除）；旧栈 → `{}` |
| 其他 / 未知 | 任意 | `-32601`；解析失败 `-32700`；缺 `method` 或顶层非对象 `-32600` |

## 4. 结果与缓存字段

- 所有成功结果（`server/discover`、`tools/list`、`tools/call`、GUI 截图帧）**必须**带
  `resultType: "complete"`（现代栈）。
- `CacheableResult` 字段归属：

| 结果 | `ttlMs` | `cacheScope` |
|---|---|---|
| `server/discover` | 必填（当前 60000） | 必填（`"private"`） |
| `tools/list` | 必填（当前 3_600_000） | 必填（`"private"`） |
| `tools/call` | **禁止携带** | **禁止携带** |

- 错误响应不缓存、不带 `resultType`；`-32022` 的 `error.data.supported` 是版本重试依据。
- `io.modelcontextprotocol/serverInfo` 是每个结果 `_meta` 上的 SHOULD 项（M2 统一补齐）；
  discover 的顶层 `serverInfo` 不是 2026-07-28 `DiscoverResult` 字段，M2 迁移后仅留
  `_meta` 形式（迁移前先确认 rmcp 3.2.0 是否依赖顶层字段）。

## 5. 工具表与 schema 约定

- 18 个工具：`add_chart` `add_image` `add_item` `add_mermaid` `add_shape` `add_text`
  `arrange` `delete` `list` `move` `new` `open` `redo` `save` `screenshot` `select`
  `stats` `undo`，按名称字典序；`readOnlyHint` 只给只读工具，`destructiveHint` 只给 `delete`。
- 工具 schema 必须与实际接受参数一致：**别名（如 `rect`/`circle`、`width`/`height`）
  要么进 `inputSchema`，要么从描述与实现中删除**（M4 处理 `add_shape` 不一致）。
- `tools/call` 直投 `rpc::dispatch`：`name` 当 `cmd`，`arguments` 当请求体，共享 undo 通道。
- `screenshot` 在 GUI 侧被提前拦截（`mcp_serve.rs`），拦截层必须先过 §2 的现代 `_meta`
  校验并跳过无 `id` 通知（M3）；headless 无渲染器，恒回结构化 `isError`。

## 6. 回归测试锚点

- 单测：`preferz-core/src/rpc/mcp.rs` tests（版本协商、通知静默、ping 分栈、discover、
  `-32022` 及 `error.data`、`tools/list` 排序与缓存字段、`tools/call` 往返/isError/未知工具）。
- 集成：`crates/preferz/tests/mcp.rs`（旧栈全流程、新栈 discover + `_meta` 校验、坏帧鲁棒、代理桥与降级）。
- 契约一旦变更，先改本文件再改代码与测试。
