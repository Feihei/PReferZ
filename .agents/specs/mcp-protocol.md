# MCP 服务端协议契约（2026-07-28 双栈）

> 状态：现行契约（2026-12-29 复审立稿，M1–M4 已全部落地；同日增补 §6 通用 `update` 工具、
> §7 操作注册表、§7.4 X1 `export` 导出工具、§7.5 X2 `viewport` / `present` 视口与演示控制）
> 依据：MCP 官方规范 `2026-07-28`（schema / basic/index / basic/versioning /
> basic/transports/stdio / server/discover / server/tools / server/utilities/caching）
> 代码锚点：`crates/preferz-core/src/rpc/mcp.rs`（协议核心，宿主无关）、
> `crates/preferz-core/src/rpc/tools.rs`（手写工具表 + `ops` 注册表合并）、
> `crates/preferz-core/src/ops/`（操作注册表：schema 与执行同源）、
> `crates/preferz-core/src/rpc/update.rs`（通用属性更新命令）、
> `crates/preferz/src/cli/mcp.rs`（headless stdio / 代理桥分帧）、
> `crates/preferz/src/preferz_app/mcp_serve.rs`（GUI 侧连接、截图拦截与导出宿主实现）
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
| `tools/list` | 两栈 | 35 工具按**字典序**确定性排列；结果带 `resultType`、`ttlMs`、`cacheScope`，以及统一的 `_meta.serverInfo` |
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

- 35 个工具（X2 后）：11 个手写非注册表工具（`delete` `list` `new` `open` `redo`
  `save` `screenshot` `select` `stats` `undo` `update`）+ 24 个 ops 注册表工具——S2 的
  11 个文档操作（`arrange` `crop` `flip` `frame_preset` `frame_renumber` `group` `move`
  `normalize` `rotate` `scale` `z_order`）、S3 迁移的 6 个创建类（`add_chart`
  `add_image` `add_item` `add_mermaid` `add_shape` `add_text`）、C1 新增的 4 个创建类
  （`add_elbow` `add_freedraw` `add_line` `add_polygon`）、X1 新增的 `export`（§7.4）
  与 X2 新增的 `present` / `viewport`（§7.5）；
  合并后按名称字典序输出；`readOnlyHint` 只给只读工具，`destructiveHint` 只给 `delete`。
- 工具 schema 必须与实际接受参数一致：`add_shape` 的 `inputSchema` 已声明实现接受的全部
  别名——`shape.enum = ["rectangle","rect","ellipse","circle","diamond"]`，
  `width`/`height` 作为显式属性声明，`required: ["shape"]` + `anyOf` 要求
  `w|width` 与 `h|height` 各提供其一；`tools.rs` 的 `add_shape_schema_matches_implementation`
  单测逐项回投 `dispatch` 验证 schema 与实现一致。`update` 接受的全部字段（见 §6）同样
  逐一在 `inputSchema.properties` 中声明，未知字段由 dispatch 拒绝。
- `tools/call` 直投 `rpc::dispatch`：`name` 当 `cmd`，`arguments` 当请求体，共享 undo 通道。
  注册表工具（§7）的 `description` / `inputSchema` / `annotations` 直接取自
  `ops::all()`，与 dispatch 查表执行同源，不再在 `tools.rs` 手写。
- `screenshot` 在 GUI 侧被提前拦截（`mcp_serve.rs::parse_screenshot_intent`），拦截前调用
  与主路径同源的 `rpc::precheck`：无 `id` 通知与 `notifications/*` 交回 `handle_message`
  静默丢弃（空串回包、不写协议帧）；版本错 / 缺现代 `_meta` 必填 / `id:null` 交回主路径回
  标准错误帧（`-32022` 带 `data`、`-32602`、`-32600`）；只有 `Precheck::Proceed` 的合法
  截图才入截图队列。headless 无渲染器，恒回结构化 `isError`。
- `export`（X1，§7.4）不走截图两拍旁路：作为普通 ops 请求同步经 `handle_message` /
  `GuiDoc::export_image` 执行（GUI 离屏渲染写文件）；headless 宿主返回结构化错误。
