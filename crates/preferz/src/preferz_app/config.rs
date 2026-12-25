use super::*;
use std::path::PathBuf;

// ─────────────────────────── 最近文件 ───────────────────────────

/// 最近文件列表的持久化路径：`~/.preferz/recent.json`。
pub(crate) fn recent_files_path() -> Option<PathBuf> {
    Some(crate::paths::preferz_dir()?.join("recent.json"))
}

/// 用户配置的持久化路径：`~/.preferz/config.json`。
pub(crate) fn config_path() -> Option<PathBuf> {
    Some(crate::paths::preferz_dir()?.join("config.json"))
}

/// 自动保存默认开关（plan #5）。
fn default_autosave_enabled() -> bool {
    true
}

/// 自动保存默认间隔秒数（plan #5；设置面板以分钟档位选择，默认 1 分钟）。
fn default_autosave_interval() -> u32 {
    60
}

/// 自动保存间隔可选档位（分钟）：1 / 10 / 30 / 60 / 120。
pub(crate) const AUTOSAVE_INTERVAL_PRESETS_MIN: [u32; 5] = [1, 10, 30, 60, 120];

/// 自动保存间隔归一化到最近的档位（返回秒）。
///
/// 配置里仍以秒存储（兼容旧版 `config.json` 的 30 秒等值）；设置面板以
/// 固定分钟档位选择，加载时取最近档位，保证总有一个按钮高亮。
pub(crate) fn normalize_autosave_interval(secs: u32) -> u32 {
    let secs = secs.max(1);
    AUTOSAVE_INTERVAL_PRESETS_MIN
        .iter()
        .copied()
        .min_by_key(|m| (m * 60).abs_diff(secs))
        .unwrap_or(1)
        * 60
}

/// 内嵌 MCP 监听默认开（GUI 常驻监听，`preferz-cli --mcp` 代理到本窗口）。
fn default_mcp_listen() -> bool {
    true
}

/// 用户配置（语言 + 快捷键 + 主题；均带 `#[serde(default)]` 以便老配置兼容）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct UserConfig {
    #[serde(default)]
    pub(crate) lang: Lang,
    /// 旧版本遗留：不再消费（启动恒用 `Keymap::new()`，见 `PReferZApp::new`）。
    /// 保留字段是为了老配置文件能正常解析；序列化时写空表，避免把过期默认值
    /// 继续散播给未来的版本。
    #[serde(default)]
    pub(crate) keymap: KeymapMap,
    /// 主题模式（Light/Dark/Auto），缺省回退 `Dark`。
    #[serde(default)]
    pub(crate) theme: ThemeMode,
    /// 自动保存开关（plan #5），默认开。
    #[serde(default = "default_autosave_enabled")]
    pub(crate) autosave_enabled: bool,
    /// 自动保存 debounce 间隔秒数（plan #5），默认 60，最小 60（面板按分钟调）。
    #[serde(default = "default_autosave_interval")]
    pub(crate) autosave_interval: u32,
    /// 全局画框比例（w:h 整数比）。`None` = 自由（不锁定）。
    /// 新建画框拖拽时按此锁定比例；「跟随全局」的画框随全局变更联动。
    #[serde(default)]
    pub(crate) frame_ratio: Option<(u32, u32)>,
    /// 默认风格总开关（草绘/规整），缺省 `Sketch`（草绘，Excalidraw 出厂观感）。
    /// 只决定新建元素的默认 sloppiness 与字体档；详细语义见 `DefaultStylePreset`。
    #[serde(default)]
    pub(crate) default_style: DefaultStylePreset,
    /// 内嵌 MCP 监听开关（`~/.preferz/mcp-endpoint.json` 握手 + 本地 TCP），
    /// 默认开。关闭后 `preferz-cli --mcp` 将降级为 headless 单文档模式。
    #[serde(default = "default_mcp_listen")]
    pub(crate) mcp_listen: bool,
    /// 编辑画布自定义纯色底色（RGB）。`None`（默认）= 跟随明暗主题。
    /// 只作用于编辑画布视图；Present 与导出背景不受影响。
    #[serde(default)]
    pub(crate) canvas_bg_custom: Option<[u8; 3]>,
    /// 编辑画布透明棋盘格开关（默认关）。开启后画布底纹画棋盘格以看清透明 PNG 边缘。
    #[serde(default)]
    pub(crate) canvas_checkerboard: bool,
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            lang: Lang::default(),
            keymap: KeymapMap::default(),
            theme: ThemeMode::default(),
            autosave_enabled: default_autosave_enabled(),
            autosave_interval: default_autosave_interval(),
            frame_ratio: None,
            default_style: DefaultStylePreset::default(),
            mcp_listen: default_mcp_listen(),
            canvas_bg_custom: None,
            canvas_checkerboard: false,
        }
    }
}

