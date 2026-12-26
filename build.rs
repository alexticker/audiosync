use resvg::{tiny_skia, usvg};
use std::{fs, path::PathBuf};

const APP_SVG: &str = include_str!("assets/audiosync.svg");
const TRAY_ENABLED_SVG: &str = include_str!("assets/tray-enabled.svg");
const TRAY_DISABLED_SVG: &str = include_str!("assets/tray-disabled.svg");

fn encode_png(rgba: &[u8], n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, n, n);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::High);
        let mut writer = enc.write_header().expect("PNG header");
        writer.write_image_data(rgba).expect("PNG data");
    }
    out
}

/// Renders a full-color SVG into a supersampled unpremultiplied RGBA8 PNG of size `n x n`.
fn render_color_png(tree: &usvg::Tree, n: usize, ss: usize) -> Vec<u8> {
    let size = (n * ss) as u32;
    let mut canvas = tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );

    let pixels = canvas.pixels();
    let samples = (ss * ss) as f32;
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (mut pr, mut pg, mut pb, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for dy in 0..ss {
                let row = (y * ss + dy) * n * ss;
                for dx in 0..ss {
                    let p = pixels[row + x * ss + dx];
                    pr += p.red() as f32;
                    pg += p.green() as f32;
                    pb += p.blue() as f32;
                    a += p.alpha() as f32;
                }
            }
            let a_avg = a / samples;
            if a_avg <= 0.5 {
                rgba.extend([0, 0, 0, 0]);
            } else {
                // `tiny_skia::Pixmap` stores premultiplied RGBA; unpremultiply for PNG.
                let inv_a = 255.0 / a_avg;
                let r = ((pr / samples) * inv_a).round().clamp(0.0, 255.0) as u8;
                let g = ((pg / samples) * inv_a).round().clamp(0.0, 255.0) as u8;
                let b = ((pb / samples) * inv_a).round().clamp(0.0, 255.0) as u8;
                let alpha = a_avg.round().clamp(0.0, 255.0) as u8;
                rgba.extend([r, g, b, alpha]);
            }
        }
    }
    encode_png(&rgba, n as u32)
}

/// Renders a monochrome tray SVG into a supersampled RGBA8 PNG tinted with `(r, g, b)`.
fn render_mono_png(tree: &usvg::Tree, n: usize, ink: [u8; 3]) -> Vec<u8> {
    const SS: usize = 4;
    let size = (n * SS) as u32;
    let mut canvas = tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );

    let pixels = canvas.pixels();
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let mut sum_a = 0usize;
            for dy in 0..SS {
                let row = (y * SS + dy) * n * SS;
                for dx in 0..SS {
                    sum_a += pixels[row + x * SS + dx].alpha() as usize;
                }
            }
            let alpha = ((sum_a + SS * SS / 2) / (SS * SS)) as u8;
            rgba.extend([ink[0], ink[1], ink[2], alpha]);
        }
    }
    encode_png(&rgba, n as u32)
}

fn pack_ico(frames: &[(usize, Vec<u8>)]) -> Vec<u8> {
    let mut ico = vec![0, 0, 1, 0, frames.len() as u8, 0];
    let mut data: Vec<u8> = Vec::new();
    let header_len = 6 + 16 * frames.len();
    for (n, png_bytes) in frames {
        let dim = if *n >= 256 { 0u8 } else { *n as u8 };
        ico.extend([dim, dim, 0, 0, 1, 0, 32, 0]);
        ico.extend((png_bytes.len() as u32).to_le_bytes());
        ico.extend(((header_len + data.len()) as u32).to_le_bytes());
        data.extend(png_bytes);
    }
    ico.extend(data);
    ico
}

