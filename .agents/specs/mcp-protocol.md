# MCP 服务端协议契约（2026-07-28 双栈）

> 状态：现行契约（2026-12-29 复审立稿，M1–M4 已全部落地）
> 依据：MCP 官方规范 `2026-07-28`（schema / basic/index / basic/versioning /
> basic/transports/stdio / server/discover / server/tools / server/utilities/caching）
> 代码锚点：`crates/preferz-core/src/rpc/mcp.rs`（协议核心，宿主无关）、
> `crates/preferz-core/src/rpc/tools.rs`（18 工具 schema）、
> `crates/preferz/src/cli/mcp.rs`（headless stdio / 代理桥分帧）、
> `crates/preferz/src/preferz_app/mcp_serve.rs`（GUI 侧连接与截图拦截）
> 实施批次记录见 [`../plan.md`](../plan.md) §MCP 协议合规修复（M 批次）。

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
| `server/discover` | 现代专属 | 必须实现。缺现代 `_meta` → `-32602`。结果字段：`resultType:"complete"`、`supportedVersions:["2026-07-28"]`、`capabilities:{tools:{}}`、`instructions`、`ttlMs`、`cacheScope`；**无顶层 `serverInfo`**，身份在 `result._meta["io.modelcontextprotocol/serverInfo"]`（见 §4） |
| `tools/list` | 两栈 | 18 工具按**字典序**确定性排列；结果带 `resultType`、`ttlMs`、`cacheScope`，以及统一的 `_meta.serverInfo` |
| `tools/call` | 两栈 | 未知工具 → JSON-RPC `-32602`（协议错误示例：`Unknown tool: <name>`）；缺 `name`/`arguments` 非对象 → `-32602`；参数错误与领域失败 → `isError:true` 的 result（会话不死）；成功 result 带 `content`（序列化 JSON 的 text block）+ `resultType:"complete"` + `_meta.serverInfo`，**不带** `ttlMs`/`cacheScope` |
| `initialize` | 仅旧栈 | 现代 `_meta` 调用 → `-32601`（现代栈无握手）。旧栈版本协商集合：`2024-11-05` / `2025-03-26` / `2025-06-18` / `2025-11-25`；客户端报其他版本（**含 `2026-07-28`**）一律协商到 `2025-11-25`。回 `protocolVersion` / `capabilities` / `serverInfo`（旧栈契约顶层字段）/ `instructions`，另附带结果 `_meta.serverInfo` |
| `ping` | 仅旧栈 | 现代 → `-32601`（已移除）；旧栈 → `{}` 外加结果 `_meta.serverInfo` |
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

- 错误响应不缓存、不带 `resultType`、不带 `_meta.serverInfo`；`-32022` 的
  `error.data.supported` 是版本重试依据。
- `io.modelcontextprotocol/serverInfo` 是每个结果 `_meta` 上的 SHOULD 项：所有成功结果
  （含旧栈兼容结果与 GUI 截图成功/失败帧）统一带
  `_meta["io.modelcontextprotocol/serverInfo"] = {name,title,version}`——协议核心由
  `handle_message` 尾部统一调 `attach_server_info`，GUI 截图帧（`mcp_serve.rs`）复用同一
  helper。
- `server/discover` 不放顶层 `serverInfo`（2026-07-28 `DiscoverResult` 无此字段；已核实
  rmcp 3.2.0 的 `DiscoverResult` 同样无顶层字段，其 `server_info()` 从 `_meta` 读取）。
  旧栈 `initialize` 仍按 ≤2025-11-25 契约保留顶层 `serverInfo`。

## 5. 工具表与 schema 约定

- 18 个工具：`add_chart` `add_image` `add_item` `add_mermaid` `add_shape` `add_text`
  `arrange` `delete` `list` `move` `new` `open` `redo` `save` `screenshot` `select`
  `stats` `undo`，按名称字典序；`readOnlyHint` 只给只读工具，`destructiveHint` 只给 `delete`。
- 工具 schema 必须与实际接受参数一致：`add_shape` 的 `inputSchema` 已声明实现接受的全部
  别名——`shape.enum = ["rectangle","rect","ellipse","circle","diamond"]`，
  `width`/`height` 作为显式属性声明，`required: ["shape"]` + `anyOf` 要求
  `w|width` 与 `h|height` 各提供其一；`tools.rs` 的 `add_shape_schema_matches_implementation`
  单测逐项回投 `dispatch` 验证 schema 与实现一致。
- `tools/call` 直投 `rpc::dispatch`：`name` 当 `cmd`，`arguments` 当请求体，共享 undo 通道。
- `screenshot` 在 GUI 侧被提前拦截（`mcp_serve.rs::parse_screenshot_intent`），拦截前调用
  与主路径同源的 `rpc::precheck`：无 `id` 通知与 `notifications/*` 交回 `handle_message`
  静默丢弃（空串回包、不写协议帧）；版本错 / 缺现代 `_meta` 必填 / `id:null` 交回主路径回
  标准错误帧（`-32022` 带 `data`、`-32602`、`-32600`）；只有 `Precheck::Proceed` 的合法
  截图才入截图队列。headless 无渲染器，恒回结构化 `isError`。

## 6. 回归测试锚点

- 单测（core）：`preferz-core/src/rpc/mcp.rs` tests（版本协商、通知静默、ping 分栈、
  discover、`-32022` 及 `error.data`、现代 `_meta` 校验、`precheck_classifies_requests`、
  `every_success_result_carries_server_info_meta`、`tools/list` 排序与缓存字段、
  `tools/call` 往返/isError/未知工具）；`tools.rs` 的
  `add_shape_schema_matches_implementation`；`dispatch.rs` 的
  `add_shape_accepts_documented_aliases_and_canonical_names`。
- 单测（GUI）：`preferz_app/mcp_serve.rs` 的
  `gui_poll_mcp_screenshot_interception_shares_protocol_validation`（直接驱动 `poll_mcp`：
  通知静默、版本错 `-32022` 带 data、缺 `clientCapabilities` `-32602`、`id:null` `-32600`、
  合法现代/旧栈截图入队）与 `screenshot_frames_are_valid_mcp_results`（截图帧 `_meta`）。
- 集成：`crates/preferz/tests/mcp.rs`（旧栈全流程、新栈 discover + `_meta` 校验、坏帧鲁棒、
  代理桥与降级）。
- 契约一旦变更，先改本文件再改代码与测试。
