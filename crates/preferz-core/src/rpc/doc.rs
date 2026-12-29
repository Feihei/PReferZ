//! RPC 调用方的文档抽象。

use std::path::{Path, PathBuf};

use crate::item::{Item, ItemId};
use crate::session::Session;
use crate::spaces::CanvasRect;

/// RPC 层的结构化错误：稳定错误码 + 人类可读消息（ADR-0009 / T5）。
///
/// `code` 是协议稳定字面量（如 [`crate::rpc::ERR_DOCUMENT_BUSY`]），agent 可
/// 据此分支处理；`None` 表示普通错误，失败响应保持旧形状（只有 `error`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: Option<&'static str>,
    pub message: String,
}

impl RpcError {
    /// 普通错误（无稳定错误码）。
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
        }
    }

    /// 带稳定错误码的结构化错误。
    pub fn coded(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code: Some(code),
            message: message.into(),
        }
    }
}

impl From<String> for RpcError {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

impl From<&str> for RpcError {
    fn from(message: &str) -> Self {
        Self::new(message.to_string())
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RpcError {}

/// 一次图片资产加载的结果：宿主分配的纹理句柄 + 解码出的尺寸。
///
/// `texture_id` 是宿主侧的资产键（GUI = egui 纹理 + 四张缓存的键，
/// CLI = 内嵌字节表的键），core 不解释它，只原样写进 `Pixmap` 项；
/// 保存时实现方负责把字节写进 `.prz` 的 sqlar。
#[derive(Debug, Clone, PartialEq)]
pub struct RpcImage {
    pub texture_id: u64,
    /// 原始文件路径字符串（存进 `Pixmap.filename`，与 GUI 导入同语义）。
    pub filename: Option<String>,
    pub width: u32,
    pub height: u32,
}

/// 一次截图的结果：PNG 编码字节 + 像素尺寸。
///
/// core 不解释像素内容，只透传宿主编码好的 PNG（GUI = egui 视口截图，
/// headless = 无渲染器，恒为结构化错误）。字节经 MCP image content 通道
/// 回给 LLM 客户端；JSONL 文本协议只回尺寸元数据，不内嵌 base64。
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenshotReply {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// 导出格式（X1 `export`，`png` 光栅 / `svg` 矢量）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    Png,
    Svg,
}

impl ExportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
}

/// 一次图像导出请求：core 校验并解析目标后交给宿主渲染。
///
/// `ids` 已展开绑定文字双向联动，`region` 为导出画布包围盒（含 8px 边距），
/// `scale` 为 PNG 输出倍率（SVG 恒 1）；`transparent=false` 表示铺当前主题画布底色。
#[derive(Debug, Clone, PartialEq)]
pub struct ExportRequest {
    pub kind: ExportKind,
    pub path: PathBuf,
    pub ids: Vec<ItemId>,
    pub region: CanvasRect,
    pub scale: f32,
    pub transparent: bool,
}

/// 一次图像导出的结果：输出尺寸（PNG = 像素，SVG = viewBox）与文件字节数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportReply {
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}

/// 演示模式控制动作（X2 `present` app-op）：GUI 会话态，不入 undo、不改文档。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentAction {
    /// 进入演示（从第 1 页开始）。
    Start,
    /// 退出演示并恢复进入前的视口。
    Exit,
    /// 下一页（末页无操作）。
    Next,
    /// 上一页（首页无操作）。
    Prev,
    /// 跳到指定页（**1 基**页码，越界由宿主按实际页数报错）。
    Goto(usize),
    /// 只查询状态，不改任何东西。
    Status,
}

/// 演示模式状态：`index` 为当前页码（1 基，未激活为 0），`count` 为可用幻灯片数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresentReply {
    pub active: bool,
    pub index: usize,
    pub count: usize,
}

/// dispatch 只认这层接口，不关心宿主是 CLI 进程还是 GUI 窗口。
///
/// 实现方负责"当前文件是谁"这层薄状态与持久化（复用 preferz-fileio），
/// core 保持零 fileio 依赖。
pub trait RpcDoc {
    /// 领域会话（Scene + ViewportState + UndoStack）。所有变更走 `push(Command)`。
    fn session(&mut self) -> &mut Session;

    /// 当前文件路径（`stats` 回显；从未保存过为 `None`）。
    fn path(&self) -> Option<&Path>;

    /// 重置为空白文档（等价 GUI 的"新建画布"，undo 历史一并清空）。
    fn reset(&mut self);

    /// 读取并解码一张图片资产（同步；MCP 调用频度低，与 open 同语义）。
    /// 实现方负责把字节保存在可持久化的资产缓存里（保存时写 sqlar）。
    /// 解码 / 读文件失败返回结构化错误。
    fn load_image(&mut self, path: &Path) -> Result<RpcImage, RpcError>;

