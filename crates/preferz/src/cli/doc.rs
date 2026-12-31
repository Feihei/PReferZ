//! CLI 模式的文档句柄：headless [`Session`] + 当前 `.prz` 路径 + 内嵌图片字节
//! + 跨进程写锁状态。
//!
//! 与 GUI 的分工：所有领域变更走 `session.push(Command)`（与 UI 同一条 undo 通道），
//! 持久化复用 `preferz-fileio`，CLI 自身只持有"当前文件是谁"这层薄状态。
//! RPC 协议（JSONL dispatch / MCP）经由 [`RpcDoc`] 抽象下沉在 preferz-core，
//! 本类型只是它的 headless 实现。
//!
//! 写锁（ADR-0009 / T5）：打开文档时取排他锁并持有到 `reset` / 打开其他文档 /
//! 进程退出（Drop 自动释放）；被另一进程持有时本会话进入只读态——读命令照常，
//! 保存（写回当前文档 / 另存为到被占路径）返回 `code = document_busy` 的结构化
//! 错误，不退化覆盖。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use preferz_core::rpc::{RpcDoc, RpcError, RpcImage, ScreenshotReply};
use preferz_core::spaces::CanvasVector;
use preferz_core::{Session, ViewportState};
use preferz_fileio::{PrzFile, ViewportMeta};

use crate::preferz_app::{
    acquire_lock_state, disk_changed_since, document_busy_error, document_changed_error, DiskSig,
    DocLockState,
};

pub(crate) struct CliDoc {
    /// 领域会话：场景 + 视口 + undo 栈（preferz-core L1）。
    pub session: Session,
    /// `copy` / `paste` 的进程内画布元素剪贴板缓冲：跨 `open` / `new` 保留，不写入 `.prz`。
    clipboard_items: Vec<preferz_core::item::Item>,
    /// 内嵌图片字节（texture_id → bytes），打开时从 sqlar 读出，保存时原样回写。
    /// CLI 当前不支持导入图片，但必须在 round-trip 中保住既有图片。
    images: HashMap<String, Vec<u8>>,
    /// 当前文件路径（保存成功后更新）。
    path: Option<PathBuf>,
    /// 当前文档的跨进程写锁状态（ADR-0009 / T5）；`Writable` 持句柄到切文档。
    doc_lock: DocLockState,
    /// 打开 / 上次保存时的磁盘签名基线（ADR-0009 / T6 保存前兜底校验）。
    doc_disk_sig: Option<DiskSig>,
}

impl Default for CliDoc {
    fn default() -> Self {
        Self::new()
    }
}

