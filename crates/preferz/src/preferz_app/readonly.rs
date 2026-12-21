//! 只读态 UI 与升级逻辑（ADR-0009 / T2）。
//!
//! 软只读语义：写锁被另一窗口持有时，本窗口照常加载、可本地编辑，但
//! `Ctrl+S` 被拦下拉三选一（另存为 / 放弃改动 / 重新检测）；顶部常驻
//! 只读横幅。对方释放锁后由「重新检测」就地升级可写；若只读期间磁盘
//! 已被改写且本地 dirty，先过升级门控（重新加载 / 另存为）。
//!
//! `use super::*;` 取 mod.rs 的模块级词汇与私有项（子模块可访问父模块私有）。
use super::*;

use preferz_core::rpc::{RpcError, ERR_DOCUMENT_BUSY, ERR_DOCUMENT_CHANGED};

/// 尝试为路径取得跨进程排他写锁，映射为锁状态（ADR-0009 / T1+T5，GUI 与
/// headless CLI 共用）。IO 错误降级为 `Unavailable`（不加锁可写，保持旧行为）。
///
/// 调用方负责先释放旧锁句柄（旧状态被替换时 Drop 自动释放）。
pub(crate) fn acquire_lock_state(path: &Path) -> DocLockState {
    match DocLock::try_acquire_exclusive(path) {
        Ok(lock) => DocLockState::Writable(lock),
        Err(DocLockError::Busy { holder }) => DocLockState::ReadOnly { holder },
        Err(DocLockError::Io(e)) => {
            log::warn!("获取文档锁失败，按不加锁可写继续: {}: {e}", path.display());
            DocLockState::Unavailable
        }
    }
}

/// 文档写锁被另一进程持有时的结构化 busy 错误（ADR-0009 / T5）：
/// `code = document_busy`，提示可等待释放后重开或另存为到其他路径。
pub(crate) fn document_busy_error(path: &Path, holder: Option<LockOwner>) -> RpcError {
    let detail = match holder {
        Some(h) => format!(" ({h})"),
        None => String::new(),
    };
    RpcError::coded(
        ERR_DOCUMENT_BUSY,
        format!(
            "document is locked by another process{detail}: {}; reopen it after the other \
             process releases the lock, or save to a different path",
            path.display()
        ),
    )
}

/// 保存前兜底校验（ADR-0009 / T6）：磁盘签名相对基线（打开 / 上次保存 /
/// 跟随重载时记录）是否已变化。基线缺失（未知）时不拦截。
pub(crate) fn disk_changed_since(baseline: Option<&DiskSig>, path: &Path) -> bool {
    baseline.is_some_and(|sig| DiskSig::of(path).as_ref() != Some(sig))
}

/// 保存前发现磁盘已被外部改写时的结构化错误（ADR-0009 / T6）：
/// `code = document_changed`，提示重开或另存为（不退化覆盖外部修改）。
pub(crate) fn document_changed_error(path: &Path) -> RpcError {
    RpcError::coded(
        ERR_DOCUMENT_CHANGED,
        format!(
            "document changed on disk since it was opened: {}; reopen it to load the latest \
             content, or save to a different path",
            path.display()
        ),
    )
}

/// 只读态弹窗（同一时刻至多一个）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ReadOnlyPrompt {
    /// 无弹窗
    #[default]
    None,
    /// 打开时发现写锁被占：一次性告知已按只读打开
    Notice,
    /// 只读窗口按 Ctrl+S：拦下保存，三选一（另存为 / 放弃改动 / 重新检测）
    SaveBlocked,
    /// 重新检测已拿到写锁，但只读期间磁盘被改且本地 dirty：升级前门控
    UpgradeConflict,
    /// 跟随同步检测到磁盘已更新，但本窗口有未保存的本地改动：三选一
    /// （重新加载（丢弃本地改动）/ 另存为（保留本地版本）/ 稍后）
    SyncDirty,
    /// 保存前兜底校验命中（ADR-0009 / T6）：打开后文件被外部修改，
    /// 弹「覆盖保存 / 另存为 / 放弃并重载」
    SaveConflict,
}

/// `.prz` 磁盘签名：mtime + size + SQLite 文件头 change counter。
/// 用于判断打开后磁盘是否被外部（另一窗口保存等）改写。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiskSig {
    modified: Option<std::time::SystemTime>,
    len: u64,
    /// SQLite 文件头 offset 24 的 4 字节 change counter（大端；每次事务提交递增）。
    /// 给粗粒度 mtime 文件系统（FAT / 网络盘 2s 粒度）兜底；非 SQLite 或文件过短为 0。
    change_counter: u32,
}