- `viewport`（X2，§7.5）只改 `Session.viewport`（视图会话态，不入 undo、不改文档内容），
  两种模式都可执行；`present`（X2，§7.5）改 GUI 的 `AppMode`，经
  `RpcDoc::present_control` 交给 GUI 宿主，headless 返回结构化错误（与 `export` 同策略）。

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
| `color` | color | Shape / Text / Freedraw / Chart | Shape=描边色（联动跟随填充与跟随文字的 RGB，同 GUI）；Text=文字色且 `follow_stroke=false`；Freedraw=墨迹色；Chart=系列色（柱/折线/数据点） |
| `stroke_width` | number > 0 | Shape / Freedraw / Chart | Shape 描边宽 / Freedraw 基准笔宽 / Chart 折线宽（Line）或柱描边宽（Bar） |
| `dash` | `"solid"\|"dashed"\|"dotted"` | Shape | 描边线型 |
| `fill` | color \| null | fillable Shape | 显式颜色 → `fill=Some` 且 `fill_follow_stroke=false`；null → 无填充并复位 `fill_style=solid` |
| `fill_style` | `"solid"\|"hachure"\|"crosshatch"\|"zigzag"\|"dots"` | fillable Shape 且有填充 | 仅最终 `fill` 非空时适用（旧态已有填充或同请求给 `fill`），否则不适用（`crosshatch` 与 `.prz` 内 serde 字面量同源） |
| `sloppiness` | `"off"\|"architect"\|"artist"\|"cartoonist"` | Shape / Chart | 手绘抖动档（Chart 仅切抖动档，不改 `seed`） |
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
| `name` | string \| null | Frame | 画框名称；首尾空白裁剪，空串或 null 清除名称（与 `Item::set_frame_name` 同源） |
| `width` / `height` | number > 0 | Frame | 画框有效尺寸（画布 px = `base_size × scale`）；**左上角锚定**（`x`/`y` 语义的不旋转外框左上角保持不动，改右/下边界），单独给一轴时另一轴保持当前有效尺寸；写入 `base_size` 并把 `scale` 归一到 1，同时解除 `follow_global_ratio`（显式尺寸覆盖全局，同 GUI 套用预设） |
| `chart_type` | `"bar"\|"line"` | Chart | 图表类型 |
| `labels` | string[] | Chart | 类别标签（与 `values` 一一对应）；最终 `labels` 与 `values` 必须等长且至少 1 项；只改一侧时长度须与另一侧现状一致，要改数据点数需同请求同时给 `labels` 与 `values` |
| `values` | number[]（有限数，可负） | Chart | 单系列数值；约束同 `labels` |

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
- Chart 数据不变量在 `props::plan` 按**最终状态**校验（旧值 + 本次字段合并后）：
  `labels.len() == values.len()` 且 ≥ 1（错误 `chart needs at least one data point` /
  `labels (N) and values (M) lengths differ`），`values` 每项必须有限；某图表目标已写入的
  数据校验失败 → 整次调用报错且不改任何目标。Chart 样式（`color`/`stroke_width`/
  `sloppiness`）与数据同批写回一条 `SetChart` 快照命令。
- Frame `width`/`height` 锚定与归约：最终尺寸 = 请求值或当前 `base_size × scale`，将
  `base_size` 置为新尺寸、`scale=(1,1)`，再以 `transform_with_top_left` 保持原
  `unrotated_top_left`（等价于 `x`/`y` 字段口径，旋转画框同样不漂移）；若该画框原本
  `follow_global_ratio=true`，同批把其置 `false`。命令组合：`SetFrameSize` +
  `SetFrameFollowGlobal`（如有）+ `SetFrameName`（如有变化）装入同一条 `MultiCommand`；
  无变化不入栈。
- 多字段同请求按「每类命令一次批量快照」合成：`SetLink`、`SetStrokeStyle`、`SetShapeFill`、
  `SetSloppiness`、`SetRoundness`、`SetClosed`、`SetCurveType`、`SetArrowHeads`、
  `SetTextStyle`、`EditTextContent`、`SetFreedrawStyle`、`SetPixmapStyle`、`SetChart`、
  `SetFrameNumber`、`SetFrameName`、`SetFrameSize`、`SetFrameFollowGlobal`、
  `ReorderItems`/`ReorderRelative`、`SetGroup` 装入一条 `MultiCommand`。
