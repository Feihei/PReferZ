use super::*;
use eframe::egui;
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

/// 后台 .prz 加载结果（线UI 线程）
pub(crate) struct LoadOutcome {
    pub(crate) path: PathBuf,
    pub(crate) result: Result<preferz_fileio::LoadResult, String>,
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
            let outcome = match (std::fs::read(&path), image::open(&path)) {
                (Ok(bytes), Ok(img)) => {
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
                (Err(e), _) => ImportOutcome {
                    path,
                    bytes: Vec::new(),
                    width: 0,
                    height: 0,
                    rgba: Vec::new(),
                    error: Some(format!("读取失败: {}", e)),
                },
                (_, Err(e)) => ImportOutcome {
                    path,
                    bytes: Vec::new(),
                    width: 0,
                    height: 0,
                    rgba: Vec::new(),
                    error: Some(format!("解码失败: {}", e)),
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
            let outcome = LoadOutcome {
                path: path.clone(),
                result: result.map_err(|e| e.to_string()),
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
            let outcome = LoadOutcome {
                path: path.clone(),
                result: result.map_err(|e| e.to_string()),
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
        images: HashMap<String, Vec<u8>>,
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
                prz.save_scene(&scene, &images, viewport)
            })();
            let _ = tx.send(SaveOutcome {
                path: path.clone(),
                result: result.map_err(|e| e.to_string()),
            });
            ctx2.request_repaint();
        });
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
