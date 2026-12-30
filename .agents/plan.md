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
> + rusqlite 0.44 升级的 GUI 侧复验通过（plan.md 该章节就此清空）；2026-12-25 五次清账：图片侧栏格式入口与右键「重置图片」（含转换重入防护）P-V 5 项复验通过并清空（见 CHANGELOG）；同日六次清账：CB4 单图复制按所见 crop/flip 导出（CB-C-V 3 项）复验通过，CB-C 条目从 `plan.md` 清空（CB1–CB4 决策与根因记录保留备查，至此 CB 批次全部闭环）。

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
- [x] **F-F 人工复验（2026-12-24 通过）**：多张大图保存耗时前后对比、拖动/缩放帧率、粘贴为各格式后文件大小、批量转换 undo/重开一致性、导出两项（有/无选中、PNG/JPG/WebP/SVG/复制到剪贴板、目录四格式含原格式）行为

---

## 剪贴板粘贴修复（CB 批次，2026-12-24 用户实测反馈立项，CB1–CB3 已拍板）

> 用户实测（Win10）：① 在画布上复制图片后，再到外部复制图片到系统剪贴板，回画布按
> `Ctrl+V` 只粘贴原先画布复制的图片；② `Win+V`（Windows 剪贴板历史）选中后好像也不起作用。
>
> 代码核实结论：**根因在应用内粘贴仲裁逻辑，不是 Windows 剪贴板坏了**，三个根因叠加导致上述现象。
> 以下为静态代码审计证据（附文件与行号），尚未改代码。

### 根因（证据）

1. **根因 A：内部缓冲 `clipboard_items` 恒优先，且永不过期/失效**（直接解释现象 ①，也是 `Win+V` 粘错内容的主因）
   - `actions.rs:120` `copy_selected()`：无条件写 `self.clipboard_items = items`；仅当 `n == 1` 且为 Pixmap 时
     额外调 `copy_pixmap_to_system_clipboard`（`actions.rs:172`）写系统剪贴板。
   - `file_io.rs:375` `paste_at_pointer()`：先调 `paste_internal(mouse)`，只要 `clipboard_items` 非空就
     恒返回 `true`（`actions.rs:193`）；只有缓冲为空才回退 `paste_from_clipboard(ctx)` 读系统剪贴板。
   - 全仓没有任何机制在外部改写系统剪贴板后清空或失效 `clipboard_items`（无序列号比对、无窗口失焦清理）。
     只要在本应用里复制过一次，它就一直留在内存里「截胡」后续所有 `Ctrl+V` 和右键「粘贴」。
   - 现有单测 `paste_at_pointer_uses_internal_clipboard_before_system_clipboard`（`mod.rs`）把
     「无条件内部优先」写成了预期行为，因此单测全绿也发现不了。
   - 旁证：`Ctrl+Alt+C`「粘贴为」（`paste_from_clipboard_as`）不走 `paste_internal`、直读系统剪贴板，
     所以它能粘到新图，而 `Ctrl+V` 粘旧图。

2. **根因 B：`Ctrl+V` 按下沿被 egui-winit 截走一部分事件，而 PPreferZ 只押注在「释放沿 + 当前全局 `i.modifiers`」上**
   - **egui-winit 0.38 原生行为（源码 `egui-winit-0.38.1/src/lib.rs:1141-1167` 核实）**：`Ctrl+V` **按下**（`pressed && clipboard_shortcuts`）
     时 `is_paste_command` 命中就**直接 `return`，不再往下生成 `Event::Key`**——转而先读剪贴板发 `egui::Event::Paste(text)`，
     文本为空则发 `egui::Event::PasteImage(ColorImage)`；只有文本和图片都读不到（如文件列表 `CF_HDROP`、纯 `CF_DIB`、剪贴板读取失败）
     才会往下发 `Event::Key { pressed: true }`。松开 `Ctrl+V` 时正常发 `Event::Key { pressed: false }`。
   - PPreferZ **完全没有消费 `egui::Event::Paste` 和 `egui::Event::PasteImage`**，而是在释放沿（`Action::Paste` 配 `on_release`）
     自己重新 `arboard::Clipboard::new()` 读一遍剪贴板。
   - `keymap.rs:724` `pressed_bind()` 在释放事件命中后，还用 **`i.modifiers`（整帧结束时的当前修饰键状态）** 做 `matches_exact`：
     - 手工 `Ctrl+V` / `Ctrl+C` / `Ctrl+X`：用户先松 Ctrl 后松 V（手指释放顺序差几毫秒很常见）时，`i.modifiers.command` 已变 false → 粘贴静默失效。
     - `Win+V` 由 Windows Shell 占用打开历史浮层（这是系统预期行为，应用不该拦 `Win+V` 本身）；用户点选历史项后，系统把该历史项放回
       剪贴板并向原窗口注入合成 `Ctrl+V`。若注入的 `Ctrl+V` 在 egui-winit 按下沿走了 `Paste` / `PasteImage` 而释放沿 `command` 状态丢失，
       就出现「完全没反应」；若释放沿 `command` 仍为 true，则进入 `paste_at_pointer` → 落进根因 A 粘出旧画布图 → 表现为「`Win+V` 不起作用/粘不对」。

3. **根因 C：系统剪贴板可读格式过窄**（解释部分来源粘出来报「剪贴板中无图片」）
   - `file_io.rs:395` `paste_from_clipboard_as` 只尝试 `get_text()`（且只接受两列数值表格转图表，普通文字文本直接忽略）
     和 `arboard.get_image()`。
   - 核对本机 `arboard 3.7.0` 源码（`platform/windows.rs:625`）：`get_image()` 优先读 `"PNG"` 注册格式，
     否则**只认 `CF_DIBV5`**——老式 `CF_DIB` / `CF_BITMAP`（不少 Win32 软件和截图工具只写这两种）直接报 `ContentNotAvailable`。
   - 不支持 `CF_HDROP` 文件列表（在资源管理器里复制一个 `.jpg` 文件，剪贴板里是文件路径而非位图）：
     `arboard 3.7` 已自带 `clipboard.get().file_list()`，可直接复用，无需自己解析 `DROPFILES` 结构。
   - 顺带更正 F 批次背景注记中的说法：「资源管理器 Ctrl+V 存成 PNG 是系统固定行为」不严谨——资源管理器文件夹粘贴文件
     需要 `CF_HDROP`。画布单图 `copy_pixmap_to_system_clipboard` 只写 PNG + CF_DIBV5，不写文件列表；而且它复制的是
     **未裁剪、未翻转的原始 RGBA**，与画布上裁剪后的所见不一致。

### 决策点（CB1–CB3 已拍板：2026-12-24 用户确认「CB2 文本分支一起做」，CB4 暂不捆绑）

