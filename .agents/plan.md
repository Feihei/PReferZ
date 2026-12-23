# PReferZ Roadmap（plan.md）

> 本文档是 PReferZ 的**前瞻路线图**：只保留**未完成**与**远期**两类内容；
> **已交付内容的唯一归档在 [`CHANGELOG.md`](CHANGELOG.md)**（含每项的实现要点、测试、复验与
> 决策点）。设计规格见 [`specs/`](specs/)，架构决策见 [`adr/`](adr/)。
>
> 工作流惯例：**规划文档先提交，实现拆独立 commit**（Conventional Commits）；质量门槛
> `cargo fmt --check` / `clippy -D warnings` / `cargo test --workspace` 全绿**且**人工 `cargo run`
> 确认观感，才算交付。**一条已交付项从本文件清空的条件**：质量门全绿 + commit 落库 +
> CHANGELOG 有对应小节（并标注复验日期）。`plan.md` 的「待人工复验」清单已于 2026-09-28
> 全部通过并清空（见 CHANGELOG §人工复验清账）；2026-10-09 二次清账：#17 批次 C、
> #20、#6 元素超链接复验通过并归档；2026-11-16 三次清账：egui/eframe 0.37 升级与
> rusqlite 0.42 / rfd 0.18 升级的 GUI 侧复验通过；2026-12-16 四次清账：egui/eframe 0.38.1
> + rusqlite 0.44 升级的 GUI 侧复验通过（plan.md 该章节就此清空）。

**整体目标**：BeeRef 的 Rust 精神继承者——启动更快、包更小的极简参考图聚合桌面应用（egui + eframe），交互向 Excalidraw 对齐。

---

## 状态图例

- ✅ 已完成并已归档（→ CHANGELOG）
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

## egui/eframe 0.37 升级：人工复验通过（2026-11-05 交付，2026-11-16 清账）

> 代码已交付并归档（见 CHANGELOG §依赖大版本升级：egui/eframe 0.36 → 0.37）；
> headless 测试覆盖不到以下 GUI 侧行为，需人工 `cargo run -p preferz` 过一遍。
> **2026-11-16 全部通过**（含同批 rusqlite 0.42 / rfd 0.18 升级的文件对话框 /
> 导出 / 拖放粘贴复验，见 CHANGELOG 各节「已人工复验」标注）。

- [x] GUI 启动与首屏渲染正常（glow 后端、窗口缩放/拖动）
- [x] 思源黑体 + 851 手写体字形显示正常（0.37 字体栈 `FontData` 结构重写）
- [x] TextEdit 复制 / 粘贴正常（0.37 起 eframe `clipboard` feature 须显式开）
- [x] 界面图标 emoji 恢复单色（已开 `egui/monochrome_emoji_fonts`；若有零星 emoji 仍彩色，说明该字符不在内嵌单色字体覆盖范围）
- [x] MCP `screenshot` 工具实测回图（0.37 改为 `Context::request_screenshot` 回调链路）
- [x] 滚轮缩放文字密集文档（`assets/help.prz`）手感：已实现字号量化（1% 对数栅格，实测重排成本 ~7.4 → ~1.8 ms/帧），需人工确认视觉上无字号跳变

---

## egui/eframe 0.38.1 + rusqlite 0.44 升级：人工复验通过（2026-12-16 交付并清账）

> 代码已交付（`98585c5` 兼容更新 → `b869ac7` rusqlite → `6121f1f` egui/eframe），
> 见 CHANGELOG §依赖大版本升级：egui/eframe 0.37 → 0.38.1 + rusqlite 0.42 → 0.44。
> **2026-12-16 全部通过**（Feihei `cargo run -p preferz` 逐项确认，无回归）。

- [x] GUI 启动与首屏渲染正常（glow 后端；欢迎页 logo 正常显示——`ColorImage` 改为 `from_rgba_unmultiplied` 构造）
- [x] 思源黑体 + 851 手写体字形正常，多字号混排的文字渲染速度/观感无回归
- [x] TextEdit 单行垂直居中与像素网格吸附后的观感正常（文本编辑覆盖层 / 属性面板输入框 / 调色板）
- [x] 滚轮缩放文字密集文档（`assets/help.prz`）手感与字号量化效果无回归
- [x] MCP `screenshot` 工具实测回图（`encode_screenshot_png` 改用 `width()/height()/pixels()`）
- [x] 离屏导出（PNG/SVG）与预览正常（`offscreen.rs` 字体图集与像素读取改用公开 API）
- [x] `.prz` 打开/保存/内嵌 help 加载正常（rusqlite 0.44 / bundled SQLite 3.55.0）

---

## 多进程同文档防护（ADR-0009）：人工复验通过（2026-12-21 交付）

