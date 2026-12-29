use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use webp::Encoder;

use crate::cache::budget::DecodeBudget;
use crate::error::AppError;
use crate::models::ThumbFilter;

/// 无法读取图片头时的保守估算占位（损坏文件或特殊格式）。
const UNKNOWN_DECODE_BYTES: u64 = 32 * 1024 * 1024;
/// 保守估算每像素解码内存：8 字节覆盖 RGBA8 像素缓冲区及旋转等操作的临时副本。
const ESTIMATED_BYTES_PER_PIXEL: u64 = 8;
/// 允许解码的单边最大像素数（超过视为异常/恶意尺寸）。
pub const MAX_IMAGE_EDGE: u32 = 65_535;
/// 允许解码的最大像素总数（约 2 亿像素，覆盖常见高像素全景/中画幅素材）。
pub const MAX_IMAGE_PIXELS: u64 = 200_000_000;
/// 复制图片内容到剪贴板时允许读取的源文件大小上限（避免异常大文件被整文件读入内存）。
pub const MAX_CLIPBOARD_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
/// 解码器单张图片分配上限（非严格，配合尺寸/像素上限兜底）。
const MAX_DECODE_ALLOC_BYTES: u64 = 2 * 1024 * 1024 * 1024;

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

/// 轻量校验 WebP 缩略图：只读取文件开头 32 字节与元数据，不完整解码像素。
/// 校验 RIFF/WEBP 容器长度、首个数据块完整性以及声明的宽高是否合理。
pub fn validate_webp_file(path: &Path) -> Result<(u32, u32), String> {
    let meta = fs::metadata(path).map_err(|e| format!("无法读取缩略图文件: {e}"))?;
    if !meta.is_file() {
        return Err("缩略图路径不是普通文件".to_string());
    }
    let file_len = meta.len();
    if file_len < 20 {
        return Err("缩略图文件过短".to_string());
    }
    let mut header = [0u8; 32];
    let mut file = fs::File::open(path).map_err(|e| format!("无法打开缩略图文件: {e}"))?;
    let mut filled = 0usize;
    while filled < header.len() {
        match file.read(&mut header[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) => return Err(format!("读取缩略图文件失败: {e}")),
        }
    }
    let h = &header[..filled];
    if filled < 20 || &h[0..4] != b"RIFF" || &h[8..12] != b"WEBP" {
        return Err("不是有效的 WebP 容器".to_string());
    }
    let riff_size = u64::from(u32::from_le_bytes(h[4..8].try_into().unwrap()));
    if riff_size < 4 {
        return Err("WebP 容器长度无效".to_string());
    }
    let declared_total = riff_size + 8;
    if declared_total > file_len {
        return Err(format!(
            "WebP 文件被截断（声明 {declared_total} 字节，实际 {file_len} 字节）"
        ));
    }
    let chunk_size = u64::from(u32::from_le_bytes(h[16..20].try_into().unwrap()));
    if chunk_size == 0 || 20 + chunk_size > file_len || 20 + chunk_size > declared_total {
        return Err("WebP 数据块被截断".to_string());
    }

    let (width, height) = match &h[12..16] {
        b"VP8 " => {
            if filled < 30 || chunk_size < 10 {
                return Err("WebP VP8 文件头不完整".to_string());
            }
            if h[23..26] != [0x9D, 0x01, 0x2A] {
                return Err("WebP VP8 起始码无效".to_string());
            }
            let width = u32::from(u16::from_le_bytes([h[26], h[27]]) & 0x3FFF);
            let height = u32::from(u16::from_le_bytes([h[28], h[29]]) & 0x3FFF);
            (width, height)
        }
        b"VP8L" => {
            if filled < 25 || chunk_size < 5 {
                return Err("WebP VP8L 文件头不完整".to_string());
            }
            if h[20] != 0x2F {
                return Err("WebP VP8L 签名无效".to_string());
            }
            let bits = u32::from_le_bytes(h[21..25].try_into().unwrap());
            let width = (bits & 0x3FFF) + 1;
            let height = ((bits >> 14) & 0x3FFF) + 1;
            (width, height)
        }
        b"VP8X" => {
            if filled < 30 || chunk_size < 10 {
                return Err("WebP VP8X 文件头不完整".to_string());
            }
            let width = (u32::from(h[24]) | (u32::from(h[25]) << 8) | (u32::from(h[26]) << 16)) + 1;
            let height =
                (u32::from(h[27]) | (u32::from(h[28]) << 8) | (u32::from(h[29]) << 16)) + 1;
            (width, height)
        }
        _ => return Err("未知或无效的 WebP 数据块".to_string()),
    };

    if width == 0 || height == 0 {
        return Err("WebP 缩略图尺寸无效".to_string());
    }
    if width > MAX_IMAGE_EDGE || height > MAX_IMAGE_EDGE {
        return Err("WebP 缩略图尺寸超过上限".to_string());
    }
    if u64::from(width).saturating_mul(u64::from(height)) > MAX_IMAGE_PIXELS {
        return Err("WebP 缩略图像素数超过上限".to_string());
    }
    Ok((width, height))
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

fn check_image_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err(format!("图片尺寸无效: {width}×{height}"));
    }
    if width > MAX_IMAGE_EDGE || height > MAX_IMAGE_EDGE {
        return Err(format!(
            "图片尺寸过大: {width}×{height}（单边上限 {MAX_IMAGE_EDGE}px）"
        ));
    }
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels > MAX_IMAGE_PIXELS {
        return Err(format!(
            "图片像素数过大: {width}×{height} = {pixels} 像素（上限 {MAX_IMAGE_PIXELS} 像素）"
        ));
    }
    Ok(())
}