| # | 决策点 | 倾向方案 |
|---|---|---|
| CB1 | 内部缓冲 vs 系统剪贴板的优先级判据 | **剪贴板变更令牌（change token）比对**：Windows 用 `GetClipboardSequenceNumber()`（`user32.dll` 仅一个函数，直接写 5 行 `unsafe extern "system"` FFI 即可，**零新依赖**，不必引 `windows-sys`）；抽象 `fn clipboard_change_token() -> Option<u64>` 以便注入 mock 测试。本应用 `copy_selected` 写入系统剪贴板后记录当前 token（若只复制形状等不写系统剪贴板的内容，先记录复制时刻 token）。`Ctrl+V` / 右键粘贴时：① 当前系统 token == 记录 token（说明外部没动过剪贴板）→ 内部缓冲优先；② token 变了（外部复制过）→ **系统剪贴板优先**，系统剪贴板里无可粘贴内容时才回退内部缓冲。macOS 可后续映射 `NSPasteboard.changeCount`；取不到 token 的平台降级为 `Event::WindowFocused(false)` 失焦时清空内部缓冲。**单测更新**：原 `paste_at_pointer_uses_internal_clipboard_before_system_clipboard` 改为「token 未变时内部优先」，另加「token 已变时优先系统剪贴板」单测（token 函数与剪贴板读取抽参数/闭包注入，单测不碰真实系统剪贴板） |
| CB2 | 系统剪贴板内容扩展顺序 | 粘贴系统剪贴板按以下顺序分流（抽成纯决策函数便于 L1/单测）：① 文件列表 `clipboard.get().file_list()` → 过滤图片扩展名 → 直接调现有 `start_import`（后台线程解码导入，保留原文件格式字节）；② `get_text()`：两列数值 → 维持图表浮层；非空普通文本 → 在鼠标画布位置创建自由文本 `Text` item（一条 undo）；③ 位图 `get_image()` → 现有后台编码管线；④ 都为空且内部缓冲非空 → 回退 `paste_internal`；⑤ 都空 → 报「剪贴板中无图片」（文案同步改 i18n 为「剪贴板中没有可粘贴的图片、文件或文本」，避免误导）。`CF_DIB` 兼容兜底作为可选项，除非实测常用软件缺 `CF_DIBV5` 再补，不预加复杂度 |
| CB3 | `Ctrl+V` 触发通道统一（改为按下沿三态归一，**去掉旧的释放沿粘贴触发**） | 利用 egui-winit 每次 `Ctrl+V` 按下**恰好发出以下三者之一**的事实，在 `keymap` 内把 `Action::Paste` 的触发统一归一为按下沿三态：① `egui::Event::Paste(text)`（文本已给出，传给 CB2 文本分支）；② `egui::Event::PasteImage(img)`（位图已给出，直接进 CB2 编码管线，不必再 `arboard` 重读一次）；③ `Event::Key { pressed: true }` 且 **`Event::Key` 自带的 `modifiers`** 匹配 `command_only`（处理 `CF_HDROP` 文件列表 / 无图无文本时的内部缓冲与报错）。每次按下三种情况互斥、只命中一次 → 既不双重粘贴，也彻底摆脱释放沿全局 `i.modifiers` 竞态；右键菜单「粘贴」继续直调同一个 `paste_at_pointer` 决策函数。**严禁只加 `Event::PasteImage` 消费而保留原 `Action::Paste` 释放沿触发，否则会一次按键粘两份**。同时把 `keymap.rs` 其它 `on_release` 绑定（Copy/Cut）也改为读 `Event::Key` 事件自带 `modifiers`（修「先松 Ctrl 后松 C/X」失灵），并同步修正 `keymap.rs` 测试夹具（原先手动设 `i.modifiers` 而 `Event::Key.modifiers` 各写各的） |
| CB4 | 复制单图与画布所见一致（可选，独立 commit） | `copy_pixmap_to_system_clipboard` 按当前 `crop` 裁出 UV 子区并应用 `flip` 后再 `set_image`（或写文件列表到临时文件，后者改动大不推荐）；不做就不动，单列避免 scope creep |

- [x] **CB-A 核心修复**（`0e844de`，2026-12-24 交付；2026-12-24 人工复验通过）：CB1（change token 仲裁）+ CB3（按下沿三态归一 + 事件自带 `modifiers` + **文件列表/空剪贴板按下沿无事件时的释放沿兜底**——实现时核实 egui-winit 在 `get_text` 非空文本与 `get_image` 均失败时按下沿直接 `return` 不发任何事件，故补 `press_consumed` 状态防双粘）+ CB2（文件列表 / 普通文本生成文本便签 / 位图分流）+ 更新与新增单测
- [x] **CB-B 人工复验（Win10 真机逐项确认，2026-12-24 通过）**：
  1. 画布复制单图 → 浏览器右键复制另一张图 → 回画布 `Ctrl+V` 粘出**新图**；
  2. 画布复制形状/多选元素 → 外部复制图片 → `Ctrl+V` 粘外部图片；
  3. 画布复制形状 → 未做外部复制直接 `Ctrl+V` → 仍粘出形状副本（内部缓冲能力不退化）；
  4. `Win+V` 历史里先后选不同图片项 → 画布分别粘出对应项；`Win+V` 选普通文本 → 生成文本便签；
  5. 资源管理器选中 `.jpg`/`.png` 文件 `Ctrl+C` → 画布 `Ctrl+V` 作为图片导入；
  6. 外部网页复制普通文字 → `Ctrl+V` 生成可编辑文本便签；
  7. 故意「先松 Ctrl 后松 V」按 `Ctrl+V` 也能稳定触发粘贴；右键菜单「粘贴」与 `Ctrl+V` 行为一致。
  - 复验反馈跟进（2026-12-24，`1d09d88`）：真机发现「复制画布内元素后**第一次** `Win+V` 选图片仍粘旧画布元素，外部复制后及后续 `Win+V` 全部正常」。根因是 `GetClipboardSequenceNumber` 对**延迟渲染**（`SetClipboardData` 传 NULL，Win+V 历史面板 OLE 回写即用此机制）在数据被实际读取渲染前**不递增序号**；注入的 `Ctrl+V` 到达时序号未变 → 误判 `InternalFirst` → 直接粘内部缓冲且不读系统剪贴板，序号始终不涨。修法：令牌扩展为 `(seq, WM_CLIPBOARDUPDATE 计数)`——本线程 `HWND_MESSAGE` 消息专用窗口（`"Static"` 预定义类，零新依赖、零额外线程）+ `AddClipboardFormatListener`，每次取令牌前 `PeekMessageW` 同步排空本窗口通知计数（自写剪贴板通知也在采样时计入，不会跨帧误判）。单测补「`seq` 不变但 `updates` 递增 → 系统优先」与纯投递消息计数测试；2026-12-24 用户复验「画布复制后立刻第一次 `Win+V` 选图片」通过。
---

## 代码审计问题修复（G 批次，2026-12-24 代码审计立项，G1 已拍板先修）

> 审计基线：HEAD `d6e087b`，`cargo fmt --all --check` / `clippy -D warnings` / `cargo test --workspace`
> （548 passed, 0 failed, 2 ignored）全绿，但缺少「GUI 打开 → 普通保存 → 重开」闭环测试。
> **G1 是 P0 数据丢失问题，建议在 F-F 人工复验和任何新版本发布之前先修。**

### G1（P0）：打开后普通 `Ctrl+S` 会误删 sqlar 图片字节（丢图/错图）

- **现象**：打开已有 `.prz`（或只读跟随重载）后，不做图片改动只移动图形，按 `Ctrl+S` 保存；
  若本次会话分配的运行时 `texture_id` 与磁盘 `sqlar.name` 没刚好对齐，重开文件后部分或全部图片消失/变灰块，甚至张冠李戴。
- **根因链路（四环叠加）**：
  1. `file_io.rs:90` `install_loaded_assets()`：为每个 Pixmap item 重新分配递增的 `new_id`（`self.next_texture_id`），
     把 `item.kind.texture_id` 改成新运行时 id，并把字节存进 `image_data_cache[new_id]`；
     `texture_id` 是持久化在 `items.data` JSON 里的字段（`prz.rs:237` 原样序列化 `item.kind`）。
  2. `file_io.rs:155` `finish_load()`：清空 `dirty_images` 且不回填；`doc_sync.rs` 跟随重载同样清空 `dirty_images` 后重分配 id。
  3. `file_io.rs:572` `start_save_common()`：普通保存（同路径）`full_save = false`，只收集 `dirty_images` 中的字节；
     只移动图形不会让图片字节进 `dirty_images` → 发送的 `images` 为空。
  4. `prz.rs:268-285` `save_scene_shared()`：写入引用新 `texture_id` 的 `items` 后，**删除所有不在 `live_textures` 里的
     `sqlar` 行**（磁盘旧 `name` 因此全部被当孤儿删除），新 `texture_id` 又没被写入 → 悬空引用；
     若新 id 恰好等于另一条旧 sqlar `name`，则指向了别的图。且发生删除后 `sqlar_deleted=true` → 触发第 313 行全库 `VACUUM`。
