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

## v0.9.0 冲刺批次：看图体验包（E3 + E4 + E5 + E2-Lite，代码已交付待人工复验）

> 拍板结论（2026-12-25）：采用**路线 A**——本版只做 `E3`（F11 全屏 + Tab 纯净视图）、`E4`（全局画布底色 + 透明棋盘格）、`E5`（吸色自动复制 HEX）、`E2-Lite`（画布级防误触锁），完成后人工复验通过再 bump `0.9.0` 发版。
> - **E7 对齐参考线**：移出 v0.9.0，发版后独立立项专注做（只做移动边缘/中心吸附 + 参考线 + Alt 临时禁用，不做间距/尺寸匹配）。
> - **E2-Full 逐项 `item.locked` 锁**：本期**不做**（需 `.prz` `items` 加列 + undo Command + 12+ 修改入口守卫与矩阵级复验）；画布锁已覆盖防误触核心诉求，后续若确需「锁底图但仍移动便签」再单独立项。
> - 四项全部按拍板推荐形态执行（见各条细节）。每步独立 commit、代码与 docs 分开，提交前非沙箱跑 fmt / clippy -D warnings / workspace test（带 `set -o pipefail`）。

### 已核实的代码事实与约束

- **键位空闲**：`F11` 与 `Tab` 均未出现在 `default_binds()`（`Tab` 已在 `BindKey` 枚举内）；`Ctrl+Shift+L` 未占用（`L` 裸键是 `ToolLine`）。`ToggleToolbar=T`、`TogglePropsPanel=N` 已有 `self.toolbar_visible` / `self.props_visible`。
- **`zoom_hud_focused` 复位陷阱**：`render_hud`（`mod.rs:3007`）每帧开头把 `self.zoom_hud_focused = false` 复位。若纯净视图直接跳过 `render_hud` 而不复位，一旦进入前该标志为 true 会导致 `handle_shortcuts` 永久 return（快捷键死锁）→ 纯净视图分支必须显式复位（或每帧主流程无条件复位，与 `link_input_focused` 同写法）。
- **`Esc` 取消语义**：`handle_shortcuts`（`mod.rs:3835`）用 `self.cancel_pressed(ctx)` 关菜单/导出框/取色器；`cancel_pressed` 自带 `Esc` 硬兜底（`mod.rs:4011`）。纯净视图/画布锁的 `Esc` 消费必须放在**文本编辑守卫之后、普通 Cancel 逻辑之前**，避免与文本编辑抢键。
- **配置持久化**：`UserConfig` 在 `preferz_app/config.rs:50`，所有字段 `#[serde(default)]`；`PReferZApp::persist_config()`（`settings.rs:115`）**逐字段构造** `UserConfig`，新增字段必须同步改 `persist_config` 与 `PReferZApp` 初始化（从 `cfg` 读出）。
- **背景色 5 处调用点**：仅 `mod.rs:1816`（编辑画布，叠加 `bg_alpha_u8`）使用自定义底色/棋盘格；`present.rs:168`（Present 演示）与 `export_dialog.rs:185/391/526`（导出预览与导出背景）**保持 `self.theme.canvas_bg(ctx)` 原规则不动**。`export_dialog.rs:290` 已有 `draw_checkerboard` 可提炼复用（棋盘格 alpha 同样叠 `bg_alpha_u8`，不破坏窗口半透明线性规则）。
- **撤销兜底现状**：App 所有场景修改都经 `push_cmd`（`mod.rs:1227`）或 `perform_undo`/`perform_redo`（`mod.rs:1291/1313`）；画布锁**不改 `push_cmd`**（避免后台异步导入/转换完成回包被误吞），而是拦在**输入分发与鼠标手势入口**。
- **arboard 写文本**：现有读取用 `clipboard.get().file_list()` 构建器风格（`file_io.rs:544`），写文本对应 `clipboard.set().text(s)`（或 `set_text`）。

### 实施批次（按顺序，每批独立 commit）

