# PReferZ — Agent Instructions

## Stack

- **Rust** (stable, >= 1.95), edition 2021 — 1.95 的门槛由 egui/eframe 0.38 决定；直接依赖里 rfd 0.18 要 1.92、rusqlite 0.44 要 1.89，均低于它。1.88 起才稳定的 `slice::as_chunks` / `as_chunks_mut` 已在代码中使用
- **GUI**: `egui` + `eframe` 0.38 (glow backend，显式关默认 features 绕开 wgpu；`clipboard` / `system_fonts` 两个 feature 需**显式**开启；`egui/monochrome_emoji_fonts` 也需显式开，否则 0.37 起不再内嵌单色 emoji 字体，图标 emoji 会回落到系统彩色字体)
- **2D geometry**: `euclid` (parameterized `CanvasSpace` / `ScreenSpace`)
- **Undo**: 全手写——`preferz-core::commands::Command` trait + `preferz_core::session::UndoStack`（GUI 与 CLI 模式共用）；不依赖任何第三方 undo crate
- **File I/O**: `rusqlite` (`.prz` SQLite + sqlar), `image`
- **File dialog**: `rfd`; **clipboard**: `arboard`; **config**: 手写 JSON（`~/.preferz/config.json` + `recent.json`，serde_json + `std::env` 取 home，**无 confy / dirs 依赖**）
- **字体**: 思源黑体（OFL）+ 851 远星夜行手写体（GB2312+ASCII 子集入库，原始 ttf 不进 git），经 `crates/preferz/build.rs` deflate 压缩嵌入、运行时解压（`flate2`）；重新生成子集的方法见 `assets/FONT_LICENSES.md`
- **Workspace**: `crates/preferz`（**单二进制多模式**：无参/位置参数 = GUI，`--mcp`/`--exec`/`--headless` = 无头 CLI，Blender 式）、`crates/preferz-core`, `crates/preferz-fileio`（两个 lib）

## Commands

```
cargo check --workspace          # fast typecheck
cargo test --workspace           # unit tests
cargo run -p preferz             # run app（GUI；位置参数 = 打开 .prz）
cargo run -p preferz -- --headless  # headless JSONL REPL (stdin/stdout, 每行一个 JSON)
cargo run -p preferz -- --mcp    # stdio MCP server (JSON-RPC 2.0 双栈协议)
cargo build --release -p preferz # release binary（GUI + CLI 同一个 exe）
```

## 必跑检查（提交前 / CI 强制）

`cargo fmt` 和 `cargo clippy` 已接入 CI（`.github/workflows/ci.yml`），PR 不通过会失败。本地提交前请先跑一遍：

```
cargo fmt --all --check         # 格式化检查，未通过时运行 cargo fmt 自动修正
cargo clippy --workspace --all-targets -- -D warnings   # 把警告当错误，必须零警告
```

约定：
- 所有代码必须保持 `cargo fmt` 干净（提交前 `cargo fmt`）。
- `cargo clippy -D warnings` 必须零警告；新增代码不要引入新的 lint 警告。
- 不要用 `#[allow(...)]` 静默绕过 lint，除非有充分理由并注明。

本地已安装 git pre-commit 钩子（`.git/hooks/pre-commit`），`git commit` 前自动跑 `cargo fmt --check`，不通过会阻止提交。注意 `.git/hooks/` 不入库，clone 到新机器后需重新放置该钩子（可运行 `cargo fmt --all --check` 替代）。

## Architecture (3 crates)

```
preferz (single binary, eframe::App + headless CLI modes)
  ├── preferz-core        Item, Transform, Scene, Commands, Session(Scene+ViewportState+UndoStack),
  │                       Arrange, ViewportState, snap, freedraw, chart, mermaid,
  │                       color_space(基色存储 + 暗色滤镜 + 旧档颜色迁移),
  │                       rpc(JSONL/MCP 协议核心)
  └── preferz-fileio      PrzFile, ImageLoader, Exporter, schema
```

