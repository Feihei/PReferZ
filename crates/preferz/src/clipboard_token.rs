//! 系统剪贴板变更令牌（CB1）：零新依赖获取 Windows `GetClipboardSequenceNumber`。
//!
//! 用途：本应用复制到内部缓冲 `clipboard_items` 时记录该序号；下次 `Ctrl+V` /
//! 菜单粘贴时若序号未变，说明外部进程没动过剪贴板 → 内部缓冲优先；序号变了说明
//! 外部复制过新内容 → 系统剪贴板优先，避免画布旧缓冲「截胡」外部新图/文本。

/// 当前平台是否支持可靠的剪贴板变更序号。不支持的平台退化为「窗口失焦清空内部缓冲」。
pub(crate) const fn token_platform_supported() -> bool {
    cfg!(target_os = "windows")
}

/// 读取系统剪贴板序列号；不支持或系统返回 0（查询失败）时返回 `None`。
/// Windows 该 API 不需要打开剪贴板，任意线程可直接调用。
pub(crate) fn clipboard_change_token() -> Option<u64> {
    imp::token()
}

#[cfg(target_os = "windows")]
mod imp {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }

    pub(super) fn token() -> Option<u64> {
        // SAFETY：无参数、无指针的只读系统调用，不触碰 Rust 内存，任意线程安全。
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == 0 {
            None
        } else {
            Some(u64::from(seq))
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub(super) fn token() -> Option<u64> {
        None
    }
}
