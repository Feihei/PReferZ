use super::*;
use eframe::egui;
use image::GenericImageView;
use preferz_core::Scene;
use preferz_fileio::PrzFile;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

/// 后台图片导入解码结果（线UI 线程）
/// 线程负责读取文件字节 + 解码；UI 线程负责上传纹理 + 创建 item
pub(crate) struct ImportOutcome {
    pub(crate) path: PathBuf,
    /// 原始图片字节（写sqlar 用）
    pub(crate) bytes: Vec<u8>,
    /// 解码后的图片尺寸
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// RGBA 像素数据（上传纹理用
    pub(crate) rgba: Vec<u8>,
    /// 解码错误（若存在
    pub(crate) error: Option<String>,
}

/// 后台预先解码好的图片：texture_id 字符串 → (RGBA, w, h)。
pub(crate) type DecodedImages = HashMap<String, (Vec<u8>, u32, u32)>;

/// 后台 .prz 加载结果（线UI 线程）
pub(crate) struct LoadOutcome {
    pub(crate) path: PathBuf,
    pub(crate) result: Result<preferz_fileio::LoadResult, String>,
    /// 后台已解码的图片像素（打开/跟随重载在后台线程解码，UI 线程只需上传
    /// 纹理）；为空时 `install_loaded_assets` 回退到 UI 线程解码（MCP 同步路径）。
    pub(crate) decoded: DecodedImages,
}

/// 在后台线程预解码全部图片（失败的单张留空，由 UI 侧回退/记日志）。
fn decode_all(images: &HashMap<String, Vec<u8>>) -> DecodedImages {
    let mut out = DecodedImages::new();
    for (name, bytes) in images {
        if let Ok(img) = image::load_from_memory(bytes) {
            let (w, h) = (img.width(), img.height());
            out.insert(name.clone(), (img.to_rgba8().into_vec(), w, h));
        }
    }
    out
}

/// 后台保存结果（线UI 线程）
pub(crate) struct SaveOutcome {
    pub(crate) path: PathBuf,
    pub(crate) result: Result<(), String>,
}

/// 后台导出结果（线程 → UI 线程）。
pub(crate) struct ExportOutcome {
    pub(crate) path: PathBuf,
    pub(crate) result: Result<String, String>,
}

/// 后台批量格式转换结果（线程 → UI 线程）。每个条目：`Ok(None)` = 已是目标
/// 格式跳过；`Ok(Some(bytes))` = 新编码字节；`Err` = 单张失败。
pub(crate) type ConvertResult = Result<Option<std::sync::Arc<Vec<u8>>>, String>;

pub(crate) struct ConvertOutcome {
    pub(crate) results: Vec<(u64, ConvertResult)>,
}

/// 后台任务状态。`loading`/`saving` 为 true 时显示进度条。
#[derive(Default)]
pub(crate) struct BackgroundOps {
    /// 图片导入解码通道（同批多张导入共用一个通道，逐条回包）。
    pub(crate) import_rx: Option<Receiver<ImportOutcome>>,
    /// 导入通道发送端：同批导入的多个后台线程克隆它回包。若每次
    /// `start_import` 都新建通道并覆盖 `import_rx`，先启动的线程结果会被
    /// 丢弃（多选拖入只剩最后一张、进度条常驻）——所以一批只建一次。
    import_tx: Option<Sender<ImportOutcome>>,
    /// 尚未回包的导入任务数；归零时才关闭并清空通道。
    import_in_flight: usize,
    /// .prz 文件加载通道。
    pub(crate) load_rx: Option<Receiver<LoadOutcome>>,
    /// 只读窗口跟随同步的后台重载通道（ADR-0009 / T3）：不计入 `pending`
    /// 进度条——自动刷新是静默行为，不弹居中 spinner。
    pub(crate) sync_load_rx: Option<Receiver<LoadOutcome>>,
    /// 文件保存通道。
    pub(crate) save_rx: Option<Receiver<SaveOutcome>>,
    /// 场景导出通道。
    pub(crate) export_rx: Option<Receiver<ExportOutcome>>,
    /// 导出选区 → 剪贴板通道（后台光栅化，UI 线程收货后写 arboard）。
    pub(crate) clipboard_rx: Option<Receiver<ClipboardImageOutcome>>,
    /// 图片批量格式转换通道（后台重编码）。
    pub(crate) convert_rx: Option<Receiver<ConvertOutcome>>,
    /// 当前进行的后台任务数量（>0 时显示进度条）。
    pub(crate) pending: usize,
    /// 进度消息。
    pub(crate) msg: Option<String>,
}