- 仍明确未覆盖（后续批次见 `plan.md` §MCP 命令注册表迁移与操作补全）：Pixmap normalize
  字段（V5）、端点绑定/边标签/容器绑定（V4）、视口/演示控制（X2）、Frame
  `follow_global_ratio` 开关（V3 暂缓）。绘制类型的**创建**已由 C1 的 `add_line` /
  `add_elbow` / `add_polygon` / `add_freedraw` 覆盖；`update` 仍不改 `points` 等内部几何，
  创建参数与 `update` 字段表的全面对齐（样式/link）留给 C2。PNG/SVG 导出已由 §7.4 的
  独立 `export` 工具覆盖（不进 `update`）。

## 7. 操作注册表 `ops` 与文档操作命令（S2，2026-12-29）

> 借鉴「操作注册表」思路：把无交互状态、参数平铺、对应一条 undo 的文档操作收进
> core L1 的单一描述表 `preferz-core/src/ops/`（egui-free）。`OpsSpec` 同时携带面向
> LLM 的 `description` 与 `inputSchema`，并直接挂执行函数；`rpc::dispatch` 在 `run`
> 开头查表执行，MCP `tools/list` 从同一张表生成——**schema 与实现不再双写**。
> 核心 `Command` 仍是撤销原语；GUI 的拖拽预览/模态 UI 不进注册表。

```rust
pub trait OpsHost {
    fn session(&mut self) -> &mut Session;
    /// 宿主解码图片资产（仅创建类 `add_image` 需要；headless/测试宿主各自实现）
    fn load_image(&mut self, path: &std::path::Path) -> Result<RpcImage, String>;
    /// 导出选区/整画布为 PNG/SVG 文件（仅 `export` 需要；X1）。默认/headless 宿主报错，
    /// GUI 宿主经 `RpcDoc::export_image` 离屏渲染并写文件。
    fn export_image(&mut self, req: &ExportRequest) -> Result<ExportReply, String>;
}

pub struct OpSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: serde_json::Value,
    pub read_only: bool,
    pub destructive: bool,
    pub execute: fn(&mut dyn OpsHost, &serde_json::Value) -> Result<serde_json::Value, String>,
}
// preferz_core::ops::{all, find, OpsHost}
// rpc 层为所有 RpcDoc 提供 blanket impl（load_image / export_image 的 RpcError 取 message 文本），
// CLI / GUI / 测试文档自动成为宿主；后续需要新宿主能力时给 trait 加带默认实现的方法。
// RpcDoc::export_image 带默认实现（返回 headless 结构化错误），GuiDoc 覆盖之。
```

### 7.1 通用规则

| 规则 | 行为 |
|---|---|
| 目标解析 | `ids` 缺省/null 回退当前选区；显式 `[]` 或空选区 → 错误；重复 id 去重保序；显式 id 中任一不存在 → 错误 `no item with id <uuid>`。例外：`arrange` 的 `ids` 缺省表示**整场景**（排除绑定文本，与 GUI 一致） |
| 适用性 | 操作按 kind 跳过不适用目标（混选合法）；若某操作对全部目标都不适用 → 错误（不静默 no-op）。`arrange` 无目标时保持旧错误 `nothing to arrange` |
| 先校验后应用 | 参数类型/范围、目标存在性、crop 越界、preset 名称等在写入前校验完毕；任一错误不改文档、不入 undo |
| 单条 undo | 一次调用至多一条命令（多命令类操作装入一条 `MultiCommand`）；无实际变化不入栈，计数返回 0 |
| 与 update 同源 | `group` / `z_order` / `crop` 与 `update` 对应字段共用 `props::plan_group` / `props::plan_z_order` / `props::plan_crop_change`；画框预设几何与 GUI 共用 `item::frame_preset_spec` / `item::frame_geom_for_preset` |

### 7.2 操作清单