- [x] **V-I18N（`fix(i18n)`）**：`fee9513`：修 `settings.rs:560` 颜色浮层硬编码中文 `format!("位置: ({}, {})")` ——新增 `T::ColorPickerPos`（EN `"Position"` / ZH `"位置"`），改为 `format!("{}: ({}, {})", t(self.lang, T::ColorPickerPos), sample.px, sample.py)`。其余 `RGB:`/`Alpha:`/`HEX:` 属通用格式标签不动，严格不扩大范围。
- [x] **V-E3（`feat(view)`）F11 全屏 + Tab 纯净视图**：`dc4a569`
  - `keymap.rs` 新增 `Action::ToggleFullscreen`（默认 `[F11]`）、`Action::TogglePureView`（默认 `[Tab]`），入 `Action::ALL` 与 `default_binds()`。
  - App 字段：`pure_view: bool`（默认 false，会话态不进配置/undo）、`pure_view_entered_at: Option<Instant>`。
  - `ToggleFullscreen` 在 `handle_shortcuts` 文本编辑守卫**之前**处理（与 Quit/Present 同级）：读 `ctx.input(|i| i.viewport().fullscreen)` 当前值（`None` 回退本地跟踪）发 `ViewportCommand::Fullscreen(!cur)`。Present 模式下也允许 F11。
  - `pure_view` 下 `ui()` 跳过 `render_main_menu` / `render_toolbar` / `render_props_panel` / `render_hud` / `render_debug_panel`；进入时顺手 `context_menu_open = false`、`settings_open = false`，并复位 `zoom_hud_focused = false`；画布 `CentralPanel` 与元素正常渲染、交互与平移缩放完全保留。
  - `TogglePureView` 键切换纯净视图；纯净视图下 `cancel_pressed(ctx)`（Esc）**优先只退出纯净视图并 return**（不退全屏、不清选区、不改选区状态）。
  - 纯净视图提示：独立 `render_pure_view_hint(ctx)`（不依赖 `render_hud`），进入后前 3 秒在底部中央显示弱色小字（i18n `PureViewExitHint`：「按 Tab 或 Esc 退出纯净视图」/ "Press Tab or Esc to exit distraction-free view"），超时后隐藏；鼠标移到底部中央窄条区域时再显示。
  - 单测：两个新 Action 的默认键位命中（F11/Tab 按下沿、不与既有绑定冲突检查 `default_binds` 唯一性测试若已有则自动覆盖）、纯净视图状态切换纯函数/布尔语义。
- [x] **V-E4（`feat(canvas)`）自定义画布底色 + 透明棋盘格（全局 `config.json`）**：`1210a0b`
  - `UserConfig` 新增 `#[serde(default)] canvas_bg_custom: Option<[u8; 3]>`（`None` = 跟随主题，默认 `None`）与 `#[serde(default)] canvas_checkerboard: bool`（默认 false）；同步 `Default` impl、`persist_config()` 构造、`PReferZApp` 对应两个字段与初始化。
  - 纯函数 `effective_canvas_bg(mode: ThemeMode, custom: Option<[u8;3]>, ctx: &Context) -> [u8;3]`（`None` 走 `theme.canvas_bg`，`Some` 用自定义值）；棋盘格绘制提炼为公共 helper（12px 屏幕格，浅灰 `#D0D0D0` / 深灰 `#9A9A9A` 固定两色或按底色亮度微调，alpha 叠 `bg_alpha_u8`）。开启棋盘格时用棋盘格铺满 `rect + central_margin` 替代纯色 `rect_filled`。
  - 设置面板（`settings.rs` 主题行附近）新增「画布背景」行：预设按钮/下拉「跟随主题 / 中灰 #808080 / 深灰 #2D2D30 / 纯白 #FFFFFF / 自定义」+ 自定义色块按钮（`egui::color_picker::color_edit_button_srgba` 或 `rgb`）+「透明棋盘格」`Checkbox`；任何变更调 `self.persist_config()`。i18n 新增对应中英文案（EN 表禁 CJK）。
  - 单测：`effective_canvas_bg` 优先级与 `None` 回退、`UserConfig` 旧 JSON 缺字段反序列化默认与 roundtrip。