impl BackgroundOps {
    /// 登记一个导入任务并返回发送端（同批任务复用同一个通道）。
    pub(crate) fn begin_import(&mut self, msg: String) -> Sender<ImportOutcome> {
        if self.import_tx.is_none() {
            let (tx, rx) = mpsc::channel();
            self.import_tx = Some(tx);
            self.import_rx = Some(rx);
        }
        self.import_in_flight += 1;
        self.pending += 1;
        self.msg = Some(msg);
        self.import_tx.clone().expect("import_tx 刚确保存在")
    }

    pub(crate) fn start_import(&mut self, ctx: &egui::Context, path: PathBuf, lang: Lang) {
        let msg = fill(
            t(lang, T::ProgressImportImage),
            &[path.display().to_string()],
        );
        let tx = self.begin_import(msg);
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let outcome = match std::fs::read(&path) {
                Ok(raw_bytes) => {
                    match crate::image_util::orient_and_reencode_for_storage(&raw_bytes) {
                        Ok((bytes, img)) => {
                            let (w, h) = img.dimensions();
                            let rgba = img.to_rgba8().into_vec();
                            ImportOutcome {
                                path,
                                bytes,
                                width: w,
                                height: h,
                                rgba,
                                error: None,
                            }
                        }
                        Err(msg) => ImportOutcome {
                            path,
                            bytes: Vec::new(),
                            width: 0,
                            height: 0,
                            rgba: Vec::new(),
                            error: Some(msg),
                        },
                    }
                }
                Err(e) => ImportOutcome {
                    path,
                    bytes: Vec::new(),
                    width: 0,
                    height: 0,
                    rgba: Vec::new(),
                    error: Some(format!("读取失败: {}", e)),
                },
            };
            let _ = tx.send(outcome);
            ctx2.request_repaint();
        });
    }

    pub(crate) fn start_load(&mut self, ctx: &egui::Context, path: PathBuf, lang: Lang) {
        // 显式打开/重载会取代在途的跟随同步重载（旧结果到达后按状态不匹配丢弃）
        self.sync_load_rx = None;
        let (tx, rx) = mpsc::channel();
        self.load_rx = Some(rx);
        self.pending += 1;
        self.msg = Some(fill(
            t(lang, T::ProgressOpenFile),
            &[path.display().to_string()],
        ));
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                // 加载阶段只读连接（ADR-0009 / T4）：避免旧档补列迁移拿写锁
                let prz = PrzFile::open_read_only(&path)?;
                prz.load_scene()
            })();
            let (result, decoded) = match result {
                Ok((scene, images, viewport)) => {
                    let decoded = decode_all(&images);
                    (Ok((scene, images, viewport)), decoded)
                }
                Err(e) => (Err(e), DecodedImages::new()),
            };
            let outcome = LoadOutcome {
                path: path.clone(),
                result: result.map_err(|e| e.to_string()),
                decoded,
            };
            let _ = tx.send(outcome);
            ctx2.request_repaint();
        });
    }

    /// 只读窗口跟随同步的后台重载（ADR-0009 / T3）：走与打开相同的
    /// `PrzFile::open → load_scene` 管线，但不占 `pending`/`msg`（不显示
    /// 居中进度条），结果由 `take_sync_load` 取出后走 `finish_sync_reload`。
    pub(crate) fn start_sync_reload(&mut self, ctx: &egui::Context, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.sync_load_rx = Some(rx);
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                // 加载阶段只读连接（ADR-0009 / T4）：避免旧档补列迁移拿写锁
                let prz = PrzFile::open_read_only(&path)?;
                prz.load_scene()
            })();
            let (result, decoded) = match result {
                Ok((scene, images, viewport)) => {
                    let decoded = decode_all(&images);
                    (Ok((scene, images, viewport)), decoded)
                }
                Err(e) => (Err(e), DecodedImages::new()),
            };
            let outcome = LoadOutcome {
                path: path.clone(),
                result: result.map_err(|e| e.to_string()),
                decoded,
            };
            let _ = tx.send(outcome);
            ctx2.request_repaint();
        });
    }

    /// 取出仅跟随同步重载的结果（不影响 `pending`/`msg`）。
    pub(crate) fn take_sync_load(&mut self) -> Option<LoadOutcome> {
        if let Some(rx) = &self.sync_load_rx {
            match rx.try_recv() {
                Ok(outcome) => {
                    self.sync_load_rx = None;
                    return Some(outcome);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    // 后台线程异常结束未回包：清通道，下一轮轮询重新触发
                    self.sync_load_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        None
    }

    /// 启动后台保存（plan #5 拆分：进度条文案由调用方给定——手动保存为
    /// 「保存文件: {path}」，自动保存为「自动保存: {path}」，其余流程相同）。
    pub(crate) fn start_save_msg(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        scene: Scene,
        images: HashMap<String, std::sync::Arc<Vec<u8>>>,
        viewport: ViewportMeta,
        msg: String,
    ) {
        let (tx, rx) = mpsc::channel();
        self.save_rx = Some(rx);
        self.pending += 1;
        self.msg = Some(msg);
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let mut prz = if path.exists() {
                    PrzFile::open(&path)?
                } else {
                    PrzFile::create(&path)?
                };
                prz.save_scene_shared(&scene, &images, viewport)
            })();
            let _ = tx.send(SaveOutcome {
                path: path.clone(),
                result: result.map_err(|e| e.to_string()),
            });
            ctx2.request_repaint();
        });
    }

    /// 是否有批量格式转换正在后台进行（`convert_rx` 非空即进行中）。
    pub(crate) fn convert_in_progress(&self) -> bool {
        self.convert_rx.is_some()
    }

    /// 启动后台批量格式转换（选中 Pixmap 的存储字节 → 目标格式）。
    /// 已是目标格式的图片直接跳过（不重复有损编码）。
    /// 上一轮转换未完成时拒绝重入并返回 `false`（否则覆盖 `convert_rx` 会丢弃
    /// 前一批结果，且 `pending` 多加的计数永远减不回来，进度条常驻）。
    pub(crate) fn start_convert(
        &mut self,
        ctx: &egui::Context,
        items: Vec<(u64, std::sync::Arc<Vec<u8>>)>,
        format: ExportFormat,
        msg: String,
    ) -> bool {
        if self.convert_in_progress() {
            log::warn!("忽略重复触发的格式转换：上一轮转换仍在进行");
            return false;
        }
        let (tx, rx) = mpsc::channel();
        self.convert_rx = Some(rx);
        self.pending += 1;
        self.msg = Some(msg);
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let target = match format {
                ExportFormat::Png => image::ImageFormat::Png,
                ExportFormat::Jpeg => image::ImageFormat::Jpeg,
                ExportFormat::WebP => image::ImageFormat::WebP,
            };
            let results = items
                .into_iter()
                .map(|(id, bytes)| {
                    let res = (|| -> ConvertResult {
                        if image::guess_format(&bytes).ok() == Some(target) {
                            return Ok(None);
                        }
                        let img = image::load_from_memory(&bytes)
                            .map_err(|e| format!("解码失败: {e}"))?;
                        let rgba = img.to_rgba8();
                        let (w, h) = (rgba.width(), rgba.height());
                        encode_rgba_to_bytes(rgba.as_raw(), w, h, format)
                            .map(|b| Some(std::sync::Arc::new(b)))
                    })();
                    (id, res)
                })
                .collect();
            let _ = tx.send(ConvertOutcome { results });
            ctx2.request_repaint();
        });
        true
    }

    /// 取出并处理已完成的导入结果（PReferZApp::poll_background 调用）
    pub(crate) fn take_import(&mut self) -> Option<ImportOutcome> {
        let rx = self.import_rx.as_ref()?;
        match rx.try_recv() {
            Ok(outcome) => {
                self.import_in_flight = self.import_in_flight.saturating_sub(1);
                self.finish_one_task();
                if self.import_in_flight == 0 {
                    self.import_rx = None;
                    self.import_tx = None;
                }
                Some(outcome)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                // 发送端全部消失（后台线程 panic 等）：收尾在途计数，
                // 避免进度条永远停在那里转圈。
                self.pending = self.pending.saturating_sub(self.import_in_flight.max(1));
                self.import_in_flight = 0;
                self.import_rx = None;
                self.import_tx = None;
                if self.pending == 0 {
                    self.msg = None;
                }
                None
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }

    /// 一个后台任务完成：递减 pending，全部完成时清掉进度文案。
    fn finish_one_task(&mut self) {
        self.pending = self.pending.saturating_sub(1);
        if self.pending == 0 {
            self.msg = None;
        }
    }

    /// 取出并处理已完成的加载结果（PReferZApp::poll_background 调用）
    pub(crate) fn take_load(&mut self) -> Option<LoadOutcome> {
        if let Some(rx) = &self.load_rx {
            if let Ok(outcome) = rx.try_recv() {
                self.pending = self.pending.saturating_sub(1);
                if self.pending == 0 {
                    self.msg = None;
                }
                self.load_rx = None;
                return Some(outcome);
            }
        }
        None
    }

    /// 取出并处理已完成的保存结果（由 PReferZApp::poll_background 调用）。
    pub(crate) fn take_save(&mut self) -> Option<SaveOutcome> {
        if let Some(rx) = &self.save_rx {
            if let Ok(outcome) = rx.try_recv() {
                self.pending = self.pending.saturating_sub(1);
                if self.pending == 0 {
                    self.msg = None;
                }
                self.save_rx = None;
                return Some(outcome);
            }
        }
        None
    }

    /// 取出并处理已完成的导出结果（由 PReferZApp::poll_background 调用）。
    pub(crate) fn take_export(&mut self) -> Option<ExportOutcome> {
        if let Some(rx) = &self.export_rx {
            if let Ok(outcome) = rx.try_recv() {
                self.pending = self.pending.saturating_sub(1);
                if self.pending == 0 {
                    self.msg = None;
                }
                self.export_rx = None;
                return Some(outcome);
            }
        }
        None
    }

    /// 取出并处理已完成的格式转换结果（由 PReferZApp::poll_background 调用）。
    pub(crate) fn take_convert(&mut self) -> Option<ConvertOutcome> {
        if let Some(rx) = &self.convert_rx {
            if let Ok(outcome) = rx.try_recv() {
                self.pending = self.pending.saturating_sub(1);
                if self.pending == 0 {
                    self.msg = None;
                }
                self.convert_rx = None;
                return Some(outcome);
            }
        }
        None
    }

    /// 取出导出选区 → 剪贴板的光栅化结果（由 PReferZApp::poll_background 调用）。
    pub(crate) fn take_clipboard(&mut self) -> Option<ClipboardImageOutcome> {
        if let Some(rx) = &self.clipboard_rx {
            if let Ok(outcome) = rx.try_recv() {
                self.pending = self.pending.saturating_sub(1);
                if self.pending == 0 {
                    self.msg = None;
                }
                self.clipboard_rx = None;
                return Some(outcome);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_convert_rejects_reentry_without_leaking_pending() {
        let mut ops = BackgroundOps::default();
        let png = std::sync::Arc::new(
            encode_rgba_to_bytes(&[255, 0, 0, 255], 1, 1, ExportFormat::Png).expect("encode png"),
        );

        // 第一轮正常受理；紧接的第二轮的请求不得覆盖前一轮通道或累加 pending。
        assert!(ops.start_convert(
            &egui::Context::default(),
            vec![(1, png.clone())],
            ExportFormat::WebP,
            "converting".to_string(),
        ));
        assert!(ops.convert_in_progress());
        assert_eq!(ops.pending, 1);

        assert!(!ops.start_convert(
            &egui::Context::default(),
            vec![(1, png)],
            ExportFormat::Jpeg,
            "converting 2".to_string(),
        ));
        assert_eq!(ops.pending, 1, "拒绝重入时 pending 计数不得增加");

        // 第一轮结果仍能完整收到并正常收尾归零。
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let outcome = loop {
            if let Some(o) = ops.take_convert() {
                break o;
            }
            assert!(std::time::Instant::now() < deadline, "后台转换超时未返回");
            std::thread::yield_now();
        };
        assert_eq!(outcome.results.len(), 1);
        assert!(outcome.results[0].1.as_ref().unwrap().is_some());
        assert_eq!(ops.pending, 0);
        assert!(!ops.convert_in_progress());
    }
}