fn probe_source_dimensions(src: &Path) -> Option<(u32, u32)> {
    let mut reader = ImageReader::open(src).ok()?.with_guessed_format().ok()?;
    // 这里只读取头部尺寸、不解码像素；关闭默认分配限制以便先拿到真实尺寸再执行显式上限检查。
    reader.no_limits();
    reader.into_dimensions().ok()
}

fn decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_EDGE);
    limits.max_image_height = Some(MAX_IMAGE_EDGE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    limits
}

fn estimate_file_decode_bytes(dimensions: Option<(u32, u32)>, file_size: u64) -> u64 {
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
    let dimensions = probe_source_dimensions(src);
    if let Some((width, height)) = dimensions {
        check_image_dimensions(width, height).map_err(|msg| ThumbErr::new("limit", msg))?;
    }
    let estimate = estimate_file_decode_bytes(dimensions, file_size);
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

    write_atomic(src, dst, &data).map_err(|e| ThumbErr::new("write", format!("写入失败: {e}")))?;

    Ok(ThumbOk {
        orig_width,
        orig_height,
        thumb_width,
        thumb_height,
        thumb_bytes: data.len() as u64,
    })
}

/// 解码完整原图为 RGBA8 像素（应用 EXIF 方向，受统一尺寸/像素上限与解码内存预算保护），
/// 返回 `(宽, 高, RGBA 像素字节)`，用于复制图片内容到剪贴板。
/// 预算许可覆盖整段解码与 RGBA 转换，避免并发复制大图叠加内存。
/// 支持的格式与缩略图缓存一致；扩展名与内容不符时按文件签名回退识别。
pub fn decode_full_image_rgba(
    src: &Path,
    budget: &DecodeBudget,
) -> Result<(u32, u32, Vec<u8>), AppError> {
    let file_size = fs::metadata(src)
        .map_err(|e| AppError::with_detail("imageReadFailed", e))?
        .len();
    if file_size > MAX_CLIPBOARD_SOURCE_BYTES {
        return Err(AppError::with_detail(
            "imageTooLarge",
            format!("{:.1}", file_size as f64 / (1024.0 * 1024.0)),
        ));
    }
    let dimensions = probe_source_dimensions(src);
    if let Some((width, height)) = dimensions {
        check_copy_dimensions(width, height)?;
    }
    let estimate = estimate_file_decode_bytes(dimensions, file_size);
    let Some(_permit) = budget.reserve(estimate, None) else {
        return Err(AppError::new("decodeBudgetInsufficient"));
    };
    let bytes = fs::read(src).map_err(|e| AppError::with_detail("imageReadFailed", e))?;
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let format = image_format_of(&ext);
    let mut img = decode(&bytes, format).map_err(copy_decode_error)?;
    apply_exif_orientation(&bytes, &mut img);
    check_copy_dimensions(img.width(), img.height())?;
    let (width, height) = (img.width(), img.height());
    let rgba = img.to_rgba8();
    drop(img);
    Ok((width, height, rgba.into_raw()))
}

