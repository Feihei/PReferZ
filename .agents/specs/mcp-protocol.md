# MCP 服务端协议契约（2026-07-28 双栈）

> 状态：现行契约（2026-12-29 复审立稿，M1–M4 已全部落地；同日增补 §6 通用 `update` 工具、
> §7 操作注册表、§7.4 X1 `export` 导出工具、§7.5 X2 `viewport` / `present` 视口与演示控制、
> §7.6 S4 会话/文件命令入表与 `select` 补全（含 V5 `additive`）、§7.7 X3 `copy` / `paste` 剪贴板工具；
> §6.3 V4 绑定字段：`label` / `start_binding` / `end_binding` / `container_id`；
> §7.10 C2 创建参数与 `update` 字段表对齐：`link` / 样式 / 绑定等共享字段同源复用）
> 依据：MCP 官方规范 `2026-07-28`（schema / basic/index / basic/versioning /
> basic/transports/stdio / server/discover / server/tools / server/utilities/caching）
> 代码锚点：`crates/preferz-core/src/rpc/mcp.rs`（协议核心，宿主无关）、
> `crates/preferz-core/src/rpc/tools.rs`（手写工具表 + `ops` 注册表合并）、
> `crates/preferz-core/src/ops/`（操作注册表：schema 与执行同源）、
> `crates/preferz-core/src/rpc/update.rs`（通用属性更新命令）、
> `crates/preferz/src/cli/mcp.rs`（headless stdio / 代理桥分帧）、
> `crates/preferz/src/preferz_app/mcp_serve.rs`（GUI 侧连接、截图拦截与导出宿主实现）
> 实施批次记录见 [`../CHANGELOG.md`](../CHANGELOG.md)（MCP 协议合规修复 M1 / M2–M4、U、S/V/C/X 各节）。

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
| `tools/list` | 两栈 | 34 工具按**字典序**确定性排列；结果带 `resultType`、`ttlMs`、`cacheScope`，以及统一的 `_meta.serverInfo` |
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

- 26 个工具（X3 / S4 后；2026-12-31 C 合并后）：7 个手写非注册表工具（`delete` `new`
  `redo` `screenshot` `stats` `undo` `update`）+ 19 个 ops 注册表工具——S2 的 9 个文档操作
  （`arrange` `flip` `frame_preset` `frame_renumber` `move` `normalize` `rotate` `scale`）、
  创建类 2 个（`add`：`kind` 枚举 9 值，§7.3/§7.12；`add_raw`：裸 `ItemKind` 逃逸舱）、
  X1 的 `export`（§7.4）、X2 的 `present` / `viewport`（§7.5）、X3 触发 S4 迁入的
  `list` `open` `save` `select`（§7.6）与 X3 的 `copy` `paste`（§7.7）；原独立
  `crop` / `group` / `z_order`（2026-12-31 移除，§7.11）与 10 个 `add_*`（同日并入
  `add`，§7.12）均不再单列。工具按名称字典序输出；`readOnlyHint` 只给只读工具，
  `destructiveHint` 只给 `delete`。
- 工具 schema 必须与实际接受参数一致：`add` 的 `inputSchema` 是**平铺 union**——`kind`
  枚举 + 各 kind 字段各声明一次，共享字段 clone 自 `props::field_specs()`（与 `update`
  同源），`required: ["kind"]`、`additionalProperties: false`；kind 专属必填条件与
  适用字段表在运行期校验（§7.3）。`tools.rs` 的 `add_schema_matches_implementation`
  以每个 kind 的最小合法参数回投 `dispatch`，并断言旧别名 `stroke`/`width`/`height`
  与旧 `add_*` 工具名不再出现。`update` 接受的全部字段（见 §6）同样逐一在
  `inputSchema.properties` 中声明，未知字段由 dispatch 拒绝。
- `tools/call` 直投 `rpc::dispatch`：`name` 当 `cmd`，`arguments` 当请求体，共享 undo 通道。
  注册表工具（§7）的 `description` / `inputSchema` / `annotations` 直接取自
  `ops::all()`，与 dispatch 查表执行同源，不再在 `tools.rs` 手写。
- `screenshot` 在 GUI 侧被提前拦截（`mcp_serve.rs::parse_screenshot_intent`），拦截前调用
  与主路径同源的 `rpc::precheck`：无 `id` 通知与 `notifications/*` 交回 `handle_message`
  静默丢弃（空串回包、不写协议帧）；版本错 / 缺现代 `_meta` 必填 / `id:null` 交回主路径回
  标准错误帧（`-32022` 带 `data`、`-32602`、`-32600`）；只有 `Precheck::Proceed` 的合法
  截图才入截图队列。headless 无渲染器，恒回结构化 `isError`。
- `export`（X1，§7.4）与 `copy` / `paste`（X3，§7.7）不走截图两拍旁路：作为普通 ops
  请求同步经 `handle_message` / `dispatch` 执行；`export` 的 headless 宿主返回结构化错误，
  `copy` / `paste` 在 headless 也可执行（使用文档宿主内存剪贴板缓冲）。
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
| `label` | string \| null | 线性 Shape（Polyline / Elbow） | 边标签；string 写入（空串归一为 `None`）、null 清除；落在当前线段中点，随端点/路由跟随。矩形族 / 闭合矩形类不支持（给了报不适用） |
| `start_binding` / `end_binding` | `null` \| `"<uuid>"` \| `{"target":"<uuid>","anchor"?:[x,y]}` | 线性 Shape（Polyline / Elbow） | 起点 / 终点绑定；`null` 解绑（端点位置留在原地）；UUID 字符串或 `{target}` 为自动锚点（离另一端最近轮廓点，解析后固化为局部锚点）；`anchor: [x,y]` 为目标局部坐标显式锚点 |
| `container_id` | string(UUID) \| null | Text | 绑定到封闭形状容器（`shape_can_host_text`：矩形/椭圆/菱形或 `closed` 的 Polyline；Elbow 不可）或解绑为自由文本（null）。只改 `container_id` |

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
  `SetShapeLabel`、`SetTextContainer`、`EditShapePoints`（V4，`preview_applied=false`）、
  `ReorderItems`/`ReorderRelative`、`SetGroup` 装入一条 `MultiCommand`。
- 仍明确未覆盖：Frame `follow_global_ratio` 开关（V3 暂缓，不实现）。绘制类型的**创建**已由 C1 的
  `add_line` / `add_elbow` / `add_polygon` / `add_freedraw` 覆盖；`update` 仍不改 `points`
  等内部几何，创建参数与 `update` 字段表的对齐（样式/link 等）已由 C2 在适用创建 op 上
  落地（见 §7.10）。Pixmap normalize、PNG/SVG 导出与视口/演示控制分别由独立的
  `normalize`（§7.2）、`export`（§7.4）、`viewport` / `present`（§7.5）工具覆盖，
  不重复塞进 `update` 字段（V5 随 X3 闭环）。

### 6.3 V4 绑定字段细则（2026-12-29）

> 三类绑定字段沿用 §6.1 的**先完整校验、单 `MultiCommand` 一条 undo、不适用字段在无目标支持时
> 报错**语义。端点绑定与 `container_id` 不适用时混选处理与现有字段一致（只作用于支持的 kind 子集，
> 支持的子集内若目标 id 不合法则整次报错且不改文档）。`props::field_specs` 驱动 schema。

- **`label`（`SetShapeLabel`）**：
  - 仅 `ShapeType::Polyline`（直线/箭头/折线均为 Polyline）与 `ShapeType::Elbow` 支持——与
    GUI `draw_edge_label` 渲染条件一致；矩形族不适用（全矩形族目标报
    `field 'label' does not apply to the target items (kinds: shape)`）。
  - 值 `string`（写入，若为空串 `""` 归一为 `None`）或 `null`（清除）；其它类型报
    `field 'label' must be a string or null`。仅清/写实际有差异的项入 `SetShapeLabel::new_batch`
    （新增命令，普通快照 redo/undo，`skip_first_redo` 默认 false）。