`PReferZApp` holds a single `preferz_core::Session { scene, viewport, undo_stack }`. `update()` dispatches each frame.
**单二进制多模式（Blender 式，2026-10-15 合并 preferz-cli）**：`main.rs` 按 args 分流——
无参 / 位置参数 `.prz`（双击关联与链接 badge spawn）/ `--help-doc` → GUI；
`--mcp` / `--exec` / `--headless` 任一出现 → `preferz::cli::run`（无头 JSONL / MCP stdio，
eframe 不启动）。协议细节与命令集见 `crates/preferz/src/cli/mod.rs` 顶部文档（`--help` 同源）。
release 构建的 windows 子系统（无 console）下，CLI 模式交互式调用由
`cli::console::attach_parent_console_if_interactive` 补挂父 console（std 句柄已被
管道重定向的 agent 场景自动跳过；必须发生在任何 std IO 之前）。
JSONL 协议与 MCP stdio JSON-RPC 的**协议核心下沉在 `preferz-core/src/rpc/`**（手写，
零新依赖，egui-free L1）：`RpcDoc` trait 抽象文档宿主（CLI `CliDoc` / GUI `GuiDoc`
各自实现 open/save），`dispatch` / `handle_message` 泛型于 `&mut impl RpcDoc`。
双栈协议——新栈 2026-07-28 无状态 spec（`server/discover` + `_meta` 协议版本校验回
-32022 + `resultType`）与旧栈（≤2025-11-25 `initialize` 握手）按请求特征分流；26 个
工具（7 个手写 + 19 个 ops 注册表）与 JSONL 命令一一对应（`tools/call` 直投 dispatch；
创建类 2026-12-31 合并为 `add` + `kind`，转义舱 `add_raw`，见 specs/mcp-protocol.md §7.12），
共享同一 undo 通道（`screenshot` 例外：GUI 侧两拍异步截图，见 `mcp_serve.rs`；headless 恒报结构化错误）。
**`--mcp` 是代理桥（OpenCADStudio 模式，单一天选窗口）**：GUI 启动即内嵌本地 TCP
监听，握手文件 `~/.preferz/mcp-endpoint.json`（`{port, token, pid}`；config
`mcp_listen` 默认开）是「哪个窗口被 agent 控制」的唯一事实源。多实例三态状态机
（`McpServe::tick` 每 1s 收敛）：`Active`（持有文件）/ `Standby`（文件空出自动认领）/
`Disabled`（用户手动关，不自动认领）；启动时文件空闲/陈旧才认领，**他人活跃则本窗口
默认关闭（Disabled）**——不弹窗、不抢控制权，旧窗口退出也不自动接管。
**从存活实例手里夺控制权一律先问，且只由用户主动开启触发**（`TakeoverRequest` +
`render_mcp_takeover_prompt`）：用户在关闭/待命窗口点徽标「打开」才登记接管请求并
弹确认框（提示会断开旧窗口），点「接管本窗口」才写握手文件；启动撞上他人活跃不再弹窗。
探活三态 `probe_owner`：只有「连接被拒 / 对端回绝」才算死（清陈旧 + 认领），
读超时一律当存亡不明、按「他人活跃」处理（本窗口默认关闭）。`--mcp` 探测到
活实例则**纯转发**（工具实时操作已打开窗口的画布），无实例则降级 headless 单文档
模式；连接/验活失败顺手删除陈旧握手文件（崩溃残留自愈，配合待命实例认领）。
测试用 `PREFERZ_MCP_ENDPOINT` 环境变量隔离握手文件路径。
**无头导出（PNG/SVG）不在 CLI 范围**——渲染依赖 binary 层 egui Context。

`PReferZApp` is defined in `crates/preferz/src/preferz_app/` — `mod.rs` keeps the struct + shared types/constants + `ui()` dispatch, with per-cluster method groups split into sibling submodules (`export`/`config`/`background_ops`/`render`/`present`/`text_edit`/`context_menu`/`file_io`/`actions`/`settings`/`drag`/`props`); each does `use super::*;` to reach the parent's private vocabulary.

**Layering (core-sink discipline).** `preferz-core` holds only side-effect-free domain decisions over core types (L1) — egui-free, headless-testable, e.g. `ViewportState`, `snap`, `arrange` planners, `Scene::content_bounding_rect`. egui↔core orchestration (L2: event reads, live `ViewportState`/`UndoStack`/`DragState`, `request_repaint`, `BackgroundOps`, config persistence) and egui rendering (L3, `ui/`) both stay in the binary.