- **为什么以前手工测试没炸**：新进程第一次打开无删图缺口的小工程时，`next_texture_id` 从 1 递增，恰好与旧 `sqlar` 编号
  `"1","2"...` 一一对齐（侥幸相等）；一旦先导入过图再打开别的文件（`next_texture_id` 已变大）或历史上删过图（旧编号 `"1","3"`），就中招。
  另存为、`.autosave`（路径不同 → `full_save=true`）与 MCP `save_path`（全量发字节）均不受影响。
- **推荐修复方案（保存侧不变量兜底，小改且自愈）**：
  - `start_save_common` 普通保存不再只传 `dirty` 的 `Arc` 进 map——改为把场景全部 Pixmap 的 `image_bytes`（`Arc<Vec<u8>>`）
    **浅拷贝 Arc 指针**放进 map（只加引用计数、**不拷贝像素字节**，微秒级），连同 `dirty_ids: HashSet<String>` 一起传给后台保存。
  - `save_scene_shared` 在事务内先 `SELECT name FROM sqlar` 取 `existing_names`（图片行数级，开销极小），写入某条 `sqlar`
    的条件改为：**`dirty_ids.contains(name) || !existing_names.contains(name)`**；孤儿删除与 `live_textures` 逻辑不变。
  - 这样保证一条硬不变量：**凡当前 `items` 引用的 `texture_id`，保存后 `sqlar` 里必有对应字节**，与前端如何重映射 id 解耦；
    同时保留 F-A「不重写未变更图片字节、不克隆像素字节」的性能收益。`doc_sync` 重载后再保存同样被兜住。
- **回归测试（必补）**：
  - fileio 层单测：`save_scene_shared` 增量保存时，场景引用了一个磁盘 sqlar 不存在的 `texture_id` → 自动补写该图字节、不误删其它图。
  - binary 层测试（`PReferZApp` 状态级）：构造 `next_texture_id` 已推进（如先导入再重开，或磁盘原 id 含跳号）的场景走
    `install_loaded_assets` + 普通保存收集逻辑（抽纯函数便于不依赖线程断言 map 内容）→ 模拟重开 `load_scene` 校验每张图字节一致。
  - 人工验证：造一个 `texture_id` 为 `1,3` 的 `.prz`（先放 3 张图删掉第 2 张保存）→ 重开 → 只移动一个形状 `Ctrl+S` → 再重开确认两张图都在。

### 其余审计问题与修复建议（G2–G8）

| # | 优先级 | 问题与代码证据 | 修复建议（倾向） |
|---|---|---|---|
| G2 | P1 | **同图多副本在保存重开后被拆成独立资产**：`install_loaded_assets`（`file_io.rs:98-138`）逐 item 发新 `new_id`，`decoded.remove(&key)` 只消费一次预解码结果，其余副本回退 **UI 线程同步 `image::load_from_memory` 解码**；`rgba_pixel_cache` 各存一份 `Vec<u8>`；下次全量保存时 sqlar 由 1 行膨胀成 N 行。局部变量 `id_remap` 只写不读（死状态） | `old_id -> new_id` 映射用 `HashMap` 复用（同一 `old_id` 共享同一个 `new_id`、同一份 `texture_cache` 句柄与 `image_data_cache`）；预解码结果也按新 id 缓存或共享 `Arc<Vec<u8>>`；`rgba_pixel_cache` 改 `HashMap<u64, Arc<Vec<u8>>>` 使多副本零拷贝共享；删掉无用的 `id_remap` 或真正用对。补「同 `old_id` 两 item 加载后共享 `new_id`」单测 |
| G3 | P1 | **大图放大后模糊，plan F-B 承诺的「缩放时按需重建」未实现**：`MAX_DISPLAY_TEXTURE_DIM = 2048`（`mod.rs:1477`）在导入/打开时一次性把 >2048 的图降采样进 `texture_cache`，`render.rs` 每帧直接画这张固定纹理，任何缩放级别都不换高清图 | 保留 2048 预览纹理做快速浏览；当某 Pixmap 在屏幕上的显示尺寸（或 crop 对应区域）持续超过当前纹理分辨率 ×1.25 时，后台线程从原图重新采样（目标尺寸按屏幕像素 × device_pixel_ratio，封顶原图与上限如 4096）生成高清纹理替换 handle；加 ~150ms 防抖 + 每帧最多替换 1–2 张防卡顿，缩小回低倍率时可选择切回 2048 或保留最近高清图并设显存预算。人工复验「6000px 原图放大看笔触细节不糊、拖动缩放不掉帧」 |
| G4 | P2 | **切灰度卡 UI 线程**：`render.rs` `ensure_grayscale_textures` 先 `rgba_pixel_cache.get(&tex_id).cloned()` 克隆全尺寸 RGBA，在 UI 线程逐像素算 BT.601，最后才在 `display_texture_handle` 里降采样到 2048 | 先按目标预览尺寸降采样（直接复用或先生成 ≤2048 缓冲）再算灰度（像素量降到 1/16 以下），或移到后台线程完成后上传；灰度纹理与彩色预览纹理尺寸保持一致 |
| G5 | P2 | **裁剪后取色位置错误**：`pick_color_at`（`actions.rs:939-983`）按 `0..original_size` 检查范围并用 `local.x / ow` 直接索引全图 RGBA，没套 `crop` 的 UV 子矩形偏移（`render.rs` 渲染时用的是 `cx0 + u*(cx1-cx0)`），也未核对 flip 方向 | 改为与 `render.rs` mesh UV 完全相同的映射公式：先算局部归一比例 `(local.x / base_w, local.y / base_h)`，映射进 `[u_min,u_max]×[v_min,v_max]`，再乘 `rgba_size_cache` 宽高；核对 `local_to_canvas` 在 flip 下的局部坐标系约定并补「带 crop 的图取四角颜色」单测 |
| G6（ICC 部分 2026-12-25 用户拍板先不做） | P2 | **EXIF 方向与 ICC 色彩配置未处理**：所有解码走 `image::load_from_memory` / `image::open`，已核实 `image 0.25.10` 的 `ImageReader::decode()` → `from_decoder()` 不自动应用 EXIF orientation；也不做 ICC→sRGB 转换 → 手机竖拍 JPEG 横躺、广色域参考图颜色偏灰且吸色值不准 | 分两步独立 commit：① EXIF：导入/粘贴读原文件时用 `ImageReader` 读 `orientation()` 并 `apply_orientation` 旋转像素，**把旋转后的像素重编码入库字节**（保证存盘字节即所见朝向，重开/导出原格式一致；`original_size` 同步用旋转后宽高），补一个带 EXIF orientation=6 的最小 JPEG 测试样本；② ICC：评估纯 Rust `qcms`（无 C 依赖，需拍板新增依赖）把嵌入 profile 转 sRGB 后编码，暂不做可先记入风险 |
| G7 | P2 | **Undo 栈无界囤图**：`session.rs:19` `UndoStack` 无条数/字节上限；`ReplacePixmapBytes`（`pixmap_convert.rs:13`）每条常驻新旧两份压缩字节 `Arc` | `UndoStack` 加默认容量上限（如 100 条，超出丢最老 undo；`redo` 栈相应截断）+ 对携带字节替换的命令暴露可选 `memory_weight() -> usize` 做总字节预算（如 512MB）；L1 单测覆盖超容量淘汰顺序 |
| G8 | P3 | **保存边角与注释漂移**：`prz.rs:313` `VACUUM` 在 `tx.commit()` 之后执行，失败会把**已提交成功**的保存报成 `Err`（前端误报保存失败、脏标记保留）；孤儿检测 `live_textures` 用 `Vec::contains` 是 O(N²)；`prz.rs` 文档注释仍写「最后 VACUUM」；README 中英文主菜单仍写「导出 PNG/JPG」（F6 后已收敛为两项并支持 WebP/SVG）；AGENTS.md `.prz` 条目仍写旧名 `BeeFile::open()` | `VACUUM` 失败降级 `log::warn!` 不返回 `Err`（或单独提示「已保存但空间回收失败」）；`live_textures` 改 `HashSet<String>`；同步更新 `prz.rs` 注释、README 中英文案、AGENTS.md 的 `PrzFile::open()`；本地 `.issues/issues.md` #3/#5 勾选已完成（本次文档修改已顺带处理 `.issues`） |