| op | 参数 | 语义 | 返回 |
|---|---|---|---|
| `move` | `ids?`、`dx`、`dy`（必填有限数） | 沿画布向量平移；与旧 `move` 等价（迁移） | `{moved, dx, dy}` |
| `rotate` | `ids?`、`angle`（度，必填有限数） | 相对旋转增量（屏幕坐标顺时针为正）；绕全部参与目标视觉包围盒（AABB 并集）中心的**公共中心**刚体旋转（单目标即绕自身视觉中心）；自由 Text 可旋转；绑定文字随容器 → 跳过 | `{rotated, angle}` |
| `scale` | `ids?`、`factor`（>0 有限数） | 等比缩放，绕参与目标公共视觉中心：普通项 `scale *= factor` 且 `pos` 绕中心缩放；自由 Text 改 `font_size`（夹在 `TEXT_FONT_SIZE_MIN..MAX`）并随中心缩放位置；绑定文字跳过；`factor=1` 不入栈 | `{scaled, factor}` |
| `flip` | `ids?`、`axis: horizontal\|vertical` | 切换目标翻转开关（绝对布尔见 `update.flip_h/flip_v`）；Text 无镜像语义 → 跳过，全为 Text 时报错；实现走 `FlipItems`（undo 自反） | `{flipped, axis}` |
| `crop` | `ids?`、`crop: {x,y,width,height} \| null`（必填键） | 与 `update.crop` 同语义（原图像素坐标、越界报错、整图归一 null、保持可见区原位）；仅作用于 Pixmap 目标，跳过其余；每项 `CropItems` 装入一条 `MultiCommand` | `{cropped}` |
| `normalize` | `ids?`、`mode: width\|height\|area`、`target?`（>0） | 仅作用于 Pixmap 目标（跳过其余；无 Pixmap 报错）；`target` 缺省取首个目标当前宽度/高度/面积（显式 `ids` 按给出顺序，选区按 z 升序取首个），此时需 ≥2 个 Pixmap 目标；用 `NormalizeItems`（等比缩放、不改位置）；无变化不入栈 | `{normalized, target}` |
| `arrange` | `ids?`、`mode?: linear\|grid\|optimal`（默认 optimal）、`spacing?`（默认 16）、`x?`、`y?` | 同旧 `arrange`（迁移）：`ids` 缺省整场景且排除绑定文本；`x`/`y` 任一给出时布局左上角落在该点（缺省轴按 0），都不给保持参与项当前包围盒左上角；位移小于 1e-4 不记 | `{arranged}` |
| `group` | `ids?`、`action?: group\|ungroup`（默认 group） | `group`：全部目标编为一组（需 ≥2 目标，新组 id；已属别组则换组）；`ungroup`：仅解组已编组目标（其余忽略，无可解组则不入栈）；与 `update.group` 共用 `props::plan_group` | `{grouped}` 或 `{ungrouped}` |
| `z_order` | `ids?`、`mode: front\|back\|forward\|backward`（必填） | 与 `update.z_order` 共用 `props::plan_z_order`：多目标先按当前 z 排序；Frame 恒底层不参与（跳过；全为 Frame 报错） | `{reordered, mode}` |
| `frame_preset` | `ids?`、`preset` | `preset ∈ 16:9 / 16:10 / 4:3 / 3:2 / 1:1 / a4_portrait / a4_landscape`；仅作用于 Frame 目标（跳过其余；无 Frame 报错）。比例预设保持当前有效长边、中心锚定、scale 归 1；纸张预设固定像素（A4 按 96 DPI：794×1123 / 1123×794）；同时解除「跟随全局比例」（`follow_global=false`），与 GUI `apply_frame_preset` 同语义；整批 `SetFrameSize` + `SetFrameFollowGlobal` 一条 `MultiCommand`；无变化不入栈 | `{applied, preset}` |
| `frame_renumber` | `ids?`、`number`（整数 ≥1，必填） | 目标必须恰好一个 Frame（否则报错）；与当前编号相同不入栈；否则走 `Scene::plan_frame_renumber` + `RenumberFrame`（编号冲突时其余画框顺移 +1，同 GUI 编号角标编辑） | `{renumbered, number, shifted}` |

- 未在 S2 迁移：`delete`、创建类 `add_*`（S3/C1 已迁，见 §7.3）、会话/文件类
  `open`/`save`/`list`/`select`（S4）、协议控制类 `undo`/`redo`/`ping`/`screenshot`
  等（不迁移，见 `plan.md`）。