## Must-Know Conventions

- **All item mutations go through the undo stack.** Never mutate `Item.transform` or `Scene.items` directly in the UI layer.
- **Item IDs are `uuid::Uuid`.** Do not use integer auto-increment ids.
- **Three coordinate systems**: `ScreenSpace` (pixels), `Viewport` (screen/zoom), `CanvasSpace` (world). Use `euclid` types — never cast between them with raw `f32`.
- **Coordinate boundary is sealed at `ViewportEgui`.** `preferz_core::ViewportState` (and all core geometry) speaks only egui-free `Screen*`/`Canvas*` euclid types. The single `egui::Pos2 ↔ ScreenPoint` / `egui::Rect ↔ ScreenRect` conversion seam lives in the binary's `viewport.rs` (`ViewportEgui` trait: `pos2_to_canvas`/`canvas_to_pos2`/`canvas_rect_to_egui`/`set_screen_rect_egui`/`pan_by_screen_egui`/`zoom_at_egui`). Do not push `egui` types into core; convert at this trait, once, on the L2 input / L3 paint edges.
- **Texture ownership**: `egui::TextureHandle` lives on `egui::Context`. Create/release textures inside `update()`. Do not hold bare `TextureId` across frames without registration.
- **Screenshots go through `Context::request_screenshot(cb)`.** egui 0.37 删除了 `egui::Event::Screenshot` 与 `egui::UserData`，`ViewportCommand::Screenshot` 改收 `ScreenshotCallback`。回调在**下一帧渲染完成后**于绘制阶段触发，回调里直接做 PNG 编码并回包；`PendingScreenshot` 队列退化为纯超时兜底（3s），回包权由 `Arc<AtomicBool>` compare_exchange 仲裁，保证同一请求 id 只回一帧。
- **Undo "preview" mode**: interactive drag/scale rotates items directly, then `push(cmd)` on release with `skip_first_redo: true`. `skip_first_redo` 是全手写 `Command` impl 上的字段（本项目不依赖任何第三方 undo crate），语义：预览已改过状态，首次 redo 跳过以免二次应用。
- **`.prz` is the only format**（`.bee` 兼容层已移除，commit `62692a8`）：`.prz` 为 SQLite，含 `items`（5 列，主键为 UUID 字符串，transform 存单列 JSON）、`sqlar`（`name` / `sz` 未压缩大小 / `data` 压缩 blob）、`metadata`（`format` 恒为 `prz`、视口状态、`next_z`）。与 BeeRef `.bee` **不兼容**：后者 items 为 9 列、INTEGER 主键、transform 分列存储，且会写 `PRAGMA user_version`；详见 spec §5.4。`PrzFile::open()` 校验 `metadata.format == 'prz'`，不符直接报错。
- **All shortcuts dispatch through `keymap.rs` (`Action` 查表).** 新增动作用 `Action` 变体 + `default_binds()` + 进 `Action::ALL`，不直接 `ctx.input` 查键。硬约束：`Ctrl+C/X` 用 `on_release` 释放沿（egui-winit 拦截 `is_copy_command` 按下沿发 `Event::Copy/Cut`），修饰键读 `Event::Key` 自带 `modifiers` 不用帧末全局 `i.modifiers`；`Ctrl+V` 走 `keymap.paste_trigger` 按下沿三态归一（`Event::Paste` / `PasteImage` / `Key` 按下）+ 文件列表无按下事件时的释放沿兜底，且不得再加释放沿重复触发（防双粘）；修饰键严格匹配；`Esc` 有硬兜底；egui 0.37 的 `Event::Key.key` 是逻辑键，`Shift+数字` 类绑定靠 `physical_key` 回退命中。设置面板**不做**键鼠改绑 UI（ADR-0007 / D6），派发架构保留。
- **All user-visible strings go through i18n**：`t(self.lang, T::X)` / `fill(...)`，不硬编码中英文文案（历史上曾因此出过 EN 界面弹中文的 bug）；英文表禁 CJK，`i18n::tests::english_table_contains_no_cjk` 回归把关。
- **`.prz` 向后兼容（I4 决策）**：`ItemKind` 新增字段一律 `#[serde(default)]`，不动 `USER_VERSION`（kind 整体存 JSON blob，通常零迁移）；items 表加列用 `pragma_table_info` 检测 + `ALTER TABLE` 就地迁移（先例：`group_id`）。
- **Image decode runs on background threads** (`std::thread::spawn`), post result via channel, call `egui_ctx.request_repaint()`.
- **Canvas rendering**: egui is immediate-mode — viewport culling is mandatory. LOD (thumbnail textures at small zoom) is Phase 5+.

