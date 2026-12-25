//! pixmap_convert — 图片格式操作：
//! 1. `Ctrl+Alt+C`「粘贴为」对话框（PNG / JPG / WebP 无损，仿 PowerPoint Paste Special）；
//! 2. 右键菜单批量转换选中 Pixmap 的存储格式（走 undo 栈：`ReplacePixmapBytes`
//!    直接替换共享 `ImageBytesStore` 中的字节，不改 `texture_id`/纹理/像素缓存）。
use super::*;
use preferz_core::Scene;

/// 替换某张图片的存储字节（可撤销）。
///
/// 图片字节不在 `Scene` 里，而在 app 的共享 `ImageBytesStore`；本命令持有该
/// 存储的 `Arc` 句柄，`redo`/`undo` 原地写回新/旧字节。像素缓存、GPU 纹理
/// 与 `texture_id` 均不变（显示不受影响），仅影响保存/导出与后续重载。
pub(crate) struct ReplacePixmapBytes {
    store: ImageBytesStore,
    texture_id: u64,
    old: Arc<Vec<u8>>,
    new: Arc<Vec<u8>>,
}

impl Command for ReplacePixmapBytes {
    fn redo(&mut self, _scene: &mut Scene) {
        self.store
            .lock()
            .unwrap()
            .insert(self.texture_id, Arc::clone(&self.new));
    }

    fn undo(&mut self, _scene: &mut Scene) {
        self.store
            .lock()
            .unwrap()
            .insert(self.texture_id, Arc::clone(&self.old));
    }

    fn memory_weight(&self) -> usize {
        // 保守计入新旧两份字节长度（即使其中一份仍被当前缓存共享，按上限估算预算）
        self.old.len() + self.new.len()
    }
}

impl PReferZApp {
    /// 渲染「粘贴为」小窗：点选格式立即从系统剪贴板读取并重编码粘贴。
    pub(crate) fn render_paste_as_dialog(&mut self, ctx: &egui::Context) {
        if !self.paste_as_open {
            return;
        }
        let lang = self.lang;
        let last = self.last_paste_format;
        let mut open = true;
        let mut chosen: Option<ExportFormat> = None;
        egui::Window::new(t(lang, T::PasteAsDialogTitle))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (format, key) in [
                        (ExportFormat::Png, T::ExportToPng),
                        (ExportFormat::Jpeg, T::ExportToJpg),
                        (ExportFormat::WebP, T::ExportToWebP),
                    ] {
                        if ui.selectable_label(last == format, t(lang, key)).clicked() {
                            chosen = Some(format);
                        }
                    }
                });
            });
        self.paste_as_open = open && chosen.is_none();
        if let Some(format) = chosen {
            self.last_paste_format = format;
            self.paste_from_clipboard_as(ctx, format);
        }
    }

    /// 选中项里的 Pixmap：`(texture_id, 当前存储字节)`（去重）。
    fn selected_pixmap_bytes(&self) -> Vec<(u64, Arc<Vec<u8>>)> {
        let mut out: Vec<(u64, Arc<Vec<u8>>)> = Vec::new();
        for id in &self.session.scene.selection {
            if let Some(Item {
                kind: ItemKind::Pixmap { texture_id, .. },
                ..
            }) = self.session.scene.get_item(id)
            {
                if out.iter().any(|(tid, _)| tid == texture_id) {
                    continue;
                }
                if let Some(bytes) = self.image_bytes(*texture_id) {
                    out.push((*texture_id, bytes));
                }
            }
        }
        out
    }

    /// 汇总给定 Pixmap item 的当前存储格式计数（按 `texture_id` 去重，副本不重复计；
    /// 顺序按首次出现排列）。格式读真实存储字节的 magic header，不读 `filename` 后缀。
    pub(crate) fn pixmap_format_counts(&self, ids: &[ItemId]) -> Vec<(String, usize)> {
        let mut pairs: Vec<(u64, String)> = Vec::new();
        for id in ids {
            if let Some(Item {
                kind: ItemKind::Pixmap { texture_id, .. },
                ..
            }) = self.session.scene.get_item(id)
            {
                if let Some(bytes) = self.image_bytes(*texture_id) {
                    pairs.push((*texture_id, storage_format_label(&bytes)));
                }
            }
        }
        count_format_labels(&pairs)
    }

    /// 批量转换选中 Pixmap 的存储格式（后台重编码，完成后一条 undo 命令入库）。
    pub(crate) fn start_convert_selected(&mut self, ctx: &egui::Context, format: ExportFormat) {
        if self.bg_ops.convert_in_progress() {
            self.flash(t(self.lang, T::FlashConvertInProgress).to_string());
            return;
        }
        let items = self.selected_pixmap_bytes();
        if items.is_empty() {
            self.flash(t(self.lang, T::FlashNoSelectedImages).to_string());
            return;
        }
        let msg = t(self.lang, T::FlashConverting).to_string();
        self.bg_ops.start_convert(ctx, items, format, msg);
    }

    /// 后台转换完成：对实际发生变化的图片按批打包成一条 undo 记录并标脏。
    pub(crate) fn finish_convert(&mut self, outcome: background_ops::ConvertOutcome) {
        let mut cmds: Vec<Box<dyn Command>> = Vec::new();
        let mut changed_ids: Vec<u64> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        for (id, res) in outcome.results {
            match res {
                Ok(Some(new_bytes)) => {
                    let Some(old) = self.image_bytes(id) else {
                        continue;
                    };
                    if old.as_ref() == new_bytes.as_ref() {
                        continue;
                    }
                    cmds.push(Box::new(ReplacePixmapBytes {
                        store: Arc::clone(&self.image_data_cache),
                        texture_id: id,
                        old,
                        new: new_bytes,
                    }));
                    changed_ids.push(id);
                }
                Ok(None) => {}
                Err(e) => {
                    log::warn!("格式转换失败 texture_id={}: {}", id, e);
                    errors.push(e);
                }
            }
        }
        let n = changed_ids.len();
        if n > 0 {
            let cmd: Box<dyn Command> = if cmds.len() == 1 {
                cmds.pop().expect("len == 1")
            } else {
                Box::new(MultiCommand::new(cmds))
            };
            self.push_cmd(cmd);
            for id in &changed_ids {
                self.dirty_images.insert(*id);
            }
            self.flash(fill(
                t(self.lang, T::FlashConvertedImages),
                &[n.to_string()],
            ));
        } else if !errors.is_empty() {
            self.flash(format!(
                "{}: {}",
                t(self.lang, T::FlashConvertFailed),
                errors.join("; ")
            ));
        } else {
            self.flash(t(self.lang, T::FlashNothingToConvert).to_string());
        }
    }

    /// undo/redo 可能把存储字节换回旧内容：把画布所有 Pixmap 标脏，保证下次
    /// 保存写出的字节与当前缓存一致。
    pub(crate) fn mark_all_pixmaps_dirty(&mut self) {
        let ids: Vec<u64> = self
            .session
            .scene
            .items
            .iter()
            .filter_map(|it| match it.kind {
                ItemKind::Pixmap { texture_id, .. } => Some(texture_id),
                _ => None,
            })
            .collect();
        for id in ids {
            self.dirty_images.insert(id);
        }
    }
}

