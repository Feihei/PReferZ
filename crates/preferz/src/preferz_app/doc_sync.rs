//! 只读窗口的跟随同步（ADR-0009 / T3）：轮询磁盘签名，干净窗口自动重载
//! 最新内容，有本地改动时弹三选一；重载保留视口与仍在的选中项、清 undo 栈、
//! 避让进行中的拖拽/文本编辑，失败退避不破坏当前画面。
use super::*;
use std::time::{Duration, Instant};

/// 轮询间隔（1s 级；不引 notify 依赖）。
const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// 防抖：候选签名需连续两次一致且间隔 >= 250ms 才判定稳定。
const STABLE_DELAY: Duration = Duration::from_millis(250);
/// 跟随重载失败（如 SQLITE_BUSY）后的退避时长。
const FAIL_BACKOFF: Duration = Duration::from_secs(1);

/// 跟随同步运行态（切换文档 / 升级可写时复位）。
#[derive(Default)]
pub(crate) struct DocSyncState {
    /// 上次轮询时刻（`POLL_INTERVAL` 节流）。
    pub(crate) last_poll: Option<Instant>,
    /// 上一帧窗口是否获焦（false→true 边沿即时补一次轮询）。
    was_focused: bool,
    /// 防抖候选：已观察到的候选磁盘签名 + 首次观察时刻。
    pub(crate) candidate: Option<(DiskSig, Instant)>,
    /// 用户选「稍后」时的磁盘签名：同一签名不再提示，磁盘再变才重新提示。
    pub(crate) snoozed: Option<DiskSig>,
    /// 重载失败退避截止时刻（期间不轮询不重试）。
    pub(crate) backoff_until: Option<Instant>,
    /// 本次在途跟随重载对应的目标签名（触发时的候选签名）。完成后作为新的
    /// 已加载基线：加载期间磁盘若再变，基线落后于当前签名，下轮会再次重载
    /// 收敛，不会漏掉更新。
    reload_target_sig: Option<DiskSig>,
    /// 后台加载已完成、但到达时交互正忙（拖拽/文本编辑中）：暂存到空闲帧再应用。
    pub(crate) pending_apply: Option<LoadOutcome>,
}

impl DocSyncState {
    /// 切换文档 / 升级可写时复位（全部清空，含未应用的暂存结果）。
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// 跟随重载成功：基线签名已更新，清候选/忽略/退避/暂存；
    /// 保留轮询节流与焦点态。
    pub(crate) fn clear_after_reload(&mut self) {
        self.candidate = None;
        self.snoozed = None;
        self.backoff_until = None;
        self.reload_target_sig = None;
        self.pending_apply = None;
    }

    /// 跟随重载失败：清候选（下轮重新防抖）并退避。
    pub(crate) fn note_failure(&mut self, now: Instant) {
        self.candidate = None;
        self.reload_target_sig = None;
        self.backoff_until = Some(now + FAIL_BACKOFF);
    }
}

impl PReferZApp {
    /// 跟随同步主循环（每帧调用，内部按 1s 节流 + 获焦即时）。
    pub(crate) fn tick_doc_sync(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let focused = ctx.input(|i| i.focused);
        let focus_gained = focused && !self.doc_sync.was_focused;
        self.doc_sync.was_focused = focused;

        // 交互忙时暂存的已加载结果：等空闲帧再应用
        if let Some(outcome) = self.doc_sync.pending_apply.take() {
            if self.is_read_only() && self.current_file.as_deref() == Some(outcome.path.as_path()) {
                if self.sync_interaction_idle(ctx) {
                    self.apply_sync_reload_outcome(ctx, outcome);
                } else {
                    self.doc_sync.pending_apply = Some(outcome);
                    return;
                }
            }
        }

        if !self.is_read_only() {
            self.doc_sync.candidate = None;
            self.doc_sync.backoff_until = None;
            return;
        }
        let Some(path) = self.current_file.clone() else {
            return;
        };
        if self.readonly_prompt != ReadOnlyPrompt::None
            || self.bg_ops.load_rx.is_some()
            || self.bg_ops.sync_load_rx.is_some()
            || self.pending_save_prompt.is_some()
        {
            return;
        }
        if let Some(until) = self.doc_sync.backoff_until {
            if now < until {
                // 退避期间也要安排唤醒，否则空闲窗口不再出帧、重试永不发生
                ctx.request_repaint_after(until.saturating_duration_since(now));
                return;
            }
            self.doc_sync.backoff_until = None;
        }
        // 空闲时 egui 不会自动出帧：按距下次轮询的剩余时间安排唤醒
        let wait = self
            .doc_sync
            .last_poll
            .map(|t| POLL_INTERVAL.saturating_sub(t.elapsed()))
            .unwrap_or(POLL_INTERVAL);
        ctx.request_repaint_after(wait);
        let due = focus_gained || self.doc_sync.last_poll.is_none() || wait.is_zero();
        if !due {
            return;
        }
        self.doc_sync.last_poll = Some(now);

        let Some(sig) = DiskSig::of(&path) else {
            // 文件暂时不可读：保留现状，下轮再试
            return;
        };
        if self.doc_disk_sig.as_ref() == Some(&sig) || self.doc_sync.snoozed.as_ref() == Some(&sig)
        {
            self.doc_sync.candidate = None;
            return;
        }
        // 防抖：同一候选签名连续两次一致且间隔 >= STABLE_DELAY 才判定稳定
        match &self.doc_sync.candidate {
            Some((cand, since)) if *cand == sig => {
                if now.duration_since(*since) < STABLE_DELAY {
                    return;
                }
            }
            _ => {
                self.doc_sync.candidate = Some((sig, now));
                return;
            }
        }
        // 进行中的拖拽/文本编辑等：延到空闲帧再应用（候选保留，下轮再判）
        if !self.sync_interaction_idle(ctx) {
            return;
        }
        if self.dirty {
            // 有本地改动：不自动重载，弹三选一
            self.doc_sync.candidate = None;
            self.readonly_prompt = ReadOnlyPrompt::SyncDirty;
            ctx.request_repaint();
        } else {
            // 干净窗口：自动后台重载（候选保留，失败退避后重试）
            self.doc_sync.reload_target_sig = Some(sig);
            self.bg_ops.start_sync_reload(ctx, path);
            ctx.request_repaint();
        }
    }

