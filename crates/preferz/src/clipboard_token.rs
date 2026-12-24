//! 系统剪贴板变更令牌（CB1）：零新依赖组合 Windows `GetClipboardSequenceNumber`
//! 与本线程消息专用窗口收到的 `WM_CLIPBOARDUPDATE` 计数。
//!
//! 用途：本应用复制到内部缓冲 `clipboard_items` 时记录该令牌；下次 `Ctrl+V` /
//! 菜单粘贴时令牌未变，说明外部没动过剪贴板 → 内部缓冲优先；令牌变了说明外部
//! 改过（含 `Win+V` 历史面板选条）→ 系统剪贴板优先，避免画布旧缓冲「截胡」新内容。
//!
//! 为什么光有 `GetClipboardSequenceNumber` 不够：
//! 微软文档明确说明**延迟渲染（delayed rendering，`SetClipboardData` 传 NULL 句柄）
//! 在数据被实际 `GetClipboardData` 读取渲染之前，序列号不会递增**。而 Windows 的
//! `Win+V` 剪贴板历史面板选条回写正是这种 OLE 延迟渲染——若只比对序列号，注入的
//! `Ctrl+V` 到达时序号还是旧值，内部缓冲会抢先在未渲染系统剪贴板的情况下粘出旧元素；
//! 而 `WM_CLIPBOARDUPDATE` 在 `SetClipboardData(NULL)` 放置延迟格式的那一刻就会广播。
//!
//! 实现为零线程方案：在**本线程**懒创建一个 `HWND_MESSAGE` 消息专用窗口（用系统
//! 预定义 `"Static"` 类，免 `RegisterClassW`、免自定义 `WndProc`），调
//! `AddClipboardFormatListener` 订阅；每次取令牌前用 `PeekMessageW` 非阻塞排空
//! 该窗口的 `WM_CLIPBOARDUPDATE` 并累加计数。全程单线程同步排空，应用自己复制产生
//! 的通知也在本次采样里即时计入，不会跨线程残留到下次粘贴造成误判。

/// 当前平台是否支持可靠的剪贴板变更令牌。不支持的平台退化为「窗口失焦清空内部缓冲」。
pub(crate) const fn token_platform_supported() -> bool {
    cfg!(target_os = "windows")
}

/// 剪贴板变更令牌：序列号 + `WM_CLIPBOARDUPDATE` 累计次数（二者任一变化即视为外部变更）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClipboardToken {
    pub seq: u64,
    pub updates: u64,
}

/// 读取当前剪贴板令牌；不支持或系统完全无法提供变更信息时返回 `None`。
pub(crate) fn clipboard_change_token() -> Option<ClipboardToken> {
    imp::token()
}

#[cfg(target_os = "windows")]
mod imp {
    use super::ClipboardToken;
    use core::ffi::{c_int, c_void};
    use std::cell::RefCell;

