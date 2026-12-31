//! file_io — 从 preferz_app 拆出的方法段（架构整固 Step 3c）。方法体逐字搬迁。
//! `use super::*;` 取 mod.rs 的模块级词汇与私有项（子模块可访问父模块私有）。
use super::*;

/// 目录导出范围判定（纯函数，便于单测）：
/// All 恒真；Selection 看是否选中；View 看包围盒与可见画布矩形是否相交。
fn in_export_scope(
    scope: ExportScope,
    selected: bool,
    item_rect: &CanvasRect,
    visible_canvas: &CanvasRect,
) -> bool {
    match scope {
        ExportScope::All => true,
        ExportScope::Selection => selected,
        ExportScope::View => item_rect.intersects(visible_canvas),
    }
}

/// 粘贴输入载体（CB3）：`Ctrl+V` 按下沿从 `Event::Paste` / `Event::PasteImage` 直接
/// 带来的内容不必再开一次系统剪贴板；右键菜单「粘贴」与文件列表释放沿兜底用 `ReadClipboard`。
pub(crate) enum PastePre {
    ReadClipboard,
    Text(String),
    Image(std::sync::Arc<egui::ColorImage>),
}

/// CB1 内部缓冲 vs 系统剪贴板优先级：token 可用且未变 → 内部优先；token 变了 → 系统优先。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PasteOrder {
    InternalFirst,
    SystemFirst,
}

pub(crate) fn paste_source_order(
    has_internal: bool,
    copied_token: Option<crate::clipboard_token::ClipboardToken>,
    current_token: Option<crate::clipboard_token::ClipboardToken>,
) -> PasteOrder {
    if !has_internal {
        return PasteOrder::SystemFirst;
    }
    if let (Some(a), Some(b)) = (copied_token, current_token) {
        if a != b {
            return PasteOrder::SystemFirst;
        }
    }
    PasteOrder::InternalFirst
}

/// 文件列表里可作为图片导入的扩展名（与「导入图片」文件对话框过滤一致）。
fn is_clipboard_image_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"
        )
    })
}

/// 路径的扩展名是否已经是 `ext`（ASCII 大小写不敏感）。
///
/// macOS / Windows 的文件系统本身不区分大小写：`Board.PRZ` 已经是一个合法的
/// prz 文件。用 `!= Some(ext)` 精确比较会把它「修正」成 `Board.prz`（Linux 上
/// 还会因此找不到原文件），或者反过来说，让大小写不同的路径绕过「补后缀」逻辑。
pub(crate) fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// 收集本次保存需发送给后台的图片字节与待清脏 id（纯函数，便于单测直接断言保存
/// 负载而无需起后台线程）：普通增量保存只发 `dirty_images` 命中的条目，其余 sqlar
/// 行由 `save_scene_shared` 原样保留；全量保存（另存为 / 自动保存）发全部引用图。
pub(crate) fn collect_save_images(
    scene: &Scene,
    full_save: bool,
    dirty_images: &HashSet<u64>,
    mut bytes_of: impl FnMut(u64) -> Option<std::sync::Arc<Vec<u8>>>,
) -> (HashMap<String, std::sync::Arc<Vec<u8>>>, HashSet<u64>) {
    let mut sent_ids: HashSet<u64> = HashSet::new();
    let mut images: HashMap<String, std::sync::Arc<Vec<u8>>> = HashMap::new();
    for item in &scene.items {
        if let ItemKind::Pixmap { texture_id, .. } = &item.kind {
            if !full_save && !dirty_images.contains(texture_id) {
                continue;
            }
            if let Some(bytes) = bytes_of(*texture_id) {
                images.insert(texture_id.to_string(), bytes);
                sent_ids.insert(*texture_id);
            }
        }
    }
    (images, sent_ids)
}

impl PReferZApp {
    pub(crate) fn finish_import(&mut self, ctx: &egui::Context, outcome: ImportOutcome) {
        if let Some(e) = outcome.error {
            self.flash(fill(
                t(self.lang, T::FlashImportFailed),
                &[outcome.path.display().to_string(), e.to_string()],
            ));
            return;
        }
        let texture_id = self.next_texture_id;
        self.next_texture_id += 1;

        // 显示纹理：超大图降采样为预览纹理（rgba_pixel_cache 仍存全尺寸供导出/取色）
        let texture_handle = display_texture_handle(
            ctx,
            format!("img_{}", texture_id),
            &outcome.rgba,
            outcome.width,
            outcome.height,
            MAX_DISPLAY_TEXTURE_DIM,
        );
        self.texture_cache.insert(texture_id, texture_handle);
        // 缓存原始字节，保存时写入 sqlar（Arc 共享，保存时零拷贝）
        self.store_image_bytes(texture_id, std::sync::Arc::new(outcome.bytes));
        self.dirty_images.insert(texture_id);
        // 缓存 RGBA 像素（懒生成灰度纹理 + 颜色采样用）
        self.rgba_pixel_cache
            .insert(texture_id, std::sync::Arc::new(outcome.rgba));
        self.rgba_size_cache
            .insert(texture_id, (outcome.width, outcome.height));

        // 初始位置：视口中心对应的画布
        let center_canvas = self
            .session
            .viewport
            .screen_to_canvas(self.session.viewport.screen_rect.center());
        let item = Item::new_pixmap(
            texture_id,
            Some(outcome.path.to_string_lossy().to_string()),
            (outcome.width, outcome.height),
            center_canvas.x - outcome.width as f32 / 2.0,
            center_canvas.y - outcome.height as f32 / 2.0,
            1.0,
            1.0,
        );

        let cmd = AddItem::new(item);
        self.push_cmd(Box::new(cmd));
        self.flash(fill(
            t(self.lang, T::FlashImported),
            &[outcome.path.display().to_string()],
        ));
        ctx.request_repaint();
    }

    /// 加载结果的公共收尾（plan #25 从 finish_load 抽出）：保留 Pixmap 的磁盘
    /// `texture_id`（它同时是 `sqlar.name` 主键，必须与 items JSON 里的引用一致，
    /// 否则增量保存会把未标脏图片的原 sqlar 行当孤儿删掉），只把 `next_texture_id`
    /// 水位线推进到已用最大值之后；按 sqlar 图片字节解码上传纹理并填充四张缓存
    /// （color/bytes/rgba/size）。同一 `texture_id` 的多个副本共享同一纹理与字节
    /// 缓存，只装载一次。文件打开（finish_load）、只读跟随重载（doc_sync）与内嵌
    /// 帮助文档（load_embedded_help，全新实例）共用；解码失败的条目留日志跳过。
    pub(crate) fn install_loaded_assets(
        &mut self,
        ctx: &egui::Context,
        scene: &mut Scene,
        images: &HashMap<String, Vec<u8>>,
        decoded: &mut background_ops::DecodedImages,
    ) {
        let mut max_loaded_id: Option<u64> = None;
        for item in &mut scene.items {
            if let ItemKind::Pixmap { texture_id, .. } = &mut item.kind {
                let id = *texture_id;
                max_loaded_id = Some(max_loaded_id.map_or(id, |m: u64| m.max(id)));

                // 同图多副本共享 asset：纹理/字节缓存已就绪则跳过重复解码上传
                if self.rgba_size_cache.contains_key(&id) {
                    continue;
                }

                let key = id.to_string();
                let Some(bytes) = images.get(&key) else {
                    continue;
                };
                // 优先用后台预解码结果（打开/跟随重载已在后台完成解码）；
                // 缺失时回退 UI 线程同步解码（MCP 同步路径等）。
                let pre = match decoded.remove(&key) {
                    Some((rgba, w, h)) => Some((rgba, w, h)),
                    None => image::load_from_memory(bytes).ok().map(|img| {
                        let (w, h) = (img.width(), img.height());
                        (img.to_rgba8().into_vec(), w, h)
                    }),
                };
                match pre {
                    Some((rgba, w, h)) => {
                        let handle = display_texture_handle(
                            ctx,
                            format!("img_{}", id),
                            &rgba,
                            w,
                            h,
                            MAX_DISPLAY_TEXTURE_DIM,
                        );
                        self.texture_cache.insert(id, handle);
                        self.store_image_bytes(id, std::sync::Arc::new(bytes.clone()));
                        self.rgba_pixel_cache.insert(id, std::sync::Arc::new(rgba));
                        self.rgba_size_cache.insert(id, (w, h));
                    }
                    None => {
                        log::error!("解码图片 texture_id={} 失败", id);
                    }
                }
            }
        }
        if let Some(max_id) = max_loaded_id {
            self.next_texture_id = self.next_texture_id.max(max_id.saturating_add(1));
        }
    }

