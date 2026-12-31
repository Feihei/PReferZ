# PReferZ Roadmap（plan.md）

> 本文档是 PReferZ 的**前瞻路线图**：只保留**未完成**与**远期**两类内容；
> **已交付内容的唯一归档在 [`CHANGELOG.md`](CHANGELOG.md)**（含每项的实现要点、测试、复验与
> 决策点）。设计规格见 [`specs/`](specs/)，架构决策见 [`adr/`](adr/)。
>
> 工作流惯例：**规划文档先提交，实现拆独立 commit**（Conventional Commits）；质量门槛
> `cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace` 全绿**且**人工 `cargo run`
> 确认观感，才算交付。**一条已交付项从本文件清空的条件**：质量门全绿 + commit 落库 +
> CHANGELOG 有对应小节（并标注复验日期）。历次人工复验清账记录见 CHANGELOG（`§人工复验清账`
> 及各批次「已人工复验」小节）。2026-12-30 清理：升级复验、多进程防护、F/CB/G/M/U/R 各批次
> 章节已清空（归档见 CHANGELOG），本文件只保留下列未完成与远期项。

**整体目标**：BeeRef 的 Rust 精神继承者——启动更快、包更小的极简参考图聚合桌面应用（egui + eframe），交互向 Excalidraw 对齐。

---

## 状态图例

- 🔶 代码已交付，待人工验收
- ⏳ 计划中（未开始）

---

## Excalidraw 打磨批次：未完成项

> 已交付的 1–23 号打磨项全部归档在 CHANGELOG（2026-09-03 ~ 10-09 各节），本节只列**剩余**。
> 决策点 L1–L22 已归档在 CHANGELOG §决策点归档（L21 曾取消 elbow 自动避障路由，
> 后由 #24「完整对齐」拍板**推翻**、已于 2026-10-04 交付归档；L9 曾取消取向滞回，
> 2026-10-02 由 L22 **推翻**落地）。

| # | 打磨项 | 现状 / 剩余工作 | 关键约束 |
|---|---|---|---|
| 18 | 相乘叠合模式（Multiply / 荧光马克笔） | ⏳ **先不做**（L19），评估已存档。重启前提：egui 0.37 仍无 per-shape blend（epaint 无 `BlendMode`、glow 固定预乘 alpha），屏幕实时真 multiply 是唯一硬点（需 `Shape::Callback` + GL 状态 hack）；导出侧需先重写为正向合成。分 M1（荧光色板 + 低透明填充，近似）/ M2（真 multiply） | 导出管线重写本身是独立大项（顺带解决矢量元素导出缺失），M2 排其后 |

---

## 对标 BeeRef / PureRef / Excalidraw 功能增强建议（E 批次，2026-12-24 立项；E3/E4/E5 与 E2-Lite 已随 v0.9.0 交付，E7 已交付）

> **BeeRef 覆盖核对结论**：BeeRef 官网列出的全部核心功能（移动/缩放/旋转/裁剪/翻转、按宽/高/面积批量归一、
> 横/竖/最优排列、文字便签、置顶 + 无边框悬浮）PReferZ 均已覆盖且超集。**功能本体无欠账，唯一硬伤是 `.bee` 旧档不能直接打开**。
> 表内保留的 E1 / E2-Full / E6 / E8 是已核对代码确认「当前未实现」的建议，不代表已承诺排期，等用户点菜后把选中项移入实施批次。