> 决策见 [`adr/0009-multiprocess-same-document-readonly.md`](adr/0009-multiprocess-same-document-readonly.md)：
> 先开者持写权（OS advisory 锁，边车 `.prz.lock`），后开者**软只读** + 对磁盘变化**跟随同步**。
> 已交付 T1–T6：锁基础、软只读 UI、跟随同步、只读打开、headless/MCP 同仲裁、保存前磁盘签名兜底；双进程人工复验通过。

- [x] **T1 锁基础**（`b193c63`）：`preferz-fileio` 新增边车锁（`File::try_lock` 排他 / `try_lock_shared` 共享，内容仅写 pid/时间戳供文案）；App 会话级持有锁句柄至关闭/切文件；单测覆盖同进程双句柄互斥、释放后可再获
- [x] **T2 后开软只读 UI**（`514d043`）：只读横幅 + 一次性提示（i18n 中英）；`Ctrl+S` 拦截弹窗「另存为 / 放弃改动 / 重新检测」；释放后就地升级可写，但只读期间磁盘已变且本地 dirty 时升级前先提示（重新加载 / 另存为）；只读窗口本地草稿 autosave 写 `.prz.ro-autosave-<pid>`，`newer_autosave_for` 不认它（2026-12-21 人工复验通过：弹窗行为正确）
- [x] **T3 跟随同步**（`692a85f`）：签名检测（mtime+size+SQLite 文件头 offset 24 change counter，1s tick + 获焦即时）；签名连续两次稳定（~200–500ms）才重载；后台走完整 load 管线，失败退避不破坏画面；clean 自动重载 / dirty 弹三选一；保留 viewport 与仍在的选中项、清 undo 栈、避让拖拽/文本编辑（2026-12-21 人工复验通过）
- [x] **T4 只读打开**（`55eeb95`）：`PrzFile::open_read_only` 用 `SQLITE_OPEN_READ_ONLY`（GUI 加载/跟随重载/MCP open 共用；文件不存在直接报错不建空文件；列完备时只读连接拒绝写入且不改写文件），旧文件缺 `group_id`/`link` 列时退回普通 open 就地补列
- [x] **T5 headless/MCP**（`95f772f`）：rpc 层引入 `RpcError{code}`，失败响应附加 `"code"` 字段（`document_busy`）；`CliDoc` 打开即取排他写锁并持有到 `new`/切文档/进程退出，被占→只读态（读命令照常放行；`save` 写回当前文档或另存为到被占路径返回结构化 busy、不覆盖不改写文件），另存为新路径成功才切锁；`CliDoc` 加载改 `open_read_only`、保存改每次重开连接（同 GUI）；GUI 侧 `GuiDoc` 的 MCP `save` 同仲裁（只读窗口写回 busy、另存为先取目标锁），`reset` 复用 `reset_canvas` 释放锁；`acquire_lock_state`/`document_busy_error` 抽到 `readonly.rs` 共用。备注：会话持锁模型下写者持排他锁期间共享锁必不可得，只读观察者不再额外持共享锁（读盘走 `SQLITE_OPEN_READ_ONLY`）
- [x] **T6 保存前磁盘签名兜底**（`1910489`）：GUI `save_file` 写回当前文档前比对 `DiskSig`（mtime+size+SQLite change counter）与基线（打开/上次保存/跟随重载/autosave 恢复时记录），变了弹 `ReadOnlyPrompt::SaveConflict` 三选一「覆盖保存 / 另存为 / 放弃并重载」（覆盖绕过校验直接 `start_save`；重载取消挂在保存流程上的关闭/新建请求；Esc 取消并清 `pending_save_prompt`；保存提示弹窗在其它弹窗打开时隐藏避免叠窗）；GUI 保存成功后推进基线；headless `save` 与 GUI MCP `save_path` 命中时返回结构化 `code = document_changed`（重开或另存为）；基线缺失（未知）不拦截
- [x] **人工复验**（2026-12-21 通过）：双进程打开同一 `.prz`——后开者只读横幅/保存被拦、先开者保存后只读窗口自动刷新、只读窗口 dirty 时不被静默重载、先开者退出后升级可写、两进程 autosave 不互踩；保存前磁盘签名兜底三选一弹窗行为正确

---

## 图片体积与保存/渲染性能（规划中，2026-12-23 立项）