- `update` 仍是多字段批量编辑的入口；独立 ops 是其对应能力的单一操作便捷入口（单参数、单条命令）。
- Frame 参与 `rotate` / `scale`（几何缩放一致；成员归属不重算）。
- 数值合法性：`angle`/`factor`/`dx`/`dy` 等非有限数报错；`factor <= 0` 报错。

### 7.3 创建类操作（C1 + S3，2026-12-29）

> S3：旧手写创建命令 `add_shape` / `add_text` / `add_item` / `add_mermaid` / `add_chart` /
> `add_image` 的 handler 与 schema 原样迁入 `ops/create.rs`（仍留在手写层只会造成
> schema 与实现双写，M4 的 `rect`/`circle` 漂移即先例）；行为、参数与返回不变。
> `add_image` 通过 `OpsHost::load_image` 调宿主解码（core 保持零 fileio 依赖）。
> C1：新增 4 个创建类 op（共享参数校验/归一化辅助，点列均以**画布坐标**传入）。

| op | 参数 | 语义 | 返回 |
|---|---|---|---|
| `add_line` | `points`（必填，≥2 组 `[x,y]`）、`closed?`（默认 false；true 需 ≥3 点）、`curve_type?`（`straight\|curved`）、`start_arrow?`/`end_arrow?`（`arrow\|triangle\|triangle_outline\|dot` 或 null；缺省无箭头）、`stroke?`、`stroke_width?`、`fill?`（仅 `closed=true` 可用） | 创建 `ShapeType::Polyline`：点归一化为 AABB 局部坐标、`transform.pos` = AABB 左上角、`base_size` = AABB 宽高（同 GUI 约定）；`fill` 显式给色 → `fill_follow_stroke=false`；开放线给 `fill` 报错、闭合线箭头按状保留但无视觉意义 | `{id}` |
| `add_polygon` | `points`（必填，≥3 组）、`curve_type?`、`stroke?`、`stroke_width?`、`fill?` | 闭合多边形（`ShapeType::Polyline` + `closed=true`），归一化/样式同 `add_line`；不接受箭头参数 | `{id}` |
| `add_elbow` | `points`（必填，恰好 2 组）、`start_arrow?`、`end_arrow?`（缺省 `"arrow"`，null 移除）、`stroke?`、`stroke_width?`、`roundness?`（0..1） | 正交连接器 `ShapeType::Elbow`（点归一化同上；路由由 `elbow_route` 从端点推导）；默认终点箭头与 GUI 箭头工具一致 | `{id}` |
| `add_freedraw` | `points`（必填，≥2 组）、`pressures?`（与 `points` 等长，每项 ∈ (0,1]）、`stroke_width?`（>0，默认 4.0）、`color?` | 徒手墨迹 `ItemKind::Freedraw`：`points` 为画布坐标（同 `Item::new_freedraw` 归一化）；`pressures` 缺省全 1.0；不做额外 Catmull-Rom 重采样（输入点列即中心线） | `{id}` |

- 通用校验：`points` 必须是 `[x, y]` 有限数字对；全点重合报错 `'points' must not all be
  identical`；`stroke`/`color`/`fill` 走 `props::parse_color`；`stroke_width` 非正/非有限
  报错；先全部校验再 `AddItem`（单条 undo），失败不改文档。
- 本批不接受的字段（`sloppiness` / `fill_style` / `link` 等）留给 C2「创建参数与 `update`
  字段对齐」；与既有创建命令一致，未识别键被忽略。
- 工具数：28 → **32**（手写 17 → 11，ops 11 → 21）。

### 7.4 `export`：PNG / SVG 导出（X1，2026-12-29）

> `export` 是注册表内唯一 app-op（不改文档、不入 undo）：目标解析、导出区域与像素上限
> 校验在 core L1（`scene::export_region` / `Scene::expand_export_ids` /
> `scene::MAX_EXPORT_PIXELS`），渲染与写文件在宿主。`RpcDoc::export_image` 默认实现返回
> headless 结构化错误；GUI 的 `GuiDoc` 覆盖为离屏收集 + 软件光栅化（PNG）/ 矢量生成
> （SVG），与 GUI 导出对话框共用离屏管线与 `theme.canvas_bg` 当前主题底色。工具数
> 32 → **33**（手写 11 + ops 21 → 22）。

