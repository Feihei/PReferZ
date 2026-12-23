use super::*;
use std::path::Path;
use std::sync::Arc;

/// 颜色采样结果（spec §2.2 颜色采样）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ColorSample {
    pub(crate) r: u8,
    pub(crate) g: u8,
    pub(crate) b: u8,
    pub(crate) a: u8,
    pub(crate) screen_pos: egui::Pos2,
    pub(crate) px: u32,
    pub(crate) py: u32,
}

// ─────────────────────────── 导出 ───────────────────────────

/// 合成图（导出当前选择 / Ctrl+Shift+E 对话框）支持的光栅格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Png,
    Jpeg,
    /// 仅无损（`image` 0.25 的 `WebPEncoder` 不暴露有损参数；有损需引 libwebp）。
    WebP,
}

impl ExportFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Jpeg => "jpg",
            ExportFormat::WebP => "webp",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            ExportFormat::Png => "PNG",
            ExportFormat::Jpeg => "JPG",
            ExportFormat::WebP => "WebP",
        }
    }
}

/// 目录导出格式：三种重编码 + 「原格式」原样写出存储字节。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirExportFormat {
    Png,
    Jpeg,
    WebP,
    /// 按 `image_data_cache` 当前存储字节原样写出（不重编码）；推断不出
    /// 格式时回退 PNG 重编码。
    Original,
}

/// 目录导出的单个条目。`rgba` 供重编码格式使用；`original` 供原格式直写。
pub(crate) struct DirPixmapEntry {
    pub(crate) name: String,
    pub(crate) rgba: Option<(Vec<u8>, u32, u32)>,
    pub(crate) original: Option<Arc<Vec<u8>>>,
}

/// RGBA8 → 目标格式字节。JPEG 不支持 alpha：透明像素按白底合成后丢弃 alpha。
pub(crate) fn encode_rgba_to_bytes(
    rgba: &[u8],
    w: u32,
    h: u32,
    format: ExportFormat,
) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    match format {
        ExportFormat::Png => {
            let encoder = image::codecs::png::PngEncoder::new(&mut out);
            image::ImageEncoder::write_image(encoder, rgba, w, h, image::ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
        }
        ExportFormat::Jpeg => {
            let mut rgb: Vec<u8> = Vec::with_capacity((w as usize) * (h as usize) * 3);
            for px in rgba.as_chunks::<4>().0 {
                let a = px[3] as u32;
                let inv = 255 - a;
                let blend = |c: u8| -> u8 { ((c as u32 * a + 255 * inv) / 255) as u8 };
                rgb.extend_from_slice(&[blend(px[0]), blend(px[1]), blend(px[2])]);
            }
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
            image::ImageEncoder::write_image(encoder, &rgb, w, h, image::ExtendedColorType::Rgb8)
                .map_err(|e| e.to_string())?;
        }
        ExportFormat::WebP => {
            let encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut out);
            image::ImageEncoder::write_image(encoder, rgba, w, h, image::ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

/// 批量将 Pixmap 数据写入指定目录，每个 entry 一个文件。
/// 单个失败不中断后续；全部失败返回 Err，部分失败记日志并返回 Ok。
pub(crate) fn export_pixmaps_to_dir(
    entries: &[DirPixmapEntry],
    dir: &Path,
    format: DirExportFormat,
) -> Result<(), String> {
    if !dir.exists() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut ok = 0u32;
    let mut errs: Vec<String> = Vec::new();
    for entry in entries {
        let path = dir.join(&entry.name);
        let bytes: Result<Vec<u8>, String> = match format {
            DirExportFormat::Original => match &entry.original {
                Some(bytes) => Ok(bytes.as_ref().clone()),
                None => match &entry.rgba {
                    Some((rgba, w, h)) => encode_rgba_to_bytes(rgba, *w, *h, ExportFormat::Png),
                    None => Err("缺少图片数据".to_string()),
                },
            },
            DirExportFormat::Png | DirExportFormat::Jpeg | DirExportFormat::WebP => {
                let fmt = match format {
                    DirExportFormat::Png => ExportFormat::Png,
                    DirExportFormat::Jpeg => ExportFormat::Jpeg,
                    _ => ExportFormat::WebP,
                };
                match &entry.rgba {
                    Some((rgba, w, h)) => encode_rgba_to_bytes(rgba, *w, *h, fmt),
                    None => Err("缺少图片像素数据".to_string()),
                }
            }
        };
        match bytes.and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string())) {
            Ok(()) => ok += 1,
            Err(e) => {
                log::warn!("导出图片失败 {}: {}", entry.name, e);
                errs.push(format!("{}: {}", entry.name, e));
            }
        }
    }
    if errs.is_empty() {
        Ok(())
    } else if ok == 0 {
        Err(format!("全部失败 ({}): {}", errs.len(), errs.join("; ")))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rgba() -> Vec<u8> {
        // 2x2: 红(半透明) 绿 / 蓝 白
        vec![
            255, 0, 0, 128, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ]
    }

    #[test]
    fn encode_rgba_all_formats_decode_back() {
        let rgba = sample_rgba();
        for format in [ExportFormat::Png, ExportFormat::Jpeg, ExportFormat::WebP] {
            let bytes = encode_rgba_to_bytes(&rgba, 2, 2, format).expect("encode");
            assert!(!bytes.is_empty());
            let img = image::load_from_memory(&bytes).expect("decode");
            assert_eq!(img.dimensions(), (2, 2), "format {:?}", format);
            let guessed = image::guess_format(&bytes).expect("guess");
            let expected = match format {
                ExportFormat::Png => image::ImageFormat::Png,
                ExportFormat::Jpeg => image::ImageFormat::Jpeg,
                ExportFormat::WebP => image::ImageFormat::WebP,
            };
            assert_eq!(guessed, expected);
        }
    }

    #[test]
    fn directory_original_format_writes_raw_bytes_and_inferred_ext() {
        let dir = std::env::temp_dir().join(format!(
            "preferz_export_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let src = vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4, 5, 6, 7, 8];
        let entry = DirPixmapEntry {
            name: "a.png".to_string(),
            rgba: Some((sample_rgba(), 2, 2)),
            original: Some(Arc::new(src.clone())),
        };
        export_pixmaps_to_dir(&[entry], &dir, DirExportFormat::Original).unwrap();
        let written = std::fs::read(dir.join("a.png")).unwrap();
        assert_eq!(written, src, "原格式应原样写出存储字节");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn directory_reencoded_jpeg_and_webp_decode() {
        let dir = std::env::temp_dir().join(format!(
            "preferz_export_test2_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for (format, name) in [
            (DirExportFormat::Png, "a.png"),
            (DirExportFormat::Jpeg, "a.jpg"),
            (DirExportFormat::WebP, "a.webp"),
        ] {
            let entry = DirPixmapEntry {
                name: name.to_string(),
                rgba: Some((sample_rgba(), 2, 2)),
                original: None,
            };
            export_pixmaps_to_dir(&[entry], &dir, format).unwrap();
            let img = image::open(dir.join(name)).expect("decode exported");
            assert_eq!(img.dimensions(), (2, 2));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