impl CliDoc {
    pub(crate) fn new() -> Self {
        Self {
            session: Session::new(),
            clipboard_items: Vec::new(),
            images: HashMap::new(),
            path: None,
            doc_lock: DocLockState::NoDocument,
            doc_disk_sig: None,
        }
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 重置为空白文档（等价于 GUI 的"新建画布"，undo 历史一并清空，释放写锁）。
    pub(crate) fn reset(&mut self) {
        self.session = Session::new();
        self.images.clear();
        self.path = None;
        self.doc_lock = DocLockState::NoDocument;
        self.doc_disk_sig = None;
    }

    /// 打开 `.prz`：加载场景、图片字节与视口状态；替换当前会话并尝试取得写锁。
    pub(crate) fn open(&mut self, path: &Path) -> Result<usize, RpcError> {
        // 加载一律走只读连接（ADR-0009 / T4）：打开动作本身无写副作用；
        // 旧档缺列时才由 open_read_only 回退普通 open 补列。
        let prz = PrzFile::open_read_only(path)
            .map_err(|e| RpcError::new(format!("open failed: {e}")))?;
        let (mut scene, images, meta) = prz
            .load_scene()
            .map_err(|e| RpcError::new(format!("load failed: {e}")))?;
        scene.cleanup_orphan_containers();

        // 视口元数据防御性还原（与 GUI finish_load 同策略）。
        let mut viewport = ViewportState::default();
        viewport.pan = CanvasVector::new(meta.pan_x, meta.pan_y);
        if meta.zoom.is_finite() && meta.zoom > 0.0 {
            viewport.zoom = meta.zoom;
        }

        let count = scene.items.len();
        self.session = Session::with_loaded(scene, viewport);
        self.images = images;
        self.path = Some(path.to_path_buf());
        // 记录打开完成时的磁盘签名基线（ADR-0009 / T6）
        self.doc_disk_sig = DiskSig::of(path);

        // 写锁仲裁（ADR-0009 / T5）：先释放旧文档锁，再为新文档试排他锁。
        // 被另一进程持有时进入只读态：读命令照常，save 返回结构化 busy。
        self.doc_lock = DocLockState::NoDocument;
        self.doc_lock = acquire_lock_state(path);
        if let DocLockState::ReadOnly { holder } = &self.doc_lock {
            log::warn!(
                "文档写锁被另一进程持有，headless 以只读模式打开: {} ({})",
                path.display(),
                match holder {
                    Some(h) => h.to_string(),
                    None => "holder unknown".to_string(),
                }
            );
        }
        Ok(count)
    }

    /// 保存。
    /// - `target == None`：存回当前文件（从未保存过则报错，要求显式路径）；
    /// - `target == Some(p)` 且与当前路径不同：在该路径新建/接管 `.prz`（另存为）。
    ///
    /// 写锁被占（同一文档只读态 / 另存为目标被占）时返回结构化 busy 错误
    /// （`code = document_busy`），不写入磁盘。返回实际保存路径。
    pub(crate) fn save(&mut self, target: Option<&Path>) -> Result<PathBuf, RpcError> {
        let target_path = match target {
            Some(p) => p.to_path_buf(),
            None => self
                .path
                .clone()
                .ok_or_else(|| RpcError::new("no current file; pass a path to save"))?,
        };
        let same_doc = self.path.as_deref() == Some(target_path.as_path());

        // 写锁仲裁（ADR-0009 / T5）：
        // - 写回当前文档：只读态（写锁被另一进程持有）→ busy，不退化覆盖；
        // - 另存为/新文档：先取目标路径排他锁，被占同样 busy（不创建/不覆盖）；
        // - 锁文件不可用的降级态按旧行为直接写（同 GUI 保存路径）。
        if same_doc {
            if let DocLockState::ReadOnly { holder } = &self.doc_lock {
                return Err(document_busy_error(&target_path, *holder));
            }
            // 保存前兜底校验（ADR-0009 / T6）：打开后磁盘被外部改写则拒绝覆盖
            if disk_changed_since(self.doc_disk_sig.as_ref(), &target_path) {
                return Err(document_changed_error(&target_path));
            }
        }
        let holds_target_lock = matches!(
            &self.doc_lock,
            DocLockState::Writable(lock) if lock.doc_path() == target_path.as_path()
        );
        let degraded = same_doc && matches!(&self.doc_lock, DocLockState::Unavailable);
        let mut new_lock = None;
        if !holds_target_lock && !degraded {
            let state = acquire_lock_state(&target_path);
            if let DocLockState::ReadOnly { holder } = &state {
                return Err(document_busy_error(&target_path, *holder));
            }
            new_lock = Some(state);
        }

        // 每次保存重开连接（同 GUI 后台保存）：文件已存在则接管，否则新建初始化 schema。
        let mut prz = if target_path.exists() {
            PrzFile::open(&target_path).map_err(|e| RpcError::new(format!("open failed: {e}")))?
        } else {
            PrzFile::create(&target_path)
                .map_err(|e| RpcError::new(format!("create failed: {e}")))?
        };
        let viewport = &self.session.viewport;
        let meta = ViewportMeta {
            pan_x: viewport.pan.x,
            pan_y: viewport.pan.y,
            zoom: viewport.zoom,
        };
        prz.save_scene(&self.session.scene, &self.images, meta)
            .map_err(|e| RpcError::new(format!("save failed: {e}")))?;

        // 落盘成功后才切换写锁与当前路径（失败时候选锁释放，旧状态不变）。
        if let Some(state) = new_lock {
            self.doc_lock = state;
        }
        self.path = Some(target_path.clone());
        // 基线推进到刚写入的文件（T6 兜底校验）
        self.doc_disk_sig = DiskSig::of(&target_path);
        Ok(target_path)
    }

    /// 分配一个不与现有元素 / 资产键冲突的图片 texture_id。
    fn next_image_texture_id(&self) -> u64 {
        let mut next = 1u64;
        for it in &self.session.scene.items {
            if let preferz_core::ItemKind::Pixmap { texture_id, .. } = &it.kind {
                next = next.max(texture_id.saturating_add(1));
            }
        }
        for key in self.images.keys() {
            if let Ok(v) = key.parse::<u64>() {
                next = next.max(v.saturating_add(1));
            }
        }
        next
    }
}

impl RpcDoc for CliDoc {
    fn session(&mut self) -> &mut Session {
        &mut self.session
    }