/// 根据存储字节的真实编码格式返回短显示名（`PNG` / `JPG` / `WebP` / `GIF` …）。
pub(crate) fn storage_format_label(bytes: &[u8]) -> String {
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => "PNG".to_string(),
        Ok(image::ImageFormat::Jpeg) => "JPG".to_string(),
        Ok(image::ImageFormat::WebP) => "WebP".to_string(),
        Ok(image::ImageFormat::Gif) => "GIF".to_string(),
        Ok(image::ImageFormat::Bmp) => "BMP".to_string(),
        Ok(image::ImageFormat::Tiff) => "TIFF".to_string(),
        Ok(image::ImageFormat::Ico) => "ICO".to_string(),
        Ok(image::ImageFormat::Avif) => "AVIF".to_string(),
        Ok(other) => other
            .extensions_str()
            .first()
            .map(|ext| ext.to_ascii_uppercase())
            .unwrap_or_else(|| "?".to_string()),
        Err(_) => "?".to_string(),
    }
}

/// 对 `(texture_id, 格式标签)` 列表去重计数（保留首次出现的顺序）。
pub(crate) fn count_format_labels(pairs: &[(u64, String)]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    let mut seen: HashSet<u64> = HashSet::new();
    for (tid, label) in pairs {
        if !seen.insert(*tid) {
            continue;
        }
        if let Some(entry) = out.iter_mut().find(|(k, _)| k == label) {
            entry.1 += 1;
        } else {
            out.push((label.clone(), 1));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_format_label_reads_magic_bytes_not_filename() {
        let mut jpg_buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::new(2, 3))
            .write_to(&mut jpg_buf, image::ImageFormat::Jpeg)
            .unwrap();
        assert_eq!(storage_format_label(&encode_png(2, 3)), "PNG");
        assert_eq!(storage_format_label(jpg_buf.get_ref()), "JPG");
        assert_eq!(storage_format_label(&[1, 2, 3, 4]), "?");
    }

    #[test]
    fn count_format_labels_dedupes_texture_and_counts_mixed() {
        let pairs = vec![
            (10, "PNG".to_string()),
            (11, "JPG".to_string()),
            (10, "PNG".to_string()), // 同一 texture_id 副本，不重复计数
            (12, "PNG".to_string()),
            (13, "JPG".to_string()),
        ];
        assert_eq!(
            count_format_labels(&pairs),
            vec![("PNG".to_string(), 2), ("JPG".to_string(), 2)]
        );
        assert_eq!(
            count_format_labels(&[(1, "JPG".to_string()), (1, "JPG".to_string())]),
            vec![("JPG".to_string(), 1)]
        );
        assert!(count_format_labels(&[]).is_empty());
    }

    fn encode_png(w: u32, h: u32) -> Vec<u8> {
        super::encode_rgba_to_bytes(&vec![128u8; (w * h * 4) as usize], w, h, ExportFormat::Png)
            .expect("encode png")
    }

    #[test]
    fn replace_pixmap_bytes_redo_undo_swaps_store() {
        let store: ImageBytesStore = Arc::new(std::sync::Mutex::new(HashMap::new()));
        let old = Arc::new(vec![1u8, 2, 3]);
        let new = Arc::new(vec![9u8, 8]);
        store.lock().unwrap().insert(7, Arc::clone(&old));
        let mut cmd = ReplacePixmapBytes {
            store: Arc::clone(&store),
            texture_id: 7,
            old,
            new,
        };
        let mut scene = Scene::new();
        cmd.redo(&mut scene);
        assert_eq!(store.lock().unwrap()[&7].as_slice(), &[9, 8]);
        cmd.undo(&mut scene);
        assert_eq!(store.lock().unwrap()[&7].as_slice(), &[1, 2, 3]);
    }
}