    /// 打开 `.prz`：加载场景、图片字节与视口状态并替换当前会话；
    /// 返回元素数。实现方负责纹理/图片资产接线（GUI 侧）或字节保真（CLI 侧）。
    fn open_path(&mut self, path: &Path) -> Result<usize, RpcError>;

    /// 保存。`None` = 存回当前文件（从未保存过则报错，要求显式路径）；
    /// `Some(p)` 且与当前路径不同 = 另存为。返回实际保存路径。
    /// 写锁被另一进程持有时返回 `code = document_busy` 的结构化错误（ADR-0009）。
    fn save_path(&mut self, target: Option<&Path>) -> Result<PathBuf, RpcError>;

    /// 截取当前视口为 PNG。渲染依赖宿主（GUI = egui 窗口截图；headless 无
    /// 渲染器恒报错）。`max_width`（可选）：输出宽度上限，超出按比例降采样。
    fn capture_screenshot(&mut self, max_width: Option<u32>) -> Result<ScreenshotReply, RpcError>;

    /// 导出选区/整画布为 PNG 或 SVG 文件（X1 `export`）。离屏渲染依赖宿主
    /// （GUI = 离屏 egui 上下文 + 软件光栅化/矢量生成；headless 无渲染器，默认
    /// 实现返回结构化错误）。
    fn export_image(&mut self, _req: &ExportRequest) -> Result<ExportReply, RpcError> {
        Err(RpcError::new(
            "export requires a running GUI instance (headless mode has no renderer); \
             open the PReferZ GUI first and call again through the proxy bridge",
        ))
    }

    /// 演示模式控制（X2 `present`）。全屏切换、逐页适配与翻页过渡都在 GUI 窗口里，
    /// headless 无窗口，默认实现返回结构化错误（与 [`RpcDoc::export_image`] 同策略）。
    fn present_control(&mut self, _action: PresentAction) -> Result<PresentReply, RpcError> {
        Err(RpcError::new(
            "presentation requires a running GUI instance (headless mode has no window); \
             open the PReferZ GUI first and call again through the proxy bridge",
        ))
    }

    /// 读取内部画布元素剪贴板缓冲（X3 `paste`）。默认不支持；headless `CliDoc`
    /// 与 GUI `GuiDoc` 各自实现内存缓冲。
    fn clipboard_items(&mut self) -> Result<Vec<Item>, RpcError> {
        Err(RpcError::new("clipboard is not supported by this host"))
    }

    /// 写入内部画布元素剪贴板缓冲（X3 `copy`）。默认不支持；GUI `GuiDoc` 覆盖为
    /// 同时写应用内缓冲与（单张图片时）系统剪贴板像素。
    fn set_clipboard_items(&mut self, _items: Vec<Item>) -> Result<(), RpcError> {
        Err(RpcError::new("clipboard is not supported by this host"))
    }
}

/// 所有 [`RpcDoc`] 自动成为 [`crate::ops::OpsHost`]：注册表操作经 `doc.session()`
/// 改文档、经 `doc.load_image()` 要宿主解码图片、经 `doc.export_image()` 要宿主
/// 导出图像、经 `doc.present_control()` 要宿主切换演示模式，经 `open_path` /
/// `save_path` 持久化（直接透传 `RpcError` 保留 code），经 `clipboard_items` /
/// `set_clipboard_items` 读写剪贴板缓冲。
impl<T: RpcDoc + ?Sized> crate::ops::OpsHost for T {
    fn session(&mut self) -> &mut Session {
        RpcDoc::session(self)
    }

    fn load_image(&mut self, path: &Path) -> Result<RpcImage, String> {
        RpcDoc::load_image(self, path).map_err(|e| e.message)
    }

    fn export_image(&mut self, req: &ExportRequest) -> Result<ExportReply, String> {
        RpcDoc::export_image(self, req).map_err(|e| e.message)
    }

    fn present_control(&mut self, action: PresentAction) -> Result<PresentReply, String> {
        RpcDoc::present_control(self, action).map_err(|e| e.message)
    }

    fn open_path(&mut self, path: &Path) -> Result<usize, RpcError> {
        RpcDoc::open_path(self, path)
    }

    fn save_path(&mut self, target: Option<&Path>) -> Result<std::path::PathBuf, RpcError> {
        RpcDoc::save_path(self, target)
    }

    fn clipboard_items(&mut self) -> Result<Vec<Item>, RpcError> {
        RpcDoc::clipboard_items(self)
    }

    fn set_clipboard_items(&mut self, items: Vec<Item>) -> Result<(), RpcError> {
        RpcDoc::set_clipboard_items(self, items)
    }
}
