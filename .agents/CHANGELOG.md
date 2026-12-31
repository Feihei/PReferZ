# PReferZ Changelog

> 本文档是各阶段的**交付归档**（原各 plan 文档中已完成部分的收拢）。
> 前瞻路线图见 [`plan.md`](plan.md)；设计规格见 [`specs/`](specs/)，架构决策见 [`adr/`](adr/)。
> 全部 commit 遵循 Conventional Commits；质量门 `cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace`。

---

## 版本索引

> 正文按时间顺序追加、不按版本分块；下表给出每个版本在文中的起始小节（每行从所列小节开始，到表中上一行版本的起始小节之前；首行至文末）。
> 版本号链接指向面向用户的 release note（GitHub Release body）；本文件记录实现细节、根因与决策，不重复 note 的能力清单。
> v0.5.0 及更早版本没有当前可用的 release note 文件。

| 版本 | 日期 | 起始小节 |
|---|---|---|
| [v0.11.0](release-notes/v0.11.0.md) | 2026-12-31 | [MCP 工具表瘦身 A+B：删 crop/group/z_order 冗余 op + 压缩重复 schema 文本](#v0-11-0) |
| [v0.10.0](release-notes/v0.10.0.md) | 2026-12-29 ~ 12-30 | [MCP 协议合规修复 M1](#v0-10-0) |
| [v0.9.0](release-notes/v0.9.0.md) | 2026-12-23 ~ 12-25 | [图片格式 / 保存与渲染性能批次](#v0-9-0) |
| [v0.8.0](release-notes/v0.8.0.md) | 2026-12-16 ~ 12-22 | [依赖大版本升级：egui/eframe 0.37 → 0.38.1 + rusqlite 0.42 → 0.44](#v0-8-0) |
| [v0.7.0](release-notes/v0.7.0.md) | 2026-11-18 ~ 11-25 | [元素颜色改为基色存储 + 渲染期主题滤镜](#v0-7-0) |
| [v0.6.0](release-notes/v0.6.0.md) | 2026-11-07 ~ 11-14 | [MCP 接管改为「先问再切」](#v0-6-0) |
| v0.5.0 | 2026-10-29 ~ 11-06 | [MCP 多实例归属：单一天选窗口 + HUD 徽标切换](#v0-5-0) |
| [v0.4.0](release-notes/v0.4.0.md) | 2026-10-14 ~ 10-16 | [headless CLI：preferz-cli JSONL 接口 + Session 下沉](#v0-4-0) |
| [v0.3.0](release-notes/v0.3.0.md) | 2026-09-28 ~ 10-09 | [v0.3.0](#v0-3-0) |
| [v0.2.0](release-notes/v0.2.0.md) 及更早 | 2026-07-22 ~ 09-28 | [Phase 1–4：MVP（参考图板基础）](#v0-2-0) |

---

<a id="v0-2-0"></a>

## Phase 1–4：MVP（参考图板基础）

无限画布（中键平移 / 滚轮缩放 / F 适应）、图片导入（拖放 / 菜单 / Ctrl+V 粘贴）、
图片项移动 / 缩放 / 旋转、布局整理（自实现 MaxRects 装箱）、`.prz` 存取（SQLite + sqlar，
背景线程解码）、灰度（自实现 BT.601）、取色器、裁剪。零 Qt 依赖，纯 egui/eframe。

## Phase A–E：图形绘制 + Frame Slides（2026-08-29 合入）

> 设计文档 [`specs/shapes-and-frame-slides-design.md`](specs/shapes-and-frame-slides-design.md)；
> 实施计划原 `.agents/shapes-and-frame-slides-plan.md`（已归档删除）。13 个 commit 合入。

- **A Shape 基础集**：`ItemKind::Shape`（Rectangle/Ellipse/Diamond）+ `ShapeStyler` trait
  （`CleanStyler` 精确几何）+ 工具切换快捷键 + 样式面板；命中走 OBB（修正旧 AABB 旋转误命中）
- **B 线性对象**：Line/Arrow 统一重构为 `Polyline` + `start_arrow`/`end_arrow` 属性
  （设计见 [`specs/linear-object-design.md`](specs/linear-object-design.md)，不向后兼容，移除 `ShapeType::Arrow`）
- **C 文本入形**：`ItemKind::Text` + 绑定封闭形状（`container_id`），容器移动/缩放/删除联动
- **D Frame 编号**：画框 + 编号角标编辑（插入式顺移重编号），框选连带成员
- **E Slide 演示**：`AppMode` 状态机 + fit-to-screen 视口动画，F5 进出，方向键翻页

## Phase F：手绘风描边 RoughStyler（2026-08-29，`3a21aef`）

> 设计决策：**零新依赖**，不引入 roughr；自移植 rough.js `_line` 算法
> （原 `.agents/rough-style-plan.md` 已归档删除）。

- `preferz-core` 新增确定性 PRNG `SeededRng`（xorshift64*，seed=0 黄金比例兜底），
  `ItemKind::Shape` 新增 `seed` / `rough` 字段（serde default，旧存档无损）
- `RoughStyler`：逐边抖动三次贝塞尔 + 双描边笔触；抖动幅度以画布像素计量乘 zoom，
  放大观感与真实手绘稿一致；箭头不抖（Excalidraw 同款）
- 后续修正：
  - `d6177b8` 手绘椭圆改为光滑曲线——整圈采样点抖动 + Catmull-Rom 插值成 C1 连续
    贝塞尔闭合环（rough.js ellipse 同款），不再有直线段折角；段数 16→24
  - `ed538cf` 文字默认无背景——`ItemKind::Text.background: Option<[u8;4]>`（默认 None
    全透明，字段为将来侧栏「文字背景」开关预留）；背景矩形改取本次 galley 实际排版结果；
    两条渲染路径合并进 `draw_text_item()`
  - `8eb996a` 绑定文本不可独立选中/拖动——命中重定向容器（Excalidraw 语义：点 label
    即点容器）+ 框选过滤；`Scene::is_bound_text()` 判定，孤儿引用按自由文本处理

## Phase 6 收尾：键鼠映射可配置（2026-08-30，`c8caddd`）

> 原 `.agents/keymap-config-plan.md` 已归档删除；D1/D2/D3 已拍板。

- `BindKey` / `KeyBind` / `Action` / `Keymap` 四类型（binary 层 `keymap.rs`），41 处
  硬编码 `egui::Key` 全部换 `keymap.pressed(Action::X, ctx)` 派发
- 持久化进 `~/.preferz/config.json`（既有手写 JSON 路径，零新依赖）；设置面板可视化
  改绑 + 冲突检测 + 恢复默认
- 实现中修复两处错误：漏 import `KeyBind`（clippy 编译失败）；`rebind` 未沿用槽位
  `on_release` 导致 Ctrl+V 改绑后失效
- 2026-09-01 复盘拍板（[ADR-0007](adr/0007-keymap-no-customization.md)）：**不做用户
  自定义**，默认键位对齐 Excalidraw；Phase K 已交付、决策点 D6（面板去留）见下文 §决策点归档

## 修复与工程批次（2026-08-29 ~ 2026-09-01）

- `c05d1ae` `feat(ui)`: Enter 编辑选中项文字（`Action::EditText`，双击/Enter 共用
  `start_text_edit`；画完图形立即选中——Excalidraw 语义）
- `f207aaf` `fix`: preferz_app.rs 损坏注释修复（U+FFFD mojibake，少量原字符丢失不可恢复）
- `68394fa` `chore`: 忽略 `.workbuddy/` 项目数据目录
- `0696777` `refactor`: main.rs 复用 lib 导出，消除重复编译同一份模块树（编译单元减半）
- `f341f74` `chore`: 跟踪 Cargo.lock（二进制 crate 需可复现构建）
- `8862638` `docs`: 对齐 Excalidraw 三方向实施规划（G/I/H 概要与决策点 D1-D5 现收录在本文件 §决策点归档）
- `bace60d` `fix(ui)`: 裁剪遮罩跳过亚像素退化梯形（第一版，未根治旋转图闪黑）
- `74a5869` `fix(ui)`: 裁剪遮罩改单凸多边形压暗整图 + 亮区重绘，根除旋转图闪黑
  （遮罩改由「图片边→裁剪边」4 梯形拼合为「单凸多边形压暗 + 裁剪框内亮图重绘」，
  旋转下对角线不再逐帧重排抗锯齿；UV 以 `current_crop` 为基准避免已裁剪图二次偏移）

## Phase G：明暗两套样式主题（2026-09-01，`8c0bac4`）

> 决策点 D1/D2 拍板（见下方 §决策点归档）：主题三态预留 `Auto`（第一版仅手动切换）；画布底色与
> 新建元素默认色随主题翻转。D6 拍板：移除键鼠改绑设置入口，派发架构保留。

- 新增 `theme` 模块：`ThemeMode { Dark, Light, Auto }`（serde `lowercase`，缺省 `Dark`）；
  `Auto` 运行时经 `ctx.system_theme()` 解析为具体模式，系统不可用回退 `Dark`
- palette 语义色集中在 `theme` 模块：画布底色 `canvas_bg()`、新建元素默认描边色
  `default_stroke_color()`，均随主题翻转；启动时用 `default_stroke_color_static()`（Auto 按 Dark）
- `build_visuals(mode, bg_alpha, ctx)`：按主题构造 egui `Visuals`，并把 `bg_alpha` 重新施加到
  panel/window/faint 填充，透明窗口效果在明暗两套主题下都生效（每帧在 `update()` 重建）
- `UserConfig` 增 `theme` 字段（带 `#[serde(default)]`），持久化进 `~/.preferz/config.json`；
  设置面板新增「主题」下拉（Dark/Light/Auto）
- **D6**：移除设置面板里键鼠改绑入口（含 `poll_rebind_capture` 捕获逻辑与 `rebinding`/
  `rebind_notice` 字段），`Action`/`Keymap` 查表派发层完整保留——后续 `default_map()` 出厂默认
  对齐 Excalidraw（Phase K 剩余项）即可，无需用户自定义入口

## Phase I：图形元素类型统一（2026-09-01 ~ 09-02，已交付）

> 决策点 I1–I4 拍板（见下方 §决策点归档）；设计文档 [`specs/phase-i-shape-unification.md`](specs/phase-i-shape-unification.md)。
> 分四子阶段交付：A 数据模型 / B 渲染 / C 工具与 UI / D i18n+fileio+验收。

### 子阶段 A — 数据模型（已交付，`ddc6209`）

- 新增 `CurveType` 枚举（Straight/Curved，Catmull-Rom 开/闭曲线）、`ArrowHeadStyle::Dot`
- `ItemKind::Shape` 加 `curve_type` / `roundness` 字段（均 `#[serde(default)]`，旧 `.prz` 自动取默认，I4 决策；`USER_VERSION` 不变）
- 命中检测：闭合多边形支持点在内部（ray casting）选中；曲线经 core 内置 Catmull-Rom 采样成折线再测距（open/closed 两版，供渲染复用）
- 新增命令 `SetCurveType` / `SetRoundness`（`SetClosed` 在 Phase B 已存在）；`ShapeData` 预置 `curve_type`/`roundness` 供子阶段 B 渲染消费
- 单测：曲线/点箭头 serde 往返、闭合多边形内部命中、Catmull-Rom 端点保持与闭合、构造器默认字段；全工作区 `cargo test` 绿

### 子阶段 B — 渲染（已交付，`b9a2248`）

- `stylers.rs` 曲线采样：`Straight` 折线 / `Curved` 经 Catmull-Rom（开/闭两版）；闭合路径 + `fill`；矩形族 `roundness` 经 `radius = min(w,h)*roundness`
- 箭头头：`Arrow` 三角（沿用）+ `Dot` 末端实心圆（rough 下抖动点圆）

### 子阶段 C — 工具与 UI（已交付，`c67f799`）

- 多边形工具 `Tool::Polygon`：`DragState::CreatingPolygon` 多点点击 + 橡皮筋预览，双击/Enter 闭合（≥3 点），Esc 取消，Shift 锁角度
- 选中线性对象显示曲线/闭合/起终点箭头控件（走 `SetCurveType`/`SetClosed`/`SetArrowHeads`）；矩形族圆角滑块（走 `SetRoundness`）

### 子阶段 D — i18n + fileio 旧文件校验（已交付，2026-09-02）

- i18n：Phase H 属性侧栏 key 顺带补全（`Props*` / `StyleTextBackground` / `StyleGrayscale`）
- fileio 旧文件校验：`closed` 补 `#[serde(default)]`（旧 .prz 缺该字段按 `false` 加载，落实 I4「新字段全 default」）；新增单测 `shape_serde_backward_compat_without_phase_i_fields`（缺 curve_type/closed/roundness → Straight/false/0.0）
- 注：手工 GUI 验收由用户跑 `cargo run` 完成（自动化覆盖不到观感）

## Phase H：选中弹出属性侧栏（2026-09-02）

- 右侧 `SidePanel` 按 `ItemKind` 分节（Shape / Text / Pixmap / Frame），选中项 per-item 编辑
- D3 多选语义：显示交集值，不一致时仍显示代表值但修改批量应用到所有选中项（Excalidraw 同款，不禁用控件）
- 连续控件（描边色/宽/线型、填充、圆角、字号/文字色/背景、图片不透明度/灰度）拖动期间每帧直接改 item，
  帧末合成为**一条**批量 undo 命令（`PropEdit` + `ensure_prop_edit` + `apply_continuous`），避免 undo 历史被冲垮
- 离散控件直接整批改命令：`SetCurveType`（曲线/尖角）、`SetClosed`（闭合）、`SetArrowHeads`（起/终点箭头）、
  `SetRough`（手绘风）、`SetFrameNumber`（画框编号）
- core 新增命令 `SetPixmapStyle`（不透明度/灰度整份快照）、`SetFrameNumber`；`PixmapStyle` 数据载体（opacity/grayscale）
- 底部样式面板收敛为仅「新建元素默认样式」；per-item 编辑统一收到右侧栏，消除两套控件重复编辑同一字段
- 质量门全绿：`cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace`（67 core + 5 fileio）

## Phase K：默认快捷键对齐 Excalidraw（2026-09-02）

> 依据 [ADR-0007](adr/0007-keymap-no-customization.md)（不做用户自定义，派发架构保留）。
> 出厂默认现状见 `crates/preferz/src/keymap.rs` `Action::default_binds()`。

- 画框（Frame）默认键 `M` → `F`（对齐 Excalidraw frame = F；裸 F 从 FitToScreen 让出）
- 适应画布（FitToScreen）默认键 `F` → `Shift+1`（对齐 Excalidraw「Zoom to fit」；释放出的 F 交给画框）
- 6 个工具对齐 Excalidraw 字母 + 数字双绑定（Excalidraw 1–6 选工具）：
  `Select V/1`、`Rect R/2`、`Diamond D/3`、`Ellipse O/4`、`Arrow A/5`、`Line L/6`
- 刻意保留：`ToolPolygon` = `Shift+P`（Excalidraw 无独立多边形工具，裸 P 是 freedraw 本项目未实现，让开该字母位）；
  `Paste` = `Ctrl+V` 释放沿、`Confirm`/`EditText` = `Enter`（白名单共用）、`Redo` 双绑、`PresentNext` 三绑均不变
- 不变式维持：`no_duplicate_bindings_in_defaults` 测试绿——`Shift+1`（Fit）与 `Num1`（Select）因修饰键严格匹配不冲突
- 质量门全绿：`cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace`

## 手工验收反馈批次（2026-09-02，Feihei 实测 5 项）

- **数字快捷键 1–6 不生效**（`7e840db`）：根因为旧 `~/.preferz/config.json` 持久化了
  Phase K 之前的全量默认表，`Keymap::from_partial` 只补缺失动作 → 新数字绑定永不加载。
  D6 移除改绑入口后持久化 keymap 只可能是过期默认值，故加载时忽略 keymap 字段
  恒用出厂默认（`Keymap::new()`，字段保留兼容解析）
- **绘制工具状态侧栏**（`073a4f1`）：移除底部 style_panel；无选中且绘制工具激活时
  右侧栏显示「新建元素默认样式」（描边色/宽/线型/填充/手绘风；Frame 不显示，
  线/箭头无填充节）。选中 item 时仍显示原 per-item 属性侧栏
- **Excalidraw 式调色板**（`073a4f1`）：新控件 `ui/widgets/palette.rs`——
  open-color 五档全色板 + top picks 行（描边 `STROKE_PICKS` / 填充 `FILL_PICKS`）+
  自定义取色入口；暗色主题套 Excalidraw 同款 `invert(93%) hue-rotate(180°)` 纯数学滤镜
  （逐式移植自 `.ref/excalidraw` colors.ts）。侧栏描边/填充色与默认样式面板共用
- **填充四态 + 立即生效**（`783c96f` + `073a4f1`）：core 新增 `FillStyle { Solid, Hachure,
  CrossHatch }`（`#[serde(default)]`，旧文件 fill=Some → Solid 语义不变），
  `SetShapeFill` 扩展为颜色+样式整份快照（`FillState`）；Item 增 `with_fill_style`。
  UI 四态图标选择器（无/纯色/斜线/交叉线）替代旧 "No fill" checkbox；选非 None 样式时
  fill 为空则立即取**各自描边色**（多选逐 item 判断），不再要求先选颜色。
  渲染：hachure = rough.js 同款 -41° 平行线（扫描线求交，gap=4×线宽），
  cross-hatch = ±90° 两组；CleanStyler 填充层走精确几何，RoughStyler 抖动端点
  （独立 xorshift 种子，确定性）。CleanStyler 填充层在 `fill: None` 时跳过
  （修复 3 处单测回归：无填充回到单轮廓形状）
- **线类段中点拖拽加点**（`57aa574`）：`Handle::SegmentMid(usize)`——选中线/箭头/多边形时
  段中点显示小号浅黄手柄，拖拽即在段中间插入顶点并进入既有 LineEndpoint 拖拽
  （Straight → 折线；Curved → Catmull-Rom 控制点）；闭合多边形含收尾段。
  `DragState::LineEndpoint` 新增 `base_pos`（被拖顶点拖拽起始位置）：
  加点拖拽的 undo orig 用**插入前**点集，undo 一步即移除新顶点；
  点击中点未拖动则静默移除插入顶点、不产生空命令
- 质量门全绿：`cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace`（125 测试）

---

## 拖拽修饰键 + Ctrl+D 原位复制（plan #11，2026-09-03）

Excalidraw 打磨批次快赢项 #11，三处协同改动：

- **core**：新增 `AddItems` 批量命令（`preview_already_applied` 跳过首次 redo，用于预览已落地的副本）；
  `Scene::duplicate_items(ids, offset)` 克隆选中项、生成新 UUID、修正绑定文本的 `container_id`
  （容器内副本改绑容器副本，容器外的绑定文本退化为自由文本）。3 个单测覆盖 id 重映射。
- **Shift 轴约束**（`DragState::MoveItems` 增 `pending_deselect`）：Shift+拖动取 `delta` 两轴中绝对值
  较大者为约束轴、另一轴清零（PowerPoint/Excalidraw 同款）。Shift+点击**已选中**项不再立即取消选中，
  改为释放时判定——没移动则取消选中、移动则轴约束移动（否则 Shift+拖动永远触发不到约束）。
- **Ctrl+拖动复制移动**：`begin_drag` 检测 Ctrl 即按"起点"克隆副本入场景、改选副本集，预览移动副本；
  释放时按**最终位置** push `AddItems(preview_applied)`，一次 undo 撤掉整个「复制+移动」。
  Ctrl+点击未移动则不建副本（删掉重叠副本 + 恢复原件选区），避免误生成隐身副本。
- **Ctrl+D 原位复制**：新增 `Action::DuplicateInPlace` 绑 `Ctrl+D`（裸 D 仍是菱形工具，修饰键严格匹配不冲突）；
  `duplicate_in_place()` 带容器联动复制、偏移 10px 画布、选区切到副本、push `AddItems(preview_applied)`。
- i18n 增 `FlashDuplicated`（三语，含计数 `{0}`）。

---

## 缩放范围限制（plan #12，2026-09-03）

- `ViewportState` 默认 `zoom=1.0`、`min_zoom=0.1`（10%）、`max_zoom=10.0`（1000%）；
  原默认 1%–10000% 过于极端（缩到底剩几个像素、放到顶糊成一片，滚轮要转很久才有可见反应）。
- `.prz` 元数据 `ViewportMeta` 加载时按新范围 `clamp`——旧文件可能存越界值，不收敛会在越界区间"空转"好几圈。
- Present 模式仍不 clamp 上限（小 frame 需放大填充），退出演示恢复 `saved_zoom`，不受新范围影响。
- 单测覆盖 clamp 边界。

---

## 多元素对齐与分布（plan #6，2026-09-05，`cad908b`）

> 决策点 2026-09-05 拍板（`67ef930`），同日实现交付。✅ 2026-09-28 人工复验通过。

- **core（`preferz-core/src/arrange.rs`）**：
  - 新增 `AlignMode`（Left / HCenter / Right / Top / VCenter / Bottom 六向）、
    `DistributeAxis`（Horizontal / Vertical）、`DistributeMode`（`Gap` 等边界间距 /
    `Centers` 等中心距）；
  - `plan_align(scene, ids, mode)` / `plan_distribute(scene, ids, axis, mode)` 均返回
    `(ItemId, old_pos, new_pos)`，与既有 `plan_arrange` 同构，**复用 `ArrangeItems` 命令**
    入 undo 栈（未新增命令类型）。
  - 参考系 = 参与项 AABB 并集（选区包围盒）：对齐贴向该框对应边/中线；分布**保持首尾
    元素不动**，仅调整中间项（Gap：`(span - Σ尺寸)/(n-1)`；Centers：首尾中心等分步长）。
  - 边界处理：参与项过滤 `Scene::is_bound_text`（绑定文本位置由容器决定，独立平移会与
    容器错位，且不参与包围盒计算）；对齐要求 ≥2 项、分布要求 ≥3 项；位移 ≤ `1e-4`
    不产生 undo 条目（避免"已经在位"的噪音历史）。
  - 8 个单测覆盖：六向对齐位移、分布两种基准的间距/中心距、轴向互不影响、
    ≥2 / ≥3 数量门槛、绑定文本排除。
- **UI（`preferz` binary）**：
  - 右侧属性栏在**选中 ≥2 项**时顶部新增「对齐」节：两行 6 个图标按钮（⇤ ↔ ⇥ / ⇡ ↕ ⇣，
    带 tooltip）+ 「分布」4 个按钮（横向等距 / 横向等心 / 纵向等距 / 纵向等心）；
    <3 项时分布按钮禁用并 hover 提示「分布需要至少 3 个元素」。
  - 右键菜单「排列」子菜单内追加「对齐」与「分布」两个嵌套子菜单（同一套动作）。
  - i18n 新增 13 条中英文案。
- 决策点结论：**分布两种基准都做**；参考系 = **选区包围盒**；UI = **属性栏 + 右键菜单**
  （不做画布浮动工具条）。

---

## 直线/箭头端点吸附图形边缘（plan #5，2026-09-07，`a803bbe`）

> 决策点 2026-09-06 拍板（L1，见 §决策点归档），同日实现交付。✅ 2026-09-28 人工复验通过。
> 与 #7 连接符共用绑定模型。

- **吸附**：拖 `LineEndpoint` 时，仅真实端点（`points[0]` / `points[last]`）可吸附；查询点取
  **另一端**的画布位置（Excalidraw 风格，吸附发生在靠近目标的一侧）。`Scene::find_snap_target`
  遍历所有非绑定文本 item，离散化其轮廓（`outline_segments`：矩形/菱形 4 边、椭圆 64 边采样、
  多段线用自身顶点），求最近点；落屏 **10px** 阈值（`10 / zoom`，随缩放保持手感）内才吸附，
  超出则拖离并解除该端点绑定。命中目标时高亮其轮廓（`snap_highlight` + `FlashSnappedToShape`）。
- **绑定存储**：`ItemKind::Shape` 增 `start_binding` / `end_binding: Option<ItemId>`
  （`#[serde(default)]`，旧 `.prz` 自动按未绑定加载，向后兼容）。**吸附点不存绝对坐标**，
  每次形状移动时由 `Scene::resolve_bindings` 按「另一端点的方向」动态重算轮廓最近点——
  比 plan 原写的 `(ItemId, side)` 更贴近 Excalidraw 动态绑定语义，且天然兼容多段线。
- **联动**：`resolve_bindings(moved_ids)` 两遍（只读计算 → 应用）→ 仅重定位 `moved_ids` 中
  形状的绑定端点，并同步 `base_size`；绑定目标被删除时自动清绑（`DeleteItems` 的 redo/undo
  亦触发）。注入 `TransformItem` / `MoveItems` / `ScaleItems` / `RotateItems` / `FlipItems` /
  `ArrangeItems` 的 redo+undo，以及 `LineEndpoint` 释放、`MoveItems` / `HandleTransform`
  拖拽预览——端点在形状移动/缩放/旋转时实时跟随。
- **core 新增**：`snap.rs`（`outline_segments` / `project_point_on_segment` /
  `nearest_point_on_segments` / `nearest_outline_point`，6 个几何单测）；`item.rs` 加
  `canvas_to_local_point` / `local_point_to_canvas` / `start_binding` / `set_*_binding`；
  `EditShapePoints::with_binding_change`（绑定变更与顶点变更同入一条 undo）；
  `Scene::find_snap_target` / `resolve_bindings`（2 个联动单测）。
- **UI**：`SNAP_THRESHOLD_PX=10` 常量；`PReferZApp` 增 `pending_endpoint_binding` /
  `snap_highlight`；`render_scene` 高亮吸附目标轮廓；i18n 增 `FlashSnappedToShape`
  （中「已吸附到图形边缘」/ 英「Snapped to shape」）。**直线/箭头均可绑**。
- 质量门全绿：`cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace`（96 测试，
  +8 为本次新增）。

---

## 元素编组 / 解组（plan #13，2026-09-08，`4033726`）

> 决策点 G1–G4 2026-09-08 拍板（全按倾向列，本节即归档）。✅ 2026-09-28 人工复验通过。

- **core**：`Item.group_id: Option<Uuid>`（`#[serde(default)]`，旧存档无损）；
  `Scene::group`（≥2 项赋同一新组 id）/ `ungroup`（清空指定项）/ `group_members_of`
  （全组成员含自身）/ `expand_to_groups`（命中集 → 整组扩展）；`SetGroup` 命令快照每项
  `(old, new)` 组 id，换组/解组 undo 一步还原。
- **G1 单组**：一元素至多一组；已属别组的项与其它项一起编组即自动换组（旧组剩余成员保留）。
- **G2 点击整组**：点击组内任一成员即选整组；框选收实际命中成员；Shift+点击已选整组
  → 释放未拖动时整组取消选中（`pending_deselect` 存代表成员，释放时扩展回组）。
- **G3 部分操作**：删除/拖出某成员，其余成员保持编组；彻底解组需显式 `Ctrl+Shift+G`。
- **G4 组粒度操作**：`Ctrl+D` / 对齐 / 分布作用于整组（选区=整组）；选中整组走现有多选
  统一外框（不逐成员画手柄）。
- **复制语义**：整组复制 → 副本共享**新**组 id（组结构保留）；部分复制 → 副本退化为
  未编组（避免点击副本选中原组的悬空引用 bug）。
- **UI**：`Ctrl+G` / `Ctrl+Shift+G`（Excalidraw 同款）+ 右键菜单「编组/解组」入口；
  i18n 增 4 条文案与 2 个动作标签。
- **fileio**：`.prz` items 表加 `group_id` 可空列；`PrzFile::open` 用 `pragma_table_info`
  检测旧文件缺列就 `ALTER TABLE` 补列（就地迁移，一次完成）；保存/加载组 id 往返。
- 8 个新单测（6 scene：编组/换组/部分解组/命令往返/整组复制/部分复制 + 2 fileio：
  组往返/旧 5 列 schema 迁移）；工作区 157 测试。

---

## 样式面板批次：调色板 + 填充透明 / sloppiness / 文字对齐与手写体（plan #1/#2/#3，2026-09-10，`0aec50d`）

> 决策点（2026-09-10，全按倾向）：手写体走**伪手写渲染**（复用 RoughStyler 思路、不嵌第二套
> TTF，零体积增量——⚠ 该决策后于 2026-09-21 被推翻，改内嵌 851 远星夜行真字体，见下文
> §悬浮 HUD / 边栏动画 / 调色板对齐批）；top picks 描边/填充**共用同 5 色**（黑红绿蓝橙，已与
> Excalidraw 对齐）；填充默认 alpha **50%**；sloppiness 对齐 Excalidraw **3 档**。
> 详见本节末「首轮验收反馈」。

- **#1 绑定文字对齐 + 字号 + 字体切换**：`TextStyle` 扩 6 字段（`align_h`/`align_v`/`font_family`
  等，`#[serde(default)]` 向后兼容，I4）；core 加 `TextAlignH{Left,Center,Right}` +
  `TextAlignV{Top,Middle,Bottom}`（默认 Center = 历史居中行为）；`layout_handwritten` 逐字符排版 +
  `SeededRng` 确定性抖动（字号 ±4%、幅度 0.045×font_px，兼容换行）；侧栏字体族两档分段（所有
  文字）+ H/V 对齐分段（仅绑定文字）；全部走 `SetTextStyle` 整份快照入 undo。垂直对齐仅绑定
  文字，自由文字固定 top-left。
- **#2 调色板对齐 + 填充半透明**：`FILL_PICKS = STROKE_PICKS`（原 4 粉彩 → 与描边同 5 色）；
  新建形状/属性栏 None→Some 填色套 `FILL_DEFAULT_ALPHA`(128)；侧栏填充色后新增 0–100%
  不透明度滑块（`apply_continuous` 仅改 alpha 通道）。
- **#3 stroke width / sloppiness / edges 倒角**：`rough: bool` → `Sloppiness{Off,Architect,
  Artist,Cartoonist}` 四档（`amp_scale` 0/0.5/1/1.8），`deserialize_sloppiness` 兼容旧 bool
  （true→Artist）；`SetRough`→`SetSloppiness` 批量命令，侧栏 checkbox 改四档分段。
  **edges 经 `.ref/excalidraw` 调研无需新 UI**：矩形倒角 = 已有 roundness 滑块，多边形曲线切换 =
  已有 `curve_type` Straight/Curved（Catmull-Rom）。
- **首轮验收反馈（2026-09-10，`a4a464a` + `f8257d7`）**：伪手写自由文本漏加 origin 偏移（文字跑屏
  左上角）修正；抖动幅度改为 10% 字号 / 字号与间距 ±8%；`apply_dark_mode_filter` 矩阵行错位修正
  （dark 色板恢复为 Excalidraw 同款亮色五档，+4 回归测试）；曲线抖动去掉 ×0.5 衰减（Sloppiness
  档位差异恢复可感知）；选中图形时绑定文字纳入侧栏文字节；描边色改动经 `MultiCommand` 同步填充 +
  绑定文字；填充改预乘 alpha；绑定文字手写偏移对齐。
- 质量门全绿（fmt / `clippy -D warnings` / `cargo test --workspace`）。✅ 2026-09-28 人工复验通过。

---

## 锚点绑定模型 + 整线贴合建绑定（plan #14，2026-09-10~11，`38de45b`/`aa928e1`/`af15f97`）

> 决策点（2026-09-10~11，全按倾向）：整线贴合**默认建绑定**（Excalidraw 同款）；预览吸附视觉与
> 端点编辑模式一致（同阈值 / 同高亮）；端点同时贴近多目标取最近（`find_snap_target` 语义）。
> ✅ 2026-09-10 人工验收通过。

- **锚点绑定替换绝对坐标**：两端 `Option<ItemId>` → `EndpointBinding{target, anchor}`，锚点存
  贴合点在目标**局部系**的坐标；`resolve_bindings` 按锚点重算——端点钉同一表面点，修掉「矩形移动
  时端点沿边滑动、线被拉平」。旧存档纯 uuid 走 serde `untagged` 自动迁移（回退最近轮廓点）。
- **整线绑定**：`MoveItems` 预览对组内每条 Polyline 两端做 snap 查询（排除移动组自身），命中 →
  贴边 + 绑定预览直改；未命中 → 端点随线自由 + 解绑；释放用 `MultiCommand` 打包 `MoveItems` +
  `EditShapePoints`，一条 undo。
- **修复 `af15f97`**：吸附释放后绑定从未生效——`skip_first_redo` 跳过了唯一一次写绑定的 redo。
  同时修绑定字段在预览期直改的同类回归。
- 验收：整线贴合图形建绑定、拖离解绑、绑定后形状移动端点跟随、undo 一步还原。

---

## 视口缩放套件：缩放到选中 / 缩放回 100%（plan #15，2026-09-11，`f509287`）

> 决策点（2026-09-10，全按倾向）：快捷键对齐 Excalidraw `Shift+1/2/3`；`Shift+2` 无选中时**提示**
> 而非退化成 fit all（与 Excalidraw 一致，不改变视口）。`Shift+1` = 已有 `FitToScreen` 保留。

- `Action::ZoomToSelection`（`Shift+2`）：选中项 AABB 并集 `fit_to_content`；无选中仅 flash
  「未选中元素」。
- `Action::ZoomReset`（`Shift+3`）：缩放回 1.0，视口中心 pan 不动、仅改 zoom。
- 两 Action 均入 `Action::ALL`（可改绑）；i18n 补动作名与 flash 词条。

---

## 多边形节点增删 + 首尾重合自动闭合（plan #4，2026-09-11，`43576da`）

> 决策点（2026-09-11，经 `.ref/excalidraw` 调研更正原倾向）：现行 Excalidraw 的 **Alt 是加顶点
> 手势**、删顶点走「点选 + Delete」；本仓库无顶点选中态（手柄只有 hover/drag），照搬需新增状态机，
> 故改为 **Alt+单击删顶点 / Alt+拖端点延伸**。守卫：开放折线保 ≥2、闭合多边形保 ≥3 顶点。
> 自动闭合沿用 Excalidraw 同值阈值 `LINE_CONFIRM_THRESHOLD`（屏 8px / zoom）。

- **命令层**：`EditShapePoints` 增 `with_closed`（点集 + closed 同条 undo，redo/undo 一并写回），
  **不新增** `DeleteVertex`/`AppendVertex`。
- **app**：`try_delete_vertex`（守卫 + 删端点连带解绑 + 预览直改）；`begin_drag` 接 Alt（内部顶点
  按下即删 / 端点进 `alt_extend` 拖拽）；`update_drag_preview` **延迟**插入延伸顶点（屏 4px 触发，
  未触发前不动原端点，防单击抖动误提交微移动）；`end_drag` 未越阈释放 = 删顶点，提交时若开放 +
  ≥3 顶点 + 首尾距 ≤8px → 吸附对端、`closed=true`、该端解绑（闭合优先于同次吸附绑定）。
- i18n 4 词条；测试：`should_auto_close` 判定矩阵、删除守卫/解绑还原、`with_closed` 往返。
- **验收反馈更正（2026-09-14，`8ba4ac5`）**：闭合时首尾**精确重合**的两点在渲染/采样层视作**一个
  点**（数据结构不变），修圆滑（spline）模式接缝处的反向小环；任一重合端点拖开 >8px 自动**恢复
  开放**（flash「已恢复开放」），`Ctrl+Z` 一步还原；拖普通闭合多边形顶点仍只移点、不解闭合。

---

## 流程图 Ctrl+方向创建 / Alt+方向导航（plan #7，2026-09-11，`56dd3d4`）

> 决策点（2026-09-11，经调研更正原倾向）：新节点取**同源同风格克隆**（Excalidraw
> `isFlowchartNodeElement` = 矩形/椭圆/菱形，Polyline 不作源；不克隆绑定文字、不加占位）；
> **按下即提交**（每按一次 = 一条 undo，选区跳新节点，自然接链），不移植 pending 簇预览/簇增长；
> 「沿连接导航」是**独立**的 `Alt+方向`（不进 undo），不是 Ctrl+方向的复合。
> 落位于 2026-09-22 二次更正为分叉避让，见下文 §流程图同向创建改分叉避让。

- **创建** `add_connected_shape`（`Action::AddConnectedShape` = `Ctrl+` 方向 ×4）：复用
  `duplicate_items` 得新 uuid / 未编组 / 不带绑定文字的克隆 + `Item::new_polyline` 双端
  `EndpointBinding`（`edge_anchor_local` = 各自朝向对方的**边中点**）；`AddItems` 预览一条 undo；
  `FLOWCHART_GAP=100`；z 序 = 新节点在源之上、箭头最上。多选 / 非节点源静默无动作。
- **导航** `navigate_connected`（`Action::NavigateConnected` = `Alt+` 方向 ×4）：从单选元素出发找
  该方向**直接绑定邻居**（两终端 `binding.target` 恰一端=当前、另一端几何在该方向、取最近）→
  跳选区；`expand_to_groups` 展开；不入 undo。
- **keymap**：新增 `pressed_bind` API——方向取**实际命中**的绑定键，改绑后仍可用；`pressed` 变薄
  封装。i18n 动作标签 ×2。回归：Present 模式裸方向键翻页不受影响（修饰键严格匹配）。
- 测试 5 项（锚点矩阵、克隆几何/绑定/z 序/undo-redo、非节点源静默、导航双向 + 无邻居保持）。
- **验收反馈（2026-09-14，`8ba4ac5`）**：同向已有邻居时改分叉避让（取代"邻居旁外推"，后者在
  反复同向创建时新节点全叠进 B 的后续格子导致重叠）。

---

## flash toast 塌缩修复 + flash/进度条文案 i18n 补漏（2026-09-16，`3bb949c`）

> Feihei 实测两项：①绿色 toast 有时塌成一竖条（每行一个字）；②切 EN 界面后提示仍是中文。

- **① 根因**：flash 用固定 Id 的 `egui::Area`，而 `Area::end()` 把内容尺寸记进 `AreaState` 并在
  下一帧当 `max_rect`；中文无 ASCII 空格，默认 `TextWrapMode::Words` 把整句当一个超长"单词"按字符
  硬拆，可用宽度**逐帧收缩**，只要画布还在重绘就收敛成正一列（无重绘时看起来正常——这解释
  了"有时"）。**修法**：排版上限显式钉死为「屏宽 − 两侧留白」（新常量
  `FLASH_TOAST_SIDE_MARGIN = 24`，`ui.set_max_width`）——可用宽度不再来自记忆尺寸，收缩链切断；
  短文案恒单行，超长文案（带路径的错误）稳定折行且留在屏内（优于 `Extend`，后者会横向溢出被裁）。
  Area Id 另加 flash 序号 `flash_seq`，每条新提示重走一次 sizing pass（居中不再慢一帧）。
  后台进度条浮层同处理。
- **② 根因**：flash 与后台进度条的一批文案直接写死在 app 层（`已保存: …` / `已删除 3 项` /
  `水平翻转` / `排列：线形` / `导入图片: 路径` 等），未过 `t(self.lang, …)`。**修法**：新增 29 个
  词条（文件操作、翻转/变换/移动/删除、创建图形/直线/箭头/画框/改号、导出无图两类、排列/对齐/
  分布/归一化模板与排列模式短名、进度条三条），全部改走 `t` / `fill`；
  `BackgroundOps::start_import` / `start_load` / `start_save` 增 `lang` 参数以本地化进度消息；
  对齐/分布原先用全角冒号硬拼（英文会得 `Align：Align left`），改为整句模板。
- **回归闸**：`i18n::tests::english_table_contains_no_cjk`（扫英文表禁 CJK）+
  `preferz_app::tests::flash_messages_follow_selected_language`（EN 下跑常用动作断言提示无中文）。

---

## 画框演示比例预设（plan #3，2026-09-17）

> Excalidraw 无此功能（`.ref/excalidraw` 画框仅自由缩放、无比例/纸张预设），为 PReferZ 产品特性。
> 设计沿用 `.issues` #3 并做保守取舍：入口收在选中画框的属性栏，不在创建期做候选面板。

- **core**：新增批量命令 `SetFrameSize`（`commands.rs`）+ `FrameGeom{pos, base, scale}` 几何快照，
  一次套用 = 一条 undo。redo 写新几何（base_size 落尺寸、scale 归 1、pos 按中心重算），
  undo 精确还原（含套用前 `scale≠1` 的情形）。1 个往返单测。
- **app**：`FramePreset` 枚举 + `FRAME_PRESETS` 清单（演示比例 `16:9/16:10/4:3/3:2/1:1`
  + 纸张 `A4 竖/横`）；`apply_frame_preset` 几何换算——
  - 比例类：保持画框当前**有效长边**长度、只调短边到目标比（缩放观感稳定，不引入 DPI 假设）；
  - 纸张类：固定像素绝对值（A4 按 **96 DPI** 换算 210×297mm → 794×1123）；
  - 两种均以**画框中心**为锚点重算左上角。`render_frame_props` 编号节加标签 + 新增「比例/纸张预设」
    `ComboBox`，点击即套用并 flash；多选画框一次批量应用。
- **i18n**：新增 `PropsFrameNumber` + 预设标签/`FramePresetLabel`/`FramePresetPick`/
  `FlashFramePresetApplied` 共 10 词条（比例名为 ASCII，A4 用 "A4 portrait/landscape"，
  英文表无 CJK 回归闸通过）。
- **取舍**：自定义比例输入本轮不做（留后续）；仅改画框边框几何，框内成员按既有几何归属
  在演示进入时重算（与手柄缩放同口径）。
- ✅ 2026-09-28 人工复验通过（选中画框→属性栏套预设→中心不变地变形→`Ctrl+Z` 一步还原）。

---

## 架构整固：core 下沉 + preferz_app.rs 拆分（Steps 0–3，2026-09-17~18）

> 框架级重构，**全程零行为改动**、分步落地、每步独立跑质量门；测试计数恒定
> （bin 62 / core 113 / fileio 7）。原 `.agents/plans/core-sink-and-app-decomposition.md`
> 已归档删除，本节即其交付收拢。分层不变量已固化进 `AGENTS.md`「Architecture /
> Must-Know」与 [ADR-0008](adr/0008-viewport-in-core.md)。

- **触发**：`preferz_app.rs` 单文件 9230 行（全库 src 的 43%）= 装了 9 类职责的上帝对象；
  binary（13681 行）远厚于 core（6870 行），core 显薄。**边界结论 = 保留三 crate 不合并**
  （兑现而非推翻 [ADR-0001](adr/0001-workspace-crate-layout.md)）：真问题是"太多 L1 被困在
  binary"，方向是往 core 下沉，不是往上合并。
- **分层判据（L1/L2/L3）**：core 只收"无副作用、只吃领域数据的决策"（L1）；egui↔core 编排
  （L2：读事件、活 `ViewportState`/`UndoStack`/`DragState`、`request_repaint`、`BackgroundOps`、
  config 落盘、键位派发）与 egui 渲染（L3）明确留 binary（D2 已拍板）。
- **Step 1**（`9462e8f`）：纯决策下沉——`snap_polygon_point`→`preferz_core::snap`（+4 单测迁）、
  新增 `Scene::content_bounding_rect`（+2 单测），`fit_to_screen`/`zoom_to_selection` 改委托 core。
  `Prop`/`prop`/`prop_cmd` 属性面板经代码事实判定为 L2 机器，**不下沉**。
- **Step 2（枢纽）**（`7b70c2a` + ADR-0008 `a27704d`）：`ViewportState` 下沉 `preferz_core::viewport`
  （纯 `Screen*`/`Canvas*` euclid 类型，3 测试随之迁入）；`app/viewport.rs` 收为**桥接层**
  （重导出 + 本地扩展 trait `ViewportEgui`）。egui↔core 坐标边界收缩成唯一两个转换点
  （`Pos2↔ScreenPoint`、`Rect↔ScreenRect`），只落在 L2 输入边 / L3 绘制边。修订
  [ADR-0002](adr/0002-coordinate-systems-euclid.md) 的 "Viewport→binary" 归属行。
- **Step 3**（`20ef824`/`b62bc96`/`cb0b304`/`8df4c14`）：`preferz_app.rs`→`preferz_app/mod.rs`，
  拆为 **12 个同级子模块**（export/config/background_ops/render/present/text_edit/context_menu/
  file_io/actions/settings/drag/props）；mod.rs **9230→2839**，只留 struct + 共享类型/常量 +
  `ui()` 派发 + infra + 快捷键。机制：子模块 `use super::*;` 够到父私有项，搬出方法加 `pub(crate)`；
  逐字搬迁、每簇三件套全绿。
- **Step 4（按 D2/D3 判定不做）**：`update_drag_preview` 的 `(起点,当前点,aspect,snap,mode)→
  Transform/Command` 与端点/延伸/闭合交互态强耦合 egui 事件与瞬时 `DragState`，属 L2 编排，
  留 app；如未来要无头测，先写 core 决策单测钉死语义再动壳。
- **文档面**（`97bc505`）：`AGENTS.md` 同步架构布局、L1/L2/L3 分层与 `ViewportEgui` 坐标边界约定。
- 自动化门全绿 + `cargo run` 启动无 panic；GUI 交互动画手感为 Feihei 手工验收项。

---

## 依赖大版本升级：egui/eframe 0.29 → 0.36 + rusqlite 0.31 → 0.40（2026-09-17~20）

> 两项都是"单次 bump、不留兼容写法"的直推升级，**不改用户可见功能**。两份计划文档
> （`egui-029-to-036-upgrade.md` / `rusqlite-031-to-040-upgrade.md`）已随结项归档删除
> （2026-11-25），要点全部收录于本节。

- **egui/eframe 0.29.1 → 0.36.2**（`54a9f07` + `dcf4d9a` + `c67779e`，2026-09-17）：单次 bump
  0.29 → 0.36（跨 7 个 minor，0.30–0.36 的 deprecated API 已全部移除，中间版本只是徒增工作），
  全仓调用点直接以 0.36 API 重写。**backend 换成 glow、显式关掉 eframe 默认 features 以绕开
  wgpu**（`dcf4d9a`）——顺带解释后续「滚轮缩放灵敏度折半」（glow 后端手感差异，`253447b` 已对齐
  观感）。回归修复：`Shift+数字` 快捷键在 0.36 失效（`8dd963d`，`Event::Key.key` 改逻辑键，
  靠 `physical_key` 回退命中）。
- **rusqlite 0.31.0 → 0.40.2**（`a72c508`，2026-09-20）：跨 9 个 minor，但本项目用法极窄（仅
  `preferz-fileio/src/prz.rs` 一文件约 20 个调用点、全是基础 API），**API 层面近乎零改动**，实质
  变化是 bundled SQLite 引擎 3.45 → 3.53.2。静态门全绿；待真实 `.prz` 往返手测。
- 同期低风险 bump + 清死依赖（`2fad783`）：uuid / flate2 / log / embed-resource，移除零引用的
  `thiserror`。

---

## 徒手绘制（freedraw）速度锥形墨迹（plan #10，2026-09-18~20）

> 向 Excalidraw 对齐的徒手笔迹：新增 `Tool::Freehand` + `ItemKind::Freedraw`，用**运笔速度**
> 模拟压感（egui 无指针压感输入）给出「收笔尖、运笔粗」的锥形墨迹。交付四步：
> `1a8cda6`（墨迹主体）→ `f869b86`（改逐段描边，修「画成区域而非描边」）→
> `b70c2a3`（选中可改属性）→ `e1f46d8`（Catmull-Rom 平滑）。✅ 2026-09-20 Feihei `cargo run` 复验通过。

- **数据模型**：`ItemKind::Freedraw { points(局部坐标，AABB 左上原点), pressures(相对笔宽乘子
  0..1，速度锥形), stroke_width(基准宽，画布单位), color }`。**形状与粗细分离**——`pressures`
  只承载「每点多细」的相对乘子，绝对宽 = `stroke_width × pressure × scale`；改粗细只动一个标量，
  属性 undo 快照因此保持 `Copy`（不随点携带 `Vec`）。
- **core（L1，无头可测）** `freedraw.rs`：
  - `pressures_from_spacing(points, zoom)`——相邻点间距 / zoom 当速度代理（快→点稀→细），
    三点滑动平均 + 首尾 `apply_end_taper` 收笔锥形，乘子恒 ∈ (`MIN_PRESSURE`, 1]，zoom 稳定；
  - `smooth_centerline(points, pressures, samples)`——Catmull-Rom 逐段加密重采样（`SMOOTH_SAMPLES=8`）
    + 逐点压力线性插值；端点严格保留；少于 3 点或点/压力长度不匹配时原样直通；
  - `Item::new_freedraw`（AABB 局部归一，`pos` = AABB 左上）+ `base_size`/`bounding_rect`/
    `contains_canvas_point`（到中心线距离 ≤ 该点半宽 + `HIT_SLOP`）加 Freedraw 分支；
  - 批量命令 `SetFreedrawStyle` + `FreedrawStyle{color, stroke_width}`（`Copy` 快照，只回写
    宽/色两点，点集与压力不动）。
- **stylers（L3）** `freedraw_stroke_shapes`：沿中心线**逐段** `line_segment`（段宽 = 两端点半宽之和）
  + 每点 `circle_filled` 圆帽拼描边。**关键教训**：不能把中心线两侧偏移闭合成 ribbon 轮廓再填充——
  弯曲/回环处两侧边界自交，非零环绕三角化会把内部填成实心区域（即用户所报「画出区域而非描边」）。
  `build_freedraw_visuals` 把局部点/宽经 `to_screen` 变到屏幕（宽随 item scale + zoom 自然缩放），
  终稿与实时预览共用同一套描边函数。
- **app（L2）**：`Tool::Freehand` / `Action::ToolFreehand`（裸 `P` + `Num7` 双绑，对齐 Excalidraw
  字母位与本项目数字工具行）；`DragState::Drawing{raw}` 按下采集、移动按屏幕 2px 阈值过滤追点、
  释放 `finish_create_freedraw`（raw → `pressures_from_spacing` → `smooth_centerline` →
  `new_freedraw` → **一条** `AddItem` undo，<2 点丢弃、回 Select、Esc 丢笔）；实时预览同样走
  `smooth_centerline`，与落笔定型完全一致（WYSIWYG，命中检测与绘制同源）。
- **props（选中可编辑）**：`render_props_panel` 按 kind 分节，Freedraw 单列「墨迹」节
  `render_freedraw_props`——颜色调色板 + 粗细滑块（`0.5..=12` 对数），均走 `apply_continuous`
  + 新 `PropKind::Freedraw`/`PropValue::Freedraw`。dash/fill/roundness 对笔迹无意义故不给。
- **fileio**：kind 整体存于 `items.data` JSON blob，**无 `.prz` schema 迁移**（version 仍 3），
  仅 `item_kind_str` 补判别串 `"freedraw"`；存读往返单测。
- **i18n**：`ToolFreehand`（徒手 / Freedraw）、`FlashFreedrawCreated`（已绘制墨迹 / Ink created）、
  `PropsSectionFreedraw`（墨迹 / Ink）、`Action::ToolFreehand` 标签；英文表无 CJK 回归闸通过。
- **与 Excalidraw 对齐核实**：Excalidraw 的 freedraw **不吃 roughness/sloppiness**（那是几何形状级
  属性），笔迹面板暴露的是 stroke width / color / `pressure`（恒定↔变速切换）/ strokeStyle / opacity。
  故本项属性面维持「颜色 + 粗细」与之一致，**未加**手绘风格档；后续若要对齐，有意义的候选是
  pressure 开关（`pressures` 已存，切换成本低）与 strokeStyle 虚线，而非 roughness。
- 测试：core（速度→压力 5 + 平滑 3 + item 3 + 命令 1）、stylers（描边非填充 + 退化/非 Freedraw
  返回空 2）、bin 手势（锥形墨迹 + 退化丢弃仍回 Select 2）、fileio 往返 1；三件套计数
  bin 62→66 / core 113→125 / fileio 7→8。

---

## 两列数据粘贴成柱状/折线图（plan #8，2026-09-20，`fafd262`）

> ✅ 2026-09-28 人工复验通过。拍板：新 `ItemKind::Chart` 矢量渲染（非 Pixmap）、单系列、粘贴触发。

- **数据模型**：`ItemKind::Chart { chart_type(Bar/Line), base_size, labels, values, color,
  stroke_width }`（core `item.rs`，`ChartType` 枚举 + `CHART_DEFAULT_SIZE`(440×300) /
  `CHART_DEFAULT_COLOR`(Excalidraw 蓝) 常量 + `Item::new_chart` 构造器）；`base_size()` 走
  Frame 同款分支，变换框/命中/排列天然可用。
- **粘贴检测顺序**：`paste_from_clipboard` **先 `get_text()`**——Excel/表格软件复制单元格时
  剪贴板同时带位图+文本，图片优先会把数据表截成位图；文本解析为 2 列数值 → 暂存
  `pending_chart` 弹「柱状/折线/取消」选择浮层；非 2 列数值回退图片路径（行为不变）。
- **core（L1，无头可测）** `chart.rs`：`parse_two_column_data`——TSV/CSV、CRLF、首尾空行、
  ≥2 数据行、仅首行可作表头丢弃（表头+单数据行拒绝）、恰 2 列否则拒绝、支持负值；8 单测。
- **渲染**：`draw_chart_item`（render.rs）逐段矢量绘制——横向网格 + 数值刻度 + 左/下坐标轴 +
  柱（凸多边形，零线随数据范围浮动，支持负值）或折线（含圆点标记）+ 底部类别标签；线宽/
  字号乘 `scale`（item scale × zoom）随视图缩放；文字不随 item 旋转（首轮取舍，标签恒水平）；
  明暗主题各自取轴/网格/标签色。
- **fileio**：`item_kind_str` 补 `"chart"`；kind JSON blob 无 schema 迁移；存读往返单测。
- **取色器**：`sample_item_pixel` Chart 分支与 Text 同款简化采样（命中返回系列色）。
- **i18n**：`ChartChooser*` 4 词条 + `FlashChartCreated`；`create_chart_from_pending`
  落点=视口中心（同图片导入），一条 `AddItem` undo。
- 测试：core 解析 8 + fileio 往返 1（中文标签/负值/尺寸/颜色断言）。

## mermaid 代码转流程图（plan #9，2026-09-20，`edb6a6a`）

> ✅ 2026-09-28 人工复验通过。拍板：受限自研 Rust 解析器（零依赖，否决 WASM）。

- **core（L1，无头可测）** `mermaid.rs`：
  - `parse_mermaid_flowchart`——首行 `flowchart|graph TD|TB|BT|LR|RL`；节点 `id[标签]`(矩形)/
    `id(标签)`(椭圆)/`id{标签}`(菱形)/裸 `id`；边仅 `-->`（可链式 `a --> b --> c`，重复引用
    合并同节点、定义覆盖裸引用默认）；边标签 `|text|`、无向线/虚线/粗线箭头、subgraph 均
    **报错并带行号**；`%%` 注释与空行跳过；8 单测。
  - `layout_flowchart`——分层布局：层级=最长路径深度（边松弛至多 n 轮，环自然收敛不挂起），
    同层按出现顺序排布、整行交叉轴居中；层间距/同层间距 `MERMAID_GAP=100`（对齐 plan #7
    `FLOWCHART_GAP` 语义）；节点尺寸按标签估宽（CJK 14px/ASCII 8px，菱形加宽防文字出界）。
- **app 生成** `generate_mermaid_flowchart`（actions.rs）：解析+布局 → 每节点一个 Shape +
  `Item::new_text_in` 绑定文字（随容器联动），每边一条两端 `EndpointBinding` 绑定的直箭头
  （复用 plan #7 `edge_anchor_local`，锚点=双方相对的边中点、主轴取中心差主导轴）→ 整批
  `AddItems` 一条 undo、生成后全选节点；落点=布局包围盒居中到视口中心。解析失败**不关窗、
  保留输入**，错误经 flash 指出行号。
- **入口**：右键菜单「Mermaid 图表…」（🔷）→ 居中弹窗：多行 code editor 输入 + 支持语法提示
  + 生成/取消。
- **i18n**：`MenuMermaid`/`MermaidTitle`/`MermaidPlaceholder`/`MermaidGenerate`/
  `FlashMermaidParseFailed`/`FlashMermaidCreated`。
- 测试：core 解析 5 + 布局 3；bin 生成（8 item = 3 形状+3 绑定文字+2 箭头、两端绑定、
  一条 undo 一步撤回/redo 恢复）+ 解析失败保留输入 2。
- **后续补充（2026-10-02）**：标签内 HTML `<br>` 变体（`<br>` / `<br/>` / `<br />`，
  大小写不敏感——mermaid 官方语义 = 换行、LLM 生成高频）在解析期转 `\n`，节点 / pipe 边 /
  inline 边三条标签路径全覆盖（`decode_br`）；`estimate_size` 按 `\n` 分行取最大行宽 +
  每多一行加 `MERMAID_LINE_H=24`（18px 字号实际 galley 行高）。其余 HTML 富文本标签
  （`<b>`/`<i>` 等）egui 无富文本渲染能力，原样保留。测试 core 18 + bin 3 全过。

## 自动保存（plan #5，2026-09-20，`96cf8ac`）

> ✅ 2026-09-28 人工复验通过。拍板：独立 `.prz.autosave`（不覆盖原文件）+ 30s debounce
> + 打开文件时恢复提示。

- **触发**：`mark_dirty()`（收口 push_cmd / perform_undo / perform_redo 的 dirty 标记）重置
  debounce 计时起点 `autosave_dirty_since`；update 循环 `tick_autosave`——启用 && dirty &&
  打开着 `.prz` && 无保存任务在途 && 距上次变更 ≥ 间隔（默认 30s，最小 10s）→ 后台写
  `foo.prz.autosave`（`autosave_path_for`：原路径追加 `.autosave`）。**不进 undo、不清除文档
  未保存状态、不改 current_file**（原文件 Ctrl+S 语义不变）；手动保存成功时计时清零。
- **结果分流**：`poll_background` 按目标路径后缀 `.autosave` 识别——自动保存静默完成（失败才
  flash），不触发「已保存」/ pending 关闭新建动作；手动保存分支原样。
- **恢复**：`finish_load` 打开成功后 `newer_autosave_for`——同目录 `.autosave` 存在且 mtime
  晚于原文件（原文件 mtime 不可得时有备份即提示）→ 弹「恢复/忽略」浮层；恢复=载入备份内容
  但 current_file 仍指原 `.prz`、内容视作未保存（dirty），不污染最近文件列表；忽略=保留备份
  不删。
- **设置**：面板新增「自动保存」节——开关 checkbox（默认开）+ 无操作秒数滑块（10–300），
  变更即持久化；`UserConfig` 增 `autosave_enabled`(serde default fn=**true**，手写
  `Default` 防止缺省 false)/`autosave_interval`(default 30)。
- **fileio 重构**：`start_save` 拆出 `start_save_common`（文案参数化），新增 `start_autosave`
  （进度条文案「自动保存: {path}」）；`BackgroundOps::start_save_msg` 承接（原 `start_save`
  删除，文案上移调用方）。
- **i18n**：`SettingsAutosave*` 3 / `ProgressAutosave` / `AutosaveRestorePrompt` /
  `AutosaveRestore` / `AutosaveDismiss` / `FlashAutosaveFailed`。
- 测试：bin 5（路径后缀、备份检测新/旧/无、tick 触发写盘且保持 dirty/计时清零、未命名与
  未到时不触发、分流谓词）。

---

## 悬浮 HUD / 边栏动画 / 调色板与框选对齐 Excalidraw 批（2026-09-21~22）

> 一次围绕「界面手感与 Excalidraw 对齐」的连续批次，共 16 个 commit（`95bdc8e` … `220c63b`）。

- **布局去底栏化**（`95bdc8e`）：工具栏 / 属性栏改左下 + 右侧**悬浮 bar**，圆角倒角 + 快捷键角标；
  底栏此前已移除（`96df005`），缩放与语言切换收进悬浮 HUD。
- **边栏显隐与动画**（`8647619` + `ba6abbc` + `ab47792` + `bc20149`）：`T` 切工具栏 / `N` 切属性栏，
  滑入滑出动画。四轮修bug链：去掉 smoothstep 贴边卡顿 → 消除跳变/首帧闪现 → `constrain`
  clamp 残留 + 填充图案竖排。右侧栏格式统一 + 自动高度 + 滚轮透传（`dd569ad`）。
- **属性样式分档步进器**（`48af469`）：滑块改步进器（与描边档位惯例一致）+ z 序「上移/下移一层」。
- **调色板重做**（`4a30e02` + `e2c868d`）：内联 picks + Colors / Shades / Hex 三层弹层，文字色
  跟随边框；Shades 恒显示（非色板色取最近色系）+ 移除文字背景入口；文字/填充调色板加「跟随
  形状」格（默认跟随，可切回，`31eb1f7`）。对齐按钮 ⇤⇥⇡⇣ 豆腐块修复（`788142c`：思源黑体无该
  字形，换用已有 ←→↑↓）。
- **框选 CAD 语义**（`ac6a096`）：左→右 = 窗口选择、右→左 = 交叉选择 + 修四向视觉。
- **右下角缩放 HUD 可编辑**（`220c63b`）：数字输入回车 + ± 步进按钮。
- **画框比例并入全局**（`fab015d`）：「跟随全局比例」并入比例下拉，取消独立 bool（`3096ca5`
  全局画框比例设置 + 侧栏勾选联动）。
- **手写体换真字体**（`0dfe3f8`）：伪手写渲染改为**内嵌 851 远星夜行**（GB2312 + ASCII 子集，
  原始 ttf 不进 git，经 `build.rs` deflate 压缩嵌入、运行时解压）——兑现 plan #1「不嵌第二套
  TTF」的**推翻**：真字形观感优于伪手写。调色板圆点改用思源黑体有字形的 `●`（U+25CF，修复
  豆腐块，`9562ce3`）。
- **透明背景线性化**（`a2bf25f` / `d69ec7b` / `2b96ce4` / `6124b3d`）：app 背景不透明度改线性
  插值、图片 mesh tint 改预乘（否则 pixmap 不透明度不随 alpha 淡出）、不透明度滑块下限统一
  0.1 → 0.15（背景与图片一致）。
- **依赖**：`fit-to-content` 绕过交互缩放钳制（`8170640`）。

---

## 流程图同向创建改分叉避让（plan #7 二次更正，2026-09-22，`c89448b`）

> 反馈：选中已有下一节点的图形再按 `Ctrl+同向`，新节点全叠进"邻居远边"同一格 → 重叠，
> 未形成分叉。原 2026-09-14 `8ba4ac5` 的"邻居旁外推"（主轴=邻居远边 + GAP）根治不了
> （`find_connected_neighbor` 恒返回同一最近邻居，反复同向创建必然叠位）。

- **落位算法移植**：新增 core 纯函数模块 `preferz_core::flowchart::place_node`（egui-free、
  L1、可无头单测）——移植 Excalidraw `flowchart.ts::placeCluster` 的单节点退化：`mergeIntervals`
  + `intervalIsFree` + `findNearestFreeSlot`（两侧搜索、平票偏正方向）。
- **语义**：**主轴**恒固定在**源**边界外 `FLOWCHART_GAP=100`（不随邻居外推）；**交叉轴**把新节点
  在该列带内滑到离源中心**最近空位**。同向已有下一节点 → 自动上下**分叉**；无邻居 → 退化为原
  "源旁 100px、交叉轴居中"单链（回归零变化）。
- **障碍集**：binary `connected_flowchart_rects` 沿双端绑定 Polyline 双向 BFS，取与源同**连通子图**
  的节点包围盒（对齐 Excalidraw `getConnectedFlowchartNodes` #8518，无关散落图形不干扰）。
- **仍不做** pending 簇预览/簇增长/抬起提交（保持"按下即提交 + 选区跳新节点"）；仍用直箭头（无
  elbow），分叉时箭头=源边中点→新节点对边斜线。
- **代码面**：`actions.rs::add_connected_shape` 落位块换成 `flowchart::place_node`；binary 的 `FlowDir`
  在调用点映射到 core `flowchart::FlowDir`；`find_connected_neighbor`（仅供 `Alt+方向` 导航）不变。
- **测试**：core `flowchart.rs` 6 项（居中/占用滑下方/第三个取最近上方空位/带外障碍忽略/向上方向…）；
  原 binary `add_connected_shape_places_sibling_next_to_existing_neighbor` 改写为
  `add_connected_shape_forks_around_existing_neighbor`（C=(230,190) 上下分叉，替代旧 (450,10) 外推）。
  质量门全绿（fmt / `clippy -D warnings` / `cargo test --workspace`：core 171 + lib 75 + main 2 + fileio 9）。

## 折线新增直角折线 elbow 曲线模式（plan #7 配套，2026-09-22，`7f97f47` + `a0e09f4`）

> 承接上一节：分叉的斜向箭头不够好看。Excalidraw 的 elbow **不是新元素类型**，而是线性
> 元素上的一条路径模式（`type:"arrow"` + `elbowed:bool`，`types.ts:357`；子类型由
> `getLinearElementSubType` 从 `elbowed`/`roundness`/端点 派生，`typeChecks.ts:359-372`）。
> 本仓库线性对象统一在 `ShapeType::Polyline`，路径模式走 `CurveType`（`Straight`/`Curved`）——
> elbow 就是给它加第三态。

- **零 schema**：`CurveType` 加 `Elbow`（serde `"elbow"`，`#[serde(default)]` 旧档回落 `Straight`）；
  `ItemKind::Shape` 不加字段——elbow 是**渲染期即时展开**（与 `Curved` 的 Catmull-Rom 同策），
  `points` 仍只存两端点。
- **core `item::elbow_polyline`**（L1、命中与渲染共用、可无头单测）：两点 → 正交折线；启发式
  **沿较小 Δ 的轴先走短腿再垂直转折**。对流程图连线恒正确（主轴间距固定 = gap、叉距总更大
  → 首末段沿两端朝向边界的法线离开/进入：右/左连线水平先走、上/下连线垂直先走）；近共轴 → 直线。
  无需存 lead-axis。
- **接缝（三处一致）**：渲染 `ui::stylers::outline_points` 的 `Elbow` 分支、命中
  `item::contains_canvas_point` 的 `Elbow` 分支——二者调同一 `elbow_polyline`；**逐像素导出**走
  命中测试，自动跟随。`RoughStyler::is_smooth` 对 Elbow 返回 false（当直边逐段抖动，可接受）。
- **UI**：属性栏线性对象「边角」选择器 2 态 → 3 态（尖角/圆滑/直角），i18n `StyleCurveElbow`
  （EN `Elbow` / ZH `直角`）。`SetCurveType` 命令与 `push_poly_curve` 天然支持第三态，零改。
- **默认**：`add_connected_shape` 新建的流程图箭头 `curve_type = Elbow`（分叉自动正交；两端共线的
  首链仍是直线）。
- **本轮仍不做**：绕节点障碍的 elbow 路由（Excalidraw 完整版 A\*）——见 §决策点归档 L21，该项**已取消**。
- **测试**：core 新增 3 项（较小 Δ 轴选向 / 正交+端点保持 / 共轴与非两点回退）；
  质量门全绿（fmt / `clippy -D warnings` / `cargo test --workspace`：core 174 + lib 75 + main 2 + fileio 9）+ 无头冒烟。
- **编辑护栏（同批修复）**：elbow 线**不暴露段中点加点手柄**——`transform_handles` 的命中
  与绘制两处按 `is_elbow_line` 跳过 `SegmentMid`。原因：段中点手柄按**存储两点（对角弦）**取位，
  拖它会 `points.insert` 一个真顶点使 `points.len()!=2` → `elbow_polyline` 判非两点、直接返回原始
  折线 → 退化成多段线且属性栏切回“直角”也不重路由（改不回）。护栏后 elbow 恒两点、只拖端点 +
  面板可自由来回切。**多拐点自由重路由**需真正的直角路由器（naive「每段各自正交化」会在抓拐点瞬间
  把另一根 bar 顶偏、形状跳变），当时登记为 plan 前瞻项、暂不做——后由 #21 的多顶点「顶点锚定
  bar」模型以另一种方式兑现（用户顶点 + 双击插入，非自动路由，见 L21）。新增谓词回归测试 1 项
  （lib 76）。

---

## elbow 直角折线 bar 可拖（plan #16 E1，2026-09-23，`2165847`）

> 承接上一节：elbow 曲线模式已交付但走线恒居中、不可定制。本轮补 **E1 单段 bar 可拖**
> （E2 障碍避让路由——见 §决策点归档 L21，已取消：多顶点 elbow 的手动绕行已够用）。

- **存储**：`ItemKind::Shape` 加 `elbow_mid_offset: f32`（`#[serde(default)]`=0，`.prz` 零迁移）。
  定义为**交叉轴偏移**：以两端点连线为纵轴、bar 沿横轴偏离中点的有符号距离——旋转时随端点
  局部轴系天然跟随。偏移存原值不 clamp（用户意图），clamp 属几何层职责。
- **几何** `elbow_polyline_offset(pts, offset)`：转折点沿交叉轴平移；offset=0 退化为现行为
  （`elbow_polyline` 薄封装保留向后兼容）；`bar_axis` clamp 在两端点之间防回钩；`dedup()` 去零长段
  （防箭头方向 NaN）。三处消费点同源：core 命中 `contains_canvas_point`、binary 渲染
  `stylers::outline_points`、导出经 contains 间接共用。
- **命令** `SetElbowOffset`（Copy 快照命令）：单项 `new` / 批量 `new_batch` / `with_preview_applied`；
  undo/redo 写回原值，redo 不 clamp（命令只存用户意图原值）。
- **交互**：
  - `Handle::ElbowBar` 手柄：`elbow_bar_screen_segment` 取 bar 两端屏幕坐标；带状命中
    （`ELBOW_BAR_HIT_PX=8.0`，`max(stroke_width, 8px/zoom)`）；render 画 bar 中点小方块。
  - `DragState::ElbowBar { item_id, start_canvas, start_offset }`：begin_drag 读现 offset 进态；
    update_drag_preview 算 `delta_local = inv.transform_vector(current - start)`，按 `|dx|<=|dy|`
    取 `.x` 或 `.y`，`new_offset = start_offset + d` 直改 `item.kind.elbow_mid_offset`；
    end_drag 若有变化 push `SetElbowOffset::new(...).with_preview_applied(true)`，无变化不产生命令。
  - 编辑护栏升级：elbow 线从「不吐段中点手柄」改为「吐 bar 手柄」（拖 bar ≠ 加顶点，两点不变量不破）。
- **联动**：`resolve_bindings` 重算端点后用现 offset 重建走线——端点动、bar 相对位置保持
  （Excalidraw renormalization 的单段退化）。
- **i18n**：E1 无 flash 无面板输入，零新词条。
- **测试**：core 新增 4 项（偏移沿短轴平移 bar / clamp 不出回钩 / serde 往返+旧档默认 /
  offset 影响 contains_canvas_point）+ `SetElbowOffset` 批量 undo/redo 1 项；质量门全绿
  （fmt / `clippy -D warnings` / core 186 passed）。
- **E2（已取消）**：障碍避让路由原拟移植 Excalidraw `elbowArrow.ts` 的 grid + A\*，让连线自动绕开
  节点。#21 的多顶点「顶点锚定 bar」模型交付后**取消**——双击插入顶点 + 拖顶点即可手动绕行，
  自动路由的边际价值不足以覆盖成本（core 新增 `elbow.rs` 600–1000 行，且单 `elbow_mid_offset`
  字段不够用、需升级存储）。见 §决策点归档 L21。

---

## elbow 多顶点逐段展开（plan #19 E1.5，2026-09-24，`dca5e8a`，已被 §顶点锚定 bar 取代）

> 承接 E1：elbow bar 可拖交付后，对照 Excalidraw 发现其 line/arrow 类型分裂（`elbowed` 仅 arrow、
> UI 三态仅 arrow 可见、切 elbow 丢中间点）。**拍板不跟随**，保持 PReferZ 统一设计（全 Polyline +
> `CurveType` 三态），把多顶点折线切 elbow 的「静默无效」歧义升级为**多顶点逐段正交展开**。

- **几何** `elbow_multi_polyline(pts, closed)`：每段相邻顶点独立经 `elbow_polyline_offset` 居中
  正交化（offset=0），拼接成整体折线；段间共享顶点拼接时跳过下段首点去重；`closed` 时补末段回首点，
  **保留首尾重合**（闭环折线点列首尾相连，windows(2) 覆盖末段→首点，视觉闭环由显式末段保证）。
  退化（<2 点）原样返回；两点等价 `elbow_polyline`（居中）；近共轴段返回直线拼接天然正确。
- **分流**：`contains_canvas_point` 与 `stylers::outline_points` 的 Elbow 分支按点数分流——
  两点走 `elbow_polyline_offset`（带 offset，E1 行为不变）、多顶点走 `elbow_multi_polyline`。
- **护栏升级** `is_two_point_elbow_line`：段中点手柄（SegmentMid）对多顶点 elbow **恢复**（加顶点后
  与相邻顶点正交连接）、两点线仍压制（对角弦中点破坏两点不变量）；bar 手柄仅两点线出现
  （多段居中不消费 `elbow_mid_offset`）。
- **切换入口** `push_poly_curve`：切 elbow 时若 `closed=true` 打包 `SetClosed(false)`（`MultiCommand`
  一条 undo）——闭合折线转开放、顶点全保留、末段连回首点视觉闭环。
- **决策（2026-09-24，全按推荐）**：① 闭合→开放+末段回首点（视觉闭环）；② 多段居中（offset 仅两点线）；
  ③ SegmentMid 恢复（多顶点）、两点线压制。
- **测试**：core 新增 5 项（退化/两点等价/多顶点正交+顶点保留/闭合末段回首点/共轴段拼接）；
  binary `is_two_point_elbow_line` 测试更新（多顶点 elbow 不压制段中点）；质量门全绿
  （fmt / `clippy -D warnings` / core 191 passed）。
- **不做**：逐段独立偏移（拍板居中，将来 `#[serde(default)]` 升级兼容）。

## elbow 多顶点改「顶点锚定 bar」纯函数推导（plan #21，2026-09-24，`ea77f02`）

> 用户反馈 #19 逐段居中 Z 展开两大问题：顶点一多折线碎乱（3 顶点出 7 段）、段中点拖拽=插顶点
> 与两点线「拖 bar=平移走线」体验割裂。调研 Excalidraw `elbowArrow.ts`（fixedSegments +
> `handleSegmentRenormalization` 共线合并/短段折叠/索引重编号）后拍板**不引入 fixedSegments**——
> PReferZ 的 elbow 与 polyline 同类型可互转、顶点必须保留，改为「顶点锚定 bar」：顶点仍是唯一
> 用户数据，路径降级为纯函数 `f(points)`，零新增存储、零 `.prz` 迁移。

- **几何** `elbow_vertex_polyline(pts, closed)`（**替换** `elbow_multi_polyline`）：每个中间顶点
  锚定一根正交 bar——bar 过顶点本身、取向垂直于 (前邻, 后邻) 主导轴（`|dx|<=|dy|` → 竖 bar，
  与两点线短轴优先启发式一致）；跑段在相邻 bar 间垂直连接，端点处沿轴进入。3 顶点只出 3 段
  （V 形穿点 → 一座"桥"，顶点恰为 bar 中点）。拖顶点=平移整根 bar（单自由度），相邻坐标对齐时
  零长段被 dedup 吃掉、折线自动直化——**对齐合并免费获得**，无需 Excalidraw 的重编号簿记。
  `closed=true` 末段连回首点；两点开放链等价 `elbow_polyline`（E1 行为不变）。
- **分流**：`contains_canvas_point` 与 `stylers::outline_points` 同步换用新函数（两点仍走
  `elbow_polyline_offset` 带 offset）。
- **护栏** `is_elbow_line`：段中点手柄对**任意顶点数 elbow 一律压制**（拖拽加点手势废止；
  加顶点留待显式手势 DP-A，临时可切 polyline 编辑后切回）；bar 手柄仍仅两点线。
- **已接受特性**：①顶点严格处于 bar「中点」仅对称情形成立，一般情形顶点在 bar 上、bar 遍历
  范围由相邻几何决定；②bar 取向取决于邻居对主导轴，拖动越过对角阈值时取向 90° 翻转
  （滞回 DP-B 先不做，观察反馈）。
- **测试**：core 新增/替换 8 项（退化/两点等价+闭环/V 形桥/台阶/对齐自动直化/顶点保留+正交/
  闭合末段回首点/共轴段）；binary 手柄测试更新（多顶点 elbow 同样压制段中点）；质量门全绿
  （fmt / `clippy -D warnings` / core 194 passed；`tick_autosave_writes_sidecar_and_keeps_doc_dirty`
  经干净 HEAD 复现为先前已存在的无关失败）。
- **不做**：Excalidraw `fixedSegments` 模型与 A* 避让路由（E2 后于本节取消，见 L21）；`elbow_mid_offset`
  推广到多顶点（多顶点用户意图由顶点位置表达）。

---

## elbow 多顶点双击插入顶点（plan #21 DP-A/DP-B 拍板，2026-09-24，`7312a01`）

> 承接 #21 主体交付：DP-A 拍板「双击段插入顶点」、DP-B 拍板「取向翻转不加滞回」。

- **双击插入**：多顶点 elbow 的段中点手柄恢复，但**只认双击**（单击吞掉不动作）、位置改为
  **双击插入候选点**——core 新增 `elbow_insert_candidates(pts, closed)` 纯函数：候选点取该段在
  推导路径上覆盖的笔直小段（跑段 / bar 半段，含锚点把 bar 一分为二的段归属标注）中点，并过两条
  硬校验：①**视觉不变**——插入后 `elbow_vertex_polyline` 共线简化与原路径逐点一致（插入会改变
  相邻 bar 取向判定，中点未必安全；不安全时沿小段换采样 0.25/0.75，仍不安全则该小段无候选）；
  ②**可拖动**——新顶点小幅移动改变路径（滤掉 bar ⊥ 小段的惰性顶点）。已知覆盖缺口：端点侧
  小段主导轴取向不利时可能整段无候选（可接受退化）。
- **交互闭环（首版，后被「修正二」替换）**：插入后进入端点拖拽（复用 `LineEndpoint`），未拖动
  释放**保留**顶点
  （新增 `keep_inserted` 标志，区别于普通段中点加点「未拖动即移除」）；一条 `EditShapePoints`
  undo。双击判定在 press 沿自跟踪（`last_primary_press`，0.3s / 6px）——egui
  `button_double_clicked` 释放沿才置位，按下沿用不上；双击插入进行中短路「双击线/空白 →
  新建文本便签」与 `drag = Idle` 重置（防预览顶点成孤儿）。两点 elbow 不受影响（仍无段中点、
  仅 bar 手柄）。
- **验收反馈修正（2026-09-24，用户实测「双击没法创建新节点」）**：首版命中区仅为候选点上的
  6px 小方块，必须精确点中方块、且单击被整段吞掉 → 实际很难触发。改为 **整段推导路径带状命中**
  （core 候选带 `span` = 该段覆盖的完整折线，容差复用 bar 手柄 8px）：双击线上任意处即在该段
  通过校验的候选点插入，浅黄方块退化为「落点提示」；**单击不吞**（`continue` 穿透到常规
  选中/移动）；press 沿双击阈值放宽到 0.5s / 12px。补两项 binary 交互测试：双击候选带内 →
  加点 + 一条 undo + undo 还原、单击同点 → 不加点且进入移动拖拽。
- **验收反馈修正二（2026-09-24，用户追问「双击是不是被添加文字占用了」→ 命中）**：确实被占用，
  根因是**判定放错了事件沿**。egui 的 `double_clicked()` 在**释放沿**才成形；首版在按下沿自跟踪
  (`last_primary_press`，0.5s / 12px) 判双击，阈值比 egui 严 → 我的判定漏、egui 仍判为双击 →
  落进「双击线/空白 → 新建文本便签」分支。现改为释放沿双击分支**先**调
  `insert_elbow_vertex_at(pos)`（命中即消费本次双击、不再建文本），并删除按下沿全套机制
  （`last_primary_press` 字段、`begin_drag` 的 `double_click` 参数、`LineEndpoint.keep_inserted`
  及 end_drag 的未拖动移除豁免）。取舍：失去"加点即拖"合一手势（落点后由顶点手柄继续拖），
  换来单一可信双击信号 + 少一套自维护计时状态。命中改为不依赖选中态（取落点顶层 item），
  编组内的 elbow 线双击同样成立。
- **落点偏好（同轮改进）**：`elbow_insert_candidates(pts, closed, click)` 加可选落点提示（同一
  局部坐标系）——小段按离落点远近排序、优先试落点在该小段上的投影，投影不安全（改道 / 惰性）才
  退回中点 / 偏侧点，即"双击哪儿就长在哪儿"。手柄几何侧传 `None`（候选方块位置须与鼠标无关）。
- **测试**：core 新增 4 项（两点/退化空候选、V 形 on-path+live 复核、回钩形改道采样点淘汰、
  闭合三角形插入）+ 落点偏好 1 项；binary 交互测试 2 项（释放沿带内插入 + undo 还原、单击穿透到
  移动不加点；带外/两点 elbow/尖角折线不消费）；binary 手柄测试更新。质量门全绿（fmt /
  `clippy -D warnings` / core 199 + binary 78 passed；`tick_autosave_writes_sidecar_and_keeps_doc_dirty`
  为先前已存在的无关失败，干净 HEAD 复现）。

---

## 文字工具 + 双击职责归位（plan #22，2026-09-25，`da2bd1e`）

> #21 做 elbow「双击段加点」时暴露：画布双击一直被「新建文本便签」占用（spec 早期定的
> P2-5 入口），两个手势抢同一信号。**拍板（用户提议）**：双击属于元素编辑，新建文本属于
> 工具——照 Excalidraw 那样给文本一个独立工具入口。

- **文字工具**：`Tool::Text` + `Action::ToolText`（默认绑 `Num8`）+ 工具栏「T」按钮（角标 8）
  + i18n 标签/动作描述（中英）。`begin_drag` 的 Text 分支 = 落点 `begin_free_text_at(canvas_pos)`
  起自由文本，并**立即回 Select**（一次性工具）；提交/取消沿用既有 Enter / Esc / 失焦路径
  （编辑期间 `begin_drag` 顶部的 `editing_text` 守卫挡住画布）。
- **删除双击建文本**：`ui()` 双击分支中「线/箭头/空白 → 新建 `EditingText`」的兜底臂改为空操作。
  保留的双击语义：Pixmap → 视口适配、Text / 封闭 Shape → 编辑其文本（编辑既有 ≠ 新建）、
  elbow 段 → 插入顶点（#21 DP-A，同分支优先消费）。
- **键位**：不照搬 Excalidraw 裸 `T`——该位是本项目 `ToggleToolbar`（Blender 同款，ADR-0007 保留）；
  续 1–7 数字工具行取 `Num8`，零冲突、设置面板可另绑。
- **测试**：binary `text_tool_click_starts_free_text_and_returns_to_select`（进编辑态 + 回 Select +
  自由文本无宿主/容器 + 不起拖拽）；`Action::ALL` 覆盖测试自动纳入 ToolText（绑位唯一性/标签
  完整性由既有测试把关）。质量门全绿（fmt / `clippy -D warnings` / core 199 + binary 79 passed；
  `tick_autosave_writes_sidecar_and_keeps_doc_dirty` 仍为先前已存在的无关失败）。

## RoughStyler 对齐 rough.js/Excalidraw（plan #20，2026-09-25，`2e883bf`）

> 2026-09-24 调研：RoughStyler ↔ rough.js 4.6.6 + Excalidraw `generateRoughOptions`
> 逐行对照，发现六类不对齐（抖动幅度基准差 1.5–10 倍为大头）。四决策点拍板：
> DP1 Architect 维持 0.5×（不改四档 UI）、DP2 solid 填充顶点跟随 rough.js 抖动、
> DP3 箭头跟随 Excalidraw 改抖、DP4 小图衰减与 amp_scale 相乘。

- **批次1 抖动幅度基准**：`sketch_edge` 的 `max_offset` 由 `min(边长×6%, 8px)·zoom·amp_scale`
  改为 rough.js `_line` 公式——`2 画布px × roughnessGain(边长) × amp_scale × zoom`
  （<200→1、200–500 线性 0.9→0.4、>500→0.4；边长 <20 画布px 短线衰减 `len/10`）；
  `curve_jitter_amp` 由"平均采样间距×6%"改为 rough.js `curve()` 的
  `(1+amp_scale×0.2)×amp_scale×zoom`（与曲线尺寸/采样密度解耦）；新增
  `small_size_roughness_scale` 移植 Excalidraw `adjustRoughness` 小图衰减
  （max<10→÷3、<20→÷2，三种例外不衰减），与 amp_scale **相乘**（DP4）。
- **批次2 bowing + 端点语义**：`mid_disp` 符号/幅度改 SeededRng 随机（rough.js 无饱和
  `/200` 线性，修"矩形四边一致外凸吹气感"）；新增 `preserve_vertices`（Excalidraw 同名
  选项）——Architect/Artist 档端点精确不抖、仅 Cartoonist 抖（修绑定/拼接接头脱开）。
- **批次3 hachure 四件套**：① `HACHURE_ANGLE_DEG` -41→-49（rough.js `hachureAngle+90`
  有效 49° 仰角；cross-hatch 第二组自动 +41）；② 填充线宽 = 描边一半
  （Excalidraw `fillWeight = strokeWidth/2`，Clean/Rough 一致）；③ 斜线段改走
  `sketch_edge` 完整双线抖动（rough.js `doubleLineOps`，取代旧端点 ±0.15·gap）；
  ④ 随机相位（roughness≥1 时 ~30% 概率跳首线，`scan-line-hachure.ts`）+ gap 下限
  4px → `round(max(gap, 0.1))`。
- **批次4 其余（已拍板项）**：solid 填充顶点抖动 ±2 画布px × amp_scale（DP2，
  rough.js `solidFillPolygon`）；箭头两翼改抖（DP3，`push_arrow_heads_rough`，
  roughness 封顶 min(1, roughness)，翼尖 preserveVertices 锚定，更正 stylers.rs 错误注释，
  ADR-0005 补录修订）；dash 模式 disableMultiStroke（单笔）+ strokeWidth+0.5；
  椭圆自适应采样数（rough.js `generateEllipseParams`，Ø100→12 段、Ø400→23 段）
  + 随机起始相位（`radOffset`，独立种子 `seed^0x5EED_11C5`）。
- **不做**（plan #20 明确划出）：zigzag/dots 填充（ADR-0005 注明后续自移植）、
  圆角矩形 `_bezierTo` 平滑抖动、椭圆 `overlap` 收笔重叠段。
- **测试**：stylers 36 项全绿——新增 roughnessGain 分段公式、adjustRoughness 矩阵、
  Cartoonist 端点抖动逐轴上界（100/300/1000px）、Architect/Artist 顶点精确、
  bowing 符号跨 seed 随机、跳首线=线表去首、49° 仰角方向、填充半宽；更新
  椭圆段数/箭头翼数/solid 填充抖动上界等既有断言。质量门：fmt / `clippy -D warnings`
  全绿；`cargo test --workspace` 除 `tick_autosave_writes_sidecar_and_keeps_doc_dirty`
  （经 git stash 验证为先前已存在的无关失败）全绿。✅ 2026-09-28 人工复验通过。

### 验收反馈批次（2026-09-25 同日，Feihei 实测 4 项）

1. **sloppiness 三档观感偏弱**：`amp_scale` 整体加倍——Architect 0.5→1.0、Artist 1.0→2.0、
   Cartoonist 1.8→3.6（曲线 / solid 填充 / hachure 抖动联动放大）；preserveVertices 规则不变
   （仅 Cartoonist 端点抖）。
2. **描边宽度档偏粗**：三处 stepper 档位 `[2,4,8,16,32]` → `[1,2,4,8,16]`（XS/S/M/L/XL），
   默认 4.0 由 S 变 M。
3. **圆角档位偏大**：`roundness_radius` 减半为 `short × roundness × 0.5`——roundness=1.0
   才是短边全圆弧，M 档 0.5 ≈ 1/4 短边（原 0.5 即满圆弧、上两档无意义）。
4. **圆角矩形手绘风碎短线**：`is_smooth` 把带圆角矩形并入平滑路线（整圈抖动 + Catmull-Rom，
   与椭圆同策；直边段共线插值后仍直），新增回归测试
   `rough_styler_rounded_rect_is_smooth_not_fragmented`。
5. **小矩形 + Cartoonist 圆角出乱线 / 小倒角角部打结**（同日二次+三次反馈，附图）：固定密度
   采样下相邻点距仅几像素，Cartoonist 曲线抖动 ±6px 令相邻点互越、被 Catmull-Rom 放大成
   自交小环；全局平均间距上限在「直边疏 + 圆弧密」轮廓上失守。修法：`jitter_points` 改
   **逐点局部上限**——每点幅度 = min(rough 幅度, 0.35 × 较短相邻段)（0.35 ≈ 0.5/√2，
   x/y 独立抽样下欧氏位移可达 amp×√2），相邻两点位移之和恒小于段长，结构上杜绝互越；
   新增测试 `smooth_jitter_respects_local_sample_spacing_at_corners`。

---

## elbow 锚点拖拽约束 + 插入点不落拐角（plan #21 三次验收反馈，2026-09-25，`37ecac9`）

> 用户实测两处：①直角模式的锚点可以被拖到走线之外；②双击新增的锚点是**角点**而不是正交段
> 中间的滑点。两者都出在「顶点锚定 bar」的第二个自由度上。

- **锚点离线**：顶点只有**垂直于 bar** 的分量被推导消费，沿 bar 轴的分量是空转——不约束时手柄
  会被拖着离开可见走线（看着像"锚点漂浮"）。core 新增 `clamp_elbow_vertex_drag(pts, closed,
  idx, probe)`：按推导同式算出该顶点 bar 的实际绘制区间 `[entry, exit]`，把沿轴分量钳进区间
  （=锚点只能沿自己的 bar 滑动、不许离线），交叉分量原样通过（平移 bar 的语义不变）。无 bar 的
  顶点（开放线首末点、闭合线接缝点 0）与两点线不约束。binary 在 `update_drag_preview` 的
  `LineEndpoint` 分支对 `CurveType::Elbow` 且 >2 点的应用之；吸附路径（端点绑定）不受影响。
  残留：仅被拖顶点保证在线上，拖邻居仍可能让别的锚点落到其 bar 之外（无约束求解器，纯函数固有）。
  首轮实现把闭合线的 `idx == n-1` 当端点漏约束，被性质测试抓到（闭合链里除接缝 0 外每个顶点都有 bar）。
- **插入点变角点**：上一轮加「双击哪儿就长在哪儿」的落点投影时，`t` clamp 到 `[0,1]`——点靠近
  拐角外侧时投影正好钉在小段端点（拐角）上，新锚点表现成角点。改为只允许小段**内部**
  `[0.15, 0.85]`（`elbow_insert_candidates`）。
- **测试**：core 新增 4 项——约束后的锚点恒在重推导路径上（∩ 形单例 + 三组几何 × 全部顶点 ×
  25 个探针方向的性质扫描，正是它抓出闭合线接缝漏约束）、候选点不等于任何拐角且在线上、
  落点偏好不回归；binary 新增预览拖拽约束测试（沿轴钳回 bar 端、垂直分量不动）。质量门全绿
  （fmt / `clippy -D warnings` / core 202 + binary 90 passed；
  `tick_autosave_writes_sidecar_and_keeps_doc_dirty` 仍为先前已存在的无关失败）。

---

## 两点 elbow 纳入双击插入（plan #21 四次验收反馈，2026-09-25，`ef9fc8c`）

> 用户实测：多段线 elbow 双击能加点，但**直线/箭头转成的 elbow**、**Ctrl+方向键建的流程图
> 连线**（都是两点 elbow）双击无作用。

- **重新推导推翻旧排除**：此前两点线被排除是担心插入会改道。实际上在 bar 线上插一点后，
  三点顶点模型（`elbow_vertex_polyline`）重推导的走线与两点展开（`elbow_polyline_offset`）
  **完全一致**——同一条 Z，视觉 no-op（顶点模型的 bar 取向启发式与两点展开分支同式）。
- **实现**：core `elbow_insert_candidates` 增加 `mid_offset` 参数并新增两点线分支——靶区 =
  展开路径的 bar 段（唯一与 bar 同向的段；退化直线 = 整条线），插入点取落点投影（钳小段内部
  防落拐角），no-op / live 校验同多顶点。binary `insert_elbow_vertex_at` 兼收两点线的
  `ElbowBar` 命中（bar 带与插入靶区同区：**单击拖 bar、双击插入**）；插入同时取消 press 沿
  误起的 bar 拖拽（偏移还原 `start_offset`、不产生 `SetElbowOffset`），候选点也按还原后的
  偏移计算——第二次按下期间指针漂几像素仍算双击，按预览偏移算会让落点带跳变。插入后
  `elbow_mid_offset` 不再被消费（bar 位置由顶点坐标接管，polyline ↔ elbow 往返仍无损）。
  闭合两点线折叠退化、不支持。
- **测试**：core 新增两点线专项（中点候选 / 腿上落点钳进 bar / 带偏移 no-op / 退化直线插入
  仍直 / 闭合两点线空候选）203 passed；binary 新增「双击 bar 带插入 + 取消 bar 拖拽 + undo
  还原」91 passed。质量门全绿（fmt / `clippy -D warnings`；
  `tick_autosave_writes_sidecar_and_keeps_doc_dirty` 仍为先前已存在的无关失败）。

---

## elbow 插入候选取向稳定性（plan #21 五次验收反馈，2026-09-25，`5e23bac`）

> 用户实测：双击能加点后，**插入的节点有时候会变成角点而不是线段锚点**。

- **根因在段级、不在采样点**：插入顶点的 bar 取向 =（前邻，后邻）主导轴，与采样位置无关；
  段两端角连线接近对角（`|dx|≈|dy|`）时，微小拖动任一邻居就翻转主导轴、bar 转成垂直于所在
  小段——锚点当场退化成角点。此前两条校验（视觉不变 / 可拖动）都只看插入瞬间，拦不住后续
  几何微动。
- **修复**：core 新增段级闸门 `bar_orientation_stable(prev, next, delta)`——两个邻居各沿 x/y
  扰动 ±5，主导轴取向必须全程不变；不稳定的段**整段无候选**（含两点线分支，只排除贴近对角
  约 ±10px 的窄带，不影响常规横平竖直的连线）。属既已接受的覆盖缺口族（取向不利的段无双击
  靶区）。
- **测试**：`elbow_insert_candidates_rejects_near_diagonal_segments`（余量 5 的 seg 被拒、
  余量 50 的保留、邻居拖 10px 后锚点仍直线穿越不出角；两点线精确对角空候选、余量 20 恢复）。
  core 207 passed；质量门全绿（无关失败 `tick_autosave_*` 同前）。

---

## elbow 倒角参数（plan #23，2026-09-25，`5e23bac`）

> 用户提议：elbow 也跟矩形一样有倒角参数（Excalidraw 的 roundness 同样作用于直角连线）。

- **复用 `Shape.roundness` 字段**（I4：`#[serde(default)]` 已有，`.prz` 零迁移）——同一
  None/S/M/L/XL 档位在矩形与 elbow 上观感一致。
- **core**：`roundness_radius` 从 binary stylers 上收 core（矩形/elbow 共用
  `min(w,h) × roundness × 0.5`）；新纯函数 `round_orthogonal_corners(pts, closed, radius)`——
  每个直角拐角按 8 段圆弧替换，半径逐角钳到相邻半段长（短段相接两角在段中点相汇后 dedup）、
  退化/非正交拐角原样通过、开放链首末点不倒角、闭合链环绕取邻；切点精确推入（三角函数在
  0/90° 的 ~1e-8 误差会让相汇点 dedup 失效）。
- **渲染**：`stylers::outline_points` 的 Elbow 分支在派生路径后按 roundness 倒角，两点 Z 与
  多顶点顶点模型都生效；RoughStyler 直接吃弧采样点列（与圆角矩形同路线，手绘圆角）。
- **命中同源**：`contains_canvas_point` 的 Elbow 分支同样先倒角再测距——弧内缩最深
  0.41×r，直角路径测距会漏点圆弧（"看着圆过的角一定点得中"）。
- **属性栏**：圆角节从「仅矩形族」扩展到 elbow 折线；`SetRoundness` undo 链路本就通用，零改动。
- **边界**：手柄方块 / 双击候选点 / 拖拽钳制仍在直角几何上（倒角是纯视觉后处理，不改 points
  数据，圆角处手柄与渲染线有 ≤0.41×r 视觉偏差，Excalidraw 同性质）；范围仅 `CurveType::Elbow`。
- **测试**：core `roundness_radius_matches_rect_semantics` /
  `round_orthogonal_corners_l_shape_arc_and_clamp`（L 形弧心切点 + 短段钳制 + 闭合正方形 36 点）/
  `elbow_roundness_affects_contains_canvas_point`（弧上点命中、直角路径同点不命中）。

---

## elbow 倒角末段修复 + 辅助点移除/离角闸门（plan #21/#23 六次验收反馈，2026-09-25，`2f628b1`）

> 用户实测两项：①elbow 加圆角后**终点前的一段直段消失**；②elbow 选中态仍出现"像多段线
> 那样的线段中点辅助点"（误以为可拖动加点、与锚点混淆），且新顶点有时仍长在角点上。

- **①末段丢失根因**：`round_orthogonal_corners` 开放链只推了首点，末角圆弧切出后**忘了补推
  终点** `pts[n-1]`——末段直线整段没画（首个单测还把该错误行为断言进去了）。修复：开放链
  循环后补推终点；闭合链由调用方收口不受影响。断言改为 `out.last() == 终点` + 弧切出点
  独立校验。
- **②a 辅助点移除**：多顶点 elbow 选中态的候选小方块与多段线弦中点加点手柄同款式，被当成
  "可拖动加点"且与锚点混淆——**渲染移除**；双击带状命中不受影响（hit_test 的 SegmentMid
  分支保留）。
- **②b 离角距离闸门**：仍有"新顶点长在角点上"——短小段上 `[0.15,0.85]` 投影钳制的 15% 处
  只有几像素（0.15×段长）。新增采样闸门 `MIN_INSERT_CORNER_DIST`（8 局部px）：离**未简化**
  推导路径任一拐角不足 8px 的采样淘汰（换采样点/换小段）。测试
  `elbow_insert_candidates_keep_off_corners`（助手直测 + 四组几何 × 多落点的 ≥8px 属性断言）。
- core 208 passed；质量门全绿（无关失败 `tick_autosave_*` 同前）。

---

## elbow 倒角半径全局统一（plan #23 七次验收反馈，2026-09-25，`217f4ae`）

> 用户实测：圆角算法仍有问题——同一根 elbow 线上会出现**半径不一致**的圆角。

- **根因**：逐角独立钳制 `min(radius, 相邻两半段长)`——多顶点 elbow 派生路径常含短小段
  （短跑段 / bar 半段），把相邻拐角压成小半径，其余拐角保持请求半径，同一线上大小不一。
- **修复**：与矩形族同语义——**全部拐角同一个半径**。先按各段约束求全局 cap（段被几个
  可倒角拐角共用就除以几：两端共用 ≤ 半段长、单端 ≤ 全段长；退化段 <1px 不参与 cap），
  生成时统一使用；个别退化段的端点拐角由逐角 min 兜底。
- **测试**：`round_orthogonal_corners_radius_is_uniform`（100/30/100/70 路径 radius=20 →
  三角全 15，旧逐角算法会给出 15/15/20；30px 短段两弧在中点精确相汇）。core 209 passed；
  质量门全绿（无关失败 `tick_autosave_*` 同前）。

---

## 导出选区对话框（Ctrl+Shift+E，2026-09-28）

> 对齐 Excalidraw `Ctrl+Shift+E`：选区导出预览 + 透明背景 + PNG / SVG / 复制到剪贴板。

- **快捷键**：`Action::ExportSelection`（Ctrl+Shift+E，可改绑）；无选区只提示不弹窗；`Esc` / X 关闭。
- **对话框**（新 `export_dialog.rs`）：实时预览（临时视口复用 `draw_item_visual`，透明底显示
  棋盘格纹）+ 尺寸信息（导出分辨率 = 画布尺寸 ×2，Excalidraw @2x 同款）+ 透明背景开关（默认开）。
- **离屏栅格化管线**（新 `offscreen.rs`）：离屏 `egui::Context`（`begin_pass` 初始化字体；
  复用 `app_font_definitions` 与主窗口主题样式）+ 临时视口收集形状 → `ctx.tessellate` →
  软件三角光栅化（预乘 alpha over 合成、字体图集采样、近似 top-left 规则防共享边双重混合、
  逆预乘输出直通 RGBA）。文字字形 / 手绘风曲线 / 图表与屏上渲染同源，补上旧逐像素采样
  导出「形状不渲染」的质量短板。
- **SVG 导出**（新 `svg_export.rs`）：zoom=1 收集的形状逐个转 SVG 元素（手绘风抖动、箭头、
  贝塞尔曲线保真）；Pixmap 按原始字节 base64 内嵌（魔数嗅探 MIME，支持裁剪 / 灰度 / 透明度）；
  文字逐行 `<text>` 近似（字号取排版段字体定义，字体不嵌入）。
- **剪贴板**：后台线程光栅化完成后 UI 线程写 arboard（`BackgroundOps` 新增 `clipboard_rx` 通道）。
- **修复（同源）**：图形绑定文字不进 `scene.selection`（随容器联动），导出直接快照 selection
  会把文字漏掉——导出集合改为 `expanded_export_ids` 双向联动（形状→绑定文本、绑定文本→容器，
  同 delete/duplicate 语义），`Ctrl+Shift+E` 与右键菜单「导出选中 PNG/JPG」一并修复。
- 字体定义构建收口 `lib.rs::app_font_definitions`（main.rs 与离屏 Context 共用，应用内缓存
  避免重复解压）。
- 测试：栅格化（白块 / 背景模式 / 预乘 over 混合）、base64 / XML 转义、离屏管线端到端
  （virgin Context 建 Ui → PaintList → tessellate → 光栅化）、选区联动扩展回归；质量门全绿。

---

---

## 手绘风验收反馈批次实施（plan #20/#23，2026-09-28，`912d2ac` + `150a1d2`）

> 上文 §验收反馈批次（2026-09-25）记录的 4 项观感反馈在此实施；同日再收 plan #23 的一次反馈。
> ✅ 2026-09-28 plan #16/#20/#21/#22/#23 手工验收通过。

- `912d2ac`：sloppiness 三档 `amp_scale` 整体加倍（Architect 0.5→1.0、Artist 1.0→2.0、
  Cartoonist 1.8→3.6，曲线/solid 填充/hachure 联动）；描边宽度档 `[2,4,8,16,32]` → `[1,2,4,8,16]`
  （默认 4.0 由 S 变 M）；`roundness_radius` 减半为 `short × roundness × 0.5`；圆角矩形并入平滑
  路线；`jitter_points` 改**逐点局部上限**（min(rough, 0.35 × 较短相邻段)）杜绝小尺寸小倒角
  角部互越打结。全部落在 `stylers.rs`。
- `150a1d2`（plan #23 八次反馈）：手绘风 elbow 倒角弧**断线**——`is_smooth` 此前只把带圆角的矩形
  并入平滑路线，elbow 倒角仍逐边抖动，弧被切成 8 段小贝塞尔后 Cartoonist 档相邻弧段端点各自
  独立抖动、接缝脱开；低档位又因短线衰减 `len/10` 几乎零抖动、不像手绘弧。`is_smooth` 的 Polyline
  分支按 `CurveType` 细分——`Elbow` 且 `roundness_radius > 1e-3` 并入平滑路线（兑现 plan #23
  「与圆角矩形同路线」的原设计）；新增 `rough_styler_elbow_roundness_chains_without_gaps`。

---

## 默认风格总开关（草绘 / 规整，2026-09-28，`69a3b8a` + `1225a31`）

> 对齐 Excalidraw 出厂观感：新建元素默认手绘，而非精确线条。✅ 2026-09-28 人工复验通过。

- **设置面板「默认风格」两档总开关**（默认**草绘**，持久化 `config.json` 的 `default_style` 字段，
  `serde default` 兼容老配置）：草绘 = 新建形状 sloppiness **Artist（中档）** + 新建文字字体
  **手写体**；规整 = Off + 黑体。切换**一键覆盖**当前新建默认档（`default_sloppiness` + 新增
  `default_font_family`）；右侧「新建元素默认样式」面板的 sloppiness 四选一保留作会话内微调。
- **补齐遗漏注入点**：mermaid 导入的节点/边/绑定文字、流程图分叉箭头此前**恒 Off/Normal**，
  总开关需覆盖全部新建元素入口；新建文本提交路径此前把字体写死 Normal（overlay 显示与落盘
  不一致），已打通——core 新增 `Item::with_font_family` builder。
- **左下悬浮 bar 切换按钮**（`1225a31`）：与主题按钮同模式的 painter 手绘 icon（当前草绘 → 45°
  斜线表示"规整目标"，当前规整 → 铅笔表示"草绘目标"；嵌入字体无 dingbat 字形，禁用字符 icon）。
  点击逻辑与设置面板一致，覆盖新建默认档并持久化。
- 顺带修 `tick_autosave` 测试读真实 `config.json` 的环境耦合（本机 `autosave_enabled=false` 时
  假失败）。
- **复验清单**（✅ 2026-09-28 逐条通过）：全新 config 启动显示草绘 → 切规整后重启仍是规整 →
  右侧四选一微调仍生效 → mermaid / 流程图分叉随总开关同档 → 旧 config 加载默认草绘且 `.prz`
  存档兼容不受影响。

---

## 人工复验清账：plan.md 待复验清单全通过（2026-09-28）

> Excalidraw 打磨批次此前的**全部**待人工复验项由 Feihei `cargo run` 逐条确认通过，plan.md 的
> 「待人工复验」章节就此清空——至此 plan.md 只剩**未实施**项（#17 批次 C / #20 剩余缺口 /
> #18）与远期（同日 L21 取消 #16 E2 自动避障路由）。

- **本轮新通过**（此前 🔶）：样式面板批次 #1/#2/#3（含 5 色调色板 / 填充 50% 透明 / sloppiness
  四档 / 文字对齐 + 手写体）、多边形节点增删 #4（Alt+单击删、Alt+拖延伸、端点拖回自动闭合、
  重合点视作一点、拖开自动恢复开放）、流程图创建与导航 #7（同源克隆 + 绑定箭头、同向自动上下
  分叉、Alt+方向导航、箭头默认 elbow）、编组 / 解组 #13、视口缩放套件 #15、画框比例预设 #3、
  图表粘贴 #8、mermaid 流程图 #9（边标签 / 箭头族 / `&` 多分支 / 特殊形近似）、自动保存 #5、
  默认风格总开关。
- **依赖升级手测**：egui 0.29 → 0.36 的 GUI 全功能回归（字体渲染、`Shift+数字`、滚轮手感、
  侧栏动画）与 rusqlite 0.40 的真实 `.prz` 往返（旧档打开 / 存后重开 / 附件 `sqlar`）均通过，
  `plans/` 下两份升级计划随之结项（文档已于 2026-11-25 归档删除，要点见 §依赖大版本升级）。
- **更早已通过、本次一并清账**（#5 端点吸附 09-08、#14 整线绑定 09-10、#6 对齐分布 09-07、
  #10 freedraw 09-20、#11/#12 09-03、#16/#20/#21/#22/#23 09-28）。
- 观感类结论（抖动幅度 / 档位 / 圆角观感）已固化在 §手绘风验收反馈批次实施，**不再挂待验收**。

---

## 箭头端头样式重定义：方向修复 + 起终点独立样式 + 小图标选择器（2026-09-28，`7378d9f`）

> 用户直接反馈的三连批次：终点箭头方向反了 → 起终点样式对齐 Excalidraw 并可独立选择 →
> 张角收窄、端头放大、空心三角裁线。端头相关常量收拢到 core `ArrowHeadStyle`。

- **方向修复**：`RoughStyler` 终点箭头翅膀此前沿 `+dir` 伸出线外（V 尖朝线内，箭头方向
  反转）；`CleanStyler` 一直正确。两风格器统一为「尖端 + 内向单位向量」同源几何
  （`push_one_arrowhead` / `push_one_arrowhead_rough`），终点传入 `-outward`，方向恒一致。
- **样式集重定义**（四头 + 无）：`Arrow`（V 形，半张角 50°→**30°**，总张开 60°）/
  `Triangle`（实心）/ `TriangleOutline`（**新增空心**，仅描边）/ `Dot`（圆点，沿用）。
  中间批次曾短暂引入 `Bar` 后按反馈移除——`bar` 旧取值经自定义 `Deserialize` 降级
  `Arrow`（同 sloppiness「宁缺勿炸」约定），`dot` 正常解析，未知值降级不炸档。
- **端头整体放大 1.5×**：`HEAD_LEN_MULT` 4→6（V 翼长 = 三角腰长 = 线宽 × 6），
  新增 `DOT_RADIUS_MULT` 2.25（随端头同步放大）。尺寸常量集中在
  `ArrowHeadStyle::{HALF_ANGLE, HEAD_LEN_MULT, DOT_RADIUS_MULT}`，渲染与面板图标共用。
- **空心三角裁线**：新增 `trimmed_line_points`——起点/终点为 `TriangleOutline` 时，主线端
  沿方向内收「头长 × cos30°」恰好落在三角底边中点，线不再穿入三角内部；裁剪量封顶该段
  长度一半（极短线宁可重叠不裁没了）。Clean 实/虚线与 Rough 直线/平滑两分支都接线；
  其余样式不裁（V 尖锚线端、实心三角/圆点盖住线端）。
- **属性栏**：起/终点箭头由两个 on/off 复选框改为**各自独立的五图标选择器**
  （无 / V / 实心三角 / 空心三角 / 圆点，`arrowhead_icon` painter 自绘 + 悬停中英文提示，
  选中高亮）；走 `SetArrowHeads` 批量命令支持撤销，另一端保持各 item 原值（多选混合安全），
  值不一致时显示「不一致」标注。i18n 表同步（EN 无 CJK 回归仍在）。
- 测试：`7378d9f` 时点 `cargo test --workspace` 329 通过——方向回归（rough 翼尖必须伸进
  线段体内）、60° 张角几何、实心/空心三角（Clean 填充/描边 + Rough 填充+抖边 / 纯抖边）、
  空心三角主线裁剪（Clean/Rough 两笔末端都到底边中点）、Dot 半径内缩相切、serde 往返 +
  `bar` 降级；`fmt --check` / `clippy -D warnings` 零告警。

---

<a id="v0-3-0"></a>

## v0.3.0（2026-09-28 ~ 10-09）

> v0.2.0 之后的全部交付。原拟以 v0.2.1 发布（版本号已 bump），但未打 tag，最终并入
> v0.3.0——所以本节标题从 v0.2.1 更名。本节收 09-28 ~ 09-29 的功能/修复；
> 10 月交付见后续小节（elbow 取向稳定化 / A\* 路由 / mermaid 批次 C / RoughStyler
> 收尾 / 元素超链接 / 验收反馈批次）。

### fix(ui)：文字工具单击创建的编辑框被点击释放沿误关（2026-09-28，`e06e830`）

- 根因：egui 0.36 任何 click 释放沿都会把焦点从「已聚焦但未 hover」的 widget
  剥走（`get_response` 的 `surrender_focus_on::Clicks` 分支）。文字工具**按下沿**
  起编辑框并 `request_focus`，同一击的释放沿被分类为对画布的 click → TextEdit
  失焦 → 空内容提交丢弃 → 编辑框闪没；拖拽因不构成 click 而幸存，表现为
  「只有拖动才能出输入框」。
- 修复：`render_text_editor` 两个分支的首帧 `request_focus` 延迟到本次点击释放沿
  落地之后（`!any_down && !any_click`）再请求；创建时机与 Enter/失焦提交、
  Esc 取消语义不变。
- 测试基建：新增 **UI 级事件复现骨架 `run_ui_frame()`**（mod.rs tests）——
  `egui::Context::run_ui` + 合成 RawInput 驱动完整 `App::ui`
  （`eframe::Frame::_new_kittest`），覆盖单击/拖拽两条路径的编辑框存活断言；
  可复用于焦点/单击/双击等事件层 bug 的回归测试。

### 侧栏高度撑满窗口真修复 + 缩放 HUD 移左下角（2026-10-08，`9e2e083` / `478b62f`）

> 用户复测发现 09-29 的"高度撑满"从未生效：内容未满窗口仍出现滚动。根因是
> **anchored Area 内容定尺寸**——每帧 size = 上一帧内容高（首帧 egui
> `default_area_size` 400px），`auto_shrink(false)` 的 ScrollArea view 恒等于
> 容器内 available，自引用闭环把面板高度冻结在 400px。

- `chrome.rs` 新增 `panel_view_height()`（唯一入口）：视图高度从
  `ctx.input(|i| i.viewport_rect())` 显式推导（0.36 无 `ctx.screen_rect()`），
  减上下 BAR_MARGIN / 内边距 / 标题行占用 / 8px 底部余量，极小窗口钳 64px；
  `props.rs` 两面板 `allocate_ui` 钉死，打破自引用。附单测。
- 缩放 HUD 原挂右下角被撑满窗口的侧栏遮挡 → 移至左下角语言/明暗/风格栏
  之下（Excalidraw 同款位置）。`render_hud` 重构为单个 Area（`hud_bottom_left`）
  + 单个 `Frame::popup`：语言/主题/风格行 + 分隔线 + 缩放行，宽度收紧到内容；
  `zoom_hud_focused` 守卫与 flash toast 不变。
- 全量 123+3+220+12 = 358 通过。

### 右侧栏宽度钳制 + 高度撑满窗口（2026-09-29，`8f24949`）

- 修复上一条引入的回归：`ScrollArea::auto_shrink([false, true])` 让面板宽度
  吃满可用区域（视觉上变两倍宽），而滑出动画位移量仍按 230px 计算——
  按 N 收不起来、残留一截。`set_min_width` + `set_max_width` 双向钳死 230px
  （属性面板 + 默认样式面板两处）。
- 高度语义升级：`auto_shrink(false)` 撑满窗口高度；内容不满一屏完整展示
  无滚动条，超出才滚动（取代 2026-09-28 的「高度按内容收缩」）。
- 穿透安全性已核 egui 0.36.2 源码：后台拖拽感知仅 `content_is_too_large`
  时注册，滚轮仅在 `offset` 未到边界时消费 delta——不满屏时空白区的
  点击 / 框选 / 滚轮缩放正常穿透到画布。

---

### Ctrl+Shift+A 取消全选（2026-09-28，`72ebed3`）

- Excalidraw **无**专用取消全选快捷键（其 Esc 兼职清空选择）；本项目 Esc 已被
  `Cancel` 占用，按用户习惯挂 `Ctrl+Shift+A`（与解组 Ctrl+Shift+G 同型不冲突）。
- `Action::DeselectAll` 走 keymap 查表，设置面板可改绑；`handle_shortcuts`
  派发在全选之后；i18n 动作名 `Deselect all` / `取消全选`。
- 测试：keymap `select_all_and_deselect_all_defaults`（锁定 Ctrl+A / Ctrl+Shift+A
  两组默认绑定）；全量 112+2+211+9 = 334 通过。

---

### Ctrl+A 全选（2026-09-28，`0ddcc2c`）

- `Action::SelectAll` 走 keymap 查表（进 `ALL`），默认绑定 **Ctrl+A**（Excalidraw
  同款；裸 A 是箭头工具，严格修饰匹配不冲突），设置面板可改绑。
- core 新增 `Scene::select_all()`：**绑定文字不参与**（随容器联动，同框选语义，
  单独选中只会得到移动不了的可视快照选中框），形状/墨迹/自由文字/图片/画框全部参与。
- 派发点在 `handle_shortcuts` 编辑组；文本编辑中提前 return，TextEdit 自身的
  Ctrl+A 全选文字不受影响。i18n 动作名 `Select all` / `全选`。
- 测试：core `select_all_skips_bound_text`；全量 111+2+211+9 = 333 通过。

---

### 属性侧栏：多选属性级交集 + 竖向滚动（2026-09-28，`0e748f7`）

> 用户指出跨类型多选时侧栏是「章节级并集」（各类型节全冒出来——D3 的交集只做到了
> 控件级）；拍板升级为**属性级交集**（Excalidraw 同款），并要求高度不足时允许竖向
> 滚动（推翻 2026-09-22 的「无滚动完整展开」）。

- **属性级交集**：选区按字面选中划分类型族（形状/墨迹/文字/图片/画框），≥2 族时
  只显示「通用」节（`render_common_props`）——**颜色**（形状描边色/墨迹色/文字色
  统一映射）+ **线宽**（形状描边宽+墨迹基准笔宽统一映射），值不一致显示「不一致」；
  无公共属性（含图片/画框）时显示「没有可批量编辑的共有属性」提示。单类型多选仍走
  各类型节；绑定文字并入文字节的入口保留且不参与交集判定。
- **一条 undo**：复用 `prop_cmd` Stroke 分支混合快照机制，新增 `PropValue::Freedraw →
  SetFreedrawStyle` 分流；`apply_common_color` 将三族快照混装一个 pending
  （kind=Stroke），文字改色同时脱离跟随、形状走 `sync_stroke_color_side_effects`
  联动——跨类型一次改色/改宽合成一条 MultiCommand，撤销一步到位。
- **竖向滚动**：属性面板与默认样式面板内容套 `egui::ScrollArea`
  （`.auto_shrink([false, true])` + `max_height(ui.available_height())`）——标题行
  固定，宽度撑满、高度按内容收缩，不超高时外观与原自适应一致。i18n 新增
  `PropsSectionCommon`（Common/通用）。
- 测试：新增 `prop_cmd_merges_freedraw_snapshot_for_common_color`（形状+墨迹混合
  快照 → 一条 MultiCommand、undo 还原双类型）；全量 111+2+210+9 = 332 通过，
  `fmt --check` / `clippy -D warnings` 零告警。

---

### 内置帮助文档实例（plan #25，2026-09-29，`3022522`）

> 参考 Excalidraw 右下角「?」与 PureData 帮助补丁（帮助文档即原生格式 .pd）。
> 关键决策：**多窗口走多进程而非 egui viewport**——eframe 单进程只能跑一个事件
> 循环，viewport（immediate/deferred）平台风险集中；spawn `current_exe --help-doc`
> 让每个帮助窗口都是完整真实例，viewport 的坑全部绕开。

- **HUD `?` 按钮**：底部缩放条左侧，点击 spawn 独立帮助实例（帮助窗内可递归再点，
  同 PureData）；窗口标题 `PReferZ Help` 区分
- **help.prz 内嵌**：`assets/help.prz` 经 build.rs deflate 压缩进二进制（与字体同
  管线，`rerun-if-changed`）；占位内容由 `cargo run -p preferz --example gen_help_doc`
  生成，正式内容在 PReferZ 里绘制后「另存为」覆盖该文件、重编译即生效
- **内存直载**：`PrzFile::from_bytes()`——rusqlite 加 `serialize` feature，
  `Connection::deserialize_read_exact` 在空内存连接的 main 库原位装载（rusqlite
  0.40 的 `deserialize` 已改为 `&mut self` 方法，非旧版关联函数）；`open` 的格式
  校验 + group_id 就地补列抽成 `open_connection(conn, Option<&Path>)` 两路共用
- **沙箱语义零门禁**：帮助实例 `current_file = None`——修改只活在内存（下次打开
  还原，醒目提示写在 help.prz 内容本身）、Ctrl+S 经既有 fallthrough 自然落到
  「另存为」、recent/autosave 天然不触发；config 跨实例 last-writer-wins
  （2026-09-29 拍板接受，以最后一次写盘为准）
- **共用收尾**：`finish_load` 的 Pixmap 纹理重映射/上传抽成 `install_loaded_assets()`，
  文件打开与帮助装载两路共用
- i18n：`T::OpenHelp` / `T::FlashHelpSpawnFailed`
- 测试：`from_bytes` 往返（含 path 字段为空断言）+ 嵌入产物 SQLite 魔数回归；
  全量 fmt / clippy 零告警，112+3+211+10 = 336 通过

---

## 属性面板数字项 Blender 式拖拽配速（2026-09-29，`1f28b75`）

> 参考 Blender 的数字字段交互：按住数字左右拖连续改值。调研结论：egui
> `DragValue` 原生即该交互（拖动 scrub / 单击精确输入），stepper 早已在用，
> 无需自研 widget——本次只做**按字段配速**。

- `stepper()` 新增 `speed` 参数（DragValue 每像素值增量，经验值 ≈ 量程/500），
  9 个调用点按字段量程配速：线宽类（描边/墨迹/默认样式，量程 1–64）0.1、
  字号（6–200）0.25、透明度 % 类（填充/元素/设置面板背景）0.5、圆角（0–1）0.005
- undo 无需处理：连续拖动走既有 `ensure_prop_edit`/`apply_continuous` 连续控件
  路径，帧末合成一条 MultiCommand
- 测试：全量 fmt / clippy 零告警，336 通过

---

## elbow 取向稳定化：滞回 + 绑定锚点驱动（plan #21 DP-B / #24 阶段 C 前置过渡，2026-10-02）

> 验收反馈：移动吸附的图形时，elbow 连线在两端点 Δ 关系翻转（`x>y` ↔ `x<y`）
> 一刻整条路径 90° 跳变，破坏流程图结构——正是 L9「观察验收反馈再定」约定的
> 反馈，据此**推翻 L9**（归档 L22）落地。✅ 2026-10-04 人工复验通过（随 #24 一并验收）。

- **根因**：`elbow_polyline_offset` 按 `|dx| <= |dy|` 无状态选轴，对角线是不连续
  开关；且 `elbow_mid_offset` 语义随轴切换，跳变同时丢失用户 bar 意图
- **存储**：`ItemKind::Shape` 新增 `elbow_axis: Option<ElbowAxis>`（serde default
  `None` = 旧档按几何即时推断，行为不变，`.prz` 零迁移）。取向在**端点变化的
  变更点**解析写回（Some 锁定），渲染 / 命中 / 手柄 / 导出只读该字段派生路径
  （同源不变量保持）
- **解析规则**（`Scene::resolve_elbow_axis`，两级）：
  1. **绑定锚点优先**（`elbow_axis_from_anchor`）：锚点钉在目标形状哪条边，首/末
     段就沿该边法线走（左/右缘→水平先走、上/下缘→垂直先走）——结构性走向与两端
     点相对位置**解耦**，绑定图形无论拖到什么相对位置不再跳变；起点绑定优先
  2. **无绑定回退滞回**（`elbow_axis_hysteresis`）：仅当另一轴 Δ 超出当前轴
     **1.3×**（`ELBOW_FLIP_FACTOR`，对角线两侧 ±30% 稳定带）才翻转，来回拖不振荡
- **变更点接入**：端点拖拽预览（`LineEndpoint` 每帧，被拖端用 pending 吸附的
  生效绑定）、`resolve_bindings` 第三遍（绑定图形移动/缩放/旋转，undo/redo 同路
  径自愈）、MoveItems 组内线随组移动、流程图连线创建即按源节点锚点锁定取向、
  拖 bar（`ElbowBar`）偏移轴向与路由同源解析
- **undo 一致性**：`EditShapePoints` 新增 `with_elbow_axis_change(old, new)`
  （`LineEndpoint` 与 MoveItems 的 line_snaps 快照均带取向），取向变更与点集
  同占一条 undo——否则撤销端点拖拽后残留新取向，路由与拖拽前不一致
- 测试：滞回不振荡 / 阈值翻转、锚点四边映射、`resolve_bindings` Δ 翻转取向
  不变（集成）、`elbow_axis` serde 往返 + 旧档缺字段默认 `None`；全量
  fmt / clippy 零告警，334 通过
- 后续：阶段 C 换 A\* 时，`elbow_route` 的起点出发 / 终点进入方向约束直接取自
  本机制的锚点法线（A\* 网格路由不解决对角翻转，仍需该状态）

---

## elbow A* 避障路由 + 固定段（plan #24 阶段 C/D，DP-5/DP-6 拍板落地，2026-10-02）

> 通读 Excalidraw `elbowArrow.ts` master + [mtolmacs 算法博客](https://plus.excalidraw.com/blog/building-elbow-arrows-part-one)后拍板 DP-5/DP-6 并同日实现 C/D 两期。✅ 2026-10-04 人工复验通过（#24 全项关闭：A/B/C/D 四期 + 手工验收清单全过）。关键发现：Excalidraw 的 A* 障碍**只有两端绑定形状**（绕开其它元素至今未实现，issue #8635 开放中），网格是**非均匀网格**（障碍边线交点，O(k²) 节点）——这两点直接决定了本实现不走"全场景绕行 + 均匀网格 + 缓存"的重路线。

- **阶段 C（A* 避障）**：core 新增 `routing.rs`（L1 纯函数，headless 可测）——
  - 网格坐标 = 两端虚拟节点 + 障碍 AABB 边线 + union 外扩一档；障碍边恒在网格线上 → 段中点落障判据**精确**
  - 转弯罚 = 曼哈顿距离³（对齐 Excalidraw bendPenalty：最少转弯优先、路程次之）；禁止立即反向；首/末步受 heading 约束（绑定端 = 锚点边法线，复用 #21 DP-B 的取向语义）
  - 绑定端"插座腿"（dongle）= 沿法线 `ELBOW_PADDING = 40`（对齐 Excalidraw `BASE_PADDING`）
  - **每帧重算、不缓存**：非均匀网格典型 <150 节点，同源不变量（命中/渲染/手柄/导出同一 `Scene::elbow_route_local`）免费保持
  - 分层：任一端绑定 → A*；两端自由 → 确定性 L/Z/S（旧档视觉不变）；A* 失败/退化 → 回退确定性规则
- **阶段 D（fixedSegments，DP-5）**：`fixed_segments: Vec<ElbowFixedSegment {start, end}>`（局部坐标、`#[serde(default)]` 零迁移）——与 Excalidraw 的 `{index,…}` 刻意不同：index 重路由后漂移，坐标锚定 + 贪心最近锚点链接自洽，无需 renormalize；首/末段不可固定（绑定端恒垂直进出边界）
- **交互**：`Handle::ElbowBar` → `Handle::ElbowSegment(i)`——选中 elbow 后**任意中间段**带拖拽手柄，拖动即固定该段（预览直改 `fixed_segments`、路由绕其重算），拖已固定段 = 改位，微动释放还原；undo 走新命令 `SetElbowFixedSegments`（整表快照，`SetElbowOffset` 移除——`elbow_mid_offset` 字段保留为未绑定档 bar 偏移语义，旧档兼容）
- **命中同源**：`Item::contains_canvas_point_with_route` 接受注入路由，`interaction.rs` 恒注入 `Scene::elbow_route_local` 产物——有障碍时"看着在线上"必点得中
- **烘焙对齐**：`ConvertElbowToPolyline` 改烘 `Scene::elbow_route_local` 完整路由（含避障/固定段/倒角）
- 测试：A* 绕障（正交/端点/避障/贴 padding 边界）、确定性输出、失败回退、固定段缝合与贪心链接、对齐端点短路边界、`SetElbowFixedSegments` undo、拖段集成（预览固化 + undo 还原）、serde 往返；全量 fmt / clippy 零告警，342 通过
- **验收修复（2026-10-03，344 测试）**：① `end_heading` 双重取反——`resolve_bound(multiplier=-1)` 已返回内法线、调用方再取反一次，终点虚拟节点落入形状内部令 A\* 必败、永远走回退 Z 直接穿越元素（"上边缘锚点 + 左右并列从下方穿越"即此）；② 无绑定终点 heading 符号反（进入方向应为朝 b）；③ A\* 首步/末步约束从"必须等于 heading"放宽为"禁止反向"——插座腿关节处的垂直转折（并列上边缘锚点的 `上→右→下` 路径、右缘→上缘的 L 形）由此成为合法最短路径。回归测试：场景级 `elbow_route_top_anchors_side_by_side_avoids_shapes` / `elbow_route_right_edge_to_top_edge_is_l_shaped`

---

## mermaid 布局质量：重心排序 + 边默认 Elbow（plan #17 批次 C，2026-10-04）

> 批次 A（解析）/ B（映射）2026-09-28 交付并复验通过；批次 C 在 #24 elbow 独立类型化
> + A\* 路由落地后实施（plan 预告的映射目标 `ShapeType::Elbow`）。2026-10-09 人工
> `cargo run` 复验通过。

- **重心排序（barycenter）**：core `layout_flowchart` 层级松弛后、落位前插入 5 次
  down/up 交替扫掠（down 按前驱排位均值、up 按后继；跨层长边一并计入邻居均值），
  收尾 down 保证末层与前驱对齐。稳定排序（并列保原排位）+ 无邻居节点取自身排位 →
  确定性、无边图序不变。`&` 展开后同层变宽时「按出现顺序」易交叉的问题由此消除。
- **边默认 Elbow**：`generate_mermaid_flowchart` 的边从两点 `new_polyline` 改
  `new_elbow`（`ShapeType::Elbow`）——两端 `EndpointBinding` 绑定与锚点（相对边中点）
  不变，正交路径改由 `Scene::elbow_route_local` 派生（绑定期走 A\* 避障、取向随锚点
  边法线），节点拖动自动重路由，更贴 mermaid 正交观感；箭头族 / 虚线 / 粗细 / 边标签
  映射逻辑不变（均为 `ItemKind::Shape` 通用字段）。
- 测试：core 新增 `layout_barycenter_removes_crossing`（q→x 与 p→y 初始排位交叉 →
  重排消除）与 `layout_barycenter_keeps_order_without_edges`（无边图保持出现顺序）；
  app 层 mermaid 集成测试断言边类型为 Elbow。全量 fmt / clippy -D warnings 零告警，
  346 测试通过。

---

## RoughStyler 收尾三缺口：zigzag/dots 填充 + 椭圆 overlap 收笔（plan #20，2026-10-05）

> plan #20 剩余缺口全部交付（「圆角矩形 `_bezierTo` 平滑抖动」一项经调研确认
> 已随 2026-10-01 的 Segmented 路线交付——`corner_bezier` 即 Excalidraw 圆角
> 路径 `Q` 命令的 rough.js `_bezierTo` 等价实现，plan.md 当时未清账）。2026-10-09
> 人工 `cargo run` 复验通过（含 10-08 观感修正与 10-09 zigzag 重写一并验收）。

- **zigzag 填充**（rough.js `zigzag-filler.ts` 自移植）：`FillStyle::Zigzag`——
  hachure 扫描线行距放大为 `gap + offset`（`zigzagOffset` auto = 半行距），
  每条线上按步长 `2×offset` 交替 ±offset 垂直偏移，连成**连续锯齿折线**。
  RoughStyler 每条折线整条双笔（顶点小幅抖动后直线连接 polyline，尖角共享
  端点不断开、抖动受齿距 clamp 保护），CleanStyler 开放 polyline。
  2026-10-08 修正：原实现「每条线起点 ±gap/2 拆两条、共享终点」在长线上两笔
  几乎完全重叠，视觉上与 hachure 无区分（用户验收反馈）；改为真锯齿折线后
  平行线 vs 锯齿纹区分明显，「起点溢出边界」问题随之消失（偏移幅度 ≤ gap/2）。
- **dots 填充**（rough.js `dot-filler.ts` 自移植）：`FillStyle::Dots`——竖向
  扫描线（hachureAngle=0 → 有效角 90°）按 gap 均匀布点，首点余量
  `length − count·gap`，位置 ±gap/4 抖动（rough.js 用 `Math.random()` 无种子，
  此处改种子 rng 保持 ADR-0005 确定性）。点径取 `0.75 × fillWeight`
  （rough.js 的 dot 是宽 fillWeight 的 rough 椭圆再以 fillWeight 描边，可见
  覆盖半径 ≈ 0.75×fillWeight）；RoughStyler 以抖动圆心实心圆近似逐点 rough
  椭圆（原实现每点 ≥18 条贝塞尔，观感等价、开销 1 shape/点），CleanStyler
  规整圆点。两风格器共用 `dot_radius` 公式，切换 sloppiness 观感连续。
  2026-10-08 加密：行距从 hachure 同款 4×线宽 减半（`dot_gap` = hachure 的一
  半），同间距点数 ×4，点填充观感明显（用户验收反馈：默认行距太稀）。
- **椭圆 overlap 收笔**（rough.js `ellipseWithParams`）：椭圆从「闭合点环 +
  封闭 CR」重构为 rough.js 的**开放点环**——0.9r 前导点 + 整圈 + 收笔尾段，
  主 pass 在整圈后按 `overlap = increment × [0.1..inner] × amp_scale`
  （`_offset(0.1, _offset(0.4, 1, o), o)`）继续画过起点，半径 1.0→0.98→0.9
  内旋（"笔未抬起、画过起点再收"）；overlay pass overlap=0 环回起点。
  曲线走 open Catmull-Rom（rough.js `_curve`，curveTightness=0）、从 ring
  起点起画（跳过前导点段）；逐点抖动幅度改 rough.js 椭圆专用
  `offset(1 / 1.5) × amp_scale × zoom`（原沿用 `curve()` API 的
  `(1+0.2r)·r` 公式），仍受相邻段上限保护。`OutlineKind` 拆出 `Ellipse`
  独立路线（`Smooth` 仅剩 Curved 折线）。
- **UI**：填充样式四态 → 六态选择器（palette），新增之字线（↯）/ 圆点（2×2）
  图标；i18n `StyleFillZigzag` / `StyleFillDots`（EN: Zigzag/Dots，ZH: 之字线/
  圆点）。core `FillStyle` 新增两变体，serde lowercase（`zigzag` / `dots`），
  旧存档零迁移（I4）。
- 测试：stylers 54 项全绿（原 48 + 新 6：zigzag 人字对共享终点/起点相距 gap、
  dot 布局同线等距与越界检查、Clean 两态几何、Rough dots 抖动圆确定性、
  Rough zigzag 双笔计数含 skip_first 同种子推导）；椭圆 `is_smooth_curve`
  重写为开放点环结构断言（段数 (segs+2)×2、open CR 的 C1、收笔点 0.9r、
  起画点全半径）。质量门：fmt / `clippy -D warnings` 零告警，
  `cargo test --workspace` 351 项全绿。
- **2026-10-08 zigzag/dots 观感修正**（plan #20 验收反馈）：`zigzag_segments`
  重写为连续锯齿折线（见上），Rough 双笔改折线整体（顶点抖动 + polyline），
  dots 行距减半（`dot_gap`）。测试重写 3 项（zigzag 交替偏移/齿距断言、
  Clean 折线 Path 结构 + 行数对比、Rough 折线双笔计数）+ 新增 dots 行距
  断言；stylers 54 项全绿，`cargo test --workspace` 358 项全绿。

---

## 元素超链接（plan #6，2026-10-06，`684b743`）

> 决策点 H1–H4（2026-10-06 拍板，见 plan.md 当时记录）：web URL 与本地 `.prz` 双类型、
> spawn 新窗口、路径存原文、精简编辑入口。2026-10-09 人工 `cargo run` 复验通过。

- **数据模型**：`Item` 顶层新增 `link: Option<String>`（`#[serde(default)]`，I4 零迁移）；
  `.prz` items 表加 `link` 列（照 `group_id` 先例：`pragma_table_info` 检测 +
  `ALTER TABLE` 就地迁移，不动 USER_VERSION）。
- **链接分类与安全**：core 纯函数 `classify_link` 区分 web URL（http/https）与本地路径；
  `sanitize_link` 拒绝协议注入（非 http/https scheme 一律不收）。本地路径存用户输入
  **原文**，打开时相对路径优先（相对当前 `.prz` 所在目录），不存在再按绝对路径解析；
  无当前文件时按工作目录（H3）。
- **打开方式**：web 交系统默认浏览器（explorer/open/xdg-open 三平台 cfg，零新依赖）；
  本地 `.prz` spawn 新窗口（自身 exe + 路径参数，照 `spawn_help_instance` 先例）；
  `main.rs` 增加位置参数，启动时加载指定 `.prz`（复用 pending_open_recent 流程）（H2）。
- **编辑入口**（H4）：① props 面板「链接」section（恰选中 1 项时，输入框 + 清除按钮，
  Enter/失焦提交，持焦屏蔽快捷键派发）；② 右键菜单 Add/Edit link + Remove link 两入口；
  ③ keymap 新增 `Action::EditLink`（Ctrl+K 聚焦链接输入框）。
- **hover badge**：悬停带链接的 item 显示右上角 ↗ 徽标（U+2197，内嵌字体 cmap 已核验），
  按下守卫不启拖拽。
- **修复**（2026-10-08，`052f608`）：props 链接输入框每帧从存储值重克隆缓冲，打字在
  下一帧被清空、字段不可编辑——缓冲持久化到 egui memory（按 item id 键控），仅失焦时
  跟随存储值（undo / Remove link 保持同步）。
- 测试：`sanitize_link`/`classify_link` headless 5 项（含协议注入拒绝）、link 列
  roundtrip 与旧库迁移覆盖；交付时全量 357 通过，fmt / `clippy -D warnings` 零告警。

---

## 验收反馈批次：点选吸附线修复 + 欢迎页/帮助文案微调（2026-10-08~09）

### fix(ui)：点选已吸附线时高亮残留且丢失端点绑定（2026-10-08，`0b7dd0f`）

- `end_drag` 统一清 `snap_highlight`：原仅 LineEndpoint 分支清理，MoveItems 点选
  （零位移）路径释放后高亮框残留到取消选择。
- `update_drag` MoveItems 加点选守卫：位移不足 2 屏幕像素不做吸附检测，避免单击
  已绑定线时高亮闪现。
- 未命中分支仅在真正拖离时解绑；点选恢复 `begin_drag` 快照里的初始绑定——否则单击
  吸附线静默清空端点绑定，随后 `refresh_elbow_axis` 在无绑定下解析取向导致 elbow
  路径翻转跳变。

### 欢迎页与帮助文档文案微调（2026-10-08，`96bd7e7` / `f76cd2f` / `5d38475` / `cc54530`）

- 欢迎页副标题重定位为品牌 tagline（`96bd7e7`），随后再去掉 tagline 改居中分隔线
  （`f76cd2f`）。
- help.prz 内容与 v0.2 以来交付的功能同步（`cc54530`），并删去画布小标题与末行页脚
  （`5d38475`）。

---

<a id="v0-4-0"></a>

## headless CLI：preferz-cli JSONL 接口 + Session 下沉（2026-10-14）

> 目标：让 AI agent / 脚本不启 GUI 即可操作 `.prz`。拍板**不做全面架构重构**：
> 只把 undo 栈下沉 core、提取 headless `Session`，再薄挂一个 JSONL 二进制。
> 协议选 JSONL stdin/stdout（每行一请求/响应），而非传统 flag 子命令——
> 一个长会话内跨命令保持选区 / undo 栈 / 文件连接，agent 配对请求响应用
> 可选 `req_id` 回声。

- **core 下沉**：新增 `preferz-core/src/session.rs`——`UndoStack`（原 binary
  层私有实现原样下沉：`push` 读 `Command::skip_first_redo()`）+ `Session {
  scene, viewport, undo_stack }`（`new` / `with_loaded` / `push` / `undo` /
  `redo` / `clear_history`）。`PReferZApp` 删除三字段改为单一 `session:
  Session`，13 个 UI 文件的 `self.scene/self.viewport/self.undo_stack` 全部
  改走 `self.session.*`（含跨行链式调用）；egui-free，headless 可测
- **新 crate `preferz-cli`**（workspace 第 4 成员）：
  - `main.rs` REPL：`BufRead` 逐行 stdin → JSON → dispatch → 单行紧凑 JSON
    到 stdout 并逐行 flush；坏行只回 `ok:false` 不杀会话；可选位置参数启动
    自动 open；`--exec '<json>'` 单条模式。退出码：0 成功 / 1 命令或 JSON
    失败 / 2 启动打开失败 / 参数错误
  - 命令集（V1）：`ping` `version` `new` `open` `save`（复用 `PrzFile`
    连接，另存为自动 `create`；内嵌图片原样回写 round-trip 不丢图）、
    `stats` `list`（z 序倒序的类型化摘要：形状/文本/画框/图片/墨迹/图表）、
    `get`（元素完整 JSON，与 `.prz` kind blob 同形）、`select`/`select_all`/
    `deselect`、`add_shape`（rect/ellipse/diamond + stroke/fill/线宽，
    颜色收 `#rgb`/`#rrggbb`/`#rrggbbaa` 与 `[r,g,b,a]`）、`add_text`、
    `add_item`（转义舱：直接喂 ItemKind JSON，可建任意类型）、`delete`、
    `move`（目标取显式 `ids` 否则回退选区）、`undo`/`redo`
  - **所有写操作走 `session.push(Command)`**，与 GUI 同一条 undo 通道；
    headless 无拖拽预览阶段，`MoveItems` 必须
    `.with_preview_applied(false)`（单测注释钉死该语义，踩坑回归）
  - 协议坑：回声字段定名 **`req_id`** 而非 `id`——E2E 中实测回声 `id` 会
    覆盖 add_shape 返回的新元素 UUID（同名键合并冲突），协议文档中注明
    `id` 是领域数据保留名
- **范围边界**：无头 PNG/SVG 导出**不做**——渲染依赖 binary 层 egui
  Context（`offscreen.rs` / `svg_export.rs`），fileio 的 `Exporter` 仍是
  stub；发布流程不受影响（release.yml 只构建打包 `preferz`，CI
  `--workspace` 自动覆盖新 crate）
- 测试：core session 2 + CLI 5（协议颜色解析 2、回声 1、完整 headless
  工作流含选区回退移动/undo/redo/错误收敛、add_item Frame 转义舱）；
  E2E（真实进程管道）：help.prz 49 元素 open/list/stats、new→菱形
  （#3366ff99 + 红描边）→文字→undo/redo→save→新进程重开 get 校验
  fill `[51,102,255,153]`/stroke/尺寸/位置全部持久化、三档退出码、
  REPL 坏行容错。质量门：fmt / `clippy -D warnings` 零告警，
  `cargo test --workspace` 365 项全绿（123+3 GUI / 222 core /
  12 fileio / 5 CLI / 2 session 含在 core 222 内）

## MCP stdio 服务器：`preferz-cli --mcp` + mermaid/chart 工具下沉（2026-10-14）

> 目标：让 LLM 客户端（Claude / Cursor 等）通过 MCP 直接操作画布。拍板要点：
> **本地优先**——只做 stdio 传输（HTTP 不做）；**双栈协议**——主路径
> 2026-07-28 无状态 spec + 旧版（≤2025-11-25）`initialize` 兜底；**手写
> JSON-RPC**（零新依赖，不引 rmcp/tokio，与项目零异步纪律一致）。

- **新栈（2026-07-28 spec）**：无 initialize/initialized 握手；`server/discover`
  声明 `protocolVersions: ["2026-07-28"]` + capabilities + serverInfo +
  `resultType: "complete"`；每请求 `params._meta
  ["io.modelcontextprotocol/protocolVersion"]` 校验，不认识回 **-32022**；
  `ping` 已移除（回 -32601）；所有 result 带 `resultType`；批处理一律拒绝
  （-32600）。按「请求是否带 `_meta` 版本字段」分流双栈——旧客户端发
  `initialize` 走旧握手（版本不在已知集协商到 `2025-11-25`），通知
  （无 id / `notifications/` 前缀）一律静默不回包
- **工具集 15 个（刻意精简，D 决策）**：`new` `open` `save` `stats` `list`
  `select` `add_shape` `add_text` `add_item` `delete` `move` `undo` `redo`
  + 杀手锏 `add_mermaid` / `add_chart`。表按名称**字典序**（spec 确定性
  排序，单测钉死）；`readOnlyHint` 给 stats/list、`destructiveHint` 给
  delete；`tools/list` 结果带 `ttlMs: 3_600_000` + `cacheScope: "private"`
- **`tools/call` 直投 dispatch**：`name` 当 `cmd`、`arguments` 当请求体，
  与 JSONL REPL 共享同一语义与 undo 通道，不另写映射层；工具级失败回
  `isError: true` 的 result（会话不死），缺 `name` 等协议级错误才回
  JSON-RPC error（-32602）
- **list 吸收 get（CLI 同步受益）**：`list` 新增 `ids` 过滤 + `full`
  （true 回完整 Item JSON，与 `.prz` kind blob 同形），独立 `get` 命令
  移除；`select` 传空数组 = 全不选、全选 = list→select（工具描述里写明）
- **mermaid 建项逻辑下沉 core**：`preferz-core/src/mermaid.rs` 新增
  `build_flowchart_items(fc, layout, offset, &FlowchartStyle)`——节点 =
  形状 + 绑定文字（Phase C 模型）、边 = 两端 `EndpointBinding` 的 Elbow
  连接器（路由由 `Scene::elbow_route_local` 派生）、箭头族映射
  （Arrow/Open/Dotted/DottedOpen/Thick/ThickOpen/Double → 箭头头/dash/
  宽度倍数）与 GUI 原实现逐行等价；风格参数（stroke/sloppiness/
  font_family/label_font_size）由调用方显式传入（core 不持配置）。
  GUI `generate_mermaid_flowchart` 改调构建器，`FlowDir` 补
  `opposite()` / `edge_midpoint()`。**chart 无需下沉**——`Item::new_chart`
  本就在 core，`parse_two_column_data` 复用 GUI 剪贴板同一解析器
- **CLI `add_mermaid` / `add_chart`**：mermaid DSL → 分层布局元素批
  （一条 `AddItems` undo），`x`/`y` 锚点为生成内容包围盒左上角，风格与
  GUI「草绘」出厂预设同档（Artist 手绘 + 手写体标签，GUI 打开观感一致）；
  chart 数据源二选一：`data`（TSV/CSV 文本）或 `labels`+`values` 数组，
  `chart_type` bar（默认）/line
- **`--mcp` 接线**：与 `--exec` 互斥；位置参数 open 复用，MCP 模式下
  启动失败走 stderr（stdout 只走协议帧）；日志全走 stderr
- 测试：core 构建器 5（节点/文字/连接器绑定 + 边标签、箭头族映射、
  offset 平移、空标签无文字）；mcp.rs 单测 8（旧栈握手协商、通知静默、
  双栈 ping 分流、discover、-32022、tools/list 排序与元数据、tools/call
  往返与 isError、未知方法/解析错误/批处理拒绝）；mcp_tools.rs 单测 3
  （字典序/15 个/schema type）；集成测试 tests/mcp.rs 3（子进程端到端：
  旧栈全流程握手→工具→undo→EOF、新栈 discover→_meta 校验→-32022/
  -32601、坏帧鲁棒性）；CLI dispatch 新增 2（add_mermaid 建批与 undo、
  add_chart 双数据源与错误收敛）。质量门：fmt / `clippy -D warnings`
  零告警；真实 stdio 冒烟（PowerShell 管道 8 请求会话）通过

---

## GUI 内嵌 MCP 监听 + `--mcp` 代理桥接（2026-10-15）

> 目标（用户拍板，OpenCADStudio 模式）：先打开 GUI 窗口 → agent 客户端连
> `preferz-cli --mcp` → MCP 工具**实时操作已打开窗口的画布**（不再走
> 「headless 建 .prz → 开窗口看」的绕路）；无 GUI 实例时 `--mcp` 自动降级
> 为原 headless 模式（行为不变）。

- **RPC 层下沉 core（`preferz-core/src/rpc/`，egui-free L1）**：原 CLI 的
  `dispatch.rs` / `protocol.rs` / `mcp.rs` / `mcp_tools.rs` 整体迁入，新增
  `RpcDoc` trait（`session()` / `path()` / `reset()` / `open_path()` /
  `save_path()`）抽象「文档宿主」——core 保持零 fileio 依赖，open/save 由
  实现方落地；`dispatch` / `handle_message` 改泛型 `&mut impl RpcDoc`。
  CLI 侧 `CliDoc` 实现 trait 改薄壳；GUI 侧新增 `GuiDoc` 适配器。
- **GUI 内嵌监听（`preferz/src/preferz_app/mcp_serve.rs`，L2）**：启动时
  `TcpListener` 绑 127.0.0.1 随机端口 + 写握手文件
  `~/.preferz/mcp-endpoint.json`（`{port, token, pid}`，token 为 uuid v4
  hex32）；每连接一线程，token 验活（首行 `{"token":...}` → 回 `ok` /
  `denied`）后逐行转发；请求经 mpsc 投 UI 线程，`ui()` 每帧 `poll_mcp`
  处理（`handle_message` → `GuiDoc` → 同一 undo 通道），回复经
  per-request channel 回连接线程。**坑**：`set_ctx` 必须每帧无条件填
  （OnceLock 幂等）——若等「有请求时」才填，连接线程首次投递时拿不到
  Context，`request_repaint` 发不出，空闲的 eframe 事件循环永不醒来，
  死锁（端到端实测踩中后修复）。Drop 时删除握手文件——仅当内容仍是本
  实例 token（多实例：先退出者不误删后来者的，单测钉死）。
- **`--mcp` 代理桩（CLI）**：启动先读握手文件 → connect + 发 token 验活
  （2s 读超时）→ 成功则**纯转发模式**（stdin 行 → socket → stdout 行，
  本进程不解析协议，`std::process::exit(0)` 收尾）；文件缺失 / 连不上 /
  token 不符 → stderr 说明后降级 headless。测试隔离：`PREFERZ_MCP_ENDPOINT`
  环境变量覆盖握手文件路径（CLI/GUI 两侧同源）。
- **GUI 持久化语义**：`open` 同步加载走 `finish_load`（recent/flash/纹理
  接线全复用）；`save` 同步写（不走后台保存——MCP 响应需要真实成败），
  成功后 flash 提示 + 置 clean + 清 autosave 脏标记 + 清理过期 autosave。
  config 新增 `mcp_listen`（serde default **true**，V1 无设置面板开关，
  启动失败静默降级不影响 GUI 其余功能）。
- **已知限制**：`add_item` 原始 JSON 无法建 Pixmap（无纹理字节）；图片类
  操作 MCP V1 不支持。
- 测试：core rpc 单测随迁（dispatch 5 + mcp 8 + tools 3 + protocol 3，
  TestDoc 内存 RpcDoc）；集成测试 tests/mcp.rs 6——headless 三件套加
  `PREFERZ_MCP_ENDPOINT` 隔离（不受开发机真实 GUI 干扰），新增代理转发
  （假 GUI 本地 TCP 验活 → `fake_gui` 标记断言纯管道）、端口不可达降级、
  验活失败降级。GUI 侧 mcp_serve 单测 3（握手文件写/读/归属删除、env
  覆盖）。**端到端实测**：开 GUI → `--mcp` 代理跑 add_shape/add_mermaid/
  stats/undo/redo → 窗口画布实时出现内容，stats 证实操作的是 GUI 进程内
  的 Session。质量门：fmt / `clippy -D warnings` 零告警，workspace 391 测
  试全绿

---

## 单二进制合并：preferz-cli 并入 preferz（Blender 式多模式，2026-10-15）

> 用户需求：只保留一个 exe——`preferz` 无参/双击 = GUI；`preferz --mcp` =
> MCP（代理到活 GUI，无则降级 headless）；无头模式像 Blender（显式 flag），
> MCP 模式像 OpenCADStudio。

- **CLI 模块迁入 GUI crate**（`crates/preferz/src/cli/`：mod.rs + doc.rs +
  mcp.rs）：`main.rs` 按 args 分流——无参 / 位置参数 `.prz` / `--help-doc`
  → GUI；`--mcp` / `--exec` / `--headless` 任一出现 → `preferz::cli::run`，
  eframe 不启动。协议核心早已下沉 core（RpcDoc），迁移零语义变化；
  `cargo build` 重复编译同一份依赖的浪费随之消失。
- **参数面**：`-h/--help`（合并 GUI + CLI 用法）、`-V/--version` 顶层处理；
  `--exec` 隐含无头语义；互斥组合（mcp/exec、mcp/headless）显式报错。
- **release 交互式 console 问题**：release 构建是 windows 子系统（无
  console），agent 管道场景 std 句柄已是有效管道不受影响；但终端里交互式
  敲 `preferz --headless` 会没有输入输出。解法：
  `cli::console::attach_parent_console_if_interactive`（零新依赖，手写
  kernel32 extern）——std 句柄无效时 `AttachConsole(parent)` +
  `CreateFileA("CONIN$"/"CONOUT$")` + `SetStdHandle` 补挂；**必须在任何
  std IO 之前调用**（Rust std 的 std 句柄是惰性经 `GetStdHandle` 获取的，
  先 Set 再用即生效）。debug 构建（console 子系统）空操作。
- **workspace 缩减为 3 crates**：删 `crates/preferz-cli`；MCP 集成测试
  迁至 `crates/preferz/tests/mcp.rs`（`CARGO_BIN_EXE_preferz`）。
- **Trae/agent 配置变更**：MCP 命令改指
  `target\release\preferz.exe --mcp`（`preferz-cli.exe` 不再存在）。
- 测试：集成测试 6/6 通过（代理转发 + 端口不可达降级 + 验活失败降级 +
  headless 三件套，全部隔离 env 不受真实 GUI 干扰）；冒烟：`-V`、
  `--headless` REPL（管道）、未知 flag 报错退出码 2、`--mcp` 降级路径
  （无 GUI）与代理路径（stats 返回 GUI 画布状态）均实测通过。质量门：
  fmt / `clippy -D warnings` 零告警，workspace 测试全绿

---

## MCP 工具调用注入主题默认色（2026-10-15）

> 用户实测代理桥反馈：MCP 画的元素颜色不跟随 GUI 当前主题——暗色主题画黑、
> 亮色主题画白，几乎不可见。

- **根因**：core 的 `add_shape` / `add_mermaid` / `add_text` 缺省色是
  `StrokeStyle::default()`（固定深色），headless 场景底色未知不能猜主题；
  GUI 侧有随主题同步的 `PReferZApp.default_stroke` 却没有传进协议层。
- **方案**：GUI 收到 MCP 请求后在注入层补默认色，core 协议保持中性：
  - `mcp_serve.rs` 新增纯函数 `inject_theme_defaults(line, &default_stroke)`：
    仅对三个新增类工具、且调用方**未显式给色**（键缺失或 null）时注入
    `stroke` + `stroke_width`（add_text 注 `color`）；显式给色不覆盖。
    在 `poll_mcp` 中于 `handle_message` 前接线（借用前取 `default_stroke` 快照）。
  - core `add_mermaid` 新增可选 `stroke` / `stroke_width` 参数（null 跳过、
    宽度 ≤0 / 非有限报错），作用于全部生成节点/边/标签色
    （此前标签色 = `style.stroke.color` 固定深色）。
  - `tools.rs` 三工具 schema 补 "omitted = app theme default" 说明；
    add_mermaid 补 stroke/stroke_width 属性。
- **测试**：core 2 个新单测（add_mermaid 显式色生效 + 缺省路径）、GUI
  `inject_theme_defaults` 4 断言单测（注入 / 显式色不覆盖 / null 视为缺失 /
  非目标工具透传）。质量门全绿。
- **遗留跟进**：GUI 自由文字落点默认色写死白色
  （`text_edit.rs` `begin_free_text_at`）已于同日修复——新建文字颜色改取
  `default_stroke.color`（随主题同步翻转）；编辑已有文字沿用原色、
  新建绑定文字取容器描边色的既有行为不变。

---

## MCP add_image / arrange 工具（2026-10-15）

> 用户需求：MCP 缺图片工具，图片导入排版是核心场景。15 → 17 工具。

- **`add_image` 工具**（`path` 必填 + `x`/`y` + `w`/`h`）：从磁盘导入图片为
  `Pixmap` 项。尺寸缺省 = 原始；只给其一按宽高比推另一维。返回
  `id` / 原始 `width`/`height` / 显示 `w`/`h`。
  - 协议抽象：`RpcDoc` 新增 `load_image(path) -> RpcImage`（core 保持零
    fileio 依赖，解码与资产注册归宿主）；`RpcImage { texture_id, filename,
    width, height }`，texture_id 是宿主资产键，core 不解释。
  - GUI `GuiDoc::load_image`：同步读 + 解码 + 纹理注册，资产接线与
    `finish_import` 一致（纹理 + bytes/rgba/size 缓存），保存时写 sqlar。
  - CLI `CliDoc::load_image`：headless 同样可导入——字节进 `images` 表
    （保存原样写 sqlar），`next_image_texture_id` 避开现有元素与资产键。
    此前 CLI 对图片只做 round-trip 保真，现在可以主动加图。
  - item 创建走 `AddItem` undo 通道；**不经过主题色注入**（图片无描边）。
- **`arrange` 命令**：暴露 GUI「布局整理」到协议——`mode`
  （linear 排队 / grid 网格 / optimal MaxRects 装箱，默认 optimal）+
  `spacing`（默认 16）+ `x`/`y` 锚点 + `ids` 过滤（缺省全场景）。
  排除绑定文本（位置由容器实时决定，与 GUI 语义一致）；子场景法计算
  （与 `arrange_selected` 同），位移包 `ArrangeItems` 一步 undo，
  位移过小不记。
- **同步面**：`tools.rs` 两工具 schema + 工具数 15→17（测试/文档注释/
  CLI HELP/gen_help_doc 嵌入帮助已重新生成）；AGENTS.md 同步。
- **测试**：core 5 个新单测（add_image 全缺省/单边宽高比/非法尺寸/
  无资产结构化错误/undo；arrange linear 锚点 + undo 还原 + 错误路径）；
  MCP 工具数断言 15→17；集成测试新增 `headless_add_image_roundtrip_via_prz`
  （临时 PNG → add_image → save → 新会话 open + list 验证往返）。
  质量门 fmt / clippy / 全量测试全绿。

---

## 修复：窗口最小化时 MCP 请求挂起（2026-10-16）

> add_image/arrange 实地测试（代理桥 + GUI）中发现：窗口最小化后所有 MCP
> 请求无响应，代理桩无限干等；恢复窗口后队列才续跑。

- **根因**（eframe 0.36.2 `glow_integration.rs`）：窗口最小化/隐藏时 eframe
  不跑 UI pass（`!show_ui` 分支走 `update_logic_only` → 只调 `App::logic`，
  paint 完全跳过），`poll_mcp` 挂在 `ui()` 每帧轮询上不再执行。
- **修复**：eframe 0.36 为"隐藏窗口仍需运转逻辑"提供了官方钩子
  `App::logic`（epi.rs 文档明确：UI 隐藏时也会被调用，任何线程的
  `request_repaint` 都能唤醒它——MCP 连接线程本来就靠这个唤醒）。
  把 `poll_mcp` 从 `ui()` 挪到 `logic()`：可见时 `logic` 在 `ui` 之前
  每帧调用一次（行为不变）；最小化时请求照常处理。
- **实测**（PowerShell TcpClient 直连内嵌 TCP + Win32 ShowWindow）：
  最小化状态下 stats / add_shape / list 全部即时响应（100–330ms），
  undo 后 stats 确认画布复原。全量测试 406 项通过。
- **注意**：`GuiDoc::load_image` / `open_path` 在 logic 阶段注册纹理
  （`ctx.load_texture`）是安全的——仅写入纹理管理器数据，GPU 上传推迟到
  下一次实际 paint。flash 提示等 UI 状态也自然延后到窗口可见时渲染。

---

## MCP screenshot 工具：视口截图回传 LLM 视觉确认（2026-10-16）

> 动机：很多 LLM 客户端已有视觉能力，给 agent 一个「看一眼画布」的工具，
> 画完即可自查成果，形成闭环。

- **第 18 个 MCP 工具 `screenshot`**（readOnly，字典序插在 save/select 之间）：
  截取 GUI 窗口视口为 PNG，按 MCP 标准 image content（base64）回传，附
  `{w}x{h} PNG, {n} bytes` 摘要 text。可选 `max_width` 等比降采样控制体积。
- **实现路径**：egui 0.36 原生 `ViewportCommand::Screenshot(UserData)` →
  eframe glow 后端渲染完成后 `glReadPixels`（Y 翻转）→ 下一帧
  `Event::Screenshot { image }`——零 GDI、零离屏光栅化，截到的就是用户所见。
- **两拍异步**（`mcp_serve.rs`）：`poll_mcp` 截获 `tools/call screenshot` →
  发 ViewportCommand（UserData=自增 token）入等待队列、暂不回包；后续帧
  `harvest_screenshots` 按 token 匹配回图 → 手写 base64 编码 → 组 MCP result
  回包。超时 3s 兜底：窗口最小化时 eframe 不渲染、事件永不到达，回结构化
  错误（连接线程不挂死）。
- **分层归属**：core `RpcDoc` 新增 `capture_screenshot(max_width)` 返回
  `ScreenshotReply { png, width, height }`；GUI 截图能力在 binary 层，
  `CliDoc` headless 恒报结构化错误（「无头导出不在 CLI 范围」同约束）；
  JSONL dispatch 的 `screenshot` 命令只回尺寸元数据（文本协议不内嵌像素）；
  代理桥纯转发零改动。
- **零新依赖**：base64 编码手写 ~30 行（标准向量单测），PNG 编码复用已有
  `image` crate，降采样用 `imageops::resize`（Triangle）。
- **测试**：core 工具表排序/计数 17→18、dispatch 元数据与报错路径；GUI 侧
  intent 解析、base64 标准向量、PNG 编码+降采样回读、MCP 帧构造。全量 411 项
  通过，`cargo fmt --check` / `clippy -D warnings` 零警告。
- **限制**：截图内容为整个窗口（含侧栏/状态栏）——LLM 看到的即用户所见；
  最小化窗口下不可用（超时报错提示恢复窗口重试）。

---

## 图表手绘风格批次（2026-10-15 ~ 10-16）

> 图表（`ItemKind::Chart`）接入既有手绘四档体系，与图形元素观感统一。

- **图表手绘风格**（`56847d1`）：
  - Chart 加 `sloppiness` / `seed` 字段（serde 缺省 Architect，旧存档零迁移、
    打开即获得手绘观感）。
  - stylers 暴露 `rough_line_segments` / `rough_polygon_hachure_fill` 低层
    helper，复用 `sketch_edge` 双笔抖动原语（端点钉死，网格/数据点不漂移）。
  - `draw_chart_item` 手绘路径：网格/轴线抖动线段、柱体 hachure 斜线填充 +
    抖动描边、折线相邻数据点抖动连线；文字标签保持普通渲染。
  - 暗色主题下过暗系列色（亮度 < 0.35）自动提亮 50%，修复黑柱/黑线不可见。
- **图表文字跟随手绘档位**（`16c3a6c`）：`chart_font` 随打包 sloppiness 选
  字体——非 Off → 851 手写体（缺字回退黑体，与文字元素 Handwriting 双轨
  一致）、Off → 黑体；覆盖数值刻度与底部类别标签，布局宽度取自 galley，
  居中/右对齐不受影响。
- **测试**：fileio 存读往返（新字段 serde default 零迁移）；质量门全绿。

---

## 工具栏按钮顺序与快捷键角标对齐（2026-10-16）

- 角标取自 keymap 实际绑定，但按钮排列 4(圆形)/3(菱形)、6(直线)/5(elbow)
  上下倒序，数字顺序 2,4,3,6,5 误导用户（用户反馈）。
- 交换两组按钮位置后角标自上而下 1→2→3→4→5→6→7→8→F 连贯递增；
  键位绑定本身不变。

---

<a id="v0-5-0"></a>

## MCP 多实例归属：单一天选窗口 + HUD 徽标切换（2026-10-29）

> 用户需求：`preferz --mcp` 只应连一个确定的窗口。原实现握手文件是隐式
> last-writer-wins——后启动的窗口无条件覆写文件抢占控制权，用户既不知道
> `--mcp` 连的是谁，也无法选择；控制方退出后存活实例也不认领。参考
> OpenCADStudio 的每窗口 MCP 开关模型重做（不采用多端点目录 + `--target`
> 方案，过重）。

- **三态状态机（`McpServe`，握手文件 = 唯一事实源）**：`Active`（持有文件，
  `--mcp` 连这里）/ `Standby`（监听在跑但不持有文件，文件空出时 `tick` 1s 内
  自动认领）/ `Disabled`（用户手动关闭，`user_disabled` 抑制自动认领）。
  任意时刻至多一个 Active。`tick` 挂在 `poll_mcp`（含最小化时 `logic` 钩子），
  1s 节流；状态转移抽成 `apply_state` 纯逻辑直测。
- **启动归属决策**：文件空闲/坏 JSON → 认领；他人活跃（connect + token 探活，
  300ms 超时）→ 待命——**新窗口不再抢占既有控制权**（修掉原 last-writer-wins）；
  他人已死（连接被拒）→ 清陈旧 + 认领。
- **MCP 开关（初版挂左下 HUD 第一行；同日随后与语言/明暗/风格一起迁入
  左侧栏，见下一节）**：painter 画点 + "MCP" 文本——绿点 = Active（hover
  显示端口）、灰点 = Standby、空心点 = Disabled；点按切换，打开 = 显式接管
  （无条件覆写文件，原 Active 下一秒 tick 读到 Other 自动让位），关闭 =
  释放文件。i18n 三态 hover 文案各一条。
  已建立的 `--mcp` 代理连接不因让位断开（文件只裁决新连接）。
- **CLI 陈旧文件自愈（`try_connect_gui`）**：connect 失败（监听已死 = 崩溃
  残留）或验活失败（token 与活监听不符 = 端口被复用）时顺手删除握手文件
  ——存活待命实例 1s 内自动认领，下次 `--mcp` 即可达；正常 GUI 的 token
  与文件同源写出，验活必过，不会误删健康文件。
- Drop 语义不变（token 归属校验删除）；config `mcp_listen` 仍是功能总开关
  （关 = 无监听无徽标），开关状态本身为运行时态、不持久化。
- 测试：mcp_serve 单测 8 新增（状态机五转移 + toggle 往返 + 文件态分类 +
  owner_alive 探活），集成测试 1 新增（陈旧文件被 `--mcp` 降级路径清理）。
  质量门：fmt / `clippy -D warnings` 零告警，workspace 420 测试全绿。

---

## 左下 HUD 瘦身：缩放独留，四个全局开关移入左侧栏（2026-10-29）

> 用户需求：左下 HUD 只留缩放百分比与加减号；语言/明暗/风格/MCP 四个开关
> 放到左侧栏、帮助按钮之上；帮助文档补 MCP 开关说明。

- **HUD**：删除第一行整块（语言/明暗/默认风格/MCP）与分隔线，`render_hud`
  只剩一个缩放胶囊（− / 百分比输入 / +），Area 锚点/透传语义不变。
- **左侧栏**：工具按钮组之后新增分隔线 + 全局开关组（`render_lang_switch`
  / `render_theme_switch` / `render_style_switch` / `render_mcp_switch`），
  再接原有分隔线与帮助按钮。统一走 `sidebar_switch_button`（28×28 命中区、
  hover 底色、悬停提示），图标沿用 HUD 时代的 painter 手绘（月牙/太阳、
  铅笔/尺寸线），语言按钮显示切换目标语言短名。
- **MCP 开关跟随迁移**：改为 28×28 图标 —— "MCP" 文本居中 + **右上角**状态
  点（绿实心 Active / 灰实心 Standby / 空心 Disabled；放右上角以区别于工具
  按钮右下角的快捷键角标），三态 hover 文案与点击语义（显式接管/释放）不变。
- **帮助文档（`assets/help.prz`）**：CLI·MCP 卡片加两行 MCP 开关说明（左侧栏
  位置 + 三态点含义 + 多窗口切换/让位），卡高 260→350，纸张 1476→1560、
  页脚下移；`examples/gen_help_doc.rs` 重新生成 61 个 item。
- **浮层 hover 统一为底色高亮（`chrome::use_tint_hover` / `hover_tint`）**：
  原先工具/帮助按钮靠 egui 默认 `bg_stroke` 白边提示 hover，与新增开关的
  底色高亮观感不一致（白边在透明浮层上像多画一圈框）。现统一配方
  `window_fill` 向 `strong_text_color` 混 12%（按下 18%）、三态 `bg_stroke`
  置 NONE；工具按钮未选中时不再显式 `.fill(TRANSPARENT)`（`Button::fill`
  会盖掉三态背景），缩放 HUD 的 − / + 用 `ui.scope` 局部套用（中间的
  TextEdit 保持原边框）。
- **右侧属性栏 hover 一并统一（`use_tint_hover_keep_rest`）**：面板内标准控件
  （按钮 / 下拉 / 滑块 / 可选项）此前仍是 egui 默认的 `hovered.bg_stroke`
  白边（dark gray150 / light gray105）；现只替换 hover / press 三态为底色
  高亮、去掉描边，**静止态保留**主题默认填充（面板控件需要有底色，与浮层
  的"静止全透明"区分）。唯一 TextEdit（超链接输入）用 `restore_input_stroke`
  局部恢复 hovered/active 描边——egui 输入框静止态本就无边框，焦点全靠它。
- **调色板 / 填充样式 / 箭头选择器的自绘 hover 补齐**：`swatch` /
  `follow_swatch`（色块 + 外扩一圈 tint）、`expand_button`（chevron 由
  "灰底 + 边框"改为静止无框、hover 底色）、`fill_style_picker`（原来**完全
  无 hover 反馈**）、`arrowhead_icon`（原用 `widgets.hovered.bg_fill` 灰块）。
- 质量门：fmt / `clippy -D warnings` 零告警，preferz lib 144 测试全绿。

---

## 依赖大版本升级：egui/eframe 0.36 → 0.37（2026-11-05）

> 单次 bump、不留兼容写法，**不改用户可见功能**。前置收益/成本评估已拍板：
> preferz-core / preferz-fileio 零破坏，binary 层 2 处硬错误 + 22 处弃用警告。

- **版本**：`egui` / `eframe` 0.36.2 → 0.37.0；MSRV 抬到 **Rust ≥ 1.95**
  （本机 1.99.1，CI 用 `dtolnay/rust-toolchain@stable`，无 CI 风险）。
- **截图链路重写（唯一硬错误）**：egui 0.37 删除 `egui::Event::Screenshot` 与
  `egui::UserData`，`ViewportCommand::Screenshot` 改收 `ScreenshotCallback`。改为
  `Context::request_screenshot(cb)` 挂一次性回调——eframe 在**下一帧渲染完成后**于
  绘制阶段触发它，回调里直接 PNG 编码 + MCP result 组帧回包。
  - 回包仲裁：新增 `Arc<AtomicBool>`，`compare_exchange(false→true)` 的成功者
    才有权回包（截图回调 vs 3s 超时兜底竞争），杜绝同 id 双回包。
  - `PendingScreenshot` 队列退化为**纯超时兜底**（`next_screenshot_token` 字段删除）。
  - 裸 JSONL `{"cmd":"screenshot"}` 仍走 core 的 `capture_screenshot` → 结构化报错
    指路到 MCP `tools/call`（同步 capture 契约下无法实现，语义不变）。
- **22 处弃用 API 清理**（编译器弃用警告逐条改写，零 `#[allow]`）：
  `Id::new` → `Id::unique`（20 处）、`Ui::id()` → `Ui::scope_id()`（2 处，
  HUD 缩放输入框 + 调色板）、`TextEdit::horizontal_align` → `align(Align2::CENTER_TOP)`（1 处）。
- **字体 API 破坏**：`FontData.font` 从 `Cow<'static,[u8]>` 改为
  `Arc<dyn AsRef<[u8]> + Send + Sync>`，`into_owned()` 消失 → 测试改用
  `FontData::bytes()`；`app_font_definitions()` / `set_fonts` 结构未变。
- **eframe features 补齐**：0.37 起 `clipboard`（egui-winit 系统剪贴板）由
  「无条件传递」改为显式 feature，必须开（TextEdit 复制/粘贴依赖它）；
  `system_fonts` 是 0.37 新增默认项，一并显式开启（引入
  egui_system_font_provider / fontique / skrifa）。
- **单色 emoji 回归修复**：0.37 把内嵌单色 emoji 字体（NotoEmoji-Regular /
  emoji-icon-font）从默认里拿掉、改为 `monochrome_emoji_fonts` feature；不开时
  egui 图标字符回落到系统彩色 emoji 字体（Windows = Segoe UI Emoji），界面图标变彩色。
  已在根 `Cargo.toml` 的 egui 依赖显式开启该 feature（`cargo tree` 确认
  `epaint feature "monochrome_emoji_fonts"` 已启用），回退链恢复为
  `["egui-icons", "NotoEmoji-Regular", "emoji-icon-font"]`（仍在系统字体之前）。
- **缩放手感：0.37 文字排版成本上升（已知特性，未改代码）**。0.37 文本栈换成
  harfrust/skrifa 后，每次「新字号」都要重新整形；而滚轮平滑把一格滚轮摊到多帧、
  每帧字号都不同 → 每帧全量重排。实测（release，`assets/help.prz`：61 项 / 52 项文本 /
  1224 字）：同字号缓存命中帧 0.02 ms，逐帧变字号帧 **~7.4 ms（worst 12.9 ms）**；
  调试构建则 ~215 ms/帧。故「元素多（尤其文字多）→ 缩放发涩」成立，属 0.37 上游成本，
  非本项目回归。
- **缩放发涩缓解：字号量化（已实施）**。`render.rs` 的 `quantized_font_size` 把文字
  绘制字号吸附到 **1% 对数栅格**（锚点 16px），相对误差 ≤0.5%（24px 字号约 0.12px，
  不可见）。滚轮平滑相邻帧仅差 ~0.2%，量化后连续多帧复用同一字号，重新命中
  egui 的 galley / 字形缓存。同一 `assets/help.prz` 实测（release，60 帧连续缩放）：
  平均帧 **7.48 ms → 1.81 ms（约 4×）**，不同字号 240 → 43。作用点只覆盖 item 文本的
  排版（`draw_text_item` 的 `make_font_id`），编辑 overlay 的 TextEdit 仍用精确字号
  （差异 ≤0.5%，进出编辑态无感）。附带单测 2 项（栅格误差 / 相邻帧字号复用）。
- **剪贴板行为不变**：egui-winit 0.37 的 `clipboard_shortcuts` 默认 true，与 0.36
  一致 → keymap 的 `Ctrl+C/X/V` 走 `on_release` 释放沿的硬约束继续成立。
- **质量门**：`cargo fmt --all --check` 通过、`clippy --workspace --all-targets -D warnings`
  零告警、`cargo test --workspace` 422 项全绿（preferz 146 / core 253 / 其余 23）。
- **已人工复验**（2026-11-16，Feihei `cargo run` 逐项确认）：GUI 启动与首屏渲染、
  思源黑体 + 手写体字形显示、TextEdit 复制粘贴、MCP `screenshot` 工具实测回图。

---

## 帮助文档双语：英文界面打开英文版（2026-11-06）

> 此前帮助文档只有中文版 `assets/help.prz`，英文界面点帮助也弹中文内容。

- **help-en.prz**：`assets/help-en.prz` 与中文版同布局（61 item 逐一对应，几何/
  样式不动），仅 `Text.content` 原位翻译为英文（52 条文本全部映射，无遗留 CJK）；
  中文版手绘调好的排版直接继承
- **按语言加载**：`help_doc_prz_bytes(lang)` 接收 `Lang` 选择中/英嵌入产物
  （build.rs 新增 `HELP_DOC_EN_SRC`/`HELP_DOC_EN_ZLIB`/`HELP_DOC_EN_RAW_SIZE`，
  同一 deflate 管线）；`load_embedded_help` 传 `self.lang`
- **语言来源零传参**：帮助子进程 spawn 时仍只带 `--help-doc`——语言切换在
  侧栏点击即 `persist_config()` 落盘共享 `config.json`，子进程 `Self::new()`
  读到的即是用户当前所选语言
- 测试：`decompressed_help_doc_is_sqlite` 扩为中英两版各自校验 SQLite 魔数；
  新增 `both_help_docs_load_via_przfile`（两版都过 `from_bytes → load_scene`
  真实加载链路，防翻译脚本破坏 schema）；全量 fmt / clippy 零告警，423 通过

---

<a id="v0-6-0"></a>

## MCP 接管改为「先问再切」（2026-11-07）

> 用户需求：保持单实例 MCP（单一 Active 窗口），但新窗口打开时**不要静默切换**
> 控制权——老窗口若正在被 agent 操作，无声易手会打断那头的调用。参考 artcraft
> 的 `--control`/`--connect` 端口配对可让多 agent 多实例并行，但设置成本高，
> 本项目不采用，只把「切换」这一步交给用户确认。

- **抢占一律先问**：从**存活**实例手里夺控制权只有两条路——新窗口启动时撞上
  他人活跃、或用户在待命/关闭态点侧栏徽标——两条都只登记 `TakeoverRequest`
  并弹 `render_mcp_takeover_prompt`（正文带对方端口 + 小字提醒「原窗口转待命，
  其进行中的 agent 调用可能中断」），点「接管本窗口」才写握手文件。
  原 Active 下一秒 tick 读到 Other 让位；**已建立的 `--mcp` 代理连接不因让位
  断开**（文件只裁决新连接），所以不会掐断正在跑的那条会话。
- **`toggle_on` → `request_takeover`**：无活实例（文件空闲/陈旧/已是本实例）时
  仍立即认领，不多弹一次框——只有「有人正被控制」才需要确认。
- **探活三态 `probe_owner`**：`Alive`（connect + token 回 `ok`）/ `Dead`（连接
  被拒，或对端回 denied = 端口被复用）/ `Unknown`（连上但握手超时）。只有
  `Dead` 允许直接认领（崩溃残留自愈），`Unknown` 归入「有人在」→ 去问用户。
  超时从 300/300 调整为 300/800ms：误判成已死会导致静默夺权，宁可多等。
- **状态跳变不再无声**：新增 `McpNotice`（`AutoClaimed` / `LostToOther` /
  `TookOver`），`poll_mcp` 每帧取走转 flash。「老控制方退出后待命方自动认领」
  保留（无活实例可打扰），但现在会明确告知；确认框若还挂着而对方窗口已退出，
  自动认领顺带收起弹窗，不留「另一窗口正被控制」的陈旧提示。
- 测试：mcp_serve 单测 8 → 21（启动三分支：无文件/陈旧认领、活实例只登记不写
  文件；`request_takeover` 延迟-确认-拒绝往返；死端口直接认领；陈旧弹窗清理；
  探活三态用桩监听实测）。质量门：fmt / `clippy --workspace --all-targets
  -D warnings` 零告警，workspace 429 测试全绿。

---

## 端点吸附 / elbow 路由修复批次（2026-11-11 ~ 11-12）

> 用户反馈集中在「复制后吸附丢失」「elbow 跳变、水平连接出现 180° 回折与多余线段」。
> 四组独立修复，按 `core` / `ui` 拆 4 个 commit：`7553a43` / `dd279d8` /
> `b85f6a3` / `6702bd4`（均未 push）。

- **复制时重映射端点吸附（`Scene::duplicate_items`）**：原只重映射
  `Text.container_id` / `group_id`，副本线仍指向原件 uuid —— 原件移动会把副本
  端点一起拽走、删原件还会把副本绑定判 dead 清空。现按同一 `id_map` 重映射
  `Shape.start_binding/end_binding.target`：目标在复制集内 → 改绑副本（`anchor`
  是目标局部坐标、副本尺寸不变，原样保留）；不在集内 → 置 `None` 退化为自由端点
  （与 `container_id` 同语义）。Ctrl+D / Ctrl+C+V / Ctrl+拖动复制共用这一函数，
  一处全覆盖。
- **elbow 自适应 padding 根治路由跳变（`routing.rs`）**：`ELBOW_PADDING = 40`
  固定，两端形状间隙 < 80px 时虚拟节点 `ev` 落进对方膨胀 AABB → A\* 必败，
  回退 `join_chain_deterministic` 又静默丢掉插座腿；这是 gap 跨 80px 时拓扑突变
  与 180° 掉头的主因。新增 `effective_padding()`（从已膨胀 AABB 反推 sep，
  `clamp((sep - 2)/2, 0, 40)`；`ELBOW_GAP_CLEARANCE = 1.0` 恒留 2px 通道）与
  `reinflate_obstacles()`（padding=40 时恒等返回，常规/旧档逐点不变）；所有 A\*
  失败/退化分支统一回退 `join_chain_with_sockets`。连带补零 heading 主方向兜底
  与 `Station::Anchor` 的 `anchor_arrival` 约束（B 让 A\* 从「常失败」变「恒有解」
  后，这两处原先被回退掩盖的隐患会直接暴露）。`ElbowRouteInput` 只改注释，
  调用方零改动。细扫验证 gap≥20 全区间零跳变、gap≥160 与改动前逐点一致。
- **线类不可作为端点吸附目标 + 历史存档自愈**：用户样本里脏线的
  `start_binding.target` 指向另一条 elbow（elbow 的 `points` 存两点**对角线**，
  鼠标稍偏就比矩形边缘更近），`resolve_elbow_axis` 按线类 base_size + 越界
  `anchor` 推出朝下首段 → U 形回折。依据 `.ref/excalidraw/.../typeChecks.ts`
  的 `isBindableElement` 白名单（不含 line/arrow/freedraw），`snap.rs` 新增
  `is_bindable()`；`scene.rs` 的 `find_snap_target` 排除线类、新增私有
  `binding_target()` 统一收口 `resolve_bindings` / `resolve_elbow_axis` /
  `elbow_route_local::resolve_bound`（脏绑定 ≡ 自由端），
  `sanitize_invalid_bindings()` 在 `prz.rs::load_scene` 末尾调用，覆盖全部加载
  入口并对受影响 elbow `refresh_elbow_axis()`。未做「自动改绑」，避免擅改既有
  存档语义。
- **整体移动含绑定目标时不再误判解绑（`drag.rs::update_drag_preview`）**：
  `MoveItems` 分支的 `line_snaps` 用 `.filter(|(bid,..)| !moved.contains(bid))`
  排除移动组自身 → 线与其绑定目标一起拖（Ctrl+D 后拖副本集 / 组移动 /
  Shift 轴约束）时目标必然「未命中」，`snap_active` 下 `*binding = None`
  静默解绑。这是「复制后吸附还是丢」的**真实根因**（只看复制函数的单测抓不到，
  需复现完整动作序列）。现 `orig.target ∈ moved` 时恢复快照绑定与基准端点、
  跳过该端预览，交给下方 `resolve_bindings(&ids)` 按 anchor 重算；`end_drag`
  的 `EditShapePoints::with_binding_change(orig, orig)` 恒等，undo 一致。
  反向不变量测试保留「单独拖线仍解绑」。
- 质量门：fmt / `clippy --workspace --all-targets -D warnings` /
  `test --workspace` 分批全绿（末次 453 项：preferz 154+4+8 / core 268 / fileio 13）。

**仍未做（A 组 / C 方案未拍板）**：`scene.rs` 的 `fixed_segments` 局部坐标未转
画布空间（拖过中间段必错）；`routing.rs` / `item.rs` 的 `1e-3` 共线硬阈值
（水平连接多出 0.001px 近零竖段 + 2 拐角）；C 连续性 tie-break 需缓存，
违背 DP-6「每帧纯函数重算」。另 `snap::outline_segments` 对 Elbow/Polyline 仍用
存储对角线而非渲染路由，禁止线类吸附后本 bug 路径不再触发，其它调用方理论仍
可能用到，另立一项。

---

## MCP 启动默认关闭 + 编辑已有文字默认全选（2026-11-12）

> 两项交互修正，`51831d7`（`fix(ui)`，4 个代码文件）与 `bd1ce36`（`docs`，
> 仅 AGENTS.md）拆两个 commit。

- **新实例启动默认关闭 MCP**：上一节「先问再切」把「启动撞上他人活跃」也做成
  弹确认框，实际体验是新窗口一打开就被打断。现 `decide_startup()` 返回
  `StartupDecision { active, user_disabled }`，他人存活或 `probe_owner` 存亡不明
  （读超时）→ `(false, true)`：以 `Disabled` 起步，不弹窗、不写握手文件，
  旧窗口退出也**不**自动认领（默认关闭是持久态，需用户手动开）。接管确认框现在
  **唯一入口**是点侧栏徽标「打开」→ `request_takeover()`；该入口先清
  `user_disabled`，因此确认框还挂着时对方退出会由既有 `apply_state(Free)` 自动
  完成认领并收起陈旧弹窗（复用 Standby 语义，未新增分支）。
  `McpTakeoverNote` 中英文案改为明确「接管会断开原窗口的 MCP 控制」；
  AGENTS.md 的 MCP 架构段落同步为「启动默认 Disabled + 手动开启才申请接管」。
- **回车修改已有文字默认全选**：`render_text_editor` 两条分支（形状内绑定文字
  multiline / 自由文本·Text item singleline）在首帧 `request_focus()` 的**同帧**
  调用新增 helper `select_all_on_focus`，直接输入即整段替换；仅非空 buffer 生效，
  新建空文字不受影响。egui 0.37 无 `select_all_on_focus` builder，走
  `TextEdit::load_state/store_state` + `TextCursorState::set_char_range` +
  `egui::text::CCursorRange::select_all_str`；同帧写入比等 `gained_focus()` 少空一帧。
- 测试：`mcp_serve.rs` 4 个新/改状态机用例（启动禁用、旧主退出仍关闭、手动
  开启→确认、确认框挂着时对方退出自动完成）、`text_edit.rs` 2 个 helper 单测
  （含 CJK、空 buffer 不预置）、`mod.rs` 1 个 UI 级用例（复用 `run_ui_frame`
  构造矩形 + 绑定文字 → `start_text_edit` → 检查焦点 widget 的 `TextEditState`
  选区）。**坑**：egui 0.37 `Id::new` 已废弃，测试 id 一律用 `Id::unique(...)`。
  质量门：fmt / `clippy -D warnings` / `test --workspace` = 453 通过、0 失败。

---

## 依赖升级：rusqlite 0.42 + rfd 0.18（2026-11-14）

> 拆两批：`4c1fa5e`（仅 Cargo.lock，semver 兼容更新）与 `28af2ee`（rusqlite / rfd 跨
> 小版本 + 两处文档同步）。前置评估结论：核心 GUI 栈（egui/eframe 0.37、image 0.25.10、
> euclid 0.22.14、env_logger 0.11.11）已是最新，本次无 GUI 栈改动、**不改用户可见功能**。

- **锁文件批（`4c1fa5e`）**：`cargo update` 覆盖 140 个包；直接依赖侧
  arboard 3.6.1→3.7.0、uuid 1.26.1→1.29.2、serde 1.0.228→1.0.229、
  serde_json 1.0.150→1.0.154、log 0.4.34→0.4.35、flate2 1.1.10→1.1.11、
  embed-resource 3.0.11→3.0.12。lock 里新出现的 `tokio` / `wgpu` / `naga` 条目经
  `cargo tree -i` 核实为**未启用的可选 feature**，不在编译图内，构建时间不受影响。
- **rusqlite 0.40.2 → 0.42.0**：`libsqlite3-sys` 0.38.2 → 0.40.0，bundled SQLite
  3.53.2 → **3.54.1**；MSRV 1.89（本机 1.99.1 / CI stable，无风险）。0.41 唯一的 API
  破坏点是 `Statement::column_names` / `columns` / `columns_with_metadata` 改返回
  `Iterator`，本项目**零使用**——实际调用面只有 `execute` / `execute_batch` /
  `query_row` / `prepare` / `transaction` / `deserialize_read_exact` / `params!`，
  故升级**零代码改动**。连升的净收益：0.41 修 `Connection::serialize`、0.42 修
  `deserialize_read_exact` 错误路径上的内存泄漏，后者正是 `PrzFile::from_bytes`
  内嵌帮助文档的直载路径。0.41 新增的「pragma_list 校验 PRAGMA 合法性」只约束
  `Connection::pragma`，本项目用的 `pragma_table_info(...)` 表值函数写法不受影响。
- **rfd 0.14.1 → 0.18.0**：MSRV 1.92，低于 egui 已要求的 1.95，不构成新门槛。
  0.15~0.18 的破坏点（`set_parent` 要求 `HasWindowHandle + HasDisplayHandle`、
  移除 `tokio` / `async-std` feature、新增 GTK4 后端、ashpd → libdbus 迁移）**全部
  不涉及本项目调用面**（7 处仅用 `FileDialog::new` / `add_filter` / `set_file_name` /
  `set_title` / `pick_file` / `pick_folder` / `save_file`）。0.18 默认 features 为
  `xdg-portal` + `wayland`（纯 Rust），Linux CI 无需新增系统库，`ci.yml` 未改。
  旧 `zbus` 4.4 / `zvariant` 4.2 / `xdg-home` / `windows-sys` 0.48 等传递依赖随之消失。
- **文档同步**：`prz.rs` 注释里的「rusqlite 0.40」改为 0.42；AGENTS.md 的 MSRV 段落改为
  「1.95 由 egui/eframe 0.37 决定，直接依赖里 rfd 0.18 要 1.92、rusqlite 0.42 要 1.89，
  均低于它」。
- **质量门**：`cargo fmt --all --check` 通过、`clippy --workspace --all-targets -D warnings`
  零告警、`cargo test --workspace` **453 项全绿**（两批各跑一次）。
- **额外端到端冒烟**（headless CLI，覆盖单测碰不到的二进制链接与真实文件 I/O）：
  `cargo build -p preferz` MSVC 链接通过 → `new` / `add_shape` / `add_text` / `save`
  建盘成功 → 另起进程重开 `items:2`、CJK 文本完好；再用升级后的二进制打开历史存档
  `assets/help.prz` 与 `assets/help-en.prz`（10-29 / 11-06 由旧 SQLite 写入），各 61 项正常载入。
- **已人工复验**（2026-11-16，Feihei `cargo run` 确认）：文件对话框（打开 / 保存 / 选目录 / 图片导入）
  在 Windows 原生对话框下正常返回；导出 PNG/SVG 面板路径；拖放与剪贴板粘贴图片。

---

## 决策点归档（D1–D6 / I1–I4 / L 系列）

> 原列于 plan.md，G/I/H/K 交付后蒸馏归档于此，使 CHANGELOG 自包含、plan.md 仅保留前瞻内容。

### D 系列（2026-09-01 拍板，主题 / 多选 / 折线 / 填充 / 键位）

| # | 问题 | 选项 | 倾向 | 结论 |
|---|---|---|---|---|
| D1 | 主题三态 | 仅 Light/Dark vs 增 `Auto`（跟随系统） | 字段预留 `Auto`，第一版只做手动切换 | ✅ 按倾向 |
| D2 | 画布底色 | 跟主题走 vs 独立可设 | 跟主题走 | ✅ 按倾向 |
| D3 | 多选属性面板 | 显示交集 vs 禁用面板 | 显示交集可批量改（Excalidraw 同款） | ✅ 按倾向 |
| D4 | elbow 折线 | 本轮做 vs 排后 | 排后 | 最小版 2026-09-22 落地（`CurveType::Elbow`，见 §折线新增直角折线 elbow）；绕障碍的自动 elbow 路由后于 L21 取消 |
| D5 | hachure 填充 | 本轮做 vs 排后 | 排后，纯色先统一数据模型 | ✅ 排后 |
| D6 | keymap 设置面板去留 | 保留（已交付可用）vs Phase K 顺手移除入口 | 移除入口，`Action`/`Keymap` 派发架构保留 | ✅ 移除入口（已实施） |

### I 系列（2026-09-01 拍板，图形元素类型统一）

| # | 问题 | 结论 |
|---|---|---|
| I1 | 不规则多边形是否纳入 Phase I | ✅ 纳入：新增「多边形」工具（点击加点、双击/回车闭合），存为 closed Polyline |
| I2 | 曲线切换入口 | ✅ 样式面板「直线/曲线」分段控件（选中线性对象，走 undo），不新增工具按钮 |
| I3 | ArrowHeadStyle 范围 | ✅ 仅 Arrow + Dot |
| I4 | .prz 迁移策略 | ✅ 新字段 `#[serde(default)]`，`USER_VERSION` 不变 |
| — | 圆角范围 | 仅矩形族（按计划） |
| — | 排后项 | D4 elbow 折线 / D5 hachure 填充 不纳入 Phase I |

### L 系列（2026-09-06 ~ 09-28 拍板，Excalidraw 对齐打磨批次）

> 原列于 plan.md §打磨批次，蒸馏归档于此。**方案标 ⛔ = 经调研推翻原倾向**。

| # | 问题 | 结论 |
|---|---|---|
| L1 | 吸附阈值 / 绑定存储 | 屏 10px（画布 `10/zoom`）；存 `Option<ItemId>` 两端各一，**吸附点不存绝对坐标**——`resolve_bindings` 按「另一端点方向」动态重算轮廓最近点（贴近 Excalidraw 动态绑定，天然兼容多段线） |
| L2 | 分布基准 / 参考系 | 等距（Gap，相邻空隙）与等心（Centers）**两种都做**，横/纵共 4 按钮；参考系=选区包围盒，首尾不动、中间均分 |
| L3 | 端点删除手势 | ⛔ 原倾向「Alt+拖出」**不符现行 Excalidraw**（现行 Alt 是加顶点、删顶点走点选+Del，而本仓库无顶点选中态）→ 改 **Alt+单击删顶点 / Alt+拖端点延伸**；守卫开放 ≥2 / 闭合 ≥3 |
| L4 | 命令层 | **复用 `EditShapePoints`**（点集替换，绑定变更已内建）加可选 closed 字段，不新增 DeleteVertex/AppendVertex |
| L5 | 流程图新节点形态 | 同源同风格克隆（Excalidraw `isFlowchartNodeElement` 三类，Polyline 不作源）；**按下即提交**、不移植 pending 簇预览 |
| L6 | 同向已有邻居的落位 | ⛔ 原「邻居旁外推」**根除不了重叠**（`find_connected_neighbor` 恒返回同一最近邻居）→ 移植 Excalidraw `placeCluster` 到 core `flowchart::place_node`：主轴恒相对源、交叉轴滑到最近空位成**上下分叉** |
| L7 | elbow 多顶点模型 | ⛔ **不跟随 Excalidraw 的 line/arrow 类型分裂**（`elbowed` 仅 arrow、切 elbow 丢中间点）→ 保持统一 Polyline + `CurveType` 三态 |
| L8 | elbow 加顶点手势 | 双击段插入顶点（`elbow_insert_candidates` 纯函数给候选，须过「视觉不变」+「可拖动」双校验）；**2026-09-25 扩展到两点线**（靶区=bar 段，单击拖 bar / 双击插入同区）——重新推导发现两点线的排除是多余的，插入后走线视觉 no-op |
| L9 | elbow 取向翻转滞回 | **不加**：确定性规则固有行为，先观察验收反馈再定（⛔ 2026-10-02 由 [L22](#elbow-取向稳定化滞回--绑定锚点驱动plan-21-dp-b--24-阶段-c-前置过渡2026-10-02) 推翻落地） |
| L10 | mermaid 额外节点外形 | 解析期**近似收敛**到既有 3 类（`((…))`/`([…])`→Ellipse，其余冷门形→Rectangle，`{…}`→Diamond）——零 `ShapeType` 改动、`.prz` 零迁移；忠实渲染（Stadium/Cylinder/Hexagon）留待验收反馈后再评估 |
| L11 | mermaid 边标签形态 | 给线性对象加 `label: Option<String>`（`#[serde(default)]`，零迁移），**渲染期画在线段中点**，端点重路由自动跟随（零 `.prz` 迁移） |
| L12 | mermaid `()` 语义 | ⛔ 校正：`()` 圆角矩形 → Rectangle、`((…))` 圆 → Ellipse，与 mermaid 文档一致（原实现与文档冲突） |
| L13 | Architect 档语义 | 维持 0.5× 抖动（对齐 Excalidraw roughness 0 会让 Architect/Off 观感重合，要动已交付的四档 UI 文案，不值） |
| L14 | solid 填充顶点抖动 | **跟随 rough.js**（±2 画布px × amp_scale）——⛔ 推翻 [ADR-0005](adr/0005-shape-styler-rough-seeded.md)「填充精确几何」，已补录 ADR 修订 |
| L15 | 箭头是否抖动 | **跟随 Excalidraw**（两翼走 sketch_edge 双线抖动，roughness 封顶 min(1,·)）；preserveVertices 保证翼尖锚定几何端点，绑定接头不受影响——⛔ 更正 stylers 中「Excalidraw 箭头不抖」的错误注释 |
| L16 | `adjustRoughness` 小图衰减 | 与 `Sloppiness::amp_scale` **相乘**，行为可预期 |
| L17 | elbow 倒角字段 | **复用 `Shape.roundness`**（不新增专字段）：同一档位在矩形与 elbow 上观感一致，`.prz` 零迁移 |
| L18 | elbow 倒角半径 | 包围盒**短边比例**（同矩形公式，尺寸自适应），非 Excalidraw 式固定像素；命中走**倒角后**路径（同源纪律优先于命中面积微增） |
| L19 | 相乘叠合模式 | **先不做**：egui 0.36.2 无 per-shape blend（epaint 无 BlendMode、glow 固定预乘 alpha），屏幕实时真 multiply 需 `Shape::Callback` + GL 状态 hack；导出侧需先重写为正向合成。评估已存档，重启可直接沿用 |
| L20 | 两点 elbow 保持 Z 形 | 用户确认实用、保留；多顶点**不**改回「每两顶点独立居中 Z」——那正是已废弃的 plan #19（相邻 bar 不对齐、顶点一多碎乱、锚点漂离走线） |
| L21 | elbow 自动避障路由（原 plan #16 E2） | ⛔ **取消**（2026-09-28）：原拟移植 Excalidraw `elbowArrow.ts` 的 grid + A\* 让连线自动绕开节点，但 #21 的多顶点「顶点锚定 bar」模型已交付——**双击插入顶点 + 拖顶点即手动绕行**，用户可控且无存储代价。A\* 的边际价值覆盖不了成本（core 新增 `elbow.rs` 600–1000 行；单 `elbow_mid_offset` 不够用，需升级为存完整路由结果或「用户固定段列表」派生）。**若将来仍要自动避障**，先确认痛点是"用户不愿手动"而非"手动做不到" |
| L22 | elbow 取向跳变（Δ 关系翻转即 90° 翻转） | **滞回 + 绑定锚点驱动**（2026-10-02 落地，⛔ 推翻 L9）：绑定端取向由锚点所在边法线决定（与 Δ 解耦），自由端滞回 1.3× 稳定带；取向存 `elbow_axis: Option<ElbowAxis>`（旧档 None 推断，零迁移），变更随 `EditShapePoints` 同条 undo。实现要点见上文「elbow 取向稳定化」节 |

<a id="v0-7-0"></a>

## 元素颜色改为基色存储 + 渲染期主题滤镜（2026-11-18）

> 问题：浅色模式画的黑色元素/文字切到深色几乎不可见，反之亦然——元素颜色存的是
> "创作时的显示色"，换主题后不会自适应。方案对齐 Excalidraw：**文档只存基色
> （浅色空间），暗色主题在绘制/导出时套 `invert(93%) hue-rotate(180deg)`**；
> 图片不参与滤镜；导出跟随当前主题。

- **core 新增 `color_space` 模块**（egui-free L1）：`apply_dark_mode_filter` /
  `inverse_dark_mode_filter` / `themed_rgba`、色板数据（`PALETTE_ROWS` / `PICKS`，
  从 binary 色板控件下沉）、`DEFAULT_INK_RGBA`（基色墨 `#111`）、
  `migrate_legacy_scene`。滤镜头文件注明：先 invert 再 hue-rotate 矩阵（修复过
  的逐行点乘版本），逆变换用 3×3 伴随矩阵求逆。
- **渲染边界统一变换**：文字（色 + 背景）、形状（描边 + 填充，`build_shape_visuals`
  新增 `dark` 参数）、墨迹、图表系列色、文字编辑 overlay、徒手实时预览，均按
  `ui.visuals().dark_mode` 套滤镜；删除图表专用的 `lighten_series_for_dark`
  亮度提亮兜底（已被统一滤镜取代）。边标签/坐标轴/Frame/选中框等主题既有的
  chrome 色不动；**Pixmap 全链路不套滤镜**（含灰度/裁剪/透明度）。
- **色板存储语义**：格子预览仍按主题显示滤镜色，但选中写回、hex 输入、选中高亮
  判定全部换成基色——与 Excalidraw 一致（暗色下在 hex 里输入 `#fff` 会渲染成偏暗，
  属该模型固有行为）。「跟随形状」格的底色预览也按主题变换。
- **默认墨色固定基色**：`theme.default_stroke_color(_static)` 删除，`default_stroke`
  初始化/样式面板/侧栏切主题都不再改色；`StrokeStyle::default()` 的白色改为
  `DEFAULT_INK_RGBA`（RPC / headless 新建元素不再落白描边）。
- **导出跟随当前主题**：离屏 `egui::Context` 显式 `set_theme(当前主题)`（此前图表
  轴线/标签在导出时不跟随主题）；不透明导出底色从白改为当前主题画布底色
  （PNG 光栅化 `rasterize_primitives` 改收 `Option<[u8;3]>` 底色、SVG 底色同改、
  旧整场景采样导出的底色与文字/图表采样色也随主题）。
- **旧档一次性迁移**：`.prz` 保存时写 `metadata.color_space = 'base'`；加载时缺该
  键即视为旧档，整档投票判定创作色空间（色板五档/top picks/两种默认墨精确命中
  优先，无命中按"离基色色板 vs 离暗色滤镜色板"的最近距离多数），判为深色创作则
  全部颜色转回基色：精确命中滤镜色的直接映回对应基色（色板保持纯净），自定义 hex
  走逆滤镜（饱和色受正变换 clamp 影响，实测最大偏差 ~10%）。混合主题文档按多数
  处理；迁移不强制写盘，用户保存时才落 base 标记。
- **测试**：core 7 项（滤镜方向/灰度保持/逆变换中间调往返/深色档迁移/浅色档不动）、
  fileio 2 项（旧档无标记迁移 / 新档标记跳过）、色板 1 项、离屏导出端到端 1 项
  （同一基色形状在明暗主题下导出的内部像素分别近黑/近白）；全工作区
  `cargo test --workspace` **458 项全绿**，`cargo fmt --all --check` 与
  `clippy --workspace --all-targets -- -D warnings` 通过。
- **额外冒烟**（headless CLI）：`add_shape`/`add_text` 默认色落基色
  （`[17,17,17]` / `[30,30,30]`）→ `save` → 元数据 `color_space=base` 已确认。
- **已人工复验**（2026-11-25，Feihei）：切主题观察旧档（深色/浅色各一份）颜色自适应
  与观感正常；导出 PNG/SVG 在明暗两套主题下的底色与元素色符合预期。

### T 系列（主题色空间，2026-11-18 拍板）

| # | 问题 | 结论 |
|---|---|---|
| T1 | 颜色存储语义 | **基色存储 + 绘制期滤镜**（Excalidraw 语义），不在切主题时改文档值 |
| T2 | 黑白是否特殊处理 | 不特判：整板统一滤镜，黑白只是极端色自然结果 |
| T3 | 图片 | **不参与滤镜**（用户拍板） |
| T4 | 导出主题 | **跟随当前主题**，不透明底色也用当前主题画布底色 |
| T5 | 旧档处理 | 加载时**一次性智能迁移**（metadata 缺标记 → 投票判色空间 → 转基色），废止 D2 的默认色随主题翻转 |

---

## macOS 跨平台补齐（2026-11-16 ~ 11-25，v0.6.0 之后）

> 一批 7 个 commit，把 macOS 上的快捷键语义、多实例启动、Dock 图标、发布产物形态
> 逐项对齐 Windows / Linux。核心认知：macOS 的「主修饰键」是 ⌘ 而非 Ctrl，
> 且 `.app` bundle 决定了图标、聚焦与 Info.plist 是否生效。

- **快捷键主键语义改为平台主键**（`c9b4e8c`）：`KeyBind.ctrl` 从「Ctrl 字面」改为
  「平台主键」（Win/Linux = Ctrl，macOS = ⌘），匹配走 `egui::Modifiers::command`——
  此前 `⌘Z` / `⌘S` / `⌘C` 等**全部**失效。`DeleteSelected` 补绑 `Backspace`
  （macOS 主删除键，Forward Delete 需 Fn+⌫）。任意 `TextEdit` 持焦时跳过场景快捷键
  派发，避免在弹窗输入框里按 Backspace 误删画布选区。
- **新增 `Quit` / `CloseWindow` 动作**（`a861089`）：`⌘Q` / `⌘W`（Win/Linux `Ctrl+Q` /
  `Ctrl+W`，此前两个组合均未占用）。派发置于 TextEdit 守卫之前，打字时也能退出；
  走 `ViewportCommand::Close` 复用既有「脏文档 → 保存提示」流程，且保存提示已挂起时
  跳过自身，不会绕过提示丢改动。
- **快捷键提示按平台渲染**（`6935d26`）：`KeyBind::display()` 硬编码 `"Ctrl+"`，macOS
  上每条 flash 提示与右键菜单都在教用户按一个无效组合；改为 `display_on(macos)` 分支，
  macOS 输出 `⌘⇧S` 系统符号，其余平台保持 `Ctrl+Shift+S`。`Option` 刻意仍拼作 `Alt`——
  U+2325 在内嵌字体（思源黑体 / 851 / egui 的 Ubuntu、Hack、NotoEmoji、emoji-icon-font）
  里均无字形，会渲染成豆腐块。
- **home 目录解析统一**（`d83715b`）：新增 `paths::preferz_dir()` 单一入口（Windows 优先
  `USERPROFILE`，Unix 优先 `HOME`），`config` / `mcp_serve` / `cli::mcp` 全部改走它。
  修 Git Bash on Windows 下 `HOME=/c/Users/x` 被解析成 `\c\Users\x` 的错盘问题，
  以及两处调用点优先级不一致。
- **子进程启动走 LaunchServices**（`4b562dd`）：`spawn_project_window` /
  `spawn_help_instance` 此前直接 exec `current_exe()`，macOS 上绕过 LaunchServices，
  第二个实例可能没有 Dock 图标、不置前、忽略 bundle 的 Info.plist。新增 `spawn_self()`：
  检测到 `Foo.app/Contents/MacOS/` 就改跑 `open -n -a Foo.app --args …`；
  `target/debug` 下无 bundle 保持直连 exec。`macos_bundle_root()` 为纯路径逻辑，
  布局规则在各平台单测覆盖。
- **`.app` 图标**（`8927592`）：`assets/icon.icns` 由 `assets/icon.svg` 生成（Big Sur
  栅格：1024 画布 / 824 主体 / r=185，`#1a1a1a` 底板上放白色图钉，浅色 Dock 下仍可见）；
  `Info.plist` 声明 `CFBundleIconFile`，`release.yml` 拷入 `Contents/Resources`。
  winit 的 macOS `set_window_icon` 是 no-op，bundle 图标是唯一生效路径。
- **发布产物改为 universal `.app`**（`df69685`）：`lipo` 合并到
  `PReferZ.app/Contents/MacOS/preferz` + 最小 `Info.plist`
  （`.github/macos/Info.plist`，版本号经 PlistBuddy 注入）+ ad-hoc 签名
  （无证书，首次启动仍需 Gatekeeper「仍要打开」）。
- 文档：README 补手工关联 `.prz` 的三平台做法（`789f3b0`）；release notes 模板加入
  中英双语 Gatekeeper 指引与「一个要点一个物理行」规则（`b3b0038`），v0.6.0 note
  按该规则重排（`e975ccd`）。

---

## 触控板手势：捏合缩放 + 双指平移（2026-11-25，`39b2057`）

> 此前只读 `smooth_scroll_delta`，于是捏合完全没反应、双指滚动却在缩放——与所有
> 白板工具的手感相反。

- egui 已把捏合与 `⌘/Ctrl+滚轮` 统一成 `zoom_delta`（乘法倍率），与
  `smooth_scroll_delta` 互斥（同帧不会都非零）。`zoom_delta` 走新增的 core
  `ViewportState::zoom_by_at(factor, screen_pos)`（指针锚定缩放）；触控板滚动改为平移。
- **由设备源决定、不由平台决定**（新增 `scroll.rs` 的 `ScrollIntent` / `scroll_intent()`）：
  `MouseWheelSource::Trackpad` / `Momentum` 平移，`Wheel` / `Unknown` 保持滚轮缩放——
  macOS 接鼠标的用户不受影响，非 macOS 平台行为与之前完全一致。
- `zoom_by_at` 绕过 `zoom_at` 的 ±2 滚轮格钳制（手势倍率远大于 `1.05^2`），
  但共享 min/max 与越界守卫。

---

## 手绘风屏幕空间 LOD + 画布压测骨架（2026-11-25，`73530f5` + `64093a7`）

> 先落压测骨架拿数据，再据数据优化——同时回答「是否该换渲染框架」和「瓶颈在哪」。

- **压测骨架**（`73530f5`，`#[ignore]` 手动跑）：分段计时 `Context::run_ui`（重建 Shape +
  布局 + 剔除）与 `Context::tessellate`（epaint 三角化）。1600×900、全部元素在视口内
  （最坏情况）、10 帧平均。基线（release、本机）：1000 / 5000 / 10000 个手绘风图形
  21.4 / 83.7 / 157.0 ms 每帧，同数量规整风 5.6 / 28.7 / 61.4 ms；三角化占 75–85%，
  `ClippedPrimitive` 恒为 3（**批次不是瓶颈**），手绘风每图形约 346 顶点、规整风 174——
  双笔描边使几何量恰好翻倍。`perf_stress_write_files` 另把场景落成 `target/perf/*.prz`
  供真机手试。
- **LOD**（`64093a7`）：`Sloppiness::for_screen_extent()` 为纯决策（core L1、无 egui 依赖、
  可无头测试），阈值 `ROUGH_LOD_MIN_SCREEN_PX = 24.0`；`build_shape_visuals` 用 `to_screen`
  量真实屏幕尺寸（已含 item scale/rotation 与视口 zoom），低于阈值直接退 `Sloppiness::Off`
  走 `CleanStyler`。`render_scene` 与 Present 两条渲染路径自动同享，无需各自传参。
  复测：2000 元素 41.2 → 9.7 ms（4.2×）、5000 元素 83.7 → 28.7 ms（2.9×）、
  10000 元素 157.0 → 61.8 ms（2.5×），1000 及以下不变（图形仍在 32px 以上，不触发）。
  测试 +3：core 阈值边界（含 `Off` 恒 `Off`）、10% 缩放下与规整风逐字节一致、
  100% 缩放下手绘风未被误伤。
- **与 plan.md 远期项区分**：这是**渲染退化 LOD**；plan.md 的「LOD 缩略图（Phase 5+）」
  是缩略图缓存，仍未评估，两者不是同一件事。

---

## 日志真正落盘（2026-11-25，`3988093`）

- `env_logger` 一直是声明了却从未 `init()` 的依赖——所有 `log::warn!` / `log::error!`
  （图标解码失败、MCP 握手失败、内置帮助加载失败）全部丢弃，用户报障时手上什么都没有。
- 新增 `logging::init()`，在 `-h/-V` 处理后立即调用：默认 `warn` 过滤、可用 `RUST_LOG`
  覆盖。`RUST_LOG` 未设时输出到 `~/.preferz/preferz.log`（release GUI 没有可见 stderr——
  Windows 是 `windows_subsystem = "windows"`，macOS 走 LaunchServices）；设了就保持
  stderr，开发输出仍留在终端。启动时超过 1 MiB 轮转为 `preferz.log.1`。

---

## 内置帮助：英文页同源生成 + 去掉纸张底版（2026-11-25，`4631b46` + `ed0a7a5` + `61a342e`）

- **英文页不再手工维护**（`61a342e`）：生成器此前只产中文页，`assets/help-en.prz` 靠在
  App 里手工重画，已经与中文页漂移。现拆成 `SLOTS`（七张卡片位置，只写一次）+ `ZH` / `EN`
  （文案），`main()` 用同一个 `build_scene()` 同时写两份——加卡片或挪位置一次改两语言。
  中文页输出与上一 commit **逐项一致**（55 个 text item，逐条比对零差异）；英文页实际变化：
  新增 macOS 修饰键说明、触控板手势、退出/关闭三行 + Delete/Backspace，并缩短 MCP 开关
  文案以免越出色块边界。
- **快捷键清单重新生成**（`ed0a7a5`）：帮助页由 `examples/gen_help_doc.rs` 生成而非手绘，
  清单已与 keymap 漂移。补齐「macOS 上 Ctrl 即 Cmd、Alt 即 Option」说明（页面全平台共用
  一份、烘进二进制，无法直接写符号）、双指平移 / 捏合缩放、Backspace 亦可删除、
  Quit / CloseWindow。`assets/help.prz` 为重新生成的产物（item id 来自 `Uuid::new_v4`，
  所以即使只加三行，二进制差异也覆盖整个文件）。
- **去掉纸张底版**（`4631b46`）：帮助页原本垫一块浅色「纸」矩形，保证任意主题下文字可读
  （文本是固定色、不随主题翻转）。主题色空间落地后（§元素颜色改为基色存储 + 渲染期主题
  滤镜）暗色由绘制期滤镜统一翻转，纸底版成为多余——删除 `PAPER_FILL` / `PAPER_STROKE`
  常量与底版矩形，两份 `help*.prz` 重新生成。

---

## 其它修复（2026-11-25）

- **扩展名大小写不敏感**（`2879a54`）：macOS / Windows 文件系统大小写不敏感，`Board.PRZ`
  本就是合法 `.prz`。精确比较要么把它改写成 `Board.prz`（在 Linux 上弄坏路径），要么让
  不同大小写的名字整个跳过后缀逻辑、产出 `Board.PRZ.prz`。导出后缀同修。
- **`repository` 继承到各 crate**（`d585cb8`）：三个子 crate 补 `repository.workspace = true`，
  消除 workspace 未使用键警告。

---

<a id="v0-8-0"></a>

## 依赖大版本升级：egui/eframe 0.37 → 0.38.1 + rusqlite 0.42 → 0.44（2026-12-16）

> 单次 bump、不留兼容写法，**不改用户可见功能**。三步提交：`98585c5`（semver 兼容更新）
> → `b869ac7`（rusqlite）→ `6121f1f`（egui/eframe）。

- **semver 兼容更新**（`98585c5`）：`cargo update` 收掉 90 个传递/直接依赖（uuid 1.29.3、
  serde 1.0.230、serde_json 1.0.157、env_logger 0.11.13 等），全量测试通过。
- **rusqlite 0.42.0 → 0.44.0**（`b869ac7`）：跨 0.43/0.44 —— 0.43 修 3 个 UAF
  （`ChangesetIter::start_strm` / `Connection::column_metadata` / `Filter::in_values`）与
  空 SQL 拒绝；0.44 bundled SQLite 3.54.1 → **3.55.0**、`ToSql` trait 重构、弃用 chrono，
  MSRV 1.89。项目只用基础 API（`Connection::open` / `params!` / `deserialize_read_exact`），
  无自定义 `ToSql`/`FromSql` impl，API 零改动；`bundled` / `serialize` feature 保留，
  `libsqlite3-sys` 0.40 → 0.41。
- **egui/eframe 0.37.0 → 0.38.1**（`6121f1f`）：唯一编译破坏是 `ColorImage` 字段私有化
  （PR #8714）——波及 3 个文件 5 处，全部改为公开 API：`ColorImage { size, source_size, pixels }`
  字面量 → `ColorImage::new` / `from_rgba_unmultiplied`（`mod.rs` 欢迎页 logo 2 处），
  `image.size[..]` / `image.pixels` → `width()` / `height()` / `pixels()`（`mcp_serve.rs`
  截图回包 1 处、`offscreen.rs` 字体图集生产 + 测试代码各 1 处）。其余 0.38 变化（`CollapsingHeader` atoms、
  `Grid`/`Table` 样式、`TextEdit` 像素吸附等）项目未用或仅影响观感。0.38.1 补丁含混合字号
  文本渲染提速（PR #8911）与 wgpu 截图修复（glow 不受影响）。
- **质量门**：`cargo fmt --all --check` 通过、`clippy --workspace --all-targets -D warnings`
  零告警、`cargo test --workspace` 474 项全绿（preferz 170 / core 277 / 其余 27）。
- **已人工复验**（2026-12-16，Feihei `cargo run` 逐项确认，无回归）：GUI 启动/首屏与欢迎页
  logo、思源黑体 + 851 手写体字形与多字号混排渲染、TextEdit 单行垂直居中/像素网格吸附、
  文字密集文档缩放与字号量化手感、MCP `screenshot` 回图、离屏导出（PNG/SVG）与预览、
  `.prz` 打开/保存/内嵌 help 加载。

---

## 多进程同文档防护：先开者持写权 + 后开软只读 + 跟随同步（ADR-0009，2026-12-21）

> 决策见 [`adr/0009-multiprocess-same-document-readonly.md`](adr/0009-multiprocess-same-document-readonly.md)
> （`fbe018e` 落文档）。背景：两个 PReferZ 进程打开同一 `.prz` 时没有任何保护，
> `save_scene` 事务内全量重写后写者静默覆盖先写者，`.prz.autosave` 也被两进程互踩。
> 方案：写权归先开者（OS advisory 锁），后开者**软只读**（本地可编辑、保存被拦）并对
> 磁盘变化跟随同步；headless/MCP 同仲裁；保存前再用磁盘签名兜底。分 T1–T6 实施：
> `b193c63` → `514d043` → `692a85f` → `55eeb95` → `95f772f` → `1910489`。

- **T1 边车锁基础**（`b193c63`）：`preferz-fileio/src/doc_lock.rs` 新增 `DocLock`
  （`std::fs::File::try_lock` 排他 / `try_lock_shared` 共享，零新依赖），锁文件为同目录
  `foo.prz.lock`，**不锁 `.prz` 本体**（Windows `LockFileEx` 是强制锁，跨句柄锁整文件
  可能卡死 SQLite 读写）；锁文件内容只写 `pid` / `since` 用于提示文案，是否持锁只看 OS
  锁本身，**任何代码都不删锁文件**（删锁 = 破坏锁）。Windows 上排他锁会挡住对锁文件的
  读取，`holder` 退化为 `None`，调用方准备通用文案。锁句柄由 App 会话级持有
  （`DocLockState { NoDocument, Writable, ReadOnly{holder}, Unavailable }`）——
  当前保存每次重开连接，挂连接上等于没锁；崩溃由 OS 自动释放，无陈旧锁清理。
- **T2 后开软只读 UI**（`514d043`）：新增 `preferz_app/readonly.rs`——顶部只读横幅
  （文案 +「另存为 / 重新检测」）、打开时一次性提示、`Ctrl+S` 拦截弹窗三选一
  （另存为 / 放弃改动 / 重新检测）；只读期间本地仍可编辑，但写不回原文件。对方释放锁后
  「重新检测」就地升级可写；若只读期间磁盘已变且本地 dirty，先弹升级门控（重新加载 /
  另存为），不得直接保存覆盖对方最后一次写入。`acquire_doc_lock` **先释放旧锁再取新锁**
  （修复同路径重载把自己判成 Busy）。只读窗口的草稿 autosave 写 pid 区分的边车
  `.prz.ro-autosave-<pid>`，`newer_autosave_for` 只认规范 `.autosave`，不认只读草稿
  （两窗口互不踩）。i18n 中英键补齐（英文表无 CJK 单测把关）。
- **T3 跟随同步**（`692a85f`）：只读窗口镜像磁盘——`DiskSig` = mtime + size + SQLite
  文件头 offset 24 的 4 字节 change counter（大端；给 FAT/网络盘 2s mtime 粒度兜底）。
  1s 轮询节流 + 窗口获焦即时补查，`ctx.request_repaint_after` 安排空闲唤醒（空闲窗口不
  出帧则轮询不会发生）；候选签名连续两次一致且间隔 ≥250ms 防抖才触发。后台走独立
  `sync_load_rx` 通道（不占进度条），失败（如 `SQLITE_BUSY`）退避 1s、不破坏当前画面；
  干净窗口自动重载，dirty 弹三选一（重新加载 / 另存为 / 稍后，稍后记住当前签名直到磁盘
  再变）；保留当前视口、选中项按 UUID 过滤保留、清 undo 栈、**保持只读不自动升级**；
  重载基线取触发时签名防止加载期间再变漏更新；拖拽/文本编辑进行中延后到空闲帧应用。
- **T4 只读打开**（`55eeb95`）：`PrzFile::open_read_only` 用
  `SQLITE_OPEN_READ_ONLY | URI | NO_MUTEX`；先探 `items` 表是否已有 `group_id` / `link`
  列，齐备才走只读连接，缺列旧档 / 非 prz 文件退回普通 `open`（仅缺列时才补列写入），
  文件不存在直接报错不建空文件。GUI 加载、跟随重载、GUI MCP open、headless 加载统一走
  只读加载；保存仍走普通连接。连接上再 `save_scene` 被 SQLite 以 readonly 拒绝（单测钉死）。
- **T5 headless / MCP 同仲裁**（`95f772f`）：rpc 层新增 `RpcError { code, message }`，
  失败响应带稳定 `"code"` 字段（普通错误保持旧形状）；`ERR_DOCUMENT_BUSY = "document_busy"`。
  `CliDoc` 打开即取排他写锁并持有到 `new` / 切文档 / 进程退出，被占→只读态（读命令照常
  放行；`save` 写回当前文档或另存为到被占路径返回结构化 busy、不覆盖不改写文件）；另存为
  新路径先取目标锁、成功后才切锁；保存改每次重开连接（去掉常驻 `PrzFile` 字段）。GUI 侧
  `GuiDoc::save_path` 同仲裁（只读窗口写回 busy、另存为先取目标锁、成功后切锁并复位只读
  / 同步态），`GuiDoc::reset` 改调 `reset_canvas`（补上释放写锁）；`acquire_lock_state`
  / `document_busy_error` 抽到 `readonly.rs` 共用。**备注**：会话持锁模型下写者持排他锁
  期间共享锁必不可得，故只读观察者不额外持共享锁，读盘走 `SQLITE_OPEN_READ_ONLY`。
- **T6 保存前磁盘签名兜底**（`1910489`）：写回当前文档前比对 `DiskSig` 与基线（打开 /
  上次保存 / 跟随重载 / autosave 恢复时记录）。GUI `save_file` 命中变化弹 `SaveConflict`
  三选一「覆盖保存 / 另存为 / 放弃并重载」（覆盖绕过校验直接保存；重载取消挂在保存流程上
  的关闭/新建请求；Esc 取消并清 `pending_save_prompt`；其它弹窗打开时隐藏保存提示避免
  叠窗）；保存成功后基线推进到新写入文件。headless `save` 与 GUI MCP `save_path` 命中返回
  结构化 `ERR_DOCUMENT_CHANGED = "document_changed"`（提示重开或另存为）；基线缺失（未知）
  不拦截。兜住锁覆盖不到的路径：git checkout、云同步、绕过锁的外部改写与锁失效。
- **测试**：各阶段新增单测覆盖同进程双句柄互斥/释放再获、共享锁兼容、busy 不破坏
  holder 提示、双窗口只读/升级/门控、跟随同步防抖/失败退避/脏提示 snooze、change
  counter 读取、只读打开拒绝保存与缺列回退、headless 只读 + busy + 另存为切锁、GUI MCP
  锁仲裁、保存冲突弹窗与基线推进、CLI/GuiDoc 外部修改拒写与恢复。
- **质量门**：`cargo fmt --all --check` 通过、`clippy --workspace --all-targets -D warnings`
  零告警、`cargo test --workspace` 全绿（preferz 197 / main 4 / mcp 8 / core 278 /
  fileio 23）。
- **已人工复验**（2026-12-21，Feihei）：双开同一 `.prz`——后开者只读横幅与一次性提示、
  `Ctrl+S` 拦截三选一弹窗、只读编辑后另存为/放弃/升级路径；先开者保存后只读窗口自动刷新
  并保留视口与选中；只读窗口 dirty 时不被静默重载而是弹三选一；先开者退出后「重新检测」
  升级可写；两进程 autosave 互不覆盖；外部改写后保存触发「覆盖保存 / 另存为 / 放弃并重载」
  三选一弹窗行为正确。

---

## 关于对话框 + 更新检查 + 自动保存档位 / 批量导入修复（2026-12-21，`50c83e4`）

- **关于对话框**：新增 `preferz_app/update_check.rs`——手写 semver 风格比较（含预发布后缀、`v` 前缀、两段版本号补齐），零新依赖；「检查更新」走系统 `curl` 拉 GitHub 最新 release 标签，给出已是最新 / 发现新版本（可前往下载）/ 检查失败三态；关于框展示当前版本（`CARGO_PKG_VERSION`）、简介与仓库链接。
- **自动保存间隔**：设置面板从滑块改为固定分钟档位按钮（`AUTOSAVE_INTERVAL_PRESETS_MIN = [1, 10, 30, 60, 120]`，默认 1 分钟）；`normalize_autosave_interval` 把旧配置按最近档位归一；顺带修复滑块改动从未被持久化的问题。
- **批量图片导入**：多文件拖入 / 粘贴共用同一个导入通道，逐张全部导入并在结束时清除进度提示（修复只有第一张成功、进度条残留）。
- 新增/调整 i18n 键（关于对话框、自动保存档位相关，中英齐备）。

## 主菜单 + 右键菜单瘦身 + 右键选中（2026-12-21，`0eab50c` / `d9baa23` / `e4eb9f7`）

- **右键命中语义**（`0eab50c`）：右键先命中测试——命中元素且未完全在选区内时选中它（按组扩展），弹元素菜单；命中空白保留当前选区弹画布菜单（Excalidraw 同款）；键盘菜单键走同一路径；补回归测试。
- **左上角主菜单**（`d9baa23`）：文档 / 应用级操作集中到左上角 ☰ 菜单——新建、打开、保存、另存为、载入图片、导出合并子菜单（PNG/JPG 全部/选中 + 图片到文件夹全部/选中）、Mermaid、演示、设置、关于、退出；主菜单独立于工具栏，工具栏隐藏时仍可用；☰ 图标用 painter 画（字形不在内嵌字体 cmap）；同步更新欢迎页提示。
- **右键菜单分层**：画布右键只剩「粘贴」；元素菜单只放元素操作（删除移到底部，新增创建副本 `Ctrl+D`，调整层级顺序，给剪切/复制/创建副本/编组/解组/删除/链接/裁剪/层级补快捷键提示，「解组」仅在选区含编组项时显示）；修复条件分组之间重复分隔线；粘贴入口统一（优先应用内剪贴板元素，否则系统剪贴板图片）。
- **视图控件挪位**（`e4eb9f7`）：左下缩放 HUD 新增适应画布按钮（`Shift+1`）；取色器开关移入工具栏全局开关；属性面板层级按钮提示补快捷键。

## 文字尺寸模型：字号单一来源 + 自由文本旋转（P0–P2，2026-12-21，`34762b6` / `8008631` / `e6af006`）

> 决策：字号是文字视觉大小的唯一来源（类 Office / Illustrator），文字不允许非等比拉伸；分 P0 键控测量 → P1 自由文本旋转 → P2 `scale` 恒 1。

- **P0 键控测量**（`34762b6`）：`render.rs` 新增 `TextLayoutParams` / `text_layout_params()` / `text_font_id()` / `layout_text()`，测量与渲染共用同一份 galley 参数；`update_text_measured_sizes` 改为 `TextMeasureKey` 键控缓存（内容哈希 + 量化屏幕字号 + 字体族 + 换行宽 + 自由文本 base 除数），每帧对比、`measured_size.is_none()` 强制重测——修掉属性面板改字号/字体后边框停在创建尺寸的根因（`apply_continuous` 走 `preview_applied`，`SetTextStyle` 首次 redo 被跳过，旧的手动清缓存永不触发）；Present 模式在 fit 改变 zoom 后补测量。
- **P1 自由文本旋转**（`8008631`）：`draw_text_item` 改用 `TextShape::with_angle(transform.rotation)`（枢轴=局部原点 `transform.pos`，与 core `local_to_canvas` 同手性）；背景色块随旋转；绑定文本角度恒 0；旋转手柄对自由文本开放（`should_show_rotate` 扩为 Pixmap + 自由文本）。已知限制：旋转自由文本的编辑覆盖层仍轴对齐。
- **P2 字号单一尺寸源**（`e6af006`）：core `Item::normalize_text_transform()`（旧档 `font_size *= |scale.x|` 烘焙、scale→(1,1)、清 flip，幂等）+ `TEXT_FONT_SIZE_MIN/MAX = 6/200`；`TransformItem` 对 Text 只应用 pos + 旋转、`FlipItems` 跳过 Text；加载 `.prz` 时跑迁移；拖动自由文本手柄改 `font_size`（对角投影等比、锚点角保持、每帧从起始态重算），提交 `MultiCommand(SetTextStyle + TransformItem)` 一条 undo + `FlashFontSize` 提示；Ctrl 自由缩放对文字无效；`text_layout_params` 去掉 scale 因子。
- 测试：键控重测（边框跟字号 / 绑定文本重排）、旋转角度与手性、旋转手柄可见性、归一化幂等与 undo 对称、旧档迁移、拖动改字号锚点不动与单条 undo。

## 旋转易用性 + 缩放光标修复（2026-12-21，`b7282d0` / `0ba60c0`）

- **Ctrl 吸附 45° + 双击复位**（`b7282d0`）：`apply_rotate_drag(snap_45)` 按住 Ctrl 时最终角度吸附 `FRAC_PI_4` 的整数倍、包围盒中心保持不动；双击旋转手柄调 `reset_rotation_at_handle` 绕当前中心归 0，一条 `TransformItem` undo，并消费双击不再触发下层双击动作（仅单选，`TransformHandles::hit_test` 命中）；`update_drag_preview` 修饰键参数改名 `modifier_ctrl` / `modifier_shift`。
- **缩放光标方向**（`0ba60c0`）：原先角点标签到光标的方向映射写反（两条对角线镜像）；改为按悬停角点与对角的屏幕空间对角线选 `ResizeNorthWest` / `ResizeNorthEast`（旋转元素也正确）；裁剪模式不再更新隐藏手柄的 hover，由裁剪角点自己的对角线光标负责。
- 测试：40° 自由 / 45° 吸附 / -30°→-45° 且中心不动、双击复位保持中心并可 undo、轴对齐与旋转 90° 的角点光标、裁剪四角光标。

## 工具栏图标统一 + 内置帮助扩充（2026-12-21 ~ 12-22，`c41c169` / `e21f691` / `88fcdbc`）

- **图标与按钮统一**（`c41c169`）：全部工具图标（含取色器）用 painter 画在共享 24×24 网格、1.5px 线宽；取色器移入绘制工具组并带选中填充与快捷键角标；主菜单、工具、取色器、开关、帮助按钮统一 28px；工具栏行间距收敛为单一 2px gap。
- **帮助文档同步**（`e21f691`）：修正失效指引——不存在的「文件」菜单改为「左上角菜单」、右键菜单不再列全部功能、MCP 接管需确认；重新生成中英 `assets/help.prz` / `help-en.prz`。
- **帮助扩充**（`88fcdbc`）：版位 7 卡扩为 9 卡（2×4 + 全宽 CLI·MCP 卡），新增「主菜单 · 关于」「多窗口 · 只读」两张卡，补旋转吸附/双击复位、文字缩放手柄语义、左下取景框按钮、`P/7` 徒手画、Ctrl+Shift+P 右键菜单键；标题右侧写入 `v{CARGO_PKG_VERSION}`（**bump 版本后需重跑 `gen_help_doc` 才能同步版本号**）；修掉英文版 banner 首行溢出警示框。
- 质量门：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -D warnings`、`cargo test --workspace` 全绿。

## 超链接支持本地文件 / 文件夹（issue #1，2026-12-22，`793d7a8`）

> 安全策略 B（2026-12-22 拍板）：普通本地文件/目录直接交系统默认程序打开；
> 高危可执行/脚本/快捷方式/安装包后缀硬拒；UNC/远程 host 路径拦截。
> 仓库 GitHub issue Feihei/PReferZ#1（Windows 路径与 `file:///` 均报无效）。

- **分类扩展**（core `item.rs`）：`LinkTarget` 新增 `LocalPath(PathBuf)` / `Blocked`；本地任意存在的文件或目录（绝对/相对路径，相对按当前 `.prz` 目录解析）→ `LocalPath`；`.prz` 保留应用内新窗口且扩展名大小写不敏感（`.PRZ` 亦可）；新增 `file://` URI 解析（`file:///…`、`file://localhost/…`，`%XX` UTF-8 解码；Windows 仅认 `/X:/…` 盘符，Unix 要求 `/…`）；`sanitize_link` 去首尾空白及成对双引号（Windows「复制为路径」产物）。
- **安全拦截（策略 B）**：高危后缀表（Windows 可执行/脚本/快捷方式/安装包/管理单元、macOS 应用包/脚本/安装包、Linux 脚本/desktop/包、jar/jnlp）命中 → `Blocked`（仅检查已存在目标；`.prz` 文件不受限；目录同样按后缀判）；Windows UNC / `\\?\UNC` / `\\.\` 设备路径与带非本机 host 的 `file://` → `Blocked`；其它协议注入（`javascript:` / `data:` 等）仍 `Invalid`。
- **打开与 UI**：`open_item_link` 新增 `LinkTarget::LocalPath`（复用系统 opener：Windows `explorer.exe` / macOS `open` / Linux `xdg-open`，参数直传不经 shell）与 `Blocked` 分支；新增 `FlashLinkOpened` / `FlashLinkBlocked` 中英 flash；属性面板链接节新增「选择文件… / 选择文件夹…」按钮（复用 `rfd`），选定后以绝对路径提交一条 `SetLink` undo；`LinkPlaceholder` 与内置帮助文案同步（重生成中英 `help.prz` / `help-en.prz`，82 items）。
- **测试**：core 链接单测更新 + 新增共 6 项（本地文件/目录/相对路径/尾斜杠目录/带引号路径/大写 `.PRZ`、危险后缀与远程 host/UNC 拦截、`file://` 本机两种形式与百分号解码、非法转义与缺失目标、协议注入拒绝）；质量门 `cargo fmt --all --check` / `clippy --workspace --all-targets -D warnings` / `cargo test --workspace` 全绿。
- **待人工复验**：GUI 内点击链接 badge 打开本地文件夹 / jpg（含带引号路径与 `file:///`）、「选择文件… / 选择文件夹…」按钮、`Blocked` 提示文案、帮助页卡片行宽观感。

<a id="v0-9-0"></a>

## 图片格式 / 保存与渲染性能批次（2026-12-23，`99ba2bd`）

> 需求来源：粘贴 10MB 级 PNG 后保存慢、拖动画布卡；并评估图片格式、新增「粘贴为」（Ctrl+Alt+C）。
> 决策点 F1–F7 见 [决策点与根因归档（F / CB / G 批次）](#archive-fcbg)。

- **F-A 保存去重复写**：`preferz-fileio` 新增 `save_scene_shared`（`Arc<Vec<u8>>` 图片字节不拷贝）；`PrzFile::save_scene` 保留原签名委托；仅当本次保存确实删除了孤儿/全部 sqlar 条目时才 `VACUUM`（去掉每次保存的整库重写）；GUI `image_data_cache` 改为共享 `ImageBytesStore`（`Arc<Mutex<HashMap<u64, Arc<Vec<u8>>>>>`）+ `dirty_images`，普通保存只发送脏图片字节（另存为/autosave 仍全量）；`pending_saved_images` 保存成功后才清脏（保存途中新增的保留）。
- **F-B 拖拽卡顿治理**：`display_texture_handle` / `downsample_rgba`（面积平均）将超过 `MAX_DISPLAY_TEXTURE_DIM = 2048` 的显示纹理降采样为预览纹理；`rgba_pixel_cache` 仍存全尺寸供导出/取色/灰度，离屏导出与 SVG 仍用全尺寸像素；打开/跟随重载的图片解码移入后台线程（`LoadOutcome.decoded`），`install_loaded_assets` 优先消费预解码结果（MCP 同步路径回退 UI 线程解码）。
- **F-C 粘贴为格式**：`Action::PasteAs`（`Ctrl+Alt+C`，keymap 默认绑定与两语文案），`paste_from_clipboard_as(ctx, format)` 按目标格式重编码剪贴板 RGBA（PNG 无损 / JPG q90 白底合成 / WebP 无损）；小窗三选格式并记忆上次选择（会话内高亮）；画布右键菜单加「粘贴为」入口。默认 Ctrl+V 仍为 PNG。
- **F-D 画布内批量转换**：右键菜单选中 ≥1 个 Pixmap 出现「转换格式」子菜单（PNG/JPG/WebP 无损）；后台线程重编码（已是目标格式跳过，避免重复有损编码），完成后以 `ReplacePixmapBytes`（`pixmap_convert.rs`）经 `push_cmd` 入 undo 栈（批量 `MultiCommand`，undo/redo 直接换回旧/新字节；undo/redo 时把全部 Pixmap 标脏保证保存一致）；不重建纹理/像素缓存。
- **F-E 导出菜单收敛（F6/F7）**：主菜单导出只留两项——「导出当前选择…」（无选中=整画布，开 `Ctrl+Shift+E` 对话框）与「导出选中图片到目录…」（无选中=全部图片）；移除 PNG/JPG (All/Selection) 与「全部图片…/仅选中图片…」旧项。对话框：PNG / JPG（透明底勾选时禁用）/ WebP 无损 / SVG（保留按钮）/ 复制到剪贴板；透明底/2x 缩放保留。目录导出新增格式小窗：PNG / JPG / WebP / **原格式**（按 `image_data_cache` 存储字节原样写出，扩展名 `image::guess_format` 推断，推断不出回退 PNG 重编码）；JPG 透明像素白底合成。新增/清理 i18n 键（`ExportSelectionMenu`、`ExportImagesMenu`、`ExportToJpg`、`ExportToWebP`、`ExportFormatOriginal`、`ExportImages*`、`PasteAsDialogTitle`、`MenuConvertFormat`、`FlashConverting`/`FlashConvertedImages`/`FlashNothingToConvert`/`FlashConvertFailed` 等）；`ExportFormat` 枚举扩为 Png/Jpeg/WebP；移除旧的 `export_scene_to_file` 逐像素简化导出与 `start_export*` 直出菜单路径。
- **测试**：新增导出编码三格式解码/格式探测、目录原格式原样写出、单位统一色降采样/面积平均、`ReplacePixmapBytes` redo/undo 换字节等单测；质量门 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -D warnings` / `cargo test --workspace` 全绿。
- **已人工复验**（2026-12-24，Feihei）：多张大图保存耗时前后对比、拖动/缩放帧率、`Ctrl+Alt+C` 三格式粘贴后文件大小与右键「粘贴为」、右键「转换格式」+ undo/重做 + 保存重开一致性、导出两项（有/无选中、PNG/JPG/WebP/SVG/复制到剪贴板、目录四格式含原格式、对话框四按钮与透明底 JPG 禁用）。

### 导出菜单扁平化 + 目录导出范围（2026-12-23，`5c35e50`）

- 主菜单导出区不再折叠子菜单，直接两条：`Export Selection As...`（`导出当前选择为…`，无选中=整画布，开 Ctrl+Shift+E 对话框）与 `Export Images to Folder...`（`导出图片到目录…`）；移除 `MenuExport` i18n 键。
- 目录导出小窗新增范围三选：全部图片 / 选中图片 / **视口内图片**（`ExportScope::{All,Selection,View}`；View = Pixmap 包围盒与当前视口可见画布矩形相交，含部分可见）；菜单打开时默认有选中=选中、无选中=全部。`in_export_scope` 纯函数 + 单测 1 项。
- 澄清：合成图导出（Ctrl+Shift+E 对话框）固定 `EXPORT_SCALE = 2.0`（输出像素 = 画布尺寸 × 2，Excalidraw 同款 @2x，对话框尺寸行同时显示原尺寸与导出尺寸）；目录导出按原图分辨率（无 2x）。质量门 fmt / clippy / test 全绿。

### 导出倍率选项 + 选项按钮样式统一（2026-12-23，`26354a2`）

- 合成图导出对话框新增倍率四选 **1× / 1.5× / 2× / 3×**（默认 2×，会话内记忆，`ExportDialogState.scale`）；尺寸信息行与光栅化按所选倍率计算（SVG 仍 1:1）。新增 `ExportScaleLabel`（倍率/Scale）。
- 导出对话框内的选项控件统一为 `selectable_label` 按钮样式：倍率、透明背景开关（原 checkbox）以及目录导出弹窗的范围/格式（原 radio）；与属性栏/设置面板的选项按钮观感一致。
- 质量门 fmt / clippy / test 全绿。

## 保存丢图 P0 与剪贴板粘贴修复（2026-12-24，`57d05b5`、`0e844de`）

> 根因证据与决策点（CB1–CB4、G1 四环链路）见 [决策点与根因归档（F / CB / G 批次）](#archive-fcbg)（原规划文档 `6fffdef` 先行入库）。**已人工复验**（2026-12-24，Feihei）：G1 手测 + CB-B 7 项 + 首次 `Win+V` 延迟渲染跟进（`1d09d88`）全部通过。

- **G1（`57d05b5`，P0 普通保存丢图/错图）**：`install_loaded_assets` 不再为加载项重分配递增运行时 `texture_id`（原实现与 `99ba2bd` dirty-only 增量保存叠加时，重映射后的 id 与磁盘 `sqlar.name` 错位，导致原图行被当孤儿删除或撞号张冠李戴），改为**保留磁盘 `texture_id`（即 `sqlar.name` 键）**、只把 `next_texture_id` 水位线推进到已用最大值之后；同一 `texture_id` 的副本只解码上传一次、共享缓存（顺带消除 G2 在加载时的副本拆分）。抽 `collect_save_images` 纯函数。回归测试覆盖：跳号 `1,3` + 水位线冲突 + 副本共享装载、「打开→只移动图形普通增量保存→重开」字节一致与无孤儿、同会话后续导入新图再增量保存新旧图完好。
- **CB1 内部缓冲 vs 系统剪贴板仲裁**：新增零依赖 `clipboard_token.rs`（Windows FFI `GetClipboardSequenceNumber`）；`copy_selected` 在写系统剪贴板之后记录序号 `clipboard_token_at_copy`。粘贴时序号未变 → 内部缓冲优先；序号已变（外部复制过）→ 系统剪贴板优先，系统无可粘贴内容再回退内部缓冲。不支持序号的平台降级为 `WindowFocused(false)` 清空内部缓冲。右键菜单「粘贴」与 `Ctrl+V` 同一入口同一仲裁。
- **CB3 `Ctrl+V` 触发统一**：`keymap::paste_trigger_from_events` 按下沿三态归一（`Event::Paste(text)` / `Event::PasteImage(img)` / 带精确 `modifiers` 的 `Key(V, press)`），外加**释放沿兜底**——源码核实 `egui-winit 0.38` 在剪贴板既无非空文本又无可读位图（`CF_HDROP` 文件列表 / 空剪贴板 / `CF_DIB`）时 `is_paste_command` 分支**按下沿一个事件都不发只 `return`**，仅靠按下沿收不到文件列表。用 `press_consumed` 跨帧标记吞掉已触发手势的释放沿与按住 repeat，保证不双粘；兼容旧 `config.json` 里 `Paste` 残留的 `on_release: true`。`pressed_bind` 改用 `Event::Key` 自带 `modifiers`（修同帧先松 Ctrl 后松 C/V 竞态），Copy/Cut 仍为释放沿。
- **CB2 系统剪贴板格式扩展**：按 ① 文件列表（`clipboard.get().file_list()` 过滤图片扩展名 → `pending_import` 逆序入队保持正序后台导入）→ ② 文本（两列数值维持图表浮层；非空普通文本在鼠标处生成默认风格自由 `Text` item，一条 undo，自动转 `\r\n`、去末尾换行、选中并标脏）→ ③ 位图（默认 PNG 后台编码；`PasteImage` 事件自带像素经 `to_srgba_unmultiplied` 直接入编码管线不重复读剪贴板）。两空且内部回退也失败时弹新文案 `FlashNoClipboardContent`（中英双语）。`Ctrl+Alt+C`「粘贴为」保持原语义不变。
- **测试与门禁**：新增 keymap 三态/防双粘/事件 modifiers 测试、token 优先级纯函数测试、内部优先/系统优先/系统空回退/纯文本便签 undo 测试；`cargo fmt --all --check`、`clippy -D warnings`、`cargo test --workspace` 全绿。
- **CB4（复制单图按 crop/flip 裁出所见像素）**：仍为可选项未做，独立 commit 候选。
- **CB 跟进：`Win+V` 首次粘贴延迟渲染漏判（`1d09d88`）**：真机复验其余项均通过，仅「画布内复制后第一次 `Win+V` 选图片仍粘原画布元素，外部复制后及后续全部正常」。根因：`GetClipboardSequenceNumber` 对延迟渲染剪贴板在数据实际渲染前不递增（微软官方文档 Remarks），`Win+V` 历史面板选条回写即延迟渲染，导致按下/释放粘贴时序号仍等于内部复制时序号，内部缓冲先赢且不再读取系统剪贴板（不触发渲染），后续外部普通复制递增序号后即恢复。修复：`clipboard_token.rs` 变更令牌改为 `(seq, WM_CLIPBOARDUPDATE 累计次数)`，用本线程 `HWND_MESSAGE`（`"Static"` 系统预定义类）+ `AddClipboardFormatListener` 在每次采样时 `PeekMessageW` 同步排空计数——延迟渲染在 `SetClipboardData(NULL)` 瞬间即广播该消息，无需后台线程、无跨线程自写竞态；2026-12-24 复验通过。

## G2–G8 代码审计问题批修（2026-12-24，`40f4393`、`d10048f`、`da4c434`/`19cfb54`、`d006faa`、`a4edb6e`）

> 按 G 批次既定顺序与提交边界逐批实现，每步独立代码 commit、文档最后单独提交；未 push。
> G6 的 ICC 色彩配置部分因需新增 `qcms` 依赖未经拍板而暂缓（广色域偏色/吸色差为已知风险）。

- **G-IMG-1（`40f4393`）**：`rgba_pixel_cache` 改 `Arc<Vec<u8>>` 共享、单图复制借用像素写系统剪贴板；取色器改 `pixmap_sample_pixel` 按渲染 mesh UV 公式采样 crop 子区（修正裁剪后取色偏移），flip 由 `local_to_canvas` 逆变换自然覆盖，补 crop 与 flip/rotation 组合单测。
- **G-IMG-2（`d10048f`）**：新增 `lod.rs` 大图显示纹理 LOD——预览纹理（≤2048）保留在 `texture_cache` 不动，高清纹理单独管理；放大超预览需求 1.25× 触发 150ms 防抖 + 后台 Triangle 重采样（并发 ≤2、每帧上传 ≤1 张、封顶原图与 4096），缩小回预览 1.15× 内切回预览，384MB 显存预算 LRU 淘汰；灰度纹理改 `grayscale_preview_rgba` 先降采样到预览尺寸再算 BT.601。
- **G6 EXIF（`da4c434` + lint 补修 `19cfb54`）**：本地文件图片导入（GUI 后台导入、GUI MCP、CLI）统一走 `orient_and_reencode_for_storage`：非默认 EXIF 方向转正像素并按原格式重编码剥离 EXIF 标记（JPEG q95），默认方向原字节不动；存盘字节即正立朝向。补手工构造 EXIF APP1 方向 6 的 JPEG 测试。注：`19cfb54` 单独修了 `da4c434` 提交时因管道未开 `pipefail` 漏拦的一处 clippy 文档缩进告警，后续门禁已全部加 `pipefail`。
- **G7 Undo 上限（`d006faa`）**：`UndoStack` 默认上限 100 条 + 512MB 字节预算；新增 `Command::memory_weight()`（`MultiCommand` 求和、`ReplacePixmapBytes` 计新旧字节），历史超限时淘汰最老记录但始终保留最新一条可撤销。
- **G8 边角与文档（`a4edb6e`）**：提交后 `VACUUM` 失败降级 `log::warn!` 不再误报保存失败；`live_textures` 改 `HashSet`；同步 `prz.rs` 注释、README 中英文导出菜单文案与 AGENTS.md `PrzFile::open()`。
- **测试与门禁**：新增 crop/flip 取色、LOD 尺寸与迟滞、灰度预览尺寸与 BT.601、EXIF 方向 6 与剥离验证、Undo 条数/字节预算淘汰共 10+ 项单测；每批均非沙箱跑 `cargo fmt --all --check` / `clippy -D warnings` / `cargo test --workspace` 全绿。G-V 人工复验 5 项已于 2026-12-25 真机确认全部通过。

## 图片侧栏格式入口、右键「重置图片」与转换重入防护（2026-12-25，`b7aea2d`、`1a2f952`、`577b610`）

> 用户 G-V 复验通过后拍板的三项改动：①侧栏「格式文本 + 三按钮」；②右键**单个「重置图片」菜单项**，恢复所有能恢复的属性；③转换重入隐患单独 `fix` 先修。规划 commit `99c1877`，G-V 复验清账 `7d7e6a3`。未 push。

- **转换重入防护（`b7aea2d` `fix(convert)`）**：修连续触发格式转换覆盖 `bg_ops.convert_rx` 导致前批后台结果被丢弃、`pending` 计数多增减不回来而进度条常驻的缺陷。`BackgroundOps::start_convert` 改为返回 `bool` 并在 `convert_in_progress()`（`convert_rx.is_some()`）时拒绝重入且不增 `pending`；`start_convert_selected` 进行中触发弹新 Flash `FlashConvertInProgress`（中英），右键「转换格式」三个子项在转换进行中禁用。单测覆盖「第一轮受理 → 第二轮被拒且 pending 不变 → 第一轮结果完好收货并收尾归零」真实后台闭环。
- **侧栏格式与转换入口（`1a2f952` `feat(props)`）**：`render_pixmap_props`（纯图片选区显示，遵循属性级交集）末尾新增当前存储格式与转换按钮。格式用 `image::guess_format` 读存储字节 magic header（不用 `filename` 后缀，因转换后 `filename` 不更新），按 `texture_id` 去重计数：单格式显示 `格式：PNG`，混合格式显示 `格式：不一致` 并在下一行弱色小字列出 `PNG×3 · JPG×2`。下方 `[PNG] [JPG] [WebP]` 三按钮直接调现有后台转换管线（同格式自动跳过）；单选且已是该格式时对应按钮置灰，多选全启用；转换进行中全部置灰。
- **右键「重置图片」（`577b610` `feat(pixmap)`）**：选中含 ≥1 张图片时显示（`🔄` 走单色 emoji 字体，与右键现有图标一致），无可重置属性时禁用并附 hover 范围说明（`TooltipResetImageHint`）。恢复全部可无损恢复的属性：`crop → None` 恢复完整原图、`flip_h/v → false`、`rotation → 0`、`opacity → 1.0`、`grayscale → false`；**显示尺寸 `scale` 与存储字节编码格式不动**（避免恢复 1:1 像素大图爆屏，且已重编码字节无法无损还原）。core 新增纯函数 `Item::reset_pixmap_transform`（复用 `transform_after_crop(整图)` 反推未裁剪等效缩放，以**重置前可见区域 quad 中心**在画布上的位置为锚点使中心不跑位）与 `Item::pixmap_needs_reset`；App 侧逐张生成 `CropItems` + 必要的 `SetPixmapProps` 打包成一条 `MultiCommand`，一次 Ctrl+Z 全量回滚；若被重置图正处于 `crop_mode` 自动退出裁剪模式防旧裁剪框误应用。
- **测试与门禁**：新增重入闭环、格式 magic 识别与去重计数、重置几何中心/等比/幂等/精确范围、组合命令 `Session` push → 一步 undo → 一步 redo 往返共 7 项测试；每步独立非沙箱 `cargo fmt --all --check` / `clippy -D warnings` / `cargo test --workspace`（573 passed, 0 failed）全绿。**P-V 人工复验 5 项已于 2026-12-25 由用户真机全部确认通过**（侧栏格式显示与单选/多选转换及 undo、转换重入防护、右键重置全属性与中心不跑位及一步 undo、裁剪模式中重置正确退出覆盖层）；按惯例本批次章节已从 `plan.md` 清空。

## 单图复制到系统剪贴板按所见 crop/flip 裁剪（CB4 / CB-C，2026-12-25，`936b559`）

> 用户拍板做 CB4、G6-ICC 先不做（G6-ICC 风险记录见 [决策点与根因归档](#archive-fcbg)）。规划 commit `64667e4`，代码 commit `936b559`。未 push。

- **所见像素提取（`actions.rs` 纯函数 `visible_pixmap_rgba`）**：`copy_pixmap_to_system_clipboard` 由原先「未裁剪、未翻转的整图原始 RGBA」改为按当前 `crop` 的 UV 子区 `[u_min,u_max]×[v_min,v_max]`（与 `render.rs` mesh UV 及 `pixmap_sample_pixel` 同公式，`round` 到像素整数边界，越界/退化空区回退整图防 0 尺寸剪贴板）裁出，并按 `flip_h`/`flip_v` 对行/列做镜像后再 `arboard::set_image`。未裁剪（或裁区即整图）且无翻转时返回 `Cow::Borrowed` 零拷贝借用 `rgba_pixel_cache`。
- **明确不烘焙的属性**：`rotation` / `grayscale` / `opacity` 不写入剪贴板位图（剪贴板是位图非画布快照）。应用内 `Ctrl+V` 因 CB1 剪贴板令牌未变仍优先走内部缓冲 `clipboard_items`，完整保留原图全部 crop/flip/旋转/透明度/灰度属性；CB4 位图只在粘到外部应用或剪贴板历史回写时体现。
- **测试与门禁**：新增零拷贝 Borrowed（含整图 crop 与退化回退）与 4 种翻转组合精确源像素断言 + 画布 AABB 经 `local_to_canvas().inverse()` + `pixmap_sample_pixel` 逐像素交叉验证共 2 项测试；非沙箱 `cargo fmt --all --check` / `clippy -D warnings` / `cargo test --workspace`（575 passed, 0 failed）全绿。**人工复验 CB-C-V 3 项已于 2026-12-25 由用户真机全部确认通过**（裁剪+翻转后外部粘贴只含可见区且方向一致、未裁剪无翻转复制正常、画布内立即 Ctrl+V 仍走内部缓冲保留完整属性）；CB-C 条目已从 `plan.md` 清空，至此 CB1–CB4 全部闭环。

## v0.9.0 冲刺批次：看图体验包（E3 全屏/纯净视图、E4 画布底色/棋盘格、E5 吸色复制 HEX、E2-Lite 画布锁）

> 2026-12-25 用户拍板路线 A：本版做 E3 + E4 + E5 + E2-Lite 画布锁后发 `v0.9.0`；E7 对齐参考线发版后单独立项；E2-Full 逐项锁本期不做。规划 commit `221119e`。各步独立非沙箱门禁（`fmt --check` / `clippy -D warnings` / `test --workspace`）全绿。未 push。

- **取色浮层 i18n 修复（`fee9513` `fix(i18n)`）**：`settings.rs` 取色浮层硬编码 `位置: (...)` 改为 `T::ColorPickerPos`（EN `"Position"` / ZH `"位置"`），消除英文界面弹中文。
- **E3 全屏与纯净视图（`dc4a569` `feat(view)`）**：新增 `Action::ToggleFullscreen`（`F11`，在文本编辑守卫前处理，输入时也能切全屏，`ViewportCommand::Fullscreen`）与 `Action::TogglePureView`（`Tab`，空闲裸键无冲突）。`pure_view` 会话态开启时隐藏主菜单、工具栏、属性栏、HUD、Debug 面板；进入时复位 `zoom_hud_focused`（防跳过 `render_hud` 导致快捷键死锁）并关闭右键菜单/设置窗；独立 `render_pure_view_hint` 在进入前 3 秒及鼠标移到底部中央时显示退出提示（i18n `PureViewExitHint`）。`Esc` 在文本编辑守卫之后优先只退出纯净视图（不连锁退全屏/清选区）。
- **E4 自定义画布底色与透明棋盘格（`1210a0b` `feat(canvas)`）**：`UserConfig` 新增 `canvas_bg_custom: Option<[u8;3]>` 与 `canvas_checkerboard: bool`（`#[serde(default)]` 全局 `config.json` 持久化，`persist_config` 同步）。`theme.effective_canvas_bg` 优先级纯函数 + 画布绘制处接入（保留 `bg_alpha` 线性叠加；棋盘格用 16×16 `Repeat` 纹理单 quad UV 平铺 12px 格宽，1 次 draw call 不开数千矩形形参）。设置面板「窗口」区新增底色预设（跟随主题 / `#808080` / `#2D2D30` / `#FFFFFF` / 自定义取色按钮）与棋盘格 Checkbox。**仅作用编辑画布**：`present.rs` 与导出预览/导出背景保持 `theme.canvas_bg` 原规则不动。
- **E5 吸色自动复制 HEX 与防误粘（`0d18ae3` `feat(picker)`）**：`pick_color_at` 采样成功后写 `#RRGGBB`（大写）文本到系统剪贴板（`arboard set().text`），写成功且取得令牌时记录 `last_copied_color_hex: (String, ClipboardToken)` 并 Flash「已复制色值 #RRGGBB」。`paste_system_text`（同时覆盖 `Event::Paste` 预读与 `ReadClipboard` 重读两条文本入口）在纯函数 `should_ignore_just_copied_color_text`（trim + 忽略大小写匹配且当前令牌 == 记录令牌且令牌非 None）命中时返回 `false` 不生成文本便签，自然走 `paste_with_order` 既有内部缓冲回退/标准提示；外部再复制（令牌变）后即使同 hex 也正常粘文本。
- **E2-Lite 画布级防误触锁（`1b6314e` `feat(lock)`）**：`canvas_locked` 会话态布尔（不写 `.prz`/config、不进 undo、不 `mark_dirty`；新建/打开文档自动复位）。开启前置守卫 `canvas_lock_can_engage`（文字编辑或裁剪中拒绝并提示，不丢未确认内容）；开启时清空选区、切回 `Tool::Select`、关闭右键菜单/设置窗/取色器。开关入口：`Action::ToggleCanvasLock`（默认 `Ctrl+Shift+L`）+ HUD 左下胶囊 painter 手绘锁按钮（锁钩开/闭区别状态，锁定时琥珀色高亮）+ 主菜单置顶项。锁定时：①`handle_shortcuts` 早退到 `handle_canvas_locked_shortcuts`，由纯函数白名单 `canvas_lock_allows_action` 只放行全屏/纯净视图/Present/缩放适应/`T`/`N`/纯复制；Delete/Paste/Undo/Redo/工具切换给一次性 Flash 提示；Esc 在无菜单/弹窗可关时直接解锁画布；②CentralPanel 鼠标交互 `if self.canvas_locked { ... } else { ... }` 互斥接管：左键（点在图与空白一致）拖拽只 `pan_by_screen_egui` 平移视图、跳过双击编辑/手柄 hover/`begin_drag`（`drag.rs` 内另加防御守卫）/`end_drag`，中键与滚轮缩放照常；右键菜单只画「解锁画布/适应全图」；主菜单只画精简只读项（屏蔽导入/新建/设置改画框比例入口）；`pending_import` 消费队列锁定时拦截导入图片防拖图绕过。
- **测试与门禁**：新增 i18n 无 CJK 检查自动覆盖新键，以及默认键位命中与修饰严格匹配、`set_pure_view`/`toggle_fullscreen` 状态与命令、`effective_canvas_bg` 与 `UserConfig` 兼容反序列化/roundtrip、E5 色值令牌守卫边界、画布锁白名单与状态机不进 undo 共 6 项新测试（其中 E3 测试修正了 egui 0.38 `ViewportCommand` 位于 `viewport_output` 及 `textures_delta` 须 clear 的测试夹具写法）；累计 **581 passed / 0 failed**。**人工复验 V-BATCH-V 11 项已于 2026-12-25 由用户真机全部确认通过**；v0.9.0 批次条目已从 `plan.md` 清账。内置中英文帮助文档生成器同步补齐 `F11` / `Tab` / `Ctrl+Shift+L` 与吸色自动复制 HEX 说明，版本标签随 `0.9.0` bump 重生成。

<a id="v0-10-0"></a>

## MCP 协议合规修复 M1：-32022 data、未知工具 -32602、现代 _meta 校验（2026-12-29，`5f1a028`）

> 复审对照 MCP 2026-07-28 官方 schema/分节规范立稿：`c31fd9c`（新增 `specs/mcp-protocol.md` 契约 + plan §M 批次）；本批为 M 批次第一项，代码仅动 `preferz-core/src/rpc/mcp.rs` 与 `tests/mcp.rs`。未 push。

- **M1a `-32022` 带 `error.data`**：版本不匹配的响应由仅 code/message 改为 `error.data = {supported: ["2026-07-28"], requested: "<客户端版本>"}`（schema 必填；客户端据此选版本重试），新增 `error_response_with_data` 辅助。
- **M1b 未知工具回协议错误 `-32602`**：`tools_call` 先按 `tools()` 表校验 `name`，未声明的工具（含未暴露的内部命令 `version`/`ping`/`select_all`/`deselect`）回 JSON-RPC `-32602`（`Unknown tool: <name>`）；已声明工具的参数错误/领域错误仍走 `isError:true` result（工具执行错误，会话不死）。
- **M1c 现代 `_meta` 必填校验**：判定顺序固定为「版本值 → 现代必填 → 半现代拒绝 → 旧栈兼容」。带 `protocolVersion` 的请求还须 `io.modelcontextprotocol/clientCapabilities` 存在且为对象，否则 `-32602`；`_meta` 含 `io.modelcontextprotocol/*` 却无 `protocolVersion` 判为畸形现代请求 `-32602`；完全无 `_meta` 或仅 `progressToken` 仍走旧栈；`server/discover` 为现代专属方法，缺现代 `_meta` 回 `-32602`；`id: null` 违反 MCP 回 `-32600`。
- **M1d 旧栈协商集合与 `initialize` 分流**：`LEGACY_KNOWN_VERSIONS` 去掉 `2026-07-28`（旧客户端声明现代版本时回落 `2025-11-25`）；带现代 `_meta` 的 `initialize` 回 `-32601`（现代栈无握手）；`ping` 分流不变。
- **回归测试与门禁**：`rpc/mcp.rs` 单测 9 项（新增 `modern_meta_validation_rejects_malformed_requests`、`-32022` data 断言、未知工具 `-32602` 断言、现代版本 initialize 回落/拒绝断言）；`tests/mcp.rs` 集成 8 项（新栈 discover/tools-call/ping 补 `clientCapabilities`，补 discover 缺 `_meta`、`-32022` data、未知工具 `-32602` 断言）。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace`（582 passed, 2 ignored）全绿。契约同步：`specs/mcp-protocol.md`。

## MCP 协议合规修复 M2–M4：_meta.serverInfo、GUI 截图拦截预检、add_shape schema（2026-12-29，`0b40577` / `bbd806c` / `abde3dc`）

> 承接 M1，按 `specs/mcp-protocol.md` 契约补齐 2026-07-28 SHOULD/一致性缺口；三个批次各自独立 commit，未 push。契约与 plan 同步更新：本批文档 commit 随附。

- **M2 结果元信息（`0b40577`）**：`preferz-core/src/rpc/mcp.rs` 新增 `META_SERVER_INFO_KEY`（`io.modelcontextprotocol/serverInfo`）与 `attach_server_info`，`handle_message` 对每个成功结果（discover / tools/list / tools/call，含旧栈 initialize / ping）统一附 `result._meta["io.modelcontextprotocol/serverInfo"] = {name,title,version}`；错误响应不带。已核实 rmcp 3.2.0 `DiscoverResult` 无顶层 `serverInfo` 字段（身份由 `server_info()` 从 `_meta` 读取），移除 discover 顶层 `serverInfo`。GUI 截图成功/失败帧（`mcp_serve.rs`）复用同一 helper 附 `_meta`。
- **M3 GUI 截图拦截校验（`bbd806c`）**：把 `handle_message` 的请求级预检（批处理/非对象/缺 method/通知丢弃/`id` 类型/现代 `_meta` 版本与 `clientCapabilities`、半现代拒绝）抽成公开纯函数 `rpc::precheck(&Value) -> Precheck{Proceed{new_style}, Drop, Error(frame)}`，主路径复用同一函数；`mcp_serve::parse_screenshot_intent` 仅在 `Precheck::Proceed` 时返回 `Capture`/`Reject`，其余交回 `handle_message`——通知静默（空串回包不写帧）、版本错回 `-32022` 带 `error.data`、缺必填回 `-32602`、`id:null` 回 `-32600`。
- **M4 工具 schema 一致性（`abde3dc`）**：`rpc/tools.rs` 的 `add_shape` 描述与 `inputSchema` 对齐实现：`shape.enum` 补 `rect`/`circle`，显式声明 `width`/`height` 属性，`required:["shape"]` + `anyOf` 要求 `w|width` 与 `h|height` 各一；未知形状错误信息列出别名；MCP 侧测试改用规范名 `rectangle`，`dispatch.rs` 新增 `add_shape_accepts_documented_aliases_and_canonical_names`，`tools.rs` 新增 `add_shape_schema_matches_implementation`（逐 enum 值回投 dispatch 校验）。
- **回归测试与门禁**：新增/扩展单测——`rpc/mcp.rs`：`every_success_result_carries_server_info_meta`、`precheck_classifies_requests`；`rpc/tools.rs`：`add_shape_schema_matches_implementation`；`rpc/dispatch.rs`：`add_shape_accepts_documented_aliases_and_canonical_names`；`mcp_serve.rs`：`gui_poll_mcp_screenshot_interception_shares_protocol_validation`（直驱 `poll_mcp` 覆盖通知/版本错/缺 caps/`id:null`/现代与旧栈合法截图入队）、`screenshot_frames_are_valid_mcp_results` 补 `_meta` 断言；`tests/mcp.rs` 补 discover 无顶层 `serverInfo` 与结果 `_meta` 断言。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace`（**587 passed, 2 ignored**）全绿。未自动化范围：真窗口渲染回调出图、外部 rmcp/豆包连接器实机冒烟（可选人工抽验）。契约同步：`specs/mcp-protocol.md`；plan §M 批次勾选完成。

## MCP 通用 update 工具（U 批次，2026-12-29，`10c947d` / `772c0c9`）

> 背景：实测 AI agent 无法通过 MCP 给已有元素加 link（`Item.link` 仅 GUI `SetLink` 可写，`add_item` 硬编码 `link: None`）；审计确认 MCP 缺少「修改已有元素属性」入口。用户拍板 C 方案：通用 `update` 工具（非独立 `set_link`）。契约先行 `10c947d`（`specs/mcp-protocol.md` §6 + plan §U 批次），实现 `772c0c9`（含 CLI `--help` 与工具计数）；归档文档随本 docs commit。未 push。

- **通用 `update` 命令（`preferz-core/src/rpc/update.rs`，24 字段）**：`link`（string|null，`sanitize_link`）、`z_order`（front/back/forward/backward，Frame 不支持）、`group`（true 需 ≥2 目标编组，false 仅对已编组者解组）、`color`/`stroke_width`/`dash`/`fill`（color|null，显式色同时置 `fill_follow_stroke=false`；null 清填充并复位 `fill_style=solid`）/`fill_style`/`sloppiness`/`roundness`/`closed`/`curve_type`/`start_arrow`/`end_arrow`（null 移除）、`text`/`font_size`/`background`/`font_family`/`align_h`/`align_v`、`opacity`/`grayscale`、`number`。字段按 ItemKind 适用（Shape / Text / Freedraw / Pixmap / Frame）；`fill_style` 需最终有填充、`roundness` 限 Rectangle|Elbow、`closed`/`curve_type` 限 Polyline、箭头限 Polyline|Elbow。枚举经 `parse_enum` 大小写不敏感、`crosshatch` 与 serde 字面量同源。
- **语义与错误策略**：全部校验（未知字段、类型/范围、id 不存在、字段对全部目标不适用、空更新、group 单目标）在命令入栈前完成，错误不改文档；`ids` 省略回退选区，空目标报错，去重保序；多字段/多目标/混合类型合成单条 `MultiCommand`（一条 undo，redo 正序 undo 逆序）；值全同不入栈并返回 `changed:false`；成功返回 `{updated, changed}`。
- **GUI 联动副作用复刻**：Shape `color` 变更且未显式给 `fill` 时，`fill_follow_stroke` 的填充 RGB 跟随（保 alpha）；绑定文字（`container_id == shape_id` 且 `follow_stroke`、非显式 text color）同步描边色并合并 `text_styles`，联动结果不计入 `updated` 计数。Text 显式给 `color` 置 `follow_stroke=false`。重排：`z_order` 先按当前 z 排序再交给 `ReorderItems`/`ReorderRelative`；编组走 `SetGroup::group/ungroup`。
- **MCP 第 19 个工具与前端口径**：`rpc/tools.rs` 增 `update`（字典序位于 `undo` 之后），`inputSchema` 覆盖全部 24 字段（`additionalProperties:false`）；`rpc/mod.rs`/`cli/mod.rs`/`examples/gen_help_doc.rs`/`README.md` 同步 18→19，`--help COMMANDS` 与 NOTES 增 `update`；`tests/mcp.rs` 断言含 `update`。spec 修正 `fill_style` 字面量 `cross_hatch` → `crosshatch` 并补 `rpc/update.rs` 锚点。
- **测试与门禁**：单测 `update.rs` 9 项（link 设置/替换/清空与 undo；多字段+单 undo 往返；描边色联动填充+绑定文字；Text 显式色与多字段；Polyline/Elbow；Pixmap/Frame；混选公共字段与校验错误；z_order/group；fill 清空与 fill_style 前提）；`tools.rs` `update_schema_matches_implementation_fields`（schema 属性集 = 实现字段表，逐字段空值请求不报 unknown update field）；`tests/mcp.rs` `update_tool_end_to_end`（旧栈握手 → add_shape → `tools/call update` 改 link/color/stroke_width/fill/fill_style/roundness → list full 校验 → 未知字段 isError → undo 回滚）。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿（**598 passed, 2 ignored**）。
- **v1 未覆盖**（见 spec §6 清单）：Chart 颜色/数据修改、Pixmap crop/normalize、rotate/scale/flip/绝对定位、Frame 名称/尺寸/比例、端点绑定/边标签、line/elbow/polygon/freedraw 创建、PNG/SVG 导出、视口/演示控制、`select` 的 additive schema 等，后续批次按需立项。

## MCP 属性引擎抽取（S1 前置，2026-12-29，`ed873ac`）

> 用户拍板「A 路线」：先把 `update` 的属性语义收口到 core 共享引擎（行为不变），再补下一批字段并让 GUI 属性栏接入。本提交为纯重构，未 push。

- **新增 `preferz-core/src/props.rs`（L1，egui-free）**：`field_specs()` 字段描述表（23 个字段的名称、JSON Schema 片段、LLM 描述；按字段名唯一），`PropPatch::parse` 解析校验（未知字段 / 类型 / 范围 / 枚举大小写不敏感），`props::plan(scene, targets, &patch) -> Plan` 按 kind 判定适用性并构造批量命令（含 Shape 描边色→跟随填充/绑定文字联动），`parse_color` 迁入 `props`（`rpc::protocol::parse_color` 保留 re-export）。
- **`rpc/update.rs` 改为薄适配层**：目标解析（`ids` / 选区回退 / 去重 / 存在性）→ `props::plan` → `MultiCommand` 入栈 → 返回 `{updated, changed}`；原 9 项单测保留。
- **MCP schema 同源**：`rpc/tools.rs` 的 `update.input_schema` 改为 `update_schema()` 从 `props::field_specs()` 生成，删除手写 23 字段；`update_schema_matches_implementation_fields` 继续把关。
- **测试与门禁**：新增 `props::tests::field_specs_are_unique_and_described`（字段名唯一 + 每个字段有非空 description）；非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿（**599 passed, 2 ignored**）。
- **文档纠偏**：U 批次实现的 `update` 属性字段实际为 **23 个**（schema 共 24 个属性含 `ids`），上文「24 字段」系笔误；后续路线见下文 S / V / C / X 各批次小节与 [`specs/mcp-protocol.md`](specs/mcp-protocol.md)。

## MCP 属性补全第一批（S1 / V1，2026-12-29，`4610157` / `e055602` / `febfea0`）

> 承接 `ed873ac` 属性引擎：先落 V1 字段（几何变换 + Pixmap crop）并把 GUI 属性栏的重复规则收口到 `props`。契约先行 `4610157`（`specs/mcp-protocol.md` §6），实现 `e055602`（core）与 `febfea0`（GUI）；未 push。

- **字段 23 → 29（`preferz-core/src/props.rs`）**：`x` / `y`（未旋转外框左上角，Excalidraw 语义：视觉中心 − 缩放后 `base_size`/2；旋转不改变它，未旋转时等于 `transform.pos`）、`rotation`（绝对度数，屏幕坐标顺时针为正，绕视觉中心旋转并补偿 `pos`）、`flip_h` / `flip_v`（绝对布尔；Text 无镜像语义 → 跳过/不适用）、`crop`（Pixmap 原图像素坐标 `{x,y,width,height}` 或 `null`；`x`/`y` ≥ 0、宽高 > 0、不越出原图边界（容差 1e-3），整图矩形归一为 `null`）。字段表驱动 MCP `update.inputSchema` 自动跟随。
- **适用性与组合规则**：绑定文字（`Scene::is_bound_text`）随容器排版、无独立几何语义 → 几何字段不适用（混选跳过，全为绑定文字报错）；几何字段与 `crop` 同请求按 `crop`（`Item::transform_after_crop`，保持裁剪区原位）→ `rotation`（绕中心）→ `flip` → `x`/`y` 组合；仅 transform 变化走 `TransformItem`（`preview_applied=false`），与 crop 同现合并为一条 `CropItems`（旧/新 crop + 旧/新 transform，一条 undo）。
- **core 几何辅助（`crates/preferz-core/src/item.rs`）**：新增 `canvas_center` / `unrotated_top_left` / `transform_with_rotation` / `transform_with_top_left`；`list` 摘要 `x`/`y` 改为未旋转外框左上角（未旋转时与旧值一致）并新增 `rotation`（度），与 `update` 字段口径一致。
- **GUI 属性栏接入共享规则（`febfea0`，+44 / −96）**：`preferz_app/props.rs` 改用 `preferz_core::props::{shape_fillable, explicit_fill, explicit_text_color, stroke_color_side_effects}`——填充节过滤、手选填充/文字色脱离跟随、描边色→跟随填充（保 alpha）/绑定文字联动不再各写一份；GUI 仍保留「预览直改 + 帧末快照合成一条 MultiCommand」的交互框架（连续滑块/取色器所需，不调用 `plan`）。行为不变。
- **测试与门禁**：`rpc/update.rs` 新增 3 项（`geometry_position_rotation_flip_and_undo`、`geometry_skips_text_and_bound_text`、`pixmap_crop_keeps_region_in_place_and_combines_with_geometry`）；`props.rs` 新增 `shared_rule_helpers_match_rpc_and_gui_semantics` 并扩展字段表测试（6 个新字段）；`tools.rs` schema 字段集断言 29 字段（+ `ids` 共 30 个 schema 属性）；`tests/mcp.rs` `update_tool_end_to_end` 扩展几何断言与 undo 后 `x`/`y` 回落。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿（**603 passed, 2 ignored**）。

## MCP 操作注册表 S2：ops 骨架与 11 个文档操作（2026-12-29，`b175820` / `eee5376`）

> 承接 S1 属性引擎，把「无交互状态、参数平铺、对应一条 undo」的文档操作收进 core L1 的单一注册表（借 artcraft 操作注册表思路）。契约先行 `b175820`（`specs/mcp-protocol.md` §5 工具计数与 §7 操作注册表），实现 `eee5376`；未 push。

- **新增 `preferz-core/src/ops/`（L1，egui-free）**：`OpSpec { name, description, input_schema, read_only, destructive, execute: fn(&mut Session, &Value) -> Result<Value, String> }`；`all()` 按名称字典序、`find(name)` 查表。模块按族分文件：`transform`（`move` / `rotate` / `scale` / `flip`）、`layout`（`arrange`）、`pixmap`（`crop` / `normalize`）、`frame`（`frame_preset` / `frame_renumber`）、`organize`（`group` / `z_order`）；共享参数解析在 `ops/mod.rs`（`ids` 解析、目标回退、数字/字符串/枚举校验，错误文案列出支持值）。
- **同源接入**：`rpc::dispatch::run` 开头先查 `ops::find(cmd)`，命中即执行（`arrange` / `move` 从手写 match 迁出删除）；MCP `tools/list` = 17 个手写非注册表工具 + `ops::all()` 生成，统一按名排序，工具数 **19 → 28**。注册表工具的 `description` / `inputSchema` / annotations 直接取自 `OpSpec`，schema 与实现不再双写。README（中英）、`--help COMMANDS`/NOTES、`rpc/mod.rs` 注释、`gen_help_doc.rs` 同步并重新生成 `assets/help.prz` / `help-en.prz`。
- **通用目标与校验规则**：`ids` 缺省/null 回退当前选区（选区按 z 升序保证确定性），显式 `[]` 或空选区报错；显式 id 去重保序、任一不存在报 `no item with id <uuid>`；`arrange` 例外——缺省即整场景。不适用 kind 静默跳过（混选合法），对全部目标不适用报错；先全量校验再写入，一次调用至多一条命令（多命令装 `MultiCommand`，一条 undo），值无变化不入 undo 栈且计数为 0。
- **`transform` 语义**：`move {dx,dy}`（`MoveItems`）；`rotate {angle}` 绕参与目标 AABB 并集视觉中心刚体旋转（单目标即绕自身视觉中心，`Item::transform_with_rotation` 补偿 pos）；`scale {factor}` 绕公共中心 `P' = C + f(P − C)`，普通项缩放 `transform.scale *= f`，自由 Text 改 `font_size` 并夹在 `TEXT_FONT_SIZE_MIN..MAX`；`flip {axis}` 经 `FlipItems`（toggle、undo 自反），Text 跳过。绑定文字（`Scene::is_bound_text`）不参与 `rotate` / `scale` / `flip`，其 transform 不变（渲染层随容器重算）。
- **`layout` / `pixmap` 语义**：`arrange` 完整继承原 dispatch 行为（`mode` 默认 optimal、`spacing` 默认 16 且非负、x/y 锚点、显式 ids 先校验存在并去重、过滤绑定文字、空报 `nothing to arrange`、位移 >1e-4 才入栈，返回 `arranged`）。`crop {crop: {x,y,width,height}|null}` 与 `update.crop` 共用 `props::plan_crop_change`（越界报 `crop rectangle exceeds image bounds (WxH)`、整图归一 `None`、保持裁剪区原位）；非 Pixmap 跳过、无 Pixmap 报 `no pixmap targets for 'crop'`。`normalize {mode: width|height|area, target?}`：缺省 target 取首个 Pixmap（z 升序）当前值且要求 ≥2 个 Pixmap，否则显式 `target` 必须 >0；只有 scale 差 >1e-6 的目标进 `NormalizeItems`，返回 `{normalized, target}`。
- **`frame` / `organize` 语义**：`item.rs` 新增 `FramePresetSpec`、`FRAME_PRESET_SPECS`（`16:9` / `16:10` / `4:3` / `3:2` / `1:1` / `a4_portrait` 794×1123 / `a4_landscape` 1123×794）、`frame_preset_spec`（大小写不敏感）与 `frame_geom_for_preset`（中心锚定、有效长边保持、scale 归 1）；`frame_preset {preset}` 同时解除 `follow_global_ratio`（`SetFrameSize` + `SetFrameFollowGlobal` 一条命令），返回 `{applied, preset}`。`frame_renumber {number}` 要求恰好一个 Frame 目标（`exactly one frame target` / `not a frame` / `positive integer`），走 `Scene::plan_frame_renumber` + `RenumberFrame`，返回 `{renumbered, number, shifted}`。`group {action: group|ungroup}` 与 `update.group` 共用 `props::plan_group`；`z_order {mode}` 与 `update.z_order` 共用 `props::plan_z_order`（`ZOrder::parse` / `as_str`、`parse_crop` 公开），Frame 不参与（`no reorderable targets (frames stay at the bottom)`）。
- **共享重构**：`props.rs` 抽出 `plan_crop_change` / `plan_z_order` / `plan_group`（`GroupPlan` 别名；`update` 与新 ops 同一语义来源）；`CropChange` 字段公开；`item.rs` 新增 frame 预设几何表。
- **测试与门禁**：`ops/tests.rs` 17 项（注册表契约：字典序/唯一/11 个/全部可经 dispatch 命中；`move` 目标与校验；`rotate` 单目标与多目标公共中心、跳过绑定文字、自由 Text 允许；`scale` 形状/多目标/自由 Text 字号夹取/跳过绑定文字；`flip` 切换轴与 undo；`crop` 与 update 同语义、先校验后写入；`normalize` 默认与显式 target 及错误；`group`/`ungroup`；`z_order` 四模式与 Frame 排除；`frame_preset` 比例/纸张/解除跟随/undo；`frame_renumber` 冲突顺移与错误；`arrange` 迁移回归）；`rpc/tools.rs` 断言 28 工具唯一有序且注册表工具逐字暴露；`rpc/mcp.rs` 计数断言 19→28；`tests/mcp.rs` 新增 `ops_registry_tools_end_to_end`（经 `tools/call` 走 `rotate` → undo → `crop` → `z_order` → 越界 crop isError → 同值 crop no-op，确认会话不死与测试后清理临时 PNG）。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿（**622 passed, 2 ignored**）。
- **未迁移（后续批次）**：创建类 `add_*`（S3/C1）、会话/文件类 `open`/`save`/`list`/`select`（S4）、协议控制 `undo`/`redo`/`ping`/`screenshot`；`arrange` 等 ops 不涉及 GUI 拖拽预览路径。

## MCP 属性补全 V2/V3：Chart 数据/样式与 Frame 名称/尺寸（2026-12-29，`04ad138` / `b01f161`）

> 承接 S1 的 `props` 引擎与 V1 几何字段，补齐 V 批次的 Chart 与 Frame 属性。契约先行 `04ad138`（spec §6 字段表/组合规则/§8 锚点），实现 `b01f161`；未 push。

- **字段 29 → 35（`preferz-core/src/props.rs`）**：`chart_type` / `labels` / `values` / `name` / `width` / `height`；`color` / `stroke_width` / `sloppiness` 适用性扩至 Chart（Shape 原有语义不变），`field_specs` 同步更新描述，MCP `update.inputSchema` 自动跟随。
- **Chart（V2）**：`chart_type` 枚举 `bar`/`line`（大小写不敏感）；`labels` 为 string[]、`values` 为有限 number[]（可负）；数据不变量按最终状态校验——`labels`/`values` 合并后必须等长且 ≥1（错误 `chart needs at least one data point` / `labels (N) and values (M) lengths differ`），校验失败整次调用不改文档；只改数据点数需同请求同时给 `labels` 与 `values`。新增 `SetChart` 命令（`ChartState` 快照：chart_type/labels/values/color/stroke_width/sloppiness，old/new）一条 undo，不触碰 `seed` 与 `base_size`。
- **Frame（V3）**：`name` 为 string|null（首尾 trim，空串/null 清除，`Item::set_frame_name`），新增 `SetFrameName` 命令；`width`/`height` 为有效尺寸（`base_size × scale`）且必填正有限数，**左上角锚定**（保持 `x`/`y` 口径的未旋转外框左上角，含旋转画框；单独给一轴另一轴保持当前有效尺寸），写入 `base_size` 并把 `scale` 归一到 1，同批解除 `follow_global_ratio`（同 GUI 预设覆盖全局）；复用 `SetFrameSize`（`FrameGeom`）+ `SetFrameFollowGlobal`，与 `x`/`y`/`rotation` 同请求按几何 probe 合并为一条 `MultiCommand`、一条 undo；无变化不入栈。
- **工具描述与协议面**：`update` 工具描述（补 chart 字段与 frame name/size，移出 unsupported 列表）与 CLI `--help` NOTES 同步；无新增工具，工具数仍 28。
- **测试与门禁**：`rpc/update.rs` 新增 `chart_data_type_and_style_fields`（类型/数据改点数/样式/undo 回滚、仅 labels 长度不符整批失败、空/非法类型、混选 shape+chart 适用性、shape 拒绝 chart 字段）与 `frame_name_width_height_and_follow_fields`（name trim/清空、width/height 有效尺寸与 scale 归一与 follow 解除、与 x/y 同批、同值幂等、非法值、非 Frame 拒绝、旋转画框左上角不漂移、undo 还原）；`props.rs` 字段表测试补新字段；`tools.rs` 字段集合期望 29 → 35；`tests/mcp.rs` 新增 `update_chart_and_frame_end_to_end`（tools/call 改图表数据与样式、画框名称与宽高、单条 undo 只回滚画框、数据不变量失败 isError 会话不死）。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿（**627 passed, 2 ignored**）。
- **暂缓/边界**：Frame `follow_global_ratio` 开关字段仍暂缓（需 `RpcDoc` 暴露全局比例）；GUI 未新增 Chart/Frame 属性面板（本批只动 core/RPC/MCP 与字段表驱动的 schema）；`update` 新字段经既有 `links`/`MultiCommand` 通道，不改 GUI 交互路径。

## MCP 创建类迁移 S3 与创建类型补全 C1（2026-12-29，`6af96f9` / `04f1343`）

> 承接 S2 的 ops 注册表与 V2/V3 的 update 字段，补齐 S3 创建类迁移与 C1 的 line/elbow/polygon/freedraw 创建入口。契约先行 `6af96f9`（`specs/mcp-protocol.md` §5 / §7 增补 `OpsHost` 与 §7.3 创建类 op 表、§8 锚点），实现 `04f1343`；未 push。

- **`OpsHost` 宿主 trait（`preferz-core/src/ops/mod.rs`）**：`OpSpec::execute` 签名改为 `fn(&mut dyn OpsHost, &Value) -> Result<Value, String>`；`OpsHost` 提供 `session() -> &mut Session` 与 `load_image(path) -> Result<RpcImage, String>`。`rpc/doc.rs` 为所有 `RpcDoc` 提供 blanket impl（`load_image` 的 `RpcError` 取 message 文本），CLI / GUI / 测试文档零改动成为宿主；现有 11 个 ops 只做签名机械替换（`host.session()`），语义不变。后续新增宿主能力可给 trait 加默认实现，避免各宿主被迫跟进。
- **S3 迁移 6 个创建命令（新 `preferz-core/src/ops/create.rs`）**：`add_shape` / `add_text` / `add_item` / `add_mermaid` / `add_chart` / `add_image` 的 handler 与手写 schema 原样迁入注册表，`rpc/dispatch.rs` 删除对应分支与私有辅助（`dispatch` 仅余会话/协议/删除/查询/update 等）；行为、参数、返回与错误文案不变。`add_image` 经 `OpsHost::load_image` 调宿主解码，core 仍零 fileio 依赖。
- **C1 新增 4 个创建 op**：均接收**画布坐标**点列 `points: [[x,y], ...]`，统一按 GUI `drag.rs` 约定归一化为 AABB 局部坐标（`transform.pos` = AABB 左上角、`base_size` = AABB 宽高）：
  - `add_line`：`points` ≥2（`closed=true` 需 ≥3）、`closed`、`curve_type`（straight/curved）、`start_arrow` / `end_arrow`（arrow/triangle/triangle_outline/dot 或 null，缺省无箭头）、`stroke` / `stroke_width`、`fill`（仅闭合线可用，显式填色置 `fill_follow_stroke=false`）；开放线给 fill 报 `'fill' requires a closed line (set 'closed': true)`。
  - `add_polygon`：`points` ≥3，恒 `closed=true` 的 `ShapeType::Polyline`；支持 `curve_type` / `stroke` / `stroke_width` / `fill`，无箭头参数。
  - `add_elbow`：`points` 恰好 2，`ShapeType::Elbow`；`end_arrow` 缺省 `"arrow"`（`null` 移除，`start_arrow` 缺省无），支持 `roundness`（0..1）。
  - `add_freedraw`：`points` ≥2，`ItemKind::Freedraw`；`pressures` 可选（等长且 ∈ (0,1]，缺省全 1.0）、`stroke_width` 默认 4.0、`color` 默认基色墨；不做 Catmull-Rom 重采样。
  - 通用校验：`points` 必须为有限数字对、全点重合报 `'points' must not all be identical`；点数下限、`pressures` 长度/范围、`roundness` 范围、`stroke_width` 正有限等全部在写入前校验；失败不改文档、不入 undo；成功经 `AddItem` 一条 undo。
- **工具计数与文案**：手写工具 17 → 11，注册表 ops 11 → 21，MCP 工具 **28 → 32**；`rpc/tools.rs` 删除 6 个手写创建工具定义、断言改为 11 + 21 = 32 且唯一有序；`rpc/mcp.rs` 计数断言 28 → 32；README（中英）、`--help COMMANDS`/NOTES、`rpc/mod.rs` 文档与 `gen_help_doc.rs` 同步，重新生成 `assets/help.prz` / `help-en.prz`。
- **测试与门禁**：`ops/tests.rs` 注册表契约 11 → 21 并新增 5 项（`migrated_create_ops_keep_results_and_single_undo`；`add_line_normalizes_points_and_applies_style`；`add_polygon_creates_closed_polyline_with_curve_and_fill`；`add_elbow_defaults_end_arrow_and_honors_overrides`；`add_freedraw_defaults_pressures_and_color_and_validates`）；`tests/mcp.rs` 工具列表断言补 4 个新 op 并新增 `creation_ops_end_to_end`（`add_line` / `add_freedraw` / `add_elbow` / `add_polygon` 经 `tools/call`、几何与样式校验、非法点列 isError 会话存活、单条 undo 回滚最后一个创建）。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿（**633 passed, 2 ignored**）。
- **边界**：创建参数与 `update` 字段表的全面对齐（`sloppiness` / `fill_style` / `link` 等）留待 C2；未识别键仍按既有创建命令约定忽略。


## MCP app-op 首个：`export` PNG / SVG 导出（X1，2026-12-29，`de228db` / `bf494ea`）

> 承接 S3/C1 的 ops 注册表与 `OpsHost` trait，落地 X 批次首项：选区/整画布导出为 PNG 或 SVG。契约先行 `de228db`（`specs/mcp-protocol.md` §7.4 + 工具计数），实现 `bf494ea`；未 push。

- **新增 `export` op（`preferz-core/src/ops/export.rs`，注册表第 22 个 op）**：唯一**不改文档、不入 undo** 的注册表 op（`read_only: false, destructive: false`）。参数：`format`（`png`/`svg`，大小写不敏感）/ `path`（必填非空白，不自动补扩展名、不创建父目录）/ `ids`（显式 `[]` 报错、不存在报 `no item with id <uuid>`；缺省/null 取选区，选区空则整画布）/ `scale`（仅 PNG，默认 2.0，须 ∈ (0, 8]；SVG 传非 null 报 `'scale' only applies to 'format': 'png'`）/ `transparent`（默认 false = 当前主题画布底色）。返回 `{path, format, width, height, bytes}`。
- **core 共享取景/联动（`preferz-core/src/scene.rs`）**：`EXPORT_REGION_PADDING = 8.0`、`MAX_EXPORT_PIXELS = 16_000_000`、`export_region(items)`（包围盒并集外扩 8、宽高 ≥1）、`Scene::expand_export_ids(ids)`（容器 ↔ 绑定文字双向联动、仅留存在项、sort+dedup）。GUI `export_dialog.rs` 改委托这两个辅助，导出对话框与 MCP `export` 取景/联动不再两处漂移；`offscreen.rs` 像素上限改为引用同一常量。
- **宿主接口**：`OpsHost::export_image(&mut self, &ExportRequest) -> Result<ExportReply, String>`（带默认实现返回 `export is not supported by this host`）；`RpcDoc::export_image(&mut self, &ExportRequest) -> Result<ExportReply, RpcError>` 带默认实现返回结构化错误 `export requires a running GUI instance (headless mode has no renderer); open the PReferZ GUI first and call again through the proxy bridge`（`CliDoc` 零改动）；`GuiDoc` 覆盖 → `PReferZApp::export_image_to_file(ctx, req)` 同步离屏渲染（PNG 复用 `prepare_selection_raster` + `rasterize_primitives` + `encode_rgba_to_bytes`；SVG 复用抽出的 `build_selection_svg`，zoom 1、Pixmap 嵌入原始字节），写文件失败报 `write <path> failed: <err>`。新类型 `ExportKind` / `ExportRequest` / `ExportReply` 在 `rpc/doc.rs` 定义、`rpc/mod.rs` re-export。
- **校验顺序**：全部参数/目标/像素上限校验先于宿主调用；空目标报 `nothing to export (the canvas is empty)`；PNG 输出 `ceil(w×scale)×ceil(h×scale) > 16_000_000` 报 `export size {w}x{h} exceeds the 16000000 pixel limit; lower 'scale' or export fewer items`（SVG 不受限）。
- **工具计数与文案**：MCP 工具 **32 → 33**（手写 11 + ops 22）；`rpc/tools.rs` 断言改名 `has_thirty_three_tools_unique_and_sorted`，`rpc/mcp.rs` 计数断言 3 处同步；README（中英）、CLI `--help COMMANDS`/NOTES、`rpc/mod.rs` 文档、`ops/mod.rs` 模块文档与 `gen_help_doc.rs` 同步，重新生成 `assets/help.prz` / `help-en.prz`。
- **测试与门禁**：`ops/tests.rs` 注册表计数 21 → 22 并新增 `export_resolves_selection_whole_canvas_and_bound_text`（空画布先报 nothing to export 且不调宿主；整画布 region 外扩 8 与 ids 含绑定文字；选区 SVG；显式 ids 去重；大写格式归一）与 `export_validates_before_calling_host_and_enforces_pixel_cap`（11 种参数错误均不调宿主；@2x 触 16000000 上限；SVG 不受限；宿主错误透传）；GUI `export_dialog.rs` 新增 `export_image_to_file_writes_png_and_svg`（2x 透明 PNG 解码校验、1x 主题底色角像素、SVG 底色有无、写失败报错与文件未建）；`mcp_serve.rs` 新增 `gui_doc_export_tool_writes_png_and_svg`（真实 `tools/call` 走 GuiDoc 写 PNG/SVG、空 path isError）；`tests/mcp.rs` 新增 `export_headless_reports_structured_error`（空画布校验错误 → add_shape → headless 结构化错误 → 会话存活）。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿（**638 passed, 2 ignored**）。
- **边界**：仅同步写文件（不走 GUI 对话框异步两拍）；仅支持 PNG/SVG（JPG/WebP/批量导出目录仍属 GUI 对话框）；`export` 直接进 ops 注册表 + `OpsHost`，未触发 S4。

## MCP app-op：`viewport` / `present` 视口与演示控制（X2，2026-12-29，`2c4998b` / `9a8451b`）

> 承接 X1 的首个 app-op，落地 X 批次第二项：把 GUI 的**会话态**（视口、演示模式）交给 agent。
> 契约先行 `2c4998b`（`specs/mcp-protocol.md` §3 / §5 / §7.5 + 工具计数 / §7.6 锚点），实现 `9a8451b`；未 push。

- **新增 `viewport` op（`preferz-core/src/ops/app.rs`，注册表第 23 个 op）**：唯一在 core 内直接完成、
  不需宿主能力的会话态 op——只写 `Session.viewport`，**不入 undo、不置脏、不改 items/sqlar**。
  `action`：`zoom`（绝对倍率，`set_zoom_centered` 钳到交互范围 0.1–10，返回生效值）/ `center`
  （`x`/`y` 改为视口中心画布坐标）/ `fit`（复用 `ViewportState::fit_to_content`，90% 填充、不钳
  min/max，`target` 缺省「给了 `ids` 即 `ids`，否则 `all`」，支持 `all`/`selection`/`ids`）/
  `reset`（100% + 原点）。返回 `{action, zoom, pan_x, pan_y}`，与 `stats.viewport` 同口径。
  先校验后写入：空场景 / 空选区 / 空 `ids` / 不存在 id / `ids` 与 `target` 冲突（`field 'ids' only
  applies to 'target': 'ids'`）/ 非正 `zoom` 全部在赋值前报错，视口不动。
- **新增 `present` op（同文件，第 24 个 op）**：`action` = `start` / `exit` / `next` / `prev` /
  `goto` / `status`，返回 `{active, index, count}`（`index` 1 基页码、未激活为 0，`count` 未激活时
  也给出可用页数）。页码语义与右下角 `1 / N` 一致；`goto` 缺 `index` / `< 1` / 非整数在 core 拒绝，
  越界由宿主按实际页数报 `'index' must be between 1 and N`；首尾页 `next` / `prev` 是 no-op；
  `start` / `exit` 都幂等；未激活时翻页报 `presentation is not active ...`。
- **宿主接口**：`RpcDoc::present_control(action) -> Result<PresentReply, RpcError>` 带默认实现返回
  结构化错误 `presentation requires a running GUI instance (headless mode has no window); open the
  PReferZ GUI first and call again through the proxy bridge`（`CliDoc` 零改动）；`OpsHost` 同名默认
  方法 + blanket impl 转发。新类型 `PresentAction` / `PresentReply` 在 `rpc/doc.rs` 定义、
  `rpc/mod.rs` re-export。
- **GUI 侧（`preferz_app/present.rs`）**：抽出 `present_slide_ids()`（编号升序 + 宽高 ≥ 10 画布 px，
  进入演示与状态查询共用同一判定）与 `present_status()`；新增 `PReferZApp::present_control(ctx, action)`
  与键盘 `F5` / PageUp/PageDown 同源（`start` = `enter_present`、`exit` = `exit_present`、
  翻页 = `present_goto`，全屏切换与逐帧过渡动画不变）；`enter_present` 改为复用 `present_slide_ids`，
  行为不变。`GuiDoc::present_control` 一行转发（`mcp_serve.rs`）。
- **工具计数与文案**：MCP 工具 **33 → 35**（手写 11 + ops 24）；`rpc/tools.rs` 断言改名
  `has_thirty_five_tools_unique_and_sorted`，`rpc/mcp.rs` 计数断言 3 处、`ops/tests.rs` 注册表计数
  22 → 24 同步；README（中英）、CLI `--help COMMANDS`/NOTES（含 §7.5 指引）、`rpc/mod.rs` /
  `ops/mod.rs` 模块文档与 `gen_help_doc.rs` 同步，重新生成 `assets/help.prz` / `help-en.prz`。
- **测试与门禁**：`ops/tests.rs` 新增 `viewport_zoom_center_fit_reset_and_validation`（zoom 钳制与
  返回、center 改 pan、fit all/selection/ids 的目标并集与 90% 公式、reset、11 种错误均不改视口）与
  `present_actions_route_to_host_and_validate`（动作大小写归一、goto 1 基页码透传、6 种参数错误不调
  宿主、宿主错误透传）；GUI `present.rs` 新增 `present_control_start_exit_navigate_and_status`
  （无合格画框报错、5×5 画框被忽略、start 幂等、末页/首页 no-op、goto 越界、exit 还原进入前视口）；
  `tests/mcp.rs` 工具列表补 `viewport` / `present` 并新增 `viewport_tool_controls_session_view`
  （headless 亦可改视口、与 `stats.viewport` 同口径、view state 不入 undo、空画布 fit 与非法 action isError）
  与 `present_headless_reports_structured_error`（headless 结构化错误 + 参数错误更早拒绝 + 会话存活）。
  非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` /
  `cargo test --workspace` 全绿（**643 passed, 2 ignored**）。
- **边界**：`viewport` 是会话态——演示模式激活期间视口由当前幻灯片驱动，改动要退出演示后才可见；
  `present` 不改文档、不刷新页序（幻灯片快照与 GUI 一致，进入时固化）；两者都未触发 S4
  （会话/文件类 `open`/`save`/`list`/`select` 仍未入注册表）；X3（剪贴板 / `select` 模式补全）为 X 批次剩余项。

## MCP 剪贴板与选区补全 + S4 会话/文件命令入表（X3，2026-12-29，`dfa3236` / `527ebae`）

> 契约先行 `dfa3236`（`specs/mcp-protocol.md` §3 / §5 / §6.2 / §7 / §7.6–§7.9），实现 `527ebae`；未 push。
> 本批同时触发并完成 **S4**（`open` / `save` / `list` / `select` 迁入注册表）并合并 **V5**
> （`select` 的 `additive` 入 schema；Pixmap `normalize` 已由 S2 独立 `normalize` op 提供，闭环 V5）。

- **`copy` / `paste`（`ops/clipboard.rs`）**：
  - `copy` 解析 `ids?`（缺省回退选区，复用 `targets` 空目标 / 不存在 id 校验），与 GUI 一致做容器 →
    绑定文字单向展开，按 `(z, id)` 升序存快照；入缓冲前按源场景摘除**不完整组**的 `group_id`（缓冲跨
    文档自包含，避免临时场景看不到组外成员导致部分组误判整组）。`read_only: false`，不改选区/文档/undo，
    返回 `{copied}`（含连带绑定文字）。
  - `paste` 支持成对可选 `x`/`y`（AABB 并集中心对齐到目标画布点，只给一个报错；省略则偏移 `(10, 10)`
    画布 px，与 GUI 无指针回退一致）。快照装入临时 `Scene` 后调 `Scene::duplicate_items` 分配新 UUID 并
    重映射集内 `container_id` / 端点绑定 / 整组 `group_id`（集外引用清空），副本 `z` 从当前 `scene.next_z`
    连续分配置顶，直接 `session.push(AddItems)`（`preview_applied = false`）提交——**一条 undo 撤整批、
    redo 恢复同一批 UUID**；成功后选区切到新副本。空缓冲 / 参数错均先报错不改场景。返回 `{pasted, ids}`。
  - **宿主缓冲**：`OpsHost` 与 `RpcDoc` 新增 `clipboard_items` / `set_clipboard_items`（默认
    `clipboard is not supported by this host`，blanket impl 透传 `RpcError`）。headless `CliDoc` 新增
    `clipboard_items` 字段（跨 `open`/`new` 保留，不写 `.prz`），支持跨文件复制粘贴；GUI `GuiDoc` 直接
    读写 `app.clipboard_items`，写缓冲复用从 `copy_selected` 抽出的 `PPreferZApp::store_copied_items`
    （单张 Pixmap 同时写系统剪贴板可见像素、采样 CB1 令牌、FlashCopied 提示，`copy_selected` 行为不变）。
    MCP `paste` 只针对内部画布元素缓冲（同步确定性）；外部系统剪贴板文件列表 / 位图后台导入 / 图表弹窗仍归 GUI `Ctrl+V`。
- **`select` 补全（`ops/session.rs`，V5 合并）**：新增可选 `mode`（`replace` 默认 / `add` / `toggle` /
  `remove` / `all` / `none`，大小写不敏感）；`additive: true` 未给 `mode` 时等价 `add`（与 `mode` 冲突报错，
  非 bool 报错）；`mode` / `additive` / `ids` 全部写入 schema（`ids` 不再必填）。`replace`/`add`/`toggle`/
  `remove` 要求 `ids`（缺省报 `missing 'ids' array`，不存在的 id 沿用旧 `select` 语义跳过，非法 UUID 在改
  选区前报错）；`all`/`none` 禁止给非 null `ids`，`all` 调 `Scene::select_all()` 跳过绑定文字。返回
  `{"selected": <操作后选区总数>}`。选区为会话态，不入 undo、不置脏；`select_all` / `deselect` 保留为
  JSONL 便捷命令（不单独进 MCP 工具表）。schema 描述去掉旧的「全选先 list 再 select」绕行指引。
- **S4 入表与错误码保留**：`open` / `save` / `list` / `select` 从 `dispatch.rs` 手写分支与 `tools.rs`
  手写 schema 迁入 `ops/session.rs`（`open`/`save` 经 `OpsHost::open_path` / `save_path` 委托 `RpcDoc`
  既有逻辑；`list` 摘要与全量输出原样搬迁且**保留 `read_only: true` / `readOnlyHint`**）。为让 `save`
  入表后不丢 `code: "document_busy"` / `"document_changed"`，`OpSpec.execute` 返回类型改为
  `Result<Value, RpcError>`：既有 24 个 `*_run` 的 `String` 错误在各 `specs()` 的 `execute` 包装闭包中
  `.map_err(RpcError::from)` 统一转换（op 函数体零改动），`dispatch` op 分支直接透传 `RpcError`。
  手写非注册表工具 11 → **7**（`delete` `new` `redo` `screenshot` `stats` `undo` `update`），ops 24 →
  **30**，MCP 工具 **35 → 37**。
- **GUI MCP 文档脏标记补齐**：`poll_mcp` 原先直接 `handle_message` 不经过 `push_cmd`，core 内
  `session.push` 不会置 `app.dirty` 与 autosave 计时。给 `UndoStack` 加单调 `revision()`（push /
  实际 undo / redo / clear 递增，免疫容量与字节预算淘汰造成的栈长不变），`poll_mcp` 非截图分支在
  `open`/`new` 之外若 `revision` 变化则 `mark_dirty()` 并 `request_repaint()`；`viewport`/`select`/`copy`
  等不置脏。
- **计数与文案**：`tools.rs` / `mcp.rs` / `ops/tests.rs` 计数断言改为 7 + 30 = 37，注册表测试允许 `list`
  只读与无参成功；README（中英）、CLI `--help` COMMANDS/NOTES、`gen_help_doc.rs` 同步并重新生成
  `assets/help.prz` / `help-en.prz`；`update` 描述里过时的「v1 不支持 normalize/export」改为指向独立工具。
- **测试与门禁**：core 新增 `select_modes_additive_and_v5_schema`（六模式、additive 兼容/冲突/类型、
  all 跳过绑定文字、6 类错误不改选区、schema 断言、JSONL `select_all`/`deselect` 兼容）、
  `session_ops_migrated_and_save_error_code_preserved`（四命令入表、`list` 只读/排序/全量/未知 id、
  `busy_save` 的 JSONL `code` 与 MCP `isError` 文本含 `document_busy`）、`copy_paste_bound_text_placement_and_undo`
  （空缓冲/单边坐标原子报错、绑定文字连带与 `container_id` 重映射、部分组摘除、x/y 定位、新 id 与 z 置顶、
  一条 undo/redo、缓冲跨 session reset、整组重映射、空选区 copy 报错）；`tools.rs` 新增
  `select_schema_exposes_mode_ids_and_additive` 并改 `has_thirty_seven_tools_unique_and_sorted`。GUI
  `mcp_serve.rs` 新增 `gui_doc_copy_paste_end_to_end` 与 `poll_mcp_marks_dirty_on_history_change_only`
  （含 `UndoStack::with_limits(1, 0)` 淘汰栈长不变仍置脏断言）。集成 `tests/mcp.rs` 新增
  `clipboard_and_select_modes_end_to_end`（headless 跨 `new`/`open` 剪贴板保留、`select` 模式、
  跨进程只读文档 `save` 经 MCP 返回 `code: "document_busy"`）。`cargo fmt --all --check` /
  `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿
  （**650 passed, 2 ignored**）。GUI 实窗复制粘贴观感与代理桥联动手感列入人工复验。
- **边界**：`paste` 不导入外部系统剪贴板文件/位图/图表数据（GUI 交互专属）；`select` 不自动扩展编组、
  显式 `ids` 精确选（与旧行为一致），`all` 跳过绑定文字；V4（绑定字段）与 C2（创建参数对齐字段表）仍为
  该路线图剩余待办，S 迁移批次 S1–S4 至此全部完成。

## V4：`update` 边标签、端点绑定与文本容器绑定（2026-12-29，`43788a5` / `62259a4`）

> 契约先行 `43788a5`（`specs/mcp-protocol.md` §6.2 字段表 + 新增 §6.3 绑定字段细则 + §8 锚点），
> 实现 `62259a4`（归档为第三个 docs commit）；未 push。`update` 字段 **35 → 39**（含本批 4 个字段名：
> `label`、`start_binding`、`end_binding`、`container_id`），MCP 工具总数不变（37）。V1–V5 字段路线
> 至此全部闭环（V3 的 `follow_global_ratio` 开关按原决策继续暂缓），S/C/X/V 批次只剩 **C2**（创建参数与
> `update` 字段表对齐）。

- **`label`（边标签）**：仅作用于 `ShapeType::Polyline`（含直线/箭头）与 `ShapeType::Elbow`——与 GUI
  `draw_edge_label` 渲染条件完全一致；矩形族报错 `field 'label' does not apply to the target items`。
  string 写入（空串 `""` 归一为 `None`）、`null` 清除，非字符串非 null 报错。同值不生成命令。新增快照命令
  `SetShapeLabel::new_batch`（`Item::set_label` 写回），undo/redo 正常触发（无 preview 标志）。
- **`start_binding` / `end_binding`（端点绑定）**：
  - 入参支持 `null`（解绑，端点位置留在原地）、UUID 字符串简写、`{"target": "<uuid>", "anchor"?: [x, y] | null}`；
    未知 key、缺 `target`、坏 UUID、非 2 元有限数 `anchor` 均在改场景前报错。内部存 `Option<Option<BindingInput>>`
    区分「未给」与「null 解绑」。
  - 适用目标线类为 `Polyline` / `Elbow`；被绑目标资格与 GUI 拖拽完全同源（`Scene::binding_target` 改
    `pub(crate)` 直接复用：`Rectangle`/`Ellipse`/`Diamond`、`Pixmap`、`Frame`、`Chart` 与未绑定自由 `Text` 可绑，
    `Polyline`/`Elbow` 线类、`Freedraw` 与已挂在容器上的绑定文字不可绑；线类不可作目标天然排除了自绑定）。
    目标不存在报 `no item with id <uuid>`，存在但不可绑报 `not a valid binding target`。
  - **锚点坐标与端点几何**：`anchor` 为目标局部坐标（`local_to_canvas` 输入空间，如未缩放 100×60 矩形右边中点
    `[100, 30]`，随目标缩放/旋转/平移映射到画布 `target.local_point_to_canvas`）；显式 anchor 原样存
    `Some((ax, ay))`，省略或 `null` 时用 `snap::nearest_outline_point` 以线另一端当前画布位置求最近轮廓点，
    并固化为 `target.canvas_to_local_point(np)`（`Some(local)`，与 GUI 落绑一致，目标移动时不沿边滑动）。
  - 端点线局部新坐标用 `line.canvas_to_local_point(np)` 在**局部 `Scene` 克隆 `sim`** 上计算（先起点后终点依次
    应用在同一 `sim` 上再统一取回快照），调 `set_line_points` 同步 `base_size` 并 `refresh_elbow_axis`。
    命令复用 `EditShapePoints`（`new` + `with_binding_change` + `with_elbow_axis_change`），新增
    `with_preview_applied(false)` 覆盖默认 `preview_already_applied = true`（默认 `true` 保持 GUI 拖拽预览
    `skip_first_redo` 行为不变，RPC push 传 `false` 让首次 `redo` 正常写入快照）。一条线两端与 `label` 同时
    修改合并进同一条 `MultiCommand`（`EditShapePoints` 排在 `TransformItem` 之前，若同请求平移绑定目标，后续
    `apply_transform` 的 `resolve_bindings` 会把端点幂等推到目标新锚点），一次 undo 精确还原 points、两端绑定
    与 elbow axis。不做多元素同请求旋转被绑线与目标的额外重投影（已在契约注明边界）。
- **`container_id`（文本容器绑定）**：仅 `Text`；UUID string 绑定/改绑，`null` 解绑为自由文本。目标须存在且
  满足 `Item::shape_can_host_text()`（矩形/椭圆/菱形或 `closed` Polyline；开放 Polyline / Elbow 报错含
  `cannot host text`）。只改 `container_id`（新增 `Item::set_container_id` 与快照命令 `SetTextContainer::new_batch`），
  不改 `transform` / 颜色 / 对齐 / `follow_stroke`：绑定后由渲染器按容器包围盒与对齐自动排版，解绑后按原
  `transform.pos` 落位；一条 undo 恢复旧容器。解绑/绑定与 `label` 等字段同进一条 `MultiCommand`。
- **回读与 schema**：`field_specs` 新增 4 个字段（`binding_field_schema` 生成 `anyOf` 联合 schema），
  `tools.rs` `update` 描述补充绑定/标签/容器字段并删去「not supported yet」尾句，schema 字段集合断言与
  `props` 字段表断言同步补入 4 个名字；`list` 摘要（`ops/session.rs`）在 Shape 上附带非空 `label` 与
  `start_binding`/`end_binding`（序列化为 `{"target": uuid, "anchor": [...]}`），Text 摘要沿用已有 `container`；
  `list(full:true)` 原始 JSON 同步可读。CLI `--help` 的 `update` 说明同步加入新字段名。

### 测试与门禁（V4）

- 新增单测 `rpc/update.rs`：`v4_label_and_container_fields`（label 设置/摘要回读/空串与 null 清除/同值无 undo/
  类型错误/矩形不适用；container_id 绑定矩形→改绑→一条 undo/redo→解绑、开放折线与线类及不存在目标/坏 UUID/
  非字符串全部原子失败不改容器不入 undo、不适用报错、Elbow label、`EditShapePoints` 默认 skip 与
  `with_preview_applied(false)` 切换）与 `v4_endpoint_bindings_anchor_and_undo`（UUID 简写自动最近轮廓点与
  `Some(local)` 固化、端点不动验证、显式局部 anchor 精确落点、目标平移后 `resolve_bindings` 跟随、自由 Text
  可绑/绑定后文字不可绑、两端+label 一条 undo 精确还原 points/绑定并 redo 恢复、解绑位置不变、7 类坏输入
  原子失败）。`props.rs` 与 `tools.rs` 字段集测试补 4 个新名。
- 新增集成 `crates/preferz/tests/mcp.rs` 的 `v4_binding_fields_end_to_end`：真实子进程 `--mcp` 校验 `update`
  schema 含 4 字段，创建两矩形与连线 → `tools/call update` 同请求绑定两端并设 `label` → `list` 摘要与 `full`
  回读 target/anchor → 移动目标保持绑定 → 文本绑 `container_id` 并一步 `undo` 解绑、重新绑定再 `null` 解绑、
  `label` 清空。
- 门禁：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`（零警告）与
  `cargo test --workspace` 全绿（**653 passed, 2 ignored**，较 X3 净增 3 个测试函数）。GUI 实窗连线吸附渲染与
  容器文字排版联动、外部客户端配合锚点数值的手感列入人工复验。

## C2：创建参数与 `update` 字段表对齐（2026-12-29，`e14c8ab` / `b170c13`）

> 契约先行 `e14c8ab`（`specs/mcp-protocol.md` 新增 §7.10，同步更新 §6.2 与 §7.3 的「留给 C2」待办句、
> header 状态与 §8 锚点），实现 `b170c13`（归档为第三个 docs commit）；未 push。MCP 工具总数不变
> （**37 = 手写 7 + ops 30**），`ops::all()` 不变；所有既有创建参数、默认值、返回结构与报错文案保持
> 不变（开放 `add_line` 给 `fill` 仍报原 `requires a closed line` 文案）。至此 **R 路线图下 S（S1–S4）、
> V（V1–V5）、C（C1–C2）、X（X1–X3）既定子批全部闭环**；V3 的 `follow_global_ratio` 按原决策继续暂缓。

- **同源预演而非规则复制（`ops/create.rs`）**：新增 `apply_update_fields(scene, item, req, allowed)`——
  从请求 JSON 筛出该 op 共享字段白名单内的键，非空则 `props::PropPatch::parse` 校验（完全复用 `update`
  的颜色/枚举/范围/可空解析），在 `scene.clone()` 临时 `Scene` 上加入构造好的基础 `item` 并执行
  `props::plan` 返回的全部命令（`cmd.redo(&mut tmp)`），随后**只回读新 item 的最终快照**（含 `link`、
  样式联动、`label`、端点绑定后固化的 `points`/`base_size`/`transform`）。真实会话仍只 push **一条
  `AddItem::new(final_item)`**（无 `skip_first_redo` 陷阱，无多命令入栈）：一次 `undo` 移除整个创建、
  `redo` 恢复全部样式。白名单字段一个未给时直接返回原 item（不克隆 `Scene`），既有调用零开销且行为
  逐字节不变。错误（字段不适用、非法值、绑定目标不存在/不可绑）均在临时场景阶段返回，真实场景 item 数、
  undo 栈深、选区完全不变。
- **8 个纳入 op 的共享字段白名单**（`add_item` 裸 `ItemKind` 逃生舱与批量异构生成的 `add_mermaid`
  明确不纳入；`x`/`y`、`width`/`height`（`add_shape` 里为 `w`/`h` 别名）、`rotation`/`flip_h`/`flip_v`、
  `z_order`/`group` 以及各 op 已由 base 处理的构造参数统一不传给 `PropPatch`）：
  - `add_shape`：`link`、`color`、`dash`、`fill_style`、`sloppiness`、`roundness`（矩形适用，椭圆/菱形
    由 `props::plan` 报 `field 'roundness' does not apply...`）；
  - `add_text`：`link`、`background`、`font_family`、`align_h`、`align_v`（不含 `container_id`：绑定容器
    若引发既有绑定文字重排，其他文字的位置副作用无法随单条 `AddItem` 提交，先建后 `update` 走完整
    `MultiCommand`）；
  - `add_line`：`link`、`color`、`dash`、`fill_style`、`sloppiness`、`label`、`start_binding`、`end_binding`；
  - `add_polygon`：`link`、`color`、`dash`、`fill_style`、`sloppiness`、`label`（闭合多边形不开端点绑定）；
  - `add_elbow`：`link`、`color`、`dash`、`sloppiness`、`label`、`start_binding`、`end_binding`（`roundness`
    沿用 base 参数）；
  - `add_freedraw`：`link`（`color`/`stroke_width` 与 `update` 本已同名同义，走 base）；
  - `add_chart`：`link`、`color`（系列色）、`stroke_width`、`sloppiness`（后三者为 `add_chart` 新增样式入口）；
  - `add_image`：`link`、`opacity`、`grayscale`、`crop`（原图像素坐标 `{x,y,width,height}`）。
- **`stroke` 与 `color` 别名互斥**：`add_shape` / `add_line` / `add_polygon` / `add_elbow` 上同时给非 null
  `stroke` 与非 null `color` 报 `fields 'stroke' and 'color' are aliases here; pass only one` 且不入场景；
  只给 `color` 时由 patch 在临时场景上设置描边色并执行 `update` 同源联动（显式给了 `fill` 时
  `fill_follow_stroke=false` 已就位，填充不随描边变色）。
- **GUI 桥接主题注入防冲突（`preferz_app/mcp_serve.rs`）**：`inject_theme_defaults` 在 `add_shape` 显式带
  非 null `color` 时跳过注入主题 `stroke`（仍补注入缺省的 `stroke_width`），避免代理桥模式下 GUI 自动补的
  `stroke` 与 `color` 误撞互斥规则；`color` 为 null 或缺省时照旧注入主题 `stroke`。`add_mermaid` / `add_text`
  注入逻辑不变。CLI `--help` 创建段同步说明 C2 共享样式/link 字段与 `color` 别名规则。
- **Schema 同源**：`shared_schema` 直接 clone `props::field_specs()` 对应字段 schema 到 8 个创建 op 的
  `inputSchema.properties`（enum/anyOf/范围自动与 `update` 一致；`color` 在允许 `stroke` 的 op 上追加别名
  互斥提示），各 op `description` 列出新增共享字段；未列入白名单的键沿用既有创建契约忽略。

### 测试与门禁（C2）

- core 单测（`ops/tests.rs`）：
  `c2_create_shared_fields_match_update_and_single_undo`（9 组「创建直接带共享字段 vs base 创建后一次
  `update`」的 `link`/`kind`/transform 快照一致对照，覆盖全部 8 个纳入 op 及 `add_shape` 的 `width`/`height`
  别名与 `add_image` 的 `crop`；每组创建栈深 +1、一次 `undo` 移除、`redo` 完整恢复；另覆盖 `add_line` 与
  `add_elbow` 创建即带双端 `start_binding`/`end_binding` + `label` 与两步路径结果一致且一步撤回）与
  `c2_create_shared_fields_validation_atomic_and_schema`（`stroke`+`color` 互斥精确文案、椭圆 `roundness`、
  无填充 `fill_style`、非法 `color`/`link`/`sloppiness`/`opacity`/`crop`、不存在绑定目标、开放线 `fill` 原
  文案等 13 类失败均不改 item 数/undo 深/选区；8 个 op 白名单字段 schema 去 `description` 后与
  `field_specs` 全等，`add_item`/`add_mermaid` 未新增这些字段）。
- GUI 单测（`mcp_serve.rs`）：`theme_defaults_skip_stroke_when_color_given`（只给 `color` 不注入 `stroke`
  且 `stroke_width` 仍注入；`color: null` 或缺省照旧注入主题 `stroke`）。
- 集成（`tests/mcp.rs`）：`c2_creation_style_fields_end_to_end`（`tools/call` 校验 4 个创建工具 schema
  新字段；`add_shape` 带 `color`/`fill`/`fill_style`/`dash`/`sloppiness`/`link` 一步创建并 `list full` 回读，
  一次 `undo` 清空、一次 `redo` 恢复样式与 `link`；`add_chart` 带 `color`/`sloppiness` 创建；`stroke`+`color`
  冲突返回 `isError` 且无残留、后续 `stats` 正常）。
- 门禁：`cargo fmt --all` + `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`
  （零警告）与 `cargo test --workspace` 全绿（**657 passed, 2 ignored**：254 lib + 4 + 18 integration +
  357 core + 24 fileio，较 V4 净增 4 个测试函数）。GUI 实窗代理桥「带 `color` 创建形状」与一步 undo 手感
  列入人工复验。

## E7 拖拽对齐参考线 + 边缘/中心磁吸（2026-12-30）

> 用户点菜实施 E 批次建议项 E7（`plan.md` §E 批次）。未 push。

- **core 新增 L1 planner `preferz-core/src/align.rs`（egui-free）**：`plan_move_snap(moving,
  others, threshold, snap_x, snap_y) -> Option<AlignSnap>`。移动组 AABB 取 left/centerX/right、
  top/centerY/bottom 三组锚点，与其它候选 AABB 的锚点求最小 `|diff|`；并列时同锚点类型
  （left↔left / center↔center / right↔right）优先；命中后按吸附后位置收集所有精确对齐锚点生成
  `AlignGuide { axis: Vertical|Horizontal, pos, start, end }`，同一坐标多条参考线合并跨度。命中但
  修正量为 0（本来就对齐）也返回 `Some`，便于显示参考线。
- **L2 接入（`drag.rs` MoveItems 预览）**：阈值 `ALIGN_GUIDE_THRESHOLD_PX = 6.0` 屏幕像素 ÷ zoom
  换算画布容差；位移超过 `ALIGN_GUIDE_MIN_MOVE_PX = 2.0` 屏幕像素才启用（单击不闪参考线）。候选
  排除移动组 id 与当前选区；Ctrl+拖动复制时原件不在移动组/选区中，仍可作为对齐目标。命中后把
  `snap.delta` 叠加到整组位移并重新落位 `transform.pos`，随后既有 `line_snaps` 端点吸附照常运行
  （端点吸附目标亦排除移动组）。**优先级**：Shift 轴约束 > 对齐吸附——Shift 锁定的那一轴不做对齐
  修正（`snap_x/snap_y` 只放开未锁定轴），避免破坏轴约束。
- **L3 渲染（`render.rs`）**：`PReferZApp.align_guides: Vec<AlignGuide>` 在 MoveItems 拖拽预览中
  更新、`end_drag` 清空；`render_scene` 在多选外框后、端点吸附高亮前用粉色（`255,59,129`）
  1.5px 虚线（`Shape::dashed_line`，5/4）绘制竖直/水平参考线，且仅在 `DragState::MoveItems` 时绘制
  （Esc 等直接清 drag 的取消路径不残留）。
- **测试与门禁**：`align.rs` 8 项单测（边缘吸附与跨度、跨锚点 center→edge、并列同类型优先、阈值
  拒绝、双轴独立与单轴开关、零位移已对齐仍出参考线、同线多候选跨度合并、空候选/禁用轴返回 None）；
  `preferz_app::tests::move_items_snaps_to_alignment_guide_and_clears_on_release`（预览吸附到
  B 左边 x=103 并产生竖直参考线，释放后参考线清空且位置保留）。`cargo fmt --all --check` /
  `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿
  （**666 passed, 2 ignored**：255 lib + 4 + 18 integration + 365 core + 24 fileio，较上批净增 9 个测试）。
  文档同步：`plan.md` §E 批次移除 E7 行并更新剩余建议顺序与标题。

## E7 打磨：缩放对齐 + 主题化选中/参考线配色（2026-12-30）

> 用户反馈「只有移动有对齐，加缩放对齐更实用；参考线紫红太粗太显眼，改低饱和灰；选中 widget 黄色
> 亮色模式看不清」后的第二轮打磨。未 push。

- **core `align.rs` 泛化**：抽出 `AnchorKind { Min, Center, Max }`、`best_anchor_delta(moving_anchors,
  others, threshold, axis)`（并列时同锚点类型优先）与 `collect_anchor_guides(moving, moving_anchors,
  others, axis)`（同坐标合并跨度）；`plan_move_snap` 改为复用二者，行为不变。缩放复用同一套锚点匹配：
  只把被拖边作为 `moving_anchors`，不参与其它边/中心。
- **缩放对齐（`drag.rs` HandleTransform + `snap_scale_drag`）**：仅角点缩放手柄且元素未旋转
  （`sin≈0 && cos>0`）时启用；指针位移 > `ALIGN_GUIDE_MIN_MOVE_PX` 才触发。以起始对角角点 `A` 为
  固定锚点、当前被拖角点 `D` 为移动边，分别求 x/y 轴最小吸附修正；**默认等比缩放**只取偏差较小
  的那一轴并按 `k = (D-A+δ)/(D-A)` 绕锚点同步缩放两轴；**Ctrl 自由缩放**两轴独立吸附；普通元素缩放
  `transform.scale` 并绕锚点补偿 `pos`（`pos' = A + k⊙(pos - A)`，结果会翻转/小于最小尺寸时放弃），
  自由文字缩放相同逻辑但改 `font_size`（clamp 到 `TEXT_FONT_SIZE_MIN..MAX`），最终角点/包围盒按起始
  几何线性推导（不依赖可能未刷新的 `measured_size`）。吸附后按被拖角点生成参考线，释放/取消由既有
  清空逻辑处理。
- **配色调研与主题化 `theme::overlay_palette(dark)`**：用 WCAG 相对亮度实算——旧纯黄 `#FFFF00`
  在亮色画布 `#FAFAFA` 上仅 **1.03:1**（等于看不见），在暗色 `#2D2D30` 上 12.78:1，属暗色专用色。
  新增 `CanvasOverlayPalette { selection, selection_secondary, align_guide }`：
  - 选中框/手柄（单选与多选外框、角点/旋转/端点手柄、段中点次级手柄）：亮色靛蓝 `#5B5BD6`
    （对 `#FAFAFA` 5.14:1）/ 暗色浅靛蓝 `#A8A5FF`（对 `#2D2D30` 6.20:1）；次级手柄亮
    `#9A98E8` / 暗 `#7E7BC4`。参考 Excalidraw 等白板工具的靛蓝选中态，亮暗两套主题均可辨。
  - 对齐参考线：低饱和冷灰（偏蓝）亮 `#667085`（4.77:1）/ 暗 `#8B95A7`（4.55:1），线宽
    1.5 → **1.0px**，虚线 5/4 → **4/3**，替代原紫红 `255,59,129`。
  `transform_handles::render` 新增 `palette` 参数；`render_scene` 统一取 `overlay_palette(ui.visuals()
  .dark_mode)` 供选中框、多选外框与参考线共用；参考线绘制条件扩展为 `MoveItems | HandleTransform`。
  底部 flash 操作反馈浮层文字由硬编码 `LIGHT_GREEN`（亮色弹层上对比度仅 1.36:1，几乎不可见）改为
  与参考线同色的 `overlay_palette(dark).align_guide`，明暗主题下都清晰可读。
- **测试与门禁**：`align.rs` 新增 3 项（拖边吸附、并列同类型优先、只匹配被拖边的参考线）；`theme.rs`
  新增 `overlay_palette_stays_visible_on_both_canvas_backgrounds`（按 WCAG 对比度断言主色/参考线 ≥4:1、
  次级 ≥2:1）；App 新增 3 项（等比缩放吸附到其它项边缘且锚点不动、Ctrl 自由缩放双轴独立吸附、文字
  缩放改字号并吸附）。`cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings`
  / `cargo test --workspace` 全绿（**673 passed, 2 ignored**：259 lib + 4 + 18 integration + 368 core +
  24 fileio，较上批净增 7 个测试）。

## v0.10.0 发版前零散修复与依赖更新（2026-12-29 ~ 12-30）

> 发版对账补记：E7 之后到 v0.10.0 tag 前的零散提交逐条归档（E7 两个提交上文已收录）。

- **超链接角标悬停显示目标（`4839b5a` `feat(gui)`）**：`render_scene` 的链接角标 `↗` 从「仅点击打开」改为
  `on_hover_text(link)`，悬停显示链接内容（URL / 本地路径）；`link_badge_rects` 收集逻辑不变。
  新增 UI 级测试 `ui_level_link_badge_hover_shows_link`（`run_ui_frame` 增加返回本帧 `egui::Shape` 展平结果，
  移入角标后静止等待 tooltip 延时，断言出现含链接文本的 `Shape::Text`）。
- **修复链接输入框 Enter 误触发文字编辑（`f3bcd3e` `fix(gui)`）**：`Ctrl+K` 链接输入框聚焦时按 Enter 确认，
  egui 0.38 单行 `TextEdit` 在 Enter 上主动 `surrender_focus`，同帧 `handle_shortcuts` 抢到同一次 Enter
  进入选中图形的绑定文字编辑（用户报告场景）。`props.rs` 记录本帧链接输入框持焦/刚提交状态，快捷键层跳过
  该次 Enter；新增 UI 级回归测试 `ui_level_link_enter_does_not_start_text_edit`（聚焦输入框 → 输入 URL →
  Enter → 断言链接已写入且 `editing_text` 未启动）。
- **依赖更新（`58fb18d` `chore(deps)`）**：`cargo update` 收掉 uuid 1.30、flate2 1.2 及若干 patch 版本。
- **杂项（`5f75d1f` / `38944d3`）**：`.gitignore` 增 `.winc/` 编辑器目录；`plan.md` 同步 E 批次点菜顺序与
  剩余无头导出缺口描述。
- **文档同步（v0.10.0 发版前）**：`AGENTS.md` 的 MCP 工具数 18 → 37（7 手写 + 30 ops 注册表）；
  `assets/help.prz` / `help-en.prz` 随版本号 bump 重生成（标题显示 v0.10.0）。
- **门禁**：`cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` /
  `cargo test --workspace`（**673 passed, 2 ignored**）全绿；E7 与链接两处 GUI 观感/手感已由用户真机复验通过。

<a id="archive-fcbg"></a>

## 决策点与根因归档（F / CB / G 批次，2026-12-30 自 plan.md 迁入）

> 原列于 `plan.md` 的批次规划与静态审计证据；各批实现与复验记录见上文对应小节，本节只保留拍板结论与根因供回溯。
> 迁移后 `plan.md` 只保留未完成与远期项。

### F 批次：图片体积与保存/渲染性能决策（2026-12-23）

| # | 问题 | 拍板结论 |
|---|---|---|
| F1 | 默认粘贴存储格式 | 保持 PNG 无损；`Ctrl+Alt+C`「粘贴为」提供 PNG / JPEG / WebP(无损) 三选，默认记忆上次选择 |
| F2 | 有损参数 | JPEG q90（与导出同档），透明区垫当前画布底色或白；WebP 仅无损（`image` 0.25 `WebPEncoder` 只暴露 lossless，有损需引 libwebp，暂不引） |
| F3 | 批量转换是否入 undo | 入 undo（只替换 `image_data_cache` 字节、不动纹理/像素缓存，实现为 `ReplacePixmapBytes`，可逆） |
| F4 | 修复优先级 | 先修保存路径（收益最大且无画质代价），再评估缩略纹理 |
| F5 | 目录导出格式选项 | PNG / JPG(q90) / WebP(无损) / 原格式（按存储字节原样写出，扩展名用 `image::guess_format` 推断，推不出回退 PNG 重编码）；不应用灰度/裁剪/透明度；粘贴或转换过的图按当前存储字节格式算 |
| F6 | 导出菜单收敛 | 主菜单直接两条：「导出当前选择为…」（无选中=全部，开 Ctrl+Shift+E 对话框，PNG/JPG/WebP + SVG + 复制到剪贴板）与「导出图片到目录…」（弹窗内选范围 All/Selection/View + 格式四选）；移除 PNG/JPG (All/Selection) 旧项与折叠子菜单；统一走选区光栅化管线 |
| F7 | SVG 导出按钮去留 | 保留。形状为真矢量路径、Pixmap base64 内嵌（裁剪/灰度/透明度支持），文字为 `<text>` 近似且不嵌字体、Frame 跳过；矢量导出待「#18 导出管线重写」再升级 |

### CB 批次：剪贴板粘贴修复（2026-12-24）

**根因（静态代码审计，Win10 实测）**

- **A：内部缓冲 `clipboard_items` 恒优先且永不过期**。`copy_selected` 无条件写内部缓冲（仅单张 Pixmap 时另写系统剪贴板）；`paste_at_pointer` 先调 `paste_internal`，缓冲非空即返回 true，只有缓冲为空才读系统剪贴板；全仓没有机制在外部改写剪贴板后让内部缓冲失效。旧单测 `paste_at_pointer_uses_internal_clipboard_before_system_clipboard` 把这一行为写成了预期。
- **B：`Ctrl+V` 按下沿事件被 egui-winit 0.38 截走**。`Ctrl+V` 按下若命中 `is_paste_command` 即直接发 `Event::Paste`/`PasteImage` 不再发 `Event::Key`（文本与图片都读不到时才按键下发）；应用未消费前两者，只押注释放沿 + 帧末 `i.modifiers`，先松 Ctrl 后松 V 会静默失效，`Win+V` 注入合成按键也受影响。
- **C：系统剪贴板可读格式过窄**。`paste_from_clipboard_as` 只读位图，且 arboard `get_image()` 在 Windows 只认 `CF_DIBV5`（老式 `CF_DIB`/`CF_BITMAP` 直接不可用）；不支持 `CF_HDROP` 文件列表，普通文本被忽略。另更正 F 批次注记：单图复制写入的是未裁剪、未翻转的原始 RGBA，与画布所见不一致。

**决策点**

| # | 问题 | 拍板结论 |
|---|---|---|
| CB1 | 内部缓冲 vs 系统剪贴板优先级判据 | 剪贴板变更令牌比对：Windows `GetClipboardSequenceNumber()`（直接 FFI，零新依赖）+ 抽象 `clipboard_change_token()` 便于注入测试；复制后记录令牌，粘贴时令牌未变 → 内部优先，令牌已变 → 系统优先、无可粘内容再回退内部；无令牌平台降级为失焦清空内部缓冲 |
| CB2 | 系统剪贴板内容扩展顺序 | ① 文件列表 `file_list()` 过滤图片扩展名 → 复用 `start_import`；② `get_text()`：两列数值维持图表浮层，非空普通文本在鼠标处生成自由文本（一条 undo）；③ 位图 → 后台编码管线；④ 都空且内部缓冲非空回退内部；⑤ 都空 → 报无可粘贴内容（文案同步放开到图片/文件/文本） |
| CB3 | `Ctrl+V` 触发通道统一 | 按下沿三态归一（`Event::Paste` / `Event::PasteImage` / 带 `Event::Key` 自带精确 `modifiers` 的按键），去掉释放沿粘贴触发；实现时补「文件列表/空剪贴板按下沿无事件」的释放沿兜底 + `press_consumed` 防双粘；Copy/Cut 同步改用事件自带 `modifiers` |
| CB4 | 复制单图与画布所见一致 | 按当前 `crop` 取 UV 子区并应用 `flip` 后再写系统剪贴板，独立 commit；不烘焙旋转/灰度/透明度（画布内粘贴仍走内部缓冲保留全部属性） |

### G 批次：代码审计 G1 根因与 G6-ICC 已知风险（2026-12-24）

**G1（P0）：打开后普通 `Ctrl+S` 误删 sqlar 图片字节（丢图/错图），四环叠加**

1. `install_loaded_assets()` 为每个 Pixmap 重分配递增 `new_id` 并改写 `item.kind.texture_id`（该字段持久化在 `items.data` JSON）；
2. `finish_load()` 与 `doc_sync.rs` 跟随重载清空 `dirty_images` 且不回填；
3. `start_save_common()` 普通保存只收集 `dirty_images` 字节，只移动图形时为空；
4. `save_scene_shared()` 写入引用新 id 的 items 后删除所有不在 `live_textures` 内的旧 `sqlar` 行 → 新 id 悬空，或撞上别的旧图。

为什么手工测试未暴露：新进程打开无删图缺口的工程时 `next_texture_id` 从 1 递增，恰与旧 `sqlar` 编号 `"1","2"...` 对齐；先导入过图片或历史上删过图（旧编号跳号）才中招。另存为、autosave、MCP `save_path`（全量发字节）不受影响。
最终修法（`57d05b5`）：不再重映射，保留磁盘 `texture_id` 只推进 `next_texture_id` 水位线，副本共享装载，并抽 `collect_save_images` 纯函数补闭环回归测试（原计划的 fileio 增量 API 兜底方案未采用）。

**G6-ICC（风险记录，未做）**：全仓解码走 `image`，不自动应用 EXIF orientation，也不做 ICC→sRGB 转换；EXIF 已在 `da4c434` 处理，ICC 未处理——广色域参考图颜色偏灰、吸色值不准为已知风险；修复需引纯 Rust `qcms` 作为新依赖，待拍板后单独立项。

G2–G8 其余问题的证据与修复见上文「G2–G8 代码审计问题批修（2026-12-24）」节。

<a id="v0-11-0"></a>

## MCP 工具表瘦身 A+B：删 crop/group/z_order 冗余 op + 压缩重复 schema 文本（2026-12-31）

> 动机与实测见 `specs/mcp-protocol.md` §7.11：37 个工具的 `tools/list` 48,827 B（≈12–13k tokens）随每次会话常驻上下文，其中 12.1 KB 是跨工具逐字节相同的字段 schema。

- **B：删除 3 个与 `update` 完全同义的 op**：`ops/organize.rs`（`group` / `z_order`）整文件删除，`ops/pixmap.rs` 只留 `normalize`（删 `crop`）；`crop` / `group` / `z_order` 的 JSONL 命令与 MCP 工具同步消失，改走 `update.crop` / `update.group` / `update.z_order`（共用同一 `props::plan_*`，行为等价）。工具 37 → 34、ops 30 → 27。
- **A：压缩重复字段描述**：`props::field_specs` 中跨工具重复的字段描述缩短（start/end_binding、label、crop、container_id、x/y、link、width/height、labels/values、arrows、fill_style、stroke_width）；`ids` 共享描述（15 处）、`update` 与 `screenshot` 描述缩短；`add_*` 描述不再重复列举 schema 已声明的共享字段名。字段名/枚举/默认值不变。
- **实测**：debug 二进制 `--mcp`（initialize + tools/list）响应 48,827 → **43,157 B（-11.6%）**；其中 B −2.56 KB、A −3.11 KB。
- **测试**：删 ops 中 crop / group / z_order 专属测试（行为仍由 `rpc/update.rs` 的 `pixmap_crop_*` 与 `z_order_and_group` 覆盖）；`tests/mcp.rs::ops_registry_tools_end_to_end` 的 crop / z_order 改走 `update` 字段（含越界报错、同值 no-op `changed:false`、一步 undo）；计数断言 37/30 → 34/27。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿。
- **未做**：C（`add_*` 10 个创建工具合并为 `add` + `kind`）待拍板；D（广泛子命令化）不推荐。

## MCP 工具表瘦身 C：10 个 `add_*` 创建工具合并为 `add` + `kind`（2026-12-31）

> 动机与完整决策见 `specs/mcp-protocol.md` §7.12（C1 平铺 union，不做兼容别名）。

- **合并**：`add_shape` / `add_text` / `add_chart` / `add_image` / `add_line` / `add_polygon` / `add_elbow` / `add_freedraw` / `add_mermaid` / `add_item` → 单一 `add`（`kind` 必填枚举 + 平铺 union schema）+ `add_raw`（`item` 原始 ItemKind JSON，唯一 Frame 创建入口）。工具 34 → 26（7 手写 + 19 ops 注册表），JSONL 命令同步收敛。
- **schema**：`add` 的 `properties` = `kind` + 9 个 kind 专属字段（`shape`/`w`/`h`/`points`/`pressures`/`data`/`path`/`mermaid`）+ 29 个共享字段（直接从 `props::field_specs()` clone，与 `update` 同源），`required: ["kind"]`，`additionalProperties: false`。kind 专属必填条件写进描述并由运行期严格校验：每 kind 有允许字段集，越界报 `field '<name>' is not supported for kind '<kind>'`，旧别名附 `use 'color'/'w'/'h' instead`。
- **删除旧别名**（无兼容层）：`stroke` → `color`（含 mermaid）、`width`/`height` → `w`/`h`、shape 值 `rect`/`circle` → `rectangle`/`ellipse`（报 `unknown shape '<x>' (supported: rectangle, ellipse, diamond)`）。
- **共享字段走 C2 预演**：创建时在 `scene.clone()` 临时场景上用 `props::PropPatch::parse` + `props::plan` 预演、`cmd.redo` 回读最终 item，真实会话只 push 一条 `AddItem`（单条 undo）。
- **GUI 桥接**：`mcp_serve.rs::inject_theme_defaults` 改按 `add` + `arguments.kind` 分流（`text` 注 `color`；`shape`/`mermaid` 注 `color` + `stroke_width`；其它 kind 原样透传）。
- **实测**（debug 二进制 `--mcp`，initialize + tools/list）：43,157 → **32,313 B（-25.1%；相对最初 48,827 B 为 -33.8%）**；`add` 7,831 B（desc 880 + schema 6,844），`update` 7,641 B。
- **测试**：新增 `rpc/tools.rs::add_schema_matches_implementation`（`required`/kind 枚举/9 个最小参数用例 dispatch 成功/别名不在 schema）；`ops/tests.rs` 校验每 kind 字段白名单越界与错误提示、schema 共享字段与 `field_specs()` 去 description 后全等；`dispatch.rs` 别名拒绝用例与 `add_raw` 转义舱；`mcp_serve.rs` 主题注入用例按 kind 重写。非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿。
- **文档**：spec §5/§7.3/§7.9–§7.12/§8、AGENTS.md、README、plan.md、CLI 模块文档、`gen_help_doc.rs`（帮助文档工具清单随 `assets/help*.prz` 重生成）。
- **兼容性**：**breaking**（MCP 工具名与参数变更，无别名）；仓库内无 skill/脚本引用旧工具名；下版本 release note 需标注。

## 应用图标改版：深色圆角底板 + 白描边（2026-12-31，`7b2ac3b`）

- 底板由留白图标改为深色圆角方（`#1a1a1a`，圆角半径 = 画布 22.5%）+ 白色描边（stroke 3、inset 1.5）；图钉 glyph 去除模糊阴影，按自身包围盒居中「Z + 图钉」。
- 重生成 `assets/icon.png`（256）、`assets/icon.ico`（16–256）与 `assets/icon.icns`（Big Sur 网格，主体 824/1024）；欢迎页 logo 运行时以实时 `icon.png` 纹理替换画稿 pixmap。

## 交互增强批次 T1–T4：文字换行、混选分区属性、群组缩放旋转、跨实例剪贴板（2026-12-31）

> 来源：用户试用反馈与追加需求；拍板记录原在 `plan.md`（`62a836e`），本节归档实现。原「按类别全选」由 T2 覆盖诉求，已取消。未 push。

- **T1 文字编辑换行**（`09af178`）：自由文本与形状绑定文字语义统一——裸 Enter 提交、`Ctrl+Enter` 插入硬换行、`Esc` 取消。两者改用 `TextEdit::multiline` + `return_key(Ctrl+Enter)`；自由文本加自定义 `layouter`（`LayoutJob::simple` 的 `wrap.max_width = f32::INFINITY`）禁用软换行，与画布渲染一致；业务层经 `take_plain_enter` 从 `InputState` 消费裸 Enter，防同帧 `Action::EditText` 重进编辑。新增 ui 级测试 `ui_level_free_text_ctrl_enter_newline_enter_commits` / `ui_level_bound_text_enter_commits_and_ctrl_enter_newlines`（`run_ui_frame` 合成按键）。
- **T2 右侧栏跨类型多选分区**（`9ec9c7a`）：去掉 `props.rs` 的 `families>=2` 早退；跨类型混选时顶部保留公共属性节（颜色 / 线宽仅当所有选中类型都支持），各类型节隐藏已被公共节上提的同名属性（`CommonPropOverrides`）；形状绑定文字并入跨类型文字节，改字号同时改形状内文字；沿用 D3 交集语义与既有批量 apply（单条 undo）。单测 `common_overrides_promote_only_props_supported_by_all`、`bound_text_of_selected_shape_joins_text_section`。
- **T3 多选/编组统一缩放与旋转**（`10aa2c4`）：core 新增 egui-free `group_transform.rs`（`visual_bounds` / `bounds_center` / `plan_group_rotate` / `plan_group_scale`），`ops/transform.rs` 的批量 `rotate_run` / `scale_run` 改为复用之（GUI 与 MCP 共享同一套数学）；多选覆盖层 4 角等比缩放手柄 + 旋转手柄（`transform_handles.rs` 新增 `group_can_rotate` / `group_handle_layout` / `group_handle_hit_test`；选区含 Frame 时无旋转手柄、只保留移动 + 缩放；Shape 放开旋转）；`DragState::GroupTransform` 快照起始 transform / font_size / AABB，每帧从起点重算并 `resolve_bindings`，释放打包 `MultiCommand`（`TransformItem` + `SetTextStyle(preview_applied)`），零位移不建命令；自由文字缩放改 `font_size`（钳制范围），绑定文字不参与群组变换。测试：core 3 项 + GUI `group_scale_drag_scales_shapes_and_free_text_with_undo`、`group_rotate_drag_orbits_items_with_undo`、`group_transform_zero_movement_creates_no_undo`。
- **T4 跨实例复制粘贴**（`9c40cd3`）：新增 `crates/preferz/src/clipboard_items.rs`——Windows 自定义剪贴板格式 `PReferZ.Items`（raw Win32 `RegisterClipboardFormatW` / `OpenClipboard` / `SetClipboardData` / `GetClipboardData`；沿用 `clipboard_token.rs` 的零依赖 FFI 风格）。载荷 = `[u32 LE header_len][header JSON {version, items, images:[{texture_id, len}]}][图像原始字节顺序拼接]`，版本不识别 / 越界截断返回 `None` 回退既有链路。复制侧 `store_copied_items` 对所有元素 / 多选写入自定义格式（图片字节优先 `image_data_cache` 原字节，缺失回退 RGBA 编码 PNG）；单张图片仍先用 arboard 写系统位图，再**不清空**追写自定义格式（无位图时先清空旧系统内容）；粘贴侧 `try_paste_system` 最先探测自定义格式 → `paste_external_items` 为每张内嵌图分配新 `texture_id` 并重建纹理 / 字节 / RGBA / 尺寸缓存与 `dirty_images`、推进 `next_texture_id` → 复用 `duplicate_items`（新 UUID + 组 / 容器 / 连接线重映射）+ `AddItems(preview_applied)` 单条 undo，落位对齐鼠标。非 Windows 退化为现状；剪贴板令牌优先级状态机未改。单测：codec 往返 / 无图 / 损坏与版本拒绝、`encode_clipboard_payload` PNG 回退、`paste_external_items` 重映射与缺图丢弃；另加 `#[ignore]` 真实剪贴板往返测试（本机 Windows 手动跑通：位图保留 + 追写自定义格式，无位图复制清空旧位图）。单测默认屏蔽真实系统剪贴板读写（防污染用户剪贴板与并发用例序列号互扰），由该 `#[ignore]` 用例显式放开。
- **门禁**：非沙箱 `cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace` 全绿（**689 passed, 3 ignored**：275 lib + 4 bin + 18 integration + 368 core + 24 fileio）。
- **已人工复验**（2026-12-31，Feihei `cargo run` 确认通过）：T1 编辑框换行与提交手感、T2 图文混选右栏分区批量改属性、T3 多选缩放 / 旋转（含 Frame 选区）、T4 双开两实例互拷互粘（图片 / 多选 / 编组 / 绑定文字）与单图粘到外部应用。

## 窗口标题同步文档路径与状态（2026-12-31，`adc51bc`）

- `ui()` 每帧顶部据 `current_file` / `dirty` / 只读状态计算窗口标题，仅在变化时发 `ViewportCommand::Title`。格式 `[* ]{文件名} — {所在目录} — PReferZ`，只读模式追加 `[只读]` / `(Read-only)` 后缀；未命名档用 i18n `Untitled` / `未命名` 文案；帮助窗口保持 `PReferZ Help`。
- 新增 i18n 键 `WindowTitleUntitled` / `WindowTitleReadOnly`；纯函数 `window_title()` 单测 + kittest ui 级测试（断言 `Title` 命令只在变化时发出）。
- **已人工复验**（2026-12-31，Feihei `cargo run` 确认通过）。

## 反馈入口、诊断信息与 issue 模板（2026-12-31，`e9c828c` / `ddeacb4`）

- 主菜单「设置」下新增「反馈与建议」（i18n `T::Feedback`），点击经 `link::feedback_url()`（`{CARGO_PKG_REPOSITORY}/issues/new/choose`）打开仓库 issue 选择页后收起菜单；锁定态精简菜单刻意不加。关于窗口增加同名反馈链接。
- 关于窗口新增「复制诊断信息」按钮：`ctx.copy_text(diagnostics_info(self.lang))` + flash 提示；输出 `PReferZ {ver}\nOS: {os} ({arch})\nLanguage: {en|zh-CN}`，`diagnostics_info` 为 mod.rs 顶层纯函数。
- 预留 `link::DONATE_URL: Option<&str> = None`（关于窗口 `if let Some` 条件渲染「支持 PReferZ」）；调研结论：GitHub Sponsors 不支持中国大陆个人，首选爱发电；当前不显示入口。
- `.github/ISSUE_TEMPLATE/{bug_report.yml,feature_request.yml,config.yml}`：英文 issue forms，`config.yml` 关闭空白 issue。
- 测试：`diagnostics_info_lists_version_os_and_language`、`feedback_url_points_to_issue_chooser`；新增 i18n 键 `Feedback` / `AboutCopyDiagnostics` / `AboutDonate` / `FlashDiagnosticsCopied`；fmt / clippy / workspace 测试全绿。

## 欢迎页手绘示意稿（2026-12-31，`5b9e8ea`）

- 首次空白欢迎页由文字列表改为只读手绘标注示意稿：新增 `assets/welcome.prz`（中文）与 `assets/welcome-en.prz`（英文，修正 seleted→selected），经 `build.rs` deflate 嵌入、`lib.rs` `welcome_doc_prz_bytes` 解压。
- 新增 `preferz_app/welcome.rs`：首次空场景懒加载只读 WelcomeDoc（不进 Session / undo，画布有内容即消失）；按 1920×1040 基准三区锚定——左栏注记锁左上并按窗高整体等比缩小防撞 HUD，中央 logo / 标题 / 提示水平居中且保持相对中心偏移（logo 用内嵌 `icon.png` 实时纹理替换画稿 pixmap），右栏虚线框锁右缘、高度随窗拉伸、文字框内居中换行；最近文件列表接手绘提示下方并避让右栏。
- 删除 `mod.rs` 旧 `render_welcome_page` 及被取代的 `welcome_icon_does_not_overlap_title`；新测试 `welcome_docs_embed_layout_convention_for_both_languages`、`welcome_renders_anchored_without_overlap`（800×600 / 1200×800 / 1920×1040，中英）。

## MCP 描述文案二轮瘦身（2026-12-31）

> 只改工具/字段 `description` 文字，不动 schema 结构、字段名、枚举、默认值、校验与行为（spec §7.13）。

- 压缩 `add`/`update`/`viewport`/`present`/`select`/`paste`/`copy`/`export`/`frame_preset`/`normalize`/`list`/`save`/`arrange`/`rotate`/`scale`/`flip`/`open` 等工具描述：删除与 schema 字段描述重复的信息，保留边界规则、默认值、幂等、undo 步数与返回结构。
- 收紧 `start_binding`/`end_binding`（439/437 → 349/347 B，add/update 各一份）、`x`/`y`、`crop`、`label`、`container_id`、`width`/`height`、`export.ids` 字段描述。
- 实测 `tools/list`（debug `--mcp`）：32,313 → **29,858 B（-7.6%）**；工具描述 -1,907 B、schema -547 B；相对最初 48,827 B 为 -38.9%。工具数仍 26。
- 未做：`$defs`/`$ref` 结构去重（与 C1 平铺 union 决策冲突，客户端兼容不确定）、`readOnlyHint:false` 等微项。

## CI 修复：Linux clippy dead_code（2026-12-31，`a3c295d`）

- 推送后 CI run #50（`234b223`）`Lint` 在 ubuntu 失败：`CLIPBOARD_FORMAT_NAME`（lib）与 `test_gate::ForceGuard` / `test_gate::force`（lib test）只被 `cfg(target_os = "windows")` 的 imp / Windows 专用 `#[ignore]` 用例引用，非 Windows 编译触发 `dead_code` 并被 `-D warnings` 判错（T4 `9c40cd3` 引入）。
- 修复：三者补 `#[cfg(target_os = "windows")]`（纯门控、零行为变化）；Windows 本地 fmt / clippy / workspace 测试全绿，push 后 CI run #51 通过。
