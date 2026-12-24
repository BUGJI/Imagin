use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageFormat, ImageReader};
use webp::Encoder;

use crate::cache::budget::DecodeBudget;
use crate::models::ThumbFilter;

/// 无法读取图片头时的保守估算占位（损坏文件或特殊格式）。
const UNKNOWN_DECODE_BYTES: u64 = 32 * 1024 * 1024;
/// 保守估算每像素解码内存：8 字节覆盖 RGBA8 像素缓冲区及旋转等操作的临时副本。
const ESTIMATED_BYTES_PER_PIXEL: u64 = 8;

fn filter_type_of(filter: ThumbFilter) -> FilterType {
    match filter {
        ThumbFilter::Triangle => FilterType::Triangle,
        ThumbFilter::CatmullRom => FilterType::CatmullRom,
        ThumbFilter::Lanczos3 => FilterType::Lanczos3,
    }
}

/// 与 image_compresser_rust 相同的扩展名白名单。
pub fn image_format_of(ext: &str) -> Option<ImageFormat> {
    match ext {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "gif" => Some(ImageFormat::Gif),
        "bmp" => Some(ImageFormat::Bmp),
        "tif" | "tiff" => Some(ImageFormat::Tiff),
        "ico" => Some(ImageFormat::Ico),
        "tga" => Some(ImageFormat::Tga),
        "pnm" | "pbm" | "pgm" | "ppm" | "pam" => Some(ImageFormat::Pnm),
        "qoi" => Some(ImageFormat::Qoi),
        "hdr" => Some(ImageFormat::Hdr),
        "dds" => Some(ImageFormat::Dds),
        "webp" => Some(ImageFormat::WebP),
        _ => None,
    }
}

/// 浏览器/WebView 通常可以直接显示的格式。
/// 小图跳过缩略图时只适用于这些格式，其余格式（TIFF/TGA/PNM/QOI/HDR/DDS 等）
/// 即使尺寸很小也要生成浏览器可显示的 WebP 缩略图。
pub fn is_browser_decodable(ext: &str) -> bool {
    ["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp"]
        .iter()
        .any(|candidate| ext.eq_ignore_ascii_case(candidate))
}

#[derive(Debug, Clone)]
pub struct ThumbOk {
    /// 原图（应用 EXIF 方向之后）的尺寸
    pub orig_width: u32,
    pub orig_height: u32,
    /// 缩略图尺寸
    pub thumb_width: u32,
    pub thumb_height: u32,
    pub thumb_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ThumbErr {
    /// read / decode / encode / write
    pub kind: &'static str,
    pub message: String,
}

impl ThumbErr {
    fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn cancelled() -> Self {
        Self::new("cancelled", "已取消")
    }