| # | 建议项 | 价值与对标 | 现状 / 实现思路与工作量预估 |
|---|---|---|---|
| E1 | `.bee` 一次性只读导入器 | 让老 BeeRef 用户无损搬家（补 BeeRef 覆盖的唯一硬缺口） | ADR-0004 维持 `.prz` 唯一读写格式不变，只在打开对话框额外允许选 `.bee` 做**单向只读导入**：用 `SQLITE_OPEN_READ_ONLY` 读 BeeRef 9 列 items + transform 分列 + sqlar 图片，映射为 Pixmap/Text（忽略不支持的属性），导入后 `current_file = None` 要求另存为 `.prz`。L1 解析放 `preferz-fileio` 纯函数，配真实 `.bee` fixture 单测。工作量：中 |
| E2-Full | 逐项 `item.locked` 防误触锁（E2-Lite 画布级锁已交付） | 「锁底图但仍移动便签」细粒度场景 | 需 `Item` 字段 + `.prz` schema 兼容 + undo Command + 12+ 修改入口守卫；画布级防误触已由 v0.9.0 的 `Ctrl+Shift+L` 画布锁覆盖。工作量：中–大（主要成本在复验矩阵） |
| E6 | 选区主色板提取 | 参考图 → 一键生成配色色板放画布旁，画手/设计常用 | 纯 L1 算法放 `preferz-core`（从 `rgba_pixel_cache` 抽样像素做中位切分或 k-means 取 Top-N 主色，零新依赖），UI 侧生成一排小矩形 Shape 色块（或带 Hex 文本）`AddItems` 一条 undo。工作量：中 |
| E8 | 非破坏亮度/对比度/饱和度调节（可选，后置） | 压淡参考图当底稿、看明暗大关系；对标 PureRef 图像调节方向 | 与现有 `grayscale` 一样只存参数到 `ItemKind::Pixmap`（`#[serde(default)]` 零迁移），参数化纹理缓存（key 含亮度/对比度/饱和度哈希或只生成当前参数纹理）；排在后面不抢 P0/P1 资源。工作量：中 |

**E 批次建议点菜顺序（供拍板参考，2026-12-30 同步）**：`E3` / `E4` / `E5` / `E2-Lite` 已随 v0.9.0 交付，`E7 拖拽对齐参考线`已交付（归档见 `CHANGELOG.md`），均从顺序中移除；剩余建议顺序为 `E1 .bee 导入`（BeeRef 覆盖唯一硬缺口）→ `E6 色板` → `E2-Full 逐项防误触锁`（成本主要在修改入口与复验矩阵）→ `E8 调色`（可选后置）。

---

## 交互增强批次（2026-12-31 立项，拍板记录）

> 来源：用户试用反馈三项（跨实例剪贴板、多选/编组统一缩放旋转、按类别全选）及追加两项
> （右侧栏跨类型多选分区批量属性、自由文本输入换行）。**拍板顺序 T1 → T2 → T3 → T4**。
> 原「按类别全选」由 T2 覆盖诉求，**已取消**。每项独立 commit，交付后按惯例蒸馏进 CHANGELOG。

| # | 项 | 拍板 / 约束 | 实现思路（已对代码核实） | 工作量 |
|---|---|---|---|---|
| T1 | 自由文本换行（Enter 提交 / Ctrl+Enter 换行 / Esc 取消） | 自由文本与**形状内绑定文字语义统一**：Enter 提交、Ctrl+Enter 换行、Esc 取消。MCP / 存储 / 渲染对 `\n` 本就支持（`render.rs:84` `layout_no_wrap` 仅不自动折行，硬换行正常），只改编辑层 | `text_edit.rs:343` 自由文本 `singleline` → `multiline`；两者都用 `TextEdit::return_key(KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter))`（egui 0.38.1 `builder.rs:1347-1358` 已核实：裸 Enter 不匹配 return_key 时不插换行也不失焦）→ 业务层检测 `key_pressed(Enter)` 且无 ctrl/cmd 时提交；自由文本需自定义 `layouter` 把 `wrap.max_width` 设为无穷，避免编辑框按可用宽度软换行与画布不一致 | 小 ~80–150 行 + ui 级测试（`run_ui_frame`） |
| T2 | 右侧栏跨类型多选按类型分区批量改属性 | **方案 A**：去掉 `props.rs:249` 的 `families>=2` 早退；跨类型时**保留公共属性节在顶部**（只显示所有选中类型都支持的属性：颜色 / 线宽），各类型节**隐藏已被公共节覆盖的同名属性**；**形状绑定文字并入跨类型文字节**（改字号会同时改形状里的字）；各节沿用 D3 交集语义与既有批量 apply。场景：图文混排多选时出现文字节，可改字号 | `render_common_props` 把「颜色/线宽是否上提公共节」暴露给各类型节做过滤；`render_text_props`/`render_shape_props`/`render_freedraw_props` 增加 `hide_common` 开关或按 `&PropsVisibility` 渲染 | 小 ~100–180 行 + 测试 |
| T3 | 多选 / 编组统一缩放与旋转 | **Frame 不参与旋转**：选区含 Frame 时无旋转手柄（保留移动 + 缩放，Frame 随 AABB 缩放）；**Shape 放开旋转**（几何/渲染/命中已支持）；组框恒轴对齐 AABB；翻转手柄、双击复位不扩到多选；多选对齐吸附不做；core 的 `ops/transform.rs:177-282` 批量中心/缩放/旋转数学抽纯函数供 GUI 与 MCP 共用 | 多选覆盖层 4 角缩放 + 旋转手柄（仅无 Frame 时显示，复用 `resize_handle_cursor`）；`DragState` 新增群组变换态（快照参与项起始 transform / font_size / 起始 AABB，每帧从起点重算，`resolve_bindings` 覆盖全部参与项）；释放打包 `MultiCommand`（TransformItem + SetTextStyle），零位移不建命令；`should_show_rotate` 放开 Shape、Frame 排除 | 中大 ~500–800 行 |
| T4 | 跨实例复制粘贴 | 仅 Windows 自定义剪贴板格式（非 Windows 退化为现状）；载荷 `{version, items, images:[{texture_id, bytes}]}`（JSON 头 + 原始图像字节分帧，不引新依赖，可选 flate2 压缩）；写入自定义格式同时保留单图写系统位图；读取优先级状态机不改（对方写剪贴板推进令牌自然走 SystemFirst）；版本号不识别则忽略并回退现有链路 | 新增剪贴板格式模块：`RegisterClipboardFormatW("PReferZ.Items")` + `OpenClipboard` / `SetClipboardData` / `GetClipboardData`（raw Win32，类似 `clipboard_token.rs`）；`actions.rs:143-162` `store_copied_items` 写入；`file_io.rs:516-574` `try_paste_system` 最前面探测自定义格式 → 反序列化 → 为 Pixmap 分配新 `texture_id` 并重建 `texture_bytes`/`rgba`/`texture`/`dirty` 缓存、推进 `next_texture_id` → 复用 `duplicate_items` + `AddItems`（新 UUID + 组/绑定/容器重映射，单条 undo） | 中大 ~350–550 行（含编解码单测；双实例行为需手工冒烟） |
| — | 按类别全选（原反馈 #3） | **已取消**：诉求（图文混排批量改字号）由 T2 覆盖，不做独立入口与快捷键 | — | — |