impl DiskSig {
    /// 读取路径当前的磁盘签名；文件不可读时返回 `None`。
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            modified: meta.modified().ok(),
            len: meta.len(),
            change_counter: read_sqlite_change_counter(path).unwrap_or(0),
        })
    }
}

/// 读取 SQLite 文件头 offset 24 的 4 字节 change counter（大端）。
/// 文件不可读或不足 28 字节（非 SQLite / 空文件）返回 `None`。
fn read_sqlite_change_counter(path: &Path) -> Option<u32> {
    use std::io::Read as _;
    let mut header = [0u8; 100];
    let mut file = std::fs::File::open(path).ok()?;
    let mut read = 0usize;
    while read < 28 {
        let n = file.read(&mut header[read..100]).ok()?;
        if n == 0 {
            break;
        }
        read += n;
    }
    if read < 28 {
        return None;
    }
    Some(u32::from_be_bytes([
        header[24], header[25], header[26], header[27],
    ]))
}

impl PReferZApp {
    /// 当前是否只读态（写锁被另一进程持有）。
    pub(crate) fn is_read_only(&self) -> bool {
        matches!(self.doc_lock, DocLockState::ReadOnly { .. })
    }

    /// 打开/切换文档拿到锁之后调用：写锁被占且该路径尚未提示过时，弹一次性
    /// 只读提示（同一文档重载/重复 finish_load 不重复弹）。
    pub(crate) fn show_readonly_notice_if_needed(&mut self, path: &Path) {
        if self.is_read_only() && self.readonly_notice_seen.as_deref() != Some(path) {
            self.readonly_notice_seen = Some(path.to_path_buf());
            self.readonly_prompt = ReadOnlyPrompt::Notice;
        }
    }

    /// 重新检测写锁（只读横幅 / 保存拦截弹窗的「重新检测」）：
    /// - 仍被占 → 保持只读，flash 提示；
    /// - 已释放且（未 dirty 或磁盘未变）→ 就地升级可写；
    /// - 已释放但本地 dirty 且只读期间磁盘已变 → 退回只读并弹升级门控
    ///   （重新加载 / 另存为）；门控解除前不处于可写态，`Ctrl+S` 仍会被拦。
    pub(crate) fn recheck_doc_lock(&mut self, ctx: &egui::Context) {
        let Some(path) = self.current_file.clone() else {
            self.readonly_prompt = ReadOnlyPrompt::None;
            return;
        };
        if !self.is_read_only() {
            self.readonly_prompt = ReadOnlyPrompt::None;
            return;
        }
        self.acquire_doc_lock(&path);
        match &self.doc_lock {
            DocLockState::Writable(_) => {
                let disk_changed = DiskSig::of(&path) != self.doc_disk_sig;
                if self.dirty && disk_changed {
                    // 退回只读（释放刚拿到的写锁）：门控解除前不允许进入可写态
                    self.doc_lock = DocLockState::ReadOnly { holder: None };
                    self.readonly_prompt = ReadOnlyPrompt::UpgradeConflict;
                } else {
                    self.readonly_prompt = ReadOnlyPrompt::None;
                    self.readonly_notice_seen = None;
                    self.doc_sync.reset();
                    self.flash(t(self.lang, T::FlashDocWritable).to_string());
                }
            }
            DocLockState::ReadOnly { .. } => {
                self.readonly_prompt = ReadOnlyPrompt::None;
                self.flash(t(self.lang, T::FlashDocStillLocked).to_string());
            }
            _ => {
                self.readonly_prompt = ReadOnlyPrompt::None;
            }
        }
        ctx.request_repaint();
    }

    /// 放弃本地改动：从磁盘重新加载当前文档。先释放本窗口可能持有的锁
    /// （旧句柄未释放时，finish_load 重新取同路径锁会把自己判成 Busy）。
    pub(crate) fn reload_current_document(&mut self, ctx: &egui::Context) {
        let Some(path) = self.current_file.clone() else {
            return;
        };
        self.doc_lock = DocLockState::NoDocument;
        self.bg_ops.start_load(ctx, path, self.lang);
    }