- [x] **V-E5（`feat(picker)`）吸色自动复制 HEX + 防误粘色值便签**：`0d18ae3`
  - `pick_color_at` 采样成功后：`let hex = format!("#{r:02X}{g:02X}{b:02X}");` 用 `arboard::Clipboard::new()` + `clipboard.set().text(hex.clone())` 写入系统剪贴板文本；**写入成功后**采样 `clipboard_change_token()`（返回 `Option<crate::clipboard_token::ClipboardToken>`），`clipboard_change_token()` 返回 `Some(tok)` 时记入新字段 `last_copied_color_hex: Option<(String, crate::clipboard_token::ClipboardToken)>`（取不到令牌则不启用该守卫），并 Flash「已复制色值 #RRGGBB」（i18n `FlashColorCopiedHex` 支持 `{}` 占位 `fill`）。写剪贴板失败只更新浮层不弹错。
  - 粘贴防自伤（`file_io.rs` `paste_from_clipboard_as` 文本分支前）：纯函数 `is_just_copied_color_text(text: &str, last_hex: Option<&str>) -> bool`（`text.trim()` 与 `last_hex` `eq_ignore_ascii_case`）；当命中且当前 `clipboard_change_token() == last_token`（外部未再改剪贴板）→ **跳过文本便签分支**，继续走位图/内部缓冲回退；最终无可粘贴对象时 Flash 提示「剪贴板中是你刚复制的色值，未粘贴为文本」（i18n `FlashClipboardOnlyColorHex`）而非生成便签。外部之后复制了同样的 hex 字符串（token 已变）→ 正常粘为文本便签。
  - 单测：hex 格式化（含大小写与大写 HEX）、`is_just_copied_color_text`（大小写/前后空白/非色值文本）、以及 token 未变跳过 + token 已变放行决策纯函数测试。
- [x] **V-E2L（`feat(lock)`）E2-Lite 画布级防误触锁**：`1b6314e`
  - App 字段 `canvas_locked: bool`（默认 false；会话态**不写 `.prz`、不写 config、不进 undo**）；新建/打开画布重置为 false。切换函数 `set_canvas_locked(&mut self, on: bool)` / `toggle_canvas_lock(&mut self)`：
    - **开启前置守卫**：若正处于文本编辑（`editing_text.is_some()`）或裁剪模式（`crop_mode.is_some()`）→ 拒绝开启并 Flash 提示（i18n `FlashLockBlockedEditing`），绝不丢弃未确认输入/裁剪。
    - 开启时副作用：`deselect_all()`、`self.tool = Tool::Select`、`context_menu_open = false`、`transform_handles.hover_handle = Handle::None`；开启本身不产生 undo、不 `mark_dirty`。
  - `keymap.rs` 新增 `Action::ToggleCanvasLock`（默认 `[Ctrl+Shift+L]`，入 `Action::ALL`/`default_binds`）；锁定时 Esc 也可解锁（见下）。
  - **快捷键守卫**（`handle_shortcuts` 在文本编辑守卫后插入）：
    - `ToggleCanvasLock` 随时生效；全屏/纯净视图切换、Present 切换、Quit/CloseWindow 保持原有位置生效（在守卫前已处理或守卫函数内放行）。
    - 若 `self.canvas_locked`：调 `handle_canvas_locked_shortcuts(ctx)` 后 `return`。该函数只放行：缩放类（`FitToScreen`/`Zoom100`/`ZoomToSelection`）、面板显隐（`ToggleToolbar`/`TogglePropsPanel`）、纯读取的 `Copy`（`copy_selected` 只写剪贴板/内部缓冲不改画布）；其余键（Undo/Redo/Delete/Paste/Duplicate/Group/对齐/翻转/工具切换/新增图表流程图等）**一律不执行**——对 Delete/Paste/Undo/工具键给一次性轻量 Flash「画布已锁定」（`FlashCanvasLocked`，因只在按键命中时触发不会每帧刷屏）。
  - **鼠标画布交互守卫**（`CentralPanel` 内）：锁定时——
    - 左键拖拽（`response.dragged_by(PointerButton::Primary)`）直接 `viewport.pan_by_screen_egui(response.drag_delta())` 平移画布（与中键同语义，内容跟随鼠标）；光标显示 `Grab`/`Grabbing`；跳过 `begin_drag`/`end_drag`/框选/手柄 hover/双击编辑与双击适配块；`deselect_all` 已在开启锁时执行，锁定期不新建选区。
    - 中键拖拽、滚轮缩放、触控板捏合与双指滚动保持原逻辑不动（天然放行）。
    - 右键点击打开右键菜单时，`render_context_menu` 开头加 `if self.canvas_locked` 分支：只画「解锁画布」和「适应全图（Shift+1）」两项后 `return`（复用现有关闭菜单/Esc 关菜单流程）。
    - 拖放导入（`ui()` 顶部 `dropped` 循环）：锁定时 `.prz` 项目文件照常允许打开，图片等其它文件拦截并 Flash `FlashCanvasLocked`（防止外部拖图进来绕过锁）。
  - **HUD / 主菜单入口**：HUD 左下胶囊末尾加一个 painter 手绘小锁按钮（锁钩圆弧 + 圆角锁体，参照主菜单 `☰` painter 画法，避免字体 cmap 缺字形；锁定时高亮态）随时可点开关；主菜单加「锁定画布 / 解锁画布」条目（带 `shortcut_hint` 显示 `Ctrl+Shift+L`）。锁定时主菜单只渲染精简项（解锁画布、适应全图、导出两项、演示、全屏/纯净视图切换、设置、关于），不提供导入图片/新建/粘贴等修改入口。
  - 单测：纯函数 `canvas_lock_blocks_action(action: Action) -> bool`（白名单表驱动，覆盖 Undo/Redo/Delete/Paste/Copy/FitToScreen/ToggleCanvasLock 等代表项）、默认快捷键 `Ctrl+Shift+L` 命中、锁定开启前置守卫条件（编辑/裁剪中拒开）可测部分抽纯函数测试。