fn main() {
    for path in [
        "build.rs",
        "assets/audiosync.svg",
        "assets/tray-enabled.svg",
        "assets/tray-disabled.svg",
        "assets/audiosync.manifest.in",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=AUDIOSYNC_EXPORT_ICONS");

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let app_tree = usvg::Tree::from_str(APP_SVG, &usvg::Options::default()).expect("audiosync.svg");
    let tray_on_tree =
        usvg::Tree::from_str(TRAY_ENABLED_SVG, &usvg::Options::default()).expect("tray-enabled.svg");
    let tray_off_tree = usvg::Tree::from_str(TRAY_DISABLED_SVG, &usvg::Options::default())
        .expect("tray-disabled.svg");

    let app_sizes = [16usize, 20, 24, 28, 32, 40, 48, 64, 96, 128, 256];
    let app_frames: Vec<(usize, Vec<u8>)> = app_sizes
        .iter()
        .map(|&n| (n, render_color_png(&app_tree, n, if n >= 128 { 2 } else { 4 })))
        .collect();
    let app_ico_path = out_dir.join("audiosync-app.ico");
    fs::write(&app_ico_path, pack_ico(&app_frames)).expect("write app ico");

    let light_ink = [0u8; 3]; // black on light taskbar
    let dark_ink = [255u8; 3]; // white on dark taskbar
    if std::env::var_os("AUDIOSYNC_EXPORT_ICONS").is_some() {
        let png512 = render_color_png(&app_tree, 512, 2);
        let _ = fs::write("assets/audiosync.png", &png512);
        let preview_dir = PathBuf::from("target/icon-preview");
        let _ = fs::create_dir_all(&preview_dir);
        let _ = fs::write(preview_dir.join("app-512.png"), &png512);
        let _ = fs::write(preview_dir.join("app-48.png"), render_color_png(&app_tree, 48, 4));
        let _ = fs::write(preview_dir.join("tray-on-dark-64.png"), render_mono_png(&tray_on_tree, 64, dark_ink));
        let _ = fs::write(preview_dir.join("tray-on-light-64.png"), render_mono_png(&tray_on_tree, 64, light_ink));
        let _ = fs::write(preview_dir.join("tray-off-dark-64.png"), render_mono_png(&tray_off_tree, 64, dark_ink));
        let _ = fs::write(preview_dir.join("tray-off-light-64.png"), render_mono_png(&tray_off_tree, 64, light_ink));
    }

    let tray_sizes = [16usize, 20, 24, 28, 32, 36, 40, 48, 64];

    let tray_variants = [
        ("2", &tray_on_tree, light_ink),
        ("3", &tray_on_tree, dark_ink),
        ("4", &tray_off_tree, light_ink),
        ("5", &tray_off_tree, dark_ink),
    ];

    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id(app_ico_path.to_str().unwrap(), "1");
        for (id, tree, ink) in tray_variants {
            let frames: Vec<(usize, Vec<u8>)> = tray_sizes
                .iter()
                .map(|&n| (n, render_mono_png(tree, n, ink)))
                .collect();
            let path = out_dir.join(format!("audiosync-tray-{id}.ico"));
            fs::write(&path, pack_ico(&frames)).expect("write tray ico");
            res.set_icon_with_id(path.to_str().unwrap(), id);
        }
        // winresource derives the three-part display strings and four-part numeric
        // versions from Cargo. The manifest also requires a fourth component.
        let manifest_version = concat!(env!("CARGO_PKG_VERSION"), ".0");
        let manifest = include_str!("assets/audiosync.manifest.in")
            .replace("@VERSION@", manifest_version);
        let manifest_path = out_dir.join("audiosync.manifest");
        fs::write(&manifest_path, manifest).expect("write app manifest");
        res.set_manifest_file(manifest_path.to_str().unwrap())
            .set("ProductName", "AudioSync")
            .set("FileDescription", "AudioSync — Automatic Speaker & Microphone Sync")
            .set("LegalCopyright", "Copyright (c) 2026 alexticker")
            .compile()
            .expect("Failed to compile Windows resources");
    }
}
