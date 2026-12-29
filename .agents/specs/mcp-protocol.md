# MCP 服务端协议契约（2026-07-28 双栈）

> 状态：现行契约（2026-12-29 复审立稿，M1–M4 已全部落地；同日增补 §6 通用 `update` 工具）
> 依据：MCP 官方规范 `2026-07-28`（schema / basic/index / basic/versioning /
> basic/transports/stdio / server/discover / server/tools / server/utilities/caching）
> 代码锚点：`crates/preferz-core/src/rpc/mcp.rs`（协议核心，宿主无关）、
> `crates/preferz-core/src/rpc/tools.rs`（19 工具 schema）、
> `crates/preferz-core/src/rpc/update.rs`（通用属性更新命令）、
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
| `tools/list` | 两栈 | 19 工具按**字典序**确定性排列；结果带 `resultType`、`ttlMs`、`cacheScope`，以及统一的 `_meta.serverInfo` |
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

- 19 个工具：`add_chart` `add_image` `add_item` `add_mermaid` `add_shape` `add_text`
  `arrange` `delete` `list` `move` `new` `open` `redo` `save` `screenshot` `select`
  `stats` `undo` `update`，按名称字典序；`readOnlyHint` 只给只读工具，`destructiveHint` 只给 `delete`。
- 工具 schema 必须与实际接受参数一致：`add_shape` 的 `inputSchema` 已声明实现接受的全部
  别名——`shape.enum = ["rectangle","rect","ellipse","circle","diamond"]`，
  `width`/`height` 作为显式属性声明，`required: ["shape"]` + `anyOf` 要求
  `w|width` 与 `h|height` 各提供其一；`tools.rs` 的 `add_shape_schema_matches_implementation`
  单测逐项回投 `dispatch` 验证 schema 与实现一致。`update` 接受的全部字段（见 §6）同样
  逐一在 `inputSchema.properties` 中声明，未知字段由 dispatch 拒绝。
- `tools/call` 直投 `rpc::dispatch`：`name` 当 `cmd`，`arguments` 当请求体，共享 undo 通道。
- `screenshot` 在 GUI 侧被提前拦截（`mcp_serve.rs::parse_screenshot_intent`），拦截前调用
  与主路径同源的 `rpc::precheck`：无 `id` 通知与 `notifications/*` 交回 `handle_message`
  静默丢弃（空串回包、不写协议帧）；版本错 / 缺现代 `_meta` 必填 / `id:null` 交回主路径回
  标准错误帧（`-32022` 带 `data`、`-32602`、`-32600`）；只有 `Precheck::Proceed` 的合法
  截图才入截图队列。headless 无渲染器，恒回结构化 `isError`。

## 6. 通用 `update` 工具（2026-12-29 U 批次）

> 目标：补齐「新建后无法改属性」的空白（链接、样式、文本、z-order、编组等），
> 一个工具覆盖跨类型通用属性与按 kind 适用属性；属性语义在 `preferz-core/src/props.rs`
> （字段表 / 解析校验 / 适用性与变更规划，L1 egui-free），`rpc/update.rs` 为 RPC 薄适配层；
> MCP `update.inputSchema` 由 `props::field_specs()` 生成；经同一 undo 通道原子提交
> （单条 `MultiCommand` = 一条 undo 记录）。

### 6.1 请求形态与错误策略

| 规则 | 行为 |
|---|---|
| 请求 | `{"ids"?: [uuid], <至少一个属性字段>}`；`ids` 省略/`null` 回退当前选区；显式 `[]` 或空选区 → 错误 |
| 目标校验 | 任一 id 不存在 → 错误 `no item with id <uuid>`；重复 id 去重保序 |
| 先校验后应用 | 属性名、取值类型/范围、所有目标均在任何写入前校验完毕；任一错误 → 不改文档、不入 undo |
| 未知字段 | 除 `cmd`/`req_id`/`ids` 与 §6.2 字段外的键 → 错误（防拼写错静默无效） |
| 适用性 | 字段只作用于**支持它的目标**；若某字段在所有目标上都不适用 → 错误（不静默 no-op）；多选混合类型时可同时传 `color`(shape/text/freedraw) 等通用字段 |
| 空更新 | 无字段 → 错误；有字段但值全与现状相同 → 不入 undo，返回 `changed:false, updated:0` |
| 响应 | `{"updated": <实际变化的目标数>, "changed": <是否入栈>}`；整次调用一条 undo，`undo` 一步回滚（含颜色联动副作用） |