- [x] **V-DOCS**：同步 `CHANGELOG.md` 与 `plan.md`（代码 commit 与门禁结果已回填，标已交付待人工复验）。
- [ ] **V-BATCH-V 人工复验清单（共 11 条，全部通过后清账并 bump `0.9.0`）**：
  1. **E3 F11**：普通窗口按 `F11` 进系统全屏、再按 `F11` 退出；在文字输入框聚焦时按 `F11` 也能切全屏；
  2. **E3 Tab 纯净视图**：按 `Tab` 后左上和右上浮动面板、右侧面板、左下 HUD 全部消失，底部出现短暂 3 秒退出提示（消失后鼠标移到底部中央会再出现），画布图片本身仍在且能滚轮缩放；按 `Esc` 只退出纯净视图，不会顺带退出全屏或清空选区（可先全屏 + 选中一张图验证）；再按 `Tab` 也能开关；
  3. **E3 无死锁**：在 HUD 缩放百分比输入框聚焦后先按 `Esc` 退出输入，再按 `Tab` 进出纯净视图后，普通快捷键（如 `T`/`N`）依然正常响应；
  4. **E4 底色预设**：设置面板「画布背景」选 `#808080` 中灰后画布底色立即变中灰，关闭重开软件仍保持；切回「跟随主题」恢复原主题底色；
  5. **E4 透明棋盘格与导出隔离**：勾选「透明棋盘格」后画布显示规则灰白格，透明底 PNG 图片边缘清晰；打开导出对话框（不透明背景）和进入 `F5` 演示模式，确认它们仍用原主题背景色、不串入自定义底色/棋盘格；
  6. **E5 吸色复制 HEX**：按 `I` 进入取色器点一张 JPG 图片某处，浮层 HEX 与画布色一致，且弹「已复制色值 #XXXXXX」提示；打开外部记事本 `Ctrl+V` 能粘出该 `#RRGGBB`；英文界面下浮层坐标行显示 `Position:` 而非中文；
  7. **E5 防误粘色值**：紧接着上面刚吸完色（不做外部复制），在画布上按 `Ctrl+V` —— 画布上**不会**冒出写着 `#RRGGBB` 的文本便签；随后去外部记事本再复制一次文本（或复制另一段 `#RRGGBB` 文字）回画布 `Ctrl+V`，文本便签功能恢复正常；
  8. **E2-Lite 开启与左键平移**：左下 HUD 最右侧点锁图标（或按 `Ctrl+Shift+L` / 主菜单「锁定画布」）加锁，锁图标变琥珀色、弹出锁定提示；此时在图上左键拖动 = 平移整个画布视图，**不会移动图片、不会框选出选区**；滚轮缩放和中键平移正常；
  9. **E2-Lite 编辑全拦截**：锁定态按 `Delete`、`Ctrl+V`、`Ctrl+Z`、切换工具画矩形都改不了画布内容（弹「画布已锁定」提示）；右键画布只出现「解锁画布 / 适应全图」两项；主菜单也只剩精简只读项（没有导入图片/设置）；
  10. **E2-Lite 解锁途径**：分别试 ①按 `Esc` 解锁、②点 HUD 锁图标解锁、③按 `Ctrl+Shift+L` 解锁；解锁后图片恢复正常选中/拖动，且整个加锁/解锁过程按 `Ctrl+Z` 没有多出「锁定」撤销步；
  11. **E2-Lite 编辑态保护**：先在裁剪模式中或双击文字进入编辑态时尝试 `Ctrl+Shift+L` 加锁，应提示「请先完成或取消文字编辑 / 裁剪后再锁定画布」且**不丢未确认内容**；完成编辑后再加锁正常。

