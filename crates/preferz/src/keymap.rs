//! 键盘快捷键映射：可序列化、可重绑定、可持久化。
//!
//! 设计要点见 `.agents/CHANGELOG.md` §Phase 6（原 keymap-config-plan 已归档）。三条容易踩的约束：
//!
//! 1. [`KeyBind::on_release`] —— 绑定可表达「按下触发 / 释放触发」。Copy/Cut 因
//!    egui-winit 拦截按下沿的 `is_copy_command` / `is_cut_command` 而发 `Event::Copy` /
//!    `Event::Cut`，仍用释放沿（修饰键读 `Event::Key` 自带的 `modifiers`）。
//!    Paste 自 CB3 起改走 [`paste_trigger_from_events`] 按下沿三态归一（消费 egui-winit
//!    发出的 `Event::Paste` / `Event::PasteImage` / `Key` 按下，外加无事件时的释放沿兜底），
//!    不再依赖释放沿，与持久化 `on_release` 标志解耦（兼容旧 config.json）。
//! 2. 修饰键**严格匹配**（ctrl/shift/alt 三者全等），否则 `Ctrl+Alt+S` 会误触发
//!    绑定在 `Ctrl+S` 上的动作。
//! 3. `Esc` 有硬兜底（D1-a）：无论怎么改绑，都能退出裁剪 / 绘制工具 / 取色器。
//!    兜底在 [`crate::preferz_app::PReferZApp::handle_shortcuts`] 里先于本模块查表。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// 可绑定的按键。自有枚举而非复用 `egui::Key`——后者不实现 `Serialize`，
/// 且落盘需要一个稳定的字面表示（用户改绑、升级后仍要能读回来）。
///
/// 只覆盖「可绑定」的子集，不必镜像 `egui::Key` 的全部变体。
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BindKey {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Space,
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    OpenBracket,
    CloseBracket,
}

impl BindKey {
    pub fn to_egui(self) -> egui::Key {
        use BindKey::*;
        match self {
            A => egui::Key::A,
            B => egui::Key::B,
            C => egui::Key::C,
            D => egui::Key::D,
            E => egui::Key::E,
            F => egui::Key::F,
            G => egui::Key::G,
            H => egui::Key::H,
            I => egui::Key::I,
            J => egui::Key::J,
            K => egui::Key::K,
            L => egui::Key::L,
            M => egui::Key::M,
            N => egui::Key::N,
            O => egui::Key::O,
            P => egui::Key::P,
            Q => egui::Key::Q,
            R => egui::Key::R,
            S => egui::Key::S,
            T => egui::Key::T,
            U => egui::Key::U,
            V => egui::Key::V,
            W => egui::Key::W,
            X => egui::Key::X,
            Y => egui::Key::Y,
            Z => egui::Key::Z,
            Num0 => egui::Key::Num0,
            Num1 => egui::Key::Num1,
            Num2 => egui::Key::Num2,
            Num3 => egui::Key::Num3,
            Num4 => egui::Key::Num4,
            Num5 => egui::Key::Num5,
            Num6 => egui::Key::Num6,
            Num7 => egui::Key::Num7,
            Num8 => egui::Key::Num8,
            Num9 => egui::Key::Num9,
            F1 => egui::Key::F1,
            F2 => egui::Key::F2,
            F3 => egui::Key::F3,
            F4 => egui::Key::F4,
            F5 => egui::Key::F5,
            F6 => egui::Key::F6,
            F7 => egui::Key::F7,
            F8 => egui::Key::F8,
            F9 => egui::Key::F9,
            F10 => egui::Key::F10,
            F11 => egui::Key::F11,
            F12 => egui::Key::F12,
            Space => egui::Key::Space,
            Enter => egui::Key::Enter,
            Escape => egui::Key::Escape,
            Tab => egui::Key::Tab,
            Backspace => egui::Key::Backspace,
            Delete => egui::Key::Delete,
            Insert => egui::Key::Insert,
            Home => egui::Key::Home,
            End => egui::Key::End,
            PageUp => egui::Key::PageUp,
            PageDown => egui::Key::PageDown,
            ArrowUp => egui::Key::ArrowUp,
            ArrowDown => egui::Key::ArrowDown,
            ArrowLeft => egui::Key::ArrowLeft,
            ArrowRight => egui::Key::ArrowRight,
            OpenBracket => egui::Key::OpenBracket,
            CloseBracket => egui::Key::CloseBracket,
        }
    }

    /// 反查；`egui::Key` 中属于「不可绑定」集合的变体返回 `None`。
    pub fn from_egui(key: egui::Key) -> Option<Self> {
        use BindKey::*;
        Some(match key {
            egui::Key::A => A,
            egui::Key::B => B,
            egui::Key::C => C,
            egui::Key::D => D,
            egui::Key::E => E,
            egui::Key::F => F,
            egui::Key::G => G,
            egui::Key::H => H,
            egui::Key::I => I,
            egui::Key::J => J,
            egui::Key::K => K,
            egui::Key::L => L,
            egui::Key::M => M,
            egui::Key::N => N,
            egui::Key::O => O,
            egui::Key::P => P,
            egui::Key::Q => Q,
            egui::Key::R => R,
            egui::Key::S => S,
            egui::Key::T => T,
            egui::Key::U => U,
            egui::Key::V => V,
            egui::Key::W => W,
            egui::Key::X => X,
            egui::Key::Y => Y,
            egui::Key::Z => Z,
            egui::Key::Num0 => Num0,
            egui::Key::Num1 => Num1,
            egui::Key::Num2 => Num2,
            egui::Key::Num3 => Num3,
            egui::Key::Num4 => Num4,
            egui::Key::Num5 => Num5,
            egui::Key::Num6 => Num6,
            egui::Key::Num7 => Num7,
            egui::Key::Num8 => Num8,
            egui::Key::Num9 => Num9,
            egui::Key::F1 => F1,
            egui::Key::F2 => F2,
            egui::Key::F3 => F3,
            egui::Key::F4 => F4,
            egui::Key::F5 => F5,
            egui::Key::F6 => F6,
            egui::Key::F7 => F7,
            egui::Key::F8 => F8,
            egui::Key::F9 => F9,
            egui::Key::F10 => F10,
            egui::Key::F11 => F11,
            egui::Key::F12 => F12,
            egui::Key::Space => Space,
            egui::Key::Enter => Enter,
            egui::Key::Escape => Escape,
            egui::Key::Tab => Tab,
            egui::Key::Backspace => Backspace,
            egui::Key::Delete => Delete,
            egui::Key::Insert => Insert,
            egui::Key::Home => Home,
            egui::Key::End => End,
            egui::Key::PageUp => PageUp,
            egui::Key::PageDown => PageDown,
            egui::Key::ArrowUp => ArrowUp,
            egui::Key::ArrowDown => ArrowDown,
            egui::Key::ArrowLeft => ArrowLeft,
            egui::Key::ArrowRight => ArrowRight,
            egui::Key::OpenBracket => OpenBracket,
            egui::Key::CloseBracket => CloseBracket,
            _ => return None,
        })
    }

