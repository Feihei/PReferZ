//! 本地图片导入的 EXIF 方向归一（G6 第①步）。
//!
//! `image 0.25` 的 `ImageReader::decode` / `load_from_memory` **不会自动应用 EXIF orientation**
//! （手机竖拍 JPEG 常带 orientation=6，直接解码像素是横躺的）。这里统一在入库前读取解码器
//! `orientation()`，用 `DynamicImage::apply_orientation` 把像素转正；方向非默认时**把转正后的
//! 像素按原格式重编码入库字节**（新编码不带 EXIF 方向标记），使：
//! - 存进 `.prz` `sqlar` 的字节即所见朝向，重开解码、`install_loaded_assets` 宽高、`original_size` 一致；
//! - 「原格式」目录导出写出的文件本身就是正立像素（查看器不会因 EXIF 再转一次或横躺）。
//!
//! 方向为默认（`NoTransforms`）时保留原始字节不重编码（零额外损失、零耗时）。

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader};
use std::io::Cursor;

/// 读取文件字节 → 应用 EXIF 方向 → 必要时按原格式重编码转正字节。
/// 返回 `(入库字节, 转正后的 DynamicImage)`；JPEG 重编码质量取 95 减小二次压缩损失。
pub(crate) fn orient_and_reencode_for_storage(
    raw: &[u8],
) -> Result<(Vec<u8>, DynamicImage), String> {
    let reader = ImageReader::new(Cursor::new(raw))
        .with_guessed_format()
        .map_err(|e| format!("识别图片格式失败: {e}"))?;
    let format = reader.format();
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| format!("创建解码器失败: {e}"))?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| format!("解码图片失败: {e}"))?;

    if orientation == Orientation::NoTransforms {
        return Ok((raw.to_vec(), img));
    }

    img.apply_orientation(orientation);
    let encoded = encode_upright(&img, format)?;
    Ok((encoded, img))
}

fn encode_upright(img: &DynamicImage, format: Option<ImageFormat>) -> Result<Vec<u8>, String> {
    let mut cur = Cursor::new(Vec::new());
    match format {
        Some(ImageFormat::Jpeg) => {
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cur, 95);
            enc.encode_image(img)
                .map_err(|e| format!("重编码转正 JPEG 失败: {e}"))?;
        }
        Some(fmt) => {
            if img.write_to(&mut cur, fmt).is_err() {
                // 原格式不支持编码（如 AVIF 等未开编码特性）：回退 PNG，保证字节可解码
                cur = Cursor::new(Vec::new());
                img.write_to(&mut cur, ImageFormat::Png)
                    .map_err(|e| format!("重编码转正 PNG 失败: {e}"))?;
            }
        }
        None => {
            img.write_to(&mut cur, ImageFormat::Png)
                .map_err(|e| format!("重编码转正 PNG 失败: {e}"))?;
        }
    }
    Ok(cur.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 生成一张 4×2（宽 4 高 2）左红右蓝的 JPEG，并在 SOI 后插入 EXIF APP1（orientation 指定 1..=8）。
    fn jpeg_with_exif_orientation(w: u32, h: u32, orientation: u16) -> Vec<u8> {
        let mut base = Vec::new();
        let mut cur = Cursor::new(&mut base);
        // 纯色图（左半红右半绿），避免 JPEG 压缩噪声影响方向断言
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..h {
            for x in 0..w {
                if x < w / 2 {
                    rgba.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    rgba.extend_from_slice(&[0, 255, 0, 255]);
                }
            }
        }
        let img =
            DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, rgba).expect("valid rgba"));
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cur, 100);
        enc.encode_image(&img).expect("encode jpeg");
        assert_eq!(&base[..2], &[0xFF, 0xD8], "JPEG SOI");

        // TIFF little-endian：header 8B + IFD0 count(2) + 1 entry(12) + next IFD(4) = 26B
        let mut tiff = Vec::with_capacity(26);
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&0x002Au16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes()); // 1 个目录项
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Tag: Orientation
        tiff.extend_from_slice(&3u16.to_le_bytes()); // Type: SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // Count: 1
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&[0, 0]); // SHORT 占 4B 值域的补齐
        tiff.extend_from_slice(&0u32.to_le_bytes()); // 无下一个 IFD

        let payload_len = 6 + tiff.len(); // "Exif\0\0" + TIFF
        let seg_len = (payload_len + 2) as u16; // 长度字段含自身 2 字节
        let mut app1 = Vec::with_capacity(2 + 2 + payload_len);
        app1.extend_from_slice(&[0xFF, 0xE1]);
        app1.extend_from_slice(&seg_len.to_be_bytes());
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&tiff);

        let mut out = Vec::with_capacity(base.len() + app1.len());
        out.extend_from_slice(&base[..2]);
        out.extend_from_slice(&app1);
        out.extend_from_slice(&base[2..]);
        out
    }

    #[test]
    fn exif_orientation_6_rotates_pixels_and_stores_normalized_bytes() {
        let raw = jpeg_with_exif_orientation(4, 2, 6);
        // 默认 load_from_memory 确实不做 EXIF 旋转（复现 G6 前提）
        let naive = image::load_from_memory(&raw).expect("decode raw");
        assert_eq!((naive.width(), naive.height()), (4, 2));

        let (stored, upright) = orient_and_reencode_for_storage(&raw).expect("orient");
        // Rotate90：4×2 横图变 2×4 竖图
        assert_eq!((upright.width(), upright.height()), (2, 4));
        // 入库字节重新解码也是 2×4 且 orientation 为默认（EXIF 已剥离，不会二次旋转）
        let redecoded = image::load_from_memory(&stored).expect("decode stored");
        assert_eq!((redecoded.width(), redecoded.height()), (2, 4));
        let reader = ImageReader::new(Cursor::new(&stored))
            .with_guessed_format()
            .unwrap();
        if let Ok(mut dec) = reader.into_decoder() {
            assert_eq!(dec.orientation().unwrap(), Orientation::NoTransforms);
        }

        // orientation=1 保持原始字节不动
        let raw1 = jpeg_with_exif_orientation(4, 2, 1);
        let (stored1, _) = orient_and_reencode_for_storage(&raw1).expect("no-transform");
        assert_eq!(stored1, raw1, "默认方向不应重编码原始字节");
    }
}