> 复验通过后收尾：①清账 commit（把 V-BATCH-V 与已交付小节从 `plan.md` 清空、`CHANGELOG.md` 回填复验日期）→ ②独立 `chore(release): bump version to 0.9.0`（改根 `Cargo.toml` 与 `Cargo.lock` 版本号，非沙箱跑门禁）→ 用户自行 push / 打 tag。
> 后续可选文档尾巴：内置帮助画布 `assets/help.prz` 尚未补 `F11`/`Tab`/`Ctrl+Shift+L` 等新键位说明（二进制画布文件，未在本批改动）。
---



## 对标 BeeRef / PureRef / Excalidraw 功能增强建议（E 批次，2026-12-24 立项；E3/E4/E5/E2-Lite 已拍板入上方 v0.9.0 批次）

> **BeeRef 覆盖核对结论**：BeeRef 官网列出的全部核心功能（移动/缩放/旋转/裁剪/翻转、按宽/高/面积批量归一、
> 横/竖/最优排列、文字便签、置顶 + 无边框悬浮）PReferZ 均已覆盖且超集。**功能本体无欠账，唯一硬伤是 `.bee` 旧档不能直接打开**。
> 下面的 E1–E8 是已核对代码确认「当前未实现」的建议，不代表已承诺排期，等用户点菜后把选中项移入实施批次。

