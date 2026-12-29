//! `#[cfg(test)]` 内存版 [`RpcDoc`]：core 不依赖 preferz-fileio，
//! open/save 无法真做，返回结构化错误即可（dispatch 测试不覆盖持久化，
//! 真实 open/save 由 CLI 侧集成测试把关）。

use std::path::{Path, PathBuf};

use super::doc::{
    ExportReply, ExportRequest, PresentAction, PresentReply, RpcDoc, RpcError, RpcImage,
    ScreenshotReply,
};
use crate::item::Item;
use crate::rpc::protocol::ERR_DOCUMENT_BUSY;
use crate::session::Session;

pub(crate) struct TestDoc {
    pub session: Session,
    path: Option<PathBuf>,
    /// add_image 测试用：预置的图片资产加载结果；None 时 load_image 报错
    /// （core 测试无法触碰真实文件系统）。
    pub canned_image: Option<RpcImage>,
    /// screenshot 测试用：预置的截图结果；None 时 capture_screenshot 报错。
    pub canned_screenshot: Option<ScreenshotReply>,
    /// export 测试用：预置的导出结果；None 时 export_image 报错。
    pub canned_export: Option<ExportReply>,
    /// export 测试用：最近一次传给宿主的导出请求（校验 op 解析结果）。
    pub last_export: Option<ExportRequest>,
    /// present 测试用：预置的演示状态；None 时 present_control 报错。
    pub canned_present: Option<PresentReply>,
    /// present 测试用：最近一次传给宿主的动作（校验 op 解析结果）。
    pub last_present: Option<PresentAction>,
    /// save 测试用：true 时模拟写锁被占，返回结构化 busy 错误。
    pub busy_save: bool,
    /// `copy` / `paste` 测试用的内存剪贴板缓冲。
    pub clipboard: Vec<Item>,
}

impl TestDoc {
    pub(crate) fn new() -> Self {
        Self {
            session: Session::new(),
            path: None,
            canned_image: None,
            canned_screenshot: None,
            canned_export: None,
            last_export: None,
            canned_present: None,
            last_present: None,
            busy_save: false,
            clipboard: Vec::new(),
        }
    }
}

impl RpcDoc for TestDoc {
    fn session(&mut self) -> &mut Session {
        &mut self.session
    }

    fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn reset(&mut self) {
        self.session = Session::new();
        self.path = None;
        self.canned_image = None;
    }

    fn load_image(&mut self, _path: &Path) -> Result<RpcImage, RpcError> {
        self.canned_image
            .clone()
            .ok_or_else(|| RpcError::new("load_image is not available in core tests"))
    }

    fn open_path(&mut self, _path: &Path) -> Result<usize, RpcError> {
        Err(RpcError::new("open is not available in core tests"))
    }

    fn save_path(&mut self, _target: Option<&Path>) -> Result<PathBuf, RpcError> {
        if self.busy_save {
            return Err(RpcError::coded(
                ERR_DOCUMENT_BUSY,
                "document is locked by another process",
            ));
        }
        Err(RpcError::new("save is not available in core tests"))
    }

    fn capture_screenshot(&mut self, max_width: Option<u32>) -> Result<ScreenshotReply, RpcError> {
        let mut shot = self
            .canned_screenshot
            .clone()
            .ok_or_else(|| RpcError::new("screenshot is not available in core tests"))?;
        // max_width 降采样语义与 GUI 实现同源：仅宽度超限时等比缩小。
        if let Some(max_w) = max_width {
            if shot.width > max_w {
                let ratio = max_w as f32 / shot.width as f32;
                shot.height = ((shot.height as f32 * ratio) as u32).max(1);
                shot.width = max_w;
            }
        }
        Ok(shot)
    }

    fn export_image(&mut self, req: &ExportRequest) -> Result<ExportReply, RpcError> {
        self.last_export = Some(req.clone());
        self.canned_export
            .ok_or_else(|| RpcError::new("export is not available in core tests"))
    }

    /// core 测试用：预置状态 + 记录动作（真实 GUI 语义的检查在 binary 层）。
    fn present_control(&mut self, action: PresentAction) -> Result<PresentReply, RpcError> {
        self.last_present = Some(action);
        self.canned_present
            .ok_or_else(|| RpcError::new("present is not available in core tests"))
    }

    fn clipboard_items(&mut self) -> Result<Vec<Item>, RpcError> {
        Ok(self.clipboard.clone())
    }

    fn set_clipboard_items(&mut self, items: Vec<Item>) -> Result<(), RpcError> {
        self.clipboard = items;
        Ok(())
    }
}