### 分批实施（每批独立 commit，与文档 commit 分开）

- [x] **G-P0**：修 G1（`57d05b5`；根因侧修法：`install_loaded_assets` 保留磁盘 `texture_id` 只推进 `next_texture_id` 水位线 + 副本共享装载 + `collect_save_images` 纯函数与闭环测试，无需改 fileio 增量 API）——已完成，2026-12-24 人工复验通过
- [x] **CB**：CB 批次（剪贴板 CB-A，`0e844de` + 延迟渲染跟进 `1d09d88`）——已完成，2026-12-24 人工复验通过
- [x] **G-IMG-1**：G2（副本共享 asset）+ G5（裁剪取色 UV 修正）——`40f4393`（`fix(pixmap)`，2026-12-24）
  - G2：副本共享装载与 `texture_id` 保持已由 G1 完成；本批将 `rgba_pixel_cache` 改为 `HashMap<u64, Arc<Vec<u8>>>`（副本/读写零拷贝共享），单图复制写系统剪贴板改借用 `Cow::Borrowed` 不再 clone 全图 RGBA。
  - G5：抽 `pixmap_sample_pixel` 纯函数，按 `render.rs` mesh UV 公式 `u_min + (local.x/base_w)*(u_max-u_min)` 映射到 crop 子区并返回真实原图 `px/py`；核对 `local_to_canvas().inverse()` 已还原翻转、渲染 UV 本身不翻，故 flip 下无需额外翻转 UV。补「裁剪四象限采样」与「crop × flip_h/v × rotation 组合」单测。
- [x] **G-IMG-2**：G3（预览纹理随放大按需高清重建）+ G4（灰度先缩后算）——`d10048f`（`perf(render)`，2026-12-24）
  - G3：新增 `lod.rs`（`DisplayLodState`），高清句柄单独存 `lod.hires`、不动 `texture_cache` 预览句柄（offscreen 导出以预览句柄 id 作 key 不受影响）。触发条件：可见非灰度 Pixmap 按屏幕物理像素 ÷ crop UV 跨度折算的全图需求分辨率超当前纹理 `1.25×`（迟滞回退：需求回到预览 `1.15×` 以内自动删 `hires` 回退预览）；150ms 缩放静止防抖 + 并发后台任务上限 2 + 每帧最多上传替换 1 张 + 最长边封顶 `min(原图, 4096)` + 高清显存字节预算 384MB LRU 淘汰；重采样在后台线程对 `rgba_pixel_cache` 的 `Arc` 像素做 Triangle resize，切文档/删除清理 `hires` 且只接收 `texture_cache` 仍存在的预览对应结果防串档。编辑与 Present 两处 Pixmap mesh 绘制均走 `display_texture_for_pixmap`。
  - G4：抽 `preview_dims` 与 `grayscale_preview_rgba`（先 `downsample_rgba` 到 ≤2048 预览缓冲、再原地 `grayscale_rgba`），灰度尺寸与彩色预览纹理一致，不再克隆全尺寸 Vec 做全像素浮点循环。补 `grayscale_preview_rgba` 尺寸与 BT.601 值测试。
- [x] **G-REL**：G6 EXIF（先单独）→ G7 Undo 上限 → G8 边角清理——按项独立 commit（2026-12-24）
  - G6 EXIF：`da4c434` + 文档缩进 lint 补修 `19cfb54`。新增 `image_util::orient_and_reencode_for_storage`（`into_decoder` 读 `orientation()` → `apply_orientation` → 非默认方向按原格式重编码剥离 EXIF、JPEG 用 q95；默认方向原字节不动）；接入 GUI 后台导入 `start_import`、GUI MCP `load_image`、CLI `load_image`（剪贴板像素无 EXIF 不动）。测试手工构造 APP1 TIFF EXIF orientation=6 的 4×2 JPEG → 转正 2×4、存盘字节无 EXIF 标签且默认解码正立、orientation=1 字节零改动。**G6-ICC 未做**：需引 `qcms` 新依赖，留待拍板（广色域参考图颜色偏灰/吸色差异为已知风险）。
  - G7 Undo 上限：`d006faa`（`perf(undo)`）。`Command::memory_weight()` 默认 0，`MultiCommand` 求和，`ReplacePixmapBytes` 计 `old.len() + new.len()`；`UndoStack` 默认上限 100 条 + 512MB 字节预算（`with_limits` 可调，`max_bytes=0` 关字节预算），入栈/undo/redo 同步维护字节计数从队首淘汰最老项且始终保留最新 1 条可撤。3 项 L1 单测。
  - G8 边角与文档：`a4edb6e`（`fix(fileio)`）。`tx.commit()` 后 `VACUUM` 失败降级 `log::warn!` 不返回 `Err`（避免误报保存失败与脏标记残留）；`live_textures` 改 `HashSet<String>` 消 O(N²)；`prz.rs` 注释、README 中英文主菜单导出说明（PNG/JPG/WebP/SVG/剪贴板 + 导出图片到目录）、AGENTS.md `PrzFile::open()` 同步。
- [x] **G-V 人工复验（G-IMG-1/2、G6、G7，2026-12-25 真机复验全部通过）**：
  1. 6000px 级大图放大到 3×~5× 后笔触/材质明显变清晰（150ms 内后台替换），连续快速缩放不卡帧；缩回 100% 后回到 2048 预览；
  2. 切灰度开关响应快、画面与彩色图比例一致无拉伸；
  3. 带非对称 crop（裁左上角）+ 旋转 + 水平翻转的图片进入取色模式，点可见图四角与已知色块中心，色值与原图像素一致；
  4. 手机竖拍 EXIF orientation=6 的 JPG 导入即正立，保存重开仍正立、尺寸宽高一致，「原格式」导出文件也是正立；orientation=1 的图片导入后字节不变；
  5. 连续做 20+ 次不同图批量格式转换后 Ctrl+Z 可逐步撤销，历史超 100 步后最老步被淘汰但近期操作正常撤销/重做。
- [x] **全量人工复验清账**（2026-12-24 通过 G1/CB/F-F，2026-12-25 通过 G-V）：G1 手测、CB-B 7 项、首次 `Win+V` 延迟渲染跟进、F-F 清单、G-V 5 项全部通过；可考虑发 v0.8.1

---

## 对标 BeeRef / PureRef / Excalidraw 功能增强建议（E 批次，2026-12-24 立项；E3/E4/E5 与 E2-Lite 已随 v0.9.0 交付）