### 6.2 字段表（`update` = JSONL 命令 = MCP 工具；字段表 [`props::field_specs`] 为单一事实源，schema 自动生成）

| 字段 | 类型/取值 | 适用 kind | 语义 |
|---|---|---|---|
| `link` | string \| null | 全部 | 经 `sanitize_link` 去空白；null/空白清链接；相对路径原样保存，点击时按当前 `.prz` 目录解析 |
| `z_order` | `"front"\|"back"\|"forward"\|"backward"` | 非 Frame | `ReorderItems` / `ReorderRelative`；多目标先按当前 z 排序；Frame 恒底层不参与（单 Frame 目标 → 不适用错误） |
| `group` | bool | 全部 | `true` 把全部目标编为一组（需 ≥2 目标，已属别组则换组）；`false` 解组（仅已编组目标变化） |
| `x` / `y` | number | 非绑定文字 | 未旋转外框左上角的画布坐标（Excalidraw 语义：视觉中心 − 缩放后 `base_size`/2；旋转不改变它，未旋转时等于 `transform.pos`）；`list` 摘要的 `x`/`y` 同义 |
| `rotation` | number（度） | 非绑定文字 | 绝对旋转角（度，屏幕坐标顺时针为正）；绕当前视觉中心旋转并补偿 `pos`（同 GUI），不改变 `x`/`y` |
| `flip_h` / `flip_v` | bool | 非 Text | 绝对镜像开关；文字无镜像语义（Text 跳过，全为 Text 则不适用） |
| `crop` | `{x,y,width,height}` \| null | Pixmap | 原图像素坐标裁剪区域（同 `.prz` 的 `crop`）；`x`/`y` ≥ 0、`width`/`height` > 0 且不得越出原图边界（容差 1e-3）；null 移除裁剪恢复全图；整图矩形归一为 null（不产生状态变更）。裁剪保持可见区域在原画布位置（`Item::transform_after_crop` 同步调整 `scale`/`pos`） |
| `color` | color | Shape / Text / Freedraw | Shape=描边色（联动跟随填充与跟随文字的 RGB，同 GUI）；Text=文字色且 `follow_stroke=false`；Freedraw=墨迹色 |
| `stroke_width` | number > 0 | Shape / Freedraw | Shape 描边宽 / Freedraw 基准笔宽 |
| `dash` | `"solid"\|"dashed"\|"dotted"` | Shape | 描边线型 |
| `fill` | color \| null | fillable Shape | 显式颜色 → `fill=Some` 且 `fill_follow_stroke=false`；null → 无填充并复位 `fill_style=solid` |
| `fill_style` | `"solid"\|"hachure"\|"crosshatch"\|"zigzag"\|"dots"` | fillable Shape 且有填充 | 仅最终 `fill` 非空时适用（旧态已有填充或同请求给 `fill`），否则不适用（`crosshatch` 与 `.prz` 内 serde 字面量同源） |
| `sloppiness` | `"off"\|"architect"\|"artist"\|"cartoonist"` | Shape | 手绘抖动档 |
| `roundness` | number 0..1 | Rectangle / Elbow | 圆角比例（同 GUI 过滤） |
| `closed` | bool | Polyline | 闭合开关 |
| `curve_type` | `"straight"\|"curved"` | Polyline | 曲线模式 |
| `start_arrow` / `end_arrow` | `"arrow"\|"triangle"\|"triangle_outline"\|"dot"` \| null | Polyline / Elbow | 箭头样式；null 移除 |
| `text` | string | Text | 替换文字内容（`EditTextContent`，清测量缓存） |
| `font_size` | number > 0 | Text | 字号 |
| `background` | color \| null | Text | 文字背景色（null 透明；GUI 无入口但字段与渲染保留） |
| `font_family` | `"normal"\|"handwriting"` | Text | 字体族 |
| `align_h` | `"left"\|"center"\|"right"` | Text | 水平对齐（绑定文字生效） |
| `align_v` | `"top"\|"middle"\|"bottom"` | Text | 垂直对齐（绑定文字生效） |
| `opacity` | number 0..1 | Pixmap | 不透明度 |
| `grayscale` | bool | Pixmap | 灰度显示 |
| `number` | integer ≥ 1 | Frame | 画框编号（不做重排/去冲突，保留 `RenumberFrame` 语义） |

- fillable Shape = Rectangle / Ellipse / Diamond，或 `closed=true` 的 Polyline；Elbow 与开放
  Polyline 不可填。同请求 `{closed: true, fill: ...}` 按**最终**闭合态判定适用。