    fn path(&self) -> Option<&Path> {
        CliDoc::path(self)
    }

    fn reset(&mut self) {
        CliDoc::reset(self)
    }

    /// 同步读取 + 解码图片字节：字节进 `images`（保存时写 sqlar），
    /// 尺寸从解码结果取。headless 无纹理上传，texture_id 仅作资产键。
    fn load_image(&mut self, path: &Path) -> Result<RpcImage, RpcError> {
        let raw =
            std::fs::read(path).map_err(|e| RpcError::new(format!("read image failed: {e}")))?;
        let (bytes, img) = crate::image_util::orient_and_reencode_for_storage(&raw)
            .map_err(|e| RpcError::new(format!("decode failed: {e}")))?;
        let (width, height) = (img.width(), img.height());
        let texture_id = self.next_image_texture_id();
        self.images.insert(texture_id.to_string(), bytes);
        Ok(RpcImage {
            texture_id,
            filename: Some(path.to_string_lossy().to_string()),
            width,
            height,
        })
    }

    fn open_path(&mut self, path: &Path) -> Result<usize, RpcError> {
        CliDoc::open(self, path)
    }

    fn save_path(&mut self, target: Option<&Path>) -> Result<PathBuf, RpcError> {
        CliDoc::save(self, target)
    }

    fn clipboard_items(&mut self) -> Result<Vec<preferz_core::item::Item>, RpcError> {
        Ok(self.clipboard_items.clone())
    }

    fn set_clipboard_items(
        &mut self,
        items: Vec<preferz_core::item::Item>,
    ) -> Result<(), RpcError> {
        self.clipboard_items = items;
        Ok(())
    }