    /// 后台加载完成：重scene + 上传纹理（保留磁盘 texture_id，推进分配水位线）
    pub(crate) fn finish_load(&mut self, ctx: &egui::Context, outcome: LoadOutcome) {
        let LoadOutcome {
            result,
            mut decoded,
            ..
        } = outcome;
        match result {
            Ok((mut scene, images, viewport_meta)) => {
                // 清空当前状态（纹理/字节缓存/undo 栈）
                self.texture_cache.clear();
                self.grayscale_texture_cache.clear();
                self.clear_lod_textures();
                self.clear_image_bytes();
                self.dirty_images.clear();
                self.pending_saved_images.clear();
                self.rgba_pixel_cache.clear();
                self.rgba_size_cache.clear();
                self.session.clear_history();

                // 保留磁盘 texture_id + 解码上传纹理（与内嵌帮助文档共用）
                self.install_loaded_assets(ctx, &mut scene, &images, &mut decoded);

                // 应用视口元数据。zoom 不再按 min/max 钳制：fit 视图（Shift+1）
                // 可合法低于 min_zoom（内容过大），保存后重开必须忠实还原；且
                // zoom_at 已处理越界渐进回归，旧版"滚轮在越界值上空转"的问题
                // 不复存在。仅防御损坏数据（NaN / 非正数）。
                self.session.viewport.pan =
                    CanvasVector::new(viewport_meta.pan_x, viewport_meta.pan_y);
                self.session.viewport.zoom =
                    if viewport_meta.zoom.is_finite() && viewport_meta.zoom > 0.0 {
                        viewport_meta.zoom
                    } else {
                        1.0
                    };

                self.session.scene = scene;
                self.canvas_locked = false;
                // 清理孤儿 container_id（容器已不存在则置 None），Phase C/Step 4
                self.session.scene.cleanup_orphan_containers();
                // 换文档后旧的只读弹窗不再适用（ADR-0009 / T2）
                self.readonly_prompt = ReadOnlyPrompt::None;
                // 换文档：跟随同步态复位（ADR-0009 / T3）
                self.doc_sync.reset();
                // plan #5：从 .autosave 恢复时，当前文件仍指向原 .prz，
                // 恢复的内容尚未写回原文件 → 视作未保存（dirty）。
                match self.restoring_from_autosave.take() {
                    Some(orig) => {
                        // 记录恢复时刻原文件签名（T6：之后原文件再被外部改写仍能拦住）
                        self.doc_disk_sig = DiskSig::of(&orig);
                        self.current_file = Some(orig);
                        self.dirty = true;
                    }
                    None => {
                        self.current_file = Some(outcome.path.clone());
                        self.dirty = false;
                        // 记录打开完成时的磁盘签名（T2 升级门控 / T3 跟随同步）
                        self.doc_disk_sig = DiskSig::of(&outcome.path);
                        // 打开成功后获取该文档的跨进程写锁（ADR-0009 / T1）
                        self.acquire_doc_lock(&outcome.path);
                        // 写锁被占 → 一次性提示已按只读打开（T2）
                        self.show_readonly_notice_if_needed(&outcome.path);
                        // 加载成功后加入最近文件列表
                        add_recent_file(&mut self.recent_files, outcome.path.clone());
                    }
                }
                self.autosave_dirty_since = None;
                self.flash(fill(
                    t(self.lang, T::FlashOpened),
                    &[outcome.path.display().to_string()],
                ));
                ctx.request_repaint();
                // 打开文件后检测同目录较新的 .autosave，弹恢复提示（plan #5）。
                // 只读窗口不提示：规范的 `.autosave` 属于持有写锁的写作窗口。
                if self.autosave_enabled && !self.is_read_only() {
                    self.pending_autosave_restore = newer_autosave_for(&outcome.path);
                    if self.pending_autosave_restore.is_some() {
                        ctx.request_repaint();
                    }
                }
            }
            Err(e) => {
                self.flash(fill(
                    t(self.lang, T::FlashOpenFailed),
                    std::slice::from_ref(&e),
                ));
            }
        }
    }

    /// 保存到当前文件；若没有则调用 save_file_as 弹出对话框。
    /// 只读态（写锁被另一窗口持有）下拦截保存，弹三选一（ADR-0009 / T2）；
    /// 打开后磁盘被外部改写时先弹保存冲突三选一（ADR-0009 / T6）。
    pub(crate) fn save_file(&mut self, ctx: &egui::Context) {
        if self.is_read_only() {
            self.readonly_prompt = ReadOnlyPrompt::SaveBlocked;
            ctx.request_repaint();
            return;
        }
        if let Some(path) = self.current_file.clone() {
            if self.disk_changed_since_open(&path) {
                self.readonly_prompt = ReadOnlyPrompt::SaveConflict;
                ctx.request_repaint();
                return;
            }
            self.start_save(ctx, path);
        } else {
            self.save_file_as(ctx);
        }
    }

    /// 保存前兜底校验（ADR-0009 / T6）：当前文档磁盘签名相对基线是否已变化
    /// （外部修改、云同步、锁失效等）。基线缺失时视为未知、不拦截。
    pub(crate) fn disk_changed_since_open(&self, path: &Path) -> bool {
        disk_changed_since(self.doc_disk_sig.as_ref(), path)
    }

    /// 另存为：弹出对话框选择路径
    pub(crate) fn save_file_as(&mut self, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .add_filter("PReferZ 项目", &["prz"])
            .set_file_name("untitled.prz")
            .save_file();
        if let Some(mut path) = picked {
            // 统一补 `.prz`：部分平台的保存面板不会按过滤器追加后缀，用户直接
            // 输 `Board` 就会存出一个无后缀文件，下次打开时 `is_project_file`
            // 认不出（只能靠拖放或对话框手动选）。已有 `.prz`/`.PRZ` 原样保留；
            // 其它后缀（如 `Board.txt`）统一改成 `.prz`——文件内容本就是 prz 格式。
            if !has_extension(&path, "prz") {
                path.set_extension("prz");
            }
            self.start_save(ctx, path);
        }
    }