- **`start_binding` / `end_binding`（端点绑定，复用 `EditShapePoints`）**：
  - 参数解析（`BindingInput { target: ItemId, anchor: Option<(f32,f32)> }`，存于
    `Option<Option<BindingInput>>` 以区分「未给」与「`null` 解绑」）：
    - `null` → 解绑（清对应绑定字段，**端点当前位置不动**）；
    - string → 目标 UUID 简写，等价 `{"target": s}`（非法 UUID 报错）；
    - object：仅允许 `target`（必填 string UUID）与 `anchor`（可选 `[x, y]` 有限数二元数组或
      `null`），未知 key / 缺 `target` / `target` 非字符串 / `anchor` 非 2 元有限数数组均报错；
    - 其它 JSON 类型报错（错误消息带字段名 `'start_binding'` 或 `'end_binding'`）。
  - 适用 kind：仅 `Polyline` / `Elbow`（`points` 长度需 ≥2，否则跳过该目标）。
  - 目标资格（与 GUI `binding_target` 完全同源，复用 `snap::is_bindable` 且非 `is_bound_text`）：
    `Rectangle` / `Ellipse` / `Diamond` 形状、`Pixmap`、`Frame`、`Chart`、**未绑定的自由 `Text`**
    可作绑定目标；`Polyline` / `Elbow` 连接器、`Freedraw`、已挂在容器上的绑定文字均不可作目标。
    目标不存在报 `no item with id <uuid>`；目标不可绑定报含目标 id 与 `not a valid binding target`
    的错误。因不可作目标的 kind 不含线类，自绑定天然被排除。
  - 锚点坐标与端点几何（**单独设计的核心口径**）：
    - `anchor` 的单位是**目标局部坐标**（`Item::local_to_canvas` 的输入空间，与 `EndpointBinding.anchor`
      字段及 `Scene::resolve_bindings` 完全一致；例如未缩放 100×60 矩形右边缘中点为 `[100, 30]`），
      映射到画布用 `target.local_point_to_canvas((ax, ay))`（随目标平移/缩放/旋转联动）。
    - 显式 `anchor` 不强制裁剪到轮廓内，原样存储 `anchor: Some((ax, ay))`；未给 `anchor`（或 `null`）
      时以**该线另一端点当前画布位置**为查询点，用 `snap::nearest_outline_point(target, query)` 求
      最近轮廓点 `np`，并把 `target.canvas_to_local_point(np)` 固化为 `anchor: Some(local)`（与 GUI
      拖拽落绑存 `Some(local)` 一致，避免目标移动时沿边滑动）。
    - 线端点的线局部新坐标用 `line.canvas_to_local_point(np)` 计算（在局部 `Scene` 克隆 `sim` 上
      先写绑定再改 `points[idx]` 并调 `set_line_points` 同步 `base_size`，Elbow 调
      `sim.refresh_elbow_axis`）。同请求同时给 `start_binding` 与 `end_binding` 时在 `sim` 上按先起点后
      终点顺序在同一副本上依次应用，再统一取回最终快照，保证一条线只占一条点集快照命令。
    - 命令快照：`EditShapePoints::new(id, old_points, new_points)` + `with_binding_change(old_s, new_s, old_e, new_e)`
      + `with_elbow_axis_change(old_axis, new_axis)` + **新增 `with_preview_applied(false)`**
      （`EditShapePoints` 新增 `preview_already_applied` 字段，默认 `true` 保持 GUI 预览拖拽路径行为
      不变；RPC 传 `false` 让 push 正常 `redo` 应用）。redo 写新 points（同步 `base_size`）/新绑定/新
      axis，undo 对称还原旧 points/旧绑定/旧 axis，与几何、标签等其它 update 命令同进一条 `MultiCommand`。
  - 与其它字段联动：`MultiCommand` 中 `EditShapePoints` 排在 `TransformItem` 之前执行；若同一次
    `update` 平移了**绑定目标本身**（如 `ids` 同时含目标与连线并给 `x`/`y`），后续 `TransformItem`
    的 `apply_transform` 会调 `scene.resolve_bindings` 自动把已绑定端点推到目标新位置的锚点处
    （锚点分支幂等），最终端点仍落在目标新位置的同一锚点上。不针对「同一请求同时旋转被绑线与其
    目标」的多元素混合变换做额外坐标重投影（端点快照按调用前 `sim` 几何求解）。
- **`container_id`（`SetTextContainer`）**：
  - 仅 `Text` 支持（`container_id` 字段本身只在 `ItemKind::Text` 上）；值为 string UUID 或 `null`，
    非字符串非 null 报 `field 'container_id' must be an item UUID string or null`，非法 UUID 报错。
  - 目标容器必须存在（不存在报 `no item with id <uuid>`）且满足 `target.shape_can_host_text()`
    （矩形 / 椭圆 / 菱形，或 `closed == true` 的 `Polyline`；开放 `Polyline` 与 `Elbow` 不满足），
    否则报含 `cannot host text` 的错误。文本不能作容器（`shape_can_host_text` 恒 false），无自指风险。
  - 只改 `container_id`（不改 `transform.pos` / `color` / `follow_stroke` / 对齐）：绑定后由渲染器按
    容器包围盒 + `align_h`/`align_v` 自动排版；解绑后自由文本按既有 `transform.pos` 落位。值无变化不入命令。
  - 新增 `SetTextContainer::new_batch`（快照 `(id, old_cid, new_cid)`，`Item::set_container_id` 写回）。
- **回读与 schema**：
  - `list` 摘要（`ops/session.rs` `summarize_item`）对非空 `label` / `start_binding` / `end_binding`
    在 Shape 摘要中附带输出（绑定序列化为 `{"target": "<uuid>", "anchor": [x, y] | null}`）；Text 摘要
    已有 `container` 字段。`list(full: true)` 的完整 JSON 亦含 `kind` 内原始字段。
  - `update` 工具 `description` 增加 edge labels / endpoint bindings / text container binding，并删去
    「not supported yet」尾句；`field_specs` 新增 4 个字段名（`label` 与既有 `labels` 互不影响），
    `tools.rs` 字段集合断言同步补入这 4 个名字。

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
    // S4 / X3 起新增（均带默认实现，RpcDoc blanket impl 转发同名方法）：
    // open_path / save_path -> Result<_, RpcError>（保留 document_busy 等 code）
    // clipboard_items / set_clipboard_items -> Result<_, RpcError>（X3 copy/paste）
}