## Gotchas

1. **egui has no retained mode.** Every visible item redraws every frame. If you add an item, call `request_repaint()` or rely on event-driven repaint.
2. **Text editing** uses an egui `TextEdit` widget overlaid at the item's screen position — not a native editor.
3. **`euclid::Transform2D`** uses column-major convention. Rotation is in radians. `with_anchor()` is the correct way to scale/rotate around a point.
4. **`rfd::FileDialog`** blocks the main thread on some platforms — wrap in a thread if opening large directories.

## File Conventions

- Source files: one public struct/enum per file, module re-exports in `lib.rs` / `mod.rs`.
- Tests: unit tests co-located in `src/` (use `#[cfg(test)] mod tests`), integration tests under `tests/`.
- Commit convention: conventional commits preferred.

## 发布流程

手动流程（**不用** `cargo-release` / `scripts/release.ps1`——项目 `publish = false`
不发 crates.io，cargo-release 的 crates.io 版本冲突检查无意义且本地网络不通）。

### 发布步骤（v0.4.0 起的惯例）

1. 确保工作区干净、`release-notes/vX.Y.Z.md` 已提交（`release.yml` 强依赖，
   缺失会构建失败）
2. 手动 bump 版本：根 `Cargo.toml` `[workspace.package] version`（三个 crate
   均 `version.workspace = true`，一处 bump 全同步）；跑 `cargo check` 更新
   `Cargo.lock`
3. 提交：`chore: release vX.Y.Z`（先例 `e0549ca`）
4. 手动打轻量 tag：`git tag vX.Y.Z`，然后 `git push && git push --tags`
5. push 触发 GitHub Actions `.github/workflows/release.yml`，构建三平台产物并创建 GitHub Release

### 残留配置（未清理，无害）

- `Cargo.toml` — `[workspace.metadata.release]` 段（cargo-release 专用，不再使用）
- `scripts/release.ps1` — 旧发布脚本（不再使用）

## Docs

Documentation follows the llaia layout, all under `.agents/`:

| Entry | Content |
|---|---|
| `.agents/plan.md` | Forward-looking roadmap: Excalidraw 打磨剩余项（#18 相乘叠合，先不做）+ E 批次剩余建议（E1 `.bee` 导入 / E2-Full 逐项锁 / E6 色板 / E8 调色）+ 远期 / 未决。**Read first when picking up work.** 已交付项的归档在 `CHANGELOG.md`（含决策点 D/I/L 系列），不重复维护。 |
| `.agents/CHANGELOG.md` | Delivery archive of all completed work, 唯一归档处：每项的实现要点、测试计数、决策点（§D / §I / §L 系列）。 |
| `.agents/specs/` | Design specs: `preferz-spec.md` (full design spec with phases, data models, API details), `shapes-and-frame-slides-design.md`, `linear-object-design.md`, `mcp-protocol.md` (MCP server protocol contract, 2026-07-28 dual-stack) |
| `.agents/adr/` | Architecture decision records (NNNN-title, one decision each) |
| `.agents/release-notes/` | Per-version release notes, one file per tag: `v0.1.1.md` ↔ tag `v0.1.1` (`TEMPLATE.md` + `README.md` for the convention). Must be committed **before** tagging — `release.yml` reads `${GITHUB_REF_NAME}.md` as the Release body and fails the build if absent. |

Read `.agents/specs/preferz-spec.md` before implementing any feature beyond a bug fix. Completed work goes to `.agents/CHANGELOG.md`; upcoming plans live directly in `.agents/plan.md` (no separate plan docs — one plan in flight at a time).