    pub fn is_cancelled(&self) -> bool {
        self.kind == "cancelled"
    }
}

/// 估算一张图片完整解码的峰值内存：像素缓冲区（按每像素 8 字节保守计）+ 压缩源文件本身。
pub fn estimate_decode_bytes(width: u32, height: u32, file_size: u64) -> u64 {
    (width as u64)
        .saturating_mul(height as u64)
        .saturating_mul(ESTIMATED_BYTES_PER_PIXEL)
        .saturating_add(file_size)
        .max(1)
}

fn estimate_file_decode_bytes(src: &Path, file_size: u64) -> u64 {
    let dimensions = ImageReader::open(src)
        .ok()
        .and_then(|reader| reader.with_guessed_format().ok())
        .and_then(|reader| reader.into_dimensions().ok());
    match dimensions {
        Some((width, height)) => estimate_decode_bytes(width, height, file_size),
        None => UNKNOWN_DECODE_BYTES.max(file_size).max(1),
    }
}

/// 解码 → EXIF 方向校正 → 仅在超宽时按指定算法等比缩小 → WebP 编码 → 原子写入。
/// 替换已有缩略图时直接重命名覆盖（Windows 的 MoveFileExW 与 Unix 的 rename 都支持覆盖），
/// 不再先删除旧文件，避免替换瞬间出现空窗或重命名失败导致旧缓存丢失。
/// 解码前按估算峰值内存向 `budget` 申请预算，预算不足时等待；`cancel` 置位时放弃等待。
#[allow(clippy::too_many_arguments)]
pub fn encode_thumbnail(
    src: &Path,
    dst: &Path,
    max_width: u32,
    quality: u8,
    filter: ThumbFilter,
    budget: &DecodeBudget,
    cancel: &AtomicBool,
) -> Result<ThumbOk, ThumbErr> {
    let file_size = fs::metadata(src)
        .map_err(|e| ThumbErr::new("read", format!("读取失败: {e}")))?
        .len();
    let estimate = estimate_file_decode_bytes(src, file_size);
    let Some(_permit) = budget.reserve(estimate, Some(cancel)) else {
        return Err(ThumbErr::cancelled());
    };

    let bytes = fs::read(src).map_err(|e| ThumbErr::new("read", format!("读取失败: {e}")))?;

    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let format = image_format_of(&ext)
        .ok_or_else(|| ThumbErr::new("decode", format!("不支持的扩展名: {ext}")))?;

    let mut img = decode(&bytes, Some(format))?;
    apply_exif_orientation(&bytes, &mut img);

    let (orig_width, orig_height) = (img.width(), img.height());
    let max_width = max_width.max(1);
    if orig_width > max_width {
        let new_height =
            ((orig_height as u64 * max_width as u64) / orig_width as u64).max(1) as u32;
        img = img.resize_exact(max_width, new_height, filter_type_of(filter));
    }

    let (thumb_width, thumb_height) = (img.width(), img.height());
    let data = encode_webp(&img, quality.clamp(1, 100))?;

    write_atomic(dst, &data).map_err(|e| ThumbErr::new("write", format!("写入失败: {e}")))?;

    Ok(ThumbOk {
        orig_width,
        orig_height,
        thumb_width,
        thumb_height,
        thumb_bytes: data.len() as u64,
    })
}

fn decode(bytes: &[u8], format: Option<ImageFormat>) -> Result<DynamicImage, ThumbErr> {
    // 先按扩展名解码；失败后按文件内容签名再试一次（扩展名与内容不符的素材）。
    let first_err = match decode_with(bytes, format) {
        Ok(img) => return Ok(img),
        Err(err) => err,
    };
    // image 的 ICO 解码器不支持非 RGBA 的 PNG 压缩条目，改用 ico crate 兼容更多图标文件。
    if format == Some(ImageFormat::Ico) {
        if let Some(img) = decode_ico(bytes) {
            return Ok(img);
        }
    }
    if format.is_some() {
        decode_with(bytes, None)
            .map_err(|_| ThumbErr::new("decode", format!("解码失败: {first_err}")))
    } else {
        Err(ThumbErr::new("decode", format!("解码失败: {first_err}")))
    }
}

fn decode_ico(bytes: &[u8]) -> Option<DynamicImage> {
    let dir = ico::IconDir::read(Cursor::new(bytes)).ok()?;
    // 多尺寸 ICO 选择面积最大的条目
    let entry = dir
        .entries()
        .iter()
        .max_by_key(|entry| entry.width() as u64 * entry.height() as u64)?;
    let image = entry.decode().ok()?;
    let buffer =
        image::RgbaImage::from_raw(image.width(), image.height(), image.rgba_data().to_vec())?;
    Some(DynamicImage::ImageRgba8(buffer))
}

fn decode_with(bytes: &[u8], format: Option<ImageFormat>) -> image::ImageResult<DynamicImage> {
    let reader = ImageReader::new(Cursor::new(bytes));
    let mut reader = match format {
        Some(f) => {
            let mut r = reader;
            r.set_format(f);
            r
        }
        None => reader.with_guessed_format()?,
    };
    // 不限制解码内存，适配超大素材（与参考工具一致）。
    reader.no_limits();
    reader.decode()
}

fn apply_exif_orientation(bytes: &[u8], img: &mut DynamicImage) {
    let Ok(exif) = exif::Reader::new().read_from_container(&mut Cursor::new(bytes)) else {
        return;
    };
    let Some(field) = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY) else {
        return;
    };
    let Some(value) = field.value.get_uint(0) else {
        return;
    };
    let orientation = match value {
        2 => Orientation::FlipHorizontal,
        3 => Orientation::Rotate180,
        4 => Orientation::FlipVertical,
        5 => Orientation::Rotate90FlipH,
        6 => Orientation::Rotate90,
        7 => Orientation::Rotate270FlipH,
        8 => Orientation::Rotate270,
        _ => return,
    };
    img.apply_orientation(orientation);
}