/// 从 `~/.preferz/config.json` 加载配置。文件不存在或解析失败时返回默认值。
pub(crate) fn load_config() -> UserConfig {
    let path = match config_path() {
        Some(p) => p,
        None => return UserConfig::default(),
    };
    match std::fs::read_to_string(&path) {
        Ok(content) => serde_json::from_str::<UserConfig>(&content).unwrap_or_default(),
        Err(_) => UserConfig::default(),
    }
}

/// 保存配置到 `~/.preferz/config.json`。
pub(crate) fn save_config(cfg: &UserConfig) {
    let path = match config_path() {
        Some(p) => p,
        None => return,
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(path, json);
    }
}

/// 从 `~/.preferz/recent.json` 加载最近文件列表。
/// 文件不存在或解析失败时返回空列表。
pub(crate) fn load_recent_files() -> Vec<PathBuf> {
    let path = match recent_files_path() {
        Some(p) => p,
        None => return Vec::new(),
    };
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    #[derive(serde::Deserialize)]
    struct RecentFile {
        path: String,
    }
    #[derive(serde::Deserialize)]
    struct RecentFiles {
        files: Vec<RecentFile>,
    }
    match serde_json::from_str::<RecentFiles>(&content) {
        Ok(parsed) => parsed
            .files
            .into_iter()
            .map(|f| PathBuf::from(f.path))
            .filter(|p| p.exists())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// 保存最近文件列表到 `~/.preferz/recent.json`。
pub(crate) fn save_recent_files(files: &[PathBuf]) {
    let path = match recent_files_path() {
        Some(p) => p,
        None => return,
    };
    // 确保父目录存在
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    #[derive(serde::Serialize)]
    struct RecentFile {
        path: String,
    }
    #[derive(serde::Serialize)]
    struct RecentFiles {
        files: Vec<RecentFile>,
    }
    let recent = RecentFiles {
        files: files
            .iter()
            .map(|p| RecentFile {
                path: p.to_string_lossy().into_owned(),
            })
            .collect(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&recent) {
        let _ = std::fs::write(path, json);
    }
}

/// 把路径添加到最近文件列表头部，去重，限制最多 10 条。
pub(crate) fn add_recent_file(files: &mut Vec<PathBuf>, path: PathBuf) {
    files.retain(|p| p != &path);
    files.insert(0, path);
    if files.len() > 10 {
        files.truncate(10);
    }
    save_recent_files(files);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_bg_config_serde_defaults_and_roundtrip() {
        // 老配置无新字段 → 默认跟随主题 + 棋盘格关
        let old_json = r#"{"lang":"Zh"}"#;
        let cfg: UserConfig = serde_json::from_str(old_json).unwrap();
        assert_eq!(cfg.canvas_bg_custom, None);
        assert!(!cfg.canvas_checkerboard);

        let cfg2 = UserConfig {
            canvas_bg_custom: Some([128, 128, 128]),
            canvas_checkerboard: true,
            ..UserConfig::default()
        };
        let text = serde_json::to_string(&cfg2).unwrap();
        let back: UserConfig = serde_json::from_str(&text).unwrap();
        assert_eq!(back.canvas_bg_custom, Some([128, 128, 128]));
        assert!(back.canvas_checkerboard);
    }
}