    /// UI 显示名。字母/数字/Fn 用裸名，其余用可读名。
    pub fn display(self) -> &'static str {
        use BindKey::*;
        match self {
            A => "A",
            B => "B",
            C => "C",
            D => "D",
            E => "E",
            F => "F",
            G => "G",
            H => "H",
            I => "I",
            J => "J",
            K => "K",
            L => "L",
            M => "M",
            N => "N",
            O => "O",
            P => "P",
            Q => "Q",
            R => "R",
            S => "S",
            T => "T",
            U => "U",
            V => "V",
            W => "W",
            X => "X",
            Y => "Y",
            Z => "Z",
            Num0 => "0",
            Num1 => "1",
            Num2 => "2",
            Num3 => "3",
            Num4 => "4",
            Num5 => "5",
            Num6 => "6",
            Num7 => "7",
            Num8 => "8",
            Num9 => "9",
            F1 => "F1",
            F2 => "F2",
            F3 => "F3",
            F4 => "F4",
            F5 => "F5",
            F6 => "F6",
            F7 => "F7",
            F8 => "F8",
            F9 => "F9",
            F10 => "F10",
            F11 => "F11",
            F12 => "F12",
            Space => "Space",
            Enter => "Enter",
            Escape => "Esc",
            Tab => "Tab",
            Backspace => "Backspace",
            Delete => "Del",
            Insert => "Insert",
            Home => "Home",
            End => "End",
            PageUp => "PgUp",
            PageDown => "PgDn",
            ArrowUp => "↑",
            ArrowDown => "↓",
            ArrowLeft => "←",
            ArrowRight => "→",
            OpenBracket => "[",
            CloseBracket => "]",
        }
    }
}

/// 一个完整绑定：按键 + 修饰键 + 触发沿。
///
/// `ctrl` 表达的是**平台主键修饰**（Windows/Linux 的 Ctrl、macOS 的 ⌘），而非字面
/// Ctrl 键：egui-winit 在 Win/Linux 令 `command = ctrl`，在 macOS 令 `command = mac_cmd`，
/// 匹配统一走 [`egui::Modifiers::command`]。序列化字段名保持 `ctrl` 以兼容旧配置。
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct KeyBind {
    pub key: BindKey,
    /// 平台主键修饰（Win/Linux=Ctrl，macOS=⌘）。
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// `true` = 释放时触发（目前 Copy/Cut 使用，见模块文档第 1 条）。
    /// Paste 走 `paste_trigger_from_events`，忽略此标志。
    #[serde(default)]
    pub on_release: bool,
}

impl KeyBind {
    const fn new(key: BindKey) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
            on_release: false,
        }
    }

    const fn ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }

    const fn shift(mut self) -> Self {
        self.shift = true;
        self
    }

    const fn alt(mut self) -> Self {
        self.alt = true;
        self
    }

    const fn on_release(mut self) -> Self {
        self.on_release = true;
        self
    }

    /// `"Ctrl+Shift+S"` 这样的展示串。非 macOS 顺序固定为 Ctrl → Alt → Shift → 键。
    ///
    /// 平台差异走 [`Self::display_on`]：macOS 上用系统符号写（`⌘⇧S`），
    /// 其余平台用 `+` 连接的英文名，避免 Mac 用户看到 `Ctrl` 找不到键。
    pub fn display(&self) -> String {
        self.display_on(cfg!(target_os = "macos"))
    }

    /// 指定平台语义的展示串，供单测锁定两种写法（不依赖编译目标平台）。
    ///
    /// macOS 写法只用内嵌字体里**确有字形**的符号：`⌘`(U+2318) 与 `⇧`(U+21E7)
    /// 在思源黑体中存在；`⌥`(U+2325) 与 `⌫`(U+232B) 在内嵌的全部字体
    /// （思源黑体 / 851 手写体 / egui 默认的 Ubuntu、Hack、NotoEmoji、
    /// emoji-icon-font）里都没有字形，写出来是豆腐块，故 Option 仍写 `Alt`。
    fn display_on(&self, macos: bool) -> String {
        let mut s = String::new();
        if macos {
            if self.alt {
                s.push_str("Alt+");
            }
            if self.ctrl {
                s.push('\u{2318}');
            }
            if self.shift {
                s.push('\u{21E7}');
            }
            s.push_str(self.key.display());
            return s;
        }
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        s.push_str(self.key.display());
        s
    }
}

/// 可绑定的动作。变体即配置文件的 key，改名会破坏既有用户的配置。
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    // 文件
    NewCanvas,
    OpenProject,
    LoadImage,
    Save,
    SaveAs,
    /// 退出应用（macOS ⌘Q；Windows/Linux Ctrl+Q）。不直接退进程——
    /// 发 `ViewportCommand::Close`，复用「dirty → 保存提示」的既有流程。
    Quit,
    /// 关闭当前窗口（macOS ⌘W；Windows/Linux Ctrl+W）。单窗口应用下与 `Quit`
    /// 等效，但语义分开：将来做多窗口时两者行为不同，不必再改配置键名。
    CloseWindow,
    /// 导出选中区域（Excalidraw 同款 `Ctrl+Shift+E`）：弹出导出对话框
    /// （实时预览 + 透明背景开关 + PNG / SVG / 复制到剪贴板）。无选中时忽略。
    ExportSelection,
    // 编辑
    Undo,
    Redo,
    Paste,
    /// 以指定格式粘贴系统剪贴板图片（`Ctrl+Alt+C`，仿 PowerPoint「粘贴为」）：
    /// 弹小窗选 PNG / JPG / WebP(无损)，后台重编码后入库。
    PasteAs,
    /// 复制选中项（Excalidraw 同款 `Ctrl+C`）。单张图片时同时写入系统剪贴板
    /// （可粘到外部应用）；多张图 / 形状 / 混合选区只进应用内剪贴板缓冲。
    /// 必须用释放沿，同 Paste（egui-winit 拦截 `is_copy_command`）。
    Copy,
    /// 剪切选中项（Excalidraw 同款 `Ctrl+X`）：同 Copy 分流 + 删除选中
    /// （删除走 undo stack）。释放沿绑定，同 Copy。
    Cut,
    DeleteSelected,
    /// 全选所有元素（Excalidraw 同款 `Ctrl+A`）。绑定文本不参与（随容器联动，
    /// 同框选语义）。文本编辑中不派发——TextEdit 自身的 Ctrl+A 全选文字。
    SelectAll,
    /// 取消全部选择（默认 `Ctrl+Shift+A`；Excalidraw 没有专用快捷键，其 Esc
    /// 兼职清空选择——本项目 Esc 已被 `Cancel` 占用，故挂独立组合键）。
    DeselectAll,
    // 视图
    FitToScreen,
    /// 缩放到选中元素（Excalidraw 同款 Shift+2）。
    ZoomToSelection,
    /// 缩放回 100%（Excalidraw 同款 Shift+3），视口中心不动。
    Zoom100,
    TogglePresent,
    // 工具
    ToolSelect,
    ToolRect,
    ToolEllipse,
    ToolDiamond,
    ToolLine,
    /// elbow 连接器（plan #24 DP-1，取代旧 Arrow 工具；键位不变 A/Num5）。
    ToolElbow,
    ToolFrame,
    ToolPolygon,
    /// 徒手绘制（plan #10，Excalidraw freedraw=裸 P；本项目另绑 Num7 对齐数字工具行）。
    ToolFreehand,
    /// 文字（plan #22）：点画布起自由文本。Excalidraw 用裸 T，但本项目裸 T 已被
    /// `ToggleToolbar`（Blender 同款）占用，故只绑数字工具行续位 Num8。
    ToolText,
    // 模式
    Crop,
    ColorPicker,
    ContextMenu,
    // Present 导航（TogglePresent 进入后生效）
    PresentNext,
    PresentPrev,
    PresentFirst,
    PresentLast,
    // 通用取消（Esc 语义；另有硬兜底，见模块文档第 3 条）
    Cancel,
    // 通用确认（裁剪模式应用 / 文本编辑提交）
    Confirm,
    /// 编辑选中项的文本：Text 直接改内容，封闭 Shape 编辑/新建其绑定文本。
    ///
    /// 与 `Confirm` 默认同为 Enter —— 裁剪模式下 Enter 由 `Confirm` 先消费
    /// （`handle_shortcuts` 的分支顺序保证），两者不冲突，也能各自改绑。
    EditText,
    /// 原位复制选中项（Excalidraw 同款 `Ctrl+D`）。副本偏移 10px 画布以防完全重叠，
    /// 一次 undo 即可撤销。裸 D 仍是菱形工具，修饰键严格匹配下两者不冲突。
    DuplicateInPlace,
    /// 编组选中项（plan #13，Excalidraw 同款 `Ctrl+G`）。需 ≥2 项。
    Group,
    /// 解组选中项（plan #13，Excalidraw 同款 `Ctrl+Shift+G`）。
    Ungroup,
    /// 流程图：单选矩形/椭圆/菱形时沿方向克隆节点并连一条双端绑定箭头
    /// （plan #7，Excalidraw 同款 `Ctrl+方向`）。方向取自实际命中的箭头键。
    AddConnectedShape,
    /// 流程图：沿连接箭头把选区跳到该方向的直接绑定邻居（plan #7，
    /// Excalidraw 同款 `Alt+方向`）。不产生命令。
    NavigateConnected,
    /// z-order：置于顶层（`Ctrl+Shift+]`）。
    BringToFront,
    /// z-order：置于底层（`Ctrl+Shift+[`）。
    SendToBack,
    /// z-order：上移一层（`Ctrl+]`）。
    MoveForward,
    /// z-order：下移一层（`Ctrl+[`）。
    MoveBackward,
    /// 切换左侧工具栏显隐（Blender 同款 `T`）。
    ToggleToolbar,
    /// 切换右侧属性栏显隐（Blender 同款 `N`）。
    TogglePropsPanel,
    /// 切换系统全屏窗口（默认 `F11`）。
    ToggleFullscreen,
    /// 切换纯净视图（隐藏全部浮动 chrome，默认 `Tab`，Esc/Tab 退出）。
    TogglePureView,
    /// 画布级防误触锁开关（默认 `Ctrl+Shift+L`；会话态不进 undo/配置）。
    ToggleCanvasLock,
    /// 编辑选中项的超链接（plan #6，Excalidraw 同款 `Ctrl+K`）：打开右侧
    /// 属性栏并聚焦链接输入框。需恰选中 1 项。
    EditLink,
}