| # | 建议项 | 价值与对标 | 现状 / 实现思路与工作量预估 |
|---|---|---|---|
| E1 | `.bee` 一次性只读导入器 | 让老 BeeRef 用户无损搬家（补 BeeRef 覆盖的唯一硬缺口） | ADR-0004 维持 `.prz` 唯一读写格式不变，只在打开对话框额外允许选 `.bee` 做**单向只读导入**：用 `SQLITE_OPEN_READ_ONLY` 读 BeeRef 9 列 items + transform 分列 + sqlar 图片，映射为 Pixmap/Text（忽略不支持的属性），导入后 `current_file = None` 要求另存为 `.prz`。L1 解析放 `preferz-fileio` 纯函数，配真实 `.bee` fixture 单测。工作量：中 |
| E2 | 防误触锁定（锁定画布 / 锁定选中项） | 对标 PureRef 的 Lock；与已有「置顶 + 无边框 + 背景透明悬浮看图板」组合后刚需 | 画布锁（或锁选中 item）：锁定项跳过移动/缩放/旋转/删除/对齐修改，仍可选中查看、画布仍可平移缩放；HUD 加锁图标按钮（图标需核对思源黑体 cmap 有字形，如 🔒 在单色 emoji 字体里要实测）。工作量：小–中 |
| E3 | `F11` 全屏 + 一键纯净视图 | PureRef 的 borderless/全屏看图、BeeRef 极简无干扰界面 | `F11` 在 `BindKey` 里存在但当前无 Action 绑定 → 新增 `Action::ToggleFullscreen` 发 `ViewportCommand::Fullscreen`；另加「纯净视图」开关一次隐藏主菜单、左右面板、顶部工具栏、左下 HUD 等全部 chrome（Esc / 再按快捷键退出），现有 `T`/`N` 只管单个面板保留不动。工作量：小 |
| E4 | 自定义画布背景色 + 画布透明棋盘格 | 画师对色值依赖 18% 中性灰；透明 PNG 参考图需要棋盘格看 alpha 边缘（对标 PureRef 自定义底色） | 现状 `theme.canvas_bg(ctx)` 只随 Dark/Light 主题；设置面板加底色预设（18% 中性灰 `#808080`、深灰、白）+ 自定义取色与棋盘格开关，棋盘格 draw 纹理在导出对话框 `draw_checkerboard` 已有现成实现可提炼复用；导出合成图背景色规则保持不变。工作量：小 |
| E5 | 取色器升级（复制 HEX/RGB + 色卡浮层） | 参考图取色后填进 PS/Blender 色值是核心动作；对标 PureRef 取色复制 | 现状 `pick_color_at` 只更新 `color_sample` 浮层不复制；补「点击采样后自动复制 `#RRGGBB` 到剪贴板（或按钮复制）+ 浮层显示 Hex 字符串与 RGB 数值」。全局屏幕取色（跨窗口吸色）需 Win32 屏幕 DC 截图，列为二期可选，不和画布取色混在一起。工作量：小（依赖 G5 先修裁剪取色偏移） |
| E6 | 选区主色板提取 | 参考图 → 一键生成配色色板放画布旁，画手/设计常用 | 纯 L1 算法放 `preferz-core`（从 `rgba_pixel_cache` 抽样像素做中位切分或 k-means 取 Top-N 主色，零新依赖），UI 侧生成一排小矩形 Shape 色块（或带 Hex 文本）`AddItems` 一条 undo。工作量：中 |
| E7 | 对象间拖拽对齐参考线 + 边缘/中心磁吸 | **Excalidraw 对齐手感中最核心、目前最显差距的一块** | 现状 `core/snap.rs` 只算线性对象端点吸附轮廓，`drag.rs` 只有 `line_snaps`，移动图片/形状时无对齐提示。在 core 新增 L1 planner：拖动时以选中项组 AABB 的 left/centerX/right、top/centerY/bottom 对比其它可见项（排除自身与组内/选中项），屏幕阈值如 6px 换算画布容差，求最小吸附位移与匹配参考线线段；`drag.rs` 移动预览接入位移并在 L3 画虚线（Shift 约束轴与正交吸附规则需先定优先级）。工作量：中–大 |
| E8 | 非破坏亮度/对比度/饱和度调节（可选，后置） | 压淡参考图当底稿、看明暗大关系；对标 PureRef 图像调节方向 | 与现有 `grayscale` 一样只存参数到 `ItemKind::Pixmap`（`#[serde(default)]` 零迁移），参数化纹理缓存（key 含亮度/对比度/饱和度哈希或只生成当前参数纹理）；排在后面不抢 P0/P1 资源。工作量：中 |

**E 批次建议点菜顺序（供拍板参考）**：`E3 全屏/纯净` + `E4 背景色/棋盘格` + `E2 防误触锁定`（都很小，可直接合成一个「悬浮看图体验包」独立 `feat:` 批次）→ `E7 拖拽对齐参考线`（画布手感收益最大）→ `E5 取色复制` → `E1 .bee 导入` → `E6 色板` → `E8 调色`。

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