| 参数 | 类型/取值 | 语义 |
|---|---|---|
| `format` | `"png"\|"svg"`（必填，大小写不敏感） | `png` = 离屏 tessellate + 软件光栅化编码；`svg` = 矢量生成（形状真矢量、Pixmap base64 内嵌、文字 `<text>` 近似、Frame 跳过，同 GUI 对话框） |
| `path` | string（必填，非空白） | 输出文件路径（原样写，不自动改扩展名、不创建父目录；相对路径按服务器进程工作目录解析）；写失败 → 错误 |
| `ids` | [uuid]（可选） | 目标 item；缺省/null：选区非空 → 选区，选区为空 → **整画布**（全部 item）；显式 `[]` → 错误 `'ids' must not be empty`；任一 id 不存在 → `no item with id <uuid>`。与 GUI 选区导出一致做**绑定文字双向联动**展开（容器 ↔ 绑定文本），去重排序 |
| `scale` | number（可选，PNG 专用） | PNG 输出倍率（输出像素 = `ceil(region × scale)`），默认 2，合法范围 `(0, 8]`；SVG 给非空 `scale` → 错误 `'scale' only applies to 'format': 'png'`（SVG 恒 1 画布 px = 1 SVG 单位） |
| `transparent` | bool（可选，默认 false） | `true` = 透明底（PNG alpha=0 / SVG 无底色矩形）；`false` = 当前主题画布底色（`theme.canvas_bg`，与 GUI 对话框默认一致） |

- 导出区域：目标 item 的 `bounding_rect()` 并集向外扩 `EXPORT_REGION_PADDING = 8`
  画布 px，宽高夹到至少 1px（与 GUI 选区导出共用 `preferz_core::scene::export_region`）。
- 尺寸保护：PNG 输出像素数（`ceil(w×scale) × ceil(h×scale)`）超过
  `MAX_EXPORT_PIXELS = 16_000_000` → 写文件前拒绝（`export size WxH exceeds the 16000000
  pixel limit; lower 'scale' or export fewer items`）；GUI 光栅化器保留同上限兜底。
- 返回：`{"path":"<原样>","format":"png"|"svg","width":W,"height":H,"bytes":N}`（外加
  `ok`/`cmd`）；PNG 的 W/H 为输出像素，SVG 的 W/H 为 viewBox 尺寸（`ceil(region)`），
  N 为文件字节数。
- 宿主与错误：不修改文档、不产生 undo、不依赖选区/undo 状态；GUI 模式经代理桥或进程内
  MCP 同步执行（UI 线程，阻塞至写文件完成）；headless 宿主（`CliDoc` 与测试宿主默认）
  返回结构化错误 `export requires a running GUI instance (headless mode has no renderer);
  open the PReferZ GUI first and call again through the proxy bridge`。参数/目标/像素上限
  校验失败在调用宿主前返回，宿主不被调用。
- 回归锚点：`ops::tests` 的 `export_*`（目标解析与选区/整画布回退、绑定文字展开、区域、
  参数透传、校验与像素上限、宿主错误透传）；GUI 单测 `export_image_to_file`（PNG 解码
  回读尺寸与像素、SVG 文本含 `<svg>` 与尺寸、透明/主题底）；`mcp_serve.rs` 的 GuiDoc 端到端；
  `tests/mcp.rs` 的 headless 结构化 isError。

### 7.5 `viewport` / `present`：视口与演示控制（X2，2026-12-29）

> X 批次第二项：把 GUI 的**会话态**（视口、演示模式）暴露给 agent，用于「摆好画面再看 /
> 一键演示」。两者都不改文档内容：`viewport` 只写 `Session.viewport`（不入 undo，不置脏），
> `present` 只切 GUI 的 `AppMode`（幻灯片快照取自画框）。
> `viewport` 在 core 直接执行（`ViewportState` 是 L1 类型），headless 同样可用；`present`
> 需要 GUI 窗口（全屏切换、逐帧适配、翻页过渡动画都在 binary 层），走
> `RpcDoc::present_control`，headless 宿主返回结构化错误。