impl Action {
    /// 全部动作，供设置面板列出与「恢复默认」重建。
    pub const ALL: &'static [Action] = &[
        Action::NewCanvas,
        Action::OpenProject,
        Action::LoadImage,
        Action::Save,
        Action::SaveAs,
        Action::Quit,
        Action::CloseWindow,
        Action::ExportSelection,
        Action::Undo,
        Action::Redo,
        Action::Paste,
        Action::PasteAs,
        Action::Copy,
        Action::Cut,
        Action::DeleteSelected,
        Action::SelectAll,
        Action::DeselectAll,
        Action::FitToScreen,
        Action::ZoomToSelection,
        Action::Zoom100,
        Action::TogglePresent,
        Action::ToolSelect,
        Action::ToolRect,
        Action::ToolEllipse,
        Action::ToolDiamond,
        Action::ToolLine,
        Action::ToolElbow,
        Action::ToolFrame,
        Action::ToolPolygon,
        Action::ToolFreehand,
        Action::ToolText,
        Action::Crop,
        Action::ColorPicker,
        Action::ContextMenu,
        Action::PresentNext,
        Action::PresentPrev,
        Action::PresentFirst,
        Action::PresentLast,
        Action::Cancel,
        Action::Confirm,
        Action::EditText,
        Action::DuplicateInPlace,
        Action::Group,
        Action::Ungroup,
        Action::AddConnectedShape,
        Action::NavigateConnected,
        Action::BringToFront,
        Action::SendToBack,
        Action::MoveForward,
        Action::MoveBackward,
        Action::ToggleToolbar,
        Action::TogglePropsPanel,
        Action::ToggleFullscreen,
        Action::TogglePureView,
        Action::ToggleCanvasLock,
        Action::EditLink,
    ];

    /// 出厂默认绑定。一个动作可有多个绑定（如翻页的三组键）。
    fn default_binds(self) -> Vec<KeyBind> {
        use Action::*;
        use BindKey::*;
        match self {
            NewCanvas => vec![KeyBind::new(N).ctrl()],
            OpenProject => vec![KeyBind::new(O).ctrl()],
            LoadImage => vec![KeyBind::new(I).ctrl()],
            Save => vec![KeyBind::new(S).ctrl()],
            SaveAs => vec![KeyBind::new(S).ctrl().shift()],
            // 退出 / 关窗：macOS 上 ctrl 字段即 ⌘，故默认就是 ⌘Q / ⌘W；
            // Windows/Linux 为 Ctrl+Q / Ctrl+W（两者此前均未占用）。
            Quit => vec![KeyBind::new(Q).ctrl()],
            CloseWindow => vec![KeyBind::new(W).ctrl()],
            // 导出选区（Excalidraw 同款 Ctrl+Shift+E）
            ExportSelection => vec![KeyBind::new(E).ctrl().shift()],
            Undo => vec![KeyBind::new(Z).ctrl()],
            // 重做保留两个绑定：Ctrl+Shift+Z 与 Ctrl+Y（与改造前行为一致）
            Redo => vec![KeyBind::new(Z).ctrl().shift(), KeyBind::new(Y).ctrl()],
            // 粘贴必须用释放沿，见模块文档第 1 条
            // Paste 默认 Ctrl+V；触发由 paste_trigger 统一（按下沿三态归一 + 释放兜底），
            // on_release 字段保留 false 仅作展示/兼容，paste_trigger 不读它。
            Paste => vec![KeyBind::new(V).ctrl()],
            // 粘贴为：Ctrl+Alt+C（仿 PowerPoint Paste Special）
            PasteAs => vec![KeyBind::new(C).ctrl().alt()],
            // 复制/剪切：egui-winit 拦截 is_copy_command 发 Event::Copy，释放沿触发（读事件自带 modifiers）
            Copy => vec![KeyBind::new(C).ctrl().on_release()],
            Cut => vec![KeyBind::new(X).ctrl().on_release()],
            // macOS 键盘的主删除键是 Backspace(⌫)，Forward Delete 要 Fn+⌫；两者都绑。
            DeleteSelected => vec![KeyBind::new(Delete), KeyBind::new(Backspace)],
            // 全选（Excalidraw 同款 Ctrl+A）。裸 A 是箭头工具，严格修饰匹配不冲突
            SelectAll => vec![KeyBind::new(A).ctrl()],
            // 取消全选：Ctrl+Shift+A（用户习惯；与解组 Ctrl+Shift+G 同型不冲突）
            DeselectAll => vec![KeyBind::new(A).ctrl().shift()],
            // 适应画布 → 对齐 Excalidraw「缩放到适应/Zoom to fit」= Shift+1。
            // 裸 F 让给画框（见下）。
            FitToScreen => vec![KeyBind::new(Num1).shift()],
            // 对齐 Excalidraw：Shift+2 = 缩放到选中，Shift+3 = 缩放回 100%
            ZoomToSelection => vec![KeyBind::new(Num2).shift()],
            Zoom100 => vec![KeyBind::new(Num3).shift()],
            TogglePresent => vec![KeyBind::new(F5)],
            // 以下 6 个工具对齐 Excalidraw：字母键 + 数字键 1–6 双绑定。
            ToolSelect => vec![KeyBind::new(V), KeyBind::new(Num1)],
            ToolRect => vec![KeyBind::new(R), KeyBind::new(Num2)],
            ToolEllipse => vec![KeyBind::new(O), KeyBind::new(Num4)],
            ToolDiamond => vec![KeyBind::new(D), KeyBind::new(Num3)],
            ToolLine => vec![KeyBind::new(L), KeyBind::new(Num6)],
            ToolElbow => vec![KeyBind::new(A), KeyBind::new(Num5)],
            // 画框 → 对齐 Excalidraw frame = F（裸 F 从 FitToScreen 让出）。
            ToolFrame => vec![KeyBind::new(F)],
            // 多边形（Phase I）：Excalidraw 没有独立的多边形工具（它是折线的闭合态），
            // 故无官方键位可对。裸 P 在 Excalidraw 是 freedraw（本项目未实现），
            // 占它会让 Excalidraw 用户按错，故用 Shift+P 让开那个字母位。
            ToolPolygon => vec![KeyBind::new(P).shift()],
            // 徒手绘制（plan #10）：裸 P 对齐 Excalidraw freedraw（此位原为它预留），
            // Num7 续上本项目 1–6 的数字工具行。两者均无修饰键，严格匹配不冲突。
            ToolFreehand => vec![KeyBind::new(P), KeyBind::new(Num7)],
            // 文字（plan #22）：Excalidraw 的裸 T 位在本项目是 ToggleToolbar（Blender
            // 同款，ADR 保留），故续数字工具行绑 Num8。
            ToolText => vec![KeyBind::new(Num8)],
            Crop => vec![KeyBind::new(C)],
            ColorPicker => vec![KeyBind::new(I)],
            ContextMenu => vec![KeyBind::new(P).ctrl().shift()],
            // Present 导航：三个键都翻下一页（与改造前一致）
            PresentNext => vec![
                KeyBind::new(ArrowRight),
                KeyBind::new(Space),
                KeyBind::new(PageDown),
            ],
            PresentPrev => vec![KeyBind::new(ArrowLeft), KeyBind::new(PageUp)],
            PresentFirst => vec![KeyBind::new(Home)],
            PresentLast => vec![KeyBind::new(End)],
            Cancel => vec![KeyBind::new(Escape)],
            Confirm => vec![KeyBind::new(Enter)],
            // Excalidraw 语义：选中对象后按 Enter 直接进入文字编辑
            EditText => vec![KeyBind::new(Enter)],
            // 原位复制：Ctrl+D（裸 D 仍是菱形工具，修饰键严格匹配不冲突）
            DuplicateInPlace => vec![KeyBind::new(D).ctrl()],
            // 编组/解组（plan #13）：Excalidraw 同款 Ctrl+G / Ctrl+Shift+G
            Group => vec![KeyBind::new(G).ctrl()],
            Ungroup => vec![KeyBind::new(G).ctrl().shift()],
            // 流程图（plan #7，Excalidraw 同款）：Ctrl+方向=沿该向创建克隆节点+
            // 绑定箭头；Alt+方向=沿连接跳邻居。Present 导航占的是**裸**方向键，
            // 严格修饰匹配下互不冲突。
            AddConnectedShape => vec![
                KeyBind::new(ArrowUp).ctrl(),
                KeyBind::new(ArrowDown).ctrl(),
                KeyBind::new(ArrowLeft).ctrl(),
                KeyBind::new(ArrowRight).ctrl(),
            ],
            NavigateConnected => vec![
                KeyBind::new(ArrowUp).alt(),
                KeyBind::new(ArrowDown).alt(),
                KeyBind::new(ArrowLeft).alt(),
                KeyBind::new(ArrowRight).alt(),
            ],
            // z-order（Figma/Sketch 风格）：Ctrl+[/]] 上下移一层，
            // 加 Shift 置顶/置底。
            BringToFront => vec![KeyBind::new(CloseBracket).ctrl().shift()],
            SendToBack => vec![KeyBind::new(OpenBracket).ctrl().shift()],
            MoveForward => vec![KeyBind::new(CloseBracket).ctrl()],
            MoveBackward => vec![KeyBind::new(OpenBracket).ctrl()],
            // 面板显隐（Blender 同款）：T = 工具栏，N = 属性栏。裸键，无修饰。
            ToggleToolbar => vec![KeyBind::new(T)],
            TogglePropsPanel => vec![KeyBind::new(N)],
            ToggleFullscreen => vec![KeyBind::new(F11)],
            TogglePureView => vec![KeyBind::new(Tab)],
            ToggleCanvasLock => vec![KeyBind::new(L).ctrl().shift()],
            // 编辑链接（plan #6）：Excalidraw 同款 Ctrl+K
            EditLink => vec![KeyBind::new(K).ctrl()],
        }
    }
}

