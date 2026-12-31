pub mod cli;
pub(crate) mod clipboard_items;
pub(crate) mod clipboard_token;
pub mod i18n;
pub(crate) mod image_util;
pub mod interaction;
pub mod keymap;
pub mod logging;
pub(crate) mod paths;
pub mod preferz_app;
pub(crate) mod scroll;
pub mod theme;
pub mod ui;
pub mod viewport;

pub use preferz_app::PReferZApp;
/// egui 中手写字体族的注册名。main.rs 注册字体时用此名，
/// render.rs / text_edit.rs 通过 `FontFamily::Name(HANDWRITING_FONT_FAMILY)` 引用。
pub const HANDWRITING_FONT_FAMILY: &str = "Handwriting851";

/// 构建应用字体定义：思源黑体（默认族）+ 851 手写体（独立族，缺字回落思源黑体）。
///
/// 与 main.rs 启动时注册到主 `egui::Context` 的定义一致；导出选区的离屏
/// `egui::Context`（栅格化 PNG / 生成 SVG 预览）需要同一份定义才能渲染文字。
/// 每次调用会重新解压内嵌字体（约 27MB），调用方应缓存结果。
pub fn app_font_definitions() -> egui::FontDefinitions {
    let mut font_definitions = egui::FontDefinitions::default();
    // 思源黑体（Source Han Sans CN）— OFL-1.1 许可，支持中英文且字形美观
    font_definitions.font_data.insert(
        "SourceHanSansCN".to_string(),
        egui::FontData::from_owned(load_font()).into(),
    );
    // Proportional 和 Monospace 都插入，保证任何字体族下中文都不回落到系统默认
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(families) = font_definitions.families.get_mut(&family) {
            families.insert(0, "SourceHanSansCN".to_string());
        }
    }

    // 851远星夜行手写体 — 免费商用（作者 Lakejason0 / 原作者 8:51:22 pm）
    // 仅注册为 FontFamily::Name，不插入 Proportional/Monospace 族——
    // 手写体只用于显式选择 Handwriting 的文字，不污染默认排版。
    font_definitions.font_data.insert(
        HANDWRITING_FONT_FAMILY.to_string(),
        egui::FontData::from_owned(load_handwriting_font()).into(),
    );
    // 手写族字体列表：子集缺字（生僻字/扩展区/颜文字符号）时回落思源黑体，
    // 避免渲染成豆腐块。egui 按列表顺序查字形。
    font_definitions.families.insert(
        egui::FontFamily::Name(HANDWRITING_FONT_FAMILY.into()),
        vec![
            HANDWRITING_FONT_FAMILY.to_string(),
            "SourceHanSansCN".to_string(),
        ],
    );
    font_definitions
}

/// 加载思源黑体。
///
/// 编译期由 build.rs 用 deflate 压缩（9.92MB → 约 6.7MB）后嵌入，运行时
/// inflate 还原。字形覆盖面与原始 TTF 完全一致，代价只是一点启动 CPU ——
/// 比子集化安全：子集化会把生僻字渲染成豆腐块。
/// `FONT_RAW_SIZE` 由 build.rs 注入，用于预分配缓冲。
fn load_font() -> Vec<u8> {
    use std::io::Read;
    const COMPRESSED: &[u8] = include_bytes!(concat!(
        env!("OUT_DIR"),
        "/SourceHanSansCN-Regular.ttf.zlib"
    ));
    let mut buf = Vec::with_capacity(
        env!("FONT_RAW_SIZE")
            .parse()
            .expect("FONT_RAW_SIZE 应为 usize"),
    );
    flate2::read::ZlibDecoder::new(COMPRESSED)
        .read_to_end(&mut buf)
        .expect("解压思源黑体失败");
    buf
}

/// 加载 851远星夜行手写体。
///
/// 编译期由 build.rs 用 deflate 压缩（28MB → 约 18-22MB）后嵌入，运行时
/// inflate 还原。`HANDWRITING_FONT_RAW_SIZE` 由 build.rs 注入。
fn load_handwriting_font() -> Vec<u8> {
    use std::io::Read;
    const COMPRESSED: &[u8] = include_bytes!(concat!(
        env!("OUT_DIR"),
        "/851LakeusNightWriting-Regular.ttf.zlib"
    ));
    let mut buf = Vec::with_capacity(
        env!("HANDWRITING_FONT_RAW_SIZE")
            .parse()
            .expect("HANDWRITING_FONT_RAW_SIZE 应为 usize"),
    );
    flate2::read::ZlibDecoder::new(COMPRESSED)
        .read_to_end(&mut buf)
        .expect("解压手写字体失败");
    buf
}

/// 加载内嵌帮助文档（plan #25）：`.prz` SQLite 原始字节，按界面语言选择版本。
///
/// build.rs 编译期 deflate 压缩 `assets/help.prz`（中文）与 `assets/help-en.prz`
/// （英文，同布局文本翻译）后嵌入，运行时 inflate 还原。供 `--help-doc` 帮助
/// 实例经 `PrzFile::from_bytes` 内存直载——帮助内容与二进制同版本，永远和当前
/// ItemKind schema 一致。`HELP_DOC_RAW_SIZE` / `HELP_DOC_EN_RAW_SIZE` 由
/// build.rs 注入，用于预分配缓冲。
pub fn help_doc_prz_bytes(lang: i18n::Lang) -> Vec<u8> {
    const COMPRESSED_ZH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/help.prz.zlib"));
    const COMPRESSED_EN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/help-en.prz.zlib"));
    let (compressed, raw_size) = match lang {
        i18n::Lang::Zh => (COMPRESSED_ZH, env!("HELP_DOC_RAW_SIZE")),
        i18n::Lang::En => (COMPRESSED_EN, env!("HELP_DOC_EN_RAW_SIZE")),
    };
    inflate_embedded(compressed, raw_size, "帮助文档")
}

/// 加载内嵌欢迎页示意稿（空场景启动画面）：`.prz` SQLite 原始字节，按界面
/// 语言选择版本。`assets/welcome.prz` 为中文版，`assets/welcome-en.prz` 为
/// 同布局英文版（仅文本翻译）；由 build.rs 编译期 deflate 后嵌入。
/// 与帮助文档一致走 `PrzFile::from_bytes` 内存直载，不进磁盘。
pub fn welcome_doc_prz_bytes(lang: i18n::Lang) -> Vec<u8> {
    const COMPRESSED_ZH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/welcome.prz.zlib"));
    const COMPRESSED_EN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/welcome-en.prz.zlib"));
    let (compressed, raw_size) = match lang {
        i18n::Lang::Zh => (COMPRESSED_ZH, env!("WELCOME_DOC_RAW_SIZE")),
        i18n::Lang::En => (COMPRESSED_EN, env!("WELCOME_DOC_EN_RAW_SIZE")),
    };
    inflate_embedded(compressed, raw_size, "欢迎页")
}

/// 解压 build.rs 嵌入的 deflate 资源；`raw_size` 来自 build.rs 注入的环境变量，
/// 用于一次性预分配缓冲。
fn inflate_embedded(compressed: &[u8], raw_size: &str, what: &str) -> Vec<u8> {
    use std::io::Read;
    let mut buf = Vec::with_capacity(raw_size.parse().expect("内嵌资源 RAW_SIZE 应为 usize"));
    flate2::read::ZlibDecoder::new(compressed)
        .read_to_end(&mut buf)
        .unwrap_or_else(|e| panic!("解压内嵌{what}失败：{e}"));
    buf
}