> 背景：`.prz` 内粘贴数张 10MB 级 PNG 后保存慢、拖动画布发卡；用户希望评估图片格式（PNG/JPEG/WebP）
> 与「粘贴为 xx 格式」（Ctrl+Alt+C，仿 PowerPoint）。现状事实（代码核对）：
>
> - **文件导入**（`background_ops.rs::start_import`）原样入库 `std::fs::read` 字节（png/jpg/bmp/webp/tiff 均保留原格式）；
>   **剪贴板粘贴**（`file_io.rs::paste_from_clipboard`）arboard 只给原始 RGBA，后台固定重编码为 PNG 入库（无原格式概念）。
> - **画布单图 Ctrl+C**（`actions.rs::copy_pixmap_to_system_clipboard`）写系统剪贴板的是原始 RGBA 位图（CF_DIB），
>   资源管理器 Ctrl+V 存成 PNG 是系统/资源管理器的固定行为，与原件格式无关。
> - **保存慢**：`PrzFile::save_scene` 每次 `INSERT OR REPLACE` 全部图片字节（sqlar 不压缩，sz=原始长度）、
>   全量清空重插 items、事务外无条件 `VACUUM`；`start_save_common` 每次克隆全部图片字节；默认 1 分钟空闲 autosave。
> - **拖动卡**：渲染只用解码后的全分辨率 RGBA 纹理画 mesh quad（`render.rs`），与容器格式无关；
>   每帧成本固定，卡在显存/内存（`rgba_pixel_cache` 一份全尺寸 RGBA、`texture_cache` 一份 GPU 纹理，
>   灰度再一份）与保存时的后台磁盘 IO，不是 PNG 解码（解码只在导入/打开时发生）。
> - **导出菜单现状**（`context_menu.rs`）：
>   - `PNG (All)...` / `JPG (All)...`：整张画布**合成**为单张图（`export_scene_to_file`，JPG q90）；
>   - `PNG (Selection)...` / `JPG (Selection)...`：同上，仅选中项；
>   - `全部图片...` / `仅选中图片...`：逐个 Pixmap 按原始分辨率**重编码为 PNG** 写入选定目录（丢弃原格式，非原格式导出）；
>   - `Ctrl+Shift+E` 导出选区对话框：预览 + 透明底开关，按钮 PNG / SVG / 复制到剪贴板（合成单张，无「selection as...」菜单项）。

**决策点（待拍板）**

| # | 问题 | 倾向 |
|---|---|---|
| F1 | 默认粘贴存储格式 | 保持 PNG 无损不变；`Ctrl+Alt+C`「粘贴为」提供 PNG / JPEG / WebP(无损) 三选，默认记忆上次选择 |
| F2 | 有损参数 | JPEG q90（与现有导出同档）；透明区垫当前画布底色或白；WebP 仅无损（`image` 0.25 `WebPEncoder` 只暴露 lossless，有损需引 libwebp，暂不引） |
| F3 | 批量转换是否入 undo | 入 undo（`ConvertPixmapFormat` 命令只替换 `image_data_cache` 字节，不动 `texture_id`/纹理/像素缓存，可逆） |
| F4 | 保存层修复优先级 | 先修保存路径（收益最大且无画质代价），再评估缩略纹理 |
| F5 | 目录导出的格式选项 | PNG / JPG(q90) / WebP(无损) / **原格式（按 `image_data_cache` 存储字节原样写出，不重编码）** 四选；原格式扩展名用 `image::guess_format(bytes)` 推断（png/jpg/gif/webp/bmp/tiff/avif 等），推不出时回退 png 重编码；剪贴板粘贴/转换过的图按“当前存储字节”的格式算（粘贴即 PNG、转换后即目标格式）；不应用灰度/裁剪/透明度（与现有目录导出行为一致） |
| F6 | 导出菜单收敛为两项（2026-12-23 用户提议；`5c35e50` 扁平化） | 主菜单直接展开两条：①「导出当前选择为…」（无选中=全部，开 Ctrl+Shift+E 对话框，格式 PNG/JPG/WebP + SVG + 复制到剪贴板）②「导出图片到目录…」（范围弹窗内三选 All/Selection/View + 格式四选 PNG/JPG/WebP/原格式再选目录）；移除 PNG/JPG (All/Selection) 四项、旧「全部图片...」项与折叠子菜单 |
| F7 | SVG 导出按钮去留（2026-12-23 用户拍板保留） | 对话框保留 SVG 按钮。现状：形状为真矢量路径、Pixmap base64 内嵌（裁剪/灰度/透明度支持），文字为 `<text>` 近似且不嵌字体、Frame 跳过——已知取舍，后续矢量导出按「#18 导出管线重写」再升级 |

**F6 实施前置（把 Ctrl+Shift+E 对话框升级为唯一合成图出口）**