/// 动作 → 绑定列表。序列化时就是这张表，缺失的动作回落到默认值。
pub type KeymapMap = HashMap<Action, Vec<KeyBind>>;

/// Ctrl+V 粘贴触发输入（CB3：统一 egui-winit 0.38 按下沿拦截后的三种事件形态）。
#[derive(Debug, Clone)]
pub enum PasteTrigger {
    /// egui-winit 已读出非空文本（`Event::Paste`），避免再读一次剪贴板。
    Text(String),
    /// egui-winit 已读出位图（`Event::PasteImage`），避免再 `arboard.get_image()`。
    Image(std::sync::Arc<egui::ColorImage>),
    /// 事件未携带内容（裸 `Key` 命中或文件列表 `CF_HDROP` 的释放沿兜底），自行读系统剪贴板。
    ReadClipboard,
}

/// 按下沿三态归一 + 释放沿兜底（纯函数，`press_consumed` 跨帧记忆本次手势是否已在按下沿触发）：
///
/// egui-winit 0.38 `is_paste_command` 在 V **按下**时无条件 `return`，按剪贴板内容只发其一：
/// 1. 有非空文本 → `[Event::Paste(text)]`（无 `Key` 按下）；
/// 2. 无可读文本但有位图 → `[Event::PasteImage(img)]`（无 `Key` 按下）；
/// 3. 既无非空文本又无可读位图（`CF_HDROP` 文件列表、空剪贴板、`CF_DIB` 等）→ **一个按下事件都不发**，
///    只在松开时发 `Key(V, pressed: false)`。
///
/// 本函数对 1/2 在按下沿立即触发并记 `press_consumed = true` 吞掉后续释放沿；对 3 在释放沿兜底触发；
/// 若按下与释放恰好落在同一帧（`events` 同时含按下与释放），触发后不留下跨帧标记。
/// `binds` 的 `on_release` 字段被有意忽略，从而兼容 config.json 里旧版序列化的 `on_release: true`。
pub fn paste_trigger_from_events(
    binds: &[KeyBind],
    events: &[egui::Event],
    press_consumed: &mut bool,
) -> Option<PasteTrigger> {
    if binds.is_empty() {
        return None;
    }
    let key_match = |b: &KeyBind, key: egui::Key, physical: Option<egui::Key>| -> bool {
        let want = b.key.to_egui();
        key == want || physical == Some(want)
    };
    let mods_match = |b: &KeyBind, m: egui::Modifiers| -> bool {
        m.matches_exact(egui::Modifiers {
            alt: b.alt,
            shift: b.shift,
            command: b.ctrl,
            ..egui::Modifiers::NONE
        })
    };
    let release_hit = events.iter().any(|ev| match ev {
        egui::Event::Key {
            key,
            physical_key,
            pressed: false,
            modifiers,
            ..
        } => binds
            .iter()
            .any(|b| key_match(b, *key, *physical_key) && mods_match(b, *modifiers)),
        _ => false,
    });

    for ev in events {
        if let egui::Event::Paste(text) = ev {
            *press_consumed = !release_hit;
            return Some(PasteTrigger::Text(text.clone()));
        }
    }
    for ev in events {
        if let egui::Event::PasteImage(img) = ev {
            *press_consumed = !release_hit;
            return Some(PasteTrigger::Image(std::sync::Arc::clone(img)));
        }
    }

    let press_hit = events.iter().any(|ev| match ev {
        egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            repeat,
            modifiers,
            ..
        } => {
            !*repeat
                && binds
                    .iter()
                    .any(|b| key_match(b, *key, *physical_key) && mods_match(b, *modifiers))
        }
        _ => false,
    });
    if press_hit {
        if *press_consumed {
            return None;
        }
        *press_consumed = !release_hit;
        return Some(PasteTrigger::ReadClipboard);
    }

    if release_hit {
        if *press_consumed {
            *press_consumed = false;
            return None;
        }
        return Some(PasteTrigger::ReadClipboard);
    }
    None
}