> **BeeRef 覆盖核对结论**：BeeRef 官网列出的全部核心功能（移动/缩放/旋转/裁剪/翻转、按宽/高/面积批量归一、
> 横/竖/最优排列、文字便签、置顶 + 无边框悬浮）PReferZ 均已覆盖且超集。**功能本体无欠账，唯一硬伤是 `.bee` 旧档不能直接打开**。
> 表内保留的 E1 / E2-Full / E6 / E7 / E8 是已核对代码确认「当前未实现」的建议，不代表已承诺排期，等用户点菜后把选中项移入实施批次。

| # | 建议项 | 价值与对标 | 现状 / 实现思路与工作量预估 |
|---|---|---|---|
| E1 | `.bee` 一次性只读导入器 | 让老 BeeRef 用户无损搬家（补 BeeRef 覆盖的唯一硬缺口） | ADR-0004 维持 `.prz` 唯一读写格式不变，只在打开对话框额外允许选 `.bee` 做**单向只读导入**：用 `SQLITE_OPEN_READ_ONLY` 读 BeeRef 9 列 items + transform 分列 + sqlar 图片，映射为 Pixmap/Text（忽略不支持的属性），导入后 `current_file = None` 要求另存为 `.prz`。L1 解析放 `preferz-fileio` 纯函数，配真实 `.bee` fixture 单测。工作量：中 |
| E2-Full | 逐项 `item.locked` 防误触锁（E2-Lite 画布级锁已交付） | 「锁底图但仍移动便签」细粒度场景 | 需 `Item` 字段 + `.prz` schema 兼容 + undo Command + 12+ 修改入口守卫；画布级防误触已由 v0.9.0 的 `Ctrl+Shift+L` 画布锁覆盖。工作量：中–大（主要成本在复验矩阵） |
| E6 | 选区主色板提取 | 参考图 → 一键生成配色色板放画布旁，画手/设计常用 | 纯 L1 算法放 `preferz-core`（从 `rgba_pixel_cache` 抽样像素做中位切分或 k-means 取 Top-N 主色，零新依赖），UI 侧生成一排小矩形 Shape 色块（或带 Hex 文本）`AddItems` 一条 undo。工作量：中 |
| E7 | 对象间拖拽对齐参考线 + 边缘/中心磁吸 | **Excalidraw 对齐手感中最核心、目前最显差距的一块** | 现状 `core/snap.rs` 只算线性对象端点吸附轮廓，`drag.rs` 只有 `line_snaps`，移动图片/形状时无对齐提示。在 core 新增 L1 planner：拖动时以选中项组 AABB 的 left/centerX/right、top/centerY/bottom 对比其它可见项（排除自身与组内/选中项），屏幕阈值如 6px 换算画布容差，求最小吸附位移与匹配参考线线段；`drag.rs` 移动预览接入位移并在 L3 画虚线（Shift 约束轴与正交吸附规则需先定优先级）。工作量：中–大 |
| E8 | 非破坏亮度/对比度/饱和度调节（可选，后置） | 压淡参考图当底稿、看明暗大关系；对标 PureRef 图像调节方向 | 与现有 `grayscale` 一样只存参数到 `ItemKind::Pixmap`（`#[serde(default)]` 零迁移），参数化纹理缓存（key 含亮度/对比度/饱和度哈希或只生成当前参数纹理）；排在后面不抢 P0/P1 资源。工作量：中 |

**E 批次建议点菜顺序（供拍板参考，2026-12-30 同步）**：`E3` / `E4` / `E5` / `E2-Lite` 已随 v0.9.0 交付，从顺序中移除；剩余建议顺序为 `E7 拖拽对齐参考线`（画布手感收益最大）→ `E1 .bee 导入`（BeeRef 覆盖唯一硬缺口）→ `E6 色板` → `E2-Full 逐项防误触锁`（成本主要在修改入口与复验矩阵）→ `E8 调色`（可选后置）。

---

## MCP 协议合规修复（M 批次，2026-12-29 复审立项）

> 背景：`fc80f4b` 补齐了 `server/discover` 的 `DiscoverResult` 必填字段（rmcp 3.2.0 /
> 豆包桌面连接器可反序列化）。随后对照 MCP **2026-07-28** 官方 schema 与
> basic/versioning、stdio、server/tools、server/discover、server/utilities/caching
> 逐条复审，仍有下列不兼容/缺口。**规范契约落 [`specs/mcp-protocol.md`](specs/mcp-protocol.md)**；
> 本批不再新增 ADR（仅对齐外部标准，无内部架构分叉；ADR 与 specs 职责不同不合并目录：
> ADR 记「为何这样选 + 备选否决」，specs 记「现行契约」）。

| # | 级别 | 问题与证据 | 修复（倾向） |
|---|---|---|---|
| M1a | P1 | `-32022` 缺必填 `error.data {supported, requested}`：`rpc/mcp.rs` 版本校验分支 + `error_response` 只写 code/message | `-32022` 带 `data: {supported: ["2026-07-28"], requested: "<客户端版本>"}`；单测/集成断言 data |
| M1b | P1 | 未知工具回 `isError:true` result（`tools_call` 全量转 isError），规范归协议错误 `-32602`（Tools → Error Handling） | `tools_call` 先按 `tools()` 表校验工具名，未知 → `-32602`；参数/领域错误维持 `isError`；更新 `tools_list` 相关断言 |
| M1c | P2 | 现代请求 `_meta` 必填字段不校验：只查 `protocolVersion`，缺 `clientCapabilities` 仍放行；`_meta` 只有 `clientInfo`/`clientCapabilities` 而无 `protocolVersion` 静默落旧栈；`server/discover` 收 `params:{}` 也放行 | 按 `specs/mcp-protocol.md` §2 判定表实现：现代栈缺 `clientCapabilities`（或非对象）→ `-32602`；半现代 `_meta`（含 `io.modelcontextprotocol/*` 却无版本）→ `-32602`；`server/discover` 必须带现代 `_meta`；完全无 `_meta` 仍走旧栈兼容；`id: null` → `-32600` |
| M1d | P3 | `LEGACY_KNOWN_VERSIONS` 含 `2026-07-28`，旧 `initialize` 会回显现代版本；`initialize` 带现代 `_meta` 仍按握手应答 | 旧栈协商集合去掉 `2026-07-28`（回落 `2025-11-25`）；现代 `_meta` 的 `initialize` → `-32601` |
| M2 | P2 | `serverInfo` 位置不合规：discover 放顶层（非 `DiscoverResult` 字段）；所有结果 `_meta["io.modelcontextprotocol/serverInfo"]` 缺失（SHOULD） | 统一给结果附 `_meta.serverInfo`；discover 的顶层 `serverInfo` 先核实 rmcp 3.2.0 是否依赖再迁移/移除；截图帧同步 |
| M3 | P2 | GUI screenshot 拦截（`mcp_serve.rs::parse_screenshot_intent`/`poll_mcp`）绕过现代 `_meta` 版本校验与通知判断：错误版本仍成功、无 `id` 的 `tools/call screenshot` 会回 `id:null` 帧 | 拦截前复用 `_meta` 校验（版本错回 `-32022` 带 data）；无 `id`/通知直接交回 `handle_message` 静默丢弃 |
| M4 | P3 | 工具 schema 一致性：`add_shape` 的 `inputSchema.enum` 只有 rectangle/ellipse/diamond，但描述/实现/测试都用 `rect`/`circle` 别名，描述还提未声明的 `width`/`height` | 别名进 `inputSchema`（`enum` 补别名、属性补 `width`/`height` 或在描述收敛），统一测试用词 |

### 分批实施（每批独立 commit，文档 commit 先行）