> **交付状态（2026-12-31）**：T1–T4 代码已交付并通过质量门（`09af178` / `9ec9c7a` / `10aa2c4` / `9c40cd3`），
> 实现归档见 `CHANGELOG.md`「交互增强批次 T1–T4」。🔶 待人工 `cargo run` 复验通过后从本节清空。

---

## 远期 / 未决

> 详细记录在本地 `.issues/issues.md`（gitignore 排除、不入库）。

- [ ] ttf 字体体积优化（内嵌字体 deflate 压缩已做，全量子集是否够用待评估）
- [ ] 放弃 `.bee` 兼容后可做的架构简化盘点（`PrzFile` 命名与 `prz.rs` 路径已改，schema 简化空间待盘）
- [ ] 视口裁剪已有，LOD 缩略图（Phase 5+）待评估
- [ ] 纯无头（headless）PNG/SVG 导出（原「CLI 命令扩展」余项，2026-12-30 对账收敛）：
      原清单里的其它操作面均已交付——移动/旋转/缩放/翻转由 `move` / `rotate` / `scale` /
      `flip` 四个独立工具覆盖，编组/解组与 z 序由 `update` 的 `group` / `z_order` 字段覆盖
      （原独立的 `group` / `z_order` / `crop` 工具 2026-12-31 移除），样式/文本/link/样式化绑定
      由 `update` 字段表覆盖，连线与端点绑定创建由 `add(kind=line/elbow/polygon)` 及 C2
      共享字段覆盖（原 10 个 `add_*` 创建工具 2026-12-31 合并为 `add` + `kind`）；「图片类操作仍不支持」的旧注记也已由 `add(kind=image)` / `normalize` /
      `update`（`opacity`/`grayscale`/`crop`）等工具消除（MCP 工具总数现为 26，见 spec §7.12）。
      **真正剩余缺口**：`export` 在 GUI 内（含 `--mcp` 代理桥连到已打开窗口）可用，但纯
      headless（`--headless` 或无 GUI 实例的 `--mcp`）下仍按设计返回结构化错误（渲染依赖
      binary 层上下文/纹理句柄）。GUI 版已采用「离屏收集 + 软件光栅化 / 矢量生成」而非
      直接截屏，后续若要支持纯无头导出，可优先评估把其中不依赖 GUI 纹理句柄/egui `Context`
      的收集与软件光栅部分抽成可复用实现，替代方案才是 `Shape::Callback` 离屏上下文。