    /// 切换/获取当前文档的跨进程写锁（ADR-0009 / T1+T2）。
    ///
    /// - 成功 → `Writable`（持排他锁到关闭/切文件）；
    /// - 被占 → `ReadOnly`（软只读：仍可本地编辑，保存被拦，横幅 + 一次性提示）；
    /// - IO 错误（锁文件打不开/建不了）→ 记日志并降级 `Unavailable`（不加锁
    ///   可写，保持旧行为，不因锁文件问题挡住正常打开）。
    ///
    /// 先释放旧文档的锁句柄再尝试：同路径重新获取（如重载）时旧句柄未释放
    /// 会把自己的第二次获取判成 Busy。
    pub(crate) fn acquire_doc_lock(&mut self, path: &Path) {
        // 先释放旧锁句柄再取新锁（同路径重开不会把自己判成 Busy）
        self.doc_lock = DocLockState::NoDocument;
        self.doc_lock = acquire_lock_state(path);
        if let DocLockState::ReadOnly { holder } = &self.doc_lock {
            log::warn!(
                "文档写锁被另一进程持有，进入只读态: {} ({})",
                path.display(),
                match holder {
                    Some(h) => h.to_string(),
                    None => "holder unknown".to_string(),
                }
            );
        }
    }

    /// 本窗口是否已持有该路径的排他写锁（保存成功后判断是否需要换锁）。
    pub(crate) fn holds_write_lock_for(&self, path: &Path) -> bool {
        matches!(&self.doc_lock, DocLockState::Writable(lock) if lock.doc_path() == path)
    }

    /// 新建空白画布：清scene / 纹理缓存 / undo / current_file / dirty    /// 调用前应已处理保存提示（由调用方负责）
    pub(crate) fn reset_canvas(&mut self, ctx: &egui::Context) {
        self.session.scene = Scene::new();
        self.canvas_locked = false;
        self.texture_cache.clear();
        self.grayscale_texture_cache.clear();
        self.clear_lod_textures();
        self.clear_image_bytes();
        self.dirty_images.clear();
        self.pending_saved_images.clear();
        self.rgba_pixel_cache.clear();
        self.rgba_size_cache.clear();
        self.session.clear_history();
        self.current_file = None;
        // 释放当前文档的跨进程写锁与只读/同步态痕迹（ADR-0009 / T1-T3）
        self.doc_lock = DocLockState::NoDocument;
        self.readonly_prompt = ReadOnlyPrompt::None;
        self.readonly_notice_seen = None;
        self.doc_disk_sig = None;
        self.doc_sync.reset();
        self.bg_ops.sync_load_rx = None;
        self.dirty = false;
        self.crop_mode = None;
        self.editing_text = None;
        self.color_picker_active = false;
        self.color_sample = None;
        self.pending_save_prompt = None;
        self.pending_autosave_restore = None;
        self.restoring_from_autosave = None;
        self.autosave_dirty_since = None;
        self.session.viewport.reset();
        self.flash(t(self.lang, T::FlashNewCanvas).to_string());
        ctx.request_repaint();
    }

    /// 触发新建画布流程：若 dirty 弹保存提示，否则直接 reset
    pub(crate) fn new_canvas(&mut self, ctx: &egui::Context) {
        if self.dirty {
            self.pending_save_prompt = Some(SavePromptAction::NewCanvas);
        } else {
            self.reset_canvas(ctx);
        }
    }

    /// 打开项目文件（.prz）。
    pub(crate) fn open_project_file(&mut self, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .add_filter("PReferZ 项目", &["prz"])
            .pick_file();
        if let Some(path) = picked {
            self.add_recent_and_load(ctx, path);
        }
    }

    /// 记录最近文件并启动后台加载。
    pub(crate) fn add_recent_and_load(&mut self, ctx: &egui::Context, path: PathBuf) {
        add_recent_file(&mut self.recent_files, path.clone());
        self.bg_ops.start_load(ctx, path, self.lang);
    }

    /// 载入图片到当前画布。
    pub(crate) fn import_image_file(&mut self, _ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .add_filter("图片", &["png", "jpg", "jpeg", "gif", "bmp", "webp"])
            .pick_file();
        if let Some(path) = picked {
            self.pending_import.push(path);
        }
    }

    /// `Ctrl+V`（释放兜底）与右键菜单「粘贴」的统一入口（CB1：按系统剪贴板变更序号
    /// 仲裁内部缓冲与系统剪贴板的优先级）。
    pub(crate) fn paste_at_pointer(&mut self, ctx: &egui::Context) {
        let token_now = crate::clipboard_token::clipboard_change_token();
        self.paste_at_pointer_with_token(ctx, token_now);
    }

    pub(crate) fn paste_at_pointer_with_token(
        &mut self,
        ctx: &egui::Context,
        token_now: Option<crate::clipboard_token::ClipboardToken>,
    ) {
        let order = paste_source_order(
            !self.clipboard_items.is_empty(),
            self.clipboard_token_at_copy,
            token_now,
        );
        self.paste_with_order(ctx, PastePre::ReadClipboard, order);
    }

    /// `Ctrl+V` 按下沿携带内容（`Event::Paste` / `Event::PasteImage`）入口。
    pub(crate) fn paste_with_pre(&mut self, ctx: &egui::Context, pre: PastePre) {
        let token_now = crate::clipboard_token::clipboard_change_token();
        self.paste_with_pre_and_token(ctx, pre, token_now);
    }

    pub(crate) fn paste_with_pre_and_token(
        &mut self,
        ctx: &egui::Context,
        pre: PastePre,
        token_now: Option<crate::clipboard_token::ClipboardToken>,
    ) {
        let order = paste_source_order(
            !self.clipboard_items.is_empty(),
            self.clipboard_token_at_copy,
            token_now,
        );
        self.paste_with_order(ctx, pre, order);
    }

    fn paste_with_order(&mut self, ctx: &egui::Context, pre: PastePre, order: PasteOrder) {
        let mouse = ctx.input(|i| i.pointer.latest_pos());
        match order {
            PasteOrder::InternalFirst => {
                if self.paste_internal(mouse) {
                    return;
                }
                if self.try_paste_system(ctx, pre, mouse) {
                    return;
                }
            }
            PasteOrder::SystemFirst => {
                if self.try_paste_system(ctx, pre, mouse) {
                    return;
                }
                if self.paste_internal(mouse) {
                    return;
                }
            }
        }
        self.flash(t(self.lang, T::FlashNoClipboardContent).to_string());
    }