#[derive(Debug, Clone, Default)]
pub struct Keymap {
    map: KeymapMap,
}

impl Keymap {
    /// 出厂默认。
    pub fn default_map() -> KeymapMap {
        Action::ALL
            .iter()
            .map(|a| (*a, a.default_binds()))
            .collect()
    }

    pub fn new() -> Self {
        Self {
            map: Self::default_map(),
        }
    }

    /// 从持久化的部分表构造：已存的照用，缺失或为空的补默认值。
    /// 老配置文件里没有 `keymap` 字段时也会走到这里。
    pub fn from_partial(mut partial: KeymapMap) -> Self {
        for action in Action::ALL {
            match partial.get(action) {
                Some(binds) if !binds.is_empty() => {}
                _ => {
                    partial.insert(*action, action.default_binds());
                }
            }
        }
        Self { map: partial }
    }

    pub fn bindings(&self, action: Action) -> &[KeyBind] {
        self.map.get(&action).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// 该动作当前是否被触发。修饰键**严格匹配**，见模块文档第 2 条。
    pub fn pressed(&self, action: Action, ctx: &egui::Context) -> bool {
        self.pressed_bind(action, ctx).is_some()
    }

    /// 统一的 `Action::Paste` 手势触发（`press_consumed` 由 `PReferZApp` 跨帧持有）。
    pub fn paste_trigger(
        &self,
        ctx: &egui::Context,
        press_consumed: &mut bool,
    ) -> Option<PasteTrigger> {
        let binds = self.bindings(Action::Paste);
        ctx.input(|i| paste_trigger_from_events(binds, &i.events, press_consumed))
    }

    /// 返回该动作当前**实际命中**的绑定（多绑定时取第一个）。供"方向由物理键
    /// 决定"的动作使用（plan #7：`Ctrl+↑↓←→` / `Alt+↑↓←→` 共用一个 Action，
    /// 改绑后仍按命中的键解释方向）。
    pub fn pressed_bind(&self, action: Action, ctx: &egui::Context) -> Option<KeyBind> {
        let binds = self.bindings(action);
        if binds.is_empty() {
            return None;
        }
        ctx.input(|i| {
            // 0.36 起 Event::Key.key 是「逻辑键」（跟随布局/符号），按 Shift+数字时
            // 逻辑键变成 '!'/'@' 等而不再等于 Key::Num1，故这里同时接受 physical_key，
            // 让 Shift+数字这类绑定仍能命中物理键位。触发沿与修饰键都读**该事件自带的
            // modifiers / pressed**，不用帧末全局 `i.modifiers`——同一帧内先触发按键再松开
            // Ctrl 时，帧末 `i.modifiers` 已丢 Ctrl，会造成 Copy/Cut/Paste 偶发漏触发。
            binds.iter().copied().find(|b| {
                let want = b.key.to_egui();
                i.events.iter().any(|ev| match ev {
                    egui::Event::Key {
                        key,
                        physical_key,
                        pressed,
                        modifiers,
                        ..
                    } => {
                        let same_key = *key == want || *physical_key == Some(want);
                        same_key
                            && (if b.on_release { !*pressed } else { *pressed })
                            // 用 `command` 而非字面 `ctrl`：Win/Linux 上 command==ctrl，
                            // macOS 上 command==⌘。matches_exact 同时严格匹配 alt/shift。
                            && modifiers.matches_exact(egui::Modifiers {
                                alt: b.alt,
                                shift: b.shift,
                                command: b.ctrl,
                                ..egui::Modifiers::NONE
                            })
                    }
                    _ => false,
                })
            })
        })
    }

    /// 把某动作改绑为 `bind`，并按 D2-a 覆盖策略清理冲突：
    /// 其它动作若占用同一组合（且不是本动作），移除之，返回被挤掉的动作列表。
    pub fn rebind(&mut self, action: Action, index: usize, bind: KeyBind) -> Vec<Action> {
        let mut evicted = Vec::new();
        for other in Action::ALL {
            if *other == action {
                continue;
            }
            if let Some(binds) = self.map.get_mut(other) {
                let before = binds.len();
                binds.retain(|b| b != &bind);
                if binds.len() < before {
                    evicted.push(*other);
                }
            }
        }
        if let Some(binds) = self.map.get_mut(&action) {
            if index < binds.len() {
                // 触发沿是动作/槽位的属性，改绑只换键不换沿
                let mut new = bind;
                new.on_release = binds[index].on_release;
                binds[index] = new;
            } else {
                binds.push(bind);
            }
        } else {
            self.map.insert(action, vec![bind]);
        }
        evicted
    }

    /// 用「捕获到的按键 + 修饰键」改绑，触发沿沿用该位置原有绑定。
    ///
    /// 触发沿是**动作**的属性而非按键的属性（如 Copy/Cut 受 egui-winit 拦截须用释放沿），
    /// 捕获改绑只换按键与修饰键，保留原有 `on_release` 标志。
    pub fn rebind_captured(
        &mut self,
        action: Action,
        index: usize,
        key: BindKey,
        m: egui::Modifiers,
    ) -> Vec<Action> {
        let on_release = self
            .bindings(action)
            .get(index)
            .or_else(|| self.bindings(action).first())
            .map(|b| b.on_release)
            .unwrap_or(false);
        self.rebind(
            action,
            index,
            KeyBind {
                key,
                // 同 pressed_bind：Win/Linux 取 Ctrl，macOS 取 ⌘。
                ctrl: m.command,
                shift: m.shift,
                alt: m.alt,
                on_release,
            },
        )
    }

    /// 该组合当前被哪个动作占用（供冲突提示）。
    pub fn owner_of(&self, bind: &KeyBind) -> Option<Action> {
        self.map
            .iter()
            .find(|(_, binds)| binds.contains(bind))
            .map(|(a, _)| *a)
    }

    /// 用于持久化的裸表。
    pub fn as_map(&self) -> &KeymapMap {
        &self.map
    }

    /// 恢复出厂默认（保留当前对象身份）。
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_map_covers_every_action() {
        let map = Keymap::default_map();
        for action in Action::ALL {
            assert!(
                !map.get(action).map(Vec::is_empty).unwrap_or(true),
                "{action:?} 缺少默认绑定"
            );
        }
    }

    /// 允许共用同一默认组合的动作对。
    ///
    /// `Confirm`（裁剪应用）与 `EditText`（编辑选中项文本）都默认挂在 Enter 上，
    /// 因为它们永远不会同时待命：裁剪模式下 Enter 由 `Confirm` 消费后立刻 return，
    /// 走不到 `EditText`（见 `handle_shortcuts` 的分支顺序）。
    /// 放在白名单里，是为了让"默认表不许抢键"这条不变量对其它动作依然成立。
    const SHARED_DEFAULT_BINDS: &[(Action, Action)] = &[(Action::Confirm, Action::EditText)];

    fn allows_shared(a: Action, b: Action) -> bool {
        SHARED_DEFAULT_BINDS
            .iter()
            .any(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a))
    }