- 无选中时不再只弹提示：`open_export_selection_dialog` 接收空选区 → 快照整场景作为导出项（与旧 PNG/JPG All 语义一致，含绑定文本）
- 对话框格式统一为 **PNG / JPG / WebP(无损)** 三档 + 保留 SVG 按钮 + 保留「复制到剪贴板」（系统剪贴板仍是 RGBA 位图，无容器格式）；JPG 透明底勾选时不可用或垫白/当前画布底色
- WebP 编码用 `image::codecs::webp::WebPEncoder::new_lossless`（只支持无损，`image 0.25` 未暴露 lossy；有损需引 libwebp，暂不引）
- 输出尺寸/管线统一：旧 `export_scene_to_file(Png/Jpeg)` 与选区光栅化是两条管线，收敛后统一走选区光栅化（或保留单一共享实现），删除 `ExportFormat::{Png,Jpeg}` 直出菜单路径（枚举可保留供内部/测试，新增 `WebP` 变体）
- 目录导出项：无选中 = 全部 Pixmap（现 `start_export_images_dialog(ctx, false)`）；先弹格式选择（PNG/JPG/WebP/原格式）再选目录，输出文件扩展名与所选格式一致；JPG 无 alpha 需垫底色；「原格式」直接把 `image_data_cache` 字节写入（不重编码，需 `image_data_cache` 传进导出 entry 或在 `start_export_images_to_dir` 收集）；文案改为「导出选中图片到目录…」/「Export Selected Images…」，避免与「选区合成图」混淆；选区里没有 Pixmap 时保持既有提示
- i18n：删除 `ExportPngAll`/`ExportJpgAll`/`ExportPngSelection`/`ExportJpgSelection`/`ExportAllImages`/`ExportSelectionImages` 旧项，新增两项文案（中英）与格式选项文案

**分批实施**

- [x] **F-A 保存路径去重复写**（`99ba2bd`）：`save_scene` 仅在字节变化时重写 sqlar（按 `sz`+内容/脏集合判定）；去掉每次保存的无条件 `VACUUM`（改 `PRAGMA auto_vacuum=INCREMENTAL` + 仅在删除后 `incremental_vacuum`，或按需手动 VACUUM）；`images` 改共享切片/`Arc<Vec<u8>>` 省掉每次保存的全量克隆；`start_save_common` 不再逐张 clone
- [x] **F-B 拖拽卡顿治理**（`99ba2bd`）：渲染用降采样预览纹理（按显示尺寸/上限 e.g. 2048 生成，缩放时按需重建），导出/取色/灰度继续用原始 RGBA；`.prz` 打开时图片解码移出 UI 线程（或延后到后台逐张上传）
- [x] **F-C 粘贴为格式（Ctrl+Alt+C）**（`99ba2bd`）：`Action::PasteAs` + 键位（Ctrl+Alt+C 当前无冲突），弹出/循环格式选择（PNG / JPEG / WebP 无损），复用 `paste_from_clipboard` 的后台线程编码路径，改选编码器；i18n 中英文案
- [x] **F-D 画布内批量转换**（`99ba2bd`）：右键菜单对选中 ≥1 个 Pixmap 提供「转换为 PNG/JPEG/WebP」；后台线程重编码选中图，完成后一条 undo 命令替换字节；Flash 提示新体积/节省比例；有损转换提示不可逆（原字节保留在 undo 栈）
- [x] **F-E 导出菜单收敛（F6/F7）**（`99ba2bd`）：主菜单导出区只留「导出当前选择…」（开 Ctrl+Shift+E 对话框，无选中=整画布；格式 PNG/JPG/WebP 无损 + 保留 SVG + 复制到剪贴板）+「导出选中图片到目录…」（无选中=全部图片；先选格式四选 PNG/JPG/WebP/原格式再选目录，文件名扩展名随格式；原格式直写存储字节不重编码）；升级对话框无选中语义、统一合成导出管线、清旧 i18n 键并补中英文案；重跑相关单测
- [ ] **F-F 人工复验**：多张大图保存耗时前后对比、拖动/缩放帧率、粘贴为各格式后文件大小、批量转换 undo/重开一致性、导出两项（有/无选中、PNG/JPG/WebP/SVG/复制到剪贴板、目录四格式含原格式）行为

---

## 远期 / 未决

> 详细记录在本地 `.issues/issues.md`（gitignore 排除、不入库）。

- [ ] ttf 字体体积优化（内嵌字体 deflate 压缩已做，全量子集是否够用待评估）
- [ ] 放弃 `.bee` 兼容后可做的架构简化盘点（`PrzFile` 命名与 `prz.rs` 路径已改，schema 简化空间待盘）
- [ ] 视口裁剪已有，LOD 缩略图（Phase 5+）待评估
- [ ] CLI 命令扩展（V1 已于 2026-10-14 交付、`--mcp` stdio MCP
      服务器已交付（双栈协议 + add_mermaid/add_chart 工具，见 CHANGELOG）、
      GUI 内嵌监听 + `--mcp` 代理桥接已交付（2026-10-15，工具实时操作已打开
      窗口的画布；图片类操作仍不支持））：
      set_style / transform（旋转/缩放/绝对定位）、编组（group/ungroup）、
      z 序调整、连线与绑定创建；headless PNG/SVG 导出（硬点：渲染在 binary
      层 egui Context，需先抽离或接 `Shape::Callback` 离屏上下文）