fn encode_webp(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, ThumbErr> {
    let (w, h) = (img.width(), img.height());
    let memory = if img.color().has_alpha() {
        let buf = img.to_rgba8();
        Encoder::from_rgba(buf.as_raw(), w, h).encode(quality as f32)
    } else {
        let buf = img.to_rgb8();
        Encoder::from_rgb(buf.as_raw(), w, h).encode(quality as f32)
    };
    let data: &[u8] = memory.as_ref();
    if data.is_empty() {
        return Err(ThumbErr::new("encode", "WebP 编码结果为空"));
    }
    Ok(data.to_vec())
}

fn write_atomic(dst: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = dst.with_extension("webp.tmp");
    fs::write(&tmp, bytes)?;
    match fs::rename(&tmp, dst) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::io::Cursor;
    use tempfile::tempdir;

    fn encode_with_default_budget(
        src: &Path,
        dst: &Path,
        max_width: u32,
        quality: u8,
        filter: ThumbFilter,
    ) -> Result<ThumbOk, ThumbErr> {
        let budget = DecodeBudget::new(512 * 1024 * 1024);
        let cancel = AtomicBool::new(false);
        encode_thumbnail(src, dst, max_width, quality, filter, &budget, &cancel)
    }

    fn write_png(path: &Path, w: u32, h: u32) {
        let mut img = RgbImage::new(w, h);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgb([(x % 256) as u8, (y % 256) as u8, 180]);
        }
        img.save_with_format(path, ImageFormat::Png).unwrap();
    }

    #[test]
    fn resizes_only_when_wider_than_limit() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("wide.png");
        write_png(&src, 1000, 400);
        let dst = dir.path().join("out").join("wide.png.webp");

        let ok = encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap();
        assert_eq!((ok.orig_width, ok.orig_height), (1000, 400));
        assert_eq!((ok.thumb_width, ok.thumb_height), (512, 204));
        assert_eq!(ok.thumb_bytes, fs::metadata(&dst).unwrap().len());

        let decoded = image::open(&dst).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (512, 204));
    }

    #[test]
    fn keeps_small_image_dimensions() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("small.png");
        write_png(&src, 220, 150);
        let dst = dir.path().join("small.webp");

        let ok = encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap();
        assert_eq!((ok.thumb_width, ok.thumb_height), (220, 150));
        assert!(dst.is_file());
    }

    #[test]
    fn falls_back_to_content_signature_for_wrong_extension() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("actually_jpeg.png");
        let mut bytes = Vec::new();
        DynamicImage::ImageRgb8(RgbImage::from_pixel(640, 400, Rgb([20, 120, 200])))
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Jpeg)
            .unwrap();
        fs::write(&src, &bytes).unwrap();
        let dst = dir.path().join("out.webp");

        let ok = encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Lanczos3).unwrap();
        assert_eq!((ok.thumb_width, ok.thumb_height), (512, 320));
        assert!(dst.is_file());
    }

    #[test]
    fn corrupt_image_reports_decode_error() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("broken.jpg");
        fs::write(&src, b"this is not an image").unwrap();
        let dst = dir.path().join("broken.webp");

        let err = encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap_err();
        assert_eq!(err.kind, "decode");
        assert!(!dst.exists());
    }

    #[test]
    fn missing_file_reports_read_error() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("nope.png");
        let dst = dir.path().join("nope.webp");

        let err = encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap_err();
        assert_eq!(err.kind, "read");
    }

    #[test]
    fn overwrites_existing_thumbnail_without_leaving_tmp() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("pic.png");
        write_png(&src, 300, 200);
        let dst = dir.path().join("pic.webp");
        fs::write(&dst, b"stale thumbnail").unwrap();

        let ok = encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap();
        assert_eq!(fs::metadata(&dst).unwrap().len(), ok.thumb_bytes);
        assert!(image::open(&dst).is_ok());
        assert!(!dir.path().join("pic.webp.tmp").exists());
    }

    #[test]
    fn browser_decodable_formats_are_explicit() {
        for ext in ["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp", "PNG"] {
            assert!(is_browser_decodable(ext), "{ext} should be browser-decodable");
        }
        for ext in ["tif", "tiff", "tga", "pnm", "pbm", "pgm", "ppm", "pam", "qoi", "hdr", "dds"] {
            assert!(!is_browser_decodable(ext), "{ext} should not be skipped");
        }
    }

    #[test]
    fn estimate_includes_pixels_and_source_bytes() {
        assert_eq!(
            estimate_decode_bytes(1000, 400, 1234),
            1000 * 400 * ESTIMATED_BYTES_PER_PIXEL + 1234
        );
        assert_eq!(estimate_decode_bytes(0, 0, 0), 1);
    }

    #[test]
    fn oversized_single_image_still_decodes_when_budget_is_empty() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("big.png");
        write_png(&src, 300, 200);
        let dst = dir.path().join("big.webp");
        let budget = DecodeBudget::new(1024);
        let cancel = AtomicBool::new(false);

        let ok = encode_thumbnail(&src, &dst, 512, 80, ThumbFilter::Triangle, &budget, &cancel)
            .unwrap();
        assert_eq!((ok.thumb_width, ok.thumb_height), (300, 200));
        assert!(dst.is_file());
    }

    #[test]
    fn cancelled_before_decode_returns_cancelled_without_writing() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("pic.png");
        write_png(&src, 300, 200);
        let dst = dir.path().join("pic.webp");
        let budget = DecodeBudget::new(512 * 1024 * 1024);
        let cancel = AtomicBool::new(true);

        let err = encode_thumbnail(&src, &dst, 512, 80, ThumbFilter::Triangle, &budget, &cancel)
            .unwrap_err();
        assert!(err.is_cancelled());
        assert!(!dst.exists());
    }
}
