//! 开发用样本生成器：`cargo run --example gen_samples -- <输出目录>`
//! 生成各种尺寸与格式的测试图片，用于验证扫描、缩略图缓存与降级预览。

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use image::codecs::gif::{GifEncoder, Repeat};
use image::{DynamicImage, Frame, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

fn gradient(w: u32, h: u32, seed: u32) -> DynamicImage {
    let mut img = RgbImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let fx = x as f32 / w.max(1) as f32;
        let fy = y as f32 / h.max(1) as f32;
        let r = ((fx * 200.0) as u32 + seed * 37) % 256;
        let g = ((fy * 200.0) as u32 + 50 + seed * 13) % 256;
        let b = (((1.0 - fx) * 170.0 + fy * 70.0) as u32 + seed * 11) % 256;
        let dx = fx - 0.5;
        let dy = fy - 0.5;
        if dx * dx + dy * dy * (h as f32 / w as f32).min(1.0) < 0.03 {
            *p = Rgb([252, 232, 120]);
        } else {
            *p = Rgb([r as u8, g as u8, b as u8]);
        }
    }
    DynamicImage::ImageRgb8(img)
}

fn rgba_frame(w: u32, h: u32, shift: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let fx = (x + shift * 40) as f32 / w as f32;
        let fy = y as f32 / h as f32;
        let dx = fx - 0.5;
        let dy = fy - 0.5;
        if dx * dx + dy * dy < 0.05 {
            *p = Rgba([255, 220 - (shift * 19) as u8, 90, 255]);
        } else {
            *p = Rgba([
                (fx * 120.0) as u8,
                (fy * 160.0 + 40.0) as u8,
                (220 - shift * 30) as u8,
                255,
            ]);
        }
    }
    img
}

fn save(dir: &Path, rel: &str, img: &DynamicImage, format: ImageFormat) {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    match img.save_with_format(&path, format) {
        Ok(()) => println!("generated {rel}"),
        Err(err) => println!("SKIP {rel}: {err}"),
    }
}

fn save_gif(dir: &Path, rel: &str) {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let file = File::create(&path).unwrap();
    let mut encoder = GifEncoder::new(file);
    encoder.set_repeat(Repeat::Infinite).unwrap();
    for i in 0..4u32 {
        let frame = Frame::from_parts(
            rgba_frame(480, 320, i),
            0,
            0,
            image::Delay::from_numer_denom_ms(180, 1),
        );
        encoder.encode_frame(frame).unwrap();
    }
    println!("generated {rel}");
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .expect("usage: gen_samples <output-dir>");

    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).unwrap();

    // 各种比例与尺寸
    save(
        &out,
        "风景/山脉 2100x1400.jpg",
        &gradient(2100, 1400, 1),
        ImageFormat::Jpeg,
    );
    save(
        &out,
        "风景/全景 wide 2600x800.png",
        &gradient(2600, 800, 2),
        ImageFormat::Png,
    );
    save(
        &out,
        "风景/竖图 900x1600.jpeg",
        &gradient(900, 1600, 3),
        ImageFormat::Jpeg,
    );
    save(
        &out,
        "风景/方形 1000x1000.webp",
        &gradient(1000, 1000, 4),
        ImageFormat::WebP,
    );
    save(
        &out,
        "风景/小图 220x150.png",
        &gradient(220, 150, 5),
        ImageFormat::Png,
    );
    save(
        &out,
        "风景/超大 3600x2400.jpg",
        &gradient(3600, 2400, 6),
        ImageFormat::Jpeg,
    );
    save_gif(&out, "动图/加载动画.gif");

    // 其他格式（浏览器通常无法直接显示原图，用于验证降级到缩略图）
    save(
        &out,
        "其他格式/位图.bmp",
        &gradient(800, 600, 7),
        ImageFormat::Bmp,
    );
    save(
        &out,
        "其他格式/扫描件.tiff",
        &gradient(900, 1300, 8),
        ImageFormat::Tiff,
    );
    save(
        &out,
        "其他格式/素材.tga",
        &gradient(640, 480, 9),
        ImageFormat::Tga,
    );
    save(
        &out,
        "其他格式/图标.ico",
        &gradient(256, 256, 10),
        ImageFormat::Ico,
    );
    save(
        &out,
        "其他格式/无损.qoi",
        &gradient(700, 500, 11),
        ImageFormat::Qoi,
    );
    save(
        &out,
        "其他格式/便携.pnm",
        &gradient(600, 400, 12),
        ImageFormat::Pnm,
    );
    save(
        &out,
        "其他格式/超宽 1600x300.bmp",
        &gradient(1600, 300, 13),
        ImageFormat::Bmp,
    );

    // 扩展名与内容不符：JPEG 内容存成 .png（参考工具会按内容签名回退识别）
    fs::create_dir_all(out.join("特殊")).unwrap();
    let mut jpg_bytes = Vec::new();
    gradient(640, 400, 14)
        .write_to(&mut std::io::Cursor::new(&mut jpg_bytes), ImageFormat::Jpeg)
        .unwrap();
    fs::write(out.join("特殊/错扩展名.png"), &jpg_bytes).unwrap();
    println!("generated 特殊/错扩展名.png");

    // 损坏图片：扩展名受支持但内容无效
    fs::write(out.join("特殊/损坏文件.jpg"), b"this is not a real jpeg").unwrap();
    println!("generated 特殊/损坏文件.jpg");

    // 非图片与嵌套目录（应被忽略 / 正确编码 URL）
    fs::write(out.join("说明.txt"), "not an image").unwrap();
    save(
        &out,
        "子目录 中文/示例 图片 #1 (test) & more.jpg",
        &gradient(1200, 800, 15),
        ImageFormat::Jpeg,
    );
    save(
        &out,
        "子目录 中文/更深一层/emoji 🖼️ 名称.png",
        &gradient(500, 700, 16),
        ImageFormat::Png,
    );
    fs::create_dir_all(out.join("空目录")).unwrap();

    println!("done -> {}", out.display());
}