    const WM_CLIPBOARDUPDATE: u32 = 0x031D;
    const PM_REMOVE: u32 = 0x0001;
    /// Win32 `HWND_MESSAGE` = `(HWND)-3`。
    const HWND_MESSAGE: isize = -3;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: c_int,
            y: c_int,
            n_width: c_int,
            n_height: c_int,
            h_wnd_parent: *mut c_void,
            h_menu: *mut c_void,
            h_instance: *mut c_void,
            lp_param: *mut c_void,
        ) -> *mut c_void;
        fn DestroyWindow(hwnd: *mut c_void) -> i32;
        fn AddClipboardFormatListener(hwnd: *mut c_void) -> i32;
        fn RemoveClipboardFormatListener(hwnd: *mut c_void) -> i32;
        fn PeekMessageW(
            lp_msg: *mut Msg,
            hwnd: *mut c_void,
            w_msg_filter_min: u32,
            w_msg_filter_max: u32,
            w_remove_msg: u32,
        ) -> i32;
    }

    struct Listener {
        hwnd: *mut c_void,
        count: u64,
    }

    impl Listener {
        fn new() -> Self {
            let class_name: [u16; 7] = [0x53, 0x74, 0x61, 0x74, 0x69, 0x63, 0x00]; // "Static\0"
            let win_name: [u16; 1] = [0];
            // SAFETY：预定义系统类 "Static"，父窗口 HWND_MESSAGE 创建消息专用窗口；
            // 参数均为有效常量或 null，无回调指针，失败返回 null 由下方处理。
            let raw_hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    win_name.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE as *mut c_void,
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                )
            };
            // SAFETY：raw_hwnd 非空时为本线程刚创建的有效窗口句柄。
            let ok = !raw_hwnd.is_null() && unsafe { AddClipboardFormatListener(raw_hwnd) } != 0;
            if !ok {
                if !raw_hwnd.is_null() {
                    // SAFETY：销毁刚创建但未成功订阅的窗口。
                    unsafe { DestroyWindow(raw_hwnd) };
                }
                return Self {
                    hwnd: core::ptr::null_mut(),
                    count: 0,
                };
            }
            Self {
                hwnd: raw_hwnd,
                count: 0,
            }
        }

        fn drain_updates(&mut self) -> Option<u64> {
            if self.hwnd.is_null() {
                return None;
            }
            let mut msg = core::mem::MaybeUninit::<Msg>::uninit();
            // SAFETY：PeekMessageW 仅在返回非 0 时写入 msg（循环内未读 msg 字段），
            // self.hwnd 是本线程持有的有效消息专用窗口句柄。
            unsafe {
                while PeekMessageW(
                    msg.as_mut_ptr(),
                    self.hwnd,
                    WM_CLIPBOARDUPDATE,
                    WM_CLIPBOARDUPDATE,
                    PM_REMOVE,
                ) != 0
                {
                    self.count = self.count.wrapping_add(1);
                }
            }
            Some(self.count)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            if !self.hwnd.is_null() {
                // SAFETY：成对注销监听并销毁本线程创建的窗口句柄。
                unsafe {
                    RemoveClipboardFormatListener(self.hwnd);
                    DestroyWindow(self.hwnd);
                }
            }
        }
    }

    thread_local! {
        static LISTENER: RefCell<Listener> = RefCell::new(Listener::new());
    }

    pub(super) fn token() -> Option<ClipboardToken> {
        // SAFETY：无参数、无指针的只读系统调用，任意线程安全。
        let seq = u64::from(unsafe { GetClipboardSequenceNumber() });
        let updates = LISTENER.with(|l| l.borrow_mut().drain_updates());
        match updates {
            Some(u) => Some(ClipboardToken { seq, updates: u }),
            None if seq != 0 => Some(ClipboardToken { seq, updates: 0 }),
            None => None,
        }
    }

    #[cfg(test)]
    pub(super) fn test_post_clipboard_update_to_self() -> bool {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PostMessageW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> i32;
        }
        LISTENER.with(|l| {
            let hwnd = l.borrow().hwnd;
            if hwnd.is_null() {
                return false;
            }
            // SAFETY：向本线程自己的消息专用窗口投递 WM_CLIPBOARDUPDATE，不触碰系统剪贴板。
            unsafe { PostMessageW(hwnd, WM_CLIPBOARDUPDATE, 0, 0) != 0 }
        })
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub(super) fn token() -> Option<super::ClipboardToken> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "windows")]
    #[test]
    fn wm_clipboard_update_message_increments_updates_token_without_touching_system_clipboard() {
        use super::imp::test_post_clipboard_update_to_self;
        let before = super::clipboard_change_token().expect("Windows 应返回令牌");
        assert!(test_post_clipboard_update_to_self());
        let after = super::clipboard_change_token().expect("Windows 应返回令牌");
        assert_eq!(
            after.seq, before.seq,
            "纯投递测试消息不应改动系统剪贴板序列号"
        );
        assert!(
            after.updates > before.updates,
            "WM_CLIPBOARDUPDATE 投递后 updates 计数必须递增（延迟渲染序号未涨也能感知）"
        );
    }
}
