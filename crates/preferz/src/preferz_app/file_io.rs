//! file_io — 从 preferz_app 拆出的方法段（架构整固 Step 3c）。方法体逐字搬迁。
//! `use super::*;` 取 mod.rs 的模块级词汇与私有项（子模块可访问父模块私有）。
use super::*;

/// 路径的扩展名是否已经是 `ext`（ASCII 大小写不敏感）。
///
/// macOS / Windows 的文件系统本身不区分大小写：`Board.PRZ` 已经是一个合法的
/// prz 文件。用 `!= Some(ext)` 精确比较会把它「修正」成 `Board.prz`（Linux 上
/// 还会因此找不到原文件），或者反过来说，让大小写不同的路径绕过「补后缀」逻辑。
fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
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

        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [outcome.width as usize, outcome.height as usize],
            &outcome.rgba,
        );
        let texture_handle = ctx.load_texture(
            format!("img_{}", texture_id),
            color_image,
            Default::default(),
        );
        self.texture_cache.insert(texture_id, texture_handle);
        // 缓存原始字节，保存时写入 sqlar
        self.image_data_cache
            .insert(texture_id, outcome.bytes.clone());
        // 缓存 RGBA 像素（懒生成灰度纹理 + 颜色采样用）
        self.rgba_pixel_cache
            .insert(texture_id, outcome.rgba.clone());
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

    /// 加载结果的公共收尾（plan #25 从 finish_load 抽出）：为场景里的
    /// Pixmap 重新分配 texture_id、按 sqlar 图片字节解码上传纹理并填充
    /// 四张缓存（color/bytes/rgba/size）。文件打开（finish_load）与内嵌
    /// 帮助文档（load_embedded_help）共用；解码失败的条目留日志跳过。
    pub(crate) fn install_loaded_assets(
        &mut self,
        ctx: &egui::Context,
        scene: &mut Scene,
        images: &HashMap<String, Vec<u8>>,
    ) {
        let mut id_remap: HashMap<u64, u64> = HashMap::new();
        for item in &mut scene.items {
            if let ItemKind::Pixmap { texture_id, .. } = &mut item.kind {
                let old_id = *texture_id;
                let new_id = self.next_texture_id;
                self.next_texture_id += 1;
                id_remap.insert(old_id, new_id);

                let bytes = images.get(&old_id.to_string());
                if let Some(bytes) = bytes {
                    // 解码字节上传纹理
                    match image::load_from_memory(bytes) {
                        Ok(img) => {
                            let (w, h) = img.dimensions();
                            let rgba = img.to_rgba8().into_vec();
                            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                &rgba,
                            );
                            let handle = ctx.load_texture(
                                format!("img_{}", new_id),
                                color_image,
                                Default::default(),
                            );
                            self.texture_cache.insert(new_id, handle);
                            self.image_data_cache.insert(new_id, bytes.clone());
                            self.rgba_pixel_cache.insert(new_id, rgba);
                            self.rgba_size_cache.insert(new_id, (w, h));
                        }
                        Err(e) => {
                            log::error!("解码图片 texture_id={} 失败: {}", old_id, e);
                        }
                    }
                }
                *texture_id = new_id;
            }
        }
    }

    /// 后台加载完成：重scene + 上传纹理 + 重新映射 texture_id（由 BackgroundOps::poll 调用）
    pub(crate) fn finish_load(&mut self, ctx: &egui::Context, outcome: LoadOutcome) {
        match outcome.result {
            Ok((mut scene, images, viewport_meta)) => {
                // 清空当前状态（纹理/字节缓存/undo 栈）
                self.texture_cache.clear();
                self.grayscale_texture_cache.clear();
                self.image_data_cache.clear();
                self.rgba_pixel_cache.clear();
                self.rgba_size_cache.clear();
                self.session.clear_history();

                // Pixmap 重分配 texture_id + 解码上传纹理（与内嵌帮助文档共用）
                self.install_loaded_assets(ctx, &mut scene, &images);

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
        self.texture_cache.clear();
        self.grayscale_texture_cache.clear();
        self.image_data_cache.clear();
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

    /// Ctrl+V 与右键菜单「粘贴」的统一入口：应用内缓冲优先，空则回退
    /// 系统剪贴板图片（避免菜单粘贴绕过复制元素后的内部缓冲）。
    pub(crate) fn paste_at_pointer(&mut self, ctx: &egui::Context) {
        let mouse = ctx.input(|i| i.pointer.latest_pos());
        if !self.paste_internal(mouse) {
            self.paste_from_clipboard(ctx);
        }
    }

    /// 从剪贴板粘贴图片到画布（spec §2.1 剪贴板粘贴）。
    /// UI 线程：读剪贴板（毫秒级，arboard 同步访问）。
    /// 后台线程：PNG 编码（几十~几百毫秒，大图会卡 UI）。
    /// 通过 bg_ops.import_rx 复用 finish_import 完成纹理上传 + item 创建。
    ///
    /// plan #8：**先检文本**——Excel/表格软件复制单元格时剪贴板同时带位图和
    /// 文本，若图片优先会把数据表截成位图。文本解析为 2 列数值（TSV/CSV）→
    /// 暂存 `pending_chart` 并弹「柱状/折线/取消」选择浮层；非 2 列数值文本
    /// 继续走图片路径（`get_image` 失败 → 既有「剪贴板无图片」提示，与改动
    /// 前粘贴纯文本行为一致）。
    pub(crate) fn paste_from_clipboard(&mut self, ctx: &egui::Context) {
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

        // 后台线程：PNG 编码（避免大图卡 UI）
        let tx = self
            .bg_ops
            .begin_import(t(self.lang, T::FlashPasteImage).to_string());
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let outcome = (|| {
                let expected = (w as usize) * (h as usize) * 4;
                if rgba.len() != expected {
                    return ImportOutcome {
                        path: PathBuf::from("clipboard.png"),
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
                let mut png_bytes: Vec<u8> = Vec::new();
                let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
                match image::ImageEncoder::write_image(
                    encoder,
                    &rgba,
                    w,
                    h,
                    image::ExtendedColorType::Rgba8,
                ) {
                    Ok(()) => ImportOutcome {
                        path: PathBuf::from("clipboard.png"),
                        bytes: png_bytes,
                        width: w,
                        height: h,
                        rgba,
                        error: None,
                    },
                    Err(e) => ImportOutcome {
                        path: PathBuf::from("clipboard.png"),
                        bytes: Vec::new(),
                        width: 0,
                        height: 0,
                        rgba: Vec::new(),
                        error: Some(format!("PNG 编码失败: {}", e)),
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
    fn start_save_common(&mut self, ctx: &egui::Context, path: PathBuf, msg: String) {
        // 收集 image_data_cache（key 转字符串以匹sqlar name
        let mut images: HashMap<String, Vec<u8>> = HashMap::new();
        for item in &self.session.scene.items {
            if let ItemKind::Pixmap { texture_id, .. } = &item.kind {
                if let Some(bytes) = self.image_data_cache.get(texture_id) {
                    images.insert(texture_id.to_string(), bytes.clone());
                }
            }
        }
        let viewport = ViewportMeta {
            pan_x: self.session.viewport.pan.x,
            pan_y: self.session.viewport.pan.y,
            zoom: self.session.viewport.zoom,
        };
        self.bg_ops
            .start_save_msg(ctx, path, self.session.scene.clone(), images, viewport, msg);
    }

    /// 启动后台导出（spec §2.3 导出）。
    /// 收集所有 Pixmap 的 RGBA + item 快照，后台线程逐像素合成 + 编码。
    /// 文本便签在导出中渲染为纯色矩形（MVP 简化，不渲染 glyph）。
    pub(crate) fn start_export(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        format: ExportFormat,
        selection_only: bool,
    ) {
        if self.session.scene.items.is_empty() {
            self.flash(t(self.lang, T::FlashCanvasEmptyNoExport).to_string());
            return;
        }

        // 按 selection_only 过滤 items（绑定文本随容器联动，见 expanded_export_ids）
        let items_snapshot: Vec<Item> = if selection_only {
            let sel = super::export_dialog::expanded_export_ids(&self.session.scene);
            self.session
                .scene
                .items
                .iter()
                .filter(|it| sel.contains(&it.id))
                .cloned()
                .collect()
        } else {
            self.session.scene.items.clone()
        };
        if items_snapshot.is_empty() {
            self.flash(t(self.lang, T::FlashNoSelectionToExport).to_string());
            return;
        }

        // 收集 Pixmap 的 RGBA 像素和尺寸（按 texture_id 索引；只收集将用到的）
        let mut pixmaps: Vec<(u64, Vec<u8>, u32, u32)> = Vec::new();
        for item in &items_snapshot {
            if let ItemKind::Pixmap { texture_id, .. } = &item.kind {
                if let (Some(rgba), Some(size)) = (
                    self.rgba_pixel_cache.get(texture_id),
                    self.rgba_size_cache.get(texture_id),
                ) {
                    pixmaps.push((*texture_id, rgba.clone(), size.0, size.1));
                }
            }
        }

        let (tx, rx) = mpsc::channel();
        self.bg_ops.export_rx = Some(rx);
        self.bg_ops.pending += 1;
        self.bg_ops.msg = Some(format!(
            "{}: {}",
            t(self.lang, T::FlashExportProgress),
            path.display()
        ));
        let ctx2 = ctx.clone();
        // 导出跟随当前主题（元素滤镜 + 不透明底色）
        let dark = self.theme.is_dark(ctx);
        let bg = self.theme.canvas_bg(ctx);
        std::thread::spawn(move || {
            let result = export_scene_to_file(&items_snapshot, &pixmaps, &path, format, dark, bg)
                .map(|_| String::new());
            let _ = tx.send(ExportOutcome { path, result });
            ctx2.request_repaint();
        });
    }

    /// 启动后台批量导出图片到目录（每个 Pixmap 一个 PNG 文件，原始分辨率）。
    /// `selection_only=true` 仅导出选中的 Pixmap。
    pub(crate) fn start_export_images_to_dir(
        &mut self,
        ctx: &egui::Context,
        dir: PathBuf,
        selection_only: bool,
    ) {
        // 过滤 Pixmap items
        let sel = &self.session.scene.selection;
        let pixmap_items: Vec<&Item> = self
            .session
            .scene
            .items
            .iter()
            .filter(|it| matches!(it.kind, ItemKind::Pixmap { .. }))
            .filter(|it| !selection_only || sel.contains(&it.id))
            .collect();

        if pixmap_items.is_empty() {
            self.flash(t(
                self.lang,
                if selection_only {
                    T::FlashNoSelectedImages
                } else {
                    T::FlashNoExportableImages
                },
            ));
            return;
        }

        // 收集 (filename, rgba, w, h)
        let mut entries: Vec<(String, Vec<u8>, u32, u32)> = Vec::new();
        let mut used_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut anon_index = 1usize;
        for item in &pixmap_items {
            if let ItemKind::Pixmap {
                texture_id,
                filename,
                ..
            } = &item.kind
            {
                let (Some(rgba), Some(size)) = (
                    self.rgba_pixel_cache.get(texture_id),
                    self.rgba_size_cache.get(texture_id),
                ) else {
                    continue;
                };

                // 文件名：优先 filename 的 stem，否则 image_N.png；确保目录内唯一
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
                let mut name = format!("{}.png", base);
                let mut n = 1;
                while used_names.contains(&name) {
                    name = format!("{}_{}.png", base, n);
                    n += 1;
                }
                used_names.insert(name.clone());
                entries.push((name, rgba.clone(), size.0, size.1));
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
            let result = export_pixmaps_to_dir(&entries, &dir).map(|_| {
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

    /// 弹出目录选择器，确定目录后启动批量图片导出。
    pub(crate) fn start_export_images_dialog(&mut self, ctx: &egui::Context, selection_only: bool) {
        let picked = rfd::FileDialog::new()
            .set_title("选择导出目录")
            .pick_folder();
        if let Some(dir) = picked {
            self.start_export_images_to_dir(ctx, dir, selection_only);
        }
    }

    pub(crate) fn start_export_dialog(
        &mut self,
        ctx: &egui::Context,
        format: ExportFormat,
        selection_only: bool,
    ) {
        let ext = format.extension();
        let default_name = if selection_only { "selection" } else { "scene" };
        let picked = rfd::FileDialog::new()
            .add_filter(format.display_name(), &[ext])
            .set_file_name(format!("{}.{}", default_name, ext))
            .save_file();
        if let Some(mut path) = picked {
            // 大小写不敏感比较：`scene.PNG` 不该被改写成 `scene.png`
            if !has_extension(&path, ext) {
                path.set_extension(ext);
            }
            self.start_export(ctx, path, format, selection_only);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::has_extension;
    use std::path::PathBuf;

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
}