/// 复制图片内容时的尺寸校验：返回可本地化的错误码（与缩略图诊断消息分离）。
fn check_copy_dimensions(width: u32, height: u32) -> Result<(), AppError> {
    if width == 0 || height == 0 {
        return Err(AppError::with_detail(
            "imageDimensionsInvalid",
            format!("{width}×{height}"),
        ));
    }
    if width > MAX_IMAGE_EDGE || height > MAX_IMAGE_EDGE {
        return Err(AppError::with_detail(
            "imageDimensionsTooLarge",
            format!("{width}×{height}"),
        ));
    }
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels > MAX_IMAGE_PIXELS {
        return Err(AppError::with_detail("imagePixelsTooLarge", pixels));
    }
    Ok(())
}

fn copy_decode_error(err: ThumbErr) -> AppError {
    if err.kind == "limit" {
        if err.message.contains("内存") {
            return AppError::new("decodeMemoryLimitExceeded");
        }
        if err.message.contains("尺寸") || err.message.contains("像素数") {
            return AppError::new("imageDimensionsExceeded");
        }
        return AppError::with_detail("imageDecodeLimitOther", err.message);
    }
    AppError::with_detail("imageDecodeFailed", err.message)
}

fn decode(bytes: &[u8], format: Option<ImageFormat>) -> Result<DynamicImage, ThumbErr> {
    // 先按扩展名解码；失败后按文件内容签名再试一次（扩展名与内容不符的素材）。
    let first_err = match decode_with(bytes, format) {
        Ok(img) => return Ok(img),
        Err(err) => err,
    };
    // 超出尺寸/内存限制时不再尝试其他格式，直接返回明确的限制错误。
    if matches!(&first_err, image::ImageError::Limits(_)) {
        return Err(map_decode_error(first_err));
    }
    // image 的 ICO 解码器不支持非 RGBA 的 PNG 压缩条目，改用 ico crate 兼容更多图标文件。
    if format == Some(ImageFormat::Ico) {
        if let Some(img) = decode_ico(bytes) {
            return Ok(img);
        }
    }
    if format.is_some() {
        decode_with(bytes, None).map_err(map_decode_error)
    } else {
        Err(map_decode_error(first_err))
    }
}