- [x] **M1 协议核心修复**（`fix(mcp)`）：M1a `-32022` data + M1b 未知工具 `-32602` + M1c 现代 `_meta` 校验/`discover` 必带/`id:null` + M1d 旧栈协商集合与 `initialize` 分流；同步 `rpc/mcp.rs` 单测与 `tests/mcp.rs` 集成测试（新栈请求补 `clientCapabilities`）。——`5f1a028`（2026-12-29），见 CHANGELOG §MCP 协议合规修复 M1
- [x] **M2 结果元信息**（`fix(mcp)`）：`_meta.serverInfo` 统一附加 + discover `serverInfo` 迁移评估。——`0b40577`（2026-12-29）：`handle_message` 尾部统一 `attach_server_info`（discover/tools/旧栈结果全带），截图帧复用同一 helper；已核实 rmcp 3.2.0 `DiscoverResult` 无顶层 `serverInfo`（走 `_meta`），移除顶层字段。
- [x] **M3 GUI 截图拦截校验**（`fix(mcp)`）：版本校验前移 + 通知跳过；补 GUI 侧单测。——`bbd806c`（2026-12-29）：抽 `rpc::precheck` / `Precheck` 供主路径与旁路同源；`parse_screenshot_intent` 仅在 `Proceed` 时截获；新增 `gui_poll_mcp_screenshot_interception_shares_protocol_validation` 直驱 `poll_mcp`。
- [x] **M4 工具 schema 一致性**（`fix(mcp)`）：`add_shape` schema 与描述/实现对齐。——`abde3dc`（2026-12-29）：`enum` 补 `rect`/`circle`、显式声明 `width`/`height` + `anyOf` 尺寸必填；补 schema↔实现与别名单测。

验收：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全绿（M1–M4 完成后实测 **587 passed, 2 ignored**）。M2–M4 均以单测/集成测试自动化覆盖（含直接驱动 `poll_mcp` 的 GUI 拦截测试）；仅「真窗口渲染回调出图」与外部 rmcp/豆包连接器冒烟不在自动化范围，可按需人工抽验。M 批次已全部闭环（`5f1a028` / `0b40577` / `bbd806c` / `abde3dc`，2026-12-29）。

---

## MCP 通用 update 工具（U 批次，2026-12-29 用户拍板 C 方案立项）

> 背景：实测 AI agent 无法通过 MCP 给已有元素加 link（`Item.link` 仅 GUI `SetLink`
> 可写，`add_item` 硬编码 `link: None`）；进一步审计发现 MCP 没有任何“修改已有元素属性”
> 入口（样式/文本/link/z 序/编组等核心命令均未暴露）。用户拍板走 **C 方案：通用
> `update` 工具**（非独立 `set_link`），契约见 [`specs/mcp-protocol.md`](specs/mcp-protocol.md) §6。

| 能力组 | 字段 | 底层命令 |
|---|---|---|
| 通用 | `link` / `z_order` / `group` | `SetLink` / `ReorderItems`·`ReorderRelative` / `SetGroup` |
| Shape | `color` `stroke_width` `dash` `fill` `fill_style` `sloppiness` `roundness` `closed` `curve_type` `start_arrow` `end_arrow` | `SetStrokeStyle` `SetShapeFill` `SetSloppiness` `SetRoundness` `SetClosed` `SetCurveType` `SetArrowHeads`（泳道内一次批量快照） |
| Text | `text` `font_size` `color` `background` `font_family` `align_h` `align_v` | `EditTextContent` + `SetTextStyle` |
| Freedraw | `color` `stroke_width` | `SetFreedrawStyle` |
| Pixmap | `opacity` `grayscale` | `SetPixmapStyle` |
| Frame | `number` | `SetFrameNumber` |

关键约束：先校验后应用（错误不改文档）；字段按 kind 适用，某字段在所有目标上都不适用则报错；
混合类型可用通用字段；多字段/多目标合成单条 `MultiCommand`（一条 undo）；Shape `color`
复刻 GUI 的跟随填充/绑定文字联动；未知字段拒绝；值全同 → 不入 undo（`changed:false`）。

### 分批实施（每批独立 commit，文档 commit 先行）

- [x] **U1 契约文档**（`docs(mcp)`）：`specs/mcp-protocol.md` §6 字段表/错误策略/未覆盖清单；plan 本批次。
- [x] **U2 实现**（`feat(mcp)`，`772c0c9`）：新增 `preferz-core/src/rpc/update.rs`（`update` 命令）接入 `dispatch`；
  `tools.rs` 增第 19 个工具 `update`（schema 全量字段 + 字典序）；同步工具计数注释/断言。
- [x] **U3 测试与归档**（`test(mcp)` / `docs(mcp)`）：update 单测 9 项（`update.rs` tests：link/多字段+undo/
  颜色联动+绑定文字/文本颜色/折线与肘线/Pixmap+Frame/混选与校验/z_order+group/fill 清空与 fill_style 前提）；
  `tools.rs` `update_schema_matches_implementation_fields`；`tests/mcp.rs` `update_tool_end_to_end`；
  README/help 计数 19；CHANGELOG；全量门禁 fmt/clippy/test 全绿（598 passed, 2 ignored）。
  收尾 `docs(mcp)`：spec `crosshatch` 字面量修正 + README 19 工具计数 + plan/CHANGELOG 归档。

验收：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、
`cargo test --workspace` 全绿。

---

## MCP 命令注册表迁移与操作补全（R 批次，2026-12-29 立项）

> 借 artcraft「操作注册表」思路：把可序列化的文档操作收进 core L1 的单一描述表
> （名字、参数与字段 schema、校验、适用 kind、算出的变更批次），RPC `dispatch` / JSONL /
> MCP 工具（含 `inputSchema`）/ GUI 属性栏共用同一语义来源；不引入动态插件/反射，
> 交互拖拽与模态 UI 不进注册表。核心 `Command` 仍是撤销原语，注册表是它上面的可调用层。
> 两条线：**迁移 MCP 到命令注册表（S 批次）** + **补全 MCP 操作（V / C / X 批次）**。

### 本轮进度（2026-12-29 会话）