    /// 尝试从系统剪贴板粘贴（CB2 分流顺序：图片文件列表 → 文本[图表/普通文本便签] → 位图）。
    /// `pre` 已带文本或位图时直接用该内容，不再开系统剪贴板重读。返回是否已处理。
    fn try_paste_system(
        &mut self,
        ctx: &egui::Context,
        pre: PastePre,
        mouse: Option<egui::Pos2>,
    ) -> bool {
        match pre {
            PastePre::Text(text) => return self.paste_system_text(Some(text), ctx, mouse),
            PastePre::Image(img) => {
                let (w, h) = (img.width() as u32, img.height() as u32);
                let rgba: Vec<u8> = img
                    .pixels()
                    .iter()
                    .flat_map(|c| c.to_srgba_unmultiplied())
                    .collect();
                self.start_paste_image_encode(ctx, rgba, w, h, ExportFormat::Png);
                return true;
            }
            PastePre::ReadClipboard => {}
        }

        // ⓪ 跨实例画布元素剪贴板（PReferZ 自定义格式，T4）：优先于文件列表/文本/位图；
        //    载荷损坏 / 版本不识别 / 无可粘贴元素时返回 false，回退后面既有链路。
        //    外部应用复制的内容不含该格式，探测失败不产生副作用。
        if let Some(bytes) = crate::clipboard_items::read_payload() {
            if let Some(payload) = crate::clipboard_items::decode_payload(&bytes) {
                if self.paste_external_items(ctx, payload, mouse) {
                    return true;
                }
            }
        }

        let mut clipboard = match arboard::Clipboard::new() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("打开系统剪贴板失败: {e}");
                return false;
            }
        };

        // ① 文件列表（资源管理器复制图片文件 CF_HDROP）→ 走现有后台导入队列
        if let Ok(files) = clipboard.get().file_list() {
            let image_files: Vec<PathBuf> = files
                .into_iter()
                .filter(|p| is_clipboard_image_path(p))
                .collect();
            if !image_files.is_empty() {
                // pending_import 由 update() 里 pop()（LIFO）消费，逆序入队以保持正序导入
                for path in image_files.into_iter().rev() {
                    self.pending_import.push(path);
                }
                ctx.request_repaint();
                return true;
            }
        }

        // ② 文本：两列数值转图表；普通文本生成可编辑文本便签
        if self.paste_system_text(clipboard.get_text().ok(), ctx, mouse) {
            return true;
        }

        // ③ 位图 → 后台编码 PNG 入库
        if let Ok(img) = clipboard.get_image() {
            let (w, h) = (img.width as u32, img.height as u32);
            let rgba: Vec<u8> = img.bytes.into_owned();
            self.start_paste_image_encode(ctx, rgba, w, h, ExportFormat::Png);
            return true;
        }
        false
    }

    /// 粘贴跨实例剪贴板载荷（T4）：为内嵌图片分配新 `texture_id` 并重建全部缓存
    /// （纹理 / 存储字节 / RGBA 像素 / 尺寸 / 脏标记），推进 `next_texture_id`；再把
    /// 元素按鼠标位置落位——`duplicate_items` 复用（新 UUID、组/容器/连接线绑定重映射），
    /// `AddItems` 一条 undo，选区切到副本。返回是否实际粘贴（无可用元素时 false 回退）。
    pub(crate) fn paste_external_items(
        &mut self,
        ctx: &egui::Context,
        payload: crate::clipboard_items::ClipboardItems,
        mouse: Option<egui::Pos2>,
    ) -> bool {
        let crate::clipboard_items::ClipboardItems { mut items, images } = payload;
        if items.is_empty() {
            return false;
        }
        // 源 texture_id → 本实例新 texture_id（同源图多副本共享一次解码上传）
        let mut tid_map: HashMap<u64, u64> = HashMap::new();
        for (old_tid, bytes) in images {
            if tid_map.contains_key(&old_tid) {
                continue;
            }
            let Some(img) = image::load_from_memory(&bytes).ok() else {
                log::warn!("跨实例粘贴：图片 texture_id={old_tid} 解码失败，跳过");
                continue;
            };
            let (w, h) = (img.width(), img.height());
            let rgba = img.to_rgba8().into_vec();
            let new_tid = self.next_texture_id;
            self.next_texture_id += 1;
            let handle = display_texture_handle(
                ctx,
                format!("img_{}", new_tid),
                &rgba,
                w,
                h,
                MAX_DISPLAY_TEXTURE_DIM,
            );
            self.texture_cache.insert(new_tid, handle);
            self.store_image_bytes(new_tid, Arc::new(bytes));
            self.rgba_pixel_cache.insert(new_tid, Arc::new(rgba));
            self.rgba_size_cache.insert(new_tid, (w, h));
            self.dirty_images.insert(new_tid);
            tid_map.insert(old_tid, new_tid);
        }
        // 重映射 Pixmap 的 texture_id；找不到对应图片字节（解码失败/缺帧）的项丢弃
        items.retain_mut(|it| match &mut it.kind {
            ItemKind::Pixmap { texture_id, .. } => match tid_map.get(texture_id) {
                Some(new_tid) => {
                    *texture_id = *new_tid;
                    true
                }
                None => false,
            },
            _ => true,
        });
        if items.is_empty() {
            return false;
        }
        // 落位：内容包围盒中心对齐鼠标（与内部粘贴一致；无指针位置偏移 10px）
        let mut min = CanvasPoint::new(f32::MAX, f32::MAX);
        let mut max = CanvasPoint::new(f32::MIN, f32::MIN);
        for it in &items {
            let r = it.bounding_rect();
            min.x = min.x.min(r.min().x);
            min.y = min.y.min(r.min().y);
            max.x = max.x.max(r.max().x);
            max.y = max.y.max(r.max().y);
        }
        if min.x > max.x {
            return false;
        }
        let center = CanvasPoint::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0);
        let target = match mouse {
            Some(p) => self.session.viewport.pos2_to_canvas(p),
            None => center + CanvasVector::new(10.0, 10.0),
        };
        let offset = target - center;
        let mut probe = Scene::default();
        for it in &items {
            probe.add_item(it.clone());
        }
        let ids: Vec<ItemId> = items.iter().map(|it| it.id).collect();
        let dups = probe.duplicate_items(&ids, offset);
        if dups.is_empty() {
            return false;
        }
        for dup in &dups {
            self.session.scene.add_item(dup.clone());
        }
        self.session.scene.deselect_all();
        for dup in &dups {
            self.session.scene.select(dup.id);
        }
        let n = dups.len();
        self.push_cmd(Box::new(AddItems::new(dups).with_preview_applied(true)));
        self.flash(fill(t(self.lang, T::FlashDuplicated), &[n.to_string()]));
        ctx.request_repaint();
        true
    }

    /// 系统文本分流（CB2）：两列数值 → 图表浮层；非空普通文本 → 鼠标处自由 Text item（一条 undo）。
    fn paste_system_text(
        &mut self,
        text: Option<String>,
        ctx: &egui::Context,
        mouse: Option<egui::Pos2>,
    ) -> bool {
        let Some(text) = text.map(|s| s.replace("\r\n", "\n")) else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        // E5：取色刚写入剪贴板的 HEX 若令牌未变，不当普通文本便签粘到画布（返回 false 走既有回退链）。
        let last = self
            .last_copied_color_hex
            .as_ref()
            .map(|(h, tok)| (h.as_str(), *tok));
        if super::actions::should_ignore_just_copied_color_text(
            &text,
            last,
            crate::clipboard_token::clipboard_change_token(),
        ) {
            return false;
        }
        if let Some((labels, values)) = parse_two_column_data(&text) {
            self.pending_chart = Some(PendingChartData { labels, values });
            ctx.request_repaint();
            return true;
        }
        let content = text.trim_end_matches('\n');
        if content.trim().is_empty() {
            return false;
        }
        let screen_pt = mouse.unwrap_or_else(|| ctx.content_rect().center());
        let canvas_pt = self.session.viewport.pos2_to_canvas(screen_pt);
        // 默认字号/颜色/字体族与文字工具落点（begin_free_text_at）保持一致
        let item = Item::new_text(
            content.to_string(),
            canvas_pt.x,
            canvas_pt.y,
            24.0,
            self.default_stroke.color,
        )
        .with_font_family(self.default_font_family);
        let id = item.id;
        self.push_cmd(Box::new(AddItem::new(item)));
        self.session.scene.select(id);
        self.flash(t(self.lang, T::FlashTextCreated).to_string());
        ctx.request_repaint();
        true
    }

    /// 从剪贴板粘贴图片并按 `format` 重新编码入库（`Ctrl+Alt+C` 粘贴为）。
    /// 刻意绕过内部缓冲直读系统剪贴板。文本仅接受两列数值转图表，普通文本走 `Ctrl+V` 粘贴。
    pub(crate) fn paste_from_clipboard_as(&mut self, ctx: &egui::Context, format: ExportFormat) {
        let mut clipboard = match arboard::Clipboard::new() {
            Ok(c) => c,
            Err(e) => {
                self.flash(fill(
                    t(self.lang, T::FlashClipboardFailed),
                    &[e.to_string()],
                ));
                return;
            }
        };
        if let Ok(text) = clipboard.get_text() {
            if let Some((labels, values)) = parse_two_column_data(&text) {
                self.pending_chart = Some(PendingChartData { labels, values });
                ctx.request_repaint();
                return;
            }
        }
        let img_data = match clipboard.get_image() {
            Ok(img) => img,
            Err(_) => {
                self.flash(t(self.lang, T::FlashNoClipboardImage).to_string());
                return;
            }
        };
        let (w, h) = (img_data.width as u32, img_data.height as u32);
        let rgba: Vec<u8> = img_data.bytes.into_owned();
        self.start_paste_image_encode(ctx, rgba, w, h, format);
    }

    /// 位图字节后台编码目标格式后复用 `bg_ops.import_rx` 走 `finish_import`（避免大图卡 UI）。
    fn start_paste_image_encode(
        &mut self,
        ctx: &egui::Context,
        rgba: Vec<u8>,
        w: u32,
        h: u32,
        format: ExportFormat,
    ) {
        let tx = self
            .bg_ops
            .begin_import(t(self.lang, T::FlashPasteImage).to_string());
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let ext = format.extension();
            let outcome = (|| {
                let expected = (w as usize) * (h as usize) * 4;
                if rgba.len() != expected {
                    return ImportOutcome {
                        path: PathBuf::from(format!("clipboard.{ext}")),
                        bytes: Vec::new(),
                        width: 0,
                        height: 0,
                        rgba: Vec::new(),
                        error: Some(format!(
                            "剪贴板图片数据异常：{} 字节（预期 {}）",
                            rgba.len(),
                            expected
                        )),
                    };
                }
                match encode_rgba_to_bytes(&rgba, w, h, format) {
                    Ok(encoded) => ImportOutcome {
                        path: PathBuf::from(format!("clipboard.{ext}")),
                        bytes: encoded,
                        width: w,
                        height: h,
                        rgba,
                        error: None,
                    },
                    Err(e) => ImportOutcome {
                        path: PathBuf::from(format!("clipboard.{ext}")),
                        bytes: Vec::new(),
                        width: 0,
                        height: 0,
                        rgba: Vec::new(),
                        error: Some(format!("编码失败: {}", e)),
                    },
                }
            })();
            let _ = tx.send(outcome);
            ctx2.request_repaint();
        });
    }

    /// 图表粘贴选择浮层（plan #8）：展示解析出的数据预览，
    /// 柱状/折线/取消三选一。拍板动作在浮层关闭后统一执行（避免闭包内
    /// 可变借用冲突）。
    pub(crate) fn render_chart_chooser(&mut self, ctx: &egui::Context) {
        let mut chosen: Option<ChartType> = None;
        let mut cancelled = false;
        egui::Window::new("chart_chooser")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(340.0);
                ui.vertical_centered(|ui| {
                    ui.label(t(self.lang, T::ChartChooserTitle));
                });
                ui.add_space(6.0);
                if let Some(p) = &self.pending_chart {
                    // 数据预览（最多 5 行：label: value）
                    for (lb, v) in p.labels.iter().zip(&p.values).take(5) {
                        let line = if lb.is_empty() {
                            format!("{v}")
                        } else {
                            format!("{lb}: {v}")
                        };
                        ui.label(line);
                    }
                    let total = p.values.len();
                    if total > 5 {
                        ui.label(fill(
                            t(self.lang, T::ChartChooserMore),
                            &[total.to_string()],
                        ));
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(t(self.lang, T::ChartChooserBar)).clicked() {
                        chosen = Some(ChartType::Bar);
                    }
                    if ui.button(t(self.lang, T::ChartChooserLine)).clicked() {
                        chosen = Some(ChartType::Line);
                    }
                    if ui.button(t(self.lang, T::ChartChooserCancel)).clicked() {
                        cancelled = true;
                    }
                });
            });
        if let Some(chart_type) = chosen {
            self.create_chart_from_pending(ctx, chart_type);
        } else if cancelled {
            self.pending_chart = None;
        }
    }

    /// 按拍板的图表类型生成 `ItemKind::Chart`（落点=视口中心，同图片导入），
    /// 一条 `AddItem` undo。数据来自 `pending_chart`，用后即清。
    fn create_chart_from_pending(&mut self, ctx: &egui::Context, chart_type: ChartType) {
        let Some(p) = self.pending_chart.take() else {
            return;
        };
        let center = self
            .session
            .viewport
            .screen_to_canvas(self.session.viewport.screen_rect.center());
        let (w, h) = CHART_DEFAULT_SIZE;
        let item = Item::new_chart(
            chart_type,
            p.labels,
            p.values,
            center.x - w / 2.0,
            center.y - h / 2.0,
        );
        self.push_cmd(Box::new(AddItem::new(item)));
        self.flash(t(self.lang, T::FlashChartCreated).to_string());
        ctx.request_repaint();
    }

    /// 启动后台保存
    pub(crate) fn start_save(&mut self, ctx: &egui::Context, path: PathBuf) {
        let msg = fill(
            t(self.lang, T::ProgressSaveFile),
            &[path.display().to_string()],
        );
        self.start_save_common(ctx, path, msg);
    }

    /// 启动后台自动保存（plan #5）：写 `.prz.autosave`，进度条文案区分于
    /// 手动保存；完成后的分支处理见 `poll_background`（按路径后缀识别）。
    pub(crate) fn start_autosave(&mut self, ctx: &egui::Context, path: PathBuf) {
        let msg = fill(
            t(self.lang, T::ProgressAutosave),
            &[path.display().to_string()],
        );
        self.start_save_common(ctx, path, msg);
    }

    /// 保存公共流程：收集 image_data_cache + 视口元数据 → 后台写文件。
    ///
    /// 普通保存（写回 `current_file`）只发送 `dirty_images` 里的图片字节，
    /// 其余 sqlar 条目由 `save_scene_shared` 原样保留；另存为 / 自动保存
    /// （路径与 `current_file` 不同或当前无文件）必须全量发送图片字节。
    fn start_save_common(&mut self, ctx: &egui::Context, path: PathBuf, msg: String) {
        let full_save = self.current_file.as_deref() != Some(path.as_path());
        let (images, sent_ids) =
            collect_save_images(&self.session.scene, full_save, &self.dirty_images, |id| {
                self.image_bytes(id)
            });
        // 无选中的孤儿缓存不算待保存；快照本次发送的 id，成功落盘后清脏。
        self.pending_saved_images = sent_ids;
        let viewport = ViewportMeta {
            pan_x: self.session.viewport.pan.x,
            pan_y: self.session.viewport.pan.y,
            zoom: self.session.viewport.zoom,
        };
        self.bg_ops
            .start_save_msg(ctx, path, self.session.scene.clone(), images, viewport, msg);
    }

    /// 启动后台批量导出图片到目录：逐个 Pixmap 一个文件（原始分辨率）。
    /// `scope` 为全部 / 仅选中 / 视口内（包围盒与可见画布矩形相交）；`format`
    /// 为 PNG/JPG/WebP/原格式（原格式直接写出 `image_data_cache` 存储字节，不重编码）。
    pub(crate) fn start_export_images_to_dir(
        &mut self,
        ctx: &egui::Context,
        dir: PathBuf,
        scope: ExportScope,
        format: DirExportFormat,
    ) {
        // 视口可见画布矩形（仅 View 范围需要）：屏幕矩形两角反变换取 min/max
        let visible_canvas = {
            let r = self.session.viewport.screen_rect;
            let a = self.session.viewport.screen_to_canvas(r.min());
            let b = self.session.viewport.screen_to_canvas(r.max());
            CanvasRect::new(
                CanvasPoint::new(a.x.min(b.x), a.y.min(b.y)),
                CanvasSize::new((b.x - a.x).abs().max(1.0), (b.y - a.y).abs().max(1.0)),
            )
        };
        let sel = &self.session.scene.selection;
        let pixmap_items: Vec<&Item> = self
            .session
            .scene
            .items
            .iter()
            .filter(|it| matches!(it.kind, ItemKind::Pixmap { .. }))
            .filter(|it| {
                in_export_scope(
                    scope,
                    sel.contains(&it.id),
                    &it.bounding_rect(),
                    &visible_canvas,
                )
            })
            .collect();

        if pixmap_items.is_empty() {
            self.flash(t(
                self.lang,
                if scope == ExportScope::Selection {
                    T::FlashNoSelectedImages
                } else {
                    T::FlashNoExportableImages
                },
            ));
            return;
        }

        // 收集导出条目（文件名在此确定：扩展名随所选格式/原格式推断）
        let mut entries: Vec<super::DirPixmapEntry> = Vec::new();
        let mut used_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut anon_index = 1usize;
        for item in &pixmap_items {
            if let ItemKind::Pixmap {
                texture_id,
                filename,
                ..
            } = &item.kind
            {
                let rgba = self
                    .rgba_pixel_cache
                    .get(texture_id)
                    .zip(self.rgba_size_cache.get(texture_id))
                    .map(|(rgba, size)| (rgba.as_ref().clone(), size.0, size.1));
                let raw = if format == DirExportFormat::Original {
                    self.image_bytes(*texture_id)
                } else {
                    None
                };
                // 推断不出格式的字节不直写（否则会写出错误扩展名），走 rgba PNG 回退
                let guessed = raw
                    .as_deref()
                    .and_then(|bytes| image::guess_format(bytes).ok());
                let original = raw.filter(|_| guessed.is_some());
                if rgba.is_none() && original.is_none() {
                    continue;
                }
                // 文件名：优先 filename 的 stem，否则 image_N；确保目录内唯一
                let base = filename
                    .as_ref()
                    .and_then(|s| {
                        std::path::Path::new(s)
                            .file_stem()
                            .and_then(|x| x.to_str())
                            .map(|x| x.to_string())
                    })
                    .unwrap_or_else(|| {
                        let n = format!("image_{}", anon_index);
                        anon_index += 1;
                        n
                    });
                let ext = match format {
                    DirExportFormat::Png => "png",
                    DirExportFormat::Jpeg => "jpg",
                    DirExportFormat::WebP => "webp",
                    DirExportFormat::Original => guessed
                        .and_then(|fmt| fmt.extensions_str().first().copied())
                        .unwrap_or("png"),
                };
                let mut name = format!("{}.{}", base, ext);
                let mut n = 1;
                while used_names.contains(&name) {
                    name = format!("{}_{}.{}", base, n, ext);
                    n += 1;
                }
                used_names.insert(name.clone());
                entries.push(super::DirPixmapEntry {
                    name,
                    rgba,
                    original,
                });
            }
        }

        if entries.is_empty() {
            self.flash(t(self.lang, T::FlashPixelDataNotReady).to_string());
            return;
        }

        let (tx, rx) = mpsc::channel();
        self.bg_ops.export_rx = Some(rx);
        self.bg_ops.pending += 1;
        self.bg_ops.msg = Some(format!(
            "{}: {}",
            t(self.lang, T::FlashExportImagesProgress),
            dir.display()
        ));
        let ctx2 = ctx.clone();
        let lang = self.lang;
        std::thread::spawn(move || {
            let total = entries.len();
            let result = export_pixmaps_to_dir(&entries, &dir, format).map(|_| {
                format!(
                    "{} {} {}: {}",
                    t(lang, T::FlashExportedNImages),
                    total,
                    t(lang, T::FlashExportImagesTo),
                    dir.display()
                )
            });
            let _ = tx.send(ExportOutcome {
                path: dir.clone(),
                result,
            });
            ctx2.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{collect_save_images, has_extension, in_export_scope};
    use crate::preferz_app::{ExportScope, PReferZApp};
    use preferz_core::item::{Item, ItemKind};
    use preferz_core::scene::Scene;
    use preferz_core::spaces::{CanvasPoint, CanvasRect, CanvasSize, CanvasVector};
    use preferz_fileio::{PrzFile, ViewportMeta};
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;

    fn tmp_prz_path(suffix: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "preferz_g1_test_{}_{}_{}.prz",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            suffix
        ));
        p
    }

    fn solid_png(r: u8, g: u8, b: u8) -> Vec<u8> {
        let rgba = [r, g, b, 255, r, g, b, 255, r, g, b, 255, r, g, b, 255];
        let mut out = Vec::new();
        let enc = image::codecs::png::PngEncoder::new(&mut out);
        image::ImageEncoder::write_image(enc, &rgba, 2, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> CanvasRect {
        CanvasRect::new(CanvasPoint::new(x, y), CanvasSize::new(w, h))
    }

    #[test]
    fn paste_source_order_follows_change_token() {
        use super::{paste_source_order, PasteOrder};
        use crate::clipboard_token::ClipboardToken;
        let tok = |seq: u64, updates: u64| Some(ClipboardToken { seq, updates });
        assert_eq!(
            paste_source_order(true, tok(10, 0), tok(10, 0)),
            PasteOrder::InternalFirst,
            "token 未变 → 内部优先"
        );
        assert_eq!(
            paste_source_order(true, tok(10, 0), tok(11, 0)),
            PasteOrder::SystemFirst,
            "seq 已变 → 系统优先"
        );
        assert_eq!(
            paste_source_order(true, tok(10, 0), tok(10, 1)),
            PasteOrder::SystemFirst,
            "Win+V 延迟渲染场景：seq 尚未因渲染递增，但 WM_CLIPBOARDUPDATE 已到达 → 系统优先"
        );
        assert_eq!(
            paste_source_order(true, tok(10, 0), None),
            PasteOrder::InternalFirst,
            "系统令牌变为不可用时不盲切，维持内部优先"
        );
        assert_eq!(
            paste_source_order(true, None, tok(10, 0)),
            PasteOrder::InternalFirst,
            "平台不支持令牌时维持内部优先（由失焦清缓冲兜底）"
        );
        assert_eq!(
            paste_source_order(false, tok(10, 0), tok(10, 0)),
            PasteOrder::SystemFirst,
            "内部为空 → 直接读系统剪贴板"
        );
    }

    #[test]
    fn export_scope_filters_all_selection_and_view() {
        let item = rect(0.0, 0.0, 100.0, 100.0);
        let view_hit = rect(50.0, 50.0, 100.0, 100.0); // 部分相交
        let view_miss = rect(200.0, 200.0, 10.0, 10.0);
        assert!(in_export_scope(ExportScope::All, false, &item, &view_miss));
        assert!(in_export_scope(
            ExportScope::Selection,
            true,
            &item,
            &view_miss
        ));
        assert!(!in_export_scope(
            ExportScope::Selection,
            false,
            &item,
            &view_hit
        ));
        assert!(in_export_scope(ExportScope::View, false, &item, &view_hit));
        assert!(!in_export_scope(ExportScope::View, true, &item, &view_miss));
    }

    #[test]
    fn has_extension_is_ascii_case_insensitive() {
        // 大小写不敏感的 macOS / Windows 上 `Board.PRZ` 就是 prz 文件，
        // 不应被再补一次后缀（`Board.PRZ.prz`）。
        assert!(has_extension(&PathBuf::from("Board.prz"), "prz"));
        assert!(has_extension(&PathBuf::from("Board.PRZ"), "prz"));
        assert!(has_extension(&PathBuf::from("Board.Prz"), "prz"));
        assert!(has_extension(&PathBuf::from("scene.PNG"), "png"));
    }

    #[test]
    fn has_extension_rejects_other_or_missing() {
        assert!(!has_extension(&PathBuf::from("Board"), "prz"));
        assert!(!has_extension(&PathBuf::from("Board.txt"), "prz"));
        // 前缀相同但后缀不同，不能被当成命中
        assert!(!has_extension(&PathBuf::from("Board.przx"), "prz"));
    }

    #[test]
    fn install_loaded_assets_keeps_disk_ids_and_shares_duplicate_texture() {
        let png_a = solid_png(255, 0, 0);
        let png_b = solid_png(0, 0, 255);
        let mut images = HashMap::new();
        images.insert("1".to_string(), png_a.clone());
        images.insert("3".to_string(), png_b.clone());

        // 磁盘 texture_id 有跳号（1、3），且 1 被两个 item 引用（副本共享）
        let mut scene = Scene::new();
        scene.add_item(Item::new_pixmap(1, None, (10, 10), 0.0, 0.0, 1.0, 1.0));
        scene.add_item(Item::new_pixmap(3, None, (10, 10), 20.0, 0.0, 1.0, 1.0));
        scene.add_item(Item::new_pixmap(1, None, (10, 10), 40.0, 0.0, 1.0, 1.0));

        // 预填一条后台预解码结果，另一条留空走同步解码回退，两条路径都覆盖
        let mut decoded = HashMap::new();
        decoded.insert("3".to_string(), ([0, 0, 255, 255].repeat(4), 2, 2));

        let mut app = PReferZApp::new();
        app.next_texture_id = 1; // 模拟新进程第一次打开：旧 bug 会重排成 1,2,2
        let ctx = egui::Context::default();
        app.install_loaded_assets(&ctx, &mut scene, &images, &mut decoded);

        let ids: Vec<u64> = scene
            .items
            .iter()
            .filter_map(|it| match it.kind {
                ItemKind::Pixmap { texture_id, .. } => Some(texture_id),
                _ => None,
            })
            .collect();
        assert_eq!(ids, vec![1, 3, 1], "加载后必须保留磁盘 texture_id");
        assert!(
            app.next_texture_id >= 4,
            "next_texture_id 必须推进到已用 id 之后"
        );
        assert_eq!(app.image_bytes(1).unwrap().as_slice(), png_a.as_slice());
        assert_eq!(app.image_bytes(3).unwrap().as_slice(), png_b.as_slice());
        assert_eq!(
            app.texture_cache.len(),
            2,
            "同 texture_id 副本只上传一张纹理"
        );
        assert_eq!(app.rgba_pixel_cache.len(), 2);

        // 模拟会话内已导入过别的图（next_texture_id 水位线高于磁盘 id），也不回退
        let mut app2 = PReferZApp::new();
        app2.next_texture_id = 42;
        let mut scene2 = Scene::new();
        scene2.add_item(Item::new_pixmap(1, None, (10, 10), 0.0, 0.0, 1.0, 1.0));
        app2.install_loaded_assets(&ctx, &mut scene2, &images, &mut HashMap::new());
        assert_eq!(app2.next_texture_id, 42);
        assert_eq!(
            match scene2.items[0].kind {
                ItemKind::Pixmap { texture_id, .. } => texture_id,
                _ => unreachable!(),
            },
            1
        );
    }

    #[test]
    fn open_then_dirty_only_save_then_reload_preserves_all_images() {
        let path = tmp_prz_path("roundtrip");
        let png_a = solid_png(200, 30, 40);
        let png_b = solid_png(10, 20, 230);

        // 1) 造一个 sqlar key 为跳号 "1"、"3" 的 .prz（等价于先放 3 张删掉第 2 张）
        let mut scene = Scene::new();
        scene.add_item(Item::new_pixmap(1, None, (10, 10), 0.0, 0.0, 1.0, 1.0));
        scene.add_item(Item::new_pixmap(3, None, (10, 10), 50.0, 0.0, 1.0, 1.0));
        scene.add_item(Item::new_text(
            "note".to_string(),
            10.0,
            80.0,
            16.0,
            [255, 255, 255, 255],
        ));
        let mut disk_images = HashMap::new();
        disk_images.insert("1".to_string(), png_a.clone());
        disk_images.insert("3".to_string(), png_b.clone());
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &disk_images, ViewportMeta::default())
                .unwrap();
        }

        // 2) 模拟 GUI 打开：加载 + install_loaded_assets（这里模拟此前会话 next_texture_id
        //    已推进到 3——旧代码会把 item 重映射成 3、4，与磁盘 "3" 错位碰撞）
        let mut prz = PrzFile::open(&path).unwrap();
        let (mut loaded_scene, loaded_images, _vp) = prz.load_scene().unwrap();
        let mut app = PReferZApp::new();
        app.next_texture_id = 3;
        app.install_loaded_assets(
            &egui::Context::default(),
            &mut loaded_scene,
            &loaded_images,
            &mut HashMap::new(),
        );
        app.session.scene = loaded_scene;
        app.current_file = Some(path.clone());
        app.dirty_images.clear(); // finish_load 清空脏图

        // 3) 只移动图形（不动图片字节），走普通增量保存收集 + save_scene_shared
        app.session.scene.items[0].transform.pos += CanvasVector::new(15.0, 25.0);
        let (images_to_send, sent_ids) =
            collect_save_images(&app.session.scene, false, &app.dirty_images, |id| {
                app.image_bytes(id)
            });
        assert!(
            sent_ids.is_empty(),
            "未改图片字节时增量保存不应重发图片字节"
        );
        let shared: HashMap<String, std::sync::Arc<Vec<u8>>> = images_to_send;
        prz.save_scene_shared(&app.session.scene, &shared, ViewportMeta::default())
            .unwrap();

        // 4) 再次打开：每张 Pixmap 都能按自己的 texture_id 找到且只找到自己的原图
        let (_re_scene, re_images, _re_vp) = prz.load_scene().unwrap();
        assert_eq!(re_images.get("1"), Some(&png_a), "图 1 字节丢失或被替换");
        assert_eq!(re_images.get("3"), Some(&png_b), "图 3 字节丢失或被替换");
        assert_eq!(re_images.len(), 2, "不应残留孤儿 sqlar 条目");

        // 5) 同一会话继续导入新图（水位线之后的新 id）再增量保存，新旧图都完好
        let png_c = solid_png(0, 200, 90);
        let new_id = app.next_texture_id;
        app.store_image_bytes(new_id, std::sync::Arc::new(png_c.clone()));
        app.dirty_images.insert(new_id);
        app.session.scene.add_item(Item::new_pixmap(
            new_id,
            None,
            (10, 10),
            120.0,
            0.0,
            1.0,
            1.0,
        ));
        let (inc_images, inc_sent) =
            collect_save_images(&app.session.scene, false, &app.dirty_images, |id| {
                app.image_bytes(id)
            });
        assert_eq!(inc_sent, HashSet::from([new_id]));
        assert_eq!(inc_images.len(), 1, "增量保存只发新脏图");
        let shared2: HashMap<String, std::sync::Arc<Vec<u8>>> = inc_images;
        prz.save_scene_shared(&app.session.scene, &shared2, ViewportMeta::default())
            .unwrap();
        let (_s3, imgs3, _v3) = prz.load_scene().unwrap();
        assert_eq!(imgs3.get("1"), Some(&png_a));
        assert_eq!(imgs3.get("3"), Some(&png_b));
        assert_eq!(imgs3.get(&new_id.to_string()), Some(&png_c));

        drop(prz);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn paste_external_items_remaps_texture_ids_and_rebuilds_caches() {
        use crate::clipboard_items::{decode_payload, encode_payload};
        use crate::viewport::ViewportEgui;

        let png = solid_png(9, 8, 7);
        let src_pix = Item::new_pixmap(5, Some("a.png".to_string()), (2, 2), 0.0, 0.0, 1.0, 1.0);
        let src_text = Item::new_text("hi".to_string(), 100.0, 0.0, 20.0, [255; 4]);
        let payload_bytes = encode_payload(
            &[src_pix.clone(), src_text.clone()],
            [(5u64, png.as_slice())],
        )
        .unwrap();
        let decoded = decode_payload(&payload_bytes).unwrap();

        let mut app = PReferZApp::new();
        app.session
            .viewport
            .set_screen_rect_egui(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            ));
        app.next_texture_id = 7;
        let ctx = egui::Context::default();
        assert!(app.paste_external_items(&ctx, decoded, Some(egui::pos2(400.0, 300.0))));

        // 新 texture_id 分配并推进水位线；纹理 / 字节 / RGBA / 尺寸缓存与脏标记齐全
        assert_eq!(app.next_texture_id, 8);
        let new_tid = app
            .session
            .scene
            .items
            .iter()
            .find_map(|it| match &it.kind {
                ItemKind::Pixmap { texture_id, .. } => Some(*texture_id),
                _ => None,
            });
        assert_eq!(new_tid, Some(7));
        assert!(app.texture_cache.contains_key(&7));
        assert_eq!(app.image_bytes(7).unwrap().as_slice(), png.as_slice());
        assert!(app.rgba_pixel_cache.contains_key(&7));
        assert_eq!(app.rgba_size_cache.get(&7), Some(&(2, 2)));
        assert!(app.dirty_images.contains(&7));

        // 新 UUID（与源快照不同）、整批选中、单条 undo
        assert_eq!(app.session.scene.items.len(), 2);
        assert!(app
            .session
            .scene
            .items
            .iter()
            .all(|it| it.id != src_pix.id && it.id != src_text.id));
        assert_eq!(app.session.scene.selection.len(), 2);
        assert_eq!(app.session.undo_stack.undo_len(), 1);

        // 内容包围盒中心对齐鼠标画布坐标
        let target = app
            .session
            .viewport
            .pos2_to_canvas(egui::pos2(400.0, 300.0));
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for it in &app.session.scene.items {
            let r = it.bounding_rect();
            min_x = min_x.min(r.min().x);
            min_y = min_y.min(r.min().y);
            max_x = max_x.max(r.max().x);
            max_y = max_y.max(r.max().y);
        }
        assert!(((min_x + max_x) / 2.0 - target.x).abs() < 0.01);
        assert!(((min_y + max_y) / 2.0 - target.y).abs() < 0.01);

        // 一次 undo 撤掉整批粘贴
        assert!(app.session.undo_stack.undo(&mut app.session.scene));
        assert!(app.session.scene.items.is_empty());
    }

    #[test]
    fn paste_external_items_drops_pixmaps_without_image_bytes() {
        use crate::clipboard_items::{decode_payload, encode_payload};

        // 载荷只带 shape + pixmap，但没有对应图片字节帧
        let src_pix = Item::new_pixmap(5, None, (2, 2), 0.0, 0.0, 1.0, 1.0);
        let src_text = Item::new_text("keep".to_string(), 20.0, 0.0, 16.0, [255; 4]);
        let bytes = encode_payload(&[src_pix, src_text], std::iter::empty()).unwrap();
        let decoded = decode_payload(&bytes).unwrap();

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        assert!(app.paste_external_items(&ctx, decoded, None));
        assert_eq!(
            app.session.scene.items.len(),
            1,
            "缺图片字节的 Pixmap 被丢弃"
        );
        assert!(matches!(
            app.session.scene.items[0].kind,
            ItemKind::Text { .. }
        ));

        // 只剩缺图 Pixmap 的载荷 → 返回 false（调用方回退既有系统剪贴板链路），不改场景
        let only_pix = Item::new_pixmap(5, None, (2, 2), 0.0, 0.0, 1.0, 1.0);
        let bytes = encode_payload(&[only_pix], std::iter::empty()).unwrap();
        let decoded = decode_payload(&bytes).unwrap();
        let before = app.session.scene.items.len();
        assert!(!app.paste_external_items(&ctx, decoded, None));
        assert_eq!(app.session.scene.items.len(), before);
    }
}