    #[test]
    fn no_duplicate_bindings_in_defaults() {
        // 出厂默认里若有两个动作抢同一组合，说明默认表本身有 bug
        // （唯一例外见 SHARED_DEFAULT_BINDS，且必须在文档里写明为何安全）
        let km = Keymap::new();
        let mut seen: HashMap<KeyBind, Action> = HashMap::new();
        for action in Action::ALL {
            for bind in km.bindings(*action) {
                if let Some(prev) = seen.insert(*bind, *action) {
                    assert!(
                        allows_shared(prev, *action),
                        "默认绑定冲突: {bind:?} 同时属于 {prev:?} 和 {action:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn edit_text_defaults_to_enter() {
        // Excalidraw 语义：选中对象后按 Enter 直接进文字编辑
        let km = Keymap::new();
        let binds = km.bindings(Action::EditText);
        assert_eq!(binds.len(), 1);
        assert_eq!(binds[0].key, BindKey::Enter);
        assert!(
            !binds[0].ctrl && !binds[0].shift && !binds[0].alt,
            "裸 Enter"
        );
    }

    #[test]
    fn select_all_and_deselect_all_defaults() {
        // 全选 Ctrl+A / 取消全选 Ctrl+Shift+A（用户习惯；Excalidraw 无取消全选专用键）
        let km = Keymap::new();
        let select = km.bindings(Action::SelectAll);
        assert_eq!(select.len(), 1);
        assert!(select[0].ctrl && !select[0].shift && !select[0].alt);
        assert_eq!(select[0].key, BindKey::A);
        let deselect = km.bindings(Action::DeselectAll);
        assert_eq!(deselect.len(), 1);
        assert!(deselect[0].ctrl && deselect[0].shift && !deselect[0].alt);
        assert_eq!(deselect[0].key, BindKey::A);
    }

    #[test]
    fn paste_default_is_ctrl_v() {
        // CB3 起 Paste 由 paste_trigger_from_events 统一按下沿三态归一；
        // 默认绑定声明按下沿，且持久化里的 on_release 不影响触发。
        let km = Keymap::new();
        let paste = km.bindings(Action::Paste);
        assert_eq!(paste.len(), 1);
        assert!(!paste[0].on_release);
        assert!(paste[0].ctrl);
        assert_eq!(paste[0].key, BindKey::V);
    }

    fn v_key_event(pressed: bool, command: bool, repeat: bool) -> egui::Event {
        let modifiers = egui::Modifiers {
            ctrl: command,
            command,
            ..egui::Modifiers::NONE
        };
        egui::Event::Key {
            key: egui::Key::V,
            physical_key: Some(egui::Key::V),
            pressed,
            repeat,
            modifiers,
        }
    }

    #[test]
    fn paste_trigger_text_and_image_swallow_release_no_double_paste() {
        let binds = Action::Paste.default_binds();
        let mut consumed = false;

        // 情形 1：文本 → 按下沿发 Paste(text)，释放沿不得二次触发
        let press = [egui::Event::Paste("hello".to_string())];
        match paste_trigger_from_events(&binds, &press, &mut consumed) {
            Some(PasteTrigger::Text(s)) => assert_eq!(s, "hello"),
            other => panic!("应为 Text 触发: {other:?}"),
        }
        assert!(consumed);
        let release = [v_key_event(false, true, false)];
        assert!(paste_trigger_from_events(&binds, &release, &mut consumed).is_none());
        assert!(!consumed);

        // 情形 2：位图 → 按下沿发 PasteImage，释放沿不触发
        let img = egui::ColorImage::from_rgba_unmultiplied([2, 2], &[255, 0, 0, 255].repeat(4));
        let press_img = [egui::Event::PasteImage(std::sync::Arc::new(img))];
        assert!(matches!(
            paste_trigger_from_events(&binds, &press_img, &mut consumed),
            Some(PasteTrigger::Image(_))
        ));
        assert!(consumed);
        assert!(paste_trigger_from_events(&binds, &release, &mut consumed).is_none());
        assert!(!consumed);
    }

    #[test]
    fn paste_trigger_file_list_release_fallback_and_keypress_repeat_guard() {
        let binds = Action::Paste.default_binds();
        let mut consumed = false;

        // 情形 3：文件列表 CF_HDROP 按下沿无任何事件 → 释放沿兜底触发一次
        assert!(paste_trigger_from_events(&binds, &[], &mut consumed).is_none());
        let release = [v_key_event(false, true, false)];
        assert!(matches!(
            paste_trigger_from_events(&binds, &release, &mut consumed),
            Some(PasteTrigger::ReadClipboard)
        ));
        assert!(!consumed);

        // 裸 Key 按下命中：触发一次，按住连发 repeat 不重复触发，释放只清标记
        let press_k = [v_key_event(true, true, false)];
        assert!(matches!(
            paste_trigger_from_events(&binds, &press_k, &mut consumed),
            Some(PasteTrigger::ReadClipboard)
        ));
        assert!(consumed);
        let repeat_k = [v_key_event(true, true, true)];
        assert!(paste_trigger_from_events(&binds, &repeat_k, &mut consumed).is_none());
        assert!(paste_trigger_from_events(&binds, &release, &mut consumed).is_none());
        assert!(!consumed);

        // 修饰键不符：裸 V 按下与释放都不触发
        assert!(paste_trigger_from_events(
            &binds,
            &[v_key_event(true, false, false)],
            &mut consumed
        )
        .is_none());
        assert!(paste_trigger_from_events(
            &binds,
            &[v_key_event(false, false, false)],
            &mut consumed
        )
        .is_none());

        // 兼容旧 config.json：bind 里残留 on_release: true 也不影响按下沿触发
        let legacy_binds = vec![KeyBind::new(BindKey::V).ctrl().on_release()];
        assert!(matches!(
            paste_trigger_from_events(
                &legacy_binds,
                &[egui::Event::Paste("x".into())],
                &mut consumed
            ),
            Some(PasteTrigger::Text(_))
        ));
    }

    #[test]
    fn paste_trigger_same_frame_press_and_release_leaves_no_stale_flag() {
        let binds = Action::Paste.default_binds();
        let mut consumed = false;
        let both = [
            egui::Event::Paste("same-frame".to_string()),
            v_key_event(false, true, false),
        ];
        assert!(matches!(
            paste_trigger_from_events(&binds, &both, &mut consumed),
            Some(PasteTrigger::Text(_))
        ));
        assert!(!consumed, "同帧已含释放事件时不应残留跨帧标记");
        assert!(paste_trigger_from_events(&binds, &[], &mut consumed).is_none());
    }

    #[test]
    fn redo_and_present_nav_keep_multiple_bindings() {
        let km = Keymap::new();
        assert_eq!(km.bindings(Action::Redo).len(), 2, "Ctrl+Shift+Z 与 Ctrl+Y");
        assert_eq!(
            km.bindings(Action::PresentNext).len(),
            3,
            "→/Space/PgDn 都翻下一页"
        );
        assert_eq!(km.bindings(Action::PresentPrev).len(), 2);
    }

    #[test]
    fn quit_and_close_window_defaults() {
        // macOS 上 `ctrl` 字段即 ⌘，故这两条默认就是 ⌘Q / ⌘W；
        // Windows/Linux 是 Ctrl+Q / Ctrl+W。都必须是按下沿（不能是释放沿）。
        let km = Keymap::new();
        let quit = km.bindings(Action::Quit);
        assert_eq!(quit.len(), 1, "退出应只有一条默认绑定");
        assert_eq!(quit[0].key, BindKey::Q);
        assert!(
            quit[0].ctrl && !quit[0].shift && !quit[0].alt && !quit[0].on_release,
            "退出 = 主键修饰 + Q，按下沿"
        );

        let close = km.bindings(Action::CloseWindow);
        assert_eq!(close.len(), 1, "关窗应只有一条默认绑定");
        assert_eq!(close[0].key, BindKey::W);
        assert!(
            close[0].ctrl && !close[0].shift && !close[0].alt && !close[0].on_release,
            "关窗 = 主键修饰 + W，按下沿"
        );
    }

    #[test]
    fn from_partial_backfills_missing_actions() {
        // 模拟老配置：只有 lang，没有 keymap
        let mut partial: KeymapMap = HashMap::new();
        partial.insert(Action::Save, vec![KeyBind::new(BindKey::G).ctrl()]);
        let km = Keymap::from_partial(partial);
        // 自定义项保留
        assert_eq!(km.bindings(Action::Save)[0].key, BindKey::G);
        // 缺失项回落到默认
        assert_eq!(km.bindings(Action::Undo)[0].key, BindKey::Z);
        for action in Action::ALL {
            assert!(!km.bindings(*action).is_empty(), "{action:?} 未补齐");
        }
    }

    #[test]
    fn from_partial_ignores_empty_vec() {
        let mut partial: KeymapMap = HashMap::new();
        partial.insert(Action::Undo, vec![]);
        let km = Keymap::from_partial(partial);
        assert_eq!(km.bindings(Action::Undo)[0].key, BindKey::Z);
    }

    #[test]
    fn rebind_evicts_conflicting_owner() {
        let mut km = Keymap::new();
        // 把「适应画布」改绑到 Ctrl+S，应挤掉「保存」
        let evicted = km.rebind(Action::FitToScreen, 0, KeyBind::new(BindKey::S).ctrl());
        assert_eq!(evicted, vec![Action::Save]);
        assert!(km.bindings(Action::Save).is_empty(), "保存应变为未绑定");
        assert_eq!(
            km.owner_of(&KeyBind::new(BindKey::S).ctrl()),
            Some(Action::FitToScreen)
        );
    }

    #[test]
    fn rebind_same_action_does_not_self_evict() {
        let mut km = Keymap::new();
        // Redo 有两个绑定，改其中一个不应把另一个挤掉。
        // 用无默认归属的 Ctrl+J：Ctrl+K 已被 EditLink（plan #6）占用，
        // 再用它会让 rebind 正确挤出 EditLink、断言语义漂移。
        let evicted = km.rebind(Action::Redo, 0, KeyBind::new(BindKey::J).ctrl());
        assert!(evicted.is_empty());
        assert_eq!(km.bindings(Action::Redo).len(), 2);
    }

    #[test]
    fn captured_rebind_inherits_release_edge() {
        // Copy 仍是释放沿动作：改绑到无默认归属的 Ctrl+J 后应保留释放沿
        let mut km = Keymap::new();
        km.rebind(Action::Copy, 0, KeyBind::new(BindKey::J).ctrl());
        assert!(
            km.bindings(Action::Copy)[0].on_release,
            "Copy 改绑后应沿用释放沿"
        );
        // Paste 默认按下沿（paste_trigger 忽略 on_release，声明本身保持一致）
        km.rebind(Action::Paste, 0, KeyBind::new(BindKey::J).ctrl());
        assert!(!km.bindings(Action::Paste)[0].on_release);
        let evicted = km.rebind_captured(
            Action::Copy,
            0,
            BindKey::J,
            egui::Modifiers {
                command: true,
                ..egui::Modifiers::NONE
            },
        );
        assert!(evicted.is_empty());
        let bind = km.bindings(Action::Copy)[0];
        assert_eq!(bind.key, BindKey::J);
        assert!(bind.ctrl && bind.on_release);
    }

    #[test]
    fn release_bind_uses_event_modifiers_not_end_of_frame_modifiers() {
        // 同一帧内「C 释放时 Ctrl 还按着、帧末 Ctrl 已松」：应按事件自带 modifiers 命中
        let km = Keymap::new();
        let ctx = egui::Context::default();
        let ctrl_mods = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        ctx.input_mut(|i| {
            i.modifiers = egui::Modifiers::NONE; // 帧末 Ctrl 已松
            i.events.push(egui::Event::Key {
                key: egui::Key::C,
                physical_key: Some(egui::Key::C),
                pressed: false,
                repeat: false,
                modifiers: ctrl_mods, // 但 C 释放那一刻 Ctrl 仍按着
            });
        });
        assert!(
            km.pressed(Action::Copy, &ctx),
            "同一帧内先松 C 后松 Ctrl 应触发 Copy"
        );

        // 反例：事件自带 modifiers 无 Ctrl（先松 Ctrl 再松 C 隔帧场景）不触发
        ctx.input_mut(|i| {
            i.modifiers = ctrl_mods;
            i.events.clear();
            i.events.push(egui::Event::Key {
                key: egui::Key::C,
                physical_key: Some(egui::Key::C),
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        });
        assert!(
            !km.pressed(Action::Copy, &ctx),
            "事件本身无 Ctrl 时不应误触发"
        );
    }

    #[test]
    fn captured_rebind_does_not_force_release_edge() {
        // 普通动作（按下沿）改绑后不应被污染成释放沿
        let mut km = Keymap::new();
        km.rebind_captured(Action::Save, 0, BindKey::G, egui::Modifiers::COMMAND);
        assert!(!km.bindings(Action::Save)[0].on_release);
    }

    #[test]
    fn reset_restores_defaults() {
        let mut km = Keymap::new();
        km.rebind(Action::Undo, 0, KeyBind::new(BindKey::Q).ctrl());
        assert_eq!(km.bindings(Action::Undo)[0].key, BindKey::Q);
        km.reset();
        assert_eq!(km.bindings(Action::Undo)[0].key, BindKey::Z);
    }

    #[test]
    fn bindkey_roundtrips_through_egui() {
        for action in Action::ALL {
            for bind in action.default_binds() {
                let back = BindKey::from_egui(bind.key.to_egui())
                    .unwrap_or_else(|| panic!("{:?} 无法反查", bind.key));
                assert_eq!(back, bind.key);
            }
        }
    }

    #[test]
    fn display_includes_modifiers_in_fixed_order() {
        // 用 display_on(false) 锁定 Windows/Linux 写法，避免测试随编译平台漂移
        let bind = KeyBind::new(BindKey::S).ctrl().shift();
        assert_eq!(bind.display_on(false), "Ctrl+Shift+S");
        let bind2 = KeyBind {
            alt: true,
            ..KeyBind::new(BindKey::End)
        };
        assert_eq!(bind2.display_on(false), "Alt+End");
    }

    #[test]
    fn display_on_macos_uses_system_symbols() {
        // macOS 写法：⌘/⇧ 连写不加 `+`。Option 仍写 Alt——`⌥`(U+2325) 在
        // 内嵌字体里没有字形，写出来是豆腐块（见 display_on 文档）。
        let save_as = KeyBind::new(BindKey::S).ctrl().shift();
        assert_eq!(save_as.display_on(true), "\u{2318}\u{21E7}S");
        assert_eq!(save_as.display_on(false), "Ctrl+Shift+S");

        let undo = KeyBind::new(BindKey::Z).ctrl();
        assert_eq!(undo.display_on(true), "\u{2318}Z");

        let nav = KeyBind::new(BindKey::ArrowUp).alt();
        assert_eq!(nav.display_on(true), "Alt+\u{2191}");

        // 裸键两个平台一致
        assert_eq!(KeyBind::new(BindKey::Tab).display_on(true), "Tab");
    }

    #[test]
    fn serde_roundtrip_of_keymap_map() {
        let km = Keymap::new();
        let json = serde_json::to_string(km.as_map()).unwrap();
        let back: KeymapMap = serde_json::from_str(&json).unwrap();
        assert_eq!(back.len(), km.as_map().len());
        for action in Action::ALL {
            assert_eq!(
                back.get(action),
                km.as_map().get(action),
                "{action:?} 往返不一致"
            );
        }
    }

    /// 模拟 macOS 的 ⌘ 组合：mac_cmd + command 置位、字面 ctrl 不置位。
    fn press_mac_key(ctx: &egui::Context, key: egui::Key, shift: bool) {
        let modifiers = egui::Modifiers {
            mac_cmd: true,
            command: true,
            shift,
            ..Default::default()
        };
        ctx.input_mut(|i| {
            i.modifiers = modifiers;
            i.events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers,
            });
        });
    }

    #[test]
    fn mac_command_triggers_ctrl_bindings() {
        // macOS 上 ⌘ 只置 command/mac_cmd，不置 ctrl——修前所有 Ctrl+* 绑定全失效。
        let km = Keymap::new();
        let ctx = egui::Context::default();

        press_mac_key(&ctx, egui::Key::Z, false);
        assert!(km.pressed(Action::Undo, &ctx), "⌘Z 应触发撤销");
        assert!(!km.pressed(Action::Redo, &ctx), "⌘Z 不应误触重做");
        ctx.input_mut(|i| i.events.clear());

        press_mac_key(&ctx, egui::Key::Z, true);
        assert!(km.pressed(Action::Redo, &ctx), "⌘⇧Z 应触发重做");
        assert!(!km.pressed(Action::Undo, &ctx), "⌘⇧Z 不应误触撤销");
        ctx.input_mut(|i| i.events.clear());

        press_mac_key(&ctx, egui::Key::S, false);
        assert!(km.pressed(Action::Save, &ctx), "⌘S 应触发保存");
        ctx.input_mut(|i| i.events.clear());
    }

    #[test]
    fn windows_ctrl_still_triggers_bindings() {
        // Win/Linux 上 egui-winit 令 command == ctrl，回归保护不能破坏原行为。
        let km = Keymap::new();
        let ctx = egui::Context::default();
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        ctx.input_mut(|i| {
            i.modifiers = modifiers;
            i.events.push(egui::Event::Key {
                key: egui::Key::Z,
                physical_key: Some(egui::Key::Z),
                pressed: true,
                repeat: false,
                modifiers,
            });
        });
        assert!(km.pressed(Action::Undo, &ctx), "Ctrl+Z 仍应触发撤销");
        ctx.input_mut(|i| i.events.clear());
    }

    #[test]
    fn bare_binding_ignored_while_command_held() {
        // 修饰键严格匹配：⌘D 只应触发 DuplicateInPlace，不能顺带切菱形工具。
        let km = Keymap::new();
        let ctx = egui::Context::default();
        press_mac_key(&ctx, egui::Key::D, false);
        assert!(km.pressed(Action::DuplicateInPlace, &ctx));
        assert!(
            !km.pressed(Action::ToolDiamond, &ctx),
            "⌘D 不应触发裸 D 的菱形工具"
        );
        ctx.input_mut(|i| i.events.clear());
    }

    #[test]
    fn backspace_deletes_selection() {
        // macOS 主删除键是 Backspace(⌫)，不能只绑 Forward Delete。
        let km = Keymap::new();
        let ctx = egui::Context::default();
        ctx.input_mut(|i| {
            i.modifiers = egui::Modifiers::NONE;
            i.events.push(egui::Event::Key {
                key: egui::Key::Backspace,
                physical_key: Some(egui::Key::Backspace),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        });
        assert!(km.pressed(Action::DeleteSelected, &ctx));
        ctx.input_mut(|i| i.events.clear());
    }

    /// egui 0.36 把 `Event::Key.key` 改为「逻辑键」：按 Shift+数字时逻辑键被解析成
    /// 与目标不同的值（如符号），只有 `physical_key` 仍是 Num1。本测试模拟这一场景
    /// （key 设为 A、physical_key 设为 Num1），锁定「Shift+数字」经物理键回退仍命中，
    /// 且严格修饰匹配不误触发裸键。
    #[test]
    fn shift_digit_binding_matches_via_physical_key() {
        let km = Keymap::new();
        let ctx = egui::Context::default();
        ctx.input_mut(|i| {
            i.modifiers = egui::Modifiers {
                shift: true,
                ..Default::default()
            };
            i.events.push(egui::Event::Key {
                key: egui::Key::A,
                physical_key: Some(egui::Key::Num1),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    shift: true,
                    ..Default::default()
                },
            });
        });
        assert!(
            km.pressed(Action::FitToScreen, &ctx),
            "Shift+Num1 应经物理键命中 FitToScreen"
        );
        assert!(
            !km.pressed(Action::ToolSelect, &ctx),
            "ToolSelect 绑裸 Num1，Shift 按下时不应误触发（修饰键须严格全等）"
        );
        ctx.input_mut(|i| i.events.clear());
    }

    #[test]
    fn default_binds_fullscreen_f11_and_pure_view_tab() {
        let km = Keymap::new();
        let ctx = egui::Context::default();
        let press = |key: egui::Key, modifiers: egui::Modifiers| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        };
        ctx.input_mut(|i| {
            i.events
                .push(press(egui::Key::F11, egui::Modifiers::default()))
        });
        assert!(km.pressed(Action::ToggleFullscreen, &ctx));
        assert!(!km.pressed(Action::TogglePureView, &ctx));
        ctx.input_mut(|i| i.events.clear());

        ctx.input_mut(|i| {
            i.events
                .push(press(egui::Key::Tab, egui::Modifiers::default()))
        });
        assert!(km.pressed(Action::TogglePureView, &ctx));
        assert!(!km.pressed(Action::ToggleFullscreen, &ctx));
        // 带修饰的 Ctrl+Tab 不应误触裸 Tab 纯净视图（严格修饰匹配）
        ctx.input_mut(|i| i.events.clear());
        ctx.input_mut(|i| {
            i.events.push(press(
                egui::Key::Tab,
                egui::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            ));
        });
        assert!(!km.pressed(Action::TogglePureView, &ctx));
        ctx.input_mut(|i| i.events.clear());
    }
}