    /// 只读横幅（画布顶部居中常驻）：文案 + 「另存为」「重新检测」入口。
    pub(crate) fn render_readonly_banner(&mut self, ctx: &egui::Context) {
        if !self.is_read_only() {
            return;
        }
        let lang = self.lang;
        let mut save_as = false;
        let mut recheck = false;
        egui::Area::new(egui::Id::unique("readonly_banner"))
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 10.0))
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(t(lang, T::ReadOnlyBanner));
                            if ui.small_button(t(lang, T::SaveAs)).clicked() {
                                save_as = true;
                            }
                            if ui.small_button(t(lang, T::ReadOnlyRecheck)).clicked() {
                                recheck = true;
                            }
                        });
                    });
            });
        if save_as {
            self.save_file_as(ctx);
        }
        if recheck {
            self.recheck_doc_lock(ctx);
        }
    }

    /// 只读态弹窗（Notice / SaveBlocked / UpgradeConflict）。
    pub(crate) fn render_readonly_prompt(&mut self, ctx: &egui::Context) {
        let prompt = self.readonly_prompt;
        if prompt == ReadOnlyPrompt::None {
            return;
        }
        let lang = self.lang;
        let mut action = ReadOnlyAction::None;

        match prompt {
            ReadOnlyPrompt::None => {}
            ReadOnlyPrompt::Notice => {
                let mut ok = false;
                egui::Window::new(t(lang, T::ReadOnlyNoticeTitle))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.set_min_width(380.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(8.0);
                            ui.label(t(lang, T::ReadOnlyNoticeBody));
                            ui.add_space(12.0);
                            if ui.button(t(lang, T::ReadOnlyNoticeOk)).clicked() {
                                ok = true;
                            }
                            ui.add_space(8.0);
                        });
                    });
                if ok || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    action = ReadOnlyAction::Dismiss;
                }
            }
            ReadOnlyPrompt::SaveBlocked => {
                let (mut save_as, mut discard, mut recheck) = (false, false, false);
                egui::Window::new(t(lang, T::ReadOnlySaveBlockedTitle))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.set_min_width(420.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(8.0);
                            ui.label(t(lang, T::ReadOnlySaveBlockedBody));
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if ui.button(t(lang, T::SaveAs)).clicked() {
                                    save_as = true;
                                }
                                if ui.button(t(lang, T::ReadOnlyDiscard)).clicked() {
                                    discard = true;
                                }
                                if ui.button(t(lang, T::ReadOnlyRecheck)).clicked() {
                                    recheck = true;
                                }
                            });
                            ui.add_space(8.0);
                        });
                    });
                if save_as {
                    action = ReadOnlyAction::SaveAs;
                } else if discard {
                    action = ReadOnlyAction::Discard;
                } else if recheck {
                    action = ReadOnlyAction::Recheck;
                } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    action = ReadOnlyAction::Dismiss;
                }
            }
            ReadOnlyPrompt::UpgradeConflict => {
                let (mut reload, mut save_as) = (false, false);
                egui::Window::new(t(lang, T::ReadOnlyUpgradeConflictTitle))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.set_min_width(420.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(8.0);
                            ui.label(t(lang, T::ReadOnlyUpgradeConflictBody));
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if ui.button(t(lang, T::ReadOnlyReload)).clicked() {
                                    reload = true;
                                }
                                if ui.button(t(lang, T::SaveAs)).clicked() {
                                    save_as = true;
                                }
                            });
                            ui.add_space(8.0);
                        });
                    });
                if reload {
                    action = ReadOnlyAction::Discard;
                } else if save_as {
                    action = ReadOnlyAction::SaveAs;
                } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    action = ReadOnlyAction::Dismiss;
                }
            }
            ReadOnlyPrompt::SyncDirty => {
                let (mut reload, mut save_as, mut later) = (false, false, false);
                egui::Window::new(t(lang, T::DocSyncDirtyTitle))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.set_min_width(420.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(8.0);
                            ui.label(t(lang, T::DocSyncDirtyBody));
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if ui.button(t(lang, T::ReadOnlyReload)).clicked() {
                                    reload = true;
                                }
                                if ui.button(t(lang, T::SaveAs)).clicked() {
                                    save_as = true;
                                }
                                if ui.button(t(lang, T::DocSyncLater)).clicked() {
                                    later = true;
                                }
                            });
                            ui.add_space(8.0);
                        });
                    });
                if reload {
                    action = ReadOnlyAction::Discard;
                } else if save_as {
                    action = ReadOnlyAction::SaveAs;
                } else if later || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    action = ReadOnlyAction::Later;
                }
            }
            ReadOnlyPrompt::SaveConflict => {
                let (mut overwrite, mut save_as, mut reload) = (false, false, false);
                egui::Window::new(t(lang, T::SaveConflictTitle))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.set_min_width(440.0);
                        ui.vertical_centered(|ui| {
                            ui.add_space(8.0);
                            ui.label(t(lang, T::SaveConflictBody));
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if ui.button(t(lang, T::SaveConflictOverwrite)).clicked() {
                                    overwrite = true;
                                }
                                if ui.button(t(lang, T::SaveAs)).clicked() {
                                    save_as = true;
                                }
                                if ui.button(t(lang, T::SaveConflictReload)).clicked() {
                                    reload = true;
                                }
                            });
                            ui.add_space(8.0);
                        });
                    });
                if overwrite {
                    action = ReadOnlyAction::Overwrite;
                } else if save_as {
                    action = ReadOnlyAction::SaveAs;
                } else if reload {
                    action = ReadOnlyAction::Discard;
                } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    action = ReadOnlyAction::CancelSave;
                }
            }
        }

        let was_save_conflict = prompt == ReadOnlyPrompt::SaveConflict;
        match action {
            ReadOnlyAction::None => {}
            ReadOnlyAction::Dismiss => {
                self.readonly_prompt = ReadOnlyPrompt::None;
            }
            ReadOnlyAction::SaveAs => {
                self.readonly_prompt = ReadOnlyPrompt::None;
                self.save_file_as(ctx);
            }
            ReadOnlyAction::Discard => {
                self.readonly_prompt = ReadOnlyPrompt::None;
                // 保存冲突时选「放弃并重载」：取消挂在保存流程上的关闭/新建请求
                if was_save_conflict {
                    self.pending_save_prompt = None;
                }
                self.reload_current_document(ctx);
            }
            ReadOnlyAction::Recheck => {
                self.readonly_prompt = ReadOnlyPrompt::None;
                self.recheck_doc_lock(ctx);
            }
            ReadOnlyAction::Later => {
                self.readonly_prompt = ReadOnlyPrompt::None;
                // 记住当前磁盘状态不再自动弹；磁盘再次变化（新签名）才重新提示
                self.snooze_doc_sync();
            }
            ReadOnlyAction::Overwrite => {
                self.readonly_prompt = ReadOnlyPrompt::None;
                // 用户明确选择覆盖磁盘内容：绕过 T6 校验直接保存
                if let Some(path) = self.current_file.clone() {
                    self.start_save(ctx, path);
                }
            }
            ReadOnlyAction::CancelSave => {
                self.readonly_prompt = ReadOnlyPrompt::None;
                self.pending_save_prompt = None;
            }
        }
    }
}