fn map_decode_error(err: image::ImageError) -> ThumbErr {
    let message = err.to_string();
    match err {
        image::ImageError::Limits(limit) => {
            let reason = match limit.kind() {
                image::error::LimitErrorKind::DimensionError => {
                    format!(
                        "图片尺寸超过解码上限（单边上限 {MAX_IMAGE_EDGE}px，像素上限 {MAX_IMAGE_PIXELS}）"
                    )
                }
                image::error::LimitErrorKind::InsufficientMemory => {
                    "解码所需内存超过限制".to_string()
                }
                _ => format!("超出解码限制: {message}"),
            };
            ThumbErr::new("limit", reason)
        }
        _ => ThumbErr::new("decode", format!("解码失败: {message}")),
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
    // 使用有界解码限制，防止异常/恶意尺寸造成无界内存分配。
    reader.limits(decode_limits());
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

fn write_atomic(src: &Path, dst: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        crate::cache::db::ensure_cache_dir(src, parent)?;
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
    fn late_thumbnail_write_does_not_recreate_a_moved_library() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("album");
        let moved = dir.path().join("moved");
        let src = root.join("nested/a.png");
        let dst = crate::cache::db::thumb_path(&root, "nested/a.png");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::write(&src, b"original").unwrap();
        fs::create_dir_all(crate::cache::db::thumbs_dir(&root)).unwrap();
        // 模拟工作线程读完原图后、写回编码结果前，用户移动了图库。
        fs::rename(&root, &moved).unwrap();
        assert!(write_atomic(&src, &dst, b"encoded").is_err());
        assert!(!root.exists());
        assert_eq!(fs::read(moved.join("nested/a.png")).unwrap(), b"original");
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
    fn decode_full_image_returns_original_pixels() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("full.png");
        write_png(&src, 48, 32);
        let budget = DecodeBudget::new(64 * 1024 * 1024);
        let (width, height, rgba) = decode_full_image_rgba(&src, &budget).unwrap();
        assert_eq!((width, height), (48, 32));
        assert_eq!(rgba.len(), 48 * 32 * 4);
        let offset = (7 * 48 + 5) * 4;
        assert_eq!(&rgba[offset..offset + 4], &[5, 7, 180, 255]);

        let broken = dir.path().join("broken.png");
        fs::write(&broken, b"not an image").unwrap();
        assert!(decode_full_image_rgba(&broken, &budget).is_err());
    }

    #[test]
    fn decode_full_image_rejects_oversized_source_before_reading() {
        let dir = tempdir().unwrap();
        let big = dir.path().join("big.png");
        let file = fs::File::create(&big).unwrap();
        file.set_len(MAX_CLIPBOARD_SOURCE_BYTES + 1).unwrap();
        drop(file);
        let budget = DecodeBudget::new(64 * 1024 * 1024);
        let err = decode_full_image_rgba(&big, &budget).unwrap_err();
        assert_eq!(err.code, "imageTooLarge", "unexpected error: {err}");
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

        let err =
            encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap_err();
        assert_eq!(err.kind, "decode");
        assert!(!dst.exists());
    }

    #[test]
    fn missing_file_reports_read_error() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("nope.png");
        let dst = dir.path().join("nope.webp");

        let err =
            encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap_err();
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
    fn validates_webp_header_and_rejects_missing_truncated_malformed() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("pic.png");
        write_png(&src, 300, 200);
        let dst = dir.path().join("pic.webp");
        encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap();
        assert_eq!(validate_webp_file(&dst).unwrap(), (300, 200));

        let bytes = fs::read(&dst).unwrap();
        let truncated = dir.path().join("truncated.webp");
        fs::write(&truncated, &bytes[..bytes.len() - 5]).unwrap();
        assert!(validate_webp_file(&truncated).is_err());

        let malformed = dir.path().join("malformed.webp");
        fs::write(&malformed, b"not a webp file at all").unwrap();
        assert!(validate_webp_file(&malformed).is_err());

        assert!(validate_webp_file(&dir.path().join("missing.webp")).is_err());
    }

    #[test]
    fn browser_decodable_formats_are_explicit() {
        for ext in ["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp", "PNG"] {
            assert!(
                is_browser_decodable(ext),
                "{ext} should be browser-decodable"
            );
        }
        for ext in [
            "tif", "tiff", "tga", "pnm", "pbm", "pgm", "ppm", "pam", "qoi", "hdr", "dds",
        ] {
            assert!(!is_browser_decodable(ext), "{ext} should not be skipped");
        }
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    /// 生成一个合法的小 PNG 后改写 IHDR 中声明的宽高，用极小文件模拟异常尺寸图片。
    fn write_png_header(path: &Path, width: u32, height: u32) {
        write_png(path, 2, 2);
        let mut data = fs::read(path).unwrap();
        data[16..20].copy_from_slice(&width.to_be_bytes());
        data[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&data[12..29]);
        data[29..33].copy_from_slice(&crc.to_be_bytes());
        fs::write(path, data).unwrap();
    }

    #[test]
    fn dimension_validation_rejects_pathological_sizes_but_allows_large_photos() {
        assert!(check_image_dimensions(12_000, 12_000).is_ok());
        assert!(check_image_dimensions(1, 1).is_ok());
        assert!(check_image_dimensions(0, 100).is_err());

        let edge = check_image_dimensions(MAX_IMAGE_EDGE + 1, 100).unwrap_err();
        assert!(edge.contains("尺寸过大"));
        let pixels = check_image_dimensions(20_000, 20_000).unwrap_err();
        assert!(pixels.contains("像素数过大"));
    }

    #[test]
    fn oversized_image_is_rejected_before_decode_allocation() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("huge.png");
        write_png_header(&src, 70_000, 100);
        assert_eq!(probe_source_dimensions(&src), Some((70_000, 100)));
        let dst = dir.path().join("huge.webp");

        let err =
            encode_with_default_budget(&src, &dst, 512, 80, ThumbFilter::Triangle).unwrap_err();
        assert_eq!(err.kind, "limit", "unexpected error: {}", err.message);
        assert!(
            err.message.contains("尺寸过大"),
            "unexpected error: {}",
            err.message
        );
        assert!(!dst.exists());

        let src2 = dir.path().join("many-pixels.png");
        write_png_header(&src2, 20_000, 20_000);
        let dst2 = dir.path().join("many-pixels.webp");
        let err2 =
            encode_with_default_budget(&src2, &dst2, 512, 80, ThumbFilter::Triangle).unwrap_err();
        assert_eq!(err2.kind, "limit");
        assert!(!dst2.exists());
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

        let ok =
            encode_thumbnail(&src, &dst, 512, 80, ThumbFilter::Triangle, &budget, &cancel).unwrap();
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