pub struct OpSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: serde_json::Value,
    pub read_only: bool,
    pub destructive: bool,
    // S4（X3）起错误类型由 String 改为 RpcError，以透传 document_busy / document_changed。
    pub execute: fn(&mut dyn OpsHost, &serde_json::Value) -> Result<serde_json::Value, RpcError>,
}
// preferz_core::ops::{all, find, OpsHost}
// rpc 层为所有 RpcDoc 提供 blanket impl（load_image / export_image 的 RpcError 取 message 文本；
// open_path / save_path / clipboard_* 直接透传 RpcError），CLI / GUI / 测试文档自动成为宿主；
// 后续需要新宿主能力时给 trait 加带默认实现的方法。
// RpcDoc::export_image 带默认实现（返回 headless 结构化错误），GuiDoc 覆盖之。
```

### 7.1 通用规则

| 规则 | 行为 |
|---|---|
| 目标解析 | `ids` 缺省/null 回退当前选区；显式 `[]` 或空选区 → 错误；重复 id 去重保序；显式 id 中任一不存在 → 错误 `no item with id <uuid>`。例外：`arrange` 的 `ids` 缺省表示**整场景**（排除绑定文本，与 GUI 一致） |
| 适用性 | 操作按 kind 跳过不适用目标（混选合法）；若某操作对全部目标都不适用 → 错误（不静默 no-op）。`arrange` 无目标时保持旧错误 `nothing to arrange` |
| 先校验后应用 | 参数类型/范围、目标存在性、crop 越界、preset 名称等在写入前校验完毕；任一错误不改文档、不入 undo |
| 单条 undo | 一次调用至多一条命令（多命令类操作装入一条 `MultiCommand`）；无实际变化不入栈，计数返回 0 |
| 与 update 同源 | `update.group` / `update.z_order` / `update.crop` 共用 `props::plan_group` / `props::plan_z_order` / `props::plan_crop_change`（原独立 `group` / `z_order` / `crop` 工具 2026-12-31 移除，见 §7.11）；画框预设几何与 GUI 共用 `item::frame_preset_spec` / `item::frame_geom_for_preset` |

### 7.2 操作清单

> **2026-12-31 移除**：`crop` / `group` / `z_order` 三个独立 op 原在此表，行为与
> `update.crop` / `update.group` / `update.z_order` 完全同义（共用 `props::plan_crop_change` /
> `plan_group` / `plan_z_order`），为工具表瘦身已从注册表与 JSONL/MCP 命令集删除——
> 改走 `update` 对应字段。见 §7.11。

| op | 参数 | 语义 | 返回 |
|---|---|---|---|
| `move` | `ids?`、`dx`、`dy`（必填有限数） | 沿画布向量平移；与旧 `move` 等价（迁移） | `{moved, dx, dy}` |
| `rotate` | `ids?`、`angle`（度，必填有限数） | 相对旋转增量（屏幕坐标顺时针为正）；绕全部参与目标视觉包围盒（AABB 并集）中心的**公共中心**刚体旋转（单目标即绕自身视觉中心）；自由 Text 可旋转；绑定文字随容器 → 跳过 | `{rotated, angle}` |
| `scale` | `ids?`、`factor`（>0 有限数） | 等比缩放，绕参与目标公共视觉中心：普通项 `scale *= factor` 且 `pos` 绕中心缩放；自由 Text 改 `font_size`（夹在 `TEXT_FONT_SIZE_MIN..MAX`）并随中心缩放位置；绑定文字跳过；`factor=1` 不入栈 | `{scaled, factor}` |
| `flip` | `ids?`、`axis: horizontal\|vertical` | 切换目标翻转开关（绝对布尔见 `update.flip_h/flip_v`）；Text 无镜像语义 → 跳过，全为 Text 时报错；实现走 `FlipItems`（undo 自反） | `{flipped, axis}` |
| `normalize` | `ids?`、`mode: width\|height\|area`、`target?`（>0） | 仅作用于 Pixmap 目标（跳过其余；无 Pixmap 报错）；`target` 缺省取首个目标当前宽度/高度/面积（显式 `ids` 按给出顺序，选区按 z 升序取首个），此时需 ≥2 个 Pixmap 目标；用 `NormalizeItems`（等比缩放、不改位置）；无变化不入栈 | `{normalized, target}` |
| `arrange` | `ids?`、`mode?: linear\|grid\|optimal`（默认 optimal）、`spacing?`（默认 16）、`x?`、`y?` | 同旧 `arrange`（迁移）：`ids` 缺省整场景且排除绑定文本；`x`/`y` 任一给出时布局左上角落在该点（缺省轴按 0），都不给保持参与项当前包围盒左上角；位移小于 1e-4 不记 | `{arranged}` |
| `frame_preset` | `ids?`、`preset` | `preset ∈ 16:9 / 16:10 / 4:3 / 3:2 / 1:1 / a4_portrait / a4_landscape`；仅作用于 Frame 目标（跳过其余；无 Frame 报错）。比例预设保持当前有效长边、中心锚定、scale 归 1；纸张预设固定像素（A4 按 96 DPI：794×1123 / 1123×794）；同时解除「跟随全局比例」（`follow_global=false`），与 GUI `apply_frame_preset` 同语义；整批 `SetFrameSize` + `SetFrameFollowGlobal` 一条 `MultiCommand`；无变化不入栈 | `{applied, preset}` |
| `frame_renumber` | `ids?`、`number`（整数 ≥1，必填） | 目标必须恰好一个 Frame（否则报错）；与当前编号相同不入栈；否则走 `Scene::plan_frame_renumber` + `RenumberFrame`（编号冲突时其余画框顺移 +1，同 GUI 编号角标编辑） | `{renumbered, number, shifted}` |

- 未入注册表的其余工具：会话/文件类 `open`/`save`/`list`/`select` 已在 S4（X3）迁入
  （见 §7.6）；`delete`、`new`、`stats` 与协议控制类 `undo`/`redo`/`ping`/`screenshot`
  仍不迁移（协议控制、依赖 GUI 上下文或非文档编辑操作，不纳入 ops 注册表）。
- `update` 仍是多字段批量编辑的入口；独立 ops 是其对应能力的单一操作便捷入口（单参数、单条命令）。
- Frame 参与 `rotate` / `scale`（几何缩放一致；成员归属不重算）。
- 数值合法性：`angle`/`factor`/`dx`/`dy` 等非有限数报错；`factor <= 0` 报错。

### 7.3 创建类操作：`add` / `add_raw`（C 合并，2026-12-31）

> S3（6 个旧手写创建命令）与 C1（4 个点列/连线创建 op）的 10 个 `add_*` 工具已于
> 2026-12-31 合并为单一 `add`（`kind` 必填枚举 + 平铺 union schema，决策见 §7.12）；
> `add_item` 逃逸舱改名 `add_raw` 独立保留。点列类（line / polygon / elbow / freedraw）
> 仍以**画布坐标**传入并归一化为 AABB 局部坐标（`transform.pos` = AABB 左上角、
> `base_size` = AABB 宽高，同 GUI `drag.rs` 约定）。`add_image` 经 `OpsHost::load_image`
> 调宿主解码（core 保持零 fileio 依赖）。

| kind | 必需 / 关键字段 | 语义 | 返回 |
|---|---|---|---|
| `shape` | `shape`（`rectangle\|ellipse\|diamond`）+ `w` + `h`；可选 `x`/`y`、`fill`、`roundness`（仅矩形）等 | 基本形状 `ItemKind::Shape`；`w`/`h` 必须 > 0；显式 `fill` → `fill_follow_stroke=false` | `{id}` |
| `text` | `text`；可选 `x`/`y`、`font_size`（默认 20）、`background`、`font_family`、`align_h`/`align_v` | 自由文本（颜色缺省 `[30,30,30,255]`） | `{id}` |
| `chart` | `data`（TSV/CSV）或 `labels`+`values`；可选 `chart_type`（`bar\|line`，默认 bar）、`x`/`y` | 单系列柱状/折线图（两列数据解析与 GUI 剪贴板同源） | `{id, points}` |
| `image` | `path`（绝对路径）；可选 `x`/`y`、`w`/`h`（单边按等比推导，缺省原始尺寸） | 导入图片为 `Pixmap`，宿主解码并登记资产 | `{id, width, height, w, h}` |
| `line` | `points`（≥2 组 `[x,y]`）；可选 `closed`（true 需 ≥3 点且允许 `fill`）、`curve_type`、`start_arrow`/`end_arrow`（缺省无箭头） | `ShapeType::Polyline`；点列归一化；开放线给 `fill` 报错 | `{id}` |
| `polygon` | `points`（≥3 组）；可选 `curve_type`、`fill` | 闭合多边形（`ShapeType::Polyline` + `closed=true`），不接受箭头参数 | `{id}` |
| `elbow` | `points`（恰好 2 组）；`end_arrow` 缺省 `"arrow"`（null 移除）；可选 `start_arrow`、`roundness`（0..1） | 正交连接器 `ShapeType::Elbow`，路由由端点推导 | `{id}` |
| `freedraw` | `points`（≥2 组）；可选 `pressures`（与 `points` 等长，每项 ∈ (0,1]）、`stroke_width`（>0，默认 4.0） | 徒手墨迹 `ItemKind::Freedraw`；`points` 即中心线（不重采样） | `{id}` |
| `mermaid` | `mermaid`（flowchart DSL）；可选 `x`/`y`（生成内容包围盒左上角）、`color`、`stroke_width` | 解析 + 分层布局，生成节点 Shape + 绑定 Text + Elbow 边，整批一条 `AddItems` undo | `{nodes, edges, ids}` |

- 通用校验：`kind` 必填且在枚举内；`points` 必须是 `[x, y]` 有限数字对、全点重合报错
  `'points' must not all be identical`；`color`/`fill` 走 `props::parse_color`；
  `stroke_width` 非正/非有限报错；先全部校验再 `AddItem`/`AddItems`（单条 undo），
  失败不改文档。
- 字段集合按 kind 严格校验：不在该 kind 允许集合内的键（含其它 kind 专属字段）报错
  `field '<name>' is not supported for kind '<kind>'`（旧别名 `stroke`/`width`/`height`
  附 `use 'color'/'w'/'h'` 提示）；共享字段（`link` / 样式 / `label` / 端点绑定等）与
  `update` 同源（§7.10/§7.12）。
- `add_raw`：参数 `item`（裸 `ItemKind` JSON，与 `.prz` 内 kind blob 同形）+ 可选
  `x`/`y`；样式直接写进 `item`，不提供共享字段（Frame 的唯一创建入口）。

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

### 7.6 S4：会话/文件与选择命令入表（X3 触发，含 V5 `select` 补全）

> S4 把 `open` / `save` / `list` / `select` 从 `dispatch.rs` 手写分支与 `tools.rs` 手写
> schema 迁入 `ops/session.rs`（`ops::all()` 24 → 28；手写工具 11 → 7，MCP 工具名集合
> 在这一步不变）。为让 `save` 迁移后保留 `code: "document_busy"` / `"document_changed"`
> 结构化错误码，`OpSpec::execute` 的错误类型由 `String` 统一改为 `crate::rpc::RpcError`
> （`From<String>` / `From<&str>` 保证既有 op 内部 `Result<_, String>` 辅助函数用 `?`
> 自动转换）；`dispatch` 命中 op 后直接透传该 `RpcError`，JSONL 失败响应与 MCP `isError`
> 文本内容里的 `code` 字段均不丢失。

- **宿主接口**：`OpsHost` 新增带默认实现的 `open_path` / `save_path`（返回
  `Result<_, RpcError>`），`RpcDoc` blanket impl 直接转发 `RpcDoc::open_path` / `save_path`；
  `open` / `save` 的执行委托宿主（GUI `GuiDoc` 与 headless `CliDoc` 的既有文件、写锁与
  磁盘签名逻辑零改动），`list` / `select` 只读写 `Session` 直接执行。
- **`open`**：参数 `path`（必填 string）；schema 与返回 `{path, items}` 不变，
  `read_only: false`、`destructive: false`。
- **`save`**：参数 `path`（可选 string；缺省/null 存当前文件，非 string 非 null 报错——
  比旧手写 `opt_str` 静默忽略非字符串更严格）；返回 `{path}` 不变；写锁被占返回带
  `code: "document_busy"` 的错误，磁盘被外部改动返回 `code: "document_changed"`。
- **`list`**：参数 `ids?`、`full?`（默认 false），返回 `{items}`（z 降序；`ids` 含不存在的
  id 报 `no item with id <uuid>`）不变；**`read_only: true`**（保留原 MCP `readOnlyHint`），
  `destructive: false`。空参数 `{}` 是合法调用。
- **`select`**（迁移 + 模式补全 + V5 `additive` 入 schema）：选区是会话态，**不入 undo、
  不置脏**；`read_only: false`、`destructive: false`（与旧手写一致）。返回
  `{"selected": <操作后的选区总数>}`（统一为 `scene.selection.len()`，与旧 `select_all`
  一致；非 additive 路径与旧返回值完全相同）。
  - `mode`（可选，大小写不敏感）：`replace`（默认；若未给 `mode` 而 `additive: true`
    则等价 `add`）/ `add` / `toggle` / `remove` / `all` / `none`。
  - `ids`：`replace` / `add` / `toggle` / `remove` **必填**数组（缺省/null 报
    `missing 'ids' array`；非法 UUID 在改选区前整体报错）；`all` / `none` **不得给**
    `ids`（非 null 的 `ids` 报错 `field 'ids' does not apply to mode '<mode>'`）。
    显式列表里的**不存在 id 沿用旧 `select` 语义跳过**（不报错），只操作场景内存活项。
  - 各模式语义：`replace` 先清空再选中 `ids`（`ids: []` = 全不选，向后兼容）；`add`
    保留原选区追加；`toggle` 翻转各目标选中态；`remove` 从选区移除 `ids`；`all` 清空后
    调 `Scene::select_all()`（**绑定文字不参与**，同 Ctrl+A）；`none` 清空选区。
    不自动扩展编组成员（与旧 `select` 按 id 精确选一致）。
  - `additive`（可选 bool）：V5 合并入 schema；非 bool 非 null 报错。若同时显式给了
    `mode`（非 null）且 `additive: true` 与 `mode` 不为 `add` 冲突 → 报
    `'additive' conflicts with 'mode'`；`additive: false` 仅作显式默认，不改 `mode`。
- **JSONL 兼容**：`{"cmd":"select_all"}` 与 `{"cmd":"deselect"}` 保留在 `dispatch` 作
  JSONL 便捷命令（返回 `{selected}`），仍**不**单独暴露为 MCP 工具（MCP 用
  `select` 的 `mode: "all"` / `"none"`）。`tools.rs` 描述同步去掉「全选要先 list 再 select」
  的旧绕行指引。
- **注册表通用测试调整**：`ops/tests.rs` 的注册表契约测试允许 `read_only: true` 的 op
  （当前仅 `list`），且 `list` 无参调用返回成功（其余 op 无参调用仍须报参数/目标错误）。

### 7.7 `copy` / `paste`：画布元素剪贴板（X3，2026-12-29）

> 目标：让 agent 能复制/粘贴画布上的已有元素（含跨 `.prz` 文档的粘贴：headless REPL 内、
> 或同一 GUI 窗口打开新文件后）。两者都进 ops 注册表（`ops/clipboard.rs`，`ops::all()`
> 28 → 30；MCP 工具总数 35 → **37**）。粘贴只针对**内部画布元素缓冲**（同步、确定性、
> 一条 undo）；系统剪贴板的外部图片文件列表 / 位图后台导入 / 两列数值转图表弹窗仍属于
> GUI 交互式 `Ctrl+V`，不在 MCP `paste` 内触发。

- **缓冲归属与宿主接口**：内部缓冲是宿主级状态（GUI 用既有 `PReferZApp.clipboard_items`，
  headless `CliDoc` 新增 `clipboard_items: Vec<Item>` 字段；跨 `open` / `new` 保留，
  支持跨文档复制粘贴；不写入 `.prz`）。`OpsHost` 新增带默认实现的
  `clipboard_items()` / `set_clipboard_items(items)`（返回 `Result<_, RpcError>`，默认报
  `clipboard is not supported by this host`）；`RpcDoc` 同名默认方法 + blanket impl 转发。
  `CliDoc` 与 core `TestDoc` 用内存 `Vec<Item>` 实现（headless 完整可用）；`GuiDoc`
  写缓冲复用抽出的 `PReferZApp::store_copied_items(items)`（原 `copy_selected` 的写缓冲 +
  单张 Pixmap 可见像素写系统剪贴板 + 采样 CB1 令牌 + flash 逻辑，`copy_selected` 改为
  收集后调用它，GUI 快捷键行为不变），读缓冲克隆 `app.clipboard_items`。

#### `copy`

| 参数 | 类型/取值 | 语义 |
|---|---|---|
| `ids` | [uuid]（可选） | 目标 id；缺省/null 回退当前选区。解析规则同 §7.1 `targets`：显式 `[]` 或空选区报错；重复 id 去重；任一显式 id 不存在报 `no item with id <uuid>` |

- 联动与排序：与 GUI `copy_selected` 一致做**容器 → 绑定文字**单向展开（复制封闭形状
  连带其绑定文字；画框不连带成员），按原 `z` 升序（同 z 按 id）排序快照；快照保存原位置、
  原 id 与原属性（`Item` 克隆共享 Pixmap 的 `texture_id` 资产引用，不复制像素字节）。
- 写缓冲：调用 `host.set_clipboard_items(items)`。GUI 宿主在单张 Pixmap 时同时把可见
  区域像素写入系统剪贴板（可粘到外部程序），并更新 `clipboard_token_at_copy`；headless
  只写内存缓冲。**不改选区、不改文档、不入 undo**；`read_only: false`、`destructive: false`。
- 返回 `{"copied": N}`（`N` = 实际入缓冲的快照数，含连带绑定文字）。
- GUI 宿主写入后触发 `ctx.request_repaint()` 让 flash 及时显示（`copy` 本身不改画布内容）。

#### `paste`

| 参数 | 类型/取值 | 语义 |
|---|---|---|
| `x` / `y` | number（可选，须**成对给出**） | 目标锚点（画布坐标）：粘贴内容 AABB 并集中心对齐到 `(x, y)`；只给一个报 `fields 'x' and 'y' must be given together`；非有限数报错 |

- 落位：省略 `x`/`y` 时偏移 `(10, 10)` 画布 px（与 GUI `paste_internal(None)` 无指针回退
  一致），避免与原件完全重叠；给了 `x`/`y` 时按缓冲内容包围盒中心整体平移到该点。
- 副本生成：`copy` 在入缓冲时按源场景剔除不完整组的 `group_id`（缓冲跨文档自包含，
  避免临时场景看不到组外成员而把部分组误判成整组），随后临时 `Scene` 装缓冲快照后调
  `Scene::duplicate_items` —— 分配**新 UUID**，复制集内的 `Text.container_id`、连线
  `start_binding`/`end_binding`、整组 `group_id` 重映射到副本 id，集外引用清空；`duplicate_items` 全部结果一次性
  通过 `AddItems`（`preview_applied = false`，**不预先手动入场景**）经 `session.push`
  提交，副本 `z` 按原相对顺序从当前 `scene.next_z` 起连续分配（置顶且不丢层序），
  **一步 undo 撤掉整批、redo 恢复同一批副本**。
- 选区：粘贴成功后清空选区并选中全部新副本（同 GUI 粘贴）。
- 校验与空缓冲：先解析校验 `x`/`y` 并读取缓冲，缓冲为空报
  `clipboard is empty (copy items first)` —— 任一失败不改场景、不改选区、不入 undo。
- 返回 `{"pasted": N, "ids": ["<新uuid>", ...]}`；`read_only: false`、`destructive: false`。
  Pixmap 副本沿用原 `texture_id`，保存时由现有 `live_textures` / 字节缓存机制正常写盘。

### 7.8 GUI MCP 文档脏标记补齐（X3 顺带修复）

`poll_mcp` 既有路径调用 `handle_message` 后直接回包，core 内 `session.push` 不经过
`PReferZApp::push_cmd`，导致经 MCP 成功执行的文档写操作（含新 `paste`）未置 `app.dirty`
与 autosave debounce。X3 给 `UndoStack` 增加单调递增的 `revision()`（每次 push /
实际执行的 undo / redo / clear 递增，不受容量或字节预算淘汰影响——栈长在淘汰时可能
不变），`poll_mcp` 非截图分支前后对比 `undo_stack.revision()`：非 `open`/`new` 复位
命令且 revision 变化时补调 `self.mark_dirty()` 并 `request_repaint()`；
`viewport` / `present` / `select` / `copy` / `export` / `list` / `stats` 不置脏。

### 7.9 回归测试锚点（S2 / C1 / X1 / X2 / X3 / S4）

- `ops` 单测：注册表名称唯一且字典序、每个 op 的 schema 为 object 且 `description` 非空、
  `dispatch` 能命中每个 op 名；各 op 行为（含 `ids` 回退选区、去重、缺失 id 报错、
  混选跳过、全不适用报错、单条 undo 回滚、无变化不入栈、错误不改文档）；
  `add` 各 kind（shape/text/mermaid/chart/image/line/polygon/elbow/freedraw）迁移后行为不变，
  点列类归一化、样式与参数校验（点数下限、闭合线 `fill`、箭头枚举、`pressures` 长度/范围）
  保持；`add_raw` 逃逸舱创建 Frame。字段严格校验见 §7.12。
- schema↔实现一致性：`tools.rs` 遍历 ops 生成工具，断言 `tools/list` 含全部注册表 op 且
  与 `ops::all()` 一一对应；`add` schema 的 kind 枚举逐项用最小参数回投一致，旧别名
  `stroke`/`width`/`height` 与旧 `add_*` 工具名不再出现。
- 集成 `crates/preferz/tests/mcp.rs`：新 op 经 `tools/call` 端到端（至少 `rotate` 与
  `update` 的 crop / z_order 字段——原独立 `crop` / `z_order` 工具 2026-12-31 移除，见 §7.11，
  以及创建类 `add(kind=line/freedraw/...)`）；`export` headless 返回结构化 `isError`
  （空画布报 `nothing to export`，有 item 报 GUI 指引），会话存活。
- X2 锚点：`ops/tests.rs` 的 `viewport_zoom_center_fit_reset_and_validation`（zoom 钳制、
  center 改 pan、fit all/selection/ids 与空内容报错、reset、返回字段）与
  `present_actions_route_to_host_and_validate`（动作解析、goto 页码校验、宿主错误透传、
  未实现宿主报 headless 指引）；GUI 侧 `present.rs` 单测
  `present_control_start_exit_navigate_and_status`（无画框报错、start/next/prev/goto/status
  页码语义、退出后视口还原）；集成 `tests/mcp.rs` 的 `viewport_tool_controls_session_view`
  与 `present_headless_reports_structured_error`。
- X3 / S4 锚点：`ops/tests.rs` 的 `select_modes_additive_and_v5_schema`（六种 mode、
  additive 兼容与冲突、all 跳过绑定文字、未知 id 跳过、非法参数不改选区、返回最终选区
  总数、schema 声明 `mode`/`ids`/`additive`）与 `session_ops_migrated_and_save_error_code_preserved`
  （open/save/list/select 命中 ops 表、list 只读与摘要、宿主 busy 错误经 `dispatch` 后
  JSONL 响应保留 `code`）、`copy_paste_bound_text_placement_and_undo`（容器连带绑定文字、
  成对 `x`/`y` 定位与默认 +10 偏移、新 id/组/端点绑定重映射、z 置顶、单条 undo 回滚与
  redo、空缓冲与单边坐标错误不改文档）；schema↔实现断言 `ops` 19 个 + 手写 7 个 =
  26 个工具（2026-12-31 删 3 个 redundant op、C 合并创建类后），`list` 的 `readOnlyHint` 为 true；`select` schema 覆盖 `mode`/`ids`/`additive`。

### 7.10 C2 创建参数与 `update` 字段表对齐（2026-12-29）

> **2026-12-31 C 合并后（§7.12）**：本节按 op 名（`add_shape` 等）与 `stroke`/`color`
> 别名的历史描述已由 §7.12 取代——统一为 `add(kind=...)`，`color` 为唯一颜色字段，
> 别名 `stroke`/`width`/`height` 删除，非适用字段由「忽略」改为报错，主题注入只按
> `add` 的 kind 分流。C2 的机制（共享字段 clone 自 `props::field_specs()`、`PropPatch`
> + `props::plan` 在临时场景预演、单条 `AddItem` undo）全部保留。

> 目标：创建时可直接带 `link` 与样式（及适用线类的 `label` / 端点绑定、线类的 `color`
> 对齐字段），创建后复用**同一份 `props::PropPatch` + `props::plan` 字段引擎**，不再为
> 创建另写一套会与 `update` 漂移的样式校验/联动逻辑。工具总数不变（当时 37 = 手写 7 + ops 30；
> 2026-12-31 瘦身后为 34 = 7 + 27，见 §7.11），
> 不新增工具名；所有既有参数、默认值、返回结构与报错文案保持不变。

- **同源预演机制（core L1 纯计算 + 单条 `AddItem`）**：
  1. 各创建 op 先用既有代码解析基础参数并构造 `item`（此时仍只使用既有基础参数，未带共享
     字段时行为逐字节不变）；从请求 JSON 中筛出该 op **C2 共享字段白名单**内的键组成
     子对象，非空则交 `props::PropPatch::parse` 解析（复用全部 `update` 类型/范围/颜色/
     枚举校验），为空则直接走原路径、零额外开销。
  2. 以 `scene.clone()` 建临时 `Scene`（含当前场景真实元素，供 `start_binding` /
     `end_binding` 的目标存在性与轮廓查找）并把构造出的 `item` 加入其中；调用
     `props::plan(&tmp, &[item.id], &patch)` 取得命令序列并在 `tmp` 上依次执行
     `cmd.redo(&mut tmp)`，从 `tmp` 回读 `item.id` 的最终快照（包含 `link`、样式副作用、
     `label` 与绑定后固化的端点 `points` / `base_size` / `transform`）。
  3. **只回读新 item 自身**，不把临时场景里对其他元素的任何副作用带回真实场景；真实
     `Session` 只 push **一条 `AddItem::new(final_item)`**（`skip_first_redo = false`）。
     因此创建（含全部共享字段样式）只占一步 undo：一次 `undo` 移除整个新元素，`redo`
     恢复完整样式快照，不需要 `MultiCommand` 叠加入栈。
- **错误原子性**：所有共享字段解析、适用性检查（`props::plan` 的 `supported` 检查）与
  绑定目标校验都在 push 之前完成；任一失败直接返回 `Err(String)`，真实场景、选区与
  undo 栈完全不变、不产生残留 item。共享字段「不适用」报错沿用 `props::plan` 原消息
  `field '<name>' does not apply to the target items (kinds: ...)`（例如椭圆给 `roundness`、
  无填充色只给 `fill_style`）。既有 base 参数校验仍最先执行并保留原文案（例如开放
  `add_line` 给 `fill` 仍报 `'fill' requires a closed line (set 'closed': true)`）。
- **base 已处理参数不进 `PropPatch`**：避免与构造器重复设置或误触 `update` 特殊语义。
  统一**不传给 `PropPatch`** 的键：
  - 所有 op：`x` / `y`（保留创建左上角 / 点列 AABB 语义，防止二次平移）、`width` / `height`
    （`add_shape` 中它们是 `w` / `h` 的既有别名，`update` 中则专属于 Frame）、
    `rotation` / `flip_h` / `flip_v`（几何变换，创建后用 `update` / `rotate` / `flip`）、
    `z_order` / `group`（创建后用 `update` 的 `z_order` / `group` 字段；原独立工具已移除）。
  - 各 op 的既有构造参数（下表「已由 base 处理（排除）」列）。`color` 在 `add_text` 与
    `add_freedraw` 上既是 base 参数又与 `update` 同名同义，直接走 base，不进 patch。

#### 各创建 op 的 C2 共享字段白名单

下表白名单字段的 JSON Schema **直接 clone 自 `props::field_specs()` 对应字段**（enum、
范围、颜色 `anyOf` 等自动与 `update` 同步；`color` 在允许 `stroke` 的 op 上于 description
末尾追加别名互斥提示）；各 op `description` 同步列出新增的共享字段名。

| op | C2 共享字段白名单（传给 `PropPatch`） | 已由 base 处理（排除） | 不纳入 / 边界 |
|---|---|---|---|
| `add_shape` | `link`、`color`（描边色 `stroke` 的 `update` 对齐名）、`dash`、`fill_style`、`sloppiness`、`roundness`（仅矩形适用，椭圆/菱形报错） | `stroke`、`stroke_width`、`fill`、`width`/`height`（`w`/`h` 别名） | `sloppiness` 取值与 `update` 一致（`off\|architect\|artist\|cartoonist`）；`dash`/`fill_style` 等同理 |
| `add_text` | `link`、`background`、`font_family`、`align_h`、`align_v` | `text`、`color`、`font_size` | 不含 `container_id`：绑定到已有容器若触发容器既有文字重排，其他绑定文字的位置副作用无法随单条 `AddItem` 提交；需绑定容器时先创建再 `update` `container_id` |
| `add_line` | `link`、`color`、`dash`、`fill_style`、`sloppiness`、`label`、`start_binding`、`end_binding` | `closed`、`curve_type`、`start_arrow`、`end_arrow`、`stroke`、`stroke_width`、`fill` | 不给 `roundness`（`update` 对 Polyline 亦不支持） |
| `add_polygon` | `link`、`color`、`dash`、`fill_style`、`sloppiness`、`label` | `curve_type`、`stroke`、`stroke_width`、`fill` | 闭合多边形按形状处理，不开 `start_binding`/`end_binding` |
| `add_elbow` | `link`、`color`、`dash`、`sloppiness`、`label`、`start_binding`、`end_binding` | `start_arrow`、`end_arrow`、`stroke`、`stroke_width`、`roundness` | `roundness` 沿用 base（0..1，默认 0） |
| `add_freedraw` | `link` | `color`、`stroke_width` | `color`/`stroke_width` 已与 `update` 同名同义，无需再经 patch |
| `add_chart` | `link`、`color`（系列色）、`stroke_width`、`sloppiness` | `chart_type`、`labels`、`values`（`data`/`labels`/`values` 源解析保持原样） | 仍只支持 `bar`/`line` 两种图表类型；`color`/`stroke_width`/`sloppiness` 是本批新增的 chart 样式入口 |
| `add_image` | `link`、`opacity`、`grayscale`、`crop` | `path`、`w`、`h` | `w`/`h` 等比换算与返回 `{id, width, height, w, h}` 不变；`crop` 用 `plan` 内 `plan_crop_change` 对原始像素尺寸求值 |
| `add_item`（不纳入） | — | 全部 | 裸 `ItemKind` JSON 逃生舱，样式应直接写进 `kind`，避免两套来源歧义 |
| `add_mermaid`（不纳入） | — | 全部（含既有 `stroke`/`stroke_width`） | 一次生成节点 Shape + 绑定 Text + Elbow 边的多类型批次，单一样式白名单无法区分作用对象；需样式时创建后用返回 `ids` 配合 `update` |

- **`stroke` 与 `color` 互斥规则**：在 `add_shape` / `add_line` / `add_polygon` /
  `add_elbow` 上，若请求同时包含**非 null** 的 `stroke` 与**非 null** 的 `color`，报错
  `fields 'stroke' and 'color' are aliases here; pass only one`，且不进入 patch 解析、
  不改场景。只给 `stroke`（显式 null 走 base 原有颜色解析报错）或只给 `color` 均合法；
  只给 `color` 时 base 用默认 `StrokeStyle` 构造，patch 再在 `tmp` 上设置 `stroke.color`
  并执行 `props::plan` 自带的描边联动逻辑（base 已显式给 `fill` 时 `fill_follow_stroke`
  已为 false，填充不随 `color` 改变）。
- **GUI 桥接主题默认注入防冲突（`mcp_serve.rs::inject_theme_defaults`）**：既有逻辑对
  `add_shape` / `add_mermaid` 在未给 `stroke`（或 `stroke: null`）时自动注入主题默认
  `stroke` 与 `stroke_width`。C2 后调用 `add_shape` 只传 `color` 时不得被注入的 `stroke`
  触发互斥报错：当 `add_shape` 的 `args` 含非 null 的 `color` 时，跳过向 `stroke` 注入
  主题色（`stroke_width` 缺省注入保持不变）；`stroke` 与 `color` 都缺省时照旧注入主题
  `stroke`。`add_mermaid` 与 `add_text` 的注入行为不变。
- **未识别键与未知共享字段**：未列进该 op 白名单的键（含其他 kind 的 `update` 字段、拼错
  的键）继续按既有创建契约忽略；白名单内字段一旦出现（含 `null`，语义同 `update`，
  如 `link: null` 即无链接、`start_binding: null` 即不绑定）即交给 `PropPatch` / `plan`
  按其规则校验与处理，不做静默丢弃。
- **测试锚点**：
  - core 单测（`ops/tests.rs`）：
    - `c2_create_shared_fields_match_update_and_single_undo`：对 8 个纳入 op 验证
      「base 创建 + 一次 `update` 带共享字段」与「创建时直接带共享字段」产物的 `link`
      与 `kind` 快照一致（比较前剔除随机 `seed` 与文本测量缓存 `measured_size` 字段）；
      对 `add_line` / `add_elbow` 额外验证 `start_binding`/`end_binding` 引用 id 与端点
      绑定锚点已固化；每次带共享字段的创建只让 undo 栈深 +1，一次 `undo` 移除新 item、
      一次 `redo` 恢复全部样式与 `link`；不给任何共享字段时既有创建行为与默认样式不变。
    - `c2_create_shared_fields_validation_atomic_and_schema`：`stroke`+`color` 同时非
      null 报互斥错误文案；椭圆 `roundness`、无填充只给 `fill_style`、非法 `color`/`link`/
      `sloppiness`/`opacity`、不存在的 `start_binding` 目标均报错，且每次失败后 `scene`
      item 数、undo 栈深与选区均不变；断言 8 个 op 的 `input_schema.properties` 含全部
      白名单字段且对应 schema 与 `props::field_specs()` 一致（`color` 除追加说明外 enum/
      anyOf 一致），`add_item`/`add_mermaid` schema 不含这些新增字段。
  - GUI 单测（`mcp_serve.rs`）：`theme_defaults_skip_stroke_when_color_given` 验证
    `add_shape` 只给 `color` 时注入后 `args` 无 `stroke`（`stroke_width` 仍注入），无
    `color` 时照旧注入 `stroke`，再经 `create::specs()` 对应 handler 或直接 JSON 驱动
    确认无互斥冲突。
  - 集成（`tests/mcp.rs`）：`c2_creation_style_fields_end_to_end` 经 `tools/call` 验证
    `add_shape` 带 `color`/`dash`/`fill_style`/`sloppiness`/`link` 一步创建并 `list` 回读、
    一次 `undo` 即移除、`add_chart` 带 `color`/`sloppiness` 生效、`stroke`+`color` 冲突
    返回 `isError: true` 且不产生残留元素、会话继续可用。

### 7.11 工具表瘦身：删除冗余 op + 压缩 schema 文本（2026-12-31）

> 动机：37 个工具的 `tools/list` 实测 48,827 B ≈ 12–13k tokens，随每次会话常驻上下文；
> 其中 12.1 KB 是跨工具**逐字节相同**的字段 schema（`add_*` 共享字段占 10.4 KB）。

- **B — 删 3 个与 `update` 完全同义的 op**：`crop` / `group` / `z_order` 从 `ops` 注册表
  移除（`ops/organize.rs` 整文件删除，`ops/pixmap.rs` 只留 `normalize`），JSONL 命令与
  MCP 工具同步消失——三者行为与 `update.crop` / `update.group` / `update.z_order` 完全
  等价（共用 `props::plan_crop_change` / `plan_group` / `plan_z_order`；`update` 的 40 字段
  表本身不动）。`update` 仍是多字段编辑入口；单参数便捷工具保留（`move` / `rotate` /
  `scale` / `flip` 的相对语义 `update` 的绝对字段不可替代）。工具 37 → **34**，ops 30 → **27**。
- **A — 压缩跨工具重复的字段描述**：`props::field_specs` 中在 `update` 与多个 `add_*`
  重复出现的字段描述缩短（`start_binding`/`end_binding`、`label`、`crop`、`container_id`、
  `x`/`y`、`link`、`width`/`height`、`labels`/`values`、`start_arrow`/`end_arrow`、`fill_style`、
  `stroke_width`），只保留约束与单位；`ids` 共享描述（15 处）与 `update` / `screenshot`
  工具描述缩短；`add_*` 描述里不再重复列举 schema 已声明的共享字段名
  （"Also accepts update-aligned fields: …" 改为 "Also takes the update-aligned fields in
  the schema."）。工具名、字段名、枚举值、默认值均不变。
- 实测（debug 二进制 `--mcp` 走 initialize + `tools/list`）：**48,827 → 43,157 B（-11.6%）**，
  其中 B −2.56 KB、A −3.11 KB。剩余大头是 `add_*` 之间仍重复的共享字段 schema（~9 KB）
  与 `update` 的字段表，属结构问题——治理方案见 §7.12（C 已于同日实施，34 → 26 工具）。
- 测试锚点：`tools.rs::has_thirty_four_tools_unique_and_sorted`（当时 7 + 27 = 34，C 后改名
  `has_twenty_six_tools_unique_and_sorted`）、`ops/tests.rs::registry_is_sorted_unique_and_every_op_is_dispatchable`
  （当时 `all().len() == 27`，C 后 19）、`rpc/mcp.rs` 的 tools/list 计数、`tests/mcp.rs`
  的 34 断言与 `ops_registry_tools_end_to_end`（crop / z_order 改走 `update` 字段，单条 undo 不变）。

### 7.12 C：创建类工具合并为 `add`（平铺 union，2026-12-31）

> 动机：A+B 后 `tools/list` 仍 43,157 B，其中 10 个 `add_*` 约 16 KB（共享字段 schema
> 逐份重复约 9 KB）。用户拍板做 C，并确认「使用面小、不做兼容层」（仓库内无依赖旧工具名
> 的 skill/脚本；下个版本 release note 标 breaking 即可）。

- **工具与命令**：`add_shape` / `add_text` / `add_line` / `add_polygon` / `add_elbow` /
  `add_freedraw` / `add_mermaid` / `add_chart` / `add_image` 合并为 `add`（必填 `kind`
  枚举 9 值，其余字段平铺）；`add_item` 改名 `add_raw`（参数 `kind` → `item`）。
  JSONL 与 MCP 同步替换（工具名即 cmd 约定不破）；旧命令直接 unknown command，不做别名。
- **schema（C1）**：`add` 为平铺 union——`kind` + 9 个 kind 专属字段（`shape` `w` `h`
  `points` `pressures` `data` `path` `mermaid`）+ 29 个共享字段；共享字段 clone 自
  `props::field_specs()`（与 `update` 同源，C2），每个只声明一次；`required: ["kind"]`、
  `additionalProperties: false`；kind 专属必填条件写在 `description` 并在运行期校验
  （不用 `oneOf`/`$ref`）。
- **字段统一（不做兼容）**：`stroke` 别名删除，统一 `color`（mermaid 的创建色也改
  `color`）；`width`/`height` 创建别名删除，统一 `w`/`h`；shape 值别名 `rect`/`circle`
  删除，仅 `rectangle`/`ellipse`/`diamond`。
- **严格字段校验**：每个 kind 有允许字段集合（`SHAPE_FIELDS` 等 = kind 专属 + 共享 +
  本地解析字段）；请求里出现不属于该 kind 的键（含其它 kind 字段）直接报错
  `field '<name>' is not supported for kind '<kind>'`（旧别名附 `use 'color'/'w'/'h'`
  提示），不再静默忽略；`cmd`/`req_id` 信封键跳过。共享字段仍按 C2 经
  `PropPatch::parse` + `props::plan` 在临时场景预演后随单条 `AddItem` 提交。
- **GUI 主题注入**：`mcp_serve.rs::inject_theme_defaults` 改为只匹配 `add`，按
  `arguments.kind` 分流：`shape`/`mermaid` 注入 `color`+`stroke_width`，`text` 仅注入
  `color`；`color` 显式存在（非 null）不覆盖；其它 kind 与旧行为一致不注入。
- **实测**（debug 二进制 `--mcp`，initialize + `tools/list`）：**43,157 → 32,313 B
  （-25.1%；相对最初 48,827 B 为 -33.8%）**；工具 34 → **26**（7 手写 + 19 ops），
  `add` 单工具 7,831 B（desc 880 + schema 6,844），`update` 7,641 B。
- **影响与测试**：旧 `add_*` 工具名在 JSONL、MCP、CLI `--help`、spec/README/AGENTS/
  CHANGELOG 全部同步；core 测试 helper/断言改走 `add` + `kind`；新增
  `tools.rs::add_schema_matches_implementation`（kind 最小参数逐项回投 + 旧别名/旧工具名
  消失）、`ops/tests.rs` 严格字段校验与 schema 同源断言、GUI 主题注入测试改写。
  下一版 release note 需把 `add_*` → `add` 标为 breaking。

### 7.13 描述文案二轮瘦身（2026-12-31，不改结构）

> 在 §7.12 的 26 工具 / 32,313 B 基础上只改文字层（工具 `description` 与字段 schema 的
> `description`），不动字段名、类型、枚举、默认值、校验与行为。

- **工具描述**：`add`/`update` 不再复述 schema 已声明的字段分类；`viewport`/`present`/
  `select` 的枚举值语义下沉到字段描述或压缩为短句；`paste`/`copy`/`export`/`frame_preset`/
  `normalize`/`list`/`save`/`arrange`/`frame_renumber`/`rotate`/`scale`/`flip`/`open`/
  `add_raw`/`screenshot` 去掉冗词，保留边界规则、默认值、幂等、undo 步数与返回结构。
- **字段描述**：`start_binding`/`end_binding`（439/437 → 349/347 B，每字段在 `add`/`update`
  各出现一次）、`x`/`y`、`crop`、`label`、`container_id`、`width`/`height`、`export.ids` 收紧。
- **实测**（debug 二进制 `--mcp`，initialize + `tools/list`）：**32,313 → 29,858 B（-7.6%）**；
  其中工具描述 8,954 → 7,047 B（-1,907），schema 20,316 → 19,769 B（-547）；
  相对最初 48,827 B 为 **-38.9%**。工具数仍 26，`add` 7,206 B、`update` 7,155 B。
- **未做**：`$defs`/`$ref` 去重（§7.12 前的 C 决策已选平铺 union，且客户端/constrained
  decoding 兼容性不确定，理论可省约 4.8 KB 但不采用）；`readOnlyHint`/`anyOf` 等微项。
- **测试**：行为与 schema 同源断言不变；全工作区 `cargo test --workspace` 通过（仅文案变动）。

## 8. 回归测试锚点

- 单测（core）：`preferz-core/src/rpc/mcp.rs` tests（版本协商、通知静默、ping 分栈、
  discover、`-32022` 及 `error.data`、现代 `_meta` 校验、`precheck_classifies_requests`、
  `every_success_result_carries_server_info_meta`、`tools/list` 排序与缓存字段、
  `tools/call` 往返/isError/未知工具）；`tools.rs` 的
  `add_schema_matches_implementation` 与 `update` schema 字段覆盖测试；
  `update.rs` 的 update 全字段/副作用/错误策略单测（含几何 `geometry_*`、`pixmap_crop_*`、
  `chart_*`、`frame_*`）；`ops/tests.rs` 的注册表契约与各 op 行为（含 `export_*`）；
  `props.rs` 的 `field_specs_are_unique_and_described`、`shared_rule_helpers_match_rpc_and_gui_semantics`；
  `dispatch.rs` 的
  `add_shape_accepts_canonical_names_and_rejects_old_aliases`。
- 单测（GUI）：`preferz_app/mcp_serve.rs` 的
  `gui_poll_mcp_screenshot_interception_shares_protocol_validation`（直接驱动 `poll_mcp`：
  通知静默、版本错 `-32022` 带 data、缺 `clientCapabilities` `-32602`、`id:null` `-32600`、
  合法现代/旧栈截图入队）与 `screenshot_frames_are_valid_mcp_results`（截图帧 `_meta`）；
  `export_dialog.rs` 的导出图像单测（PNG 解码、SVG 文本、透明/主题底、失败不写文件）；
  `mcp_serve.rs` 的 GuiDoc `export` 端到端（经 `tools/call` 写文件）与 GuiDoc `copy`/`paste`
  端到端、`poll_mcp` 文档写置脏而 `viewport`/`select` 不置脏。
- 集成：`crates/preferz/tests/mcp.rs`（旧栈全流程、新栈 discover + `_meta` 校验、坏帧鲁棒、
  代理桥与降级、`update` 端到端、`update` Chart/Frame 字段端到端、`ops_registry_tools_end_to_end`、
  `creation_ops_end_to_end`、`export_headless_reports_structured_error`、`viewport_tool_controls_session_view`、
  `present_headless_reports_structured_error`、`clipboard_and_select_modes_end_to_end` 与
  headless `save` 冲突错误码透传）。
- V4 绑定字段锚点：`rpc/update.rs` 单测 `v4_label_and_container_fields`（`label` 线性适用/空串归一/矩形族
  不适用、`container_id` 绑定/改绑/解绑/不可作容器目标报错且原子不变、Elbow label、`EditShapePoints`
  默认 `skip_first_redo=true` 与 `with_preview_applied(false)` 兼容）与
  `v4_endpoint_bindings_anchor_and_undo`（UUID 简写自动最近轮廓锚点固化、对象 `anchor` 显式局部坐标、
  两端与 label 同时设置一条 undo 完整还原 points/绑定并 redo 恢复、解绑保持端点位置、自由 Text 可绑而
  线类/绑定文字/不存在目标不可绑、未知 key 与坏 anchor 原子报错、目标移动后 `resolve_bindings` 锚点
  跟随）；`props.rs` / `tools.rs` schema 集合含 4 个新字段；`list` 摘要回读绑定与标签；集成
  `tests/mcp.rs` 的 `v4_binding_fields_end_to_end` 覆盖 `tools/call` 建矩形与连线、绑定与 `list` 摘要/
  full 回读、文字绑定 `container_id` 与一步 undo 解绑。
- C2 创建参数对齐锚点（详见 §7.10 测试锚点清单）：`ops/tests.rs` 的
  `c2_create_shared_fields_match_update_and_single_undo` 与
  `c2_create_shared_fields_validation_atomic_and_schema`、`mcp_serve.rs` 的
  `theme_defaults_fill_color_only_when_absent_or_null`、集成 `tests/mcp.rs` 的
  `c2_creation_style_fields_end_to_end`。
- C 合并锚点（§7.12）：`tools.rs::add_schema_matches_implementation` 与
  `has_twenty_six_tools_unique_and_sorted`、`dispatch.rs::add_shape_accepts_canonical_names_and_rejects_old_aliases`、
  `ops/tests.rs` 的 `migrated_create_ops_keep_results_and_single_undo` /
  `c2_create_shared_fields_validation_atomic_and_schema`（严格字段校验 + add schema 同源）
  与 `registry_is_sorted_unique_and_every_op_is_dispatchable`（19 ops）、`mcp_serve.rs` 的
  `theme_defaults_injected_only_when_absent` / `theme_defaults_fill_color_only_when_absent_or_null`、
  集成 `tests/mcp.rs` 的 `creation_ops_end_to_end` 等（旧名全部改 `add` + `kind`）。
- 契约一旦变更，先改本文件再改代码与测试。