    /// 跟随重载的后台结果到达（由 poll_background 调用）。
    pub(crate) fn finish_sync_reload(&mut self, ctx: &egui::Context, outcome: LoadOutcome) {
        // 结果需仍匹配当前只读文档；中途切文档/升级可写/开别的文件 → 丢弃
        if !self.is_read_only() || self.current_file.as_deref() != Some(outcome.path.as_path()) {
            return;
        }
        if self.sync_interaction_idle(ctx) {
            self.apply_sync_reload_outcome(ctx, outcome);
        } else {
            self.doc_sync.pending_apply = Some(outcome);
        }
    }

    /// 原子替换为磁盘最新内容：保留视口与仍在的选中项，清 undo 栈；
    /// 保持只读锁定态（不自动升级可写，升级仍走「重新检测」）。
    pub(crate) fn apply_sync_reload_outcome(&mut self, ctx: &egui::Context, outcome: LoadOutcome) {
        let LoadOutcome {
            result,
            mut decoded,
            ..
        } = outcome;
        match result {
            Ok((mut scene, images, _viewport_meta)) => {
                // 选中项按 UUID 过滤：仍存在于新场景的保留
                let prev_selection: Vec<ItemId> =
                    self.session.scene.selection.iter().copied().collect();
                // 清空纹理/字节缓存与 undo 栈（重载不可撤销，历史作废）
                self.texture_cache.clear();
                self.grayscale_texture_cache.clear();
                self.clear_lod_textures();
                self.clear_image_bytes();
                self.dirty_images.clear();
                self.pending_saved_images.clear();
                self.rgba_pixel_cache.clear();
                self.rgba_size_cache.clear();
                self.session.clear_history();
                // 复用完整 load 管线：保留磁盘 texture_id + 解码上传纹理
                self.install_loaded_assets(ctx, &mut scene, &images, &mut decoded);
                self.session.scene = scene;
                self.session.scene.cleanup_orphan_containers();
                self.session.scene.deselect_all();
                for id in prev_selection {
                    if self.session.scene.get_item(&id).is_some() {
                        self.session.scene.select(id);
                    }
                }
                // 视口 / current_file / doc_lock（保持只读）均不动
                self.dirty = false;
                self.autosave_dirty_since = None;
                // 基线取「触发本次重载时观察到的目标签名」：加载期间磁盘若再变，
                // 基线仍落后于当前签名，下一轮轮询会再次重载收敛。
                self.doc_disk_sig = self
                    .doc_sync
                    .reload_target_sig
                    .take()
                    .or_else(|| DiskSig::of(&outcome.path));
                self.doc_sync.clear_after_reload();
                self.flash(t(self.lang, T::FlashDocSynced).to_string());
                ctx.request_repaint();
            }
            Err(e) => {
                // 不破坏当前画面、不弹「打开失败」：退避后下一轮重试
                log::warn!(
                    "跟随同步重载失败（保持当前画面，稍后重试）: {}: {e}",
                    outcome.path.display()
                );
                self.doc_sync.note_failure(Instant::now());
            }
        }
    }

    /// 用户选「稍后」：记住当前磁盘签名不再提示（磁盘再变才重新提示）。
    pub(crate) fn snooze_doc_sync(&mut self) {
        if let Some(path) = self.current_file.clone() {
            if let Some(sig) = DiskSig::of(&path) {
                self.doc_sync.snoozed = Some(sig);
            }
        }
        self.doc_sync.candidate = None;
    }

    /// 跟随重载可应用时机：无指针按下、无拖拽、无文本/编号编辑、无裁剪、
    /// 无弹窗、非 Present 演示。
    fn sync_interaction_idle(&self, ctx: &egui::Context) -> bool {
        !ctx.input(|i| i.pointer.any_down())
            && matches!(self.drag, DragState::Idle)
            && matches!(self.app_mode, AppMode::Edit)
            && self.editing_text.is_none()
            && self.editing_frame_number.is_none()
            && self.crop_mode.is_none()
            && !self.mermaid_open
            && self.pending_chart.is_none()
            && self.pending_save_prompt.is_none()
            && self.readonly_prompt == ReadOnlyPrompt::None
    }
}
