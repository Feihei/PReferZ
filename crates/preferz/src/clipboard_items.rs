//! 跨实例画布元素剪贴板（T4）：Windows 自定义剪贴板格式 `PReferZ.Items`，
//! 把任意选区（图形/文字/画框/图片/多选）连同图片原始字节一起序列化，
//! 供另一 PReferZ 实例 `Ctrl+V` 完整还原（新 UUID、组/绑定/容器重映射、单条 undo）。
//!
//! 载荷布局（零新依赖；图像字节已多为 PNG/JPEG 压缩格式，不再二次 flate2）：
//!
//! ```text
//! [4 字节 LE u32: header_len][header JSON UTF-8][image bytes 顺序拼接]
//! ```
//!
//! `header` = `{"version":1,"items":[Item...],"images":[{"texture_id":u64,"len":u64}...]}`。
//! 版本号不识别 / 头部或帧长度越界一律视为损坏，返回 `None` 由调用方回退既有
//! 系统剪贴板链路（文件列表 / 文本 / 位图）。
//!
//! 非 Windows 平台写/读退化为 no-op（现状：仅单张图片经系统位图跨实例）。

use serde::{Deserialize, Serialize};

use preferz_core::item::Item;

/// 自定义剪贴板格式名（`RegisterClipboardFormatW` 输入）。
#[cfg(target_os = "windows")]
pub(crate) const CLIPBOARD_FORMAT_NAME: &str = "PReferZ.Items";

/// 当前载荷版本；不匹配直接拒绝（旧版 PReferZ 忽略并回退）。
pub(crate) const PAYLOAD_VERSION: u32 = 1;

