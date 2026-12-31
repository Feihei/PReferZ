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
> 章节已清空（归档见 CHANGELOG）；2026-12-31 交互增强批次 T1–T4 与窗口标题已人工复验清空，
> 本文件只保留下列未完成与远期项。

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