    /// headless 无渲染器（无 egui Context / 无窗口），截图恒不可用——
    /// 与「无头导出不在 CLI 范围」同一约束，结构化报错给 LLM 明确指引。
    fn capture_screenshot(&mut self, _max_width: Option<u32>) -> Result<ScreenshotReply, RpcError> {
        Err(RpcError::new(
            "screenshot requires a running GUI instance (headless mode has no renderer); \
             open the PReferZ GUI first and call again through the proxy bridge",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use preferz_core::rpc::{dispatch, ERR_DOCUMENT_BUSY, ERR_DOCUMENT_CHANGED};
    use preferz_core::Scene;
    use preferz_fileio::DocLock;
    use serde_json::json;

    fn tmp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pz_cli_lock_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 用 headless dispatch 造一份含 1 个矩形的 `.prz`，进程内落盘后释放锁。
    fn seed_prz(path: &Path) {
        let mut seed = CliDoc::new();
        let r = dispatch(
            &mut seed,
            &json!({"cmd": "add", "kind": "shape", "shape": "rectangle", "x": 0, "y": 0, "w": 10, "h": 10}),
        );
        assert_eq!(r["ok"], true, "{r}");
        let r = dispatch(
            &mut seed,
            &json!({"cmd": "save", "path": path.to_string_lossy()}),
        );
        assert_eq!(r["ok"], true, "{r}");
    }

    fn open(doc: &mut CliDoc, path: &Path) -> serde_json::Value {
        dispatch(doc, &json!({"cmd": "open", "path": path.to_string_lossy()}))
    }

    /// 先开者持写锁；后开者只读（读命令照常、save 返回结构化 busy）；
    /// 写者释放后重开可升级为可写。
    #[test]
    fn second_headless_reader_is_readonly_and_save_is_busy() {
        let dir = tmp_dir("busy");
        let doc_path = dir.join("board.prz");
        seed_prz(&doc_path);

        // 窗口 A：先开 → 持排他写锁
        let mut a = CliDoc::new();
        let r = open(&mut a, &doc_path);
        assert_eq!(r["ok"], true, "{r}");
        assert!(
            matches!(a.doc_lock, DocLockState::Writable(_)),
            "先开者应持排他写锁"
        );

        // 窗口 B：后开 → 只读态，加载内容正常
        let mut b = CliDoc::new();
        let r = open(&mut b, &doc_path);
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["items"], 1);
        assert!(matches!(b.doc_lock, DocLockState::ReadOnly { .. }));

        // 只读命令照常可用
        let list = dispatch(&mut b, &json!({"cmd": "list"}));
        assert_eq!(list["ok"], true, "{list}");
        assert_eq!(list["items"].as_array().unwrap().len(), 1);
        let stats = dispatch(&mut b, &json!({"cmd": "stats"}));
        assert_eq!(stats["ok"], true, "{stats}");

        // 只读窗口保存当前文档 → 结构化 busy，且磁盘内容不变
        let before = std::fs::read(&doc_path).unwrap();
        let r = dispatch(&mut b, &json!({"cmd": "save"}));
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["code"], ERR_DOCUMENT_BUSY, "{r}");
        assert_eq!(std::fs::read(&doc_path).unwrap(), before);

        // 写者释放锁后，只读窗口重开（重载 + 重新取锁）→ 升级可写并保存成功
        drop(a);
        let r = open(&mut b, &doc_path);
        assert_eq!(r["ok"], true, "{r}");
        assert!(
            matches!(b.doc_lock, DocLockState::Writable(_)),
            "写者释放后重开应升级为可写"
        );
        let r = dispatch(&mut b, &json!({"cmd": "save"}));
        assert_eq!(r["ok"], true, "{r}");

        drop(b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 只读窗口另存为：目标被占 → busy 且不覆盖；换新路径 → 成功并切锁。
    #[test]
    fn save_as_respects_target_lock_and_switches_lock() {
        let dir = tmp_dir("saveas");
        let doc_a = dir.join("a.prz");
        let doc_b = dir.join("b.prz");
        let doc_c = dir.join("c.prz");
        seed_prz(&doc_a);
        seed_prz(&doc_b);

        let mut owner_a = CliDoc::new();
        assert_eq!(open(&mut owner_a, &doc_a)["ok"], true);
        // 另一个持有者占住 b（模拟另一窗口/进程）
        let b_lock = DocLock::try_acquire_exclusive(&doc_b).expect("b 写锁应可取得");

        let mut reader = CliDoc::new();
        assert_eq!(open(&mut reader, &doc_a)["ok"], true);
        assert!(matches!(reader.doc_lock, DocLockState::ReadOnly { .. }));

        // 另存为到被占的 b → 结构化 busy，b 的字节不变，只读态保持
        let before_b = std::fs::read(&doc_b).unwrap();
        let r = dispatch(
            &mut reader,
            &json!({"cmd": "save", "path": doc_b.to_string_lossy()}),
        );
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["code"], ERR_DOCUMENT_BUSY, "{r}");
        assert_eq!(std::fs::read(&doc_b).unwrap(), before_b);
        assert!(matches!(reader.doc_lock, DocLockState::ReadOnly { .. }));
        assert_eq!(reader.path(), Some(doc_a.as_path()));

        // 另存为到新路径 c → 成功，写锁切到 c，可继续保存
        let r = dispatch(
            &mut reader,
            &json!({"cmd": "save", "path": doc_c.to_string_lossy()}),
        );
        assert_eq!(r["ok"], true, "{r}");
        assert!(doc_c.exists());
        assert!(
            matches!(&reader.doc_lock, DocLockState::Writable(lock) if lock.doc_path() == doc_c.as_path()),
            "另存为成功后应持新路径写锁"
        );
        let r = dispatch(&mut reader, &json!({"cmd": "save"}));
        assert_eq!(r["ok"], true, "{r}");

        drop(reader);
        drop(b_lock);
        drop(owner_a);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `new` 释放当前文档写锁，其他窗口随后可取得。
    #[test]
    fn reset_releases_write_lock() {
        let dir = tmp_dir("reset");
        let doc_path = dir.join("board.prz");
        seed_prz(&doc_path);

        let mut a = CliDoc::new();
        assert_eq!(open(&mut a, &doc_path)["ok"], true);
        let mut b = CliDoc::new();
        assert_eq!(open(&mut b, &doc_path)["ok"], true);
        assert!(matches!(b.doc_lock, DocLockState::ReadOnly { .. }));

        let r = dispatch(&mut a, &json!({"cmd": "new"}));
        assert_eq!(r["ok"], true, "{r}");
        assert!(matches!(a.doc_lock, DocLockState::NoDocument));
        assert_eq!(a.path(), None);

        let mut c = CliDoc::new();
        assert_eq!(open(&mut c, &doc_path)["ok"], true);
        assert!(
            matches!(c.doc_lock, DocLockState::Writable(_)),
            "new 释放写锁后其他窗口应可写"
        );

        drop(c);
        drop(b);
        drop(a);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 打开后磁盘被外部改写：写回当前文档返回结构化 `document_changed`
    /// （不覆盖外部修改）；另存为新路径 / 重新 open 后恢复正常（ADR-0009 / T6）。
    #[test]
    fn save_after_external_change_requires_reopen_or_save_as() {
        let dir = tmp_dir("changed");
        let doc_path = dir.join("board.prz");
        let doc_new = dir.join("copy.prz");
        seed_prz(&doc_path);

        let mut doc = CliDoc::new();
        let r = open(&mut doc, &doc_path);
        assert_eq!(r["ok"], true, "{r}");
        // 模拟外部修改（绕过边车锁直接重写文件，如 git checkout / 云同步）
        {
            let mut prz = PrzFile::open(&doc_path).unwrap();
            prz.save_scene(
                &Scene::new(),
                &HashMap::new(),
                ViewportMeta {
                    pan_x: 5.0,
                    pan_y: 5.0,
                    zoom: 1.5,
                },
            )
            .unwrap();
        }
        assert_ne!(DiskSig::of(&doc_path), doc.doc_disk_sig);

        let before = std::fs::read(&doc_path).unwrap();
        let r = dispatch(&mut doc, &json!({"cmd": "save"}));
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["code"], ERR_DOCUMENT_CHANGED, "{r}");
        assert_eq!(
            std::fs::read(&doc_path).unwrap(),
            before,
            "命中兜底校验不得改写磁盘"
        );

        // 另存为到新路径允许（保留本地版本），基线切到新文件后可正常保存
        let r = dispatch(
            &mut doc,
            &json!({"cmd": "save", "path": doc_new.to_string_lossy()}),
        );
        assert_eq!(r["ok"], true, "{r}");
        let r = dispatch(&mut doc, &json!({"cmd": "save"}));
        assert_eq!(r["ok"], true, "{r}");

        // 另一个会话重新打开原文件（载入最新内容）后可以正常保存
        let mut fresh = CliDoc::new();
        assert_eq!(open(&mut fresh, &doc_path)["ok"], true);
        let r = dispatch(&mut fresh, &json!({"cmd": "save"}));
        assert_eq!(r["ok"], true, "{r}");

        drop(fresh);
        drop(doc);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