| 项 | 状态 | 提交 / 说明 |
|---|---|---|
| M 批次：MCP 2026-07-28 合规修复（M1–M4） | ✅ 已归档 | `5f1a028` / `0b40577` / `bbd806c` / `abde3dc` |
| U 批次：通用 `update` 工具（23 字段，第 19 个工具） | ✅ 已归档 | 契约 `10c947d`、实现 `772c0c9`、归档 `42464f2` |
| S1 前置：属性引擎抽取（行为不变） | ✅ | `ed873ac`：新增 `preferz-core/src/props.rs`（`field_specs` / `PropPatch` / `plan` / `parse_color`）；`rpc/update.rs` 变薄适配层；MCP `update` schema 由字段表生成（599 passed, 2 ignored） |
| 属性语义收口 | ✅ | `febfea0`：GUI 属性栏接入 `props` 共享规则（可填充判定 / 显式填色与文字色 / 描边色联动）；保留预览直改框架 |
| S1 字段补全 + GUI 接入（V1 + S1-G） | ✅ | `4610157`（spec）+ `e055602`（core 字段）+ `febfea0`（GUI）：`update` 字段 23 → 29，验证 603 passed, 2 ignored |
| S2 ops 注册表骨架 | ✅ | `b175820`（spec）+ `eee5376`（实现）：`preferz-core/src/ops/` 11 个操作，MCP 工具 19 → 28（622 passed, 2 ignored） |
| V2 / V3 属性补全：Chart 数据样式 + Frame 名称尺寸 | ✅ | `04ad138`（spec）+ `b01f161`（实现）：`update` 字段 29 → 35（627 passed, 2 ignored） |
| C1 + S3 创建类补全与迁移：4 个新创建 op + 6 个旧创建命令入表 | ✅ | `6af96f9`（spec）+ `04f1343`（实现）：MCP 工具 28 → 32（11 手写 + 21 ops），633 passed, 2 ignored |
| X1 导出 PNG / SVG（App-op 首个） | ✅ | `de228db`（spec）+ `bf494ea`（实现）：MCP 工具 32 → 33（11 手写 + 22 ops），638 passed, 2 ignored |
| X2 视口控制 + 演示模式（`viewport` / `present`） | ✅ | `2c4998b`（spec）+ `9a8451b`（实现）：MCP 工具 33 → 35（11 手写 + 24 ops），643 passed, 2 ignored |
| X3 剪贴板复制 / 粘贴 + `select` 模式补全（含 S4 / V5 `additive`） | ✅ | `dfa3236`（spec）+ `527ebae`（实现）：MCP 工具 35 → 37（7 手写 + 30 ops），S4 与 V5 一并闭环，650 passed, 2 ignored |
| V4 绑定字段（`label` / `start_binding` / `end_binding` / `container_id`） | ✅ | `43788a5`（spec）+ `62259a4`（实现）：`update` 字段 35 → 39，653 passed, 2 ignored；V1–V5 字段路线全部闭环（V3 的 `follow_global_ratio` 按约暂缓） |
| C2 创建参数与 `update` 字段表对齐 | ✅ | `e14c8ab`（spec）+ `b170c13`（实现）：8 个创建 op 经临时 `Scene` 预演 `PropPatch`/`plan` 复用 `update` 样式/link 等字段，单条 `AddItem` 一步 undo；657 passed, 2 ignored；本路线图既定批次全部闭环 |

### S 批次：注册表迁移节奏（判断标准：该命令族马上要改 + 参数为平铺 JSON/无交互态/对应一条 undo + 已有三层测试兜底）

| 阶段 | 内容 | 触发时机 | 状态 |
|---|---|---|---|
| **S1** | 属性引擎落地：`props` 补 V1 字段（几何变换、Pixmap crop），`update` 与 MCP schema 自动跟随；GUI 属性栏接入 `props` 共享规则——`shape_fillable`（填充节过滤）、`explicit_fill` / `explicit_text_color`（显式色脱离跟随）、`stroke_color_side_effects`（描边色→跟随填充 / 绑定文字联动），删掉 GUI 里的重复规则实现；GUI 仍保留「预览直改 + 快照合成」交互框架（连续滑块/取色器需要，不调用 `plan`） | 现在 | ✅ `4610157` / `e055602` / `febfea0` |
| **S2** | 搭 `ops` 注册表骨架（`OpSpec{name, description, input_schema, read_only, destructive, execute}`），迁移无交互状态的文档操作：`move` / `rotate` / `scale` / `flip` / `crop` / `normalize` / `arrange` / frame preset 与重编号；`group` / `z_order` 的独立命令并入同一入口 | S1 落地后 / 做变换类命令前 | ✅ `b175820` / `eee5376` |
| **S3** | 创建类 `add_shape` / `add_text` / `add_image` / `add_chart` / `add_mermaid` / `add_item` 迁入注册表，schema 由注册表生成；**与 C 批次（创建类型补全）同一批进行**——旧创建命令随新增创建类型一起迁移（M4 的 `rect`/`circle` schema 漂移即手工双写所致） | 做 C 批次时 | ✅ `6af96f9` / `04f1343` |
| **S4** | 会话/文件命令 `open` / `save` / `list` / `select` 与 `RpcDoc` 一起迁移；之后新增 app-ops（导出 / 视口 / 演示 / 剪贴板），只暴露 headless 可执行或 GUI 侧拦截的那部分 | 做 X 批次时（X1 / X2 均未触发：`export` / `viewport` / `present` 直接进 ops 注册表 + `OpsHost` 宿主能力；X3 触发） | ✅ `dfa3236` / `527ebae`（随 X3 触发） |

不迁移：`undo` / `redo` / `ping` / `server/discover` / `screenshot`（协议控制或依赖 egui 上下文）；
GUI 拖拽预览/缩放等瞬时交互；模态 UI（设置、导出对话框、取色器）。

### V 批次：属性补全（`update` 字段）

| 子批 | 字段 / 能力 | 依赖 | 状态 |
|---|---|---|---|
| **V1** | `x` `y`（未旋转外框左上角，Excalidraw 语义）、`rotation`（绝对角度，度，绕视觉中心）、`flip_h` `flip_v`（绝对布尔，Text 不适用）；Pixmap `crop`（原图像素坐标 `{x,y,width,height}` \| null，越界报错，保持裁剪区原位） | 复用 `TransformItem`（`preview_applied=false`）与 `CropItems`（crop + transform 合并一条命令）；`Item` 新增 `canvas_center` / `unrotated_top_left` / `transform_with_rotation` / `transform_with_top_left`；绑定文字（`Scene::is_bound_text`）不参与几何字段；`list` 摘要 `x`/`y` 同义并新增 `rotation` 度 | ✅ `4610157` / `e055602` |
| **V2** | Chart：`chart_type` / `labels` / `values` / 颜色 / 描边 / 抖动 | 新增 `SetChart` 类命令（图表目前建后不可改，GUI 也无属性面板） | ✅ `04ad138` / `b01f161`：字段落地 + `color`/`stroke_width`/`sloppiness` 扩至 Chart；`SetChart` 快照（不动 `seed`）；最终数据等长 ≥1 校验 |
| **V3** | Frame：`name` / `width` / `height`；`follow_global_ratio` 暂缓 | 新增 `SetFrameName`（`Item::set_frame_name` 已有）、`SetFrameSize`（锚定定为**左上角**，同 `x`/`y` 口径；`width`/`height` 写有效尺寸、scale 归 1 并解除跟随全局）；`follow_global_ratio` 仍暂缓（需 `RpcDoc` 暴露全局比例） | ✅ `04ad138` / `b01f161` |
| **V4** | Shape `label`（边标签）；端点绑定 `start_binding` / `end_binding`；`container_id` | 新增 `SetShapeLabel`；绑定类锚点语义复杂，单独设计 | ✅ `43788a5` / `62259a4`：新增 `label`（Polyline/Elbow）、`start_binding`/`end_binding`（UUID 简写自动最近轮廓锚点或 `{target, anchor}` 局部坐标显式锚点；null 解绑保持端点位置）、`container_id`（`shape_can_host_text` 容器校验）；`SetShapeLabel` + `SetTextContainer` 新命令 + 复用 `EditShapePoints`（`with_preview_applied(false)`）；`update` 字段 35 → 39，653 passed |
| **V5** | Pixmap `normalize`；`select` 的 `additive` schema 暴露 | 先核对 GUI 语义 | ✅ `dfa3236` / `527ebae`（`select` 的 `additive`/`mode` 随 X3 落地；Pixmap `normalize` 已由 S2 独立 `normalize` op 提供，不重复入 `update`） |

暂缓不入 `update`：`fixed_segments` / `points`（内部几何数据）、绑定内部缓存字段。

### C 批次：创建类型补全（与 S3 同批迁移旧 `add_*`）