- **绑定文字** = `Scene::is_bound_text` 判定（挂在存活容器上的 Text）随容器排版，无独立几何
  语义：`x`/`y`/`rotation`/`flip_h`/`flip_v` 对它不适用（混选时跳过，全为绑定文字时报错）。
- 几何字段与 `crop` 同请求组合的顺序：`crop` 先调整 transform（保持裁剪区原位），再
  `rotation`（绕视觉中心）、`flip_*`（绝对）、`x`/`y`（最终未旋转外框位置）；`rotation` 与
  `x`/`y` 可交换。仅 transform 变化走 `TransformItem`（`preview_applied=false`），与 crop 同现
  时合并为一条 `CropItems`（旧/新 transform + 旧/新 crop，一条 undo）。
- 语义共享（S1）：`props::shape_fillable`（填充判定）、`props::explicit_fill` /
  `props::explicit_text_color`（显式色脱离跟随）、`props::stroke_color_side_effects`（描边色→
  跟随填充/绑定文字联动）同时供 `props::plan` 与 GUI 属性栏（`preferz_app/props.rs`）使用；
  GUI 仍保留「预览直改 + 快照合成」交互框架（不调用 `plan`）。`list` 摘要的 `x`/`y` 改为
  未旋转外框左上角并新增 `rotation`（度）。
- Shape `color` 联动与 GUI `sync_stroke_color_side_effects` 同规则：`fill_follow_stroke` 且
  `fill=Some` → 填充 RGB 跟随（保 alpha）；绑定文字且 `follow_stroke` → 文字颜色跟随。同请求
  显式 `fill` 优先（不走跟随、且 `fill_follow_stroke=false`）。联动命中整批并入同一 undo。
- 文本 `color` 明确手选色 → 置 `follow_stroke=false`（同 GUI）；`background` 不暴露
  follow 开关。
- 多字段同请求按「每类命令一次批量快照」合成：`SetLink`、`SetStrokeStyle`、`SetShapeFill`、
  `SetSloppiness`、`SetRoundness`、`SetClosed`、`SetCurveType`、`SetArrowHeads`、
  `SetTextStyle`、`EditTextContent`、`SetFreedrawStyle`、`SetPixmapStyle`、`SetFrameNumber`、
  `ReorderItems`/`ReorderRelative`、`SetGroup` 装入一条 `MultiCommand`。
- 仍明确未覆盖（后续批次见 `plan.md` §MCP 命令注册表迁移与操作补全）：Chart 属性（颜色/数据，V2）、
  Pixmap normalize（V5）、Frame 名称/尺寸/比例（V3）、端点绑定/边标签/容器绑定（V4）、
  新增绘制类型 line/elbow/polygon/freedraw（C1）、PNG/SVG 导出与视口/演示控制（X1/X2）。

## 7. 回归测试锚点

- 单测（core）：`preferz-core/src/rpc/mcp.rs` tests（版本协商、通知静默、ping 分栈、
  discover、`-32022` 及 `error.data`、现代 `_meta` 校验、`precheck_classifies_requests`、
  `every_success_result_carries_server_info_meta`、`tools/list` 排序与缓存字段、
  `tools/call` 往返/isError/未知工具）；`tools.rs` 的
  `add_shape_schema_matches_implementation` 与 `update` schema 字段覆盖测试；
  `update.rs` 的 update 全字段/副作用/错误策略单测（含几何 `geometry_*` 与 `pixmap_crop_*`）；
  `props.rs` 的 `field_specs_are_unique_and_described`、`shared_rule_helpers_match_rpc_and_gui_semantics`；
  `dispatch.rs` 的
  `add_shape_accepts_documented_aliases_and_canonical_names`。
- 单测（GUI）：`preferz_app/mcp_serve.rs` 的
  `gui_poll_mcp_screenshot_interception_shares_protocol_validation`（直接驱动 `poll_mcp`：
  通知静默、版本错 `-32022` 带 data、缺 `clientCapabilities` `-32602`、`id:null` `-32600`、
  合法现代/旧栈截图入队）与 `screenshot_frames_are_valid_mcp_results`（截图帧 `_meta`）。
- 集成：`crates/preferz/tests/mcp.rs`（旧栈全流程、新栈 discover + `_meta` 校验、坏帧鲁棒、
  代理桥与降级、`update` 端到端）。
- 契约一旦变更，先改本文件再改代码与测试。