#### `viewport`

| 参数 | 类型/取值 | 语义 |
|---|---|---|
| `action` | `"zoom"\|"center"\|"fit"\|"reset"`（必填，大小写不敏感） | `zoom` 设绝对缩放；`center` 把视口中心移到画布点；`fit` 适配内容（90% 填充）；`reset` 回到 100% / 原点 |
| `zoom` | number > 0（`action: "zoom"` 必填） | 绝对缩放倍率（`1` = 100%）。套用交互范围 `[0.1, 10]` 钳制（同 GUI HUD 数字输入），实际生效值见返回 |
| `x` / `y` | number（`action: "center"` 必填） | 新的视口中心（画布坐标；`y` 向下为正）；视口缩放不变 |
| `target` | `"all"\|"selection"\|"ids"`（`action: "fit"` 可选） | 缺省：给了 `ids` 则 `ids`，否则 `all`。`all` = 全场景内容 AABB；`selection` = 当前选区；`ids` = 显式目标并集 |
| `ids` | [uuid]（`target: "ids"` 必填） | 参与 fit 的目标；空数组 / 任一 id 不存在 → 错误；`target` 非 `ids` 却给 `ids` → 错误 |

- 返回 `{"action":"<原样>","zoom":Z,"pan_x":X,"pan_y":Y}`（生效后的视口，`pan` 为视口
  中心在画布空间的坐标；与 `stats.viewport` 同口径）。
- `fit` 与 GUI 的 Shift+1 / Shift+2 同公式（`ViewportState::fit_to_content`，90% 填充），
  **不钳制** `[min_zoom, max_zoom]`（内容过大时 zoom 可低于 0.1）；空场景 / 空选区 /
  `target: "ids"` 但画布为空 → 错误 `nothing to fit ...`，视口不变。
- 视口是**会话态**：不入 undo、不置脏、不改 `sqlar` / items；保存 `.prz` 时随
  `metadata` 的视口字段落盘（与手工平移缩放同路径）。headless 也能改（`screen_rect`
  为占位 800×600），但只有 GUI 里能看到效果。
- 演示模式（`present` 激活）期间视口由当前幻灯片驱动，`viewport` 的改动要退出演示后才可见。

#### `present`

| 参数 | 类型/取值 | 语义 |
|---|---|---|
| `action` | `"start"\|"exit"\|"next"\|"prev"\|"goto"\|"status"`（必填，大小写不敏感） | 进入 / 退出演示、翻页、跳页、查询状态 |
| `index` | integer ≥ 1（`action: "goto"` 必填） | 目标页码（**1 基**，与右下角页码 `1 / N` 一致）；越界 → 错误 |

- 幻灯片 = `frames_by_number()` 中宽高均 ≥ 10 画布 px 的画框；`start` 时快照页序与每页
  成员（成员 = 完全落在画框内的非画框元素），演示中不随文档改动刷新（同 GUI）。
- `start`：无合格画框 → 错误 `cannot start the presentation: no frame is at least 10x10
  canvas px`；已激活时幂等（不重排页序）。进入后窗口切全屏，视口逐帧过渡到第 1 页。
- `exit`：未激活时幂等；恢复进入前的视口与窗口（全屏关闭）。
- `next` / `prev`：未激活 → 错误 `presentation is not active ...`；首尾页再翻是 no-op
  （返回同一页码）。
- `goto`：未激活 → 错误；`index` 越界 → 错误 `'index' must be between 1 and N`。
- `status`：只读查询，不改任何状态。
- 返回统一为 `{"active":bool,"index":I,"count":N}`：`index` 为当前页码（1 基，未激活为 0），
  `count` 为可用幻灯片总数（未激活时也给出，便于先探页数再演示）。
- 宿主与错误：`RpcDoc::present_control` 默认实现返回 headless 结构化错误
  `presentation requires a running GUI instance (headless mode has no window); open the
  PReferZ GUI first and call again through the proxy bridge`；GUI 的 `GuiDoc` 转发到
  `PReferZApp::present_control`（`present.rs`），与键盘 `F5` / PageUp/PageDown 同源。