| 子批 | 内容 | 状态 |
|---|---|---|
| C1 | 补齐 `line` / `elbow` / `polygon` / `freedraw` 的 MCP 创建入口（参数化点列、闭合/曲线/箭头等与 `add_shape` 对齐）；同时把 `add_shape` / `add_text` / `add_image` / `add_chart` / `add_mermaid` / `add_item` 迁入 ops 注册表并让 schema 自动生成 | ✅ `6af96f9` / `04f1343`：新增 `add_line` / `add_polygon` / `add_elbow` / `add_freedraw`（画布坐标点列归一化，闭合/曲线/箭头/圆角/填充，先校验后写入）；`OpsHost` trait（`session` + `load_image`，`RpcDoc` blanket impl）承接 `add_image`；旧 6 个创建命令入 `ops/create.rs` |
| C2 | 创建参数与 update 字段表对齐（创建时可直接带 link / 样式），创建后同一字段表复用 | ✅ `e14c8ab` / `b170c13`：临时 `Scene` 上跑 `PropPatch::parse` + `props::plan` 后回读新 item 快照，真实场景只 push 一条 `AddItem`（一步 undo 撤回全部样式与绑定，无重复样式规则实现）；`add_shape`/`add_text`/`add_line`/`add_polygon`/`add_elbow`/`add_freedraw`/`add_chart`/`add_image` 共 8 个 op 纳入，`add_item`/`add_mermaid` 明确排除；`color` 作为 `stroke` 的 `update` 对齐别名且二选一互斥，GUI `inject_theme_defaults` 在带 `color` 时跳过注入 `stroke`；`add_text` 不含 `container_id`（避免容器既有文字重排副作用），657 passed, 2 ignored |

### X 批次：导出、视口、演示、剪贴板

| 子批 | 内容 | 约束 | 状态 |
|---|---|---|---|
| X1 | PNG / SVG 导出工具（选区或整画布） | 渲染依赖 binary 层 egui Context：GUI 模式可用（走代理），headless 返回结构化错误 | ✅ `de228db` / `bf494ea`：`export` op（`format` / `path` / `ids?` / `scale?` / `transparent?`），core 抽出 `export_region` / `expand_export_ids` / `MAX_EXPORT_PIXELS` 与 GUI 导出共用；`OpsHost::export_image` + `RpcDoc::export_image` 默认结构化错误，`GuiDoc` 覆盖走离屏渲染；MCP 工具 32 → 33，638 passed |
| X2 | 视口控制（缩放 / 平移 / fit）、演示模式切换与翻页 | GUI 会话态，走 app-ops，不改文档 | ✅ `2c4998b` / `9a8451b`：`viewport` op 在 core 直接改 `Session.viewport`（zoom 钳 0.1–10 / center / fit all\|selection\|ids / reset，不入 undo）；`present` op 经 `RpcDoc::present_control` → `PReferZApp::present_control`（start/exit/next/prev/goto/status，1 基页码，headless 结构化错误）；GUI 抽出 `present_slide_ids` / `present_status`；工具 33 → 35，643 passed |
| X3 | 剪贴板复制 / 粘贴、`select` 模式补全 | `select` additive 与 V5 合并 | ✅ `dfa3236` / `527ebae`：新增 `copy` / `paste`（内部画布元素缓冲，跨 open/new 保留；绑定文字连带、组/容器/端点重映射、默认 +10 或 `x`/`y` 中心定位、一条 undo；GUI 复用 `store_copied_items` 同步单图像素与 CB1 令牌）；`select` 补 `mode` 六模式 + `additive` 入 schema；触发 S4 迁入 `open`/`save`/`list`/`select`（`list` 保留只读，`OpSpec.execute` 改 `RpcError` 保留 `document_busy` 等 `code`），手写工具 11 → 7、ops 24 → 30，MCP 工具 35 → 37，650 passed |

### 验收与顺序

每批独立 commit（文档 commit 先行，文档/实现分开），`cargo fmt --all --check`、
`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全绿；
契约变更先改 `specs/mcp-protocol.md`。推进顺序：**~~S1（V1 字段 + GUI 接入）~~ →
~~S2（ops 注册表骨架）~~ → ~~V2 / V3（Chart 与 Frame 字段）~~ → ~~C1（含 S3 创建类迁移）~~ →
~~X1（export）~~ → ~~X2（viewport / present）~~ → ~~X3（剪贴板 / select，含 S4 / V5）~~ →
~~V4（绑定字段）~~ → ~~C2（创建参数对齐）~~（全部完成）**。
S1 已交付（2026-12-29，`4610157` / `e055602` / `febfea0`，603 passed, 2 ignored）；
S2 已交付（2026-12-29，`b175820` / `eee5376`，11 个 ops / 28 个工具，622 passed, 2 ignored）；
V2 / V3 已交付（2026-12-29，`04ad138` / `b01f161`，`update` 字段 29 → 35，627 passed, 2 ignored）；
C1 + S3 已交付（2026-12-29，`6af96f9` / `04f1343`，MCP 工具 28 → 32（11 手写 + 21 ops），633 passed, 2 ignored）；
X1 已交付（2026-12-29，`de228db` / `bf494ea`，MCP 工具 32 → 33（11 手写 + 22 ops），638 passed, 2 ignored）；
X2 已交付（2026-12-29，`2c4998b` / `9a8451b`，MCP 工具 33 → 35（11 手写 + 24 ops），643 passed, 2 ignored）；
X3（含 S4 与 V5）已交付（2026-12-29，`dfa3236` / `527ebae`，MCP 工具 35 → 37（7 手写 + 30 ops），650 passed, 2 ignored）。
V4 已交付（2026-12-29，`43788a5` / `62259a4`，`update` 字段 35 → 39，653 passed, 2 ignored）；
C2 已交付（2026-12-29，`e14c8ab` / `b170c13`，8 个创建 op 直接复用 `update` 字段表，工具数 37 不变，657 passed, 2 ignored）。
**至此 MCP 命令注册表迁移与操作补全（R 路线图）既定 S / V / C / X 子批已全部闭环**；V3 的 `follow_global_ratio` 按原决策继续暂缓。

---

## 远期 / 未决

> 详细记录在本地 `.issues/issues.md`（gitignore 排除、不入库）。

- [ ] ttf 字体体积优化（内嵌字体 deflate 压缩已做，全量子集是否够用待评估）
- [ ] 放弃 `.bee` 兼容后可做的架构简化盘点（`PrzFile` 命名与 `prz.rs` 路径已改，schema 简化空间待盘）
- [ ] 视口裁剪已有，LOD 缩略图（Phase 5+）待评估
- [ ] 纯无头（headless）PNG/SVG 导出（原「CLI 命令扩展」余项，2026-12-30 对账收敛）：
      原清单里的其它操作面均已交付——移动/旋转/缩放/翻转由 `move` / `rotate` / `scale` /
      `flip` 四个独立工具覆盖，编组/解组由 `group` 工具（`action: "group" | "ungroup"`）、
      z 序由 `z_order` 工具（及 `update` `z_order` 字段）覆盖，样式/文本/link/样式化绑定
      由 `update` 字段表覆盖，连线与端点绑定创建由 `add_line` / `add_elbow` / `add_polygon`
      及 C2 共享字段覆盖；「图片类操作仍不支持」的旧注记也已由 `add_image` / `crop` /
      `normalize` / `update`（`opacity`/`grayscale`/`crop`）等工具消除（MCP 工具总数现为 37）。
      **真正剩余缺口**：`export` 在 GUI 内（含 `--mcp` 代理桥连到已打开窗口）可用，但纯
      headless（`--headless` 或无 GUI 实例的 `--mcp`）下仍按设计返回结构化错误（渲染依赖
      binary 层上下文/纹理句柄）。GUI 版已采用「离屏收集 + 软件光栅化 / 矢量生成」而非
      直接截屏，后续若要支持纯无头导出，可优先评估把其中不依赖 GUI 纹理句柄/egui `Context`
      的收集与软件光栅部分抽成可复用实现，替代方案才是 `Shape::Callback` 离屏上下文。