/// 只读弹窗按钮派发的动作（避免在 egui 闭包里直接改 `self`）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadOnlyAction {
    None,
    Dismiss,
    SaveAs,
    /// 放弃改动 → 从磁盘重新加载（保存拦截 / 升级门控 / 同步 dirty / 保存冲突共用）
    Discard,
    Recheck,
    /// 同步 dirty 提示的「稍后」：记住当前磁盘签名，不再自动提示
    Later,
    /// 保存冲突提示的「覆盖保存」：忽略磁盘签名变化，强制保存当前内容
    Overwrite,
    /// 保存冲突提示的取消（Esc）：不保存，并取消挂在保存流程上的关闭/新建请求
    CancelSave,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DiskSig 读取 SQLite 文件头 offset 24 的 change counter（大端）；
    /// 同长度但 counter 变化时签名必须变化；过短文件退化为 0。
    #[test]
    fn disk_sig_reads_sqlite_change_counter() {
        let mut p = std::env::temp_dir();
        p.push(format!("preferz_sig_test_{}.prz", std::process::id()));
        let mut bytes = vec![0u8; 128];
        bytes[24..28].copy_from_slice(&7u32.to_be_bytes());
        std::fs::write(&p, &bytes).unwrap();
        let sig1 = DiskSig::of(&p).expect("文件可读");
        assert_eq!(sig1.change_counter, 7);

        bytes[24..28].copy_from_slice(&8u32.to_be_bytes());
        std::fs::write(&p, &bytes).unwrap();
        let sig2 = DiskSig::of(&p).expect("文件可读");
        assert_eq!(sig2.change_counter, 8);
        assert_ne!(sig1, sig2);

        std::fs::write(&p, b"tiny").unwrap();
        let sig3 = DiskSig::of(&p).expect("文件可读");
        assert_eq!(sig3.change_counter, 0);

        let _ = std::fs::remove_file(&p);
    }
}