/// 解码后的跨实例载荷：元素快照 + 内嵌图片字节（按源 `texture_id` 索引）。
#[derive(Debug)]
pub(crate) struct ClipboardItems {
    pub(crate) items: Vec<Item>,
    pub(crate) images: Vec<(u64, Vec<u8>)>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PayloadHeader {
    version: u32,
    items: Vec<Item>,
    images: Vec<PayloadImageMeta>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PayloadImageMeta {
    texture_id: u64,
    len: u64,
}

/// 编码跨实例载荷；返回 `None` 仅当头部 JSON 序列化失败或长度超过 `u32` 上限
/// （实际不可能，防御性兜底）。
pub(crate) fn encode_payload<'a>(
    items: &[Item],
    images: impl IntoIterator<Item = (u64, &'a [u8])>,
) -> Option<Vec<u8>> {
    let frames: Vec<(u64, &'a [u8])> = images.into_iter().collect();
    let header = PayloadHeader {
        version: PAYLOAD_VERSION,
        items: items.to_vec(),
        images: frames
            .iter()
            .map(|(texture_id, bytes)| PayloadImageMeta {
                texture_id: *texture_id,
                len: bytes.len() as u64,
            })
            .collect(),
    };
    let header_bytes = serde_json::to_vec(&header).ok()?;
    let header_len = u32::try_from(header_bytes.len()).ok()?;
    let total: usize = 4 + header_bytes.len() + frames.iter().map(|(_, b)| b.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&header_len.to_le_bytes());
    out.extend_from_slice(&header_bytes);
    for (_, bytes) in &frames {
        out.extend_from_slice(bytes);
    }
    Some(out)
}

/// 解码跨实例载荷；任何结构错误 / 版本不识别 / 长度越界返回 `None`。
pub(crate) fn decode_payload(bytes: &[u8]) -> Option<ClipboardItems> {
    let (len_bytes, rest) = bytes.split_at_checked(4)?;
    let header_len = u32::from_le_bytes(len_bytes.try_into().ok()?) as usize;
    let (header_bytes, mut cursor) = rest.split_at_checked(header_len)?;
    let header: PayloadHeader = serde_json::from_slice(header_bytes).ok()?;
    if header.version != PAYLOAD_VERSION {
        return None;
    }
    let mut images = Vec::with_capacity(header.images.len());
    for meta in header.images {
        let len = usize::try_from(meta.len).ok()?;
        let (frame, rest) = cursor.split_at_checked(len)?;
        cursor = rest;
        images.push((meta.texture_id, frame.to_vec()));
    }
    Some(ClipboardItems {
        items: header.items,
        images,
    })
}

/// 把载荷写入系统剪贴板自定义格式。
///
/// `keep_existing`：`true` 表示剪贴板里刚由本次复制写入的位图（单张图片）要保留，
/// 只追加自定义格式、不清空剪贴板；`false` 表示先清空旧内容再写入（避免残留上一次
/// 复制的位图/文本被外部应用误粘）。非 Windows 恒返回 `false`（不写入）。
pub(crate) fn write_payload(payload: &[u8], keep_existing: bool) -> bool {
    #[cfg(test)]
    if !test_gate::enabled() {
        return false;
    }
    imp::write(payload, !keep_existing)
}

/// 读取系统剪贴板自定义格式载荷原始字节；不存在或打开剪贴板失败返回 `None`。
pub(crate) fn read_payload() -> Option<Vec<u8>> {
    #[cfg(test)]
    if !test_gate::enabled() {
        return None;
    }
    imp::read()
}

/// 单测默认屏蔽真实系统剪贴板的读/写：避免 `cargo test` 覆盖用户剪贴板，也避免并发
/// 用例互相推进剪贴板序列号（`clipboard_token` 用例断言序列号未变）。真实 Win32
/// 往返由下面 `#[ignore]` 用例经 [`test_gate::force`] 显式放开。
#[cfg(test)]
mod test_gate {
    use std::sync::atomic::{AtomicBool, Ordering};

    static FORCE: AtomicBool = AtomicBool::new(false);

    pub(super) fn enabled() -> bool {
        FORCE.load(Ordering::Relaxed)
    }

    /// 仅被 Windows 专用 `#[ignore]` 往返用例使用；其它平台不构造，避免 dead_code。
    #[cfg(target_os = "windows")]
    pub(crate) struct ForceGuard(bool);

    #[cfg(target_os = "windows")]
    impl Drop for ForceGuard {
        fn drop(&mut self) {
            FORCE.store(self.0, Ordering::Relaxed);
        }
    }

    /// 在当前测试中放开真实系统剪贴板读写（Drop 时恢复原状）。
    #[cfg(target_os = "windows")]
    pub(crate) fn force() -> ForceGuard {
        ForceGuard(FORCE.swap(true, Ordering::Relaxed))
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use core::ffi::c_void;
    use std::sync::OnceLock;

    const GMEM_MOVEABLE: u32 = 0x0002;
    const OPEN_ATTEMPTS: usize = 5;
    const OPEN_RETRY_DELAY_MS: u64 = 5;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
        fn OpenClipboard(h_wnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
        fn GetClipboardData(u_format: u32) -> *mut c_void;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalSize(h_mem: *mut c_void) -> usize;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    /// 注册并缓存自定义剪贴板格式 id（进程内稳定；0 表示注册失败）。
    fn format_id() -> Option<u32> {
        static ID: OnceLock<u32> = OnceLock::new();
        let id = *ID.get_or_init(|| {
            let name: Vec<u16> = super::CLIPBOARD_FORMAT_NAME
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY：`name` 为以 NUL 结尾的合法 UTF-16 字符串，注册调用无其它约束。
            unsafe { RegisterClipboardFormatW(name.as_ptr()) }
        });
        (id != 0).then_some(id)
    }

    /// 打开剪贴板并保证离作用域时关闭（剪贴板常被其它进程短暂占用，重试几次）。
    struct OpenGuard;

    impl Drop for OpenGuard {
        fn drop(&mut self) {
            // SAFETY：与成功 OpenClipboard 配对关闭。
            unsafe {
                CloseClipboard();
            }
        }
    }

    fn open_clipboard() -> Option<OpenGuard> {
        for attempt in 0..OPEN_ATTEMPTS {
            // SAFETY：无参打开；hwnd 传 NULL 表示无所有者窗口。
            if unsafe { OpenClipboard(core::ptr::null_mut()) } != 0 {
                return Some(OpenGuard);
            }
            if attempt + 1 < OPEN_ATTEMPTS {
                std::thread::sleep(std::time::Duration::from_millis(OPEN_RETRY_DELAY_MS));
            }
        }
        None
    }

    /// 把 `payload` 拷进一个全局内存块并交给剪贴板。调用方必须已打开剪贴板。
    fn set_bytes(format: u32, payload: &[u8]) -> bool {
        if payload.is_empty() {
            return false;
        }
        // SAFETY：GMEM_MOVEABLE 分配 `payload.len()` 字节；成功后由 SetClipboardData
        // 接管所有权，失败路径 GlobalFree 释放。
        unsafe {
            let hmem = GlobalAlloc(GMEM_MOVEABLE, payload.len());
            if hmem.is_null() {
                return false;
            }
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                GlobalFree(hmem);
                return false;
            }
            core::ptr::copy_nonoverlapping(payload.as_ptr(), ptr.cast::<u8>(), payload.len());
            GlobalUnlock(hmem);
            if SetClipboardData(format, hmem).is_null() {
                GlobalFree(hmem);
                false
            } else {
                true
            }
        }
    }

    pub(super) fn write(payload: &[u8], clear_first: bool) -> bool {
        let Some(format) = format_id() else {
            return false;
        };
        let Some(_guard) = open_clipboard() else {
            return false;
        };
        if clear_first {
            // SAFETY：剪贴板已打开；清空失败则放弃写入。
            if unsafe { EmptyClipboard() } == 0 {
                return false;
            }
        }
        set_bytes(format, payload)
    }

    pub(super) fn read() -> Option<Vec<u8>> {
        let format = format_id()?;
        let _guard = open_clipboard()?;
        // SAFETY：剪贴板已打开；句柄由系统拥有，只做只读拷贝，不 GlobalFree。
        unsafe {
            if IsClipboardFormatAvailable(format) == 0 {
                return None;
            }
            let hmem = GetClipboardData(format);
            if hmem.is_null() {
                return None;
            }
            let size = GlobalSize(hmem);
            if size == 0 {
                return None;
            }
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                return None;
            }
            let out = core::slice::from_raw_parts(ptr.cast::<u8>(), size).to_vec();
            GlobalUnlock(hmem);
            Some(out)
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub(super) fn write(_payload: &[u8], _clear_first: bool) -> bool {
        false
    }

    pub(super) fn read() -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_payload, encode_payload, PAYLOAD_VERSION};
    use preferz_core::item::Item;

    fn sample_items() -> Vec<Item> {
        let mut text = Item::new_text(
            "跨实例\n第二行".to_string(),
            12.0,
            34.0,
            20.0,
            [10, 20, 30, 255],
        );
        text.z = 3;
        let mut pix =
            Item::new_pixmap(7, Some("a.png".to_string()), (40, 30), 50.0, 60.0, 2.0, 2.0);
        pix.z = 1;
        vec![pix, text]
    }

    #[test]
    fn payload_roundtrips_items_and_image_frames() {
        let items = sample_items();
        let img_a: Vec<u8> = vec![1, 2, 3, 4, 5];
        let img_b: Vec<u8> = vec![9; 10];
        let encoded = encode_payload(&items, [(7u64, img_a.as_slice()), (9u64, img_b.as_slice())])
            .expect("encode");
        let decoded = decode_payload(&encoded).expect("decode");
        assert_eq!(decoded.items.len(), 2);
        assert_eq!(decoded.items[0].id, items[0].id);
        assert_eq!(decoded.items[1].id, items[1].id);
        assert!(
            matches!(&decoded.items[1].kind, preferz_core::item::ItemKind::Text { content, .. } if content == "跨实例\n第二行")
        );
        assert_eq!(decoded.images.len(), 2);
        assert_eq!(decoded.images[0], (7, img_a));
        assert_eq!(decoded.images[1], (9, img_b));
    }

    #[test]
    fn payload_roundtrips_without_images() {
        let items = sample_items();
        let encoded = encode_payload(&items, std::iter::empty()).expect("encode");
        let decoded = decode_payload(&encoded).expect("decode");
        assert_eq!(decoded.items.len(), 2);
        assert!(decoded.images.is_empty());
    }

    #[test]
    fn decode_rejects_corrupt_or_unknown_version_payloads() {
        let items = sample_items();
        let encoded = encode_payload(&items, [(7u64, &[1u8, 2, 3][..])]).expect("encode");

        // 空 / 不足 4 字节头部长度
        assert!(decode_payload(&[]).is_none());
        assert!(decode_payload(&[1, 2]).is_none());
        // 头部长度越界
        assert!(decode_payload(&u32::MAX.to_le_bytes()).is_none());
        // 非 JSON 头部
        let mut garbage = 4u32.to_le_bytes().to_vec();
        garbage.extend_from_slice(b"nope");
        assert!(decode_payload(&garbage).is_none());

        // 版本号不识别 → 忽略（回退既有链路）
        let header = format!(
            r#"{{"version":{},"items":[],"images":[]}}"#,
            PAYLOAD_VERSION + 1
        );
        let mut bad_version = (header.len() as u32).to_le_bytes().to_vec();
        bad_version.extend_from_slice(header.as_bytes());
        assert!(decode_payload(&bad_version).is_none());

        // 图片帧长度越界（声明 3 字节实际截断）
        assert!(decode_payload(&encoded[..encoded.len() - 1]).is_none());
    }

    /// 真实系统剪贴板往返（会覆盖当前剪贴板内容，默认忽略，手动
    /// `cargo test -p preferz --lib -- --ignored` 验证 Win32 路径）。
    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "clobbers the real Windows clipboard; run manually"]
    fn windows_clipboard_roundtrip_payload_and_bitmap_coexist() {
        let _force = super::test_gate::force();
        let payload_a = b"preferz-payload-a".to_vec();
        let payload_b = b"preferz-payload-b".to_vec();
        // 1) 先写位图（模拟单张图片复制走 arboard），再追加自定义格式并保留位图
        let mut clipboard = arboard::Clipboard::new().expect("open clipboard");
        clipboard
            .set_image(arboard::ImageData {
                width: 2,
                height: 2,
                bytes: std::borrow::Cow::Owned(vec![255u8; 2 * 2 * 4]),
            })
            .expect("set bitmap");
        drop(clipboard);
        assert!(
            super::write_payload(&payload_a, true),
            "append custom format"
        );
        assert_eq!(super::read_payload().as_deref(), Some(payload_a.as_slice()));
        let mut clipboard = arboard::Clipboard::new().expect("reopen clipboard");
        let img = clipboard.get_image().expect("bitmap retained");
        assert_eq!((img.width, img.height), (2, 2));
        drop(clipboard);

        // 2) 无位图复制：清空旧内容再写自定义格式，旧位图不应残留
        assert!(super::write_payload(&payload_b, false), "replace clipboard");
        assert_eq!(super::read_payload().as_deref(), Some(payload_b.as_slice()));
        let mut clipboard = arboard::Clipboard::new().expect("reopen clipboard");
        assert!(
            clipboard.get_image().is_err(),
            "non-bitmap copy must clear previous bitmap"
        );
    }
}