### 7.6 回归测试锚点（S2 / C1 / X1 / X2）

- `ops` 单测：注册表名称唯一且字典序、每个 op 的 schema 为 object 且 `description` 非空、
  `dispatch` 能命中每个 op 名；各 op 行为（含 `ids` 回退选区、去重、缺失 id 报错、
  混选跳过、全不适用报错、单条 undo 回滚、无变化不入栈、错误不改文档）；
  `add_shape` / `add_text` / `add_item` / `add_mermaid` / `add_chart` / `add_image` 迁移后
  行为不变；`add_line` / `add_polygon` / `add_elbow` / `add_freedraw` 的点列归一化、
  样式与参数校验（点数下限、闭合线 `fill`、箭头枚举、`pressures` 长度/范围）。
- schema↔实现一致性：`tools.rs` 遍历 ops 生成工具，断言 `tools/list` 含全部注册表 op 且
  与 `ops::all()` 一一对应；`add_shape` schema 枚举/别名与实现一致。
- 集成 `crates/preferz/tests/mcp.rs`：新 op 经 `tools/call` 端到端（至少 `rotate`/`crop`/`z_order`，
  以及创建类 `add_line`/`add_freedraw` 等）；`export` headless 返回结构化 `isError`
  （空画布报 `nothing to export`，有 item 报 GUI 指引），会话存活。
- X2 锚点：`ops/tests.rs` 的 `viewport_zoom_center_fit_reset_and_validation`（zoom 钳制、
  center 改 pan、fit all/selection/ids 与空内容报错、reset、返回字段）与
  `present_actions_route_to_host_and_validate`（动作解析、goto 页码校验、宿主错误透传、
  未实现宿主报 headless 指引）；GUI 侧 `present.rs` 单测
  `present_control_start_exit_navigate_and_status`（无画框报错、start/next/prev/goto/status
  页码语义、退出后视口还原）；集成 `tests/mcp.rs` 的 `viewport_tool_controls_session_view`
  与 `present_headless_reports_structured_error`。

## 8. 回归测试锚点

- 单测（core）：`preferz-core/src/rpc/mcp.rs` tests（版本协商、通知静默、ping 分栈、
  discover、`-32022` 及 `error.data`、现代 `_meta` 校验、`precheck_classifies_requests`、
  `every_success_result_carries_server_info_meta`、`tools/list` 排序与缓存字段、
  `tools/call` 往返/isError/未知工具）；`tools.rs` 的
  `add_shape_schema_matches_implementation` 与 `update` schema 字段覆盖测试；
  `update.rs` 的 update 全字段/副作用/错误策略单测（含几何 `geometry_*`、`pixmap_crop_*`、
  `chart_*`、`frame_*`）；`ops/tests.rs` 的注册表契约与各 op 行为（含 `export_*`）；
  `props.rs` 的 `field_specs_are_unique_and_described`、`shared_rule_helpers_match_rpc_and_gui_semantics`；
  `dispatch.rs` 的
  `add_shape_accepts_documented_aliases_and_canonical_names`。
- 单测（GUI）：`preferz_app/mcp_serve.rs` 的
  `gui_poll_mcp_screenshot_interception_shares_protocol_validation`（直接驱动 `poll_mcp`：
  通知静默、版本错 `-32022` 带 data、缺 `clientCapabilities` `-32602`、`id:null` `-32600`、
  合法现代/旧栈截图入队）与 `screenshot_frames_are_valid_mcp_results`（截图帧 `_meta`）；
  `export_dialog.rs` 的导出图像单测（PNG 解码、SVG 文本、透明/主题底、失败不写文件）；
  `mcp_serve.rs` 的 GuiDoc `export` 端到端（经 `tools/call` 写文件）。
- 集成：`crates/preferz/tests/mcp.rs`（旧栈全流程、新栈 discover + `_meta` 校验、坏帧鲁棒、
  代理桥与降级、`update` 端到端、`update` Chart/Frame 字段端到端、`ops_registry_tools_end_to_end`、
  `creation_ops_end_to_end`、`export_headless_reports_structured_error`、`viewport_tool_controls_session_view`、
  `present_headless_reports_structured_error`）。
- 契约一旦变更，先改本文件再改代码与测试。
