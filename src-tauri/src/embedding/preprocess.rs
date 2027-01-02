use std::io::Cursor;
use std::path::Path;

use base64::Engine as _;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageEncoder, RgbaImage};
use serde::Serialize;

use crate::cache::budget::DecodeBudget;
use crate::cache::thumb;
use crate::error::AppError;

pub const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedImage {
    pub mime: String,
    pub base64: String,
    pub width: u32,
    pub height: u32,
    #[cfg(test)]
    pub bytes: Vec<u8>,
}

impl PreparedImage {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.base64)
    }

    #[cfg(test)]
    pub fn upload_len(&self) -> usize {
        self.bytes.len()
    }
}

fn encode_jpeg(image: &DynamicImage, quality: u8) -> Result<Vec<u8>, AppError> {
    let rgb = image.to_rgb8();
    let mut out = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut out, quality.clamp(60, 95));
    encoder
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| AppError::with_detail("embeddingUnsupportedImage", e))?;
    Ok(out)
}

fn encode_png(image: &DynamicImage) -> Result<Vec<u8>, AppError> {
    let rgba = image.to_rgba8();
    let mut out = Vec::new();
    let encoder = PngEncoder::new(&mut out);
    encoder
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| AppError::with_detail("embeddingUnsupportedImage", e))?;
    Ok(out)
}

fn encode_webp(image: &DynamicImage, quality: u8) -> Result<Vec<u8>, AppError> {
    let (w, h) = image.dimensions();
    let memory = if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        webp::Encoder::from_rgba(rgba.as_raw(), w, h).encode(quality as f32)
    } else {
        let rgb = image.to_rgb8();
        webp::Encoder::from_rgb(rgb.as_raw(), w, h).encode(quality as f32)
    };
    let data: &[u8] = memory.as_ref();
    if data.is_empty() {
        return Err(AppError::new("embeddingUnsupportedImage"));
    }
    Ok(data.to_vec())
}

pub(crate) fn composite_white(image: &DynamicImage) -> DynamicImage {
    let rgba = image.to_rgba8();
    let mut raw = rgba.into_raw();
    for pixel in raw.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = 255 - (((255 - u32::from(*channel)) * alpha + 127) / 255) as u8;
            }
            pixel[3] = 255;
        }
    }
    DynamicImage::ImageRgba8(RgbaImage::from_raw(image.width(), image.height(), raw).unwrap())
}

/// Decode the original image (EXIF orientation applied, transparency flattened
/// onto white, GIF first frame), resize the longest side without upscaling and
/// re-encode without EXIF/ICC or other source metadata.
pub fn prepare_image(
    path: &Path,
    budget: &DecodeBudget,
    max_side: u32,
    format: &str,
    quality: u8,
) -> Result<PreparedImage, AppError> {
    let max_side = max_side.clamp(224, 2048);
    let (w, h, rgba) = thumb::decode_full_image_rgba(path, budget)?;
    let image = DynamicImage::ImageRgba8(RgbaImage::from_raw(w, h, rgba).unwrap());
    let mut image = composite_white(&image);
    let (orig_w, orig_h) = image.dimensions();
    if orig_w.max(orig_h) > max_side {
        let scale = max_side as f32 / orig_w.max(orig_h) as f32;
        let new_w = ((orig_w as f32 * scale).round() as u32).max(1);
        let new_h = ((orig_h as f32 * scale).round() as u32).max(1);
        image = image.resize_exact(new_w, new_h, FilterType::CatmullRom);
    }
    let (width, height) = image.dimensions();
    let (bytes, mime) = match format {
        "png" => (encode_png(&image)?, "image/png"),
        "webp" => (encode_webp(&image, quality)?, "image/webp"),
        _ => (encode_jpeg(&image, quality)?, "image/jpeg"),
    };
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(AppError::new("embeddingImageTooLarge"));
    }
    let base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(PreparedImage {
        mime: mime.to_string(),
        base64,
        width,
        height,
        #[cfg(test)]
        bytes,
    })
}

/// Program-generated probe image (no user data) used by profile tests.
pub(crate) fn probe_image_bytes() -> Result<Vec<u8>, AppError> {
    let (w, h) = (64u32, 64u32);
    let mut raw = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            raw.push((x * 4).min(255) as u8);
            raw.push((y * 4).min(255) as u8);
            raw.push(((x + y) * 2).min(255) as u8);
        }
    }
    let mut bytes = Vec::new();
    let encoder = JpegEncoder::new_with_quality(Cursor::new(&mut bytes), 80);
    encoder
        .write_image(&raw, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| AppError::with_detail("embeddingUnsupportedImage", e))?;
    Ok(bytes)
}

pub fn probe_image() -> Result<PreparedImage, AppError> {
    let (w, h) = (64u32, 64u32);
    let bytes = probe_image_bytes()?;
    let base64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(PreparedImage {
        mime: "image/jpeg".into(),
        base64,
        width: w,
        height: h,
        #[cfg(test)]
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat as Fmt;

    #[test]
    fn probe_image_is_decodable_jpeg() {
        let probe = probe_image().unwrap();
        assert_eq!(probe.mime, "image/jpeg");
        assert!(probe.data_url().starts_with("data:image/jpeg;base64,"));
        let decoded = image::load_from_memory_with_format(&probe.bytes, Fmt::Jpeg).unwrap();
        assert_eq!(decoded.dimensions(), (64, 64));
        assert!(probe.upload_len() <= MAX_UPLOAD_BYTES);
    }

    #[test]
    fn prepared_image_resizes_strips_metadata_and_flattens_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.png");
        let mut img = RgbaImage::new(400, 200);
        for (x, _, pixel) in img.enumerate_pixels_mut() {
            *pixel = if x < 100 {
                image::Rgba([0, 0, 0, 0])
            } else {
                image::Rgba([255, 0, 0, 255])
            };
        }
        img.save(&path).unwrap();
        let budget = DecodeBudget::new(256 * 1024 * 1024);
        let prepared = prepare_image(&path, &budget, 224, "jpeg", 85).unwrap();
        assert_eq!((prepared.width, prepared.height), (224, 112));
        assert_eq!(prepared.mime, "image/jpeg");
        let decoded = image::load_from_memory_with_format(&prepared.bytes, Fmt::Jpeg).unwrap();
        assert_eq!(decoded.dimensions(), (224, 112));
        // Left edge was transparent -> composited white, not black.
        let pixel = decoded.to_rgb8().get_pixel(2, 10).0;
        assert!(pixel.iter().all(|c| *c > 200), "pixel: {pixel:?}");
        assert_eq!(
            prepared.data_url(),
            format!("data:image/jpeg;base64,{}", prepared.base64)
        );
    }

    #[test]
    fn small_image_is_not_upscaled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("small.png");
        let img = RgbaImage::from_pixel(40, 20, image::Rgba([10, 20, 30, 255]));
        img.save(&path).unwrap();
        let budget = DecodeBudget::new(64 * 1024 * 1024);
        let prepared = prepare_image(&path, &budget, 768, "jpeg", 85).unwrap();
        assert_eq!((prepared.width, prepared.height), (40, 20));
    }
}
